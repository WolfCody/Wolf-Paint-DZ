#!/usr/bin/env python3
"""Fetch and verify the pinned AndroidX GameActivity AAR for cargo-apk2.

This is build tooling only. The APK contains no INTERNET permission or runtime
network stack. The checked SHA-256 file is committed after the one-time
bootstrap and must not be regenerated during normal CI builds.
"""
from __future__ import annotations

import argparse
import hashlib
import sys
import urllib.request
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
VERSION = "4.4.2"
AAR_URL = (
    "https://dl.google.com/dl/android/maven2/androidx/games/"
    f"games-activity/{VERSION}/games-activity-{VERSION}.aar"
)
CHECKSUM_FILE = ROOT / "crates/dzp-app/android/game-activity.sha256"


def download(url: str, destination: Path) -> None:
    request = urllib.request.Request(
        url, headers={"User-Agent": "DZP-build/1.0"}
    )
    with urllib.request.urlopen(request, timeout=60) as response:
        destination.write_bytes(response.read())


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument(
        "--bootstrap",
        action="store_true",
        help="one-time: write the checksum after verifying the downloaded artifact is a valid AAR",
    )
    parser.add_argument(
        "--github-env",
        type=Path,
        help="append DZP_GAME_ACTIVITY_AAR to a GitHub Actions environment file",
    )
    args = parser.parse_args()

    args.output.mkdir(parents=True, exist_ok=True)
    aar = args.output / f"games-activity-{VERSION}.aar"
    download(AAR_URL, aar)

    try:
        with zipfile.ZipFile(aar) as archive:
            names = set(archive.namelist())
            if "classes.jar" not in names:
                raise ValueError("GameActivity AAR is missing classes.jar")
            if not any(name.startswith("res/") for name in names):
                raise ValueError("GameActivity AAR has no Android resource directory")
    except (OSError, zipfile.BadZipFile, ValueError) as error:
        raise SystemExit(f"invalid GameActivity AAR: {error}") from error

    actual = sha256(aar)
    if args.bootstrap:
        CHECKSUM_FILE.write_text(
            f"{actual}  games-activity-{VERSION}.aar\n", encoding="utf-8"
        )
        print(f"Bootstrapped {CHECKSUM_FILE.relative_to(ROOT)}: {actual}")
    else:
        if not CHECKSUM_FILE.is_file():
            raise SystemExit(
                f"missing pinned checksum {CHECKSUM_FILE.relative_to(ROOT)}; "
                "run this script once with --bootstrap, review and commit the checksum"
            )
        expected = CHECKSUM_FILE.read_text(encoding="utf-8").split()[0]
        if actual != expected:
            raise SystemExit(
                f"GameActivity AAR checksum mismatch: expected {expected}, got {actual}"
            )

    with zipfile.ZipFile(aar) as archive:
        resource_names = [
            name for name in archive.namelist()
            if name.startswith("res/") and not name.endswith("/")
        ]
        for name in resource_names:
            relative = Path(name.removeprefix("res/"))
            destination = ROOT / "crates/dzp-app/android/resources" / relative
            payload = archive.read(name)
            if destination.exists():
                if destination.read_bytes() != payload:
                    raise SystemExit(
                        f"GameActivity resource changed at {destination.relative_to(ROOT)}; "
                        "review the AAR update before replacing the committed resource"
                    )
                continue
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_bytes(payload)

    if args.github_env:
        with args.github_env.open("a", encoding="utf-8") as stream:
            stream.write(f"DZP_GAME_ACTIVITY_AAR={aar.resolve()}\n")

    print(f"Prepared AndroidX GameActivity {VERSION}: {aar}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
