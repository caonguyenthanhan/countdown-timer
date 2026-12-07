#!/usr/bin/env python3
"""
Deterministic Ed25519 release signer & verifier for Countdown Timer Portable EXE.
Used identically by CI (.github/workflows/release.yml) and local dry-run verification.

Usage:
  Sign:
    python scripts/sign-release.py sign --exe <path> --asset-name <name> --out-dir <dir> [--key-file <path>]
    (reads private seed hex from env POWER_TIMER_SIGNING_PRIVATE_KEY or --key-file)

  Verify:
    python scripts/sign-release.py verify --dir <dir> --asset-name <name>
"""
from __future__ import annotations

import argparse
import hashlib
import os
import shutil
import sys
from pathlib import Path

from cryptography.hazmat.primitives.asymmetric.ed25519 import (
    Ed25519PrivateKey,
    Ed25519PublicKey,
)

# Must stay identical to PINNED_RELEASE_PUBKEY_HEX in src-tauri/src/system.rs
PINNED_PUBKEY_HEX = "96e723a0ecb46bed1912d03aa0b87f1e8274a5d212d908658dfbc0eb4f229b48"


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()


def cmd_sign(args: argparse.Namespace) -> int:
    exe_src = Path(args.exe).resolve()
    if not exe_src.is_file():
        print(f"ERROR: EXE not found: {exe_src}", file=sys.stderr)
        return 1

    seed_hex = os.environ.get("POWER_TIMER_SIGNING_PRIVATE_KEY", "").strip()
    if not seed_hex and args.key_file:
        seed_hex = Path(args.key_file).read_text(encoding="ascii").strip()
    if not seed_hex:
        print(
            "ERROR: Provide POWER_TIMER_SIGNING_PRIVATE_KEY env or --key-file",
            file=sys.stderr,
        )
        return 1

    seed = bytes.fromhex(seed_hex)
    if len(seed) != 32:
        print("ERROR: Ed25519 private seed must be 32 bytes (64 hex chars)", file=sys.stderr)
        return 1

    sk = Ed25519PrivateKey.from_private_bytes(seed)
    derived_pub_hex = sk.public_key().public_bytes_raw().hex()
    if derived_pub_hex != PINNED_PUBKEY_HEX:
        print(
            f"ERROR: Private key pubkey mismatch!\n  derived: {derived_pub_hex}\n  pinned : {PINNED_PUBKEY_HEX}",
            file=sys.stderr,
        )
        return 1

    out_dir = Path(args.out_dir).resolve()
    out_dir.mkdir(parents=True, exist_ok=True)
    asset_dst = out_dir / args.asset_name
    shutil.copy2(exe_src, asset_dst)

    digest = sha256_file(asset_dst)
    manifest_bytes = f"{digest}  {args.asset_name}\n".encode("ascii")
    manifest_path = out_dir / "SHA256SUMS.txt"
    manifest_path.write_bytes(manifest_bytes)

    sig = sk.sign(manifest_bytes)
    sig_path = out_dir / "SHA256SUMS.txt.sig"
    sig_path.write_text(sig.hex() + "\n", encoding="ascii")

    # Immediately self-verify before succeeding
    pk = Ed25519PublicKey.from_public_bytes(bytes.fromhex(PINNED_PUBKEY_HEX))
    pk.verify(sig, manifest_bytes)

    print(f"SIGNED_OK asset={args.asset_name} sha256={digest}")
    print(f"MANIFEST={manifest_path}")
    print(f"SIGNATURE={sig_path}")
    return 0


def cmd_verify(args: argparse.Namespace) -> int:
    d = Path(args.dir).resolve()
    asset_path = d / args.asset_name
    manifest_path = d / "SHA256SUMS.txt"
    sig_path = d / "SHA256SUMS.txt.sig"

    for p in (asset_path, manifest_path, sig_path):
        if not p.is_file():
            print(f"VERIFY_FAIL: missing {p}", file=sys.stderr)
            return 1

    manifest_bytes = manifest_path.read_bytes()
    sig_bytes = bytes.fromhex(sig_path.read_text(encoding="ascii").strip())
    pk = Ed25519PublicKey.from_public_bytes(bytes.fromhex(PINNED_PUBKEY_HEX))
    pk.verify(sig_bytes, manifest_bytes)

    expected = None
    for line in manifest_bytes.decode("utf-8").splitlines():
        parts = line.strip().split()
        if len(parts) >= 2 and parts[1].lstrip("*").lower() == args.asset_name.lower():
            expected = parts[0].lower()
            break
    if not expected:
        print(f"VERIFY_FAIL: {args.asset_name} not listed in SHA256SUMS.txt", file=sys.stderr)
        return 1

    actual = sha256_file(asset_path)
    if actual != expected:
        print(f"VERIFY_FAIL: sha256 mismatch expected={expected} actual={actual}", file=sys.stderr)
        return 1

    with asset_path.open("rb") as f:
        header = f.read(2)
    if header != b"MZ":
        print("VERIFY_FAIL: invalid PE header", file=sys.stderr)
        return 1

    print(f"VERIFY_OK asset={args.asset_name} sha256={actual} pubkey={PINNED_PUBKEY_HEX}")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description="Power Timer Ed25519 release signer & verifier")
    sub = parser.add_subparsers(dest="cmd", required=True)

    p_sign = sub.add_parser("sign")
    p_sign.add_argument("--exe", required=True)
    p_sign.add_argument("--asset-name", required=True)
    p_sign.add_argument("--out-dir", required=True)
    p_sign.add_argument("--key-file", default=None)

    p_ver = sub.add_parser("verify")
    p_ver.add_argument("--dir", required=True)
    p_ver.add_argument("--asset-name", required=True)

    args = parser.parse_args()
    return cmd_sign(args) if args.cmd == "sign" else cmd_verify(args)


if __name__ == "__main__":
    raise SystemExit(main())
