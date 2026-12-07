import sys
import unittest
from pathlib import Path
import struct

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
    def test_16_kib_load_segment_passes(self):
        self.assertEqual(check.elf_load_alignments(elf64_with_load_alignment(0x4000)), [0x4000])

    def test_4_kib_load_segment_fails(self):
        with self.assertRaisesRegex(ValueError, "smaller than 16 KiB"):
            check.elf_load_alignments(elf64_with_load_alignment(0x1000))

    def test_non_elf_file_fails(self):
        with self.assertRaisesRegex(ValueError, "not an ELF"):
            check.elf_load_alignments(b"not an elf")
