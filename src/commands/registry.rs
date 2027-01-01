use std::io::{self, IsTerminal, Write};
use std::process::{Command as Process, Stdio};

use anyhow::{Context as _, Result, ensure};
use clap::Subcommand;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::api::{ApiClient, Named, find};
use crate::context::Context;
use crate::error::CliError;
use crate::output::{format_bytes, or_dash};
use crate::prompt;

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Log Docker in to the Fetan container registry
    Login {
        /// Registry access key
        #[arg(long, env = "FETAN_REGISTRY_KEY", hide_env_values = true)]
        key: Option<String>,
    },
    /// Manage registry repositories
    #[command(subcommand)]
    Repos(ReposCommand),
    /// Manage repository tags
    #[command(subcommand)]
    Tags(TagsCommand),
}

#[derive(Debug, Subcommand)]
pub enum ReposCommand {
    /// List repositories
    Ls {
        /// Filter by name
        #[arg(long)]
        search: Option<String>,
    },
    /// Create a repository
    Create {
        /// Repository name
        name: String,
        /// Repository description
        #[arg(long)]
        description: Option<String>,
    },
    /// Delete a repository
    Rm {
        /// Repository id or name
        repository: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum TagsCommand {
    /// List tags in a repository
    Ls {
        /// Repository id or name
        repository: String,
        /// Filter by tag name
        #[arg(long)]
        search: Option<String>,
    },
    /// Delete a tag from a repository
    Rm {
        /// Repository id or name
        repository: String,
        /// Tag name
        tag: String,
    },
}

impl Command {
    pub async fn run(self, ctx: &Context) -> Result<()> {
        let api = ctx.team().await?;
        match self {
            Self::Login { key } => login(ctx, &api, key).await,
            Self::Repos(ReposCommand::Ls { search }) => list(ctx, &api, search).await,
            Self::Repos(ReposCommand::Create { name, description }) => {
                create(ctx, &api, name, description).await
            }
            Self::Repos(ReposCommand::Rm { repository }) => remove(ctx, &api, &repository).await,
            Self::Tags(TagsCommand::Ls { repository, search }) => {
                list_tags(ctx, &api, &repository, search).await
            }
            Self::Tags(TagsCommand::Rm { repository, tag }) => {
                remove_tag(ctx, &api, &repository, &tag).await
            }
        }
    }
}

async fn login(ctx: &Context, api: &ApiClient, key: Option<String>) -> Result<()> {
    #[derive(Deserialize)]
    struct Registry {
        host: String,
        namespace: String,
    }

    let key = match key.filter(|key| !key.is_empty()) {
        Some(key) => key,
        None => {
            ensure!(
                io::stdin().is_terminal(),
                CliError::InputRequired("Pass --key or set FETAN_REGISTRY_KEY.".to_owned())
            );
            prompt::password("Registry access key")?
        }
    };
    let response: Value = api.get(&["registry", "host"], ()).await?;
    let Registry { host, namespace } = Registry::deserialize(&response)?;
    docker_login(&host, &key)?;
    ctx.report(
        response,
        format!("Push images to {host}/{namespace}/<repo>:<tag>"),
    )
}

fn docker_login(host: &str, key: &str) -> Result<()> {
    let mut docker = Process::new("docker")
        .args(["login", host, "-u", "fetan", "--password-stdin"])
        .stdin(Stdio::piped())
        // Keep our own stdout clean for --json.
        .stdout(io::stderr())
        .spawn()
        .context("Couldn't run docker")?;
    let mut stdin = docker.stdin.take().expect("stdin is piped");
    // Docker explains itself if it stops before reading the key.
    let _ = stdin.write_all(key.as_bytes());
    drop(stdin);
    ensure!(docker.wait()?.success(), "`docker login` failed.");
    Ok(())
}

async fn list(ctx: &Context, api: &ApiClient, search: Option<String>) -> Result<()> {
    #[derive(Deserialize)]
    struct Repository {
        id: String,
        name: String,
        image: String,
        visibility: String,
        created_at: String,
    }

    ctx.list(
        api.get_all(&["registry", "repositories"], [("search", search)])
            .await?,
        "No repositories yet. Create one with `fetan registry repos create <name>`.",
        ["ID", "NAME", "IMAGE", "VISIBILITY", "CREATED"],
        |repository: Repository| {
            [
                repository.id,
                repository.name,
                repository.image,
                repository.visibility,
                repository.created_at,
            ]
        },
    )
}

async fn create(
    ctx: &Context,
    api: &ApiClient,
    name: String,
    description: Option<String>,
) -> Result<()> {
    #[derive(Serialize)]
    struct NewRepository {
        name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        description: Option<String>,
    }
    #[derive(Deserialize)]
    struct Repository {
        id: String,
        name: String,
        image: String,
    }

    let body = NewRepository { name, description };
    let response = api.post(&["registry", "repositories"], body).await?;
    ctx.show(response, |repository: Repository| {
        println!("Created {} ({}).", repository.name, repository.id);
        ctx.note(format!("Push images to {}:<tag>", repository.image));
        Ok(())
    })
}

async fn find_repository(api: &ApiClient, id_or_name: &str) -> Result<Named> {
    let repositories = api.get_all(&["registry", "repositories"], ()).await?;
    find("Repository", &repositories, id_or_name)
}

async fn remove(ctx: &Context, api: &ApiClient, repository: &str) -> Result<()> {
    let Named { id, name } = find_repository(api, repository).await?;
    ctx.confirm(format!("Delete repository {name} ({id})?"))?;
    let _: Value = api.delete(&["registry", "repositories", &id]).await?;
    ctx.report(
        json!({ "deleted": true, "id": id, "name": name }),
        format!("Deleted {name}."),
    )
}

async fn list_tags(
    ctx: &Context,
    api: &ApiClient,
    repository: &str,
    search: Option<String>,
) -> Result<()> {
    #[derive(Deserialize)]
    struct Tag {
        tag: String,
        digest: String,
        size: u64,
        created: Option<String>,
        pushed_at: Option<String>,
    }

    let Named { id, name } = find_repository(api, repository).await?;
    ctx.list(
        api.get_all(
            &["registry", "repositories", &id, "tags"],
            [("search", search)],
        )
        .await?,
        format!("No tags found in {name}."),
        ["TAG", "DIGEST", "SIZE", "PUSHED"],
        |tag: Tag| {
            [
                tag.tag,
                tag.digest,
                format_bytes(tag.size),
                or_dash(tag.pushed_at.or(tag.created)),
            ]
        },
    )
}

async fn remove_tag(ctx: &Context, api: &ApiClient, repository: &str, tag: &str) -> Result<()> {
    let Named { id, name } = find_repository(api, repository).await?;
    ctx.confirm(format!("Delete tag {name}:{tag}?"))?;
    let _: Value = api
        .delete(&["registry", "repositories", &id, "tags", tag])
        .await?;
    ctx.report(
        json!({ "deleted": true, "id": id, "tag": tag }),
        format!("Deleted {name}:{tag}."),
    )
}
