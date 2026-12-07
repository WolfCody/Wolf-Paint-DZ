#!/usr/bin/env python3
"""Check that an Android APK contains a 16 KiB-aligned Pure Rust native library."""
import struct
import sys
import zipfile
from pathlib import Path

PAGE_SIZE = 16 * 1024
PT_LOAD = 1


def elf_load_alignments(data: bytes):
    if len(data) < 64 or data[:4] != b"\x7fELF":
        raise ValueError("not an ELF shared library")
    elf_class = data[4]
    endian = data[5]
    if endian != 1:
        raise ValueError("only little-endian Android ELF files are supported")

    if elf_class == 2:
        phoff = struct.unpack_from("<Q", data, 32)[0]
        phentsize = struct.unpack_from("<H", data, 54)[0]
        phnum = struct.unpack_from("<H", data, 56)[0]
        min_phdr_size = 56

        def parse_phdr(offset):
            p_type = struct.unpack_from("<I", data, offset)[0]
            p_offset, p_vaddr = struct.unpack_from("<QQ", data, offset + 8)
            p_align = struct.unpack_from("<Q", data, offset + 48)[0]
            return p_type, p_offset, p_vaddr, p_align
    elif elf_class == 1:
        phoff = struct.unpack_from("<I", data, 28)[0]
        phentsize = struct.unpack_from("<H", data, 42)[0]
        phnum = struct.unpack_from("<H", data, 44)[0]
        min_phdr_size = 32

        def parse_phdr(offset):
            p_type = struct.unpack_from("<I", data, offset)[0]
            p_offset, p_vaddr = struct.unpack_from("<II", data, offset + 4)
            p_align = struct.unpack_from("<I", data, offset + 28)[0]
            return p_type, p_offset, p_vaddr, p_align
    else:
        raise ValueError(f"unsupported ELF class: {elf_class}")

    if phentsize < min_phdr_size or phoff + phentsize * phnum > len(data):
        raise ValueError("ELF program-header table is truncated")
    loads = []
    for index in range(phnum):
        p_type, p_offset, p_vaddr, p_align = parse_phdr(phoff + index * phentsize)
        if p_type == PT_LOAD:
            if p_align < PAGE_SIZE:
                raise ValueError(f"PT_LOAD alignment {p_align} is smaller than 16 KiB")
            if p_offset % p_align != p_vaddr % p_align:
                raise ValueError("PT_LOAD file and virtual offsets are not congruent")
            loads.append(p_align)
    if not loads:
        raise ValueError("ELF library has no PT_LOAD segments")
    return loads


def check_apk(path: Path):
    errors = []
    try:
        with zipfile.ZipFile(path) as apk:
            names = apk.namelist()
            if "lib/arm64-v8a/libdzp_app.so" not in names:
                errors.append("APK does not contain lib/arm64-v8a/libdzp_app.so")
            libraries = [name for name in names if name.startswith("lib/") and name.endswith(".so")]
            if not libraries:
                errors.append("APK contains no native shared libraries")
            for name in libraries:
                try:
                    alignments = elf_load_alignments(apk.read(name))
                    print(f"{name}: PT_LOAD alignment(s) {', '.join(hex(value) for value in alignments)}")
                except (ValueError, struct.error) as error:
                    errors.append(f"{name}: {error}")
    except (OSError, zipfile.BadZipFile) as error:
        errors.append(f"cannot read APK: {error}")
    return errors


def main(argv):
    if len(argv) != 1:
        print("Usage: check_pure_rust_apk.py <APK>")
        return 2
    errors = check_apk(Path(argv[0]))
    if errors:
        print("FAILED:\n" + "\n".join(" - " + error for error in errors))
        return 1
    print("Pure Rust APK native libraries are aligned for 16 KiB pages")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
