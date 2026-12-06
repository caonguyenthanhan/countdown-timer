use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const GITHUB_LATEST_API: &str =
    "https://api.github.com/repos/caonguyenthanhan/countdown-timer/releases/latest";
const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE_NAME: &str = "CountdownTimer";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemInfo {
    pub version: String,
    pub is_portable: bool,
    pub data_dir: String,
    pub startup_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub asset_name: Option<String>,
    pub download_url: Option<String>,
    pub checksums_url: Option<String>,
    pub release_url: String,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: String,
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

pub fn parse_semver(tag: &str) -> Option<(u64, u64, u64)> {
    let clean = tag.trim().trim_start_matches('v').split('-').next()?;
    let mut parts = clean.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

pub fn extract_sha256_for_asset(checksums_text: &str, asset_name: &str) -> Option<String> {
    for line in checksums_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        if name.eq_ignore_ascii_case(asset_name) && hash.len() == 64 {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

pub fn is_startup_enabled() -> bool {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if let Ok(run_key) = hkcu.open_subkey(RUN_SUBKEY) {
            return run_key.get_value::<String, _>(RUN_VALUE_NAME).is_ok();
        }
        false
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn set_startup_enabled(enabled: bool) -> Result<bool, String> {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (run_key, _) = hkcu
            .create_subkey(RUN_SUBKEY)
            .map_err(|e| format!("Cannot open Startup registry key: {}", e))?;

        if enabled {
            let exe = std::env::current_exe()
                .map_err(|e| format!("Cannot resolve current exe path: {}", e))?;
            let value = format!("\"{}\"", exe.display());
            run_key
                .set_value(RUN_VALUE_NAME, &value)
                .map_err(|e| format!("Cannot write Startup registry value: {}", e))?;
            Ok(true)
        } else {
            let _ = run_key.delete_value(RUN_VALUE_NAME);
            Ok(false)
        }
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Ok(false)
    }
}

pub fn check_github_update(current_version: &str) -> Result<UpdateInfo, String> {
    let client = reqwest::blocking::Client::builder()
        .user_agent("CountdownTimer-Updater/2.0")
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| format!("HTTP client error: {}", e))?;

    let resp = client
        .get(GITHUB_LATEST_API)
        .send()
        .map_err(|e| format!("Cannot reach GitHub Releases: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("GitHub Releases returned HTTP {}", resp.status()));
    }

    let release: GithubRelease = resp
        .json()
        .map_err(|e| format!("Invalid GitHub release payload: {}", e))?;

    let latest_clean = release.tag_name.trim_start_matches('v').to_string();
    let update_available = is_newer_version(current_version, &latest_clean);

    let exe_asset = release
        .assets
        .iter()
        .find(|a| a.name.to_ascii_lowercase().ends_with(".exe"));
    let checksum_asset = release
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"));

    Ok(UpdateInfo {
        current_version: current_version.to_string(),
        latest_version: latest_clean,
        update_available,
        asset_name: exe_asset.map(|a| a.name.clone()),
        download_url: exe_asset.map(|a| a.browser_download_url.clone()),
        checksums_url: checksum_asset.map(|a| a.browser_download_url.clone()),
        release_url: release.html_url,
    })
}

/// Downloads the release EXE + SHA256SUMS.txt, verifies SHA-256 strictly,
/// and stages an atomic self-replacement batch helper that swaps the EXE once this PID exits.
pub fn download_verify_and_stage_update(
    download_url: &str,
    checksums_url: &str,
    asset_name: &str,
) -> Result<(), String> {
    if !download_url.starts_with("https://github.com/caonguyenthanhan/countdown-timer/")
        || !checksums_url.starts_with("https://github.com/caonguyenthanhan/countdown-timer/")
    {
        return Err("Update URL rejected: must originate from official repository".to_string());
    }

    let client = reqwest::blocking::Client::builder()
        .user_agent("CountdownTimer-Updater/2.0")
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| format!("HTTP client error: {}", e))?;

    let checksums_text = client
        .get(checksums_url)
        .send()
        .map_err(|e| format!("Failed to fetch SHA256SUMS.txt: {}", e))?
        .error_for_status()
        .map_err(|e| format!("SHA256SUMS.txt HTTP error: {}", e))?
        .text()
        .map_err(|e| format!("Failed reading SHA256SUMS.txt: {}", e))?;

    let expected_hash = extract_sha256_for_asset(&checksums_text, asset_name)
        .ok_or_else(|| format!("No SHA-256 entry found for {}", asset_name))?;

    let bytes = client
        .get(download_url)
        .send()
        .map_err(|e| format!("Failed to download update binary: {}", e))?
        .error_for_status()
        .map_err(|e| format!("Update binary HTTP error: {}", e))?
        .bytes()
        .map_err(|e| format!("Failed reading update binary: {}", e))?;

    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let actual_hash: String = hasher.finalize().iter().map(|b| format!("{:02x}", b)).collect();

    if actual_hash != expected_hash {
        return Err(format!(
            "SHA-256 mismatch! Expected {}, got {} — update aborted.",
            expected_hash, actual_hash
        ));
    }

    let current_exe =
        std::env::current_exe().map_err(|e| format!("Cannot locate current exe: {}", e))?;
    let exe_dir = current_exe
        .parent()
        .ok_or_else(|| "Cannot resolve exe directory".to_string())?;
    let staged_exe = exe_dir.join("CountdownTimer.update.exe");
    let mut f = fs::File::create(&staged_exe).map_err(|e| e.to_string())?;
    f.write_all(&bytes).map_err(|e| e.to_string())?;
    drop(f);

    let pid = std::process::id();
    let updater_cmd = std::env::temp_dir().join(format!("ct_swap_{}.cmd", pid));
    let script = format!(
        "@echo off\r\n:wait\r\ntasklist /FI \"PID eq {pid}\" 2>NUL | find /I \"{pid}\" >NUL\r\nif not errorlevel 1 (\r\n  timeout /t 1 /nobreak >NUL\r\n  goto wait\r\n)\r\nmove /Y \"{staged}\" \"{target}\" >NUL\r\nstart \"\" \"{target}\"\r\ndel \"%~f0\" >NUL 2>&1\r\n",
        pid = pid,
        staged = staged_exe.display(),
        target = current_exe.display()
    );
    fs::write(&updater_cmd, script).map_err(|e| e.to_string())?;

    let mut cmd = Command::new("cmd.exe");
    cmd.args(["/C", &updater_cmd.to_string_lossy()]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.spawn()
        .map_err(|e| format!("Failed to launch updater swap script: {}", e))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t13_semver_and_sha256_parsing() {
        assert!(is_newer_version("2.0.0", "2.0.1"));
        assert!(is_newer_version("2.0.0", "2.1.0"));
        assert!(!is_newer_version("2.0.0", "2.0.0"));
        assert!(!is_newer_version("2.1.0", "2.0.9"));

        let sums = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855  CountdownTimer-v2.0.0-win-x64.exe\n";
        assert_eq!(
            extract_sha256_for_asset(sums, "CountdownTimer-v2.0.0-win-x64.exe").as_deref(),
            Some("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
        );
        assert_eq!(extract_sha256_for_asset(sums, "other.exe"), None);
    }
}
