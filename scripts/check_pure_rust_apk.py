#!/usr/bin/env python3
"""Check that an Android APK contains a 16 KiB-aligned Pure Rust native library."""
import argparse
import math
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


def check_apk(path: Path, max_size_mib: float = 48.0, expected_abis=None):
    errors = []
    expected_abis = set(expected_abis or {"arm64-v8a"})
    if not math.isfinite(max_size_mib) or max_size_mib <= 0:
        return ["maximum APK size must be a positive finite number"]

    try:
        apk_size = path.stat().st_size
        maximum_bytes = int(max_size_mib * 1024 * 1024)
        print(f"APK size: {apk_size} bytes ({apk_size / (1024 * 1024):.2f} MiB)")
        if apk_size > maximum_bytes:
            errors.append(
                f"APK size {apk_size} bytes exceeds the {max_size_mib:g} MiB release limit "
                f"({maximum_bytes} bytes)"
            )
    except OSError as error:
        return [f"cannot stat APK: {error}"]

    try:
        with zipfile.ZipFile(path) as apk:
            names = apk.namelist()
            if "lib/arm64-v8a/libmain.so" not in names and "arm64-v8a" in expected_abis:
                errors.append("APK does not contain lib/arm64-v8a/libmain.so")
            libraries = [name for name in names if name.startswith("lib/") and name.endswith(".so")]
            if not libraries:
                errors.append("APK contains no native shared libraries")

            packaged_abis = {
                name.split("/")[1]
                for name in libraries
                if len(name.split("/")) >= 3
            }
            unexpected_abis = packaged_abis - expected_abis
            missing_abis = expected_abis - packaged_abis
            if unexpected_abis:
                errors.append(
                    "APK contains unexpected native ABI(s): " + ", ".join(sorted(unexpected_abis))
                )
            if missing_abis:
                errors.append(
                    "APK is missing expected native ABI(s): " + ", ".join(sorted(missing_abis))
                )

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
    parser = argparse.ArgumentParser(description="Validate the Pure Rust Android APK")
    parser.add_argument("apk", type=Path)
    parser.add_argument("--max-size-mib", type=float, default=48.0)
    parser.add_argument("--expected-abi", action="append", default=[])
    args = parser.parse_args(argv)

    expected_abis = set(args.expected_abi) if args.expected_abi else {"arm64-v8a"}
    errors = check_apk(args.apk, max_size_mib=args.max_size_mib, expected_abis=expected_abis)
    if errors:
        print("FAILED:\n" + "\n".join(" - " + error for error in errors))
        return 1
    print("Pure Rust APK size, ABI set and native ELF alignment checks passed")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
