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
    pub fn route(&self, slot: crate::llm::service::TaskSlot) -> Option<&ModelRoute> {
        use crate::llm::service::TaskSlot;
        match slot {
            TaskSlot::Translation => self.translation.as_ref(),
            TaskSlot::Recognition => self.recognition.as_ref(),
            TaskSlot::Question => self.question.as_ref(),
        }
    }
    pub fn route_mut(&mut self, slot: crate::llm::service::TaskSlot) -> &mut Option<ModelRoute> {
        use crate::llm::service::TaskSlot;
        match slot {
            TaskSlot::Translation => &mut self.translation,
            TaskSlot::Recognition => &mut self.recognition,
            TaskSlot::Question => &mut self.question,
        }
    }
    pub fn question_route(&self) -> Option<&ModelRoute> {
        self.question.as_ref().or(self.recognition.as_ref())
    }
}

struct DatabaseState {
    connection: Connection,
    application: Option<(i64, crate::settings::ApplicationSettings)>,
}
#[derive(Clone)]
pub struct SettingsDatabase {
    state: std::sync::Arc<std::sync::Mutex<DatabaseState>>,
    directory: PathBuf,
}
impl SettingsDatabase {
    pub fn open(directory: &Path) -> anyhow::Result<Self> {
        use std::sync::{Arc, Mutex, OnceLock, Weak};
        static OPEN: OnceLock<
            Mutex<std::collections::BTreeMap<PathBuf, Weak<Mutex<DatabaseState>>>>,
        > = OnceLock::new();
        let directory = directory.canonicalize()?;
        let mut open = OPEN
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        open.retain(|_, weak| weak.strong_count() > 0);
        if let Some(state) = open.get(&directory).and_then(Weak::upgrade) {
            return Ok(Self { state, directory });
        }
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
        let state = Arc::new(Mutex::new(DatabaseState {
            connection,
            application: None,
        }));
        open.insert(directory.clone(), Arc::downgrade(&state));
        Ok(Self { state, directory })
    }
    pub fn directory(&self) -> &Path {
        &self.directory
    }
    pub fn load(&self) -> anyhow::Result<Preferences> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let connection = &mut state.connection;
        let json: Option<String> = connection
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
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let connection = &mut state.connection;
        connection.execute("INSERT INTO preferences(id,value) VALUES(1,?1) ON CONFLICT(id) DO UPDATE SET value=excluded.value", [serde_json::to_string(preferences)?])?;
        Ok(())
    }
    pub fn load_application(&self) -> anyhow::Result<crate::settings::ApplicationSettings> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let version: i64 = state
            .connection
            .pragma_query_value(None, "data_version", |row| row.get(0))?;
        if let Some((cached_version, settings)) = &state.application
            && *cached_version == version
        {
            return Ok(settings.clone());
        }
        let settings = read_application(&state.connection)?;
        state.application = Some((version, settings));
        Ok(state.application.as_ref().unwrap().1.clone())
    }
    /// Read-modify-write one application section without losing a concurrent edit.
    pub fn update_application(
        &self,
        change: impl FnOnce(&mut crate::settings::ApplicationSettings) -> anyhow::Result<()>,
    ) -> anyhow::Result<crate::settings::ApplicationSettings> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let transaction = state
            .connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let mut settings = read_application(&transaction)?;
        change(&mut settings)?;
        write_application(&transaction, &settings)?;
        transaction.commit()?;
        let version = state
            .connection
            .pragma_query_value(None, "data_version", |row| row.get(0))?;
        state.application = Some((version, settings.clone()));
        Ok(settings)
    }
    pub fn save_application(
        &self,
        settings: &crate::settings::ApplicationSettings,
    ) -> anyhow::Result<()> {
        self.update_application(|next| {
            *next = settings.clone();
            Ok(())
        })?;
        Ok(())
    }
    pub fn model_profiles(&self) -> anyhow::Result<Vec<ModelProfile>> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let connection = &mut state.connection;
        let mut statement = connection.prepare("SELECT value FROM model_profiles ORDER BY id")?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        rows.map(|row| serde_json::from_str(&row?).context("model profile is damaged"))
            .collect()
    }

    pub fn save_model_profile(&self, profile: &ModelProfile) -> anyhow::Result<()> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let connection = &mut state.connection;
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
        connection.execute("INSERT INTO model_profiles(id,value) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET value=excluded.value", rusqlite::params![profile.id, serde_json::to_string(profile)?])?;
        Ok(())
    }

    pub fn delete_model_profile(&self, id: &str) -> anyhow::Result<()> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let connection = &mut state.connection;
        let transaction = rusqlite::Transaction::new_unchecked(
            connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let mut routes = read_model_routes(&transaction)?;
        let translation_channel = read_application(&transaction)?.translation.channel;
        let translation_active = translation_channel == crate::settings::TranslationChannel::Model;
        let used = [&routes.recognition, &routes.question]
            .into_iter()
            .flatten()
            .any(|route| route.profile_id == id)
            || (translation_active
                && routes
                    .translation
                    .as_ref()
                    .is_some_and(|route| route.profile_id == id));
        if used {
            bail!("model profile is used by a task route");
        }
        if !translation_active
            && routes
                .translation
                .as_ref()
                .is_some_and(|route| route.profile_id == id)
        {
            routes.translation = None;
            transaction.execute(
                "INSERT INTO model_routes(id,value) VALUES(1,?1) ON CONFLICT(id) DO UPDATE SET value=excluded.value",
                [serde_json::to_string(&routes)?],
            )?;
        }
        transaction.execute("DELETE FROM model_profiles WHERE id=?1", [id])?;
        transaction.commit()?;
        Ok(())
    }

    pub fn model_routes(&self) -> anyhow::Result<ModelRoutes> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let connection = &mut state.connection;
        read_model_routes(connection)
    }

    pub fn save_model_routes(&self, routes: &ModelRoutes) -> anyhow::Result<()> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let connection = &mut state.connection;
        let transaction = rusqlite::Transaction::new_unchecked(
            connection,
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
    /// Slot one selects its backend and model binding in the same commit.
    pub fn select_translation_route(
        &self,
        channel: crate::settings::TranslationChannel,
        profile: Option<&str>,
    ) -> anyhow::Result<()> {
        use crate::settings::TranslationChannel;
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let transaction = state
            .connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let mut routes = read_model_routes(&transaction)?;
        if channel == TranslationChannel::Model {
            let profile =
                profile.ok_or_else(|| anyhow::anyhow!("model route requires a profile"))?;
            let exists: bool = transaction.query_row(
                "SELECT EXISTS(SELECT 1 FROM model_profiles WHERE id=?1)",
                [profile],
                |row| row.get(0),
            )?;
            anyhow::ensure!(exists, "model route references a missing profile");
            let model_override = routes
                .translation
                .as_ref()
                .filter(|route| route.profile_id == profile)
                .and_then(|route| route.model_override.clone());
            routes.translation = Some(ModelRoute {
                profile_id: profile.into(),
                model_override,
            });
        } else {
            routes.translation = None;
        }
        transaction.execute(
            "INSERT INTO model_routes(id,value) VALUES(1,?1) ON CONFLICT(id) DO UPDATE SET value=excluded.value",
            [serde_json::to_string(&routes)?],
        )?;
        let mut settings = read_application(&transaction)?;
        settings.translation.channel = channel;
        write_application(&transaction, &settings)?;
        transaction.commit()?;
        state.application = None;
        Ok(())
    }

    /// Atomically update translation languages and optionally the active channel
    /// inside a single Immediate transaction, without erasing an inactive Slot 1
    /// model binding (so temporary Model -> Google -> Model toggles preserve it).
    pub fn save_translation_preferences(
        &self,
        channel: Option<crate::settings::TranslationChannel>,
        from: &str,
        to: &str,
    ) -> anyhow::Result<crate::settings::ApplicationSettings> {
        self.update_translation_preferences(channel, Some((from, to)))
    }

    /// Change only the channel, preserving languages saved by another window.
    /// `None` reconciles a legacy unconfigured Model channel without changing
    /// any valid channel or inactive model binding.
    pub fn save_translation_channel(
        &self,
        channel: Option<crate::settings::TranslationChannel>,
    ) -> anyhow::Result<crate::settings::ApplicationSettings> {
        self.update_translation_preferences(channel, None)
    }

    fn update_translation_preferences(
        &self,
        channel: Option<crate::settings::TranslationChannel>,
        languages: Option<(&str, &str)>,
    ) -> anyhow::Result<crate::settings::ApplicationSettings> {
        use crate::settings::TranslationChannel;
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let transaction = state
            .connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if let Some((from, to)) = languages {
            anyhow::ensure!(
                crate::translation::valid_language(from, true)
                    && crate::translation::valid_language(to, false),
                "Invalid translation language"
            );
        }
        let routes = read_model_routes(&transaction)?;
        if channel == Some(TranslationChannel::Model) && routes.translation.is_none() {
            return Err(crate::llm::LlmError::Unconfigured.into());
        }
        let mut settings = read_application(&transaction)?;
        if let Some((from, to)) = languages {
            settings.translation.alternate_target = crate::translation::resolve_alternate_target(
                to,
                &settings.translation.target,
                &settings.translation.alternate_target,
            );
            settings.translation.source = from.into();
            settings.translation.target = to.into();
        }
        if let Some(channel) = channel {
            settings.translation.channel = channel;
        }
        // Repair legacy Model-without-Slot-1 settings in the execution transaction.
        // Explicit Model selection above still rejects the missing binding.
        if settings.translation.channel == TranslationChannel::Model && routes.translation.is_none()
        {
            settings.translation.channel = TranslationChannel::Google;
        }
        write_application(&transaction, &settings)?;
        transaction.commit()?;
        state.application = None;
        Ok(settings)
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

fn read_application(
    connection: &Connection,
) -> anyhow::Result<crate::settings::ApplicationSettings> {
    let json: Option<String> = connection
        .query_row(
            "SELECT value FROM application_settings WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .optional()?;
    Ok(json
        .map(|value| serde_json::from_str(&value).context("application settings are damaged"))
        .transpose()?
        .unwrap_or_default())
}

fn write_application(
    connection: &Connection,
    settings: &crate::settings::ApplicationSettings,
) -> anyhow::Result<()> {
    connection.execute(
        "INSERT INTO application_settings(id,value) VALUES(1,?1) ON CONFLICT(id) DO UPDATE SET value=excluded.value",
        [serde_json::to_string(settings)?],
    )?;
    Ok(())
}
