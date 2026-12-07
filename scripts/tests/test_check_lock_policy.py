import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import check_lock_policy as policy  # noqa: E402

DENY = (Path(__file__).resolve().parent.parent.parent / "deny.toml").read_text(
    encoding="utf-8"
)
CRATES_IO = 'source = "registry+https://github.com/rust-lang/crates.io-index"'

OK_LOCK = f"""
version = 4
[[package]]
name = "core-model"
version = "0.1.0"
[[package]]
name = "jni"
version = "0.21.1"
{CRATES_IO}
checksum = "abc"
"""


class LockPolicyTests(unittest.TestCase):
    def test_clean_lock_passes(self):
        errors, count = policy.check(OK_LOCK, DENY)
        self.assertEqual((errors, count), ([], 2))

    def test_banned_crate_is_found_when_resolved(self):
        lock = OK_LOCK + (
            f'[[package]]\nname = "reqwest"\nversion = "0.12.0"\n'
            f'{CRATES_IO}\nchecksum = "x"\n'
        )
        errors, _ = policy.check(lock, DENY, {"core-model", "jni", "reqwest"})
        self.assertEqual(len(errors), 1)
        self.assertIn("reqwest", errors[0])

    def test_web_only_tokio_does_not_fail_android_graph(self):
        lock = OK_LOCK + (
            f'[[package]]\nname = "tokio"\nversion = "1.54.1"\n'
            f'{CRATES_IO}\nchecksum = "abc"\n'
        )
        errors, count = policy.check(lock, DENY, {"core-model", "jni"})
        self.assertEqual((errors, count), ([], 3))

    def test_git_source_is_rejected(self):
        lock = OK_LOCK + (
            '[[package]]\nname = "x"\nversion = "1.0.0"\n'
            'source = "git+https://example.com/x#abc"\n'
        )
        errors, _ = policy.check(lock, DENY, set())
        self.assertTrue(any("disallowed source" in error for error in errors), errors)

    def test_other_registry_is_rejected(self):
        lock = OK_LOCK + (
            '[[package]]\nname = "x"\nversion = "1.0.0"\n'
            'source = "registry+https://evil.example/index"\nchecksum = "c"\n'
        )
        errors, _ = policy.check(lock, DENY, set())
        self.assertTrue(any("disallowed source" in error for error in errors), errors)

    def test_missing_checksum_is_rejected(self):
        lock = OK_LOCK + (
            f'[[package]]\nname = "y"\nversion = "1.0.0"\n{CRATES_IO}\n'
        )
        errors, _ = policy.check(lock, DENY, set())
        self.assertTrue(any("no checksum" in error for error in errors), errors)

    def test_missing_lock_is_not_an_error(self):
        self.assertEqual(policy.main(["/nonexistent/Cargo.lock"]), 0)

    def test_deny_toml_parses_and_bans_core_network_crates(self):
        import tomllib

        banned = {entry["crate"] for entry in tomllib.loads(DENY)["bans"]["deny"]}
        for required in ("reqwest", "hyper", "tokio", "openssl", "rustls", "sentry"):
            self.assertIn(required, banned)


if __name__ == "__main__":
    unittest.main()
