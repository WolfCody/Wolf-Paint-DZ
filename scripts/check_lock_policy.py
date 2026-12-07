#!/usr/bin/env python3
"""Validate Cargo.lock sources and banned crates for DZP's Android graph.

Cargo.lock contains entries for all supported targets, including packages used
only by web builds (for example tokio via wasm-bindgen-futures). Banned runtime
crates must therefore be checked against Cargo's target-filtered dependency
graph, while registry sources and checksums are validated across the full lock.

Usage: check_lock_policy.py [Cargo.lock] [deny.toml] [--target TRIPLE]
The default target is aarch64-linux-android.
"""
import argparse
import json
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index"
DEFAULT_TARGET = "aarch64-linux-android"


def resolved_target_packages(target: str) -> set[str]:
    try:
        result = subprocess.run(
            [
                "cargo", "metadata", "--locked", "--format-version", "1",
                "--filter-platform", target,
            ],
            cwd=ROOT,
            check=True,
            capture_output=True,
            text=True,
        )
        metadata = json.loads(result.stdout)
    except (OSError, subprocess.CalledProcessError, json.JSONDecodeError) as error:
        raise SystemExit(f"cannot resolve Cargo graph for {target}: {error}") from error

    names_by_id = {package["id"]: package["name"] for package in metadata["packages"]}
    nodes = (metadata.get("resolve") or {}).get("nodes", [])
    return {names_by_id[node["id"]] for node in nodes if node["id"] in names_by_id}


def check(
    lock_text: str,
    deny_text: str,
    resolved_packages: set[str] | None = None,
):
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

        if (resolved_packages is None or name in resolved_packages) and name in banned:
            errors.append(
                f"banned crate in Android target graph: {name} "
                f"{package.get('version', '')} ({banned[name]})"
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
    parser.add_argument("--target", default=DEFAULT_TARGET)
    args = parser.parse_args(argv)

    if not args.lock.is_file():
        print(f"no {args.lock.name}: nothing to check")
        return 0

    resolved = resolved_target_packages(args.target)
    errors, count = check(
        args.lock.read_text(encoding="utf-8"),
        args.deny.read_text(encoding="utf-8"),
        resolved,
    )
    if errors:
        print("FAILED:")
        print("\n".join(" - " + error for error in errors))
        return 1

    print(
        f"Cargo.lock policy OK ({count} locked packages; "
        f"bans checked in {args.target} graph)"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
