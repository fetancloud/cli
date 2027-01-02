use reqwest::StatusCode;
use serde_json::{Value, json};
use thiserror::Error;

/// Exits without a message because a child process, remote shell or signal already chose the code.
#[derive(Debug, Error)]
#[error("exited with status {0}")]
pub struct SilentExit(pub i32);

/// A failure that scripts and coding agents can tell apart by its code.
#[derive(Debug, Error)]
pub enum CliError {
    #[error("You're not signed in. Run `fetan login`.")]
    NotSignedIn,
    #[error("Your session expired. Run `fetan login`.")]
    SessionExpired,
    #[error(
        "Your session is too old for this action. Run `fetan login` to sign in again, update FETAN_TOKEN, or pass `--reauth` to `fetan tokens create` to approve a new session."
    )]
    ReauthRequired,
    #[error(
        "Your session came from FETAN_TOKEN, which `--reauth` won't replace. Update FETAN_TOKEN with a fresh token, then retry."
    )]
    ReauthEnvToken,
    #[error("This directory isn't linked to an application. Run `fetan link`.")]
    NotLinked,
    #[error("Pass --yes to confirm in non-interactive mode.")]
    ConfirmationRequired,
    #[error("{0}")]
    InputRequired(String),
    #[error("{0} was not found.")]
    NotFound(String),
    #[error("Couldn't reach Fetan. Check your connection.")]
    Unreachable,
    #[error("The request to Fetan timed out.")]
    Timeout,
    #[error("{message}")]
    DeploymentFailed {
        message: String,
        cancellation: Option<crate::api::Cancellation>,
    },
}

impl CliError {
    fn code(&self) -> &'static str {
        match self {
            Self::NotSignedIn => "not_signed_in",
            Self::SessionExpired => "session_expired",
            Self::ReauthRequired | Self::ReauthEnvToken => "reauth_required",
            Self::NotLinked => "not_linked",
            Self::ConfirmationRequired => "confirmation_required",
            Self::InputRequired(_) => "input_required",
            Self::NotFound(_) => "not_found",
            Self::Unreachable => "unreachable",
            Self::Timeout => "timeout",
            Self::DeploymentFailed { .. } => "deployment_failed",
        }
    }
}

/// A failure response from the Fetan API.
#[derive(Debug, Error)]
#[error("{message}")]
pub struct ApiError {
    pub status: StatusCode,
    pub message: String,
    /// Lowercase code, such as `forbidden` or `authorization_pending`.
    pub code: Option<String>,
    /// A more specific reason from the server, such as `SESSION_NOT_FRESH`.
    pub reason: Option<String>,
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
            status,
            message,
            code: body["code"]
                .as_str()
                .or(body["error"].as_str())
                .map(str::to_ascii_lowercase),
            reason: body["reason"]["type"].as_str().map(str::to_owned),
        }
    }
}

#[derive(Debug, Error)]
#[error("Deployment {id} ({stage})")]
pub struct DeploymentContext {
    pub id: String,
    pub stage: &'static str,
}

pub fn transient_gateway_error(err: &anyhow::Error) -> bool {
    matches!(
        err.downcast_ref::<ApiError>().map(|error| error.status),
        Some(
            StatusCode::BAD_GATEWAY | StatusCode::SERVICE_UNAVAILABLE | StatusCode::GATEWAY_TIMEOUT
        )
    )
}

pub fn to_json(err: &anyhow::Error) -> Value {
    let code = if let Some(err) = err.downcast_ref::<CliError>() {
        err.code()
    } else if let Some(api) = err.downcast_ref::<ApiError>() {
        api.code
            .as_deref()
            .unwrap_or(if transient_gateway_error(err) {
                "gateway_error"
            } else {
                "api_error"
            })
    } else {
        "error"
    };
    let mut error = json!({ "code": code, "message": format!("{err:#}") });
    if let Some(api) = err.downcast_ref::<ApiError>() {
        error["status"] = api.status.as_u16().into();
        if let Some(reason) = &api.reason {
            error["reason"] = reason.as_str().into();
        }
    }
    if let Some(CliError::DeploymentFailed {
        cancellation: Some(reason),
        ..
    }) = err.downcast_ref::<CliError>()
    {
        error["cancellation"] = json!(reason);
    }
    if let Some(deployment) = err.downcast_ref::<DeploymentContext>() {
        error["deploymentId"] = deployment.id.clone().into();
        error["stage"] = deployment.stage.into();
    }
    json!({ "error": error })
}
