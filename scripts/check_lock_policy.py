#!/usr/bin/env python3
"""Check Cargo.lock source integrity and target-specific banned crates.

Cargo.lock includes packages for every platform, including web-only packages
(e.g. Tokio via wasm-bindgen-futures). The Android offline policy must inspect
the dependency graph resolved for an Android target, not blindly ban a package
that exists only for a platform that DZP never ships.

Usage:
  check_lock_policy.py [Cargo.lock] [deny.toml] --target aarch64-linux-android

Without --target, the checker inspects all locked packages (useful for unit
tests). Source allow-list and checksum checks always cover the full lockfile.
"""
import argparse
import json
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index"


def target_packages(target: str) -> set[str]:
    try:
        result = subprocess.run(
            [
                "cargo",
                "metadata",
                "--locked",
                "--format-version",
                "1",
                "--filter-platform",
                target,
            ],
            cwd=ROOT,
            check=True,
            capture_output=True,
            text=True,
        )
        metadata = json.loads(result.stdout)
    except (OSError, subprocess.CalledProcessError, json.JSONDecodeError) as error:
        raise SystemExit(f"cannot resolve Cargo graph for target {target}: {error}") from error

    packages_by_id = {package["id"]: package["name"] for package in metadata["packages"]}
    resolved_ids = {
        node["id"] for node in (metadata.get("resolve") or {}).get("nodes", [])
    }
    return {packages_by_id[package_id] for package_id in resolved_ids if package_id in packages_by_id}


def check(lock_text: str, deny_text: str, resolved_packages: set[str] | None = None):
    lock = tomllib.loads(lock_text)
    deny = tomllib.loads(deny_text)
    banned = {}
    for entry in deny.get("bans", {}).get("deny", []):
        name = entry.get("crate") or entry.get("name")
        if name:
            banned[name.split("@")[0]] = entry.get("reason", "")
    allowed_registries = {
        "registry+" + registry
        for registry in deny.get("sources", {}).get("allow-registry", [])
    } or {CRATES_IO}

    errors, count = [], 0
    for package in lock.get("package", []):
        count += 1
        name, source = package["name"], package.get("source")
        check_ban = resolved_packages is None or name in resolved_packages
        if check_ban and name in banned:
            errors.append(
                f"banned crate in target graph: {name} {package.get('version', '')} "
                f"({banned[name]})"
            )
        if source is None:
            continue
        if source not in allowed_registries:
            errors.append(
                f"{name} {package.get('version', '')} comes from a disallowed source: {source}"
            )
        if "checksum" not in package:
            errors.append(f"{name} {package.get('version', '')} has no checksum in Cargo.lock")
    return errors, count


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("lock", nargs="?", type=Path, default=ROOT / "Cargo.lock")
    parser.add_argument("deny", nargs="?", type=Path, default=ROOT / "deny.toml")
    parser.add_argument(
        "--target",
        help="limit banned-crate checks to the resolved dependency graph for this target",
    )
    args = parser.parse_args(argv)

    if not args.lock.is_file():
        print(f"no {args.lock.name}: nothing to check")
        return 0

    resolved = target_packages(args.target) if args.target else None
    errors, count = check(
        args.lock.read_text(encoding="utf-8"),
        args.deny.read_text(encoding="utf-8"),
        resolved,
    )
    if errors:
        print("FAILED:")
        print("\n".join(" - " + error for error in errors))
        return 1

    scope = f"target {args.target}" if args.target else "all locked packages"
    print(f"Cargo.lock policy OK ({count} locked packages, bans checked in {scope})")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
