#!/usr/bin/env python3
"""Check that Cargo.lock changes are additive or upgrade-only.

Usage:
    check_lock_change.py <previous Cargo.lock> <updated Cargo.lock>

New registry packages are permitted when a workspace crate deliberately adds a
dependency. Existing registry packages may be replaced only by a newer version
from the same source. Removing a package, downgrading it, changing a checksum
for the same version, or changing the lockfile format is rejected. The separate
check_lock_policy.py and cargo-deny gates continue to enforce sources, licenses,
and the offline deny-list.
"""
import re
import sys
import tomllib
from pathlib import Path


VERSION_RE = re.compile(
    r"^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+[0-9A-Za-z.-]+)?$"
)


def load(path: Path):
    try:
        return tomllib.loads(path.read_text(encoding="utf-8"))
    except (OSError, tomllib.TOMLDecodeError) as error:
        raise SystemExit(f"cannot read {path}: {error}")


def version_key(version: str):
    match = VERSION_RE.fullmatch(version)
    if not match:
        raise ValueError(f"unsupported semantic version in Cargo.lock: {version}")
    major, minor, patch, prerelease = match.groups()
    return (int(major), int(minor), int(patch), prerelease is None, prerelease or "")


def registry_packages(lock):
    return [
        (package["name"], package["version"], package.get("source"), package.get("checksum"))
        for package in lock.get("package", [])
        if package.get("source")
    ]


def compare(old, new):
    """Returns (errors, notes)."""
    errors, notes = [], []
    old_packages = registry_packages(old)
    new_packages = registry_packages(new)

    for name, version, source, checksum in old_packages:
        if (name, version, source, checksum) in new_packages:
            continue

        same_version = [
            item for item in new_packages
            if item[0] == name and item[1] == version and item[2] == source
        ]
        if same_version:
            errors.append(f"checksum changed for existing package: {name} {version} ({source})")
            continue

        candidates = [
            item for item in new_packages if item[0] == name and item[2] == source
        ]
        if not candidates:
            errors.append(f"third-party package removed: {name} {version} ({source})")
            continue

        newer = [item for item in candidates if version_key(item[1]) > version_key(version)]
        if newer:
            highest = max(newer, key=lambda item: version_key(item[1]))
            notes.append(f"third-party package upgraded: {name} {version} -> {highest[1]}")
        else:
            errors.append(f"third-party package removed or downgraded: {name} {version} ({source})")

    for name, version, source, checksum in new_packages:
        if (name, version, source, checksum) in old_packages:
            continue
        previous_versions = [
            item for item in old_packages if item[0] == name and item[2] == source
        ]
        if not previous_versions:
            notes.append(f"third-party package added: {name} {version}")
        elif not any(item[1] == version for item in previous_versions):
            notes.append(f"additional package version added: {name} {version}")

    if old.get("version") != new.get("version"):
        errors.append(f"lock file format version changed: {old.get('version')} -> {new.get('version')}")
    return errors, notes


def main(argv):
    if len(argv) != 2:
        print(__doc__)
        return 2
    errors, notes = compare(load(Path(argv[0])), load(Path(argv[1])))
    for note in notes:
        print("note:", note)
    if errors:
        print("FAILED:")
        print("\n".join(" - " + error for error in errors))
        return 1
    print("Cargo.lock change is additive/upgrade-only" + ("" if notes else " (no change)"))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
