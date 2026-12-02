//! PostHog client for Laravel for Rust: event capture (single and batch), identify, alias,
//! feature flags, and the project API (persons, HogQL, insights, session recordings).

use std::fmt;
use std::time::Duration;

use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;
use laravel::http::client::{self, PendingRequest};
use serde_json::{Map, Value, json};

/// Package config, read from `POSTHOG_*` env vars.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostHogConfig {
    /// `POSTHOG_HOST`, default `https://app.posthog.com`.
    pub host: String,
    /// Public project key, for capture and flags. `POSTHOG_PROJECT_API_KEY`.
    pub project_api_key: String,
    /// Personal API key, for the project API. `POSTHOG_PERSONAL_API_KEY`.
    pub personal_api_key: String,
    /// `POSTHOG_PROJECT_ID`.
    pub project_id: String,
    /// `POSTHOG_TIMEOUT` in seconds, default 10.
    pub timeout: Duration,
}

impl Default for PostHogConfig {
    fn default() -> Self {
        Self {
            host: "https://app.posthog.com".into(),
            project_api_key: String::new(),
            personal_api_key: String::new(),
            project_id: String::new(),
            timeout: Duration::from_secs(10),
        }
    }
}

/// A failed call.
#[derive(Debug)]
pub enum PostHogError {
    /// PostHog answered with an error status. `message` comes from `detail`, `message` or
    /// `error`; `body` is the whole JSON body.
    Api {
        status: u16,
        message: String,
        body: Value,
    },
    Http(client::Error),
}

impl fmt::Display for PostHogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Api { message, .. } => f.write_str(message),
            Self::Http(error) => write!(f, "PostHog request failed: {error}"),
        }
    }
}

impl std::error::Error for PostHogError {}

pub type Result<T> = std::result::Result<T, PostHogError>;

/// PostHog client.
#[derive(Debug, Clone, Default)]
pub struct PostHog {
    config: PostHogConfig,
}

#[allow(clippy::missing_errors_doc)]
impl PostHog {
    #[must_use]
    pub fn new(config: PostHogConfig) -> Self {
        Self { config }
    }

    fn http(&self) -> PendingRequest {
        PendingRequest::new()
            .base_url(self.config.host.trim_end_matches('/'))
            .timeout(self.config.timeout)
            .accept_json()
    }

    fn project_path(&self, path: &str) -> String {
        format!(
            "/api/projects/{}/{}",
            self.config.project_id,
            path.trim_start_matches('/')
        )
    }

    async fn send(request: PendingRequest) -> Result<Value> {
        let response = request.send().await.map_err(PostHogError::Http)?;
        let body: Value = response.json().unwrap_or(Value::Null);
        if response.failed() {
            let status = response.status().as_u16();
            let message = ["detail", "message", "error"]
                .iter()
                .find_map(|key| body[key].as_str())
                .map_or_else(
                    || format!("PostHog API error (HTTP {status})."),
                    str::to_owned,
                );
            return Err(PostHogError::Api {
                status,
                message,
                body,
            });
        }
        Ok(body)
    }

    /// Public ingestion endpoint; adds the project `api_key` to the body.
    pub async fn ingest(&self, path: &str, body: Map<String, Value>) -> Result<Value> {
        let mut data = Map::new();
        data.insert("api_key".into(), self.config.project_api_key.clone().into());
        data.extend(body);
        Self::send(self.http().post(path).json(Value::Object(data))).await
    }

    /// Project API `GET`, with the personal API key.
    pub async fn get(&self, path: &str, query: &[(&str, String)]) -> Result<Value> {
        let request = self
            .http()
            .token(&self.config.personal_api_key)
            .get(self.project_path(path))
            .query(query.to_vec());
        Self::send(request).await
    }

    /// Project API `POST`, with the personal API key.
    pub async fn post(&self, path: &str, body: Value) -> Result<Value> {
        let request = self
            .http()
            .token(&self.config.personal_api_key)
            .post(self.project_path(path))
            .json(body);
        Self::send(request).await
    }

    /// Capture one event. `properties` is a JSON object (or null).
    pub async fn capture(
        &self,
        event: &str,
        distinct_id: &str,
        properties: Value,
    ) -> Result<Value> {
        let properties = if properties.is_null() {
            json!({})
        } else {
            properties
        };
        let Value::Object(body) =
            json!({ "event": event, "distinct_id": distinct_id, "properties": properties })
        else {
            unreachable!()
        };
        self.ingest("/capture/", body).await
    }

    /// Capture many events: each one `{event, distinct_id, properties}`.
    pub async fn batch(&self, events: Vec<Value>) -> Result<Value> {
        let mut body = Map::new();
        body.insert("batch".into(), events.into());
        self.ingest("/batch/", body).await
    }

    /// `$set` person properties.
    pub async fn identify(&self, distinct_id: &str, properties: Value) -> Result<Value> {
        self.capture("$identify", distinct_id, json!({ "$set": properties }))
            .await
    }

    pub async fn alias(&self, distinct_id: &str, alias: &str) -> Result<Value> {
        self.capture("$create_alias", distinct_id, json!({ "alias": alias }))
            .await
    }

    /// Every flag for a user: key to `true`/`false` or the variant name.
    pub async fn feature_flags(
        &self,
        distinct_id: &str,
        groups: Option<Value>,
    ) -> Result<Map<String, Value>> {
        let mut body = Map::new();
        body.insert("distinct_id".into(), distinct_id.into());
        if let Some(groups) = groups {
            body.insert("groups".into(), groups);
        }
        let mut response = self.ingest("/decide?v=3", body).await?;
        Ok(match response["featureFlags"].take() {
            Value::Object(flags) => flags,
            _ => Map::new(),
        })
    }

    /// One flag's value, `None` when the user doesn't get it.
    pub async fn feature_flag(
        &self,
        key: &str,
        distinct_id: &str,
        groups: Option<Value>,
    ) -> Result<Option<Value>> {
        Ok(self.feature_flags(distinct_id, groups).await?.remove(key))
    }

    /// `true` for an enabled flag or any variant.
    pub async fn is_feature_enabled(
        &self,
        key: &str,
        distinct_id: &str,
        groups: Option<Value>,
    ) -> Result<bool> {
        Ok(match self.feature_flag(key, distinct_id, groups).await? {
            Some(Value::Bool(on)) => on,
            Some(Value::String(variant)) => !variant.is_empty(),
            _ => false,
        })
    }

    pub async fn persons(&self, distinct_id: Option<&str>) -> Result<Value> {
        let query: Vec<_> = distinct_id
            .map(|id| ("distinct_id", id.to_owned()))
            .into_iter()
            .collect();
        self.get("persons/", &query).await
    }

    /// Run a HogQL query.
    pub async fn query(&self, hogql: &str) -> Result<Value> {
        self.post(
            "query/",
            json!({ "query": { "kind": "HogQLQuery", "query": hogql } }),
        )
        .await
    }

    pub async fn insights(&self, query: &[(&str, String)]) -> Result<Value> {
        self.get("insights/", query).await
    }

    pub async fn session_recordings(&self, query: &[(&str, String)]) -> Result<Value> {
        self.get("session_recordings/", query).await
    }
}

/// Reads `POSTHOG_*` env vars and registers a shared [`PostHog`].
pub struct PostHogServiceProvider;

impl ServiceProvider for PostHogServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        let defaults = PostHogConfig::default();
        let var = |key: &str| env.get::<String>(key).unwrap_or_default();
        config.set(PostHogConfig {
            host: env
                .get::<String>("POSTHOG_HOST")
                .filter(|h| !h.is_empty())
                .unwrap_or(defaults.host),
            project_api_key: var("POSTHOG_PROJECT_API_KEY"),
            personal_api_key: var("POSTHOG_PERSONAL_API_KEY"),
            project_id: var("POSTHOG_PROJECT_ID"),
            timeout: env
                .get::<u64>("POSTHOG_TIMEOUT")
                .map_or(defaults.timeout, Duration::from_secs),
        });
    }

    fn register(&self, app: &mut Registrar) {
        let config = app.config().section::<PostHogConfig>().clone();
        app.instance(PostHog::new(config));
    }
}
