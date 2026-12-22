from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import sys
import urllib.error
import urllib.parse
import urllib.request
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

GRAPH_BASE = 'https://graph.microsoft.com'
LOGIN_BASE = 'https://login.microsoftonline.com'
GRAPH_HOSTS = {'graph.microsoft.com'}
SHAREPOINT_HOST_RE = re.compile(r'^[a-z0-9][a-z0-9-]*\.sharepoint\.com$', re.IGNORECASE)
EMAIL_RE = re.compile(r'(?<![\w.+-])([A-Za-z0-9._%+-]+)@([A-Za-z0-9.-]+\.[A-Za-z]{2,})')
BEARER_RE = re.compile(r'(?i)(\bbearer\s+)[A-Za-z0-9._~+/-]+=*')
JWT_RE = re.compile(r'\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\b')
QUERY_SECRET_RE = re.compile(
    r'(?i)([?&](?:code|access_token|refresh_token|skiptoken|%24skiptoken|deltatoken|%24deltatoken|client_secret|password)=)[^&\s]+'
)
SECRET_FIELD_RE = re.compile(
    r'(?i)("(?:password|client_secret|access_token|refresh_token|secret|authorization|client_assertion)"\s*:\s*)"[^"]*"'
)
SECRET_KEYS = {
    'password', 'client_secret', 'access_token', 'refresh_token', 'secret',
    'authorization', 'client_assertion', 'encryption_key',
}

ROPC_CODES = {
    'AADSTS50076': 'mfa_required',
    'AADSTS50079': 'mfa_required',
    'AADSTS50158': 'mfa_required',
    'AADSTS53003': 'conditional_access_blocked',
    'AADSTS53004': 'conditional_access_blocked',
    'AADSTS65001': 'consent_required',
    'AADSTS65002': 'first_party_app_not_preauthorized',
    'AADSTS50126': 'invalid_credentials',
    'AADSTS50053': 'account_locked',
    'AADSTS700016': 'invalid_client',
    'AADSTS7000218': 'invalid_client',
    'AADSTS900144': 'invalid_request',
}
UNSUPPORTED_CATEGORIES = {'mfa_required', 'conditional_access_blocked', 'interaction_required'}


class SpikeError(Exception):
    pass


def redact(text: str, secrets: list[str] | None = None) -> str:
    value = text
    for secret in sorted({item for item in (secrets or []) if len(item) >= 4}, key=len, reverse=True):
        value = value.replace(secret, '<redacted>')
    value = SECRET_FIELD_RE.sub(lambda m: m.group(1) + '"<redacted>"', value)
    value = BEARER_RE.sub(lambda m: m.group(1) + '<redacted>', value)
    value = JWT_RE.sub('<redacted-jwt>', value)
    value = QUERY_SECRET_RE.sub(lambda m: m.group(1) + '<redacted>', value)
    value = EMAIL_RE.sub(lambda m: (m.group(1)[0] if m.group(1) else '') + '***@' + m.group(2), value)
    return value


def redact_value(value: Any, key: str | None = None, secrets: list[str] | None = None) -> Any:
    if key is not None and key.lower() in SECRET_KEYS:
        return '<redacted>'
    if isinstance(value, str):
        return redact(value, secrets)
    if isinstance(value, dict):
        return {k: redact_value(v, k, secrets) for k, v in value.items()}
    if isinstance(value, list):
        return [redact_value(item, None, secrets) for item in value]
    return value


def assert_no_secrets(serialized: str, secrets: list[str]) -> None:
    for secret in secrets:
        if secret and len(secret) >= 4 and secret in serialized:
            raise SpikeError('secret leaked into Phase 0 evidence')


def fingerprint(value: str) -> str:
    return hashlib.sha256(value.encode('utf-8')).hexdigest()[:12]


def classify_auth_error(status: int, payload: dict[str, Any]) -> dict[str, Any]:
    description = ' '.join(
        str(payload.get(field, ''))
        for field in ('error', 'error_description', 'errorMessage', 'message')
    )
    code = next((item for item in ROPC_CODES if item in description), None)
    category = ROPC_CODES.get(code or '', '')
    if not category:
        error = str(payload.get('error', '')).lower()
        if error == 'invalid_grant':
            category = 'auth_failed'
        elif error == 'invalid_client':
            category = 'invalid_client'
        elif error in ('interaction_required', 'consent_required'):
            category = 'interaction_required'
        else:
            category = 'unknown'
    return {
        'category': category,
        'evidence_code': code,
        'error': redact(str(payload.get('error', ''))),
        'error_hint': redact(str(payload.get('error_description', ''))[:300]),
        'http_status': status,
        'retryable': False,
        'unsupported_for_ropc': category in UNSUPPORTED_CATEGORIES,
    }


def classify_graph_error(status: int) -> dict[str, Any]:
    mapping = {
        400: 'invalid_request_or_unsupported',
        401: 'auth_failed',
        403: 'permission_or_consent',
        404: 'not_found',
        429: 'throttling',
    }
    category = mapping.get(status, 'transient' if status >= 500 else 'unknown')
    return {
        'category': category,
        'http_status': status,
        'retryable': category in {'throttling', 'transient'},
    }


def validate_graph_url(url: str) -> bool:
    parsed = urllib.parse.urlparse(url)
    return (
        parsed.scheme == 'https'
        and parsed.hostname in GRAPH_HOSTS
        and parsed.port in (None, 443)
        and not parsed.username
        and not parsed.password
    )


def parse_sharepoint_url(url: str) -> tuple[str, str, str]:
    parsed = urllib.parse.urlparse(url)
    if parsed.scheme != 'https' or not parsed.hostname:
        raise SpikeError('SharePoint URL must use HTTPS with a host')
    if not SHAREPOINT_HOST_RE.fullmatch(parsed.hostname):
        raise SpikeError('SharePoint host is not in the allowed domain')
    path = urllib.parse.unquote(parsed.path).rstrip('/')
    if '..' in path or '//' in path:
        raise SpikeError('SharePoint URL path is invalid')
    segments = [segment for segment in path.split('/') if segment]
    if not segments or segments[0] not in ('sites', 'teams', 'personal'):
        raise SpikeError('SharePoint URL must point to a site path')
    list_hint = ''
    list_index = next((index for index, segment in enumerate(segments) if segment.lower() == 'lists'), None)
    if list_index is not None:
        if list_index + 1 < len(segments):
            list_hint = segments[list_index + 1]
        segments = segments[:list_index]
    if not segments:
        raise SpikeError('SharePoint URL does not contain a site path')
    return parsed.hostname, '/' + '/'.join(segments), list_hint


def load_config() -> dict[str, Any]:
    def required(name: str) -> str:
        value = os.environ.get(name, '').strip()
        if not value:
            raise SpikeError(f'missing required environment variable: {name}')
        return value

    password_file = os.environ.get('LISTBRIDGE_SPIKE_PASSWORD_FILE', '').strip()
    if password_file:
        password = Path(password_file).read_text(encoding='utf-8').strip()
    else:
        password = os.environ.get('LISTBRIDGE_SPIKE_PASSWORD', '').strip()
    if not password:
        raise SpikeError('provide password via LISTBRIDGE_SPIKE_PASSWORD_FILE or LISTBRIDGE_SPIKE_PASSWORD')

    sample_raw = os.environ.get('LISTBRIDGE_SPIKE_SAMPLE', '5')
    pages_raw = os.environ.get('LISTBRIDGE_SPIKE_MAX_PAGES', '3')
    try:
        sample = int(sample_raw)
        max_pages = int(pages_raw)
    except ValueError as exc:
        raise SpikeError('LISTBRIDGE_SPIKE_SAMPLE and LISTBRIDGE_SPIKE_MAX_PAGES must be integers') from exc

    sample = max(1, min(sample, 10))
    max_pages = max(1, min(max_pages, 10))

    return {
        'tenant_id': required('LISTBRIDGE_SPIKE_TENANT_ID'),
        'client_id': required('LISTBRIDGE_SPIKE_CLIENT_ID'),
        'username': required('LISTBRIDGE_SPIKE_USERNAME'),
        'password': password,
        'site_url': os.environ.get('LISTBRIDGE_SPIKE_SITE_URL', '').strip(),
        'site_id': os.environ.get('LISTBRIDGE_SPIKE_SITE_ID', '').strip(),
        'list_id': os.environ.get('LISTBRIDGE_SPIKE_LIST_ID', '').strip(),
        'scope': os.environ.get('LISTBRIDGE_SPIKE_SCOPE', 'https://graph.microsoft.com/Sites.Read.All offline_access').strip(),
        'sample': sample,
        'max_pages': max_pages,
        'output_dir': os.environ.get('LISTBRIDGE_SPIKE_OUTPUT_DIR', 'spikes/phase-0/evidence').strip(),
    }


def acquire_token_ropc(config: dict[str, Any]) -> tuple[int, dict[str, Any]]:
    endpoint = f'{LOGIN_BASE}/{urllib.parse.quote(config["tenant_id"])}/oauth2/v2.0/token'
    body = urllib.parse.urlencode({
        'grant_type': 'password',
        'client_id': config['client_id'],
        'scope': config['scope'],
        'username': config['username'],
        'password': config['password'],
    }).encode('utf-8')
    request = urllib.request.Request(
        endpoint,
        data=body,
        headers={'Content-Type': 'application/x-www-form-urlencoded', 'Accept': 'application/json'},
        method='POST',
    )
    try:
        with urllib.request.urlopen(request, timeout=20) as response:
            return response.status, json.loads(response.read().decode('utf-8', errors='replace'))
    except urllib.error.HTTPError as exc:
        raw = exc.read().decode('utf-8', errors='replace')
        try:
            return exc.code, json.loads(raw)
        except json.JSONDecodeError:
            return exc.code, {'error': 'http_error', 'error_description': redact(raw[:400])}
    except urllib.error.URLError as exc:
        raise SpikeError('network error during ROPC token request') from exc


def graph_get(url: str, token: str) -> tuple[int, dict[str, Any]]:
    if not validate_graph_url(url):
        raise SpikeError('refusing non-Graph continuation URL')
    request = urllib.request.Request(
        url,
        headers={'Authorization': f'Bearer {token}', 'Accept': 'application/json'},
        method='GET',
    )
    try:
        with urllib.request.urlopen(request, timeout=20) as response:
            return response.status, json.loads(response.read().decode('utf-8', errors='replace'))
    except urllib.error.HTTPError as exc:
        raw = exc.read().decode('utf-8', errors='replace')
        try:
            return exc.code, json.loads(raw)
        except json.JSONDecodeError:
            return exc.code, {'error': 'http_error', 'error_description': redact(raw[:400])}
    except urllib.error.URLError as exc:
        raise SpikeError('network error during Graph request') from exc


def graph_get_safe(url: str, token: str) -> dict[str, Any]:
    if not validate_graph_url(url):
        return {'status': 0, 'classification': {'category': 'invalid_continuation_host'}, 'payload': {}}
    status, payload = graph_get(url, token)
    return {
        'status': status,
        'classification': classify_graph_error(status) if status >= 400 else {'category': 'success'},
        'payload': payload,
    }


def resolve_site(config: dict[str, Any], token: str) -> dict[str, Any]:
    if config['site_id']:
        return {'method': 'configured_site_id', 'status': 200, 'site_id': config['site_id'], 'classification': {'category': 'success'}}
    if not config['site_url']:
        return {'method': 'none', 'status': 0, 'classification': {'category': 'not_configured'}, 'site_id': ''}
    try:
        host, path, list_hint = parse_sharepoint_url(config['site_url'])
    except SpikeError as exc:
        return {'method': 'url', 'status': 0, 'classification': {'category': str(exc)}, 'site_id': '', 'list_hint': ''}
    result = graph_get_safe(f'{GRAPH_BASE}/v1.0/sites/{host}:{path}', token)
    return {
        'method': 'url',
        'status': result['status'],
        'classification': result['classification'],
        'site_id': str(result['payload'].get('id', '')),
        'list_hint': list_hint,
    }


def collect_lists(site_id: str, config: dict[str, Any], token: str, list_hint: str = '') -> dict[str, Any]:
    if not site_id:
        return {'status': 0, 'classification': {'category': 'site_unresolved'}, 'lists': [], 'hint_matched': False}
    if config['list_id']:
        result = graph_get_safe(f'{GRAPH_BASE}/v1.0/sites/{site_id}/lists/{config["list_id"]}', token)
        lists = [result['payload']] if result['status'] == 200 else []
        return {'status': result['status'], 'classification': result['classification'], 'lists': lists, 'hint_matched': True}
    result = graph_get_safe(f'{GRAPH_BASE}/v1.0/sites/{site_id}/lists?$top=50&$select=id,displayName,webUrl', token)
    lists = result['payload'].get('value', [])
    hint_matched = False
    if list_hint and lists:
        matches = [item for item in lists if str(item.get('displayName', '')).casefold() == list_hint.casefold()]
        if matches:
            lists = matches
            hint_matched = True
    return {
        'status': result['status'],
        'classification': result['classification'],
        'lists': lists,
        'hint_matched': hint_matched,
        'list_hint': list_hint,
    }


def collect_columns(site_id: str, list_id: str, token: str) -> dict[str, Any]:
    url = f'{GRAPH_BASE}/v1.0/sites/{site_id}/lists/{list_id}/columns?$top=50'
    result = graph_get_safe(url, token)
    columns = [
        {
            'name': str(item.get('name', '')),
            'display_name': str(item.get('displayName', '')),
            'property_keys': sorted(str(key) for key in item),
            'required': bool(item.get('required', False)),
            'read_only': bool(item.get('readOnly', False)),
        }
        for item in result['payload'].get('value', [])
    ]
    return {'status': result['status'], 'classification': result['classification'], 'columns': columns}


def collect_items(site_id: str, list_id: str, config: dict[str, Any], token: str) -> dict[str, Any]:
    url = f'{GRAPH_BASE}/v1.0/sites/{site_id}/lists/{list_id}/items?$top={config["sample"]}&$expand=fields'
    result = graph_get_safe(url, token)
    seen: set[str] = set()
    duplicates = 0
    pages = 0
    field_names: set[str] = set()
    continuation_host_valid = True
    payload = result['payload']
    current: dict[str, Any] | None = payload

    while current is not None and pages < config['max_pages']:
        pages += 1
        for item in current.get('value', []):
            item_id = str(item.get('id', ''))
            if item_id and item_id in seen:
                duplicates += 1
            elif item_id:
                seen.add(item_id)
            fields = item.get('fields', {})
            if isinstance(fields, dict):
                field_names.update(str(name) for name in fields)
        next_link = current.get('@odata.nextLink')
        if not next_link:
            break
        if not validate_graph_url(str(next_link)):
            continuation_host_valid = False
            break
        page_result = graph_get_safe(str(next_link), token)
        if page_result['status'] >= 400:
            result = {'status': page_result['status'], 'classification': page_result['classification'], 'payload': {}}
            break
        current = page_result['payload']

    return {
        'status': result['status'],
        'classification': result['classification'],
        'pages_followed': pages,
        'items_seen': len(seen),
        'duplicates': duplicates,
        'field_names': sorted(field_names),
        'continuation_host_valid': continuation_host_valid,
    }


def probe_delta(site_id: str, list_id: str, config: dict[str, Any], token: str) -> dict[str, Any]:
    url = f'{GRAPH_BASE}/v1.0/sites/{site_id}/lists/{list_id}/items/delta?$top={config["sample"]}'
    result = graph_get_safe(url, token)
    payload = result['payload']
    pages = 0
    items_seen: set[str] = set()
    continuation_host_valid = True
    while payload and pages < config['max_pages']:
        pages += 1
        for item in payload.get('value', []):
            item_id = str(item.get('id', ''))
            if item_id:
                items_seen.add(item_id)
        if payload.get('@odata.deltaLink'):
            break
        next_link = payload.get('@odata.nextLink')
        if not next_link:
            break
        if not validate_graph_url(str(next_link)):
            continuation_host_valid = False
            break
        page_result = graph_get_safe(str(next_link), token)
        if page_result['status'] >= 400:
            result = {'status': page_result['status'], 'classification': page_result['classification'], 'payload': {}}
            break
        payload = page_result['payload']
    return {
        'status': result['status'],
        'classification': result['classification'],
        'supported': result['status'] == 200 and continuation_host_valid,
        'has_delta_link': bool(payload.get('@odata.deltaLink')),
        'pages_followed': pages,
        'items_seen': len(items_seen),
        'continuation_host_valid': continuation_host_valid,
        'link_value_recorded': False,
    }


def run_spike(config: dict[str, Any]) -> dict[str, Any]:
    evidence: dict[str, Any] = {
        'phase': 0,
        'generated_at': datetime.now(timezone.utc).isoformat(),
        'tenant_fingerprint': fingerprint(config['tenant_id']),
        'client_fingerprint': fingerprint(config['client_id']),
        'identity': redact(config['username']),
        'scope': config['scope'],
        'auth': {},
        'graph': {},
        'gates': {},
    }

    status, payload = acquire_token_ropc(config)
    auth_error = classify_auth_error(status, payload) if status != 200 else None
    token = str(payload.get('access_token', ''))
    evidence['auth'] = {
        'provider': 'ropc',
        'result': 'success' if token else ('blocked' if auth_error and auth_error['unsupported_for_ropc'] else 'failed'),
        'http_status': status,
        'token_received': bool(token),
        'expires_in': payload.get('expires_in'),
        'classification': auth_error or {'category': 'success'},
    }

    if not token:
        evidence['graph'] = {'skipped': True, 'reason': 'no_token'}
        evidence['gates'] = {
            'ropc_usable': False,
            'mfa_or_ca_detected': bool(auth_error and auth_error['unsupported_for_ropc']),
            'graph_checked': False,
        }
        return evidence

    site = resolve_site(config, token)
    evidence['graph']['site'] = {k: v for k, v in site.items() if k != 'site_id'}
    evidence['graph']['site']['site_id_fingerprint'] = fingerprint(site['site_id']) if site['site_id'] else ''

    lists = collect_lists(site['site_id'], config, token, site.get('list_hint', ''))
    evidence['graph']['lists'] = {
        'status': lists['status'],
        'classification': lists['classification'],
        'count': len(lists['lists']),
        'hint_matched': lists['hint_matched'],
    }
    first_list = lists['lists'][0] if lists['lists'] else {}
    list_id = str(first_list.get('id', ''))
    evidence['graph']['list'] = {
        'display_name': str(first_list.get('displayName', '')),
        'list_id_fingerprint': fingerprint(list_id) if list_id else '',
    }

    if list_id:
        evidence['graph']['columns'] = collect_columns(site['site_id'], list_id, token)
        evidence['graph']['items'] = collect_items(site['site_id'], list_id, config, token)
        evidence['graph']['delta'] = probe_delta(site['site_id'], list_id, config, token)
    else:
        evidence['graph']['columns'] = {'status': 0, 'classification': {'category': 'list_unresolved'}, 'columns': []}
        evidence['graph']['items'] = {'status': 0, 'classification': {'category': 'list_unresolved'}}
        evidence['graph']['delta'] = {'status': 0, 'classification': {'category': 'list_unresolved'}, 'supported': False}

    evidence['gates'] = {
        'ropc_usable': True,
        'mfa_or_ca_detected': False,
        'graph_checked': True,
        'site_resolved': bool(site['site_id']),
        'list_resolved': bool(list_id),
        'delta_supported': bool(evidence['graph']['delta']['supported']),
    }
    return evidence


def finalize_evidence(evidence: dict[str, Any], config: dict[str, Any]) -> tuple[dict[str, Any], str]:
    secrets = [config['password'], config['client_id'], config['tenant_id']]
    clean = redact_value(evidence, secrets=secrets)
    serialized = json.dumps(clean, ensure_ascii=False, indent=2, sort_keys=True)
    assert_no_secrets(serialized, secrets)
    return clean, serialized


def print_summary(evidence: dict[str, Any]) -> None:
    auth = evidence['auth']
    gates = evidence['gates']
    classification = auth.get('classification') or {}
    print(f"Phase 0 auth result: {auth['result']} ({classification.get('category', 'unknown')})")
    if classification.get('evidence_code'):
        print(f"Evidence code: {classification['evidence_code']}")
    print(f"ROPC usable: {gates.get('ropc_usable')}; MFA/CA detected: {gates.get('mfa_or_ca_detected')}")
    if gates.get('graph_checked'):
        print(f"Site resolved: {gates.get('site_resolved')}; List resolved: {gates.get('list_resolved')}")
        print(f"Delta supported: {gates.get('delta_supported')}")


def main() -> int:
    parser = argparse.ArgumentParser(description='Phase 0 Microsoft 365 auth and Graph feasibility spike')
    parser.add_argument('--output-dir', help='override LISTBRIDGE_SPIKE_OUTPUT_DIR')
    args = parser.parse_args()
    try:
        config = load_config()
        if args.output_dir:
            config['output_dir'] = args.output_dir
        evidence = run_spike(config)
        clean, serialized = finalize_evidence(evidence, config)
        output_dir = Path(config['output_dir'])
        output_dir.mkdir(parents=True, exist_ok=True)
        output_file = output_dir / f"spike-{datetime.now(timezone.utc).strftime('%Y%m%dT%H%M%SZ')}.json"
        output_file.write_text(serialized + '\n', encoding='utf-8')
        print_summary(clean)
        print(f'Evidence: {output_file}')
        if clean['auth']['result'] == 'success' and clean['gates'].get('graph_checked'):
            return 0
        if clean['auth']['result'] == 'blocked':
            return 2
        return 1
    except SpikeError as exc:
        print(f'Spike error: {exc}', file=sys.stderr)
        return 1


if __name__ == '__main__':
    raise SystemExit(main())
