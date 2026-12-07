"""Keep real JNI instrumentation enabled for normal push/PR CI runs."""
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WORKFLOW = ROOT / ".github" / "workflows" / "android.yml"


class InstrumentedWorkflowTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.workflow = WORKFLOW.read_text(encoding="utf-8")
        android = cls.workflow.split("\n  android:\n", 1)[1].split("\n  supply-chain:\n", 1)[0]
        cls.android_job = android

    def test_instrumented_gate_runs_on_push_and_pull_requests(self):
        self.assertRegex(
            self.android_job,
            re.compile(
                r"if:\s*\$\{\{\s*github\.event_name\s*!=\s*'workflow_dispatch'"
                r"\s*\|\|\s*inputs\.run_instrumented\s*\}\}"
            ),
        )

    def test_real_android_jni_tests_are_executed(self):
        self.assertIn("./gradlew :app:connectedDebugAndroidTest --stacktrace", self.android_job)

    def test_manual_dispatch_can_still_skip_emulator(self):
        self.assertIn("run_instrumented:", self.workflow)
        self.assertIn("default: false", self.workflow)


if __name__ == "__main__":
    unittest.main()
