use async_trait::async_trait;
use chrono::Utc;
use reqwest::header::{ACCEPT, AUTHORIZATION, RETRY_AFTER};
use serde::Deserialize;
use std::sync::Arc;
use tokio::sync::Mutex;
use url::Url;

use super::{
    AccessToken, AuthError, AuthErrorKind, AuthProvider, DEFAULT_GRAPH_BASE, GraphColumn,
    GraphConnector, GraphList, GraphListItem, GraphSite, PagedResult, TokenCache,
    classify_graph_status,
};

#[derive(Debug)]
pub struct GraphClient<P: AuthProvider> {
    provider: P,
    http: reqwest::Client,
    graph_base: String,
    cache: Arc<Mutex<TokenCache>>,
}

impl<P: AuthProvider> GraphClient<P> {
    pub fn new(provider: P) -> Result<Self, AuthError> {
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| AuthError::new(AuthErrorKind::Network, e.to_string()))?;
        Ok(Self {
            provider,
            http,
            graph_base: DEFAULT_GRAPH_BASE.to_string(),
            cache: Arc::new(Mutex::new(TokenCache::default())),
        })
    }

    pub fn with_base_url(provider: P, graph_base: String) -> Result<Self, AuthError> {
        let mut client = Self::new(provider)?;
        client.graph_base = graph_base;
        Ok(client)
    }

    pub async fn ensure_token(&self) -> Result<AccessToken, AuthError> {
        self.token().await
    }

    #[cfg(test)]
    fn with_base(provider: P, graph_base: String, http: reqwest::Client) -> Self {
        Self {
            provider,
            http,
            graph_base,
            cache: Arc::new(Mutex::new(TokenCache::default())),
        }
    }

    async fn token(&self) -> Result<AccessToken, AuthError> {
        let now = Utc::now();
        {
            let cache = self.cache.lock().await;
            if let Some(token) = cache.get_valid(now) {
                return Ok(token.clone());
            }
        }
        let token = self.provider.acquire_token().await?;
        let mut cache = self.cache.lock().await;
        cache.store(token.clone());
        Ok(token)
    }

    fn validate_graph_url(&self, url: &str) -> Result<Url, AuthError> {
        let parsed = Url::parse(url)
            .map_err(|_| AuthError::new(AuthErrorKind::InvalidResponse, "invalid graph URL"))?;
        let base = Url::parse(&self.graph_base).map_err(|_| {
            AuthError::new(AuthErrorKind::InvalidResponse, "invalid graph base URL")
        })?;
        let allowed_host = base.host_str().unwrap_or_default().to_ascii_lowercase();
        let allowed_scheme = base.scheme();
        if parsed.scheme() != allowed_scheme {
            return Err(AuthError::new(
                AuthErrorKind::InvalidResponse,
                "graph URL scheme is not allowed",
            ));
        }
        let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
        if host != allowed_host {
            return Err(AuthError::new(
                AuthErrorKind::InvalidResponse,
                "graph URL host is not allowed",
            ));
        }
        if parsed.port_or_known_default() != base.port_or_known_default() {
            return Err(AuthError::new(
                AuthErrorKind::InvalidResponse,
                "graph URL port is not allowed",
            ));
        }
        if parsed.username() != "" || parsed.password().is_some() {
            return Err(AuthError::new(
                AuthErrorKind::InvalidResponse,
                "graph URL must not include userinfo",
            ));
        }
        Ok(parsed)
    }

    fn endpoint(&self, path: &str) -> Result<String, AuthError> {
        let base = self.graph_base.trim_end_matches('/');
        let path = path.trim_start_matches('/');
        self.validate_graph_url(&format!("{base}/{path}"))?;
        Ok(format!("{base}/{path}"))
    }

    async fn get_json<T: for<'de> Deserialize<'de>>(&self, url: &str) -> Result<T, AuthError> {
        let url = self.validate_graph_url(url)?.to_string();
        let token = self.token().await?;
        let response = self
            .http
            .get(&url)
            .header(
                AUTHORIZATION,
                format!("{} {}", token.token_type, token.value),
            )
            .header(ACCEPT, "application/json")
            .send()
            .await
            .map_err(|e| {
                if e.is_timeout() || e.is_connect() {
                    AuthError::new(
                        AuthErrorKind::Network,
                        "network error contacting Microsoft Graph",
                    )
                } else {
                    AuthError::new(
                        AuthErrorKind::Unknown,
                        "request error contacting Microsoft Graph",
                    )
                }
            })?;
        let status = response.status().as_u16();
        let retry_after_seconds = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok());
        if !(200..300).contains(&status) {
            let body: GraphErrorEnvelope = response.json().await.unwrap_or_default();
            let code = body.error.as_ref().and_then(|e| e.code.clone());
            let msg = body
                .error
                .as_ref()
                .and_then(|e| e.message.clone())
                .unwrap_or_else(|| "Microsoft Graph request failed".to_string());
            let kind = classify_graph_status(status, code.as_deref());
            let mut err = AuthError::new(kind, sanitize_graph_message(&msg)).with_status(status);
            if let Some(code) = code {
                err = err.with_code(code);
            }
            if let Some(seconds) = retry_after_seconds {
                err = err.with_retry_after(seconds);
            }
            // Clear cache on auth failures so next call can refresh.
            if status == 401 {
                let mut cache = self.cache.lock().await;
                cache.clear();
            }
            return Err(err);
        }
        response.json::<T>().await.map_err(|e| {
            AuthError::new(AuthErrorKind::InvalidResponse, e.to_string()).with_status(status)
        })
    }
}

#[derive(Debug, Default, Deserialize)]
struct GraphErrorEnvelope {
    error: Option<GraphErrorBody>,
}

#[derive(Debug, Default, Deserialize)]
struct GraphErrorBody {
    code: Option<String>,
    message: Option<String>,
}

fn sanitize_graph_message(message: &str) -> String {
    let single = message.replace(['\r', '\n'], " ").trim().to_string();
    if single.chars().count() > 240 {
        format!("{}...", single.chars().take(240).collect::<String>())
    } else {
        single
    }
}

#[derive(Debug, Deserialize)]
struct SiteResponse {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(rename = "webUrl", default)]
    web_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ListResponse {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(rename = "displayName", default)]
    display_name: Option<String>,
    #[serde(rename = "webUrl", default)]
    web_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ColumnsResponse {
    #[serde(default)]
    value: Vec<ColumnResponse>,
    #[serde(rename = "@odata.nextLink", default)]
    next_link: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ColumnResponse {
    #[serde(default)]
    name: String,
    #[serde(rename = "displayName", default)]
    display_name: Option<String>,
    #[serde(rename = "readOnly", default)]
    read_only: bool,
    #[serde(default)]
    hidden: bool,
    #[serde(flatten)]
    extra: serde_json::Map<String, serde_json::Value>,
}

impl ColumnResponse {
    fn column_type(&self) -> String {
        for key in [
            "text",
            "number",
            "boolean",
            "dateTime",
            "choice",
            "personOrGroup",
            "lookup",
            "calculated",
            "currency",
            "hyperlinkOrPicture",
            "thumbnail",
            "geolocation",
            "contentType",
            "columnGroup",
        ] {
            if self.extra.contains_key(key) {
                return key.to_string();
            }
        }
        "unknown".to_string()
    }
}

#[derive(Debug, Deserialize)]
struct ItemsResponse {
    #[serde(default)]
    value: Vec<ItemResponse>,
    #[serde(rename = "@odata.nextLink", default)]
    next_link: Option<String>,
    #[serde(rename = "@odata.deltaLink", default)]
    delta_link: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ItemResponse {
    id: String,
    #[serde(default)]
    fields: serde_json::Value,
    #[serde(rename = "@odata.etag", default)]
    etag: Option<String>,
    #[serde(rename = "@removed", default)]
    removed: Option<serde_json::Value>,
}

fn encode_path_segment(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes())
        .collect::<String>()
        .replace('+', "%20")
}

fn parse_sharepoint_site_path(site_url: &str) -> Result<(String, String), AuthError> {
    let parsed = Url::parse(site_url)
        .map_err(|_| AuthError::new(AuthErrorKind::InvalidResponse, "invalid SharePoint URL"))?;
    let host = parsed.host_str().ok_or_else(|| {
        AuthError::new(
            AuthErrorKind::InvalidResponse,
            "SharePoint URL missing host",
        )
    })?;
    let segments: Vec<String> = parsed
        .path_segments()
        .map(|s| s.filter(|p| !p.is_empty()).map(|p| p.to_string()).collect())
        .unwrap_or_default();
    if segments.len() < 2 {
        return Err(AuthError::new(
            AuthErrorKind::InvalidResponse,
            "SharePoint URL must include site path",
        ));
    }
    // supports /sites/{name} and /teams/{name}
    let site_path = format!("/{}/{}", segments[0], segments[1]);
    Ok((host.to_string(), site_path))
}

#[async_trait]
impl<P: AuthProvider> GraphConnector for GraphClient<P> {
    async fn resolve_site(&self, site_url: &str) -> Result<GraphSite, AuthError> {
        crate::security::validate_sharepoint_url(site_url)
            .map_err(|msg| AuthError::new(AuthErrorKind::Unsupported, msg))?;
        let (host, site_path) = parse_sharepoint_site_path(site_url)?;
        let endpoint = self.endpoint(&format!("sites/{host}:{}", site_path))?;
        let body: SiteResponse = self.get_json(&endpoint).await?;
        Ok(GraphSite {
            id: body.id,
            name: body.name,
            web_url: body.web_url,
        })
    }

    async fn resolve_list(&self, site_id: &str, list_name: &str) -> Result<GraphList, AuthError> {
        let list_name = list_name.trim();
        if list_name.is_empty() {
            return Err(AuthError::new(
                AuthErrorKind::InvalidResponse,
                "list name is required",
            ));
        }
        let endpoint = self.endpoint(&format!(
            "sites/{}/lists/{}?$select=id,name,displayName,webUrl",
            encode_path_segment(site_id),
            encode_path_segment(list_name)
        ))?;
        let body: ListResponse = self.get_json(&endpoint).await?;
        Ok(GraphList {
            id: body.id,
            name: body.name,
            display_name: body.display_name,
            web_url: body.web_url,
        })
    }

    async fn list_columns(
        &self,
        site_id: &str,
        list_id: &str,
    ) -> Result<Vec<GraphColumn>, AuthError> {
        let mut url = self.endpoint(&format!(
            "sites/{}/lists/{}/columns?$select=name,displayName,readOnly,hidden,text,number,boolean,dateTime,choice,personOrGroup,lookup,calculated,currency,hyperlinkOrPicture,thumbnail,geolocation",
            encode_path_segment(site_id),
            encode_path_segment(list_id)
        ))?;
        let mut columns = Vec::new();
        for _ in 0..100 {
            let body: ColumnsResponse = self.get_json(&url).await?;
            columns.extend(
                body.value
                    .into_iter()
                    .filter(|c| !c.name.is_empty())
                    .map(|c| GraphColumn {
                        name: c.name.clone(),
                        display_name: c.display_name.clone(),
                        column_type: c.column_type(),
                        read_only: c.read_only,
                        hidden: c.hidden,
                    }),
            );
            match body.next_link {
                Some(link) => url = self.validate_graph_url(&link)?.to_string(),
                None => return Ok(columns),
            }
        }
        Err(AuthError::new(
            AuthErrorKind::InvalidResponse,
            "column metadata pagination exceeded limit",
        ))
    }

    async fn list_items_page(
        &self,
        site_id: &str,
        list_id: &str,
        next_link: Option<&str>,
        top: u32,
    ) -> Result<PagedResult<GraphListItem>, AuthError> {
        let url = match next_link {
            Some(link) => self.validate_graph_url(link)?.to_string(),
            None => {
                let top = top.clamp(1, 200);
                self.endpoint(&format!(
                    "sites/{}/lists/{}/items?$expand=fields($select=*)&$top={}",
                    encode_path_segment(site_id),
                    encode_path_segment(list_id),
                    top
                ))?
            }
        };
        let body: ItemsResponse = self.get_json(&url).await?;
        let next_link = match body.next_link {
            Some(link) => Some(self.validate_graph_url(&link)?.to_string()),
            None => None,
        };
        let items = body
            .value
            .into_iter()
            .map(|item| GraphListItem {
                id: item.id,
                fields: item.fields,
                etag: item.etag,
                removed: item.removed.is_some(),
            })
            .collect();
        Ok(PagedResult {
            items,
            next_link,
            delta_link: None,
        })
    }

    async fn list_items_delta(
        &self,
        site_id: &str,
        list_id: &str,
        delta_link: Option<&str>,
        top: u32,
    ) -> Result<PagedResult<GraphListItem>, AuthError> {
        let url = match delta_link {
            Some(link) => self.validate_graph_url(link)?.to_string(),
            None => {
                let top = top.clamp(1, 200);
                self.endpoint(&format!(
                    "sites/{}/lists/{}/items/delta?$expand=fields($select=*)&$top={}",
                    encode_path_segment(site_id),
                    encode_path_segment(list_id),
                    top
                ))?
            }
        };
        let body: ItemsResponse = self.get_json(&url).await?;
        let next_link = match body.next_link {
            Some(link) => Some(self.validate_graph_url(&link)?.to_string()),
            None => None,
        };
        let delta_link = match body.delta_link {
            Some(link) => Some(self.validate_graph_url(&link)?.to_string()),
            None => None,
        };
        let items = body
            .value
            .into_iter()
            .map(|item| GraphListItem {
                id: item.id,
                fields: item.fields,
                etag: item.etag,
                removed: item.removed.is_some(),
            })
            .collect();
        Ok(PagedResult {
            items,
            next_link,
            delta_link,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        GraphClient, encode_path_segment, parse_sharepoint_site_path, sanitize_graph_message,
    };
    use crate::graph::{AccessToken, AuthError, AuthProvider, GraphConnector};
    use async_trait::async_trait;
    use axum::{Json, Router, routing::get};
    use chrono::{Duration, Utc};
    use serde_json::json;
    use std::collections::HashSet;

    #[derive(Debug)]
    struct StaticProvider;
    #[async_trait]
    impl AuthProvider for StaticProvider {
        fn name(&self) -> &'static str {
            "static"
        }
        async fn acquire_token(&self) -> Result<AccessToken, AuthError> {
            Ok(AccessToken {
                value: "t".into(),
                token_type: "Bearer".into(),
                expires_at: Utc::now() + Duration::hours(1),
            })
        }
    }

    #[test]
    fn parses_site_path() {
        let (host, path) =
            parse_sharepoint_site_path("https://contoso.sharepoint.com/sites/Ops/Lists/A")
                .expect("parse");
        assert_eq!(host, "contoso.sharepoint.com");
        assert_eq!(path, "/sites/Ops");
    }

    #[test]
    fn rejects_non_site_url() {
        assert!(parse_sharepoint_site_path("https://contoso.sharepoint.com/").is_err());
    }

    #[test]
    fn path_segments_use_percent_encoding_for_spaces_and_reserved_characters() {
        assert_eq!(encode_path_segment("Gangguan RSISM"), "Gangguan%20RSISM");
        assert_eq!(encode_path_segment("A+B/C"), "A%2BB%2FC");
        assert_eq!(encode_path_segment("Daftar 100%"), "Daftar%20100%25");
    }

    #[test]
    fn graph_message_truncation_is_utf8_safe() {
        let message = "é".repeat(300);
        let sanitized = sanitize_graph_message(&message);
        assert!(sanitized.ends_with("..."));
        assert_eq!(sanitized.chars().filter(|c| *c == 'é').count(), 240);
    }

    #[test]
    fn rejects_graph_url_host_mismatch() {
        let client = GraphClient::with_base(
            StaticProvider,
            "https://graph.microsoft.com/v1.0".into(),
            reqwest::Client::new(),
        );
        let err = client
            .validate_graph_url("https://evil.example.test/v1.0/sites/x")
            .expect_err("must reject");
        assert_eq!(err.kind, crate::graph::AuthErrorKind::InvalidResponse);
    }

    #[test]
    fn rejects_graph_url_userinfo_and_http() {
        let client = GraphClient::with_base(
            StaticProvider,
            "https://graph.microsoft.com/v1.0".into(),
            reqwest::Client::new(),
        );
        assert!(
            client
                .validate_graph_url("http://graph.microsoft.com/v1.0/sites/x")
                .is_err()
        );
        assert!(
            client
                .validate_graph_url("https://user@graph.microsoft.com/v1.0/sites/x")
                .is_err()
        );
    }

    #[tokio::test]
    async fn delta_sync_collects_pages_and_replays_without_duplicates() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let base = format!("http://{addr}/v1.0");
        let app: Router = Router::new().route(
            "/v1.0/sites/site1/lists/list1/items/delta",
            get(move |req: axum::http::Request<axum::body::Body>| async move {
                let q = req.uri().query().unwrap_or_default().to_string();
                if q.contains("token=delta2") {
                    return Json(
                        json!({"value":[{"id":"2","fields":{"Title":"b2"},"@odata.etag":"e2"}],"@odata.deltaLink": format!("http://{addr}/v1.0/sites/site1/lists/list1/items/delta?token=delta3")}),
                    );
                }
                if q.contains("token=delta3") {
                    return Json(
                        json!({"value":[],"@odata.deltaLink": format!("http://{addr}/v1.0/sites/site1/lists/list1/items/delta?token=delta3")}),
                    );
                }
                if q.contains("skiptoken=page2") {
                    return Json(json!({
                        "value":[{"id":"2","fields":{"Title":"b"}},{"id":"3","fields":{"Title":"c"},"@removed":{"reason":"deleted"}}],
                        "@odata.deltaLink": format!("http://{addr}/v1.0/sites/site1/lists/list1/items/delta?token=delta2")
                    }));
                }
                Json(json!({
                    "value":[{"id":"1","fields":{"Title":"a"}}],
                    "@odata.nextLink": format!("http://{addr}/v1.0/sites/site1/lists/list1/items/delta?$skiptoken=page2")
                }))
            }),
        );
        tokio::spawn(async move {
            axum::serve(listener, app).await.expect("serve");
        });

        let client = GraphClient::with_base(StaticProvider, base, reqwest::Client::new());
        let mut next = None;
        let mut seen = HashSet::new();
        let mut delta_link = None;
        loop {
            let page = client
                .list_items_delta("site1", "list1", next.as_deref(), 1)
                .await
                .expect("delta page");
            for item in &page.items {
                assert!(seen.insert(item.id.clone()), "duplicate item {}", item.id);
            }
            if page.delta_link.is_some() {
                delta_link = page.delta_link.clone();
            }
            next = page.next_link;
            if next.is_none() {
                break;
            }
        }
        assert_eq!(seen.len(), 3);
        let delta_link = delta_link.expect("delta link");

        let replay = client
            .list_items_delta("site1", "list1", Some(&delta_link), 50)
            .await
            .expect("replay");
        assert_eq!(replay.items.len(), 1);
        assert_eq!(replay.items[0].id, "2");
        assert!(!replay.items[0].removed);
        let replay2 = client
            .list_items_delta("site1", "list1", replay.delta_link.as_deref(), 50)
            .await
            .expect("replay2");
        assert!(replay2.items.is_empty());
        assert!(replay2.delta_link.is_some());
    }

    #[tokio::test]
    async fn pagination_collects_all_items_without_duplicates() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let base = format!("http://{addr}/v1.0");
        let app: Router = Router::new().route(
            "/v1.0/sites/site1/lists/list1/items",
            get(move |req: axum::http::Request<axum::body::Body>| async move {
                let q = req.uri().query().unwrap_or_default().to_string();
                if q.contains("skiptoken=page2") {
                    return Json(json!({"value":[{"id":"3","fields":{"Title":"c"}}]}));
                }
                Json(json!({
                    "value":[{"id":"1","fields":{"Title":"a"}},{"id":"2","fields":{"Title":"b"}}],
                    "@odata.nextLink": format!("http://{addr}/v1.0/sites/site1/lists/list1/items?$skiptoken=page2")
                }))
            }),
        );
        tokio::spawn(async move {
            axum::serve(listener, app).await.expect("serve");
        });

        let client = GraphClient::with_base(StaticProvider, base, reqwest::Client::new());
        let mut next = None;
        let mut seen = HashSet::new();
        let mut total = 0;
        loop {
            let page = client
                .list_items_page("site1", "list1", next.as_deref(), 2)
                .await
                .expect("page");
            for item in &page.items {
                assert!(seen.insert(item.id.clone()), "duplicate item {}", item.id);
                total += 1;
            }
            next = page.next_link;
            if next.is_none() {
                break;
            }
        }
        assert_eq!(total, 3);
        assert_eq!(seen.len(), 3);
    }

    #[tokio::test]
    async fn columns_pagination_collects_all_columns() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let base = format!("http://{addr}/v1.0");
        let app: Router = Router::new().route(
            "/v1.0/sites/site1/lists/list1/columns",
            get(move |req: axum::http::Request<axum::body::Body>| async move {
                let q = req.uri().query().unwrap_or_default().to_string();
                if q.contains("skiptoken=page2") {
                    return Json(json!({
                        "value":[{"name":"Second","displayName":"Second","text":{}}]
                    }));
                }
                Json(json!({
                    "value":[{"name":"Title","displayName":"Title","text":{}}],
                    "@odata.nextLink": format!("http://{addr}/v1.0/sites/site1/lists/list1/columns?$skiptoken=page2")
                }))
            }),
        );
        tokio::spawn(async move {
            axum::serve(listener, app).await.expect("serve");
        });

        let client = GraphClient::with_base(StaticProvider, base, reqwest::Client::new());
        let columns = client
            .list_columns("site1", "list1")
            .await
            .expect("columns");
        let names: Vec<String> = columns.into_iter().map(|c| c.name).collect();
        assert_eq!(names, vec!["Title".to_string(), "Second".to_string()]);
    }
}
