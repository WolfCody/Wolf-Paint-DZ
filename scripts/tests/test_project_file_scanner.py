import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from check_project_consistency import iter_project_files  # noqa: E402


class ProjectFileScannerTests(unittest.TestCase):
    def test_scanner_prunes_generated_directories_before_descending(self):
        with tempfile.TemporaryDirectory() as temp_dir:
            root = Path(temp_dir)
            expected = root / "app" / "src" / "Main.kt"
            expected.parent.mkdir(parents=True)
            expected.write_text("package app", encoding="utf-8")

            generated_files = [
                root / ".git" / "objects" / "large.pack",
                root / "target" / "debug" / "generated.rs",
                root / "app" / "build" / "intermediates" / "generated.kt",
                root / ".gradle" / "caches" / "metadata.bin",
                root / "node_modules" / "package" / "index.js",
                root / "app" / "__pycache__" / "generated.pyc",
            ]
            for path in generated_files:
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(b"generated")

            found = {path.relative_to(root).as_posix() for path in iter_project_files(root)}
            self.assertEqual(found, {"app/src/Main.kt"})

    def test_scanner_keeps_nested_source_and_test_files(self):
        with tempfile.TemporaryDirectory() as temp_dir:
            root = Path(temp_dir)
            paths = [
                root / "crates" / "core-render" / "src" / "compositor.rs",
                root / "scripts" / "tests" / "test_scan.py",
                root / "docs" / "ARCHITECTURE.md",
            ]
            for path in paths:
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text("source", encoding="utf-8")

            found = {path.relative_to(root).as_posix() for path in iter_project_files(root)}
            self.assertEqual(
                found,
                {
                    "crates/core-render/src/compositor.rs",
                    "scripts/tests/test_scan.py",
                    "docs/ARCHITECTURE.md",
                },
            )


if __name__ == "__main__":
    unittest.main()
