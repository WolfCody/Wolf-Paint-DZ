import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import check_lock_change as checker  # noqa: E402

CRATES_IO = 'source = "registry+https://github.com/rust-lang/crates.io-index"'


def lock(*packages, version=4):
    rows = [f"version = {version}", ""]
    for package in packages:
        rows.extend([
            "[[package]]",
            f'name = "{package["name"]}"',
            f'version = "{package.get("version", "0.1.0")}"',
        ])
        if package.get("source"):
            rows.append(f'source = "{package["source"]}"')
            if package.get("checksum") is not None:
                rows.append(f'checksum = "{package["checksum"]}"')
        rows.append("")
    return "\n".join(rows)


def registry(name, version, checksum):
    return {
        "name": name,
        "version": version,
        "source": "registry+https://github.com/rust-lang/crates.io-index",
        "checksum": checksum,
    }


MODEL = {"name": "core-model", "version": "0.1.0"}
JNI = registry("jni", "0.21.1", "aaa")
LOG = registry("log", "0.4.22", "bbb")
RASTER = {"name": "core-raster", "version": "0.1.0"}


def compare(old_text, new_text):
    return checker.compare(
        __import__("tomllib").loads(old_text),
        __import__("tomllib").loads(new_text),
    )


class LockChangeTests(unittest.TestCase):
    def test_new_workspace_crate_is_allowed(self):
        errors, notes = compare(lock(JNI, MODEL), lock(JNI, MODEL, RASTER))
        self.assertEqual(errors, [])
        self.assertEqual(notes, [])

    def test_new_crates_io_dependency_is_allowed(self):
        eframe = registry("eframe", "0.38.0", "new-checksum")
        errors, notes = compare(lock(JNI, MODEL), lock(JNI, MODEL, eframe))
        self.assertEqual(errors, [])
        self.assertEqual(notes, ["third-party package added: eframe"])

    def test_removed_dependency_is_allowed(self):
        errors, notes = compare(lock(JNI, LOG, MODEL), lock(JNI, MODEL))
        self.assertEqual(errors, [])
        self.assertEqual(notes, ["third-party package removed: log"])

    def test_existing_package_version_change_is_reported(self):
        bumped = registry("jni", "0.22.4", "new-checksum")
        errors, notes = compare(lock(JNI, MODEL), lock(bumped, MODEL))
        self.assertEqual(errors, [])
        self.assertEqual(
            notes,
            ["third-party package versions changed: jni ['0.21.1'] -> ['0.22.4']"],
        )

    def test_same_version_checksum_change_is_rejected(self):
        changed = registry("jni", "0.21.1", "different")
        errors, _ = compare(lock(JNI, MODEL), lock(changed, MODEL))
        self.assertTrue(any("checksum changed" in error for error in errors))

    def test_git_and_custom_registry_sources_are_rejected(self):
        git = {
            "name": "some-crate",
            "version": "1.0.0",
            "source": "git+https://example.com/repo#abc",
            "checksum": "not-applicable",
        }
        errors, _ = compare(lock(JNI, MODEL), lock(JNI, MODEL, git))
        self.assertTrue(any("disallowed source" in error for error in errors))

    def test_missing_checksum_is_rejected(self):
        missing = registry("some-crate", "1.0.0", "x")
        missing.pop("checksum")
        errors, _ = compare(lock(JNI, MODEL), lock(JNI, MODEL, missing))
        self.assertTrue(any("no checksum" in error for error in errors))

    def test_lock_format_version_change_is_rejected(self):
        errors, _ = compare(
            lock(JNI, MODEL, version=4),
            lock(JNI, MODEL, version=5),
        )
        self.assertTrue(any("format version" in error for error in errors))

    def test_main_exit_codes_and_unreadable_files(self):
        directory = Path(tempfile.mkdtemp())
        (directory / "old.lock").write_text(lock(JNI, MODEL), encoding="utf-8")
        (directory / "new.lock").write_text(lock(JNI, MODEL, RASTER), encoding="utf-8")
        (directory / "bad.lock").write_text("not toml [", encoding="utf-8")
        self.assertEqual(
            checker.main([str(directory / "old.lock"), str(directory / "new.lock")]),
            0,
        )
        self.assertEqual(checker.main([str(directory / "old.lock")]), 2)
        with self.assertRaises(SystemExit):
            checker.main([str(directory / "old.lock"), str(directory / "bad.lock")])


if __name__ == "__main__":
    unittest.main()
