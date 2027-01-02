use std::collections::HashMap;

use anyhow::{Context as _, Result, ensure};
use reqwest::header::{CONTENT_LENGTH, CONTENT_TYPE, HeaderMap};
use reqwest::{Client, Method, RequestBuilder, Response, StatusCode};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::fs::File;
use url::Url;

use crate::error::{ApiError, CliError};
use crate::prompt;
use crate::sse::SseReader;

pub const USER_AGENT: &str = concat!("Fetan CLI/", env!("CARGO_PKG_VERSION"));

#[derive(Debug, Clone)]
pub struct ApiClient {
    pub http: Client,
    pub base_url: Url,
    pub token: Option<String>,
    pub team_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Page<T> {
    pub items: Vec<T>,
    next_cursor: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Named {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Region {
    pub id: String,
    pub code: String,
    pub name: String,
    status: String,
}

#[derive(Debug, Deserialize)]
pub struct PresignedUpload {
    url: String,
    headers: HashMap<String, String>,
}

#[derive(Debug, Deserialize)]
pub struct Application {
    pub id: String,
    pub name: String,
    pub status: String,
    pub region_id: String,
    pub application: ApplicationConfig,
    pub workloads: Vec<Workload>,
    pub deployment: Option<Deployment>,
    pub live_deployment_id: Option<String>,
    #[serde(flatten)]
    pub hostnames: Hostnames,
}

#[derive(Debug, Deserialize)]
pub struct Hostnames {
    #[serde(rename = "primary_hostname")]
    pub primary: Option<String>,
    #[serde(rename = "generated_hostname")]
    pub generated: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ApplicationConfig {
    #[serde(rename = "type")]
    pub kind: String,
    pub source: Value,
    pub last_skipped_push: Option<SkippedPush>,
}

#[derive(Debug, Deserialize)]
pub struct SkippedPush {
    pub branch: String,
    pub sha: String,
    pub received_at: String,
    pub reason: String,
}

#[derive(Debug, Deserialize)]
pub struct Workload {
    pub id: String,
    pub name: String,
    pub size: Option<String>,
    pub vcpu: f64,
    pub memory_mb: u64,
    pub min_replicas: u32,
    pub max_replicas: u32,
    pub scale: Value,
}

#[derive(Debug, Deserialize)]
pub struct Deployment {
    pub id: String,
    pub status: String,
    pub error: Option<String>,
    pub cancellation: Option<Cancellation>,
    pub build: Option<Build>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "cause", rename_all = "snake_case")]
pub enum Cancellation {
    User,
    Replacement { replacement: Option<Replacement> },
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Replacement {
    id: String,
    trigger: String,
    commit: Option<Commit>,
}

#[derive(Debug, Deserialize, Serialize)]
struct Commit {
    branch: Option<String>,
    sha: String,
}

impl std::fmt::Display for Cancellation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let next = match self {
            Self::User => return f.write_str("Canceled by user"),
            Self::Replacement { replacement: None } => {
                return f.write_str("Replaced by a newer deployment");
            }
            Self::Replacement {
                replacement: Some(next),
            } => next,
        };
        write!(f, "Replaced by {} · {}", next.id, next.trigger)?;
        if let Some(commit) = &next.commit {
            write!(f, " · ")?;
            if let Some(branch) = &commit.branch {
                write!(f, "{branch}@")?;
            }
            write!(f, "{:.7}", commit.sha)?;
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
pub struct Build {
    pub id: String,
}

impl Hostnames {
    pub fn url(&self) -> Option<String> {
        let hostname = self.primary.as_ref().or(self.generated.as_ref())?;
        Some(format!("https://{hostname}"))
    }
}

impl Application {
    /// Finds a workload, or returns the main one.
    pub fn workload(&self, id_or_name: Option<&str>) -> Result<&Workload> {
        let Some(wanted) = id_or_name else {
            return self
                .workloads
                .first()
                .context("This application has no workloads.");
        };
        self.workloads
            .iter()
            .find(|workload| workload.id == wanted || workload.name == wanted)
            .ok_or_else(|| CliError::NotFound(format!("Workload {wanted}")).into())
    }
}

/// Paths are lists of segments, which are escaped. A query or body of `()` is left out.
impl ApiClient {
    pub fn new(base_url: &str) -> Result<Self> {
        Ok(Self {
            http: Client::builder().user_agent(USER_AGENT).build()?,
            base_url: base_url.parse()?,
            token: None,
            team_id: None,
        })
    }

    pub async fn get<T: DeserializeOwned>(
        &self,
        path: &[&str],
        query: impl Serialize,
    ) -> Result<T> {
        decode(
            self.send(self.request(Method::GET, path).query(&query))
                .await?,
        )
        .await
    }

    /// Reads every page of a list.
    pub async fn get_all<T: DeserializeOwned>(
        &self,
        path: &[&str],
        query: impl Serialize,
    ) -> Result<Vec<T>> {
        let mut items = Vec::new();
        let mut cursor = None;
        loop {
            let request = self
                .request(Method::GET, path)
                .query(&query)
                .query(&[("limit", Some("100")), ("cursor", cursor.as_deref())]);
            let page: Page<T> = decode(self.send(request).await?).await?;
            items.extend(page.items);
            if page.next_cursor.is_none() {
                return Ok(items);
            }
            cursor = page.next_cursor;
        }
    }

    pub async fn stream(&self, path: &[&str], query: impl Serialize) -> Result<SseReader> {
        let request = self.request(Method::GET, path).query(&query);
        Ok(SseReader::new(self.send(request).await?))
    }

    pub async fn post<T: DeserializeOwned>(
        &self,
        path: &[&str],
        body: impl Serialize,
    ) -> Result<T> {
        self.write(Method::POST, path, body).await
    }

    pub async fn put<T: DeserializeOwned>(&self, path: &[&str], body: impl Serialize) -> Result<T> {
        self.write(Method::PUT, path, body).await
    }

    pub async fn patch<T: DeserializeOwned>(
        &self,
        path: &[&str],
        body: impl Serialize,
    ) -> Result<T> {
        self.write(Method::PATCH, path, body).await
    }

    pub async fn delete<T: DeserializeOwned>(&self, path: &[&str]) -> Result<T> {
        self.write(Method::DELETE, path, ()).await
    }

    async fn write<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &[&str],
        body: impl Serialize,
    ) -> Result<T> {
        let mut request = self.request(method, path);
        let body = serde_json::to_vec(&body)?;
        if body != b"null" {
            request = request.header(CONTENT_TYPE, "application/json").body(body);
        }
        decode(self.send(request).await?).await
    }

    /// Uploads a file to a presigned URL, which must never receive the Fetan token.
    pub async fn upload(&self, target: &PresignedUpload, file: File) -> Result<()> {
        self.http
            .put(&target.url)
            .header(CONTENT_LENGTH, file.metadata().await?.len())
            .headers(HeaderMap::try_from(&target.headers)?)
            .body(file)
            .send()
            .await
            .and_then(Response::error_for_status)
            .map_err(reqwest::Error::without_url)
            .context("The upload failed")?;
        Ok(())
    }

    fn request(&self, method: Method, path: &[&str]) -> RequestBuilder {
        let mut url = self.base_url.clone();
        url.path_segments_mut()
            .expect("the API uses HTTP")
            .extend(path);
        let mut request = self.http.request(method, url);
        if let Some(token) = &self.token {
            request = request.bearer_auth(token);
        }
        if let Some(team_id) = &self.team_id {
            request = request.header("fetan-team", team_id);
        }
        request
    }

    async fn send(&self, request: RequestBuilder) -> Result<Response> {
        let response = request.send().await.map_err(|err| -> anyhow::Error {
            if err.is_timeout() {
                return CliError::Timeout.into();
            }
            if err.is_connect() || err.is_request() {
                return CliError::Unreachable.into();
            }
            err.into()
        })?;
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        ensure!(
            status != StatusCode::UNAUTHORIZED || self.token.is_none(),
            CliError::SessionExpired
        );
        Err(ApiError::new(status, &response.bytes().await?).into())
    }
}

async fn decode<T: DeserializeOwned>(response: Response) -> Result<T> {
    let bytes = response.bytes().await?;
    let json = if bytes.is_empty() { b"null" } else { &*bytes };
    serde_json::from_slice(json).context("Fetan sent an unexpected response")
}

/// Picks out the item with an id or name. Ids win over names.
pub fn find<T: DeserializeOwned>(kind: &str, items: &[Value], id_or_name: &str) -> Result<T> {
    let find_by = |field| items.iter().find(|item| item[field] == *id_or_name);
    let item = find_by("id")
        .or_else(|| find_by("name"))
        .ok_or_else(|| CliError::NotFound(format!("{kind} {id_or_name}")))?;
    Ok(T::deserialize(item)?)
}

/// Resolves a region id or code, or asks for one.
pub async fn pick_region(api: &ApiClient, wanted: Option<&str>) -> Result<Region> {
    let mut regions: Vec<Region> = api.get(&["regions"], ()).await?;
    regions.retain(|region| region.status == "active");
    if let Some(wanted) = wanted {
        return regions
            .into_iter()
            .find(|region| region.id == wanted || region.code == wanted)
            .ok_or_else(|| CliError::NotFound(format!("Region {wanted}")).into());
    }
    prompt::pick(
        "Choose a region",
        &regions,
        |region| format!("{} ({})", region.name, region.code),
        "No active regions available.",
        "Multiple regions found. Pass --region <code>.",
    )
    .cloned()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::error::to_json;
    use crate::test_server::{Reply, TestServer};

    async fn client(server: &TestServer) -> ApiClient {
        ApiClient {
            token: Some("tok_1".into()),
            team_id: Some("team_1".into()),
            ..ApiClient::new(&server.url("/v1")).unwrap()
        }
    }

    #[tokio::test]
    async fn sends_credentials_escaped_paths_and_json_bodies() {
        let server = TestServer::start(|_| Reply::json(200, json!({ "id": "x" }))).await;
        let api = client(&server).await;
        let _: Value = api
            .post(&["things", "a/b c"], json!({ "name": "x" }))
            .await
            .unwrap();
        let _: Value = api.post(&["things"], ()).await.unwrap();

        let requests = server.requests();
        assert_eq!(requests[0].target, "/v1/things/a%2Fb%20c");
        assert_eq!(requests[0].headers["authorization"], "Bearer tok_1");
        assert_eq!(requests[0].headers["fetan-team"], "team_1");
        assert_eq!(requests[0].headers["user-agent"], USER_AGENT);
        assert_eq!(requests[0].body, br#"{"name":"x"}"#);
        assert!(requests[1].body.is_empty());
        assert!(!requests[1].headers.contains_key("content-type"));
    }

    #[tokio::test]
    async fn reads_every_page_with_the_same_filters() {
        let server = TestServer::start(|request| {
            let next = (!request.target.contains("cursor=")).then_some("page 2");
            Reply::json(
                200,
                json!({ "items": [request.target], "nextCursor": next }),
            )
        })
        .await;
        let query = [("search", Some("a&b")), ("status", None)];
        let items: Vec<String> = client(&server)
            .await
            .get_all(&["things"], query)
            .await
            .unwrap();
        assert_eq!(
            items,
            [
                "/v1/things?search=a%26b&limit=100",
                "/v1/things?search=a%26b&limit=100&cursor=page+2",
            ]
        );
        let _: Vec<String> = client(&server)
            .await
            .get_all(&["things"], ())
            .await
            .unwrap();
        assert_eq!(server.requests()[2].target, "/v1/things?limit=100");
    }

    #[tokio::test]
    async fn reports_api_failures_with_their_code() {
        let server = TestServer::start(|request| match &*request.target {
            "/v1/empty" => Reply::new(204, ""),
            "/v1/pending" => Reply::json(
                400,
                json!({ "error": "authorization_pending", "error_description": "Not yet" }),
            ),
            "/v1/unauthorized" => Reply::json(401, json!({ "message": "UNAUTHORIZED" })),
            "/v1/forbidden" => {
                Reply::json(403, json!({ "code": "FORBIDDEN", "message": "No access" }))
            }
            "/v1/stale" => Reply::json(
                403,
                json!({
                    "code": "FORBIDDEN",
                    "message": "Your session is too old.",
                    "reason": { "type": "SESSION_NOT_FRESH" },
                }),
            ),
            _ => Reply::new(502, "<html>"),
        })
        .await;
        let api = client(&server).await;
        let nothing: Option<Named> = api.get(&["empty"], ()).await.unwrap();
        assert!(nothing.is_none());

        let err = api.get::<Value>(&["pending"], ()).await.unwrap_err();
        assert_eq!(err.to_string(), "Not yet");
        let err: ApiError = err.downcast().unwrap();
        assert_eq!(err.code.as_deref(), Some("authorization_pending"));

        let err = api.get::<Value>(&["unauthorized"], ()).await.unwrap_err();
        assert_eq!(
            to_json(&err),
            json!({ "error": {
                "code": "session_expired",
                "message": "Your session expired. Run `fetan login`.",
            } })
        );

        let err = api.get::<Value>(&["forbidden"], ()).await.unwrap_err();
        assert_eq!(to_json(&err)["error"]["code"], "forbidden");

        let err = api.get::<Value>(&["stale"], ()).await.unwrap_err();
        let err: ApiError = err.downcast().unwrap();
        assert_eq!(err.code.as_deref(), Some("forbidden"));
        assert_eq!(err.reason.as_deref(), Some("SESSION_NOT_FRESH"));

        let err = api.get::<Value>(&["broken"], ()).await.unwrap_err();
        assert_eq!(err.to_string(), "Request failed with status 502.");
    }
}
