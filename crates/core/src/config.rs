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

pub struct SettingsDatabase {
    connection: Connection,
}
impl SettingsDatabase {
    pub fn open(directory: &Path) -> anyhow::Result<Self> {
        let mut connection = Connection::open(directory.join("settings.sqlite3"))?;
        connection.busy_timeout(std::time::Duration::from_secs(2))?;
        let version: u32 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version > 3 {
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
        Ok(Self { connection })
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
        rows.map(|row| Ok(serde_json::from_str(&row?).context("model profile is damaged")?))
            .collect()
    }

    pub fn save_model_profile(&self, profile: &ModelProfile) -> anyhow::Result<()> {
        if profile.id.is_empty() {
            bail!("model profile ID must not be empty");
        }
        self.connection.execute("INSERT INTO model_profiles(id,value) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET value=excluded.value", rusqlite::params![profile.id, serde_json::to_string(profile)?])?;
        Ok(())
    }

    pub fn delete_model_profile(&self, id: &str) -> anyhow::Result<()> {
        self.connection
            .execute("DELETE FROM model_profiles WHERE id=?1", [id])?;
        Ok(())
    }
}
