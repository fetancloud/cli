use anyhow::{Result, ensure};
use serde_json::json;

use crate::api::{ApiClient, Application, Named, find};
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
    save_link(ctx, api, app, &text)
}

pub async fn init(ctx: &Context, args: apps::CreateArgs) -> Result<()> {
    let api = ctx.unlinked_team().await?;
    let created = apps::create(ctx, &api, args).await?;
    let app: Application = api.get(&["applications", &created.id], ()).await?;
    let url = app
        .hostnames
        .url()
        .map(|url| format!(" -> {url}"))
        .unwrap_or_default();
    let text = format!("Created and linked {} ({}){url}.", app.name, app.id);
    save_link(ctx, api, created, &text)
}

fn save_link(ctx: &Context, api: ApiClient, app: Named, text: &str) -> Result<()> {
    let project = Project {
        team_id: api.team_id.expect("a team was chosen"),
        application_id: app.id,
    };
    ctx.store.link_project(&project)?;
    let json = json!({
        "teamId": project.team_id,
        "applicationId": project.application_id,
        "name": app.name,
    });
    ctx.report(json, text)
}

pub fn unlink(ctx: &Context) -> Result<()> {
    ensure!(
        ctx.store.unlink_project()?,
        "This directory isn't linked to an application."
    );
    ctx.report(json!({ "unlinked": true }), "Unlinked this directory.")
}
