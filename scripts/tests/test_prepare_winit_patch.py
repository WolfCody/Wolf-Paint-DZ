import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import prepare_winit_patch as patch  # noqa: E402


class WinitToolTypePatchTests(unittest.TestCase):
    def test_patch_preserves_all_android_tool_types(self):
        source = "prefix\n" + patch.ORIGINAL + "\nsuffix"
        result = patch.patch_android_source(source)
        self.assertIn("pointer.tool_type()", result)
        self.assertIn("ToolType::Stylus", result)
        self.assertIn("ToolType::Eraser", result)
        self.assertIn("ToolType::Palm", result)
        self.assertIn("Force::Normalized(-2.0)", result)
        self.assertNotIn(patch.ORIGINAL, result)

    def test_patch_rejects_upstream_source_drift(self):
        with self.assertRaisesRegex(RuntimeError, "expected one"):
            patch.patch_android_source("changed upstream source")


if __name__ == "__main__":
    unittest.main()
