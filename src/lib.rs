//! Home Assistant plugin: a REST client behind the `service` seam.
//!
//! Registers no operations of its own. Entities, automations, service calls,
//! native backups, Supervisor mounts, repairs, the voice-naming audit and the
//! deployment lifecycle are plain Rust functions awaiting their core seams.
// serde_json::Value is intentional: HA entity state attributes are
// free-form by design — each integration defines its own attribute schema.
#![allow(clippy::disallowed_types)]

pub mod backups;
pub mod endpoint;
pub mod lifecycle;
pub mod mounts;
pub mod service;
pub mod supervisor;
pub mod voice;

use plugin_toolkit::http::{Client as HttpClient, HttpError};
use plugin_toolkit::scrub::REDACTED;
use plugin_toolkit::serde_json::{Map, Value};
use plugin_toolkit::url;

#[derive(Clone)]
pub struct Config {
    pub base_url: String,
    pub token: String,
}

impl ::std::fmt::Debug for Config {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        f.debug_struct("Config")
            .field("base_url", &origin(&self.base_url))
            .field("token", &REDACTED)
            .finish()
    }
}

pub const CLEARTEXT_WARNING: &str = "endpoint uses http://; the access token travels in cleartext";

pub fn check_base_url(base_url: &str) -> Result<(), String> {
    let u = plugin_toolkit::reqwest::Url::parse(base_url)
        .map_err(|_| "base_url is not a valid URL".to_string())?;
    if !matches!(u.scheme(), "http" | "https") {
        return Err("base_url must use http:// or https://".to_string());
    }
    if u.host_str().is_none_or(str::is_empty) {
        return Err("base_url must name a host".to_string());
    }
    let authority = base_url
        .split_once("://")
        .map_or("", |(_, rest)| rest)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("");
    if !u.username().is_empty() || u.password().is_some() || authority.contains('@') {
        return Err("base_url must not carry credentials".to_string());
    }
    Ok(())
}

fn origin(base_url: &str) -> String {
    match plugin_toolkit::reqwest::Url::parse(base_url) {
        Ok(u) => match (u.host_str(), u.port()) {
            (Some(h), Some(p)) => format!("{}://{h}:{p}", u.scheme()),
            (Some(h), None) => format!("{}://{h}", u.scheme()),
            _ => "<invalid>".to_string(),
        },
        Err(_) => "<invalid>".to_string(),
    }
}

impl Config {
    pub fn new(base_url: impl Into<String>, token: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into(),
            token: token.into(),
        }
    }
}

// Hand-rolled error (Display/Error/From) rather than `#[derive(thiserror::Error)]`:
// thiserror 1.x's derive emits bare `thiserror::` paths with no `crate = ...`
// escape hatch, so it can't route through `plugin_toolkit::thiserror`. Same
// approach as the ntfy plugin's `NtfyError`.
#[derive(Debug)]
pub enum HaError {
    Http(HttpError),
    MissingEntityId,
    MissingService,
}

impl ::std::fmt::Display for HaError {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        match self {
            HaError::Http(e) => ::std::fmt::Display::fmt(e, f),
            HaError::MissingEntityId => f.write_str("missing 'entity_id'"),
            HaError::MissingService => f.write_str("'domain' and 'service' are required"),
        }
    }
}

impl ::std::error::Error for HaError {
    fn source(&self) -> Option<&(dyn ::std::error::Error + 'static)> {
        match self {
            HaError::Http(e) => Some(e),
            _ => None,
        }
    }
}

impl From<HttpError> for HaError {
    fn from(e: HttpError) -> Self {
        HaError::Http(e)
    }
}

#[plugin_toolkit::derive::orca_struct]
pub struct ServiceCall {
    pub domain: String,
    pub service: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<String>,
    #[serde(default)]
    pub data: Map<String, Value>,
}

#[derive(Clone)]
pub struct Client {
    cfg: Config,
    http: HttpClient,
}

impl Client {
    pub fn new(cfg: Config) -> Self {
        Self {
            cfg,
            http: HttpClient::new(),
        }
    }

    pub fn with_http(cfg: Config, http: HttpClient) -> Self {
        Self { cfg, http }
    }

    /// List all entities, optionally filtered by domain (light, sensor, …).
    ///
    /// HA's `GET /api/states` has no server-side domain filter — it ignores an
    /// unknown query param and returns every entity — so the filter is applied
    /// client-side by the `<domain>.` entity_id prefix.
    pub async fn entity_list(&self, domain: Option<&str>) -> Result<Value, HaError> {
        let resp = self
            .http
            .get(self.url("/api/states"))
            .bearer(&self.cfg.token)
            .send()
            .await?;
        let body = resp
            .json::<Value>()
            .unwrap_or_else(|_| Value::String(resp.text()));
        if let Some(d) = domain.filter(|d| !d.is_empty()) {
            if let Value::Array(items) = &body {
                let prefix = format!("{d}.");
                let filtered: Vec<Value> = items
                    .iter()
                    .filter(|e| {
                        e.get("entity_id")
                            .and_then(Value::as_str)
                            .is_some_and(|id| id.starts_with(&prefix))
                    })
                    .cloned()
                    .collect();
                return Ok(Value::Array(filtered));
            }
        }
        Ok(body)
    }

    /// Fetch the current state of one entity.
    pub async fn entity_state(&self, entity_id: &str) -> Result<Value, HaError> {
        if entity_id.is_empty() {
            return Err(HaError::MissingEntityId);
        }
        let path = format!("/api/states/{}", url::encode(entity_id));
        let resp = self
            .http
            .get(self.url(&path))
            .bearer(&self.cfg.token)
            .send()
            .await?;
        Ok(resp
            .json::<Value>()
            .unwrap_or_else(|_| Value::String(resp.text())))
    }

    pub async fn version(&self) -> Result<Option<String>, HaError> {
        let resp = self
            .http
            .get(self.url("/api/config"))
            .bearer(&self.cfg.token)
            .send()
            .await?;
        Ok(resp
            .json::<Value>()
            .ok()
            .and_then(|v| v.get("version").and_then(Value::as_str).map(str::to_owned)))
    }

    /// List automations (entity_list filtered to domain=automation).
    pub async fn automation_list(&self) -> Result<Value, HaError> {
        self.entity_list(Some("automation")).await
    }

    /// Invoke a Home Assistant service (light.turn_on, switch.toggle, …).
    pub async fn service_call(&self, call: &ServiceCall) -> Result<Value, HaError> {
        if call.domain.is_empty() || call.service.is_empty() {
            return Err(HaError::MissingService);
        }
        let mut payload = call.data.clone();
        if let Some(eid) = call.entity_id.as_ref().filter(|s| !s.is_empty()) {
            payload.insert("entity_id".to_string(), Value::String(eid.clone()));
        }
        let path = format!(
            "/api/services/{}/{}",
            url::encode(&call.domain),
            url::encode(&call.service),
        );
        let resp = self
            .http
            .post(self.url(&path))
            .bearer(&self.cfg.token)
            .json(Value::Object(payload))
            .send()
            .await?;
        Ok(resp
            .json::<Value>()
            .unwrap_or_else(|_| Value::String(resp.text())))
    }

    pub fn is_cleartext(&self) -> bool {
        self.cfg.base_url.starts_with("http://")
    }

    pub fn warnings(&self) -> Vec<String> {
        if self.is_cleartext() {
            vec![CLEARTEXT_WARNING.to_string()]
        } else {
            Vec::new()
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.cfg.base_url.trim_end_matches('/'), path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plugin_toolkit::serde_json::json;
    use wiremock::matchers::{body_json, header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn cfg(uri: String) -> Config {
        Config::new(uri, "tok")
    }

    #[tokio::test]
    async fn entity_list_no_filter() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/states"))
            .and(header("authorization", "Bearer tok"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!([{"entity_id":"light.lr"}])),
            )
            .mount(&server)
            .await;
        let v = Client::new(cfg(server.uri()))
            .entity_list(None)
            .await
            .unwrap();
        assert_eq!(v[0]["entity_id"], "light.lr");
    }

    #[tokio::test]
    async fn entity_list_with_domain_filter() {
        // HA returns ALL entities regardless of any query param; the domain
        // filter must be applied client-side by entity_id prefix.
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/states"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                {"entity_id": "light.lr"},
                {"entity_id": "switch.fan"},
                {"entity_id": "light.kitchen"}
            ])))
            .mount(&server)
            .await;
        let v = Client::new(cfg(server.uri()))
            .entity_list(Some("light"))
            .await
            .unwrap();
        let ids = v.as_array().expect("array");
        assert_eq!(
            ids.len(),
            2,
            "only light.* entities should survive the filter"
        );
        assert!(
            ids.iter()
                .all(|e| e["entity_id"].as_str().unwrap().starts_with("light.")),
            "every returned entity must be in the light domain"
        );
    }

    #[tokio::test]
    async fn entity_state_url_encodes_id() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/states/light.living_room"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"state":"on"})))
            .mount(&server)
            .await;
        let v = Client::new(cfg(server.uri()))
            .entity_state("light.living_room")
            .await
            .unwrap();
        assert_eq!(v["state"], "on");
    }

    #[tokio::test]
    async fn entity_state_empty_rejected() {
        let c = Client::new(Config::new("http://nope", "t"));
        assert!(matches!(
            c.entity_state("").await.unwrap_err(),
            HaError::MissingEntityId
        ));
    }

    #[tokio::test]
    async fn service_call_merges_entity_id() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/services/light/turn_on"))
            .and(body_json(json!({"entity_id":"light.lr","brightness":128})))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
            .mount(&server)
            .await;
        let mut data = Map::new();
        data.insert("brightness".into(), json!(128));
        let call = ServiceCall {
            domain: "light".into(),
            service: "turn_on".into(),
            entity_id: Some("light.lr".into()),
            data,
        };
        Client::new(cfg(server.uri()))
            .service_call(&call)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn service_call_requires_domain_and_service() {
        let c = Client::new(Config::new("http://nope", "t"));
        let call = ServiceCall {
            domain: String::new(),
            service: "turn_on".into(),
            entity_id: None,
            data: Map::new(),
        };
        assert!(matches!(
            c.service_call(&call).await.unwrap_err(),
            HaError::MissingService
        ));
    }

    #[test]
    fn base_url_errors_do_not_echo_the_url() {
        let err = check_base_url("http://user:hunter2@ha").unwrap_err();
        assert!(!err.contains("hunter2"), "{err}");
        assert!(!err.contains("user"), "{err}");
    }

    #[test]
    fn config_debug_shows_only_origin() {
        let d = format!("{:?}", Config::new("https://ha:8123/x?token=q", "t"));
        assert!(d.contains("https://ha:8123"), "{d}");
        assert!(!d.contains("token=q"), "{d}");
    }

    #[test]
    fn config_debug_drops_userinfo() {
        let d = format!("{:?}", Config::new("https://user:pw@ha:8123", "t"));
        assert!(!d.contains("user") && !d.contains("pw@"), "{d}");
        assert!(d.contains("https://ha:8123"), "{d}");
    }

    #[test]
    fn config_debug_redacts_token() {
        let d = format!("{:?}", Config::new("https://ha", "s3cret-token"));
        assert!(!d.contains("s3cret-token"), "{d}");
        assert!(d.contains("https://ha"));
    }

    #[test]
    fn base_url_must_be_http_or_https() {
        for ok in [
            "http://ha:8123",
            "https://ha.example",
            "https://ha.example/path@x?q=a@b",
        ] {
            assert!(check_base_url(ok).is_ok(), "{ok}");
        }
        for bad in [
            "http://user:pass@ha",
            "http://@evil",
            "ftp://ha",
            "ha:8123",
            "file:///etc/passwd",
            "https://",
            "ws://ha",
        ] {
            assert!(check_base_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn cleartext_endpoint_warns() {
        assert_eq!(
            Client::new(Config::new("http://ha", "t")).warnings(),
            [CLEARTEXT_WARNING]
        );
        assert!(Client::new(Config::new("https://ha", "t"))
            .warnings()
            .is_empty());
    }
}
