#!/usr/bin/env python3
"""Validate the Pure Rust DZP APK envelope without requiring Gradle."""

from __future__ import annotations

import argparse
import subprocess
import sys
import zipfile
from pathlib import Path


EXPECTED_LIBRARIES = {
    "lib/arm64-v8a/libdzp_app.so",
    "lib/x86_64/libdzp_app.so",
    "lib/armeabi-v7a/libdzp_app.so",
}


def run(command: list[str]) -> str:
    result = subprocess.run(command, check=True, text=True, capture_output=True)
    return result.stdout + result.stderr


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("apk", type=Path)
    parser.add_argument("--aapt2", type=Path, required=True)
    args = parser.parse_args()

    if not args.apk.is_file():
        parser.error(f"APK does not exist: {args.apk}")

    try:
        with zipfile.ZipFile(args.apk) as apk:
            names = set(apk.namelist())
            missing = sorted(EXPECTED_LIBRARIES - names)
            if missing:
                raise RuntimeError(f"APK is missing native libraries: {missing}")
            if "classes.dex" not in names:
                raise RuntimeError("GameActivity/MainActivity DEX was not packaged")
            if any(name.endswith("librpx_core.so") for name in names):
                raise RuntimeError("legacy JNI library librpx_core.so is still packaged")

            permissions = run([str(args.aapt2), "dump", "permissions", str(args.apk)])
            if "android.permission.INTERNET" in permissions:
                raise RuntimeError("offline policy violation: INTERNET permission is present")

            for library in sorted(EXPECTED_LIBRARIES):
                payload = apk.read(library)
                temp = args.apk.parent / f".{Path(library).name}.check"
                try:
                    temp.write_bytes(payload)
                    headers = run(["readelf", "-lW", str(temp)])
                finally:
                    temp.unlink(missing_ok=True)

                load_alignments = []
                for line in headers.splitlines():
                    fields = line.split()
                    if fields and fields[0] == "LOAD":
                        try:
                            load_alignments.append(int(fields[-1], 16))
                        except (IndexError, ValueError):
                            raise RuntimeError(f"cannot parse ELF PT_LOAD alignment: {line}")
                if not load_alignments:
                    raise RuntimeError(f"no ELF PT_LOAD headers found in {library}")
                if min(load_alignments) < 0x4000:
                    raise RuntimeError(
                        f"{library} has PT_LOAD alignment below 16 KB: "
                        f"{[hex(value) for value in load_alignments]}"
                    )

    except (OSError, zipfile.BadZipFile, subprocess.CalledProcessError, RuntimeError) as error:
        print(f"Pure Rust APK check failed: {error}", file=sys.stderr)
        return 1

    print(f"Pure Rust APK checks passed: {args.apk}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
