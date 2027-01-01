use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::sleep;

use crate::api::ApiClient;
use crate::context::Context;
use crate::error::{ApiError, CliError};

const CLIENT_ID: &str = "fetan-cli";

#[derive(Deserialize)]
struct DeviceCode {
    device_code: String,
    user_code: String,
    verification_uri_complete: String,
    expires_in: u64,
    interval: u64,
}

pub async fn login(ctx: &Context) -> Result<()> {
    let code: DeviceCode = ctx
        .api
        .post(
            &["accounts", "device", "code"],
            json!({ "client_id": CLIENT_ID }),
        )
        .await?;
    println!(
        "Open {} and confirm the code {}.",
        code.verification_uri_complete, code.user_code
    );
    let _ = open::that_detached(&code.verification_uri_complete);
    ctx.note("Waiting for approval...");
    ctx.store.save_token(wait_for_token(ctx, &code).await?)?;
    println!("Signed in.");
    Ok(())
}

async fn wait_for_token(ctx: &Context, code: &DeviceCode) -> Result<String> {
    #[derive(Deserialize)]
    struct Token {
        access_token: String,
    }

    let body = json!({
        "grant_type": "urn:ietf:params:oauth:grant-type:device_code",
        "device_code": code.device_code,
        "client_id": CLIENT_ID,
    });
    let deadline = Instant::now() + Duration::from_secs(code.expires_in);
    let mut interval = Duration::from_secs(code.interval.max(1));
    loop {
        sleep(interval).await;
        ensure!(
            Instant::now() < deadline,
            "The code expired. Run `fetan login` again."
        );
        let err = match ctx
            .api
            .post::<Token>(&["accounts", "device", "token"], &body)
            .await
        {
            Ok(token) => return Ok(token.access_token),
            Err(err) => err,
        };
        let code = err
            .downcast_ref()
            .and_then(|err: &ApiError| err.code.as_deref());
        match code {
            Some("authorization_pending") => {}
            Some("slow_down") => interval += Duration::from_secs(5),
            _ => return Err(err),
        }
    }
}

/// Starts the device flow again when a sensitive command needs a fresh session.
pub async fn reauth(ctx: &Context) -> Result<()> {
    ctx.note("Your session is too old for this action. Signing in again...");
    login(ctx).await
}

pub async fn logout(ctx: &Context) -> Result<()> {
    let token = ctx.store.saved_token();
    // Delete the token first, so that an expired session can't block signing out.
    ctx.store.delete_token()?;
    if let Ok(Some(token)) = token {
        let api = ApiClient {
            token: Some(token),
            ..ctx.api.clone()
        };
        let _: Value = api.post(&["accounts", "sign-out"], json!({})).await?;
    }
    println!("Signed out.");
    Ok(())
}

pub async fn whoami(ctx: &Context) -> Result<()> {
    #[derive(Deserialize)]
    struct Session {
        user: Value,
    }
    #[derive(Deserialize)]
    struct User {
        email: String,
    }

    let api = ctx.signed_in()?;
    let session: Option<Session> = api.get(&["accounts", "get-session"], ()).await?;
    let session = session.ok_or(CliError::SessionExpired)?;
    ctx.show(session.user, |user: User| {
        println!("{}", user.email);
        Ok(())
    })
}
