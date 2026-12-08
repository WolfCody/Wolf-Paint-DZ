import sys
import unittest
from pathlib import Path
import struct
import tempfile
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import check_pure_rust_apk as check  # noqa: E402


def elf64_with_load_alignment(alignment):
    data = bytearray(120)
    data[:4] = b"\x7fELF"
    data[4] = 2
    data[5] = 1
    struct.pack_into("<Q", data, 32, 64)  # e_phoff
    struct.pack_into("<H", data, 54, 56)  # e_phentsize
    struct.pack_into("<H", data, 56, 1)   # e_phnum
    struct.pack_into("<I", data, 64, check.PT_LOAD)
    struct.pack_into("<QQ", data, 72, alignment, alignment)
    struct.pack_into("<Q", data, 112, alignment)
    return bytes(data)


class PureRustApkTests(unittest.TestCase):
    def make_apk(self, libraries):
        path = Path(tempfile.mkdtemp()) / "dzp.apk"
        with zipfile.ZipFile(path, "w") as apk:
            apk.writestr("AndroidManifest.xml", b"manifest")
            for name, contents in libraries.items():
                apk.writestr(name, contents, compress_type=zipfile.ZIP_STORED)
        return path

    def test_16_kib_load_segment_passes(self):
        self.assertEqual(check.elf_load_alignments(elf64_with_load_alignment(0x4000)), [0x4000])

    def test_4_kib_load_segment_fails(self):
        with self.assertRaisesRegex(ValueError, "smaller than 16 KiB"):
            check.elf_load_alignments(elf64_with_load_alignment(0x1000))

    def test_non_elf_file_fails(self):
        with self.assertRaisesRegex(ValueError, "not an ELF"):
            check.elf_load_alignments(b"not an elf")

    def test_arm64_only_apk_passes(self):
        apk = self.make_apk({
            "lib/arm64-v8a/libmain.so": elf64_with_load_alignment(0x4000),
        })
        self.assertEqual(check.check_apk(apk), [])

    def test_unexpected_secondary_abi_fails(self):
        apk = self.make_apk({
            "lib/arm64-v8a/libmain.so": elf64_with_load_alignment(0x4000),
            "lib/x86_64/libmain.so": elf64_with_load_alignment(0x4000),
        })
        errors = check.check_apk(apk)
        self.assertTrue(any("unexpected native ABI" in error and "x86_64" in error for error in errors), errors)

    def test_apk_size_limit_fails(self):
        apk = self.make_apk({
            "lib/arm64-v8a/libmain.so": elf64_with_load_alignment(0x4000),
        })
        errors = check.check_apk(apk, max_size_mib=0.00001)
        self.assertTrue(any("exceeds the" in error and "release limit" in error for error in errors), errors)
