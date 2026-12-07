# D-003 — Release Signing Baseline & Key Backup Procedure

## 1. Cryptographic Identity (Pinned Public Key)

- **Algorithm:** Ed25519 (`ed25519-dalek` strict verification in `src-tauri/src/system.rs`)
- **Pinned Public Key (Hex, 32 bytes):**
  ```text
  96e723a0ecb46bed1912d03aa0b87f1e8274a5d212d908658dfbc0eb4f229b48
  ```
- **Pinned Locations (Single Source of Truth):**
  1. `src-tauri/src/system.rs` → `PINNED_RELEASE_PUBKEY_HEX`
  2. `scripts/sign-release.py` → `PINNED_PUBKEY_HEX` (auto-rejects signing if private key does not derive this exact public key)

## 2. Private Key Storage & Local Hardening

- **Local Owner Path (strictly OUTSIDE git repository):**
  `%USERPROFILE%\.power-timer-signing\ed25519_private_seed.hex`
- **NTFS ACL Hardening Applied:** Inheritance removed (`/inheritance:r`); access granted **exclusively** to `%USERNAME%` (`(F)`) and `SYSTEM` (`(F)`). No other local user or `Everyone` group has read access.
- **Absolute Rule:** NEVER commit `ed25519_private_seed.hex` to Git, logs, PR comments, or cloud plaintext folders.

## 3. Mandatory Owner Offline Backup Checklist

Before publishing `v2.0.1` via GitHub Actions:
- [ ] **Copy 1 — Password Manager Vault:** Store the 64-hex seed from `%USERPROFILE%\.power-timer-signing\ed25519_private_seed.hex` inside Owner's password manager (e.g., Bitwarden / 1Password / KeePassXC) under `Power Timer — Ed25519 Release Signing Seed`.
- [ ] **Copy 2 — Encrypted Offline Media:** Store an encrypted backup copy (e.g., BitLocker USB or KeePass `.kdbx`) offline.
- [ ] **GitHub Actions Secret:** Upload the 64-hex seed into Repository Settings → Secrets and variables → Actions → **`POWER_TIMER_SIGNING_PRIVATE_KEY`**.

## 4. Verification Chain (Fail-Closed Auto-Update)

Every update applied by `v2.0.1+` MUST pass ALL 5 gates in order:
1. **Official Repository Allowlist & Same-Tag Match:** `download_url`, `checksums_url`, and `signature_url` must all start with `https://github.com/caonguyenthanhan/countdown-timer/releases/download/vX.Y.Z/` under the exact same tag.
2. **Strict Anti-Downgrade & Anti-Replay:** Parsed SemVer of URL tag == asset filename SemVer **AND** strictly `>` running `CARGO_PKG_VERSION`.
3. **Ed25519 Strict Digital Signature:** `VerifyingKey::verify_strict(SHA256SUMS.txt, SHA256SUMS.txt.sig)` using `PINNED_RELEASE_PUBKEY_HEX`.
4. **PE Sanity + Exact SHA-256 Match:** Downloaded EXE starts with `MZ` (≥64 bytes) and SHA-256 matches the verified `SHA256SUMS.txt` entry.
5. **Transactional Swap + Launch-Health Rollback:** Backup `.bak` → atomic move → launch-health probe (1.5s) → automatic rollback restoring `.bak` if move, zero-size, spawn, or startup crash occurs.

## 5. Key Compromise / Rotation Runbook

If the private seed is ever lost or suspected compromised:
1. Revoke `POWER_TIMER_SIGNING_PRIVATE_KEY` in GitHub Secrets immediately.
2. Generate a fresh 32-byte Ed25519 keypair offline.
3. Update `PINNED_RELEASE_PUBKEY_HEX` in `src-tauri/src/system.rs` and `PINNED_PUBKEY_HEX` in `scripts/sign-release.py`.
4. Publish a new major/minor release notice instructing users to manually download the new pinned Portable EXE once.
