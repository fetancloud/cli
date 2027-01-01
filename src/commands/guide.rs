use anyhow::Result;
use clap::{Args, ValueEnum};
use serde_json::json;

use crate::context::Context;

#[derive(Debug, Args)]
pub struct GuideArgs {
    #[arg(value_enum, default_value_t)]
    topic: Topic,
}

#[derive(Debug, Clone, Copy, Default, ValueEnum)]
pub enum Topic {
    /// What Fetan offers and how to work with it
    #[default]
    Overview,
    /// Apps, deployments, images and volumes
    Deploy,
    /// Variables and secrets
    Env,
    /// Postgres and MySQL
    Databases,
    /// Buckets and files
    Storage,
    /// Scheduled commands
    Cron,
    /// Hostnames and DNS records
    Domains,
    /// Live updates over WebSockets
    Realtime,
    /// Language models
    Ai,
    /// Find out why something fails
    Troubleshoot,
}

impl Topic {
    pub fn text(self) -> &'static str {
        match self {
            Self::Overview => {
                let skill = include_str!("../../skills/fetan/SKILL.md");
                let (_front_matter, body) = skill.split_once("\n---\n\n").unwrap();
                body
            }
            Self::Deploy => include_str!("../../guide/deploy.md"),
            Self::Env => include_str!("../../guide/env.md"),
            Self::Databases => include_str!("../../guide/databases.md"),
            Self::Storage => include_str!("../../guide/storage.md"),
            Self::Cron => include_str!("../../guide/cron.md"),
            Self::Domains => include_str!("../../guide/domains.md"),
            Self::Realtime => include_str!("../../guide/realtime.md"),
            Self::Ai => include_str!("../../guide/ai.md"),
            Self::Troubleshoot => include_str!("../../guide/troubleshoot.md"),
        }
    }
}

pub fn guide(ctx: &Context, args: &GuideArgs) -> Result<()> {
    let text = args.topic.text().trim_end();
    ctx.report(json!({ "text": text }), text)
}
