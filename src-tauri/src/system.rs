use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const GITHUB_LATEST_API: &str =
    "https://api.github.com/repos/caonguyenthanhan/countdown-timer/releases/latest";
const OFFICIAL_RELEASE_PREFIX: &str =
    "https://github.com/caonguyenthanhan/countdown-timer/releases/download/";
const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE_NAME: &str = "CountdownTimer";

/// Pinned 32-byte Ed25519 release signing public key (matches private seed stored offline / GitHub Secret).
/// Every release `SHA256SUMS.txt` MUST carry a valid detached `SHA256SUMS.txt.sig` verified by this key.
pub const PINNED_RELEASE_PUBKEY_HEX: &str =
    "96e723a0ecb46bed1912d03aa0b87f1e8274a5d212d908658dfbc0eb4f229b48";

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
    pub signature_url: Option<String>,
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

pub fn decode_hex(hex_str: &str) -> Result<Vec<u8>, String> {
    let s = hex_str.trim();
    if s.len() % 2 != 0 {
        return Err("Invalid hex length".to_string());
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    let bytes = s.as_bytes();
    for i in (0..bytes.len()).step_by(2) {
        let pair = std::str::from_utf8(&bytes[i..i + 2]).map_err(|e| e.to_string())?;
        let val = u8::from_str_radix(pair, 16).map_err(|_| "Invalid hex digit".to_string())?;
        out.push(val);
    }
    Ok(out)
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

/// Extracts SemVer from release download URL (`/releases/download/vX.Y.Z/...`).
pub fn extract_version_from_release_url(url: &str) -> Option<(u64, u64, u64)> {
    let tail = url.strip_prefix(OFFICIAL_RELEASE_PREFIX)?;
    let tag = tail.split('/').next()?;
    parse_semver(tag)
}

/// Extracts SemVer from asset filename (e.g., `CountdownTimer-v2.0.2-win-x64.exe`).
pub fn extract_version_from_asset_name(asset_name: &str) -> Option<(u64, u64, u64)> {
    for part in asset_name.split('-') {
        if let Some(v) = parse_semver(part) {
            return Some(v);
        }
    }
    None
}

/// Enforces strict anti-downgrade & anti-replay:
/// - URL tag version and asset filename version must both be valid SemVer and identical.
/// - Target version MUST be strictly greater than `current_version`.
pub fn verify_no_downgrade(
    current_version: &str,
    download_url: &str,
    asset_name: &str,
) -> Result<(u64, u64, u64), String> {
    let current = parse_semver(current_version)
        .ok_or_else(|| format!("Invalid current version: {}", current_version))?;
    let url_ver = extract_version_from_release_url(download_url).ok_or_else(|| {
        format!(
            "Update rejected: cannot parse SemVer tag from URL {}",
            download_url
        )
    })?;
    let asset_ver = extract_version_from_asset_name(asset_name).ok_or_else(|| {
        format!(
            "Update rejected: cannot parse SemVer from asset name {}",
            asset_name
        )
    })?;

    if url_ver != asset_ver {
        return Err(format!(
            "Update rejected: URL version {:?} does not match asset version {:?}",
            url_ver, asset_ver
        ));
    }
    if url_ver <= current {
        return Err(format!(
            "Downgrade/replay rejected: target {:?} is not newer than current {:?}",
            url_ver, current
        ));
    }
    Ok(url_ver)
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

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect()
}

pub fn validate_official_release_urls(
    download_url: &str,
    checksums_url: &str,
    signature_url: &str,
) -> Result<(), String> {
    for (label, url) in [
        ("download_url", download_url),
        ("checksums_url", checksums_url),
        ("signature_url", signature_url),
    ] {
        if !url.starts_with(OFFICIAL_RELEASE_PREFIX) {
            return Err(format!(
                "Update rejected: {} must originate from {}",
                label, OFFICIAL_RELEASE_PREFIX
            ));
        }
    }
    // Ensure all 3 URLs point to the exact same release tag directory
    let tag_dl = extract_version_from_release_url(download_url);
    let tag_sum = extract_version_from_release_url(checksums_url);
    let tag_sig = extract_version_from_release_url(signature_url);
    if tag_dl.is_none() || tag_dl != tag_sum || tag_dl != tag_sig {
        return Err(
            "Update rejected: download, SHA256SUMS.txt, and SHA256SUMS.txt.sig must belong to the same release tag"
                .to_string(),
        );
    }
    Ok(())
}

/// Cryptographically verifies a release update payload (fail-closed):
/// 1. Strict Ed25519 signature verification over exact `checksums_bytes` using pinned public key.
/// 2. Lookup expected SHA-256 for `asset_name` inside the verified checksums manifest.
/// 3. Windows PE header sanity check (`MZ`).
/// 4. Exact SHA-256 verification of `exe_bytes`.
pub fn verify_signed_update_payload(
    pubkey_hex: &str,
    checksums_bytes: &[u8],
    sig_hex: &str,
    asset_name: &str,
    exe_bytes: &[u8],
) -> Result<String, String> {
    let pub_raw = decode_hex(pubkey_hex)
        .map_err(|e| format!("Invalid pinned public key encoding: {}", e))?;
    let pub_arr: [u8; 32] = pub_raw
        .try_into()
        .map_err(|_| "Pinned public key must be 32 bytes".to_string())?;
    let verifying_key = VerifyingKey::from_bytes(&pub_arr)
        .map_err(|e| format!("Invalid Ed25519 verifying key: {}", e))?;

    let sig_raw = decode_hex(sig_hex)
        .map_err(|e| format!("Invalid signature hex encoding: {}", e))?;
    let sig_arr: [u8; 64] = sig_raw
        .try_into()
        .map_err(|_| "Ed25519 signature must be exactly 64 bytes (128 hex chars)".to_string())?;
    let signature = Signature::from_bytes(&sig_arr);

    verifying_key
        .verify_strict(checksums_bytes, &signature)
        .map_err(|_| {
            "Ed25519 digital signature verification FAILED — update rejected!".to_string()
        })?;

    let checksums_text = std::str::from_utf8(checksums_bytes)
        .map_err(|_| "SHA256SUMS.txt is not valid UTF-8".to_string())?;
    let expected_hash = extract_sha256_for_asset(checksums_text, asset_name)
        .ok_or_else(|| format!("No SHA-256 entry found in signed manifest for {}", asset_name))?;

    if exe_bytes.len() < 64 || &exe_bytes[0..2] != b"MZ" {
        return Err(
            "Downloaded payload is not a valid Windows PE executable — update rejected".to_string(),
        );
    }

    let actual_hash = sha256_hex(exe_bytes);
    if actual_hash != expected_hash {
        return Err(format!(
            "SHA-256 mismatch! Expected {}, got {} — update rejected.",
            expected_hash, actual_hash
        ));
    }

    Ok(actual_hash)
}

/// Generates a transactional Windows swap + launch-health verification + automatic rollback script.
/// - Waits up to 15s for `wait_pid` to exit (bounded, never infinite).
/// - Creates `<target>.bak` backup before touching `<target>`.
/// - Attempts `move /Y <staged> <target>` and verifies non-zero file size.
/// - When `verify_launch` is true, launches `<target>` via PowerShell and verifies for 1.5s that
///   it starts without throwing and does not crash with a non-zero exit code.
/// - On ANY move, size, spawn, or crash failure, restores `<target>.bak` -> `<target>` (rollback),
///   cleans `<staged>`, optionally relaunches the restored healthy EXE, and exits with code 2.
pub fn build_transactional_swap_script(
    wait_pid: Option<u32>,
    staged_exe: &Path,
    target_exe: &Path,
    backup_exe: &Path,
    verify_launch: bool,
    relaunch_on_rollback: bool,
) -> String {
    let wait_block = if let Some(pid) = wait_pid {
        format!(
            "set /a retries=0\r\n:wait\r\ntasklist /FI \"PID eq {pid}\" 2>NUL | find /I \"{pid}\" >NUL\r\nif not errorlevel 1 (\r\n  set /a retries+=1\r\n  if !retries! GTR 15 goto fail_abort\r\n  timeout /t 1 /nobreak >NUL\r\n  goto wait\r\n)\r\n",
            pid = pid
        )
    } else {
        String::new()
    };

    let target_ps = target_exe.to_string_lossy().replace('\'', "''");
    let launch_block = if verify_launch {
        format!(
            "powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden -Command \"try {{ $p = Start-Process -FilePath '{target_ps}' -PassThru -ErrorAction Stop; Start-Sleep -Milliseconds 1500; $p.Refresh(); if ($p.HasExited -and $p.ExitCode -ne 0) {{ exit 99 }}; exit 0 }} catch {{ exit 98 }}\"\r\nif errorlevel 1 goto rollback\r\nif exist \"{backup}\" del /F /Q \"{backup}\" >NUL 2>&1\r\n",
            target_ps = target_ps,
            backup = backup_exe.display()
        )
    } else {
        String::new()
    };

    let relaunch_rb = if relaunch_on_rollback {
        format!("start \"\" \"{}\"\r\n", target_exe.display())
    } else {
        String::new()
    };

    format!(
        "@echo off\r\nsetlocal EnableDelayedExpansion\r\n{wait_block}if not exist \"{staged}\" goto fail_abort\r\ncopy /Y \"{target}\" \"{backup}\" >NUL\r\nif errorlevel 1 goto fail_abort\r\nmove /Y \"{staged}\" \"{target}\" >NUL\r\nif errorlevel 1 goto rollback\r\nif not exist \"{target}\" goto rollback\r\nfor %%A in (\"{target}\") do if %%~zA EQU 0 goto rollback\r\n{launch_block}(goto) 2>NUL & del /F /Q \"%~f0\" >NUL 2>&1 & exit /b 0\r\n:rollback\r\nif not exist \"{backup}\" goto rb_cleanup\r\nset /a rb_retries=0\r\n:rb_copy\r\ncopy /Y \"{backup}\" \"{target}\" >NUL 2>&1\r\nif not errorlevel 1 goto rb_cleanup\r\nset /a rb_retries+=1\r\nif !rb_retries! LSS 5 (\r\n  powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden -Command \"Start-Sleep -Milliseconds 500\"\r\n  goto rb_copy\r\n)\r\n:rb_cleanup\r\nif exist \"{staged}\" del /F /Q \"{staged}\" >NUL 2>&1\r\n{relaunch_rb}(goto) 2>NUL & del /F /Q \"%~f0\" >NUL 2>&1 & exit /b 2\r\n:fail_abort\r\nif exist \"{staged}\" del /F /Q \"{staged}\" >NUL 2>&1\r\n(goto) 2>NUL & del /F /Q \"%~f0\" >NUL 2>&1 & exit /b 1\r\n",
        wait_block = wait_block,
        staged = staged_exe.display(),
        target = target_exe.display(),
        backup = backup_exe.display(),
        launch_block = launch_block,
        relaunch_rb = relaunch_rb,
    )
}

/// Removes stale `.update.exe` staging artifacts left beside the running executable.
/// IMPORTANT (RISK-04 / BL-FORB-06): NEVER delete `.bak` here on startup because the
/// transactional swap script owns `.bak` until the 1.5s launch-health probe succeeds.
pub fn cleanup_post_update_artifacts() {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let staged = dir.join("CountdownTimer.update.exe");
            if staged.exists() {
                let _ = fs::remove_file(staged);
            }
        }
    }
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
        .user_agent("CountdownTimer-Updater/2.0.1")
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
    let sig_asset = release
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt.sig"));

    Ok(UpdateInfo {
        current_version: current_version.to_string(),
        latest_version: latest_clean,
        update_available,
        asset_name: exe_asset.map(|a| a.name.clone()),
        download_url: exe_asset.map(|a| a.browser_download_url.clone()),
        checksums_url: checksum_asset.map(|a| a.browser_download_url.clone()),
        signature_url: sig_asset.map(|a| a.browser_download_url.clone()),
        release_url: release.html_url,
    })
}

/// Downloads release EXE + SHA256SUMS.txt + SHA256SUMS.txt.sig,
/// enforces URL allowlist + strict anti-downgrade + Ed25519 signature + PE header + SHA-256,
/// then stages transactional EXE swap with launch-health probe & automatic `.bak` rollback.
pub fn download_verify_and_stage_update(
    download_url: &str,
    checksums_url: &str,
    signature_url: &str,
    asset_name: &str,
) -> Result<(), String> {
    validate_official_release_urls(download_url, checksums_url, signature_url)?;
    verify_no_downgrade(env!("CARGO_PKG_VERSION"), download_url, asset_name)?;

    let client = reqwest::blocking::Client::builder()
        .user_agent("CountdownTimer-Updater/2.0.1")
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| format!("HTTP client error: {}", e))?;

    let checksums_bytes = client
        .get(checksums_url)
        .send()
        .map_err(|e| format!("Failed to fetch SHA256SUMS.txt: {}", e))?
        .error_for_status()
        .map_err(|e| format!("SHA256SUMS.txt HTTP error: {}", e))?
        .bytes()
        .map_err(|e| format!("Failed reading SHA256SUMS.txt: {}", e))?;

    let sig_hex = client
        .get(signature_url)
        .send()
        .map_err(|e| format!("Failed to fetch SHA256SUMS.txt.sig: {}", e))?
        .error_for_status()
        .map_err(|e| format!("SHA256SUMS.txt.sig HTTP error: {}", e))?
        .text()
        .map_err(|e| format!("Failed reading SHA256SUMS.txt.sig: {}", e))?;

    let exe_bytes = client
        .get(download_url)
        .send()
        .map_err(|e| format!("Failed to download update binary: {}", e))?
        .error_for_status()
        .map_err(|e| format!("Update binary HTTP error: {}", e))?
        .bytes()
        .map_err(|e| format!("Failed reading update binary: {}", e))?;

    // Strict fail-closed Ed25519 + PE + SHA-256 verification before touching disk
    verify_signed_update_payload(
        PINNED_RELEASE_PUBKEY_HEX,
        &checksums_bytes,
        &sig_hex,
        asset_name,
        &exe_bytes,
    )?;

    let current_exe =
        std::env::current_exe().map_err(|e| format!("Cannot locate current exe: {}", e))?;
    let exe_dir = current_exe
        .parent()
        .ok_or_else(|| "Cannot resolve exe directory".to_string())?;
    let staged_exe = exe_dir.join("CountdownTimer.update.exe");
    let backup_exe = current_exe.with_extension("exe.bak");

    let mut f = fs::File::create(&staged_exe).map_err(|e| e.to_string())?;
    f.write_all(&exe_bytes).map_err(|e| e.to_string())?;
    f.sync_all().map_err(|e| e.to_string())?;
    drop(f);

    let pid = std::process::id();
    let updater_cmd = std::env::temp_dir().join(format!("ct_swap_{}.cmd", pid));
    let script = build_transactional_swap_script(
        Some(pid),
        &staged_exe,
        &current_exe,
        &backup_exe,
        true,
        true,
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
    use ed25519_dalek::{Signer, SigningKey};

    fn to_hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{:02x}", b)).collect()
    }

    #[test]
    fn t13_semver_and_sha256_parsing() {
        assert!(is_newer_version("2.0.0", "2.0.1"));
        assert!(is_newer_version("2.0.0", "2.1.0"));
        assert!(!is_newer_version("2.0.1", "2.0.1"));
        assert!(!is_newer_version("2.1.0", "2.0.9"));

        let sums = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855  CountdownTimer-v2.0.1-win-x64.exe\n";
        assert_eq!(
            extract_sha256_for_asset(sums, "CountdownTimer-v2.0.1-win-x64.exe").as_deref(),
            Some("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
        );
        assert_eq!(extract_sha256_for_asset(sums, "other.exe"), None);
    }

    #[test]
    fn t16_ed25519_signed_update_accepts_valid_and_rejects_tampered_inputs() {
        let pinned_bytes = decode_hex(PINNED_RELEASE_PUBKEY_HEX).unwrap();
        let pinned_arr: [u8; 32] = pinned_bytes.try_into().unwrap();
        assert!(VerifyingKey::from_bytes(&pinned_arr).is_ok());

        let sk = SigningKey::from_bytes(&[7u8; 32]);
        let pub_hex = to_hex(sk.verifying_key().as_bytes());
        let wrong_sk = SigningKey::from_bytes(&[9u8; 32]);

        let mut valid_exe = vec![b'M', b'Z'];
        valid_exe.extend_from_slice(&[0x90u8; 128]);
        let exe_hash = sha256_hex(&valid_exe);
        let asset = "CountdownTimer-v2.0.2-win-x64.exe";
        let manifest = format!("{}  {}\n", exe_hash, asset);
        let sig_hex = to_hex(&sk.sign(manifest.as_bytes()).to_bytes());

        // 1. Valid signed payload -> ACCEPTED
        let ok = verify_signed_update_payload(
            &pub_hex,
            manifest.as_bytes(),
            &sig_hex,
            asset,
            &valid_exe,
        );
        assert_eq!(ok.unwrap(), exe_hash);

        // 2. Signed by wrong private key -> REJECTED
        let wrong_sig = to_hex(&wrong_sk.sign(manifest.as_bytes()).to_bytes());
        assert!(verify_signed_update_payload(
            &pub_hex,
            manifest.as_bytes(),
            &wrong_sig,
            asset,
            &valid_exe
        )
        .is_err());

        // 3. Tampered manifest -> REJECTED
        let tampered_manifest = format!("{}  {}\n", "0".repeat(64), asset);
        assert!(verify_signed_update_payload(
            &pub_hex,
            tampered_manifest.as_bytes(),
            &sig_hex,
            asset,
            &valid_exe
        )
        .is_err());

        // 4. Tampered EXE bytes -> REJECTED
        let mut tampered_exe = valid_exe.clone();
        tampered_exe[10] ^= 0xFF;
        assert!(verify_signed_update_payload(
            &pub_hex,
            manifest.as_bytes(),
            &sig_hex,
            asset,
            &tampered_exe
        )
        .is_err());

        // 5. Non-PE payload even if signed -> REJECTED
        let non_pe = vec![0x00u8; 128];
        let non_pe_manifest = format!("{}  {}\n", sha256_hex(&non_pe), asset);
        let non_pe_sig = to_hex(&sk.sign(non_pe_manifest.as_bytes()).to_bytes());
        assert!(verify_signed_update_payload(
            &pub_hex,
            non_pe_manifest.as_bytes(),
            &non_pe_sig,
            asset,
            &non_pe
        )
        .is_err());

        // 6. Non-official URL -> REJECTED
        assert!(validate_official_release_urls(
            "https://evil.example/app.exe",
            "https://github.com/caonguyenthanhan/countdown-timer/releases/download/v2.0.2/SHA256SUMS.txt",
            "https://github.com/caonguyenthanhan/countdown-timer/releases/download/v2.0.2/SHA256SUMS.txt.sig",
        )
        .is_err());

        // 7. Cross-tag mix (v2.0.2 exe + v2.0.1 manifest) -> REJECTED
        assert!(validate_official_release_urls(
            "https://github.com/caonguyenthanhan/countdown-timer/releases/download/v2.0.2/CountdownTimer-v2.0.2-win-x64.exe",
            "https://github.com/caonguyenthanhan/countdown-timer/releases/download/v2.0.1/SHA256SUMS.txt",
            "https://github.com/caonguyenthanhan/countdown-timer/releases/download/v2.0.2/SHA256SUMS.txt.sig",
        )
        .is_err());
    }

    #[test]
    fn t20_anti_downgrade_and_replay_protection() {
        let base = "https://github.com/caonguyenthanhan/countdown-timer/releases/download";
        // Downgrade v2.0.1 -> v2.0.0 MUST be rejected
        assert!(verify_no_downgrade(
            "2.0.1",
            &format!("{}/v2.0.0/CountdownTimer-v2.0.0-win-x64.exe", base),
            "CountdownTimer-v2.0.0-win-x64.exe"
        )
        .is_err());

        // Replay same version v2.0.1 -> v2.0.1 MUST be rejected
        assert!(verify_no_downgrade(
            "2.0.1",
            &format!("{}/v2.0.1/CountdownTimer-v2.0.1-win-x64.exe", base),
            "CountdownTimer-v2.0.1-win-x64.exe"
        )
        .is_err());

        // Tag vs filename mismatch MUST be rejected
        assert!(verify_no_downgrade(
            "2.0.1",
            &format!("{}/v2.0.2/CountdownTimer-v2.0.0-win-x64.exe", base),
            "CountdownTimer-v2.0.0-win-x64.exe"
        )
        .is_err());

        // Valid upgrade v2.0.1 -> v2.0.2 ACCEPTED
        assert_eq!(
            verify_no_downgrade(
                "2.0.1",
                &format!("{}/v2.0.2/CountdownTimer-v2.0.2-win-x64.exe", base),
                "CountdownTimer-v2.0.2-win-x64.exe"
            )
            .unwrap(),
            (2, 0, 2)
        );
    }

    #[test]
    fn t17_transactional_exe_swap_and_rollback_on_failure() {
        let dir = std::env::temp_dir().join(format!("ct_swap_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let target = dir.join("CountdownTimer.exe");
        let staged = dir.join("CountdownTimer.update.exe");
        let backup = dir.join("CountdownTimer.exe.bak");

        // Case A: Successful swap v1 -> v2 with backup preserved
        fs::write(&target, b"MZ_OLD_V1_BINARY_PAYLOAD").unwrap();
        fs::write(&staged, b"MZ_NEW_V2_BINARY_PAYLOAD").unwrap();
        let cmd_ok = dir.join("swap_ok.cmd");
        fs::write(
            &cmd_ok,
            build_transactional_swap_script(None, &staged, &target, &backup, false, false),
        )
        .unwrap();
        let status = Command::new("cmd.exe")
            .args(["/C", &cmd_ok.to_string_lossy()])
            .status()
            .unwrap();
        assert!(status.success(), "Swap script should succeed");
        assert_eq!(fs::read(&target).unwrap(), b"MZ_NEW_V2_BINARY_PAYLOAD");
        assert_eq!(fs::read(&backup).unwrap(), b"MZ_OLD_V1_BINARY_PAYLOAD");
        assert!(!staged.exists());

        // Case B: Zero-byte corrupt staged file triggers ROLLBACK to original v2 payload
        fs::write(&staged, b"").unwrap();
        let cmd_rb = dir.join("swap_rb.cmd");
        fs::write(
            &cmd_rb,
            build_transactional_swap_script(None, &staged, &target, &backup, false, false),
        )
        .unwrap();
        let rb_status = Command::new("cmd.exe")
            .args(["/C", &cmd_rb.to_string_lossy()])
            .status()
            .unwrap();
        assert_eq!(rb_status.code(), Some(2));
        assert_eq!(fs::read(&target).unwrap(), b"MZ_NEW_V2_BINARY_PAYLOAD");
        assert!(!staged.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn t21_rollback_when_new_exe_fails_to_start_or_crashes_immediately() {
        let dir = std::env::temp_dir().join(format!("ct_launch_rb_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        // Case 1: New EXE is corrupt / unlaunchable by Windows -> Start-Process fails -> ROLLBACK
        let target_exe = dir.join("CountdownTimer.exe");
        let staged_exe = dir.join("CountdownTimer.update.exe");
        let backup_exe = dir.join("CountdownTimer.exe.bak");
        fs::write(&target_exe, b"MZ_HEALTHY_PREVIOUS_EXE").unwrap();
        fs::write(&staged_exe, b"MZ_CORRUPT_UNLAUNCHABLE_PE_IMAGE_BYTES").unwrap();

        let cmd1 = dir.join("swap_unlaunchable.cmd");
        fs::write(
            &cmd1,
            build_transactional_swap_script(
                None,
                &staged_exe,
                &target_exe,
                &backup_exe,
                true,
                false,
            ),
        )
        .unwrap();
        let st1 = Command::new("cmd.exe")
            .args(["/C", &cmd1.to_string_lossy()])
            .status()
            .unwrap();
        assert_eq!(
            st1.code(),
            Some(2),
            "Unlaunchable new EXE must trigger automatic rollback (exit 2)"
        );
        assert_eq!(
            fs::read(&target_exe).unwrap(),
            b"MZ_HEALTHY_PREVIOUS_EXE",
            "Rollback must restore healthy previous EXE after spawn failure"
        );

        // Case 2: New executable launches but immediately crashes with exit code 1 -> ROLLBACK
        let target_cmd = dir.join("app_probe.cmd");
        let staged_cmd = dir.join("app_probe.update.cmd");
        let backup_cmd = dir.join("app_probe.cmd.bak");
        fs::write(&target_cmd, b"@echo off\r\nexit /b 0\r\n").unwrap();
        fs::write(&staged_cmd, b"@echo off\r\nexit /b 1\r\n").unwrap();

        let cmd2 = dir.join("swap_crash.cmd");
        fs::write(
            &cmd2,
            build_transactional_swap_script(
                None,
                &staged_cmd,
                &target_cmd,
                &backup_cmd,
                true,
                false,
            ),
        )
        .unwrap();
        let st2 = Command::new("cmd.exe")
            .args(["/C", &cmd2.to_string_lossy()])
            .status()
            .unwrap();
        assert_eq!(
            st2.code(),
            Some(2),
            "Crashing new binary must trigger automatic rollback (exit 2)"
        );
        assert_eq!(
            fs::read(&target_cmd).unwrap(),
            b"@echo off\r\nexit /b 0\r\n",
            "Rollback must restore previous healthy binary after crash"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn t25_rollback_survives_startup_and_deletes_bak_only_after_probe_pass() {
        let dir = std::env::temp_dir().join(format!(
            "ct_t25_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();

        // Case A: Crashing v2 binary (does NOT delete .bak on startup anymore) exits 1 at ~400ms
        // -> 1.5s probe detects crash, triggers :rollback (exit 2), and restores HEALTHY_V1!
        let target_crash = dir.join("app_crash.cmd");
        let staged_crash = dir.join("app_crash.update.cmd");
        let backup_crash = dir.join("app_crash.cmd.bak");
        let v1_bytes = b"@echo off\r\nrem HEALTHY_V1\r\nexit /b 0\r\n";
        let v2_crash_bytes = b"@echo off\r\npowershell.exe -NoProfile -NonInteractive -WindowStyle Hidden -Command \"Start-Sleep -Milliseconds 350\"\r\nexit /b 1\r\n";
        fs::write(&target_crash, v1_bytes).unwrap();
        fs::write(&staged_crash, v2_crash_bytes).unwrap();

        let swap_crash = dir.join("swap_crash_t25.cmd");
        fs::write(
            &swap_crash,
            build_transactional_swap_script(
                None,
                &staged_crash,
                &target_crash,
                &backup_crash,
                true,
                false,
            ),
        )
        .unwrap();
        let st_crash = Command::new("cmd.exe")
            .args(["/C", &swap_crash.to_string_lossy()])
            .status()
            .unwrap();
        assert_eq!(st_crash.code(), Some(2), "Crash within 1.5s probe must exit 2 (rollback)");
        assert_eq!(
            fs::read(&target_crash).unwrap(),
            v1_bytes,
            "Rollback MUST restore HEALTHY_V1 intact"
        );
        assert!(
            backup_crash.exists(),
            "Backup must survive during rollback (never deleted before probe succeeds)"
        );

        // Case B: Healthy v2 binary passes 1.5s probe -> swap script exits 0 AND deletes .bak!
        let target_ok = dir.join("app_ok.cmd");
        let staged_ok = dir.join("app_ok.update.cmd");
        let backup_ok = dir.join("app_ok.cmd.bak");
        let v2_ok_bytes = b"@echo off\r\nrem HEALTHY_V2\r\nexit /b 0\r\n";
        fs::write(&target_ok, v1_bytes).unwrap();
        fs::write(&staged_ok, v2_ok_bytes).unwrap();

        let swap_ok = dir.join("swap_ok_t25.cmd");
        fs::write(
            &swap_ok,
            build_transactional_swap_script(
                None,
                &staged_ok,
                &target_ok,
                &backup_ok,
                true,
                false,
            ),
        )
        .unwrap();
        let st_ok = Command::new("cmd.exe")
            .args(["/C", &swap_ok.to_string_lossy()])
            .status()
            .unwrap();
        assert_eq!(st_ok.code(), Some(0), "Healthy v2 passing probe must exit 0");
        assert_eq!(fs::read(&target_ok).unwrap(), v2_ok_bytes);
        assert!(
            !backup_ok.exists(),
            "Swap script MUST delete .bak cleanly ONLY AFTER 1.5s probe passes"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
