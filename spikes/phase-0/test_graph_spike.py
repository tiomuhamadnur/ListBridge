from __future__ import annotations

import contextlib
import io
import json
import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import graph_spike as spike


class RedactionTests(unittest.TestCase):
    def test_bearer_token_is_redacted(self):
        result = spike.redact('Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.abc.xyz')
        self.assertNotIn('eyJhbGciOiJIUzI1NiJ9', result)
        self.assertIn('<redacted>', result)

    def test_secret_json_field_is_redacted(self):
        result = spike.redact('{"password":"hunter2secret","username":"a@b.co"}')
        self.assertNotIn('hunter2secret', result)
        self.assertIn('a***@b.co', result)

    def test_email_local_part_is_masked(self):
        self.assertEqual(spike.redact('admin@contoso.com'), 'a***@contoso.com')

    def test_query_secret_is_redacted(self):
        result = spike.redact('https://graph.microsoft.com/v1.0/items?%24skiptoken=supersecrettoken&x=1')
        self.assertNotIn('supersecrettoken', result)
        self.assertIn('x=1', result)

    def test_jwt_is_redacted(self):
        result = spike.redact('token=eyJabc1234567890.defghijk.lmnopqrs')
        self.assertIn('<redacted-jwt>', result)

    def test_redact_value_masks_secret_keys_recursively(self):
        value = {'nested': {'client_secret': 'abcdefgh', 'safe': 'admin@contoso.com'}, 'list': [{'password': 'ijklmnop'}]}
        result = spike.redact_value(value)
        self.assertEqual(result['nested']['client_secret'], '<redacted>')
        self.assertEqual(result['list'][0]['password'], '<redacted>')
        self.assertEqual(result['nested']['safe'], 'a***@contoso.com')

    def test_assert_no_secrets_detects_leak(self):
        with self.assertRaises(spike.SpikeError):
            spike.assert_no_secrets('{"note":"supersecret"}', ['supersecret'])

    def test_finalize_evidence_removes_configured_password(self):
        config = {'password': 'verysecretpassword', 'client_id': 'client-123', 'tenant_id': 'tenant-456'}
        evidence = {'auth': {'note': 'verysecretpassword', 'user': 'user@contoso.com'}}
        clean, serialized = spike.finalize_evidence(evidence, config)
        self.assertNotIn('verysecretpassword', serialized)
        self.assertNotIn('client-123', serialized)
        self.assertEqual(clean['auth']['note'], '<redacted>')


class ClassificationTests(unittest.TestCase):
    def test_mfa_error_is_unsupported(self):
        result = spike.classify_auth_error(400, {'error': 'invalid_grant', 'error_description': 'AADSTS50076: MFA required'})
        self.assertEqual(result['category'], 'mfa_required')
        self.assertEqual(result['evidence_code'], 'AADSTS50076')
        self.assertTrue(result['unsupported_for_ropc'])
        self.assertFalse(result['retryable'])

    def test_conditional_access_error_is_unsupported(self):
        result = spike.classify_auth_error(400, {'error_description': 'AADSTS53003: blocked by Conditional Access'})
        self.assertEqual(result['category'], 'conditional_access_blocked')
        self.assertTrue(result['unsupported_for_ropc'])

    def test_invalid_credentials_is_actionable_not_unsupported(self):
        result = spike.classify_auth_error(400, {'error': 'invalid_grant', 'error_description': 'AADSTS50126: invalid username or password'})
        self.assertEqual(result['category'], 'invalid_credentials')
        self.assertFalse(result['unsupported_for_ropc'])

    def test_consent_error_is_actionable(self):
        result = spike.classify_auth_error(400, {'error_description': 'AADSTS65001: consent required'})
        self.assertEqual(result['category'], 'consent_required')

    def test_first_party_app_error_is_actionable(self):
        result = spike.classify_auth_error(400, {'error': 'invalid_request', 'error_description': 'AADSTS65002: preauthorization required'})
        self.assertEqual(result['category'], 'first_party_app_not_preauthorized')
        self.assertFalse(result['unsupported_for_ropc'])

    def test_unknown_error_falls_back_by_error_name(self):
        result = spike.classify_auth_error(400, {'error': 'invalid_client'})
        self.assertEqual(result['category'], 'invalid_client')

    def test_graph_error_mapping(self):
        self.assertEqual(spike.classify_graph_error(429)['category'], 'throttling')
        self.assertEqual(spike.classify_graph_error(403)['category'], 'permission_or_consent')
        self.assertEqual(spike.classify_graph_error(503)['category'], 'transient')


class UrlTests(unittest.TestCase):
    def test_graph_url_allows_official_host(self):
        self.assertTrue(spike.validate_graph_url('https://graph.microsoft.com/v1.0/sites?$top=5'))

    def test_graph_url_rejects_other_host_private_ip_and_port(self):
        self.assertFalse(spike.validate_graph_url('https://evil.example.com/v1.0/sites'))
        self.assertFalse(spike.validate_graph_url('http://graph.microsoft.com/v1.0/sites'))
        self.assertFalse(spike.validate_graph_url('https://127.0.0.1/v1.0/sites'))
        self.assertFalse(spike.validate_graph_url('https://graph.microsoft.com:8443/v1.0/sites'))

    def test_sharepoint_url_is_parsed(self):
        host, path, hint = spike.parse_sharepoint_url('https://contoso.sharepoint.com/sites/Engineering/')
        self.assertEqual(host, 'contoso.sharepoint.com')
        self.assertEqual(path, '/sites/Engineering')
        self.assertEqual(hint, '')

    def test_personal_site_url_is_parsed_with_list_hint(self):
        host, path, hint = spike.parse_sharepoint_url(
            'https://contoso-my.sharepoint.com/personal/user_contoso_com/Lists/My%20List/AllItems.aspx?env=WebViewList'
        )
        self.assertEqual(host, 'contoso-my.sharepoint.com')
        self.assertEqual(path, '/personal/user_contoso_com')
        self.assertEqual(hint, 'My List')

    def test_sharepoint_url_rejects_invalid_inputs(self):
        for bad in ('http://contoso.sharepoint.com/sites/Engineering', 'https://evil.com/sites/Engineering', 'https://contoso.sharepoint.com/teams/../../etc', 'https://10.0.0.5/sites/Engineering'):
            with self.assertRaises(spike.SpikeError):
                spike.parse_sharepoint_url(bad)


class FlowTests(unittest.TestCase):
    def test_run_spike_stops_when_auth_is_blocked(self):
        payload = {'error': 'invalid_grant', 'error_description': 'AADSTS53003: blocked'}
        with patch.object(spike, 'acquire_token_ropc', return_value=(400, payload)):
            evidence = spike.run_spike({
                'tenant_id': 't', 'client_id': 'c', 'username': 'u@contoso.com',
                'scope': 'scope', 'site_url': '', 'site_id': '', 'list_id': '',
                'sample': 5, 'max_pages': 3,
            })
        self.assertEqual(evidence['auth']['result'], 'blocked')
        self.assertFalse(evidence['gates']['ropc_usable'])
        self.assertTrue(evidence['gates']['mfa_or_ca_detected'])
        self.assertTrue(evidence['graph']['skipped'])

    def test_run_spike_success_does_not_break_summary(self):
        config = {
            'tenant_id': 't', 'client_id': 'c', 'username': 'u@contoso.com',
            'scope': 'scope', 'site_url': '', 'site_id': '', 'list_id': '',
            'sample': 5, 'max_pages': 3,
        }
        empty = {'status': 0, 'classification': {'category': 'not_configured'}, 'lists': [], 'hint_matched': False}
        with patch.object(spike, 'acquire_token_ropc', return_value=(200, {'access_token': 'token-value'})), \
                patch.object(spike, 'resolve_site', return_value={'method': 'none', 'status': 0, 'classification': {'category': 'not_configured'}, 'site_id': '', 'list_hint': ''}), \
                patch.object(spike, 'collect_lists', return_value=empty), \
                patch.object(spike, 'collect_columns', return_value={'status': 0, 'classification': {'category': 'not_configured'}, 'columns': []}), \
                patch.object(spike, 'collect_items', return_value={'status': 0, 'classification': {'category': 'not_configured'}}), \
                patch.object(spike, 'probe_delta', return_value={'status': 0, 'classification': {'category': 'not_configured'}, 'supported': False}):
            evidence = spike.run_spike(config)
        self.assertEqual(evidence['auth']['classification']['category'], 'success')
        with contextlib.redirect_stdout(io.StringIO()):
            spike.print_summary(evidence)

    def test_collect_items_detects_duplicates(self):
        first = {
            'payload': {
                'value': [{'id': '1', 'fields': {'Title': 'a'}}, {'id': '2', 'fields': {'Title': 'b'}}],
                '@odata.nextLink': 'https://graph.microsoft.com/v1.0/items?%24skiptoken=opaque',
            },
            'status': 200,
            'classification': {'category': 'success'},
        }
        second = {
            'payload': {'value': [{'id': '2', 'fields': {'Title': 'b'}}, {'id': '3', 'fields': {'Title': 'c'}}]},
            'status': 200,
            'classification': {'category': 'success'},
        }
        with patch.object(spike, 'graph_get_safe', side_effect=[first, second]):
            result = spike.collect_items('site', 'list', {'sample': 2, 'max_pages': 3}, 'token')
        self.assertEqual(result['items_seen'], 3)
        self.assertEqual(result['duplicates'], 1)
        self.assertEqual(result['pages_followed'], 2)
        self.assertTrue(result['continuation_host_valid'])

    def test_probe_delta_follows_next_link_without_recording_link(self):
        first = {
            'payload': {
                'value': [{'id': '1'}],
                '@odata.nextLink': 'https://graph.microsoft.com/v1.0/items/delta?%24skiptoken=opaque',
            },
            'status': 200,
            'classification': {'category': 'success'},
        }
        second = {
            'payload': {
                'value': [{'id': '2'}],
                '@odata.deltaLink': 'https://graph.microsoft.com/v1.0/items/delta?deltatoken=secret-token',
            },
            'status': 200,
            'classification': {'category': 'success'},
        }
        with patch.object(spike, 'graph_get_safe', side_effect=[first, second]):
            result = spike.probe_delta('site', 'list', {'sample': 1, 'max_pages': 3}, 'token')
        self.assertTrue(result['supported'])
        self.assertTrue(result['has_delta_link'])
        self.assertEqual(result['pages_followed'], 2)
        self.assertFalse(result['link_value_recorded'])
        self.assertNotIn('deltatoken', str(result))

    def test_delta_endpoint_supported_even_when_delta_link_not_reached(self):
        page = {
            'payload': {
                'value': [{'id': '1'}],
                '@odata.nextLink': 'https://graph.microsoft.com/v1.0/items/delta?%24skiptoken=opaque',
            },
            'status': 200,
            'classification': {'category': 'success'},
        }
        with patch.object(spike, 'graph_get_safe', return_value=page):
            result = spike.probe_delta('site', 'list', {'sample': 1, 'max_pages': 2}, 'token')
        self.assertTrue(result['supported'])
        self.assertFalse(result['has_delta_link'])
        self.assertEqual(result['pages_followed'], 2)

    def test_collect_items_rejects_invalid_continuation(self):
        first = {
            'payload': {
                'value': [{'id': '1', 'fields': {}}],
                '@odata.nextLink': 'https://evil.example.com/items',
            },
            'status': 200,
            'classification': {'category': 'success'},
        }
        with patch.object(spike, 'graph_get_safe', return_value=first):
            result = spike.collect_items('site', 'list', {'sample': 1, 'max_pages': 3}, 'token')
        self.assertFalse(result['continuation_host_valid'])
        self.assertEqual(result['pages_followed'], 1)

    def test_load_config_prefers_password_file_and_clamps_sample(self):
        with tempfile.TemporaryDirectory() as tmp:
            password_file = Path(tmp) / 'password.txt'
            password_file.write_text('filesecret\n', encoding='utf-8')
            env = {
                'LISTBRIDGE_SPIKE_TENANT_ID': 'tenant',
                'LISTBRIDGE_SPIKE_CLIENT_ID': 'client',
                'LISTBRIDGE_SPIKE_USERNAME': 'user@contoso.com',
                'LISTBRIDGE_SPIKE_PASSWORD_FILE': str(password_file),
                'LISTBRIDGE_SPIKE_SAMPLE': '99',
                'LISTBRIDGE_SPIKE_MAX_PAGES': '0',
            }
            with patch.dict(os.environ, env, clear=True):
                config = spike.load_config()
        self.assertEqual(config['password'], 'filesecret')
        self.assertEqual(config['sample'], 10)
        self.assertEqual(config['max_pages'], 1)

    def test_evidence_json_is_serializable(self):
        evidence = {'phase': 0, 'gates': {'ropc_usable': True}}
        json.loads(json.dumps(evidence))


if __name__ == '__main__':
    unittest.main()
