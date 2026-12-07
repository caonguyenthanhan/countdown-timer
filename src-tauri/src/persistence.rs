use crate::power::PowerAction;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;

#[cfg(windows)]
const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
#[cfg(windows)]
const MOVEFILE_WRITE_THROUGH: u32 = 0x8;

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn MoveFileExW(
        lp_existing_file_name: *const u16,
        lp_new_file_name: *const u16,
        dw_flags: u32,
    ) -> i32;
    fn GetLastError() -> u32;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionRecovery {
    None,
    Valid(PersistedSession),
    Corrupt,
}

/// Single source of truth for preference bounds and allowed enum values.
pub fn sanitize_preferences(mut prefs: Preferences) -> Preferences {
    prefs.warning_seconds = prefs.warning_seconds.clamp(10, 600);
    if prefs.theme != "light" && prefs.theme != "dark" {
        prefs.theme = "dark".to_string();
    }
    if prefs.language != "vi" && prefs.language != "en" {
        prefs.language = "vi".to_string();
    }
    prefs
}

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
    is_portable: bool,
}

impl PersistenceStore {
    /// Resolves data directory:
    /// - If `portable.flag` exists next to the executable -> `<exe_dir>/data` (True Portable Mode)
    /// - Otherwise -> `%LOCALAPPDATA%/CountdownTimer` (Standalone EXE Mode)
    pub fn resolve_app_dir() -> (PathBuf, bool) {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(parent) = exe.parent() {
                if parent.join("portable.flag").exists() {
                    return (parent.join("data"), true);
                }
            }
        }
        let dir = if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            PathBuf::from(local_app_data).join("CountdownTimer")
        } else {
            std::env::temp_dir().join("CountdownTimer")
        };
        (dir, false)
    }

    #[cfg(test)]
    pub fn new(base_dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(&base_dir);
        Self {
            base_dir,
            is_portable: false,
        }
    }

    pub fn new_resolved() -> Self {
        let (base_dir, is_portable) = Self::resolve_app_dir();
        let _ = fs::create_dir_all(&base_dir);
        Self {
            base_dir,
            is_portable,
        }
    }

    pub fn is_portable(&self) -> bool {
        self.is_portable
    }

    pub fn data_dir(&self) -> &Path {
        &self.base_dir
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
        {
            let mut f = fs::File::create(&tmp).map_err(|e| e.to_string())?;
            f.write_all(data.as_bytes()).map_err(|e| e.to_string())?;
            f.sync_all().map_err(|e| e.to_string())?;
        }
        #[cfg(windows)]
        {
            let src_wide: Vec<u16> = tmp
                .as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let dst_wide: Vec<u16> = path
                .as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let ok = unsafe {
                MoveFileExW(
                    src_wide.as_ptr(),
                    dst_wide.as_ptr(),
                    MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                )
            };
            if ok == 0 {
                let err = unsafe { GetLastError() };
                return Err(format!("MoveFileExW failed with Win32 error {}", err));
            }
            Ok(())
        }
        #[cfg(not(windows))]
        {
            fs::rename(&tmp, path).map_err(|e| e.to_string())
        }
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

    pub fn recover_stale_session(&self) -> SessionRecovery {
        let path = self.session_path();
        if !path.exists() {
            return SessionRecovery::None;
        }
        let parsed = fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<PersistedSession>(&s).ok());
        let _ = fs::remove_file(path);
        match parsed {
            Some(session) => SessionRecovery::Valid(session),
            None => SessionRecovery::Corrupt,
        }
    }

    pub fn load_preferences(&self) -> Preferences {
        let path = self.prefs_path();
        let loaded = fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<Preferences>(&s).ok())
            .unwrap_or_default();
        sanitize_preferences(loaded)
    }

    pub fn save_preferences(&self, prefs: &Preferences) -> Result<(), String> {
        let json = serde_json::to_string_pretty(prefs).map_err(|e| e.to_string())?;
        Self::write_atomic(&self.prefs_path(), &json)
    }

    /// Removes all persisted data files (session + preferences) for clean uninstall/reset.
    pub fn wipe_all_data(&self) -> Result<(), String> {
        for p in [self.session_path(), self.prefs_path()] {
            if p.exists() {
                fs::remove_file(&p).map_err(|e| e.to_string())?;
            }
        }
        // Remove empty data dir cleanly if no other files (like the EXE itself) live there
        let _ = fs::remove_dir(&self.base_dir);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t12_wipe_all_data_clears_persisted_files() {
        let dir = std::env::temp_dir().join(format!("ct_wipe_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let store = PersistenceStore::new(dir.clone());
        store.save_preferences(&Preferences::default()).unwrap();
        assert!(dir.join("preferences.json").exists());

        store.wipe_all_data().unwrap();
        assert!(!dir.join("preferences.json").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
