use reqwest::StatusCode;
use serde_json::Value;
use thiserror::Error;

/// Exits without a message because a child process, remote shell or signal already chose the code.
#[derive(Debug, Error)]
#[error("exited with status {0}")]
pub struct SilentExit(pub i32);

/// A failure response from the Fetan API.
#[derive(Debug, Error)]
#[error("{message}")]
pub struct ApiError {
    pub message: String,
    /// OAuth error code, such as `authorization_pending`.
    pub code: Option<String>,
}

impl ApiError {
    pub fn new(status: StatusCode, body: &[u8]) -> Self {
        let body: Value = serde_json::from_slice(body).unwrap_or_default();
        let message = body["message"]
            .as_str()
            .or(body["error_description"].as_str())
            .map_or_else(
                || format!("Request failed with status {}.", status.as_u16()),
                str::to_owned,
            );
        Self {
            message,
            code: body["error"].as_str().map(str::to_owned),
        }
    }
}
