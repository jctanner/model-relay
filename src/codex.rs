//! OpenAI Codex upstream accounts billed to a ChatGPT plan (ADR-0003).
//!
//! The relay runs the Codex CLI's authorization-code + PKCE login itself. The browser
//! lands on an unreachable loopback callback whose URL the administrator pastes back.
//! The relay owns refresh and forwards Codex Responses requests to the ChatGPT Codex
//! backend. It never performs the id_token -> `openai-api-key` token exchange, and the
//! credential store has no field for an API key: API-priced credentials cannot exist here.
//!
//! Protocol constants follow openai/codex `codex-rs/login` (verified at 06f334aa,
//! 2026-11-25). Tokens, codes, verifiers and callback URLs never enter logs or REST.
use crate::{
    ApiError, App, Lifecycle,
    backend::Backend,
    credentials::{atomic_json, bounded_file, private_file},
    models::CatalogModel,
    streaming::Observer,
};
use axum::{
    Json,
    body::{Body, Bytes},
    extract::State,
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use futures_util::StreamExt;
use reqwest::Url;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub const CLIENT_ID: &str = "app_EMoamEEZ73f0CkXaXp7hrann";
pub const REDIRECT_URI: &str = "http://127.0.0.1:1455/auth/callback";
pub const BILLING_MODE: &str = "chatgpt_plan";
const SCOPE: &str = "openid profile email offline_access api.connectors.read api.connectors.invoke";
const STATE_SUFFIX: &str = ".onboarding_entrypoint=life_sciences";
const STORE: &str = "codex-credentials.json";
const MAX_STORE: u64 = 64 * 1024;
/// Renew when access expires within this window.
const RENEW_BEFORE: i64 = 5 * 60;
/// The Codex CLI also refreshes tokens older than eight days.
const MAX_AGE_DAYS: i64 = 8;
const AUTH_CLAIM: &str = "https://api.openai.com/auth";
const PROFILE_CLAIM: &str = "https://api.openai.com/profile";
/// Request headers a Codex client may send upstream. Authentication, account selection,
/// cookies and arbitrary headers are never forwarded; the relay sets its own credentials.
const FORWARDED: &[&str] = &[
    "accept",
    "user-agent",
    "originator",
    "version",
    "openai-beta",
    "session-id",
    "thread-id",
    "x-client-request-id",
    "x-openai-subagent",
];

#[derive(Clone)]
pub struct Settings {
    pub issuer: Url,
    pub base_url: Url,
    pub client_version: String,
    pub synthetic: bool,
    pub timeout: Duration,
}
fn endpoint(value: &str, synthetic: bool) -> Result<Url, Box<dyn std::error::Error>> {
    let url = Url::parse(value.trim_end_matches('/'))?;
    if (url.scheme() != "https" && !(synthetic && url.scheme() == "http"))
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("Invalid Codex endpoint".into());
    }
    Ok(url)
}
impl Settings {
    pub fn new(
        issuer: &str,
        base_url: &str,
        client_version: &str,
        synthetic: bool,
        timeout: Duration,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let issuer = endpoint(issuer, synthetic)?;
        if issuer.path() != "/" {
            return Err("Codex issuer must be an origin".into());
        }
        if client_version.is_empty()
            || client_version.len() > 32
            || !client_version
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
        {
            return Err("Invalid Codex client version".into());
        }
        Ok(Self {
            issuer,
            base_url: endpoint(base_url, synthetic)?,
            client_version: client_version.into(),
            synthetic,
            timeout,
        })
    }
    /// `SHIM_CODEX_ISSUER`, `SHIM_CODEX_BASE_URL` and `SHIM_CODEX_CLIENT_VERSION`.
    /// HTTP endpoints require the existing synthetic-upstream opt-in.
    pub fn from_env(synthetic: bool) -> Result<Self, Box<dyn std::error::Error>> {
        Self::new(
            &std::env::var("SHIM_CODEX_ISSUER")
                .unwrap_or_else(|_| "https://auth.openai.com".into()),
            &std::env::var("SHIM_CODEX_BASE_URL")
                .unwrap_or_else(|_| "https://chatgpt.com/backend-api/codex".into()),
            &std::env::var("SHIM_CODEX_CLIENT_VERSION").unwrap_or_else(|_| "0.172.0".into()),
            synthetic,
            crate::backend::upstream_timeout()?,
        )
    }
    fn url(&self, suffix: &str) -> Result<Url, ApiError> {
        Url::parse(&format!(
            "{}/{suffix}",
            self.base_url.as_str().trim_end_matches('/')
        ))
        .map_err(|_| ApiError::internal())
    }
    fn token_url(&self) -> Result<Url, ApiError> {
        self.issuer
            .join("/oauth/token")
            .map_err(|_| ApiError::internal())
    }
}

fn auth_error(code: &'static str) -> ApiError {
    ApiError(
        StatusCode::SERVICE_UNAVAILABLE,
        code,
        "Upstream credential unavailable; check private auth status",
    )
}
fn valid_token(value: &str) -> bool {
    !value.is_empty() && value.len() <= 16 * 1024 && value.bytes().all(|b| b.is_ascii_graphic())
}
fn random(bytes: usize) -> Result<String, ApiError> {
    let mut buffer = vec![0u8; bytes];
    getrandom::fill(&mut buffer).map_err(|_| ApiError::internal())?;
    Ok(URL_SAFE_NO_PAD.encode(buffer))
}
/// Unverified JWT payload. Claims identify the account for display and routing headers;
/// the issuer's token endpoint, reached over TLS, is what authenticates the tokens.
pub(crate) fn claims(jwt: &str) -> Option<Value> {
    let payload = jwt.split('.').nth(1)?;
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?).ok()
}
fn safe_text(value: Option<&str>, limit: usize) -> Option<String> {
    value
        .filter(|s| !s.is_empty() && s.len() <= limit && !s.chars().any(char::is_control))
        .map(str::to_owned)
}

/// A pending browser login. The verifier lives only in the login task's memory.
pub(crate) struct Pending {
    pub url: String,
    verifier: String,
}
pub(crate) enum Callback {
    Code { code: String, state: String },
    Denied,
}
/// Accepts the pasted callback URL, its query string, or `code=…&state=…`.
pub(crate) fn parse_callback(input: &str) -> Result<Callback, ApiError> {
    let invalid = || ApiError::bad("Paste the full 127.0.0.1 callback URL from the browser");
    let query = match input.find('?') {
        Some(index) => {
            let url = Url::parse(input).map_err(|_| invalid())?;
            if url.host_str() != Some("127.0.0.1") && url.host_str() != Some("localhost")
                || url.path() != "/auth/callback"
            {
                return Err(invalid());
            }
            input[index + 1..].split('#').next().unwrap_or_default()
        }
        None if input.starts_with("code=") || input.contains("&code=") => input,
        None => return Err(invalid()),
    };
    let fields: std::collections::BTreeMap<_, _> =
        url_pairs(query).ok_or_else(invalid)?.into_iter().collect();
    if fields.contains_key("error") {
        return Ok(Callback::Denied);
    }
    match (fields.get("code"), fields.get("state")) {
        (Some(code), Some(state)) if valid_token(code) && valid_token(state) => {
            let state = state.strip_suffix(STATE_SUFFIX).unwrap_or(state);
            Ok(Callback::Code {
                code: code.clone(),
                state: state.to_owned(),
            })
        }
        _ => Err(invalid()),
    }
}
fn url_pairs(query: &str) -> Option<Vec<(String, String)>> {
    let url = Url::parse(&format!("http://callback.invalid/?{query}")).ok()?;
    Some(url.query_pairs().into_owned().collect())
}

pub(crate) struct Tokens {
    id_token: String,
    access_token: String,
    refresh_token: String,
}

#[derive(Default)]
struct Health {
    last_error: Option<&'static str>,
    retry_after: Option<Instant>,
    rate_limits: Option<Value>,
}

pub struct Codex {
    path: PathBuf,
    settings: Settings,
    auth_client: reqwest::Client,
    client: reqwest::Client,
    allowed_workspaces: Vec<String>,
    /// Serializes login publication, refresh and disconnect for this account.
    pub(crate) gate: tokio::sync::Mutex<()>,
    health: std::sync::Mutex<Health>,
    catalog_cache: tokio::sync::Mutex<Option<(Instant, Value)>>,
}

impl Codex {
    pub(crate) fn new(
        directory: &Path,
        settings: Settings,
        allowed_workspaces: Vec<String>,
    ) -> Result<Self, ApiError> {
        let build = |timeout: Option<Duration>| {
            let builder = reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .retry(reqwest::retry::never())
                .connect_timeout(Duration::from_secs(10));
            match timeout {
                Some(total) => builder.timeout(total),
                // Reasoning turns can stream for minutes; bound idle reads instead.
                None => builder.read_timeout(settings.timeout).gzip(true),
            }
            .build()
            .map_err(|_| ApiError::internal())
        };
        Ok(Self {
            path: directory.join(STORE),
            auth_client: build(Some(Duration::from_secs(45)))?,
            client: build(None)?,
            settings,
            allowed_workspaces,
            gate: tokio::sync::Mutex::new(()),
            health: std::sync::Mutex::new(Health::default()),
            catalog_cache: tokio::sync::Mutex::new(None),
        })
    }
    pub fn synthetic(&self) -> bool {
        self.settings.synthetic
    }

    pub(crate) fn begin(&self) -> Result<Pending, ApiError> {
        let verifier = random(64)?;
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let state = random(32)?;
        let mut url = self
            .settings
            .issuer
            .join("/oauth/authorize")
            .map_err(|_| ApiError::internal())?;
        {
            let mut query = url.query_pairs_mut();
            query
                .append_pair("response_type", "code")
                .append_pair("client_id", CLIENT_ID)
                .append_pair("redirect_uri", REDIRECT_URI)
                .append_pair("code_challenge", &challenge)
                .append_pair("code_challenge_method", "S256")
                .append_pair("state", &state)
                .append_pair("scope", SCOPE)
                .append_pair("id_token_add_organizations", "true")
                .append_pair("codex_cli_simplified_flow", "true")
                .append_pair("originator", "codex_cli_rs");
            if !self.allowed_workspaces.is_empty() {
                query.append_pair("allowed_workspace_id", &self.allowed_workspaces.join(","));
            }
        }
        Ok(Pending {
            url: url.into(),
            verifier,
        })
    }

    /// Exchanges a code exactly once. Error codes are safe for the console; provider
    /// response bodies are never surfaced because they may echo credential material.
    pub(crate) async fn exchange(
        &self,
        pending: &Pending,
        code: &str,
    ) -> Result<Tokens, &'static str> {
        let response = self
            .auth_client
            .post(
                self.settings
                    .token_url()
                    .map_err(|_| "token_exchange_failed")?,
            )
            .form(&[
                ("grant_type", "authorization_code"),
                ("client_id", CLIENT_ID),
                ("code", code),
                ("redirect_uri", REDIRECT_URI),
                ("code_verifier", pending.verifier.as_str()),
            ])
            .send()
            .await
            .map_err(|_| "token_exchange_failed")?;
        if !response.status().is_success() {
            return Err("token_exchange_rejected");
        }
        let value = read_json(response)
            .await
            .map_err(|_| "token_exchange_failed")?;
        let field = |name: &str| {
            value[name]
                .as_str()
                .filter(|s| valid_token(s))
                .map(str::to_owned)
                .ok_or("token_exchange_invalid")
        };
        let tokens = Tokens {
            id_token: field("id_token")?,
            access_token: field("access_token")?,
            refresh_token: field("refresh_token")?,
        };
        let auth = claims(&tokens.id_token).ok_or("token_exchange_invalid")?[AUTH_CLAIM].clone();
        let account = auth["chatgpt_account_id"]
            .as_str()
            .filter(|s| valid_token(s))
            .ok_or("chatgpt_account_missing")?;
        if auth["chatgpt_account_is_fedramp"].as_bool() == Some(true) {
            return Err("fedramp_unsupported");
        }
        if !self.allowed_workspaces.is_empty()
            && !self.allowed_workspaces.iter().any(|id| id == account)
        {
            return Err("workspace_not_allowed");
        }
        Ok(tokens)
    }

    /// Publishes exchanged tokens. Callers hold `gate`.
    pub(crate) fn install_locked(&self, tokens: Tokens) -> Result<(), ApiError> {
        let document = record(
            &tokens.id_token,
            &tokens.access_token,
            &tokens.refresh_token,
        )?;
        atomic_json(&self.path, &document)?;
        *self.health.lock().map_err(|_| ApiError::internal())? = Health::default();
        Ok(())
    }
    pub(crate) async fn disconnect(&self) -> Result<(), ApiError> {
        let _guard = self.gate.lock().await;
        self.disconnect_locked()
    }
    pub(crate) fn disconnect_locked(&self) -> Result<(), ApiError> {
        match std::fs::remove_file(&self.path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(ApiError::internal()),
        }
        *self.health.lock().map_err(|_| ApiError::internal())? = Health::default();
        Ok(())
    }

    fn load(&self) -> Result<Value, ApiError> {
        let parent = self.path.parent().ok_or_else(ApiError::internal)?;
        let info =
            std::fs::symlink_metadata(parent).map_err(|_| auth_error("upstream_auth_missing"))?;
        private_file(&self.path, info.uid())?;
        let value: Value = serde_json::from_str(&bounded_file(&self.path, MAX_STORE)?)
            .map_err(|_| auth_error("upstream_auth_invalid"))?;
        if value["billing_mode"] != BILLING_MODE
            || value.get("openai_api_key").is_some()
            || ["access_token", "refresh_token", "id_token", "account_id"]
                .iter()
                .any(|f| !value[*f].as_str().is_some_and(valid_token))
        {
            return Err(auth_error("upstream_auth_invalid"));
        }
        Ok(value)
    }
    fn stale(value: &Value) -> bool {
        let now = chrono::Utc::now().timestamp();
        let expiring = value["expires_at"]
            .as_i64()
            .is_some_and(|exp| exp <= now + RENEW_BEFORE);
        let old = value["last_refresh"]
            .as_i64()
            .is_none_or(|at| at <= now - MAX_AGE_DAYS * 86400);
        expiring || old
    }

    /// Single-flight renewal. `force` bypasses freshness and failure backoff.
    pub(crate) async fn renew(&self, force: bool) -> Result<(), ApiError> {
        let _guard = self.gate.lock().await;
        let current = self.load()?;
        if !force && !Self::stale(&current) {
            return Ok(());
        }
        {
            let health = self.health.lock().map_err(|_| ApiError::internal())?;
            if health.last_error == Some("upstream_auth_reauthentication_required") {
                return Err(auth_error("upstream_auth_reauthentication_required"));
            }
            if !force && health.retry_after.is_some_and(|t| t > Instant::now()) {
                return Err(auth_error("upstream_auth_refresh_failed"));
            }
        }
        let result = self.refresh_locked(&current).await;
        let mut health = self.health.lock().map_err(|_| ApiError::internal())?;
        health.last_error = result.as_ref().err().map(|e| e.1);
        health.retry_after = result
            .as_ref()
            .err()
            .map(|_| Instant::now() + Duration::from_secs(60));
        result
    }
    async fn refresh_locked(&self, current: &Value) -> Result<(), ApiError> {
        let refresh = current["refresh_token"]
            .as_str()
            .ok_or_else(|| auth_error("upstream_auth_invalid"))?;
        // codex-rs/login auth/manager.rs: JSON refresh grant with the Codex client ID.
        let response = self
            .auth_client
            .post(self.settings.token_url()?)
            .json(&json!({"client_id":CLIENT_ID,"grant_type":"refresh_token","refresh_token":refresh}))
            .send()
            .await
            .map_err(|_| auth_error("upstream_auth_refresh_failed"))?;
        let status = response.status();
        if !status.is_success() {
            let detail = read_json(response).await.unwrap_or(Value::Null);
            let code = detail["error"]
                .as_str()
                .or_else(|| detail["error"]["code"].as_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            let permanent = status == reqwest::StatusCode::UNAUTHORIZED
                || (status == reqwest::StatusCode::BAD_REQUEST && code == "invalid_grant")
                || matches!(
                    code.as_str(),
                    "refresh_token_expired" | "refresh_token_reused" | "refresh_token_invalidated"
                );
            return Err(auth_error(if permanent {
                "upstream_auth_reauthentication_required"
            } else {
                "upstream_auth_refresh_failed"
            }));
        }
        let value = read_json(response)
            .await
            .map_err(|_| auth_error("upstream_auth_refresh_failed"))?;
        let rotated = |name: &str| -> Result<String, ApiError> {
            match value.get(name) {
                None | Some(Value::Null) => Ok(current[name].as_str().unwrap_or_default().into()),
                Some(v) => v
                    .as_str()
                    .filter(|s| valid_token(s))
                    .map(str::to_owned)
                    .ok_or_else(|| auth_error("upstream_auth_invalid")),
            }
        };
        let access = value["access_token"]
            .as_str()
            .filter(|s| valid_token(s))
            .ok_or_else(|| auth_error("upstream_auth_invalid"))?;
        let document = record(&rotated("id_token")?, access, &rotated("refresh_token")?)?;
        if document["account_id"] != current["account_id"] {
            return Err(auth_error("upstream_auth_account_changed"));
        }
        atomic_json(&self.path, &document)
    }

    async fn access(&self) -> Result<(String, String), ApiError> {
        self.renew(false).await?;
        let value = self.load()?;
        if value["expires_at"]
            .as_i64()
            .is_some_and(|exp| exp <= chrono::Utc::now().timestamp())
        {
            return Err(auth_error("upstream_auth_expired"));
        }
        Ok((
            value["access_token"].as_str().unwrap_or_default().into(),
            value["account_id"].as_str().unwrap_or_default().into(),
        ))
    }

    pub async fn status(&self) -> Value {
        let health = self
            .health
            .lock()
            .map(|h| (h.last_error, h.rate_limits.clone()))
            .unwrap_or_default();
        let mut status = json!({"mode":"chatgpt-oauth","billing_mode":BILLING_MODE,"managed":true,"refresh_owner":"relay","last_error":health.0,"rate_limits":health.1});
        match self.load() {
            Ok(value) => {
                let now = chrono::Utc::now().timestamp();
                let identity =
                    claims(value["id_token"].as_str().unwrap_or_default()).unwrap_or(Value::Null);
                let auth = &identity[AUTH_CLAIM];
                // An expired access token is renewed on demand; only a rejected refresh
                // token requires another browser login.
                status["state"] = json!(if health.0
                    == Some("upstream_auth_reauthentication_required")
                {
                    "needs_login"
                } else if value["expires_at"].as_i64().is_some_and(|e| e <= now) {
                    "refresh_pending"
                } else {
                    "ready"
                });
                let time = |field: &str| {
                    value[field]
                        .as_i64()
                        .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
                        .map(|t| t.to_rfc3339())
                };
                status["expires_at"] = json!(time("expires_at"));
                status["last_refresh"] = json!(time("last_refresh"));
                status["identity"] = json!({
                    "email": safe_text(identity["email"].as_str().or_else(|| identity[PROFILE_CLAIM]["email"].as_str()), 320),
                    "plan_type": safe_text(auth["chatgpt_plan_type"].as_str(), 64),
                    "chatgpt_account_id": safe_text(value["account_id"].as_str(), 200),
                });
            }
            Err(_) => status["state"] = json!("needs_login"),
        }
        status
    }

    fn observe_limits(&self, headers: &reqwest::header::HeaderMap) {
        let mut limits = serde_json::Map::new();
        for (name, value) in headers {
            let name = name.as_str();
            if limits.len() < 32
                && name.starts_with("x-codex-")
                && ["primary", "secondary", "credits", "active-limit", "plan"]
                    .iter()
                    .any(|part| name.contains(part))
                && let Some(value) = safe_text(value.to_str().ok(), 64)
            {
                limits.insert(name.into(), value.into());
            }
        }
        if !limits.is_empty() {
            limits.insert("observed_at".into(), chrono::Utc::now().to_rfc3339().into());
            if let Ok(mut health) = self.health.lock() {
                health.rate_limits = Some(Value::Object(limits));
            }
        }
    }

    async fn request(
        &self,
        method: reqwest::Method,
        url: Url,
        headers: &HeaderMap,
        body: Option<Bytes>,
    ) -> Result<reqwest::Response, ApiError> {
        let mut retried = false;
        loop {
            let (token, account) = self.access().await?;
            let mut request = self
                .client
                .request(method.clone(), url.clone())
                .bearer_auth(&token)
                .header("chatgpt-account-id", &account);
            for name in FORWARDED {
                if let Some(value) = headers.get(*name) {
                    request = request.header(*name, value);
                }
            }
            for (name, value) in headers {
                if name.as_str().starts_with("x-codex-") && value.len() <= 4096 {
                    request = request.header(name, value);
                }
            }
            if let Some(body) = &body {
                request = request
                    .header("content-type", "application/json")
                    .body(body.clone());
            }
            let response = request.send().await.map_err(|error| {
                if error.is_timeout() {
                    ApiError(
                        StatusCode::GATEWAY_TIMEOUT,
                        "timeout_error",
                        "Upstream timed out",
                    )
                } else {
                    ApiError(
                        StatusCode::BAD_GATEWAY,
                        "upstream_connection_error",
                        "Upstream connection failed",
                    )
                }
            })?;
            // A 401 rejects the request before processing; renew once and resend.
            if response.status() == reqwest::StatusCode::UNAUTHORIZED && !retried {
                retried = true;
                drop(response);
                self.renew(true).await?;
                continue;
            }
            self.observe_limits(response.headers());
            return Ok(response);
        }
    }

    async fn raw_catalog(&self) -> Result<Value, ApiError> {
        let mut cache = self.catalog_cache.lock().await;
        if let Some((at, value)) = cache.as_ref()
            && at.elapsed() < Duration::from_secs(60)
        {
            return Ok(value.clone());
        }
        let unavailable = || {
            ApiError(
                StatusCode::SERVICE_UNAVAILABLE,
                "upstream_catalogue_unavailable",
                "Upstream model catalog unavailable",
            )
        };
        let mut url = self.settings.url("models")?;
        url.query_pairs_mut()
            .append_pair("client_version", &self.settings.client_version);
        let response = tokio::time::timeout(
            Duration::from_secs(10),
            self.request(reqwest::Method::GET, url, &HeaderMap::new(), None),
        )
        .await
        .map_err(|_| unavailable())??;
        if !response.status().is_success() {
            return Err(unavailable());
        }
        let value = read_json(response).await.map_err(|_| unavailable())?;
        if !value["models"].is_array() {
            return Err(unavailable());
        }
        *cache = Some((Instant::now(), value.clone()));
        Ok(value)
    }
    pub async fn clear_catalog(&self) {
        *self.catalog_cache.lock().await = None;
    }
    /// Upstream catalog as relay inventory metadata (slug, display name).
    pub async fn catalog(&self) -> Result<Vec<CatalogModel>, ApiError> {
        let value = self.raw_catalog().await?;
        let mut models = Vec::new();
        for entry in value["models"].as_array().into_iter().flatten().take(1000) {
            let Some(slug) = entry["slug"]
                .as_str()
                .filter(|s| crate::model_policy::valid_id(s))
            else {
                continue;
            };
            let model = CatalogModel {
                id: slug.into(),
                display_name: safe_text(entry["display_name"].as_str(), 200)
                    .unwrap_or_else(|| slug.into()),
                created_at: String::new(),
                max_input_tokens: entry["context_window"].as_u64(),
                max_tokens: None,
                line: None,
                lifecycle: Some("active".into()),
            };
            if model.validate() && !models.iter().any(|m: &CatalogModel| m.id == model.id) {
                models.push(model);
            }
        }
        Ok(models)
    }
}

fn record(id_token: &str, access: &str, refresh: &str) -> Result<Value, ApiError> {
    let identity = claims(id_token).ok_or_else(|| auth_error("upstream_auth_invalid"))?;
    let account = identity[AUTH_CLAIM]["chatgpt_account_id"]
        .as_str()
        .filter(|s| valid_token(s))
        .ok_or_else(|| auth_error("upstream_auth_invalid"))?;
    let expires = claims(access).and_then(|c| c["exp"].as_i64());
    Ok(json!({
        "billing_mode": BILLING_MODE,
        "client_id": CLIENT_ID,
        "id_token": id_token,
        "access_token": access,
        "refresh_token": refresh,
        "account_id": account,
        "expires_at": expires,
        "last_refresh": chrono::Utc::now().timestamp(),
    }))
}
async fn read_json(mut response: reqwest::Response) -> Result<Value, ()> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| ())? {
        if bytes.len() + chunk.len() > 4 * 1024 * 1024 {
            return Err(());
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| ())
}

/// OpenAI usage counts cached prompt tokens inside `input_tokens`. Store them as the
/// relay's existing uncached/cache-read split so totals stay comparable across providers.
pub(crate) fn usage(value: &Value) -> Option<Value> {
    let input = value.get("input_tokens")?.as_u64()?;
    let cached = value
        .pointer("/input_tokens_details/cached_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .min(input);
    let mut usage = json!({
        "input_tokens": input - cached,
        "cache_read_input_tokens": cached,
        "cache_creation_input_tokens": 0,
    });
    if let Some(output) = value.get("output_tokens").and_then(Value::as_u64) {
        usage["output_tokens"] = output.into();
    }
    if let Some(reasoning) = value
        .pointer("/output_tokens_details/reasoning_tokens")
        .and_then(Value::as_u64)
    {
        usage["reasoning_output_tokens"] = reasoning.into();
    }
    Some(usage)
}
fn observe(life: &mut Lifecycle, value: &Value, sequence: u32, source: &'static str) -> bool {
    let response = value.get("response").unwrap_or(value);
    if let Some(id) = response["id"].as_str().filter(|id| {
        id.starts_with("resp_")
            && id.len() <= 200
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    }) {
        life.record.upstream_message_id = Some(id.into());
    }
    if let Some(usage) = response.get("usage").and_then(usage) {
        life.record.merge_usage(&usage);
        life.store.event(&life.record, sequence, source);
    }
    if let Some(status) = response["status"].as_str()
        && ["completed", "incomplete", "failed", "cancelled"].contains(&status)
    {
        life.record.stop_reason = Some(status.into());
    }
    life.store.request(&life.record);
    matches!(
        value["type"].as_str(),
        Some(
            "response.completed" | "response.incomplete" | "response.failed" | "response.cancelled"
        )
    )
}

fn denied() -> ApiError {
    ApiError(
        StatusCode::FORBIDDEN,
        "permission_error",
        "Model access denied",
    )
}

/// `POST /codex/responses`: Codex Responses passthrough for relay-authenticated clients.
pub(crate) async fn responses(
    State(app): State<App>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<Response, ApiError> {
    if headers
        .get("content-encoding")
        .is_some_and(|v| v.as_bytes() != b"identity")
    {
        return Err(ApiError::bad("Compressed request bodies are not supported"));
    }
    let body: Value =
        serde_json::from_slice(&bytes).map_err(|_| ApiError::bad("Invalid JSON body"))?;
    let model = body
        .get("model")
        .and_then(Value::as_str)
        .filter(|m| crate::model_policy::valid_id(m))
        .ok_or_else(|| ApiError::bad("Expected model"))?
        .to_owned();
    let streaming = match body.get("stream") {
        None => false,
        Some(v) => v
            .as_bool()
            .ok_or_else(|| ApiError::bad("Expected boolean stream"))?,
    };
    let (app, key, identity) = crate::projects::authenticate_model(app, &headers, &model).await?;
    if let Some(reason) = crate::models::denial_reason(&app, &key, &model) {
        let mut response = denied().into_response();
        response.extensions_mut().insert(crate::Denial(reason));
        return Ok(response);
    }
    let Backend::Codex(codex) = &app.backend else {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "invalid_request_error",
            "This model is not routed to an OpenAI Codex account",
        ));
    };
    let window = app
        .inventory
        .as_ref()
        .and_then(|i| i.catalog().into_iter().find(|m| m.id == model))
        .and_then(|m| m.max_input_tokens);
    let mut record = crate::telemetry::Record::new(
        &model,
        if streaming {
            "stream_generation"
        } else {
            "generation"
        },
        identity,
        &body,
        bytes.len(),
        None,
        window,
    );
    if window.is_some() {
        record.context["window_source"] = json!("upstream models API");
    }
    record.client_api = "codex-responses".into();
    record.backend = app.backend.name().into();
    record.synthetic = codex.synthetic();
    record.upstream_auth = "chatgpt-oauth".into();
    record.requested_max_tokens = body.get("max_output_tokens").and_then(Value::as_u64);
    record.message_count = body
        .get("input")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    record.usage_source = "upstream usage not yet observed".into();
    let mut life = Lifecycle::new(app.store.clone(), record);
    let id = life.record.request_id.clone();
    let url = codex.settings.url("responses")?;
    let upstream = match codex
        .request(reqwest::Method::POST, url, &headers, Some(bytes))
        .await
    {
        Ok(response) => response,
        Err(error) => {
            life.fail(error.0.as_u16(), error.1);
            return Err(error);
        }
    };
    let mut response = forward(upstream, life, streaming)
        .await
        .unwrap_or_else(IntoResponse::into_response);
    response.headers_mut().insert(
        "x-request-id",
        id.parse().map_err(|_| ApiError::internal())?,
    );
    Ok(response)
}

async fn forward(
    mut upstream: reqwest::Response,
    mut life: Lifecycle,
    streaming: bool,
) -> Result<Response, ApiError> {
    let status = upstream.status();
    life.record.http_status = status.as_u16();
    life.record.upstream_request_id = upstream
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .filter(|v| {
            v.len() <= 200
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
        .map(str::to_owned);
    let mut headers = HeaderMap::new();
    for (name, value) in upstream.headers() {
        let keep = ["content-type", "retry-after"].contains(&name.as_str())
            || name.as_str().starts_with("x-codex-");
        if keep && let Ok(name) = HeaderName::from_bytes(name.as_str().as_bytes()) {
            headers.insert(
                name,
                HeaderValue::from_bytes(value.as_bytes()).map_err(|_| ApiError::internal())?,
            );
        }
    }
    let sse = upstream
        .headers()
        .get("content-type")
        .and_then(|h| h.to_str().ok())
        .map_or(streaming, |s| s.starts_with("text/event-stream"));
    if status.is_success() && sse {
        headers
            .entry(axum::http::header::CONTENT_TYPE)
            .or_insert(HeaderValue::from_static("text/event-stream"));
        life.record.usage_source = "response.completed.response.usage".into();
        let stream = Box::pin(upstream.bytes_stream());
        let observed = futures_util::stream::unfold(
            (stream, life, Observer::default(), 0u32, false),
            |(mut stream, mut life, mut observer, mut sequence, failed)| async move {
                if failed {
                    return None;
                }
                match stream.next().await {
                    Some(Ok(bytes)) => {
                        let mut terminal = None;
                        observer.feed(&bytes, |value| {
                            if life.record.first_event_ms.is_none() {
                                life.record.first_event_ms =
                                    Some(life.start.elapsed().as_millis() as u64);
                            }
                            if observe(&mut life, &value, sequence, "SSE usage snapshot") {
                                terminal = value["type"].as_str().map(str::to_owned);
                            }
                            if value["type"] == "error" {
                                terminal = Some("error".into());
                            }
                            sequence = sequence.saturating_add(1);
                        });
                        if let Some(error) = observer.error {
                            life.record.observation_error = Some(error.into());
                            life.store.request(&life.record);
                        }
                        match terminal.as_deref() {
                            Some("response.completed" | "response.incomplete")
                                if !life.finished =>
                            {
                                life.finish()
                            }
                            Some("response.failed" | "response.cancelled" | "error")
                                if !life.finished =>
                            {
                                life.fail(life.record.http_status, "upstream_response_failed")
                            }
                            _ => {}
                        }
                        Some((
                            Ok::<_, std::io::Error>(bytes),
                            (stream, life, observer, sequence, false),
                        ))
                    }
                    Some(Err(error)) => {
                        let kind = if error.is_timeout() {
                            "timeout_error"
                        } else {
                            "upstream_stream_error"
                        };
                        life.fail(life.record.http_status, kind);
                        Some((
                            Err(std::io::Error::other("Upstream stream failed")),
                            (stream, life, observer, sequence, true),
                        ))
                    }
                    None => {
                        if !life.finished {
                            life.record.observation_error = Some(
                                if observer.has_pending() {
                                    "incomplete_sse_event"
                                } else {
                                    "missing_response_completed"
                                }
                                .into(),
                            );
                            life.fail(life.record.http_status, "incomplete_upstream_stream");
                        }
                        None
                    }
                }
            },
        );
        return Ok((status, headers, Body::from_stream(observed)).into_response());
    }
    if streaming && status.is_success() {
        // Media type only (no parameters, no body) so operators can see what came back.
        let media = upstream
            .headers()
            .get("content-type")
            .and_then(|h| h.to_str().ok())
            .map(|s| {
                s.split(';')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase()
            })
            .filter(|s| {
                s.len() <= 100
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"/.+-".contains(&b))
            });
        crate::logging::emit(
            "warn",
            "codex_unexpected_content_type",
            json!({"request_id":life.record.request_id,"http_status":status.as_u16(),
                "content_type":media,"codex_headers":upstream.headers().keys().any(|k| k.as_str().starts_with("x-codex-"))}),
        );
        life.fail(502, "invalid_upstream_content_type");
        return Err(ApiError(
            StatusCode::BAD_GATEWAY,
            "api_error",
            "Expected upstream SSE response",
        ));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = upstream.chunk().await.map_err(|_| {
        ApiError(
            StatusCode::BAD_GATEWAY,
            "api_error",
            "Upstream response read failed",
        )
    })? {
        if bytes.len() + chunk.len() > 8 * 1024 * 1024 {
            life.fail(502, "upstream_response_too_large");
            return Err(ApiError(
                StatusCode::BAD_GATEWAY,
                "api_error",
                "Upstream response too large",
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    if status.is_success() {
        life.record.usage_source = "response.usage".into();
        if let Ok(value) = serde_json::from_slice::<Value>(&bytes) {
            observe(&mut life, &value, 0, "response.usage");
        }
        life.finish();
    } else {
        life.fail(
            status.as_u16(),
            match status.as_u16() {
                401 | 403 => "upstream_auth_error",
                429 => "rate_limit_error",
                _ => "upstream_http_error",
            },
        );
    }
    Ok((status, headers, bytes).into_response())
}

/// `GET /codex/models`: the Codex-format catalog of every OpenAI Codex account the
/// caller's project routes to, filtered by routing, project policy and token grants.
pub(crate) async fn models(
    State(app): State<App>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let (app, key, _) = crate::projects::authenticate(app, &headers).await?;
    let context = app.routing.clone().ok_or_else(ApiError::internal)?;
    let mut entries = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for target in context.targets.values() {
        let Some(Backend::Codex(codex)) = &target.backend else {
            continue;
        };
        let catalog = codex.raw_catalog().await?;
        for entry in catalog["models"].as_array().into_iter().flatten() {
            let Some(slug) = entry["slug"].as_str() else {
                continue;
            };
            if context
                .target(slug)
                .and_then(|t| t.backend.as_ref())
                .is_some_and(
                    |b| matches!(b, Backend::Codex(c) if std::ptr::eq(c.as_ref(), codex.as_ref())),
                )
                && crate::models::permitted(&app, &key, slug)
                && seen.insert(slug.to_owned())
            {
                entries.push(entry.clone());
            }
        }
    }
    Ok(Json(json!({"models": entries})))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callback_parsing_accepts_pasted_forms_and_rejects_others() {
        for input in [
            "http://127.0.0.1:1455/auth/callback?code=abc&state=xyz",
            "http://localhost:1455/auth/callback?code=abc&state=xyz.onboarding_entrypoint=life_sciences",
            "code=abc&state=xyz",
            "scope=openid&code=abc&state=xyz",
        ] {
            match parse_callback(input).unwrap() {
                Callback::Code { code, state } => {
                    assert_eq!((code.as_str(), state.as_str()), ("abc", "xyz"))
                }
                Callback::Denied => panic!("unexpected denial"),
            }
        }
        assert!(matches!(
            parse_callback("http://127.0.0.1:1455/auth/callback?error=access_denied&state=x")
                .unwrap(),
            Callback::Denied
        ));
        for input in [
            "abc",
            "https://evil.example/auth/callback?code=a&state=b",
            "http://127.0.0.1:1455/other?code=a&state=b",
            "http://127.0.0.1:1455/auth/callback?code=a",
        ] {
            assert!(parse_callback(input).is_err(), "{input}");
        }
    }

    #[test]
    fn authorize_url_matches_codex_cli_and_hides_verifier() {
        let dir = tempfile::tempdir().unwrap();
        let settings = Settings::new(
            "https://auth.openai.com",
            "https://chatgpt.com/backend-api/codex",
            "0.172.0",
            false,
            Duration::from_secs(5),
        )
        .unwrap();
        let codex = Codex::new(dir.path(), settings, vec!["ws-1".into()]).unwrap();
        let pending = codex.begin().unwrap();
        let url = Url::parse(&pending.url).unwrap();
        assert_eq!(
            url.as_str().split('?').next(),
            Some("https://auth.openai.com/oauth/authorize")
        );
        let q: std::collections::BTreeMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(q["client_id"], CLIENT_ID);
        assert_eq!(q["redirect_uri"], REDIRECT_URI);
        assert_eq!(q["code_challenge_method"], "S256");
        assert!(q["state"].len() >= 43);
        assert_eq!(q["allowed_workspace_id"], "ws-1");
        assert_eq!(
            q["code_challenge"],
            URL_SAFE_NO_PAD.encode(Sha256::digest(pending.verifier.as_bytes()))
        );
        assert!(!pending.url.contains(&pending.verifier));
        assert!(
            Settings::new(
                "http://auth.openai.com",
                "https://x",
                "1",
                false,
                Duration::from_secs(1)
            )
            .is_err()
        );
        assert!(
            Settings::new(
                "https://a/path",
                "https://x",
                "1",
                false,
                Duration::from_secs(1)
            )
            .is_err()
        );
    }

    #[test]
    fn usage_splits_cached_input() {
        let usage = usage(&json!({"input_tokens":100,"input_tokens_details":{"cached_tokens":30},"output_tokens":7,"output_tokens_details":{"reasoning_tokens":5},"total_tokens":107})).unwrap();
        assert_eq!(
            usage,
            json!({"input_tokens":70,"cache_read_input_tokens":30,"cache_creation_input_tokens":0,"output_tokens":7,"reasoning_output_tokens":5})
        );
    }
}
