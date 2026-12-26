use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const PAGE_SIZE: u64 = 16 * 1024;

const ALLOWED_NON_RUST_EXTENSIONS: &[&str] = &[
    "lock", "toml", "md", "yml", "yaml", "xml", "webp", "png", "jpg", "jpeg", "gif", "svg", "ico",
    "json", "txt", "rst",
];
const MAX_APK_BYTES: u64 = 48 * 1024 * 1024;

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let Some(command) = args.next() else {
        usage();
        return ExitCode::from(2);
    };

    let result = match command.as_str() {
        "check-apk" => args
            .next()
            .map(PathBuf::from)
            .ok_or_else(|| "usage: cargo xtask check-apk <path/to/main.apk>".to_owned())
            .and_then(|path| check_apk(&path)),
        "check-manifest" => {
            let apk = args.next().map(PathBuf::from);
            let aapt2 = args.next().map(PathBuf::from);
            match (apk, aapt2) {
                (Some(apk), Some(aapt2)) => check_manifest(&apk, &aapt2),
                _ => Err("usage: cargo xtask check-manifest <apk> <aapt2>".to_owned()),
            }
        }
        "check-project" => check_project(Path::new(".")),
        "check-offline" => check_offline(Path::new(".")),
        _ => {
            usage();
            Err(format!("unknown command: {command}"))
        }
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("FAILED: {error}");
            ExitCode::FAILURE
        }
    }
}

fn usage() {
    eprintln!(
        "DZP repository validation\n\
         cargo xtask check-apk <apk>\n\
         cargo xtask check-manifest <apk> <aapt2>\n\
         cargo xtask check-project\n\
         cargo xtask check-offline"
    );
}

fn check_manifest(apk: &Path, aapt2: &Path) -> Result<(), String> {
    if !apk.is_file() {
        return Err(format!("APK does not exist: {}", apk.display()));
    }
    if !aapt2.is_file() {
        return Err(format!("aapt2 does not exist: {}", aapt2.display()));
    }

    let badging = Command::new(aapt2)
        .args(["dump", "badging"])
        .arg(apk)
        .output()
        .map_err(|error| format!("cannot run aapt2 dump badging: {error}"))?;
    if !badging.status.success() {
        return Err(format!(
            "aapt2 dump badging failed: {}",
            String::from_utf8_lossy(&badging.stderr)
        ));
    }
    let badging_text = String::from_utf8_lossy(&badging.stdout);
    if !badging_text
        .lines()
        .any(|line| line.starts_with("package: name="))
    {
        return Err("aapt2 did not report a package name; manifest was not verified".into());
    }

    let permissions = Command::new(aapt2)
        .args(["dump", "permissions"])
        .arg(apk)
        .output()
        .map_err(|error| format!("cannot run aapt2 dump permissions: {error}"))?;
    if !permissions.status.success() {
        return Err(format!(
            "aapt2 dump permissions failed: {}",
            String::from_utf8_lossy(&permissions.stderr)
        ));
    }
    let permission_text = String::from_utf8_lossy(&permissions.stdout);
    if permission_text.contains("android.permission.INTERNET") {
        return Err("APK requests android.permission.INTERNET".into());
    }

    verify_photo_access(&permission_text)?;

    let xmltree = Command::new(aapt2)
        .args(["dump", "xmltree"])
        .arg(apk)
        .args(["--file", "AndroidManifest.xml"])
        .output()
        .map_err(|error| format!("cannot run aapt2 dump xmltree: {error}"))?;
    if !xmltree.status.success() {
        return Err(format!(
            "aapt2 dump xmltree failed: {}",
            String::from_utf8_lossy(&xmltree.stderr)
        ));
    }
    let xml_text = String::from_utf8_lossy(&xmltree.stdout);
    if !xml_text.contains("android.app.NativeActivity") {
        return Err("launcher activity is not the framework android.app.NativeActivity".into());
    }
    if xml_text.lines().any(|line| {
        line.contains("android:debuggable")
            && (line.contains("true") || line.contains("0xffffffff"))
    }) {
        return Err("release APK explicitly enables android:debuggable".into());
    }

    println!(
        "Manifest verified: package present, photo permissions present, no INTERNET permission, not debuggable"
    );
    Ok(())
}

fn is_dex_entry(name: &str) -> bool {
    let filename = name.rsplit('/').next().unwrap_or(name);
    filename.starts_with("classes") && filename.ends_with(".dex")
}

fn check_apk(path: &Path) -> Result<(), String> {
    let bytes =
        fs::read(path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    if bytes.len() as u64 > MAX_APK_BYTES {
        return Err(format!(
            "APK is {} bytes, exceeding the 48 MiB limit ({MAX_APK_BYTES} bytes)",
            bytes.len()
        ));
    }
    println!(
        "APK size: {} bytes ({:.2} MiB)",
        bytes.len(),
        bytes.len() as f64 / (1024.0 * 1024.0)
    );

    let entries = zip_entries(&bytes)?;
    if let Some(entry) = entries.iter().find(|entry| is_dex_entry(&entry.name)) {
        return Err(format!(
            "APK contains DEX bytecode ({}); zero-Java NativeActivity APK must not package classes.dex",
            entry.name
        ));
    }
    let mut packaged_abis = Vec::new();
    let mut found_main = false;
    let mut library_count = 0usize;

    for entry in entries
        .iter()
        .filter(|entry| entry.name.starts_with("lib/") && entry.name.ends_with(".so"))
    {
        library_count += 1;
        let parts: Vec<&str> = entry.name.split('/').collect();
        if parts.len() != 3 {
            return Err(format!("unexpected native library path: {}", entry.name));
        }
        if !packaged_abis.iter().any(|abi| abi == parts[1]) {
            packaged_abis.push(parts[1].to_owned());
        }
        if parts[1] != "arm64-v8a" {
            return Err(format!("unexpected native ABI in APK: {}", parts[1]));
        }
        if entry.method != 0 || entry.compressed_size != entry.uncompressed_size {
            return Err(format!(
                "native library is compressed instead of stored: {}",
                entry.name
            ));
        }
        if entry.data_offset % (PAGE_SIZE as usize) != 0 {
            return Err(format!(
                "{} data offset {:#x} is not 16 KiB aligned",
                entry.name, entry.data_offset
            ));
        }
        let end = entry
            .data_offset
            .checked_add(entry.uncompressed_size)
            .ok_or_else(|| format!("{} data range overflows", entry.name))?;
        let data = bytes
            .get(entry.data_offset..end)
            .ok_or_else(|| format!("{} data range is outside the APK", entry.name))?;
        let aligns =
            elf_load_alignments(data).map_err(|error| format!("{}: {error}", entry.name))?;
        println!(
            "{}: PT_LOAD alignment(s) {}",
            entry.name,
            aligns
                .iter()
                .map(|value| format!("{value:#x}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
        if entry.name == "lib/arm64-v8a/libmain.so" {
            found_main = true;
        }
    }

    if library_count == 0 {
        return Err("APK contains no native shared libraries".into());
    }
    if !found_main {
        return Err("APK does not contain lib/arm64-v8a/libmain.so".into());
    }
    if packaged_abis.len() != 1 || packaged_abis[0] != "arm64-v8a" {
        return Err(format!("expected only arm64-v8a, found {packaged_abis:?}"));
    }
    println!("APK size, ABI, ZIP data offsets and ELF PT_LOAD alignment checks passed");
    Ok(())
}

#[derive(Debug)]
struct ZipEntry {
    name: String,
    method: u16,
    compressed_size: usize,
    uncompressed_size: usize,
    data_offset: usize,
}

fn zip_entries(bytes: &[u8]) -> Result<Vec<ZipEntry>, String> {
    const EOCD: u32 = 0x0605_4b50;
    const CENTRAL: u32 = 0x0201_4b50;
    const LOCAL: u32 = 0x0403_4b50;

    let search_start = bytes.len().saturating_sub(65_557);
    let eocd = (search_start..bytes.len().saturating_sub(3))
        .rev()
        .find(|&offset| read_u32(bytes, offset) == Some(EOCD))
        .ok_or_else(|| "ZIP end-of-central-directory record not found".to_owned())?;

    let disk = read_u16(bytes, eocd + 4).ok_or("truncated ZIP EOCD")?;
    let central_disk = read_u16(bytes, eocd + 6).ok_or("truncated ZIP EOCD")?;
    let disk_entries = read_u16(bytes, eocd + 8).ok_or("truncated ZIP EOCD")?;
    let total_entries = read_u16(bytes, eocd + 10).ok_or("truncated ZIP EOCD")?;
    let central_size = read_u32(bytes, eocd + 12).ok_or("truncated ZIP EOCD")? as usize;
    let central_offset = read_u32(bytes, eocd + 16).ok_or("truncated ZIP EOCD")? as usize;
    if disk != 0 || central_disk != 0 || disk_entries != total_entries {
        return Err("multi-disk ZIP archives are unsupported".into());
    }
    if total_entries == u16::MAX
        || central_size == u32::MAX as usize
        || central_offset == u32::MAX as usize
    {
        return Err("ZIP64 APK archives are not supported by this checker".into());
    }
    let central_end = central_offset
        .checked_add(central_size)
        .ok_or("ZIP central-directory range overflows")?;
    if central_end > bytes.len() || central_end > eocd {
        return Err("ZIP central directory is outside the archive".into());
    }

    let mut cursor = central_offset;
    let mut entries = Vec::with_capacity(total_entries as usize);
    for index in 0..total_entries {
        if read_u32(bytes, cursor) != Some(CENTRAL) {
            return Err(format!("invalid ZIP central-directory entry {index}"));
        }
        let method = read_u16(bytes, cursor + 10).ok_or("truncated ZIP central entry")?;
        let compressed_size =
            read_u32(bytes, cursor + 20).ok_or("truncated ZIP central entry")? as usize;
        let uncompressed_size =
            read_u32(bytes, cursor + 24).ok_or("truncated ZIP central entry")? as usize;
        let name_len = read_u16(bytes, cursor + 28).ok_or("truncated ZIP central entry")? as usize;
        let extra_len = read_u16(bytes, cursor + 30).ok_or("truncated ZIP central entry")? as usize;
        let comment_len =
            read_u16(bytes, cursor + 32).ok_or("truncated ZIP central entry")? as usize;
        let local_offset =
            read_u32(bytes, cursor + 42).ok_or("truncated ZIP central entry")? as usize;
        let name_start = cursor + 46;
        let name_end = name_start
            .checked_add(name_len)
            .ok_or("ZIP name range overflows")?;
        let name = std::str::from_utf8(
            bytes
                .get(name_start..name_end)
                .ok_or("truncated ZIP entry name")?,
        )
        .map_err(|_| "ZIP entry name is not UTF-8")?
        .to_owned();

        if read_u32(bytes, local_offset) != Some(LOCAL) {
            return Err(format!("invalid local ZIP header for {name}"));
        }
        let local_name_len =
            read_u16(bytes, local_offset + 26).ok_or("truncated local ZIP header")? as usize;
        let local_extra_len =
            read_u16(bytes, local_offset + 28).ok_or("truncated local ZIP header")? as usize;
        let data_offset = local_offset
            .checked_add(30)
            .and_then(|value| value.checked_add(local_name_len))
            .and_then(|value| value.checked_add(local_extra_len))
            .ok_or_else(|| format!("{name}: local data offset overflows"))?;

        entries.push(ZipEntry {
            name,
            method,
            compressed_size,
            uncompressed_size,
            data_offset,
        });
        cursor = name_end
            .checked_add(extra_len)
            .and_then(|value| value.checked_add(comment_len))
            .ok_or("ZIP central entry range overflows")?;
        if cursor > central_end {
            return Err("ZIP central directory entry extends beyond its declared size".into());
        }
    }
    if cursor != central_end {
        return Err("ZIP central directory size does not match its entries".into());
    }
    Ok(entries)
}

fn elf_load_alignments(data: &[u8]) -> Result<Vec<u64>, String> {
    if data.len() < 64 || &data[..4] != b"\x7fELF" {
        return Err("not an ELF shared library".into());
    }
    if data[4] != 2 || data[5] != 1 {
        return Err("expected a 64-bit little-endian ELF shared library".into());
    }
    if read_u16(data, 16) != Some(3) {
        return Err("ELF type is not ET_DYN".into());
    }
    if read_u16(data, 18) != Some(183) {
        return Err("ELF machine is not AArch64".into());
    }

    let phoff = read_u64(data, 32).ok_or("truncated ELF program-header offset")? as usize;
    let phentsize = read_u16(data, 54).ok_or("truncated ELF program-header size")? as usize;
    let phnum = read_u16(data, 56).ok_or("truncated ELF program-header count")? as usize;
    if phentsize != 56 || phnum == 0 {
        return Err(format!(
            "invalid ELF program-header table (entry size {phentsize}, count {phnum})"
        ));
    }
    let table_end = phoff
        .checked_add(
            phentsize
                .checked_mul(phnum)
                .ok_or("ELF program-header size overflows")?,
        )
        .ok_or("ELF program-header range overflows")?;
    if table_end > data.len() {
        return Err("ELF program-header table is truncated".into());
    }

    let mut alignments = Vec::new();
    for index in 0..phnum {
        let offset = phoff + index * phentsize;
        if read_u32(data, offset) != Some(1) {
            continue;
        }
        let file_offset = read_u64(data, offset + 8).ok_or("truncated PT_LOAD file offset")?;
        let virtual_address =
            read_u64(data, offset + 16).ok_or("truncated PT_LOAD virtual address")?;
        let file_size = read_u64(data, offset + 32).ok_or("truncated PT_LOAD file size")?;
        let memory_size = read_u64(data, offset + 40).ok_or("truncated PT_LOAD memory size")?;
        let alignment = read_u64(data, offset + 48).ok_or("truncated PT_LOAD alignment")?;

        if alignment < PAGE_SIZE {
            return Err(format!(
                "PT_LOAD alignment {alignment:#x} is smaller than 16 KiB"
            ));
        }
        if !alignment.is_power_of_two() {
            return Err(format!(
                "PT_LOAD alignment {alignment:#x} is not a power of two"
            ));
        }
        if file_offset % alignment != virtual_address % alignment {
            return Err("PT_LOAD file and virtual offsets are not congruent".into());
        }
        if file_size > memory_size {
            return Err("PT_LOAD file size exceeds memory size".into());
        }
        let end = file_offset
            .checked_add(file_size)
            .ok_or("PT_LOAD file range overflows")?;
        if end > data.len() as u64 {
            return Err("PT_LOAD file range lies outside the ELF".into());
        }
        alignments.push(alignment);
    }
    if alignments.is_empty() {
        return Err("ELF has no PT_LOAD segments".into());
    }
    Ok(alignments)
}

fn read_u16(data: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        data.get(offset..offset.checked_add(2)?)?.try_into().ok()?,
    ))
}
fn read_u32(data: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        data.get(offset..offset.checked_add(4)?)?.try_into().ok()?,
    ))
}
fn read_u64(data: &[u8], offset: usize) -> Option<u64> {
    Some(u64::from_le_bytes(
        data.get(offset..offset.checked_add(8)?)?.try_into().ok()?,
    ))
}

fn is_non_rust_source_file(relative: &str) -> bool {
    let lower = relative.to_ascii_lowercase();
    let path = Path::new(&lower);
    let file_name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or_default();

    if path.extension().is_some_and(|extension| extension == "rs") {
        return false;
    }

    match path.extension().and_then(|extension| extension.to_str()) {
        Some(extension) => !ALLOWED_NON_RUST_EXTENSIONS.contains(&extension),
        None => !matches!(
            file_name,
            ".gitignore" | ".gitattributes" | "license" | "copying" | "notice"
        ),
    }
}

fn check_project(root: &Path) -> Result<(), String> {
    let mut files = Vec::new();
    collect_files(root, &mut files)?;
    let mut errors = Vec::new();
    for path in files {
        let relative = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let lower = relative.to_ascii_lowercase();
        if is_non_rust_source_file(&relative) {
            errors.push(format!(
                "non-Rust source or unapproved file remains: {relative}"
            ));
        }
        if matches!(
            lower.as_str(),
            "build.gradle"
                | "build.gradle.kts"
                | "settings.gradle"
                | "settings.gradle.kts"
                | "gradle.properties"
                | "gradlew"
                | "gradlew.bat"
        ) || lower.starts_with("gradle/")
            || lower.starts_with("app/")
            || lower.starts_with("scripts/")
        {
            errors.push(format!("legacy build path remains: {relative}"));
        }
    }

    let android_manifest = root.join("crates/dzp-ui-egui/Cargo.toml");
    let android_manifest_text = fs::read_to_string(&android_manifest)
        .map_err(|error| format!("cannot read {}: {error}", android_manifest.display()))?;
    if android_manifest_text.contains("java_sources")
        || android_manifest_text.contains("WolfPaintNativeActivity")
    {
        errors.push(
            "Android package metadata still references custom Java source or Activity".into(),
        );
    }
    if !android_manifest_text.contains("name = \"android.app.NativeActivity\"") {
        errors.push("Android launcher must use android.app.NativeActivity".into());
    }

    let workflow_dir = root.join(".github/workflows");
    let mut workflows = fs::read_dir(&workflow_dir)
        .map_err(|error| format!("cannot read {}: {error}", workflow_dir.display()))?
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".yml") || name.ends_with(".yaml"))
        .collect::<Vec<_>>();
    workflows.sort();
    if workflows.len() != 1 || workflows[0] != "pure-rust-android.yml" {
        errors.push(format!(
            "expected only pure-rust-android.yml, found {workflows:?}"
        ));
    }

    if errors.is_empty() {
        println!("repository source/build policy passed");
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    for entry in
        fs::read_dir(dir).map_err(|error| format!("cannot scan {}: {error}", dir.display()))?
    {
        let entry = entry.map_err(|error| format!("cannot read directory entry: {error}"))?;
        let path = entry.path();
        let name = entry.file_name();
        if name == ".git" || name == "target" {
            continue;
        }
        if path.is_dir() {
            collect_files(&path, out)?;
        } else {
            out.push(path);
        }
    }
    Ok(())
}

fn check_offline(root: &Path) -> Result<(), String> {
    const FORBIDDEN: &[&str] = &[
        "std::net",
        "TcpStream",
        "UdpSocket",
        "reqwest::",
        "hyper::",
        "ureq::",
        "tokio::net",
        "HttpURLConnection",
        "okhttp3",
        "WebView",
    ];
    let mut files = Vec::new();
    collect_files(root, &mut files)?;
    let mut errors = Vec::new();
    for path in files
        .into_iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "rs"))
    {
        if path.starts_with(root.join("crates/xtask")) {
            continue; // The checker necessarily contains the forbidden tokens it searches for.
        }
        let source = fs::read_to_string(&path)
            .map_err(|error| format!("cannot read Rust source {}: {error}", path.display()))?;
        for (line_no, line) in source.lines().enumerate() {
            for forbidden in FORBIDDEN {
                if line.contains(forbidden) {
                    errors.push(format!(
                        "{}:{}: forbidden network API token {forbidden}",
                        path.display(),
                        line_no + 1
                    ));
                }
            }
        }
    }
    if errors.is_empty() {
        println!("Rust source offline scan passed");
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_policy_rejects_non_rust_source_and_binary_extensions() {
        for path in [
            "MainActivity.java",
            "Activity.kt",
            "build.gradle.kts",
            "script.py",
            "frontend.tsx",
            "native/renderer.cpp",
            "tools/release.sh",
            "module.wasm",
            "classes.dex",
            "unknown-language.pas",
            "Makefile",
            "Dockerfile",
        ] {
            assert!(is_non_rust_source_file(path), "policy must reject {path}");
        }
    }

    #[test]
    fn project_policy_allows_rust_and_declarative_project_files() {
        for path in [
            "crates/editor/src/lib.rs",
            "Cargo.toml",
            "Cargo.lock",
            ".github/workflows/pure-rust-android.yml",
            "android/resources/values/colors.xml",
            "README.md",
            "android/resources/drawable-nodpi/icon.webp",
            ".gitignore",
            ".gitattributes",
            "LICENSE",
        ] {
            assert!(
                !is_non_rust_source_file(path),
                "policy must allow declarative/resource file {path}"
            );
        }
    }

    fn minimal_arm64_elf(alignment: u64) -> Vec<u8> {
        let mut data = vec![0u8; 64 + 56];
        data[..4].copy_from_slice(b"\x7fELF");
        data[4] = 2;
        data[5] = 1;
        data[6] = 1;
        data[16..18].copy_from_slice(&3u16.to_le_bytes());
        data[18..20].copy_from_slice(&183u16.to_le_bytes());
        data[32..40].copy_from_slice(&64u64.to_le_bytes());
        data[52..54].copy_from_slice(&64u16.to_le_bytes());
        data[54..56].copy_from_slice(&56u16.to_le_bytes());
        data[56..58].copy_from_slice(&1u16.to_le_bytes());
        data[64..68].copy_from_slice(&1u32.to_le_bytes());
        data[72..80].copy_from_slice(&0u64.to_le_bytes());
        data[80..88].copy_from_slice(&0u64.to_le_bytes());
        data[96..104].copy_from_slice(&0u64.to_le_bytes());
        data[104..112].copy_from_slice(&0u64.to_le_bytes());
        data[112..120].copy_from_slice(&alignment.to_le_bytes());
        data
    }

    #[test]
    fn detects_dex_classes_in_apks() {
        assert!(is_dex_entry("classes.dex"));
        assert!(is_dex_entry("classes2.dex"));
        assert!(is_dex_entry("classes12.dex"));
        assert!(is_dex_entry("nested/classes.dex"));
        assert!(!is_dex_entry("assets/classes.dex.txt"));
        assert!(!is_dex_entry("lib/arm64-v8a/libmain.so"));
    }

    #[test]
    fn accepts_arm64_elf_with_16k_load_alignment() {
        let aligns = elf_load_alignments(&minimal_arm64_elf(PAGE_SIZE)).unwrap();
        assert_eq!(aligns, vec![PAGE_SIZE]);
    }

    #[test]
    fn rejects_elf_with_smaller_load_alignment() {
        let error = elf_load_alignments(&minimal_arm64_elf(4096)).unwrap_err();
        assert!(error.contains("smaller than 16 KiB"));
    }

    #[test]
    fn rejects_non_arm64_elf() {
        let mut data = minimal_arm64_elf(PAGE_SIZE);
        data[18..20].copy_from_slice(&62u16.to_le_bytes());
        assert!(
            elf_load_alignments(&data)
                .unwrap_err()
                .contains("not AArch64")
        );
    }
}

// Validate the packaged APK. Unknown Cargo metadata can otherwise be silently ignored.
fn verify_photo_access(dump: &str) -> Result<(), String> {
    for name in [
        "android.permission.READ_EXTERNAL_STORAGE",
        "android.permission.READ_MEDIA_IMAGES",
        "android.permission.READ_MEDIA_VISUAL_USER_SELECTED",
    ] {
        if !dump.contains(name) {
            return Err(format!("Missing {name} in packaged Android manifest"));
        }
    }
    Ok(())
}

#[test]
fn photo_access_requires_legacy_modern_and_partial_permissions() {
    let permissions = [
        "android.permission.READ_EXTERNAL_STORAGE",
        "android.permission.READ_MEDIA_IMAGES",
        "android.permission.READ_MEDIA_VISUAL_USER_SELECTED",
    ];
    assert!(verify_photo_access(&permissions.join("\n")).is_ok());
    for name in permissions {
        assert!(
            verify_photo_access(&permissions.join("\n").replace(name, ""))
                .unwrap_err()
                .contains(name)
        );
    }
    assert!(verify_photo_access("").is_err());
}
