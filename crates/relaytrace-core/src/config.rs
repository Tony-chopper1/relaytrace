use std::path::PathBuf;

use crate::error::CoreError;

const DEFAULT_DIR_NAME: &str = ".relaytrace";
const DB_FILE_NAME: &str = "relaytrace.db";
const SNAPSHOTS_DIR_NAME: &str = "snapshots";

/// Portable filesystem configuration for `relaytrace`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelayTraceConfig {
    pub home_dir: PathBuf,
    pub db_path: PathBuf,
    pub snapshots_dir: PathBuf,
}

impl RelayTraceConfig {
    /// Resolves configuration from `RELAYTRACE_HOME`, falling back to `$HOME/.relaytrace`
    /// (`%USERPROFILE%\.relaytrace` on Windows).
    pub fn resolve() -> Result<Self, CoreError> {
        if let Some(home_override) = std::env::var_os("RELAYTRACE_HOME")
            && !home_override.is_empty()
        {
            return Ok(Self::from_home(PathBuf::from(home_override)));
        }

        let user_home_var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        let user_home = std::env::var_os(user_home_var)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                CoreError::NotFound(format!(
                    "neither RELAYTRACE_HOME nor {user_home_var} is set"
                ))
            })?;

        Ok(Self::from_home(
            PathBuf::from(user_home).join(DEFAULT_DIR_NAME),
        ))
    }

    /// Builds a configuration rooted at an explicit directory (useful for isolated tests).
    #[must_use]
    pub fn from_home(home_dir: PathBuf) -> Self {
        let db_path = home_dir.join(DB_FILE_NAME);
        let snapshots_dir = home_dir.join(SNAPSHOTS_DIR_NAME);
        Self {
            home_dir,
            db_path,
            snapshots_dir,
        }
    }

    /// Returns the bare shadow repository path for a given project identifier.
    #[must_use]
    pub fn shadow_repo_path_for(&self, project_id: &str) -> PathBuf {
        self.snapshots_dir.join(format!("{project_id}.git"))
    }
}
