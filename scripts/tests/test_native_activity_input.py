import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
JAVA_ACTIVITY = (
    ROOT
    / "crates/dzp-ui-egui/android/java/com/dzekiwolf/wolfpaintdz/WolfPaintNativeActivity.java"
)


class NativeActivityInputTests(unittest.TestCase):
    def test_native_library_is_registered_before_java_callbacks(self):
        source = JAVA_ACTIVITY.read_text(encoding="utf-8")
        class_start = source.index("public final class WolfPaintNativeActivity")
        callback_start = source.index("    private static native void nativeOnWindowInsetsChanged();")
        initializer = source[class_start:callback_start]

        self.assertIn('static {\n        System.loadLibrary("main");\n    }', initializer)

    def test_current_and_historical_samples_share_tool_type_normalization(self):
        source = JAVA_ACTIVITY.read_text(encoding="utf-8")
        start = source.index("    private void forwardPointerEvent(MotionEvent event) {")
        end = source.index("    private static void sendPointerSample(", start)
        forwarding = source[start:end]

        self.assertEqual(forwarding.count("normalizedToolType(event, pointer)"), 2)
        self.assertNotIn("event.getToolType(pointer)", forwarding)

    def test_ambiguous_finger_contacts_use_the_private_palm_sentinel(self):
        source = JAVA_ACTIVITY.read_text(encoding="utf-8")
        start = source.index("    private static int normalizedToolType(")
        end = source.index("    private static boolean containsStylusTool(", start)
        normalizer = source[start:end]

        self.assertIn("MotionEvent.CLASSIFICATION_AMBIGUOUS_GESTURE", normalizer)
        self.assertIn("return NATIVE_TOOL_TYPE_PALM;", normalizer)


if __name__ == "__main__":
    unittest.main()
