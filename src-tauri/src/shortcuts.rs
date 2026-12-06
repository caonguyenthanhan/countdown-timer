use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const OWNERSHIP_MARKER: &str = "[PowerTimer-Managed]";

const ICON_SHUTDOWN: &[u8] = include_bytes!("../icons/shortcut-shutdown.ico");
const ICON_RESTART: &[u8] = include_bytes!("../icons/shortcut-restart.ico");
const ICON_HIBERNATE: &[u8] = include_bytes!("../icons/shortcut-hibernate.ico");
const ICON_SCHEDULE: &[u8] = include_bytes!("../icons/shortcut-schedule.ico");

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShortcutSpec {
    pub id: &'static str,
    pub file_name: &'static str,
    pub target_path: String,
    pub arguments: String,
    pub command_preview: String,
    pub accent_color: &'static str,
    pub icon_file: &'static str,
    pub description: &'static str,
    pub requires_hibernate: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShortcutItemStatus {
    pub id: String,
    pub file_name: String,
    pub command_preview: String,
    pub accent_color: String,
    pub exists: bool,
    pub managed: bool,
    pub available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShortcutsStatus {
    pub desktop_dir: String,
    pub hibernate_available: bool,
    pub installed_count: usize,
    pub items: Vec<ShortcutItemStatus>,
}

/// Read-only check of Windows Hibernate availability.
/// Never modifies any Windows power configuration.
pub fn is_hibernate_available() -> bool {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_LOCAL_MACHINE;
        use winreg::RegKey;
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        if let Ok(key) = hklm.open_subkey(r"SYSTEM\CurrentControlSet\Control\Power") {
            if let Ok(enabled) = key.get_value::<u32, _>("HibernateEnabled") {
                return enabled != 0;
            }
            if let Ok(enabled) = key.get_value::<u32, _>("HibernateEnabledDefault") {
                return enabled != 0;
            }
        }
        Path::new(r"C:\hiberfil.sys").exists()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Builds the 4 Quick Power Shortcut specs.
/// - Three power shortcuts execute Windows `shutdown.exe` directly (never launching Power Timer).
/// - Strictly omits `/f` and `/hybrid`.
/// - Every description embeds `OWNERSHIP_MARKER` so non-app shortcuts are never modified or deleted.
pub fn build_shortcut_specs(current_exe: &Path) -> Vec<ShortcutSpec> {
    let shutdown_exe = r"C:\Windows\System32\shutdown.exe".to_string();
    let exe_str = current_exe.to_string_lossy().to_string();
    let exe_name = current_exe
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "CountdownTimer.exe".to_string());

    vec![
        ShortcutSpec {
            id: "shutdown",
            file_name: "Power Timer - Shutdown.lnk",
            target_path: shutdown_exe.clone(),
            arguments: "/s /t 0".to_string(),
            command_preview: "shutdown.exe /s /t 0".to_string(),
            accent_color: "#FF9A9A",
            icon_file: "shortcut-shutdown.ico",
            description: "[PowerTimer-Managed] Full Shutdown (non-forced, immediate)",
            requires_hibernate: false,
        },
        ShortcutSpec {
            id: "restart",
            file_name: "Power Timer - Restart.lnk",
            target_path: shutdown_exe.clone(),
            arguments: "/r /t 0".to_string(),
            command_preview: "shutdown.exe /r /t 0".to_string(),
            accent_color: "#F2C47E",
            icon_file: "shortcut-restart.ico",
            description: "[PowerTimer-Managed] Full Restart (non-forced, immediate)",
            requires_hibernate: false,
        },
        ShortcutSpec {
            id: "hibernate",
            file_name: "Power Timer - Hibernate.lnk",
            target_path: shutdown_exe,
            arguments: "/h".to_string(),
            command_preview: "shutdown.exe /h".to_string(),
            accent_color: "#82D9BB",
            icon_file: "shortcut-hibernate.ico",
            description: "[PowerTimer-Managed] Hibernate Windows (immediate)",
            requires_hibernate: true,
        },
        ShortcutSpec {
            id: "schedule",
            file_name: "Power Timer - Schedule.lnk",
            target_path: exe_str,
            arguments: String::new(),
            command_preview: exe_name,
            accent_color: "#A3E9D3",
            icon_file: "shortcut-schedule.ico",
            description: "[PowerTimer-Managed] Open Power Timer scheduling window",
            requires_hibernate: false,
        },
    ]
}

fn resolve_desktop_dir() -> Result<PathBuf, String> {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("powershell.exe");
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "[Environment]::GetFolderPath('Desktop')",
        ]);
        cmd.creation_flags(CREATE_NO_WINDOW);
        if let Ok(out) = cmd.output() {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !s.is_empty() {
                    return Ok(PathBuf::from(s));
                }
            }
        }
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        return Ok(PathBuf::from(profile).join("Desktop"));
    }
    Err("Unable to resolve Desktop directory".to_string())
}

fn extract_icon(data_dir: &Path, icon_file: &str) -> Result<PathBuf, String> {
    let icon_dir = data_dir.join("icons");
    fs::create_dir_all(&icon_dir).map_err(|e| format!("Cannot create icons dir: {}", e))?;
    let bytes: &[u8] = match icon_file {
        "shortcut-shutdown.ico" => ICON_SHUTDOWN,
        "shortcut-restart.ico" => ICON_RESTART,
        "shortcut-hibernate.ico" => ICON_HIBERNATE,
        "shortcut-schedule.ico" => ICON_SCHEDULE,
        _ => return Err(format!("Unknown icon file: {}", icon_file)),
    };
    let dest = icon_dir.join(icon_file);
    fs::write(&dest, bytes).map_err(|e| format!("Failed writing icon {}: {}", icon_file, e))?;
    Ok(dest)
}

fn ps_escape(s: &str) -> String {
    s.replace('\'', "''")
}

/// Inspects an existing `.lnk` file's Description to verify it is owned by Power Timer.
/// Never touches shortcuts that do not carry `OWNERSHIP_MARKER`.
fn is_managed_shortcut(lnk_path: &Path) -> bool {
    if !lnk_path.exists() {
        return false;
    }
    #[cfg(windows)]
    {
        let script = format!(
            "$ws = New-Object -ComObject WScript.Shell; $s = $ws.CreateShortcut('{}'); Write-Output $s.Description",
            ps_escape(&lnk_path.to_string_lossy())
        );
        let mut cmd = Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
        cmd.creation_flags(CREATE_NO_WINDOW);
        if let Ok(out) = cmd.output() {
            if out.status.success() {
                let desc = String::from_utf8_lossy(&out.stdout);
                return desc.contains(OWNERSHIP_MARKER);
            }
        }
        false
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn get_shortcuts_status(_data_dir: &Path) -> Result<ShortcutsStatus, String> {
    let desktop = resolve_desktop_dir()?;
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("CountdownTimer.exe"));
    let specs = build_shortcut_specs(&exe);
    let hib = is_hibernate_available();

    let mut installed_count = 0usize;
    let items = specs
        .iter()
        .map(|spec| {
            let lnk = desktop.join(spec.file_name);
            let exists = lnk.exists();
            let managed = if exists {
                is_managed_shortcut(&lnk)
            } else {
                false
            };
            if exists && managed {
                installed_count += 1;
            }
            ShortcutItemStatus {
                id: spec.id.to_string(),
                file_name: spec.file_name.to_string(),
                command_preview: spec.command_preview.clone(),
                accent_color: spec.accent_color.to_string(),
                exists,
                managed,
                available: !spec.requires_hibernate || hib,
            }
        })
        .collect();

    Ok(ShortcutsStatus {
        desktop_dir: desktop.to_string_lossy().to_string(),
        hibernate_available: hib,
        installed_count,
        items,
    })
}

/// Creates or updates ONLY the user-selected shortcut IDs on Desktop.
/// Refuses to overwrite any existing `.lnk` file that does not carry `OWNERSHIP_MARKER`.
pub fn apply_quick_shortcuts(
    data_dir: &Path,
    selected_ids: &[String],
) -> Result<ShortcutsStatus, String> {
    if selected_ids.is_empty() {
        return Err("Select at least one shortcut to create or update".to_string());
    }
    let desktop = resolve_desktop_dir()?;
    let exe = std::env::current_exe().map_err(|e| format!("Cannot resolve exe path: {}", e))?;
    let hib = is_hibernate_available();
    let specs = build_shortcut_specs(&exe);

    let mut ps_lines = vec!["$ws = New-Object -ComObject WScript.Shell".to_string()];
    let mut created_any = false;

    for id in selected_ids {
        let Some(spec) = specs.iter().find(|s| s.id == id.as_str()) else {
            return Err(format!("Unknown shortcut id: {}", id));
        };
        if spec.requires_hibernate && !hib {
            continue;
        }
        let lnk_path = desktop.join(spec.file_name);
        if lnk_path.exists() && !is_managed_shortcut(&lnk_path) {
            return Err(format!(
                "Refused to overwrite non-app shortcut: {}",
                spec.file_name
            ));
        }

        let icon_path = extract_icon(data_dir, spec.icon_file)?;
        let win_style = if spec.id == "schedule" { 1 } else { 7 };
        ps_lines.push(format!(
            "$s = $ws.CreateShortcut('{}'); $s.TargetPath = '{}'; $s.Arguments = '{}'; $s.IconLocation = '{},0'; $s.Description = '{}'; $s.WindowStyle = {}; $s.Save()",
            ps_escape(&lnk_path.to_string_lossy()),
            ps_escape(&spec.target_path),
            ps_escape(&spec.arguments),
            ps_escape(&icon_path.to_string_lossy()),
            ps_escape(spec.description),
            win_style,
        ));
        created_any = true;
    }

    if created_any {
        let script = ps_lines.join("; ");
        let mut cmd = Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let output = cmd
            .output()
            .map_err(|e| format!("Failed to run shortcut creation: {}", e))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(if stderr.is_empty() {
                "Shortcut creation failed".to_string()
            } else {
                stderr
            });
        }
    }

    get_shortcuts_status(data_dir)
}

/// Deletes a single managed shortcut by ID. Never removes non-app shortcuts.
pub fn remove_single_shortcut(data_dir: &Path, id: &str) -> Result<ShortcutsStatus, String> {
    let desktop = resolve_desktop_dir()?;
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("CountdownTimer.exe"));
    let specs = build_shortcut_specs(&exe);
    let Some(spec) = specs.iter().find(|s| s.id == id) else {
        return Err(format!("Unknown shortcut id: {}", id));
    };

    let lnk = desktop.join(spec.file_name);
    if lnk.exists() {
        if !is_managed_shortcut(&lnk) {
            return Err(format!(
                "Refused to delete non-app shortcut: {}",
                spec.file_name
            ));
        }
        fs::remove_file(&lnk).map_err(|e| format!("Failed to remove {}: {}", spec.file_name, e))?;
    }

    let status = get_shortcuts_status(data_dir)?;
    if status.installed_count == 0 {
        let icon_dir = data_dir.join("icons");
        if icon_dir.exists() {
            let _ = fs::remove_dir_all(&icon_dir);
        }
    }
    Ok(status)
}

/// Removes all managed shortcuts owned by Power Timer. Never removes non-app shortcuts.
pub fn remove_quick_shortcuts(data_dir: &Path) -> Result<ShortcutsStatus, String> {
    let desktop = resolve_desktop_dir()?;
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("CountdownTimer.exe"));
    for spec in build_shortcut_specs(&exe) {
        let lnk = desktop.join(spec.file_name);
        if lnk.exists() && is_managed_shortcut(&lnk) {
            let _ = fs::remove_file(&lnk);
        }
    }
    let icon_dir = data_dir.join("icons");
    if icon_dir.exists() {
        let _ = fs::remove_dir_all(&icon_dir);
    }
    get_shortcuts_status(data_dir)
}

/// Opens Desktop folder in Windows Explorer so user can right-click -> Pin to taskbar manually.
/// Zero Registry hacks!
pub fn open_desktop_folder() -> Result<(), String> {
    let desktop = resolve_desktop_dir()?;
    #[cfg(windows)]
    {
        Command::new("explorer.exe")
            .arg(&desktop)
            .spawn()
            .map_err(|e| format!("Failed to open Desktop folder: {}", e))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t14_shortcut_specs_omit_force_and_hybrid_and_carry_ownership_marker() {
        let exe = PathBuf::from(r"C:\Tools\CountdownTimer.exe");
        let specs = build_shortcut_specs(&exe);
        assert_eq!(specs.len(), 4);

        for s in &specs {
            let args_lc = s.arguments.to_ascii_lowercase();
            assert!(!args_lc.contains("/f"), "Must never include /f: {:?}", s);
            assert!(
                !args_lc.contains("/hybrid"),
                "Must never include /hybrid: {:?}",
                s
            );
            assert!(
                s.description.contains(OWNERSHIP_MARKER),
                "Every managed shortcut must embed ownership marker"
            );
        }

        let shutdown = specs.iter().find(|s| s.id == "shutdown").unwrap();
        assert!(shutdown.target_path.ends_with("shutdown.exe"));
        assert_eq!(shutdown.arguments, "/s /t 0");

        let restart = specs.iter().find(|s| s.id == "restart").unwrap();
        assert!(restart.target_path.ends_with("shutdown.exe"));
        assert_eq!(restart.arguments, "/r /t 0");

        let hib = specs.iter().find(|s| s.id == "hibernate").unwrap();
        assert!(hib.target_path.ends_with("shutdown.exe"));
        assert_eq!(hib.arguments, "/h");
        assert!(hib.requires_hibernate);

        let sched = specs.iter().find(|s| s.id == "schedule").unwrap();
        assert_eq!(sched.target_path, r"C:\Tools\CountdownTimer.exe");
        assert!(sched.arguments.is_empty());
    }
}
