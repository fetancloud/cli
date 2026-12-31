use anyhow::{Context as _, Result};
use serde_json::json;

use crate::context::Context;

pub async fn open(ctx: &Context) -> Result<()> {
    let app = ctx.app(None).await?.get().await?;
    let url = app
        .hostnames
        .url()
        .with_context(|| format!("{} has no URL.", app.name))?;
    ctx.report(json!({ "url": url }), &url)?;
    let _ = open::that_detached(url);
    Ok(())
}
