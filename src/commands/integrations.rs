use anyhow::{Context as _, Result, ensure};
use clap::Subcommand;
use serde::Deserialize;
use serde_json::{Value, json};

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

const INSTALLATIONS: &[&str] = &["git", "installations"];
const CONNECT: &str = "Connect a Git account in the console and share it with this team.";

fn repositories(id: &str) -> [&str; 4] {
    ["git", "installations", id, "repositories"]
}

fn branches(id: &str) -> [&str; 4] {
    ["git", "installations", id, "branches"]
}

impl Command {
    pub async fn run(self, ctx: &Context) -> Result<()> {
        let api = ctx.team().await?;
        match self {
            Self::Ls => ctx.list(
                api.get(INSTALLATIONS, ()).await?,
                CONNECT,
                ["INSTALLATION", "PROVIDER", "ACCOUNT", "TYPE"],
                |i: Installation| [i.id, i.provider, i.account_login, i.account_type],
            ),
            Self::Repos {
                installation,
                search,
            } => ctx.list(
                api.get(&repositories(&installation), [("search", search)])
                    .await?,
                "No repositories found.",
                ["REPOSITORY", "DEFAULT BRANCH", "PRIVATE"],
                |r: Repository| [r.full_name, r.default_branch, yes_no(r.private)],
            ),
            Self::Branches {
                installation,
                repository,
            } => ctx.list(
                api.get(&branches(&installation), [("repository", repository)])
                    .await?,
                "No branches found.",
                ["BRANCH", "DEFAULT"],
                |b: Branch| [b.name, yes_no(b.default)],
            ),
        }
    }
}

fn installation(
    accounts: Vec<Installation>,
    id: Option<&str>,
    owner: &str,
) -> Result<Installation, CliError> {
    if let Some(id) = id {
        return accounts.into_iter().find(|i| i.id == id).ok_or_else(|| {
            CliError::NotFound(format!(
                "Active installation {id} for this team (see `fetan integrations ls`)"
            ))
        });
    }
    if accounts.is_empty() {
        return Err(CliError::InputRequired(CONNECT.into()));
    }
    // GitLab user credentials can also access groups and nested namespaces.
    let mut matches = accounts
        .into_iter()
        .filter(|i| i.provider == "gitlab" || i.account_login.eq_ignore_ascii_case(owner));
    let account = matches.next().ok_or_else(|| {
        CliError::NotFound(format!(
            "Git installation for {owner} (see `fetan integrations ls`)"
        ))
    })?;
    if matches.next().is_some() {
        return Err(CliError::InputRequired(
            "Several Git accounts may have access. Run `fetan integrations ls` and pass --installation <id>.".into(),
        ));
    }
    Ok(account)
}

pub async fn source(
    api: &ApiClient,
    repository: &str,
    id: Option<&str>,
    branch: Option<&str>,
    current: &Value,
) -> Result<Value> {
    let (owner, _) = repository
        .split_once('/')
        .filter(|_| {
            repository
                .split('/')
                .all(|part| !matches!(part, "" | "." | ".."))
        })
        .context("Use --git <owner/repository>.")?;
    let account = installation(api.get(INSTALLATIONS, ()).await?, id, owner)?;
    let repos: Vec<Repository> = api
        .get(&repositories(&account.id), [("search", repository)])
        .await?;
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
    let available: Vec<Branch> = api
        .get(&branches(&account.id), [("repository", &repo.full_name)])
        .await?;
    ensure!(
        available.iter().any(|b| b.name == wanted),
        CliError::NotFound(format!("Branch {wanted} in {}", repo.full_name))
    );
    let mut source = json!({
        "type": "git",
        "installation_id": account.id,
        "provider": account.provider,
        "repository": repo.full_name,
        "branch": wanted,
        "auto_deploy": true,
        "watch_paths": [],
    });
    if current["type"] == "git" {
        source["auto_deploy"] = current["auto_deploy"].clone();
        source["watch_paths"] = current["watch_paths"].clone();
    }
    Ok(source)
}
