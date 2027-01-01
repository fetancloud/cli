use std::io::{self, IsTerminal, Write};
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
    let code = request_code(ctx).await?;
    println!(
        "Open {} and confirm the code {}.",
        code.verification_uri_complete, code.user_code
    );
    let _ = open::that_detached(&code.verification_uri_complete);
    ctx.note("Waiting for approval...");
    finish_login(ctx, code, "Run `fetan login` again.").await?;
    println!("Signed in.");
    Ok(())
}

fn device_approval_event(code: &DeviceCode) -> Value {
    json!({
        "event": "device_approval",
        "approvalUrl": code.verification_uri_complete,
        "userCode": code.user_code,
        "expiresIn": code.expires_in,
        "interval": code.interval,
    })
}

async fn request_code(ctx: &Context) -> Result<DeviceCode> {
    ctx.api
        .post(
            &["accounts", "device", "code"],
            json!({ "client_id": CLIENT_ID }),
        )
        .await
}

async fn finish_login(ctx: &Context, code: DeviceCode, expiry_hint: &str) -> Result<()> {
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
        ensure!(Instant::now() < deadline, "The code expired. {expiry_hint}");
        match ctx
            .api
            .post::<Token>(&["accounts", "device", "token"], &body)
            .await
        {
            Ok(token) => return ctx.store.save_token(token.access_token),
            Err(err) => match err
                .downcast_ref::<ApiError>()
                .and_then(|err| err.code.as_deref())
            {
                Some("authorization_pending") => {}
                Some("slow_down") => interval += Duration::from_secs(5),
                _ => return Err(err),
            },
        }
    }
}

/// Manual approval reports the code on stderr and leaves stdout for the command result.
pub async fn reauth(ctx: &Context, manual: bool) -> Result<()> {
    if !manual {
        ensure!(
            !ctx.globals.json && ctx.store.env_token.is_none() && io::stdin().is_terminal(),
            CliError::ReauthRequired
        );
        ctx.note("Your session is too old for this action. Signing in again...");
        return login(ctx).await;
    }
    ensure!(ctx.store.env_token.is_none(), CliError::ReauthEnvToken);
    let code = request_code(ctx).await?;
    if ctx.globals.json {
        writeln!(io::stderr(), "{}", device_approval_event(&code))?;
    } else {
        eprintln!(
            "Open {} and confirm the code {}. Waiting for approval...",
            code.verification_uri_complete, code.user_code
        );
    }
    finish_login(ctx, code, "Run the command again with `--reauth`.").await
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_the_device_approval_event() {
        let code = DeviceCode {
            device_code: "secret".to_owned(),
            user_code: "ABCD-EFGH".to_owned(),
            verification_uri_complete: "https://fetan.cloud/device?code=ABCD-EFGH".to_owned(),
            expires_in: 600,
            interval: 5,
        };
        assert_eq!(
            device_approval_event(&code),
            json!({
                "event": "device_approval",
                "approvalUrl": "https://fetan.cloud/device?code=ABCD-EFGH",
                "userCode": "ABCD-EFGH",
                "expiresIn": 600,
                "interval": 5,
            })
        );
    }
}
