use crate::{i18n::LocalePreference, theme::ThemePreference};
use anyhow::{Context, bail};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

#[derive(Debug, PartialEq, Eq)]
pub enum DataMode {
    Portable,
    System,
}
pub struct DataDirectory {
    pub path: PathBuf,
    pub mode: DataMode,
}

pub fn resolve_data_directory(
    executable: &Path,
    system_root: Option<&Path>,
) -> anyhow::Result<DataDirectory> {
    let parent = executable
        .parent()
        .context("executable has no parent directory")?;
    let portable = parent.join("portable");
    if portable.is_dir() && probe_writable(&portable).is_ok() {
        return Ok(DataDirectory {
            path: portable,
            mode: DataMode::Portable,
        });
    }
    let root = system_root
        .filter(|path| path.is_absolute())
        .context("Windows local application data directory is unavailable")?;
    let path = root.join("Vane-Snip");
    fs::create_dir_all(&path).context("cannot create local application data directory")?;
    probe_writable(&path).context("local application data directory is not writable")?;
    Ok(DataDirectory {
        path,
        mode: DataMode::System,
    })
}

fn probe_writable(directory: &Path) -> std::io::Result<()> {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let path = directory.join(format!(
        ".vane-write-probe-{}-{}",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    drop(file);
    fs::remove_file(path)
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub theme: ThemePreference,
    pub language: LocalePreference,
}

/// Non-secret configuration for one model provider.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelProtocol {
    OpenAi,
    Anthropic,
    Gemini,
    OpenAiCompatible,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelProfile {
    pub id: String,
    pub name: String,
    pub protocol: ModelProtocol,
    pub base_url: String,
    pub default_model: String,
    pub timeout_seconds: u64,
    pub temperature: Option<f32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelRoute {
    pub profile_id: String,
    pub model_override: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelRoutes {
    pub translation: Option<ModelRoute>,
    pub recognition: Option<ModelRoute>,
    /// None follows recognition, including its model override.
    pub question: Option<ModelRoute>,
}

impl ModelRoutes {
    pub fn question_route(&self) -> Option<&ModelRoute> {
        self.question.as_ref().or(self.recognition.as_ref())
    }
}

pub struct SettingsDatabase {
    connection: Connection,
    directory: PathBuf,
}
impl SettingsDatabase {
    pub fn open(directory: &Path) -> anyhow::Result<Self> {
        let mut connection = Connection::open(directory.join("settings.sqlite3"))?;
        connection.busy_timeout(std::time::Duration::from_secs(2))?;
        let version: u32 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version > 4 {
            bail!("Settings database was created by a newer Vane-Snip version");
        }
        if version == 0 {
            let transaction = connection.transaction()?;
            transaction.execute_batch("CREATE TABLE preferences (id INTEGER PRIMARY KEY CHECK(id = 1), value TEXT NOT NULL);")?;
            transaction.pragma_update(None, "user_version", 1)?;
            transaction.commit()?;
        }
        if version < 2 {
            let transaction = connection.transaction()?;
            transaction.execute_batch("CREATE TABLE application_settings (id INTEGER PRIMARY KEY CHECK(id = 1), value TEXT NOT NULL);")?;
            transaction.pragma_update(None, "user_version", 2)?;
            transaction.commit()?;
        }
        if version < 3 {
            let transaction = connection.transaction()?;
            transaction.execute_batch(
                "CREATE TABLE model_profiles (id TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL);",
            )?;
            transaction.pragma_update(None, "user_version", 3)?;
            transaction.commit()?;
        }
        if version < 4 {
            let transaction = connection.transaction()?;
            transaction.execute_batch("CREATE TABLE model_routes (id INTEGER PRIMARY KEY CHECK(id = 1), value TEXT NOT NULL);")?;
            transaction.pragma_update(None, "user_version", 4)?;
            transaction.commit()?;
        }
        Ok(Self {
            connection,
            directory: directory.to_path_buf(),
        })
    }
    pub fn directory(&self) -> &Path {
        &self.directory
    }
    pub fn load(&self) -> anyhow::Result<Preferences> {
        let json: Option<String> = self
            .connection
            .query_row("SELECT value FROM preferences WHERE id = 1", [], |row| {
                row.get(0)
            })
            .optional()?;
        match json {
            Some(json) => Ok(serde_json::from_str(&json).context("preferences are damaged")?),
            None => Ok(Preferences::default()),
        }
    }
    pub fn save(&self, preferences: &Preferences) -> anyhow::Result<()> {
        self.connection.execute("INSERT INTO preferences(id,value) VALUES(1,?1) ON CONFLICT(id) DO UPDATE SET value=excluded.value", [serde_json::to_string(preferences)?])?;
        Ok(())
    }
    pub fn load_application(&self) -> anyhow::Result<crate::settings::ApplicationSettings> {
        let json: Option<String> = self
            .connection
            .query_row(
                "SELECT value FROM application_settings WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .optional()?;
        match json {
            Some(json) => Ok(serde_json::from_str(&json).context("capture settings are damaged")?),
            None => Ok(crate::settings::ApplicationSettings::default()),
        }
    }
    pub fn save_application(
        &self,
        settings: &crate::settings::ApplicationSettings,
    ) -> anyhow::Result<()> {
        self.connection.execute("INSERT INTO application_settings(id,value) VALUES(1,?1) ON CONFLICT(id) DO UPDATE SET value=excluded.value", [serde_json::to_string(settings)?])?;
        Ok(())
    }

    pub fn model_profiles(&self) -> anyhow::Result<Vec<ModelProfile>> {
        let mut statement = self
            .connection
            .prepare("SELECT value FROM model_profiles ORDER BY id")?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        rows.map(|row| serde_json::from_str(&row?).context("model profile is damaged"))
            .collect()
    }

    pub fn save_model_profile(&self, profile: &ModelProfile) -> anyhow::Result<()> {
        if profile.id.is_empty()
            || profile.id.len() > 64
            || !profile
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            bail!("invalid model profile ID");
        }
        if profile.name.trim().is_empty()
            || profile.default_model.trim().is_empty()
            || !(1..=3600).contains(&profile.timeout_seconds)
        {
            bail!("model name, profile name and timeout from 1 to 3600 seconds are required");
        }
        if profile
            .temperature
            .is_some_and(|value| !value.is_finite() || !(0.0..=2.0).contains(&value))
        {
            bail!("invalid model temperature");
        }
        let url = url::Url::parse(&profile.base_url).context("invalid model endpoint")?;
        if !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            bail!("model endpoint must not contain credentials, query or fragment");
        }
        let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
        if url.host_str().is_none()
            || !(url.scheme() == "https"
                || (url.scheme() == "http"
                    && local
                    && profile.protocol == ModelProtocol::OpenAiCompatible))
        {
            bail!("model endpoint must use HTTPS, except for compatible local loopback services");
        }
        if profile.protocol == ModelProtocol::Anthropic
            && crate::llm::anthropic::has_unsupported_trailing_slash_path(url.path())
        {
            bail!(
                "Anthropic base URL cannot end with empty path segments such as '//' or '//v1'; remove the extra slash"
            );
        }
        self.connection.execute("INSERT INTO model_profiles(id,value) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET value=excluded.value", rusqlite::params![profile.id, serde_json::to_string(profile)?])?;
        Ok(())
    }

    pub fn delete_model_profile(&self, id: &str) -> anyhow::Result<()> {
        let transaction = rusqlite::Transaction::new_unchecked(
            &self.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let routes = read_model_routes(&transaction)?;
        if [&routes.translation, &routes.recognition, &routes.question]
            .into_iter()
            .flatten()
            .any(|route| route.profile_id == id)
        {
            bail!("model profile is used by a task route");
        }
        transaction.execute("DELETE FROM model_profiles WHERE id=?1", [id])?;
        transaction.commit()?;
        Ok(())
    }

    pub fn model_routes(&self) -> anyhow::Result<ModelRoutes> {
        read_model_routes(&self.connection)
    }

    pub fn save_model_routes(&self, routes: &ModelRoutes) -> anyhow::Result<()> {
        let transaction = rusqlite::Transaction::new_unchecked(
            &self.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        for route in [&routes.translation, &routes.recognition, &routes.question]
            .into_iter()
            .flatten()
        {
            if route
                .model_override
                .as_ref()
                .is_some_and(|value| value.trim().is_empty())
            {
                bail!("model override cannot be empty");
            }
            let exists: bool = transaction.query_row(
                "SELECT EXISTS(SELECT 1 FROM model_profiles WHERE id = ?1)",
                [&route.profile_id],
                |row| row.get(0),
            )?;
            if !exists {
                bail!("model route references a missing profile");
            }
        }
        transaction.execute("INSERT INTO model_routes(id,value) VALUES(1,?1) ON CONFLICT(id) DO UPDATE SET value=excluded.value", [serde_json::to_string(routes)?])?;
        transaction.commit()?;
        Ok(())
    }
}

fn read_model_routes(connection: &Connection) -> anyhow::Result<ModelRoutes> {
    let json: Option<String> = connection
        .query_row("SELECT value FROM model_routes WHERE id = 1", [], |row| {
            row.get(0)
        })
        .optional()?;
    match json {
        Some(json) => Ok(serde_json::from_str(&json).context("model routes are damaged")?),
        None => Ok(ModelRoutes::default()),
    }
}
