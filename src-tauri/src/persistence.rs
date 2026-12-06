use crate::power::PowerAction;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PersistedSession {
    pub action: PowerAction,
    pub mode: String,
    pub target_epoch_ms: i64,
    pub force: bool,
    pub saved_at_epoch_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Preferences {
    pub theme: String,
    pub language: String,
    pub warning_seconds: u64,
    pub force_shutdown: bool,
    pub minimize_to_tray: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme: "dark".to_string(),
            language: "vi".to_string(),
            warning_seconds: 60,
            force_shutdown: false, // Non-forced default
            minimize_to_tray: true,
        }
    }
}

pub struct PersistenceStore {
    base_dir: PathBuf,
}

impl PersistenceStore {
    pub fn default_app_dir() -> PathBuf {
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            PathBuf::from(local_app_data).join("CountdownTimer")
        } else {
            std::env::temp_dir().join("CountdownTimer")
        }
    }

    pub fn new(base_dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(&base_dir);
        Self { base_dir }
    }

    fn session_path(&self) -> PathBuf {
        self.base_dir.join("session.json")
    }

    fn prefs_path(&self) -> PathBuf {
        self.base_dir.join("preferences.json")
    }

    fn write_atomic(path: &Path, data: &str) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, data).map_err(|e| e.to_string())?;
        // On Windows, rename fails if target exists in some cases; remove first if needed.
        if path.exists() {
            let _ = fs::remove_file(path);
        }
        fs::rename(&tmp, path).map_err(|e| e.to_string())
    }

    pub fn save_session(&self, session: &PersistedSession) -> Result<(), String> {
        let json = serde_json::to_string_pretty(session).map_err(|e| e.to_string())?;
        Self::write_atomic(&self.session_path(), &json)
    }

    pub fn clear_session(&self) {
        let path = self.session_path();
        if path.exists() {
            let _ = fs::remove_file(path);
        }
    }

    /// Called once on startup. If a session file was left behind by a crash or force-kill,
    /// returns it and immediately clears it so we never auto-execute stale schedules.
    pub fn recover_stale_session(&self) -> Option<PersistedSession> {
        let path = self.session_path();
        if !path.exists() {
            return None;
        }
        let parsed = fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<PersistedSession>(&s).ok());
        let _ = fs::remove_file(path);
        parsed
    }

    pub fn load_preferences(&self) -> Preferences {
        let path = self.prefs_path();
        fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<Preferences>(&s).ok())
            .unwrap_or_default()
    }

    pub fn save_preferences(&self, prefs: &Preferences) -> Result<(), String> {
        let json = serde_json::to_string_pretty(prefs).map_err(|e| e.to_string())?;
        Self::write_atomic(&self.prefs_path(), &json)
    }
}
