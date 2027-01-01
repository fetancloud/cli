use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

use crate::error::CliError;

const PROJECT_FILE: &str = ".fetan/project.json";

/// Links a directory to an application.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub team_id: String,
    pub application_id: String,
}

#[derive(Serialize, Deserialize)]
struct Credentials {
    token: String,
}

/// Settings and credentials on disk.
#[derive(Debug)]
pub struct Store {
    pub config_dir: PathBuf,
    pub cwd: PathBuf,
    /// `FETAN_TOKEN`, which wins over the saved token.
    pub env_token: Option<String>,
}

impl Store {
    pub fn from_env() -> Result<Self> {
        let config_home = match std::env::var_os("XDG_CONFIG_HOME") {
            Some(dir) if !dir.is_empty() => PathBuf::from(dir),
            _ => std::env::home_dir()
                .context("Couldn't find your home directory. Set HOME.")?
                .join(".config"),
        };
        Ok(Self {
            config_dir: config_home.join("fetan"),
            cwd: std::env::current_dir()?,
            env_token: std::env::var("FETAN_TOKEN")
                .ok()
                .filter(|token| !token.is_empty()),
        })
    }

    pub fn token(&self) -> Result<String> {
        self.env_token
            .clone()
            .or(self.saved_token()?)
            .ok_or_else(|| CliError::NotSignedIn.into())
    }

    pub fn saved_token(&self) -> Result<Option<String>> {
        let credentials: Option<Credentials> = read_json(&self.credentials_path())?;
        Ok(credentials.map(|credentials| credentials.token))
    }

    pub fn save_token(&self, token: String) -> Result<()> {
        fs::create_dir_all(&self.config_dir)?;
        let credentials = serde_json::to_string(&Credentials { token })?;
        write_private(&self.credentials_path(), &credentials)?;
        Ok(())
    }

    pub fn delete_token(&self) -> io::Result<()> {
        match fs::remove_file(self.credentials_path()) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
            _ => Ok(()),
        }
    }

    /// Reads the link of the current directory or its closest linked parent.
    pub fn project(&self) -> Result<Option<Project>> {
        match self.project_path() {
            Some(path) => read_json(&path),
            None => Ok(None),
        }
    }

    pub fn link_project(&self, project: &Project) -> Result<()> {
        let path = self.cwd.join(PROJECT_FILE);
        fs::create_dir_all(path.with_file_name(""))?;
        fs::write(path, serde_json::to_string_pretty(project)? + "\n")?;
        Ok(())
    }

    /// Returns whether there was a link to remove.
    pub fn unlink_project(&self) -> io::Result<bool> {
        let Some(path) = self.project_path() else {
            return Ok(false);
        };
        fs::remove_file(path)?;
        Ok(true)
    }

    fn project_path(&self) -> Option<PathBuf> {
        self.cwd
            .ancestors()
            .map(|dir| dir.join(PROJECT_FILE))
            .find(|path| path.is_file())
    }

    /// The newest version seen by an update check, and how long ago that check ran.
    pub fn update_check(&self) -> Option<(semver::Version, Duration)> {
        let path = self.update_check_path();
        let age = path.metadata().ok()?.modified().ok()?.elapsed().ok()?;
        let version = fs::read_to_string(path).ok()?.parse().ok()?;
        Some((version, age))
    }

    pub fn save_update_check(&self, latest: &semver::Version) -> io::Result<()> {
        fs::create_dir_all(&self.config_dir)?;
        fs::write(self.update_check_path(), latest.to_string())
    }

    fn credentials_path(&self) -> PathBuf {
        self.config_dir.join("auth.json")
    }

    fn update_check_path(&self) -> PathBuf {
        self.config_dir.join("latest-version")
    }
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    let text = match fs::read_to_string(path) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        text => text.with_context(|| format!("Couldn't read {}", path.display()))?,
    };
    serde_json::from_str(&text)
        .with_context(|| format!("{} is invalid", path.display()))
        .map(Some)
}

/// Writes a file that only the current user can read.
pub fn write_private(path: &Path, contents: &str) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    // The mode above doesn't apply to a file that already exists.
    #[cfg(unix)]
    file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    file.write_all(contents.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_the_token_and_finds_the_link_from_a_nested_directory() {
        let dir = tempfile::tempdir().unwrap();
        let store = |cwd: PathBuf| Store {
            config_dir: dir.path().join("config"),
            cwd,
            env_token: None,
        };
        let root = store(dir.path().join("repo"));
        let nested = store(root.cwd.join("apps/web"));
        fs::create_dir_all(&nested.cwd).unwrap();

        assert!(root.token().is_err());
        root.save_token("tok_abc".into()).unwrap();
        assert_eq!(root.token().unwrap(), "tok_abc");

        let project = Project {
            team_id: "team_1".into(),
            application_id: "app_1".into(),
        };
        root.link_project(&project).unwrap();
        assert_eq!(nested.project().unwrap(), Some(project));
        assert!(nested.unlink_project().unwrap());
        assert_eq!(nested.project().unwrap(), None);
    }

    #[cfg(unix)]
    #[test]
    fn makes_an_existing_file_private() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".env.local");
        fs::write(&path, "old contents").unwrap();
        fs::set_permissions(&path, PermissionsExt::from_mode(0o644)).unwrap();
        write_private(&path, "A=1").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "A=1");
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    }
}
