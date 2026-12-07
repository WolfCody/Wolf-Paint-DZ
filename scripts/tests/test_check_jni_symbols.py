import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import check_jni_symbols


class JniSymbolCheckerTests(unittest.TestCase):
    def test_every_kotlin_external_has_a_rust_export(self):
        kotlin = check_jni_symbols.kotlin_methods()
        rust = check_jni_symbols.rust_methods()
        self.assertEqual(set(kotlin), set(rust))

    def test_rust_generic_lifetimes_are_parsed(self):
        rust = check_jni_symbols.rust_methods()
        self.assertIn("nativeInit", rust)
        self.assertIn("nativeRenderToBuffer", rust)
        self.assertEqual(rust["nativeInit"][0], ["JString"])
        self.assertEqual(rust["nativeRenderToBuffer"][0], ["jlong", "jint", "jint", "JByteBuffer"])
        self.assertIsNone(rust["nativeRenderToBuffer"][1])
        self.assertIn("nativeRenderEditorFrame", rust)
        self.assertEqual(
            rust["nativeRenderEditorFrame"][0],
            ["jlong", "jint", "jint", "JByteBuffer", "jboolean", "jboolean"],
        )
        self.assertIsNone(rust["nativeRenderEditorFrame"][1])

    def test_primitive_and_array_types_are_mapped(self):
        self.assertEqual(check_jni_symbols.PARAM_TYPES["Float"], "jfloat")
        self.assertEqual(check_jni_symbols.PARAM_TYPES["Boolean"], "jboolean")
        self.assertEqual(check_jni_symbols.PARAM_TYPES["FloatArray"], "JFloatArray")
        self.assertEqual(check_jni_symbols.RETURN_TYPES["ByteArray"], "jbyteArray")

    def test_kotlin_and_rust_parameter_and_return_types_match(self):
        kotlin = check_jni_symbols.kotlin_methods()
        rust = check_jni_symbols.rust_methods()
        for name, (params, result) in kotlin.items():
            expected_params = [check_jni_symbols.PARAM_TYPES[t] for t in params]
            expected_result = check_jni_symbols.RETURN_TYPES[result] if result else None
            self.assertEqual(rust[name][0], expected_params, name)
            self.assertEqual(rust[name][1], expected_result, name)


if __name__ == "__main__":
    unittest.main()
