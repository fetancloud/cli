use anyhow::{Result, ensure};
use serde_json::json;

use crate::api::{ApiClient, find};
use crate::commands::apps;
use crate::config::Project;
use crate::context::{Context, pick_app};

pub async fn link(ctx: &Context) -> Result<()> {
    let api = ctx.unlinked_team().await?;
    let app = match ctx.app_option() {
        Some(app) => {
            let apps = api.get_all(&["applications"], ()).await?;
            find("Application", &apps, &app)?
        }
        None => pick_app(&api).await?,
    };
    let text = format!("Linked this directory to {}.", app.name);
    let mut link = save_link(ctx, api, app.id)?;
    link["name"] = app.name.into();
    ctx.report(link, text)
}

pub async fn init(ctx: &Context, args: apps::CreateArgs) -> Result<()> {
    let api = ctx.unlinked_team().await?;
    let app = apps::create(ctx, &api, args).await?;
    let mut text = format!("Created and linked {} ({}).", app.name, app.id);
    if let Some(url) = &app.url {
        text.push_str(&format!(" {url}"));
    }
    let mut link = save_link(ctx, api, app.id)?;
    link["name"] = app.name.into();
    link["url"] = app.url.into();
    link["deploymentId"] = app.deployment_id.into();
    ctx.report(link, text)
}

fn save_link(ctx: &Context, api: ApiClient, application_id: String) -> Result<serde_json::Value> {
    let project = Project {
        team_id: api.team_id.expect("a team was chosen"),
        application_id,
    };
    ctx.store.link_project(&project)?;
    Ok(json!(project))
}

pub fn unlink(ctx: &Context) -> Result<()> {
    ensure!(
        ctx.store.unlink_project()?,
        "This directory isn't linked to an application."
    );
    ctx.report(json!({ "unlinked": true }), "Unlinked this directory.")
}
