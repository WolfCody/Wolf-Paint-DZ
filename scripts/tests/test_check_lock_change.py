import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import check_lock_change as checker  # noqa: E402

CIO = 'source = "registry+https://github.com/rust-lang/crates.io-index"'


def lock(*packages, version=4):
    out = [f"version = {version}", ""]
    for package in packages:
        out.extend(["[[package]]", f'name = "{package["name"]}"',
                    f'version = "{package.get("version", "0.1.0")}"'])
        if package.get("registry"):
            out.extend([CIO, f'checksum = "{package.get("checksum", "abc")}"'])
        out.append("")
    return "\n".join(out)


JNI = {"name": "jni", "version": "0.21.1", "registry": True, "checksum": "aaa"}
LOG = {"name": "log", "version": "0.4.22", "registry": True, "checksum": "bbb"}
MODEL = {"name": "core-model"}
FFI = {"name": "core-ffi"}
RASTER = {"name": "core-raster"}


def compare(old_text, new_text):
    import tomllib
    return checker.compare(tomllib.loads(old_text), tomllib.loads(new_text))


class LockChangeTests(unittest.TestCase):
    def test_new_workspace_crate_is_allowed(self):
        errors, notes = compare(lock(JNI, LOG, MODEL, FFI), lock(JNI, LOG, MODEL, RASTER, FFI))
        self.assertEqual(errors, [])
        self.assertEqual(notes, [])

    def test_new_third_party_dependencies_are_allowed(self):
        errors, notes = compare(lock(JNI, MODEL), lock(JNI, LOG, MODEL))
        self.assertEqual(errors, [])
        self.assertTrue(any("third-party package added: log" in note for note in notes))

    def test_no_change_is_fine(self):
        text = lock(JNI, MODEL)
        self.assertEqual(compare(text, text), ([], []))

    def test_newer_third_party_version_is_allowed(self):
        newer = dict(LOG, version="0.4.35", checksum="ccc")
        errors, notes = compare(lock(LOG), lock(newer))
        self.assertEqual(errors, [])
        self.assertTrue(any("upgraded: log 0.4.22 -> 0.4.35" in note for note in notes))

    def test_downgrade_is_rejected(self):
        older = dict(LOG, version="0.4.10", checksum="ccc")
        errors, _ = compare(lock(LOG), lock(older))
        self.assertTrue(any("removed or downgraded" in error for error in errors))

    def test_removed_third_party_package_is_rejected(self):
        errors, _ = compare(lock(JNI, LOG, MODEL), lock(JNI, MODEL))
        self.assertTrue(any("package removed: log" in error for error in errors))

    def test_checksum_change_for_same_version_is_rejected(self):
        changed = dict(JNI, checksum="zzz")
        errors, _ = compare(lock(JNI), lock(changed))
        self.assertTrue(any("checksum changed" in error for error in errors))

    def test_lock_format_version_change_is_rejected(self):
        errors, _ = compare(lock(JNI, MODEL, version=4), lock(JNI, MODEL, version=5))
        self.assertTrue(any("format version" in error for error in errors))

    def test_main_reports_via_exit_code(self):
        directory = Path(tempfile.mkdtemp())
        (directory / "old.lock").write_text(lock(JNI, MODEL))
        (directory / "ok.lock").write_text(lock(JNI, LOG, MODEL))
        (directory / "bad.lock").write_text(lock(JNI, MODEL))
        self.assertEqual(checker.main([str(directory / "old.lock"), str(directory / "ok.lock")]), 0)
        self.assertEqual(checker.main([str(directory / "old.lock"), str(directory / "bad.lock")]), 1)
        self.assertEqual(checker.main([str(directory / "old.lock")]), 2)

    def test_unreadable_or_corrupt_file_is_a_clear_error(self):
        directory = Path(tempfile.mkdtemp())
        (directory / "ok.lock").write_text(lock(JNI, MODEL))
        (directory / "broken.lock").write_text("this is [not toml")
        with self.assertRaises(SystemExit) as caught:
            checker.main([str(directory / "ok.lock"), str(directory / "broken.lock")])
        self.assertIn("cannot read", str(caught.exception))
        with self.assertRaises(SystemExit):
            checker.main([str(directory / "ok.lock"), str(directory / "missing.lock")])


if __name__ == "__main__":
    unittest.main()
