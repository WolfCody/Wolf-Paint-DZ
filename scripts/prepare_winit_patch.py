#!/usr/bin/env python3
"""Prepare the immutable Winit 0.30.13 Android ToolType adapter patch."""
from __future__ import annotations

import argparse
import shutil
import tarfile
import tempfile
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
WINIT_VERSION = "0.30.13"
WINIT_COMMIT = "e9809ef54b18499bb4f2cac945719ecc2a61061b"
ARCHIVE_URL = f"https://api.github.com/repos/rust-windowing/winit/tarball/{WINIT_COMMIT}"
VENDOR_DIR = ROOT / "target/vendor/winit"

ORIGINAL = "force: Some(Force::Normalized(pointer.pressure() as f64)),"
PATCHED = """// Preserve Android ToolType through Winit's existing Force field because
                                // egui::Event::Touch has no dedicated tool-type field.
                                // Reserved sentinels: -1 = eraser, -2 = palm, None = finger/mouse.
                                force: match pointer.tool_type() {
                                    android_activity::input::ToolType::Stylus => {
                                        Some(Force::Normalized(pointer.pressure() as f64))
                                    }
                                    android_activity::input::ToolType::Eraser => {
                                        Some(Force::Normalized(-1.0))
                                    }
                                    android_activity::input::ToolType::Palm => {
                                        Some(Force::Normalized(-2.0))
                                    }
                                    android_activity::input::ToolType::Finger
                                    | android_activity::input::ToolType::Mouse
                                    | android_activity::input::ToolType::Unknown => None,
                                    _ => None,
                                },"""


def patch_android_source(source: str) -> str:
    count = source.count(ORIGINAL)
    if count != 1:
        raise RuntimeError(
            f"expected one Winit Android touch adapter, found {count}; "
            "review upstream source before changing this patch"
        )
    return source.replace(ORIGINAL, PATCHED, 1)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--check-only", action="store_true")
    args = parser.parse_args()

    if args.check_only and VENDOR_DIR.is_dir():
        android = (VENDOR_DIR / "src/platform_impl/android/mod.rs").read_text(encoding="utf-8")
        if "pointer.tool_type()" in android and ORIGINAL not in android:
            print("Pinned Winit ToolType patch is present")
            return 0
        raise SystemExit("prepared Winit source is missing the ToolType patch")

    request = urllib.request.Request(
        ARCHIVE_URL,
        headers={"Accept": "application/vnd.github+json", "User-Agent": "DZP-build/1.0"},
    )
    with tempfile.TemporaryDirectory(prefix="dzp-winit-") as temp:
        root = Path(temp)
        archive_path = root / "winit.tar.gz"
        with urllib.request.urlopen(request, timeout=90) as response:
            payload = response.read(8 * 1024 * 1024 + 1)
        if len(payload) > 8 * 1024 * 1024:
            raise SystemExit("pinned Winit source archive exceeds 8 MiB")
        archive_path.write_bytes(payload)

        extracted = root / "source"
        extracted.mkdir()
        with tarfile.open(archive_path, "r:gz") as archive:
            members = archive.getmembers()
            if any(Path(item.name).is_absolute() or ".." in Path(item.name).parts for item in members):
                raise SystemExit("unsafe path in pinned Winit archive")
            archive.extractall(extracted)

        roots = [
            item.parent for item in extracted.rglob("Cargo.toml")
            if (item.parent / "src/platform_impl/android/mod.rs").is_file()
        ]
        if len(roots) != 1:
            raise SystemExit(f"expected one Winit source directory, found {len(roots)}")
        source_root = roots[0]
        manifest = (source_root / "Cargo.toml").read_text(encoding="utf-8")
        if f'version = "{WINIT_VERSION}"' not in manifest:
            raise SystemExit("downloaded Winit source version does not match the pin")

        android_path = source_root / "src/platform_impl/android/mod.rs"
        android_path.write_text(
            patch_android_source(android_path.read_text(encoding="utf-8")),
            encoding="utf-8",
        )

        VENDOR_DIR.parent.mkdir(parents=True, exist_ok=True)
        shutil.rmtree(VENDOR_DIR, ignore_errors=True)
        shutil.copytree(source_root, VENDOR_DIR)

    print(f"Prepared Winit {WINIT_VERSION} ({WINIT_COMMIT}) with Android ToolType forwarding")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
