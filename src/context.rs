use std::fmt::Display;
use std::io::{self, IsTerminal, Write};

use anyhow::{Context as _, Result, ensure};
use clap::Args;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::api::{ApiClient, Application, Named, find};
use crate::config::Store;
use crate::output::{print_json, print_note, print_table};
use crate::prompt;

const API_URL: &str = "https://api.fetan.cloud/v1";

#[derive(Debug, Default, Args)]
#[command(next_help_heading = "Global options")]
pub struct GlobalOptions {
    /// Output JSON
    #[arg(long, global = true)]
    pub json: bool,
    /// Suppress progress output
    #[arg(short, long, global = true)]
    pub quiet: bool,
    /// Override the team id
    #[arg(long, global = true, value_name = "id", env = "FETAN_TEAM_ID")]
    pub team: Option<String>,
    /// Override the application id or name
    #[arg(long, global = true, value_name = "id", env = "FETAN_APP_ID")]
    pub app: Option<String>,
    /// Skip confirmation prompts
    #[arg(short, long, global = true)]
    pub yes: bool,
}

/// What a command runs with: global options, local settings and the API.
#[derive(Debug)]
pub struct Context {
    pub globals: GlobalOptions,
    pub store: Store,
    /// A client that isn't signed in.
    pub api: ApiClient,
}

/// An application and a client for its team.
pub struct AppScope {
    pub api: ApiClient,
    pub id: String,
}

impl AppScope {
    pub async fn get(&self) -> Result<Application> {
        self.api.get(&["applications", &self.id], ()).await
    }
}

impl Context {
    pub fn new(globals: GlobalOptions) -> Result<Self> {
        Ok(Self {
            globals,
            store: Store::from_env()?,
            api: ApiClient::new(API_URL)?,
        })
    }

    pub fn signed_in(&self) -> Result<ApiClient> {
        Ok(ApiClient {
            token: Some(self.store.token()?),
            ..self.api.clone()
        })
    }

    /// Uses `--team`, then the linked team, then asks.
    pub async fn team(&self) -> Result<ApiClient> {
        if self.team_option().is_none()
            && let Some(project) = self.store.project()?
        {
            return Ok(ApiClient {
                team_id: Some(project.team_id),
                ..self.signed_in()?
            });
        }
        self.unlinked_team().await
    }

    /// Uses `--team`, or asks.
    pub async fn unlinked_team(&self) -> Result<ApiClient> {
        let api = self.signed_in()?;
        let team_id = match self.team_option() {
            Some(team_id) => team_id,
            None => pick_team(&api).await?,
        };
        Ok(ApiClient {
            team_id: Some(team_id),
            ..api
        })
    }

    /// Uses the given application, then `--app`, then the linked one.
    pub async fn app(&self, id_or_name: Option<String>) -> Result<AppScope> {
        let Some(app) = id_or_name.or_else(|| self.app_option()) else {
            let project = self
                .store
                .project()?
                .context("This directory isn't linked to an application. Run `fetan link`.")?;
            return Ok(AppScope {
                api: self.team().await?,
                id: project.application_id,
            });
        };
        let api = self.team().await?;
        if app.starts_with("app_") {
            return Ok(AppScope { api, id: app });
        }
        let apps = api.get_all(&["applications"], ()).await?;
        let Named { id, .. } = find("Application", &apps, &app)?;
        Ok(AppScope { api, id })
    }

    /// Like [`Self::app`], but asks when no application is linked.
    pub async fn app_or_pick(&self, id_or_name: Option<String>) -> Result<AppScope> {
        if id_or_name.is_some() || self.app_option().is_some() || self.store.project()?.is_some() {
            return self.app(id_or_name).await;
        }
        let api = self.team().await?;
        let Named { id, .. } = pick_app(&api).await?;
        Ok(AppScope { api, id })
    }

    // CI systems pass unset variables as empty strings.
    fn team_option(&self) -> Option<String> {
        self.globals.team.clone().filter(|team| !team.is_empty())
    }

    pub fn app_option(&self) -> Option<String> {
        self.globals.app.clone().filter(|app| !app.is_empty())
    }

    pub fn note(&self, text: impl Display) {
        if !self.globals.json && !self.globals.quiet {
            print_note(text);
        }
    }

    pub fn confirm(&self, question: impl Display) -> Result<()> {
        if self.globals.yes {
            return Ok(());
        }
        ensure!(
            io::stdin().is_terminal(),
            "Pass --yes to confirm in non-interactive mode."
        );
        let confirmed = dialoguer::Confirm::new()
            .with_prompt(question.to_string())
            .default(false)
            .interact()?;
        ensure!(confirmed, "Cancelled.");
        Ok(())
    }

    /// Prints the outcome of a command as JSON or as a sentence.
    pub fn report(&self, json: impl Serialize, text: impl Display) -> Result<()> {
        if self.globals.json {
            return print_json(&json);
        }
        writeln!(io::stdout(), "{text}")?;
        Ok(())
    }

    /// Prints a response unchanged as JSON, or decodes it for `print`.
    pub fn show<T: DeserializeOwned>(
        &self,
        response: Value,
        print: impl FnOnce(T) -> Result<()>,
    ) -> Result<()> {
        if self.globals.json {
            return print_json(&response);
        }
        print(serde_json::from_value(response)?)
    }

    /// Prints items unchanged as JSON, or as a table with a row for each.
    pub fn list<T: DeserializeOwned, const N: usize>(
        &self,
        items: Vec<Value>,
        empty: impl Display,
        headers: [&str; N],
        row: impl Fn(T) -> [String; N],
    ) -> Result<()> {
        self.show(items.into(), |items: Vec<T>| {
            if items.is_empty() {
                self.note(empty);
                return Ok(());
            }
            print_table(headers, items.into_iter().map(row))
        })
    }
}

pub async fn pick_app(api: &ApiClient) -> Result<Named> {
    let apps: Vec<Named> = api.get_all(&["applications"], ()).await?;
    prompt::pick(
        "Choose an application",
        &apps,
        |app| format!("{} ({})", app.name, app.id),
        "No applications in this team yet.",
        "Choose an application with --app <id|name>, or run `fetan link`.",
    )
    .cloned()
}

async fn pick_team(api: &ApiClient) -> Result<String> {
    #[derive(Deserialize)]
    struct Organization {
        name: String,
        teams: Vec<Named>,
    }

    let organizations: Vec<Organization> = api.get(&["organizations"], ()).await?;
    let teams: Vec<_> = organizations
        .iter()
        .flat_map(|organization| {
            organization
                .teams
                .iter()
                .map(move |team| (organization, team))
        })
        .collect();
    let (_, team) = prompt::pick(
        "Choose a team",
        &teams,
        |(organization, team)| format!("{} / {}", organization.name, team.name),
        "You aren't in a team yet.",
        "Multiple teams found. Pass --team <id> or set FETAN_TEAM_ID.",
    )?;
    Ok(team.id.clone())
}
