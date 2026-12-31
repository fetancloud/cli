use std::cell::RefCell;
use std::io::SeekFrom;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use reqwest::header::{CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, LOCATION, RANGE};
use reqwest::{RequestBuilder, Response, StatusCode};
use serde::Deserialize;
use serde_json::Value;
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::time::sleep;
use url::Url;

use crate::api::ApiClient;

const CHUNK_SIZE: u64 = 32 * 1024 * 1024;
const RETRY_DELAY: Duration = Duration::from_millis(250);
const MAX_ATTEMPTS: u32 = 5;

/// A config or layer of an image.
#[derive(Debug)]
pub struct Blob {
    pub digest: String,
    pub size: u64,
    pub path: PathBuf,
}

/// Pushes to one repository through the OCI distribution API.
pub struct RegistryClient {
    /// The repository without a tag, such as `registry.fetan.cloud/org/team/app`.
    pub image: String,
    base_url: String,
    token: RefCell<String>,
    api: ApiClient,
    repository_id: String,
    chunk_size: u64,
    retry_delay: Duration,
}

#[derive(Deserialize)]
struct PushToken {
    host: String,
    path: String,
    token: String,
}

/// How far the upload of a blob is.
#[derive(Default)]
struct Upload {
    url: Option<Url>,
    offset: u64,
    /// A request failed, so the registry has to tell how much it received.
    uncertain: bool,
}

enum Failure {
    Temporary(anyhow::Error),
    /// The registry forgot the upload.
    Lost,
    Fatal(anyhow::Error),
}

impl RegistryClient {
    pub async fn connect(api: ApiClient, repository_id: String) -> Result<Self> {
        let PushToken { host, path, token } = push_token(&api, &repository_id).await?;
        Ok(Self {
            image: format!("{host}/{path}"),
            base_url: format!("https://{host}/v2/{path}"),
            token: RefCell::new(token),
            api,
            repository_id,
            chunk_size: CHUNK_SIZE,
            retry_delay: RETRY_DELAY,
        })
    }

    /// Uploads a blob in chunks and returns `false` if the registry already had it.
    pub async fn upload(&self, blob: &Blob, mut on_progress: impl FnMut(u64)) -> Result<bool> {
        let url = format!("{}/blobs/{}", self.base_url, blob.digest);
        let response = self.send(self.api.http.head(url)).await?;
        match response.status() {
            StatusCode::OK => {
                on_progress(blob.size);
                return Ok(false);
            }
            StatusCode::NOT_FOUND => {}
            _ => return Err(refusal(response).await),
        }

        let mut file = File::open(&blob.path).await?;
        let mut upload = Upload::default();
        let mut failures = 0;
        let mut restarted = false;
        loop {
            let offset = upload.offset;
            match self.advance(blob, &mut file, &mut upload).await {
                Ok(true) => return Ok(true),
                Ok(false) => {
                    if upload.offset > offset {
                        failures = 0;
                    }
                }
                Err(Failure::Temporary(err)) => {
                    failures += 1;
                    if failures == MAX_ATTEMPTS {
                        return Err(err.context(format!("Couldn't upload {}", blob.digest)));
                    }
                    sleep(self.retry_delay * 2_u32.pow(failures - 1)).await;
                    upload.uncertain = true;
                }
                Err(Failure::Lost) if restarted => {
                    bail!("The registry lost the upload of {} twice.", blob.digest)
                }
                Err(Failure::Lost) => {
                    restarted = true;
                    upload = Upload::default();
                }
                Err(Failure::Fatal(err)) => return Err(err),
            }
            on_progress(upload.offset);
        }
    }

    /// Takes the next step of an upload and returns whether it was the last one.
    async fn advance(
        &self,
        blob: &Blob,
        file: &mut File,
        upload: &mut Upload,
    ) -> Result<bool, Failure> {
        let http = &self.api.http;
        let Some(url) = upload.url.clone() else {
            let url = format!("{}/blobs/uploads/", self.base_url);
            let response = self.step(http.post(url).header(CONTENT_LENGTH, 0)).await?;
            upload.follow(&response)?;
            return Ok(false);
        };
        if upload.uncertain {
            let response = self.step(http.get(url)).await?;
            upload.follow(&response)?;
            upload.offset = received(&response, upload.offset)?.min(blob.size);
            upload.uncertain = false;
            return Ok(false);
        }
        if upload.offset == blob.size {
            let request = http.put(url).query(&[("digest", &blob.digest)]);
            self.step(request.header(CONTENT_LENGTH, 0)).await?;
            return Ok(true);
        }

        let length = self.chunk_size.min(blob.size - upload.offset);
        let chunk = read_chunk(file, upload.offset, length)
            .await
            .map_err(Failure::Fatal)?;
        let end = upload.offset + length;
        let request = http
            .patch(url)
            .header(CONTENT_TYPE, "application/octet-stream")
            .header(CONTENT_RANGE, format!("{}-{}", upload.offset, end - 1))
            .body(chunk);
        let response = self.step(request).await?;
        upload.follow(&response)?;
        upload.offset = received(&response, end)?.min(blob.size);
        Ok(false)
    }

    pub async fn put_manifest(&self, tag: &str, media_type: &str, manifest: Vec<u8>) -> Result<()> {
        let request = self
            .api
            .http
            .put(format!("{}/manifests/{tag}", self.base_url))
            .header(CONTENT_TYPE, media_type)
            .body(manifest);
        let response = self.send(request).await?;
        if !response.status().is_success() {
            return Err(refusal(response).await);
        }
        Ok(())
    }

    async fn step(&self, request: RequestBuilder) -> Result<Response, Failure> {
        let response = self.send(request).await.map_err(Failure::Temporary)?;
        match response.status() {
            status if status.is_success() => Ok(response),
            StatusCode::NOT_FOUND => Err(Failure::Lost),
            StatusCode::TOO_MANY_REQUESTS | StatusCode::RANGE_NOT_SATISFIABLE => {
                Err(Failure::Temporary(refusal(response).await))
            }
            status if status.is_server_error() => Err(Failure::Temporary(refusal(response).await)),
            _ => Err(Failure::Fatal(refusal(response).await)),
        }
    }

    /// Sends a request, with a new token if the current one has expired.
    async fn send(&self, request: RequestBuilder) -> Result<Response> {
        let retry = request.try_clone().expect("the body is in memory");
        let token = self.token.borrow().clone();
        let response = request.bearer_auth(&token).send().await?;
        if response.status() != StatusCode::UNAUTHORIZED {
            return Ok(response);
        }
        // Another upload may have replaced the token in the meantime.
        if *self.token.borrow() == token {
            let new = push_token(&self.api, &self.repository_id).await?;
            self.token.replace(new.token);
        }
        let token = self.token.borrow().clone();
        Ok(retry.bearer_auth(token).send().await?)
    }
}

impl Upload {
    /// Every response names the URL for the next request.
    fn follow(&mut self, response: &Response) -> Result<(), Failure> {
        if let Some(location) = response.headers().get(LOCATION) {
            let url = location
                .to_str()
                .map_err(anyhow::Error::from)
                .and_then(|location| Ok(response.url().join(location)?))
                .map_err(|err| Failure::Fatal(err.context("The registry sent a bad location")))?;
            self.url = Some(url);
        }
        if self.url.is_none() {
            return Err(Failure::Fatal(anyhow!("The registry sent no location.")));
        }
        Ok(())
    }
}

async fn push_token(api: &ApiClient, repository_id: &str) -> Result<PushToken> {
    api.post(
        &["registry", "repositories", repository_id, "push-token"],
        (),
    )
    .await
}

/// Reads how many bytes the registry has from a `Range` header such as `0-1023`.
fn received(response: &Response, expected: u64) -> Result<u64, Failure> {
    let Some(range) = response.headers().get(RANGE) else {
        return Ok(expected);
    };
    // An empty upload also has the range 0-0.
    if range == "0-0" && expected == 0 {
        return Ok(0);
    }
    range
        .to_str()
        .ok()
        .and_then(|range| range.strip_prefix("0-")?.parse::<u64>().ok())
        .map(|last| last.saturating_add(1))
        .ok_or_else(|| Failure::Fatal(anyhow!("The registry sent a bad range: {range:?}")))
}

async fn read_chunk(file: &mut File, start: u64, length: u64) -> Result<Vec<u8>> {
    file.seek(SeekFrom::Start(start)).await?;
    let mut chunk = vec![0; usize::try_from(length)?];
    file.read_exact(&mut chunk).await?;
    Ok(chunk)
}

async fn refusal(response: Response) -> anyhow::Error {
    let status = response.status().as_u16();
    let body = response.bytes().await.unwrap_or_default();
    let body: Value = serde_json::from_slice(&body).unwrap_or_default();
    match body["errors"][0]["message"].as_str() {
        Some(message) => anyhow!("The registry refused the push: {message}"),
        None => anyhow!("The registry answered with status {status}."),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::json;

    use super::*;
    use crate::test_server::{Reply, Request, TestServer};

    const DATA: &[u8] = b"0123456789abcdefghij";

    /// Stores one blob. `fail` decides what happens to the nth chunk, counted from 1.
    #[derive(Default)]
    struct Registry {
        stored: Vec<u8>,
        sessions: usize,
        chunks: usize,
        fail: Option<(usize, Fault)>,
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Fault {
        Unavailable,
        DropAfterStoring,
        LoseSession,
    }

    impl Registry {
        fn handle(&mut self, request: &Request) -> Reply {
            if request.target == "/v1/registry/repositories/repo_1/push-token" {
                return Reply::json(200, json!({ "host": "h", "path": "p", "token": "fresh" }));
            }
            if request.headers["authorization"] != "Bearer fresh" {
                return Reply::new(401, "");
            }
            match &*request.method {
                "HEAD" => Reply::new(404, ""),
                "POST" => {
                    self.sessions += 1;
                    self.stored.clear();
                    self.reply(202)
                }
                "GET" => self.reply(204),
                "PATCH" => {
                    self.chunks += 1;
                    let fault = self
                        .fail
                        .filter(|(chunk, _)| *chunk == self.chunks)
                        .map(|(_, fault)| fault);
                    match fault {
                        Some(Fault::Unavailable) => return Reply::new(503, ""),
                        Some(Fault::LoseSession) => return Reply::new(404, ""),
                        _ => {}
                    }
                    let start = self.stored.len();
                    self.stored.extend(&request.body);
                    let range = format!("{start}-{}", self.stored.len() - 1);
                    assert_eq!(request.headers["content-range"], range);
                    if fault == Some(Fault::DropAfterStoring) {
                        return Reply::hang_up();
                    }
                    self.reply(202)
                }
                _ => Reply::new(201, ""),
            }
        }

        fn reply(&self, status: u16) -> Reply {
            let last = self.stored.len().saturating_sub(1);
            Reply::new(status, "")
                .header("location", &format!("/upload?session={}", self.sessions))
                .header("range", &format!("0-{last}"))
        }
    }

    async fn upload(registry: Registry, token: &str) -> (Result<bool>, Vec<u64>, TestServer) {
        let registry = Mutex::new(registry);
        let server =
            TestServer::start(move |request| registry.lock().unwrap().handle(request)).await;
        let client = RegistryClient {
            image: String::new(),
            base_url: server.url("/v2/repo"),
            token: RefCell::new(token.to_owned()),
            api: ApiClient::new(&server.url("/v1")).unwrap(),
            repository_id: "repo_1".to_owned(),
            chunk_size: 7,
            retry_delay: Duration::ZERO,
        };
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), DATA).unwrap();
        let blob = Blob {
            digest: "sha256:abc".to_owned(),
            size: DATA.len() as u64,
            path: file.path().to_owned(),
        };
        let mut progress = Vec::new();
        let result = client.upload(&blob, |offset| progress.push(offset)).await;
        (result, progress, server)
    }

    fn methods(server: &TestServer) -> String {
        let requests = server.requests();
        let methods: Vec<_> = requests.iter().map(|request| &*request.method).collect();
        methods.join(" ")
    }

    #[tokio::test]
    async fn uploads_in_chunks() {
        let (result, progress, server) = upload(Registry::default(), "fresh").await;
        assert!(result.unwrap());
        assert_eq!(progress, [0, 7, 14, 20]);
        assert_eq!(methods(&server), "HEAD POST PATCH PATCH PATCH PUT");
        let requests = server.requests();
        assert_eq!(requests[5].target, "/upload?session=1&digest=sha256%3Aabc");
        let sent: Vec<_> = requests[2..5]
            .iter()
            .flat_map(|request| request.body.clone())
            .collect();
        assert_eq!(sent, DATA);
    }

    #[tokio::test]
    async fn recovers_from_failures() {
        for (fault, expected) in [
            (
                Fault::Unavailable,
                "HEAD POST PATCH PATCH GET PATCH PATCH PUT",
            ),
            (
                Fault::DropAfterStoring,
                "HEAD POST PATCH PATCH GET PATCH PUT",
            ),
            (
                Fault::LoseSession,
                "HEAD POST PATCH PATCH POST PATCH PATCH PATCH PUT",
            ),
        ] {
            let registry = Registry {
                fail: Some((2, fault)),
                ..Registry::default()
            };
            let (result, _, server) = upload(registry, "fresh").await;
            assert!(result.unwrap());
            assert_eq!(methods(&server), expected);
        }
    }

    #[tokio::test]
    async fn replaces_an_expired_token_once() {
        let (result, _, server) = upload(Registry::default(), "expired").await;
        assert!(result.unwrap());
        assert_eq!(
            methods(&server),
            "HEAD POST HEAD POST PATCH PATCH PATCH PUT"
        );
    }
}
