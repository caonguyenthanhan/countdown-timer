# Release & Auto-Update Security Guide (D-001)

> **Gate Policy:** Do **NOT** publish a production release or trigger `.github/workflows/release.yml` before **AI-Manager Gate** and **Owner Acceptance**.

## 1. Generate Ed25519 Signing Keypair (One-Time, Offline)

```powershell
npx tauri signer generate -w "$env:USERPROFILE\.tauri\countdown-timer.key"
```

1. Copy the generated **public key** string into `src-tauri/tauri.conf.json` → `plugins.updater.pubkey`.
2. Store the **private key** content and password in GitHub Repository Secrets (never commit private keys to git):
   - `TAURI_SIGNING_PRIVATE_KEY`
   - `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`

## 2. Publishing a Signed Release (Post Owner Acceptance)

1. Merge `feat/countdown-timer-v2` into `main` after Owner Acceptance.
2. In GitHub Actions, trigger **Release Countdown Timer (Gated)** (`workflow_dispatch`) with:
   - `tag`: `v2.0.0`
   - `draft`: `true` (verify artifacts & SHA256 before clicking Publish)
3. The workflow runs `npm run check`, `npm test`, and `cargo test` first; only on 100% green does it build the signed NSIS installer and `latest.json` updater manifest.
