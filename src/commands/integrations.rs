use anyhow::{Context as _, Result, ensure};
use clap::Subcommand;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::api::ApiClient;
use crate::context::Context;
use crate::error::CliError;
use crate::output::yes_no;

#[derive(Debug, Subcommand)]
pub enum Command {
    /// List active Git accounts available to the team
    Ls,
    /// List repositories available through a Git installation
    Repos {
        #[arg(long)]
        installation: String,
        #[arg(long)]
        search: Option<String>,
    },
    /// List branches of a repository
    Branches {
        #[arg(long)]
        installation: String,
        #[arg(long, value_name = "OWNER/REPO")]
        repository: String,
    },
}

#[derive(Deserialize)]
struct Installation {
    id: String,
    provider: String,
    account_login: String,
    account_type: String,
}

#[derive(Deserialize)]
struct Repository {
    full_name: String,
    default_branch: String,
    private: bool,
}

#[derive(Deserialize)]
struct Branch {
    name: String,
    default: bool,
}

pub struct GitSource {
    pub installation_id: String,
    pub provider: String,
    pub repository: String,
    pub branch: String,
}

const INSTALLATIONS: &[&str] = &["git", "installations"];

impl Command {
    pub async fn run(self, ctx: &Context) -> Result<()> {
        let api = ctx.team().await?;
        match self {
            Self::Ls => ctx.list(
                api.get(INSTALLATIONS, ()).await?,
                "Connect a Git account in the console and share it with this team.",
                ["INSTALLATION", "PROVIDER", "ACCOUNT", "TYPE"],
                |i: Installation| [i.id, i.provider, i.account_login, i.account_type],
            ),
            Self::Repos {
                installation,
                search,
            } => ctx.list(
                repositories(&api, &installation, search.as_deref()).await?,
                "No repositories found.",
                ["REPOSITORY", "DEFAULT BRANCH", "PRIVATE"],
                |r: Repository| [r.full_name, r.default_branch, yes_no(r.private)],
            ),
            Self::Branches {
                installation,
                repository,
            } => ctx.list(
                branches(&api, &installation, &repository).await?,
                "No branches found.",
                ["BRANCH", "DEFAULT"],
                |b: Branch| [b.name, yes_no(b.default)],
            ),
        }
    }
}

async fn repositories<T: DeserializeOwned>(
    api: &ApiClient,
    id: &str,
    search: Option<&str>,
) -> Result<Vec<T>> {
    api.get(
        &["git", "installations", id, "repositories"],
        [("search", search)],
    )
    .await
}

async fn branches<T: DeserializeOwned>(
    api: &ApiClient,
    id: &str,
    repository: &str,
) -> Result<Vec<T>> {
    api.get(
        &["git", "installations", id, "branches"],
        [("repository", repository)],
    )
    .await
}

fn installation(
    mut accounts: Vec<Installation>,
    id: Option<&str>,
    owner: &str,
) -> Result<Installation> {
    if let Some(id) = id {
        return accounts.into_iter().find(|i| i.id == id).ok_or_else(|| {
            CliError::NotFound(format!(
                "Active installation {id} for this team (see `fetan integrations ls`)"
            ))
            .into()
        });
    }
    if accounts.is_empty() {
        return Err(CliError::InputRequired(
            "Connect a Git account in the console and share it with this team.".into(),
        )
        .into());
    }
    // GitLab user credentials can also access groups and nested namespaces.
    accounts.retain(|i| i.provider == "gitlab" || i.account_login.eq_ignore_ascii_case(owner));
    ensure!(accounts.len() <= 1, CliError::InputRequired(
        "Several Git accounts may have access. Run `fetan integrations ls` and pass --installation <id>.".into()
    ));
    accounts.pop().ok_or_else(|| {
        CliError::NotFound(format!(
            "Git installation for {owner} (see `fetan integrations ls`)"
        ))
        .into()
    })
}

pub async fn resolve(
    api: &ApiClient,
    repository: &str,
    id: Option<&str>,
    branch: Option<&str>,
    current: &Value,
) -> Result<GitSource> {
    let (owner, _) = repository
        .split_once('/')
        .context("Use --git <owner/repository>.")?;
    ensure!(
        repository
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != ".."),
        "Use --git <owner/repository>."
    );
    let account = installation(api.get(INSTALLATIONS, ()).await?, id, owner)?;
    let repos: Vec<Repository> = repositories(api, &account.id, Some(repository)).await?;
    let repo = repos.into_iter()
        .find(|r| r.full_name.eq_ignore_ascii_case(repository))
        .ok_or_else(|| {
            CliError::NotFound(format!(
                "Repository {repository} under {} (see `fetan integrations repos --installation {}`)",
                account.account_login, account.id
            ))
        })?;
    let same_repo =
        current["installation_id"] == account.id && current["repository"] == repo.full_name;
    let previous = current["branch"].as_str().filter(|_| same_repo);
    let wanted = branch.or(previous).unwrap_or(&repo.default_branch);
    let available: Vec<Branch> = branches(api, &account.id, &repo.full_name).await?;
    ensure!(
        available.iter().any(|b| b.name == wanted),
        CliError::NotFound(format!("Branch {wanted} in {}", repo.full_name))
    );
    Ok(GitSource {
        installation_id: account.id,
        provider: account.provider,
        repository: repo.full_name,
        branch: wanted.to_owned(),
    })
}
