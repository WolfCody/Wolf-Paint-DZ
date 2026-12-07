#!/usr/bin/env python3
"""Validate a Cargo.lock refresh after workspace manifests change.

New crates.io packages and packages removed because a dependency is no longer
used are expected during an intentional migration. The script rejects a
registry-source switch, checksum mutation for an unchanged package version,
non-crates.io sources, missing checksums, and lock-format changes. Every
resulting dependency graph is then checked by check_lock_policy.py and cargo-deny.
"""
import re
import sys
import tomllib
from pathlib import Path

CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index"


VERSION_RE = re.compile(
    r"^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+[0-9A-Za-z.-]+)?$"
)


def load(path: Path):
    try:
        return tomllib.loads(path.read_text(encoding="utf-8"))
    except (OSError, tomllib.TOMLDecodeError) as error:
        raise SystemExit(f"cannot read {path}: {error}")


def packages_by_name(lock):
    result = {}
    for package in lock.get("package", []):
        if package.get("source"):
            result.setdefault(package["name"], []).append(package)
    return result


def compare(old, new):
    """Return (errors, notes) for a controlled Cargo.lock refresh."""
    errors = []
    notes = []
    old_packages = packages_by_name(old)
    new_packages = packages_by_name(new)

    for name, packages in sorted(new_packages.items()):
        for package in packages:
            source = package.get("source")
            version = package.get("version", "")
            if source != CRATES_IO:
                errors.append(
                    f"third-party package has a disallowed source: {name} {version} ({source})"
                )
            if not package.get("checksum"):
                errors.append(f"third-party package has no checksum: {name} {version}")

        previous = old_packages.get(name, [])
        if not previous:
            notes.append(f"third-party package added: {name}")
            continue

        old_sources = {package.get("source") for package in previous}
        new_sources = {package.get("source") for package in packages}
        if old_sources != new_sources:
            errors.append(
                f"third-party package source changed: {name} {sorted(old_sources)} -> {sorted(new_sources)}"
            )
            continue

        old_by_version = {package.get("version"): package for package in previous}
        new_by_version = {package.get("version"): package for package in packages}
        for version in sorted(old_by_version.keys() & new_by_version.keys()):
            before = old_by_version[version]
            after = new_by_version[version]
            if before.get("checksum") != after.get("checksum"):
                errors.append(
                    f"third-party checksum changed: {name} {version}"
                )

        if set(old_by_version) != set(new_by_version):
            notes.append(
                f"third-party package versions changed: {name} "
                f"{sorted(old_by_version)} -> {sorted(new_by_version)}"
            )

    for name in sorted(old_packages.keys() - new_packages.keys()):
        notes.append(f"third-party package removed: {name}")

    if old.get("version") != new.get("version"):
        errors.append(
            f"lock file format version changed: {old.get('version')} -> {new.get('version')}"
        )
    return errors, notes


def main(argv):
    if len(argv) != 2:
        print(__doc__)
        return 2
    errors, notes = compare(load(Path(argv[0])), load(Path(argv[1])))
    for note in notes:
        print("note:", note)
    if errors:
        print("FAILED: Cargo.lock refresh violates source or checksum policy:")
        print("\n".join(" - " + error for error in errors))
        return 1
    print("Cargo.lock refresh is controlled" + ("" if notes else " (no change)"))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
