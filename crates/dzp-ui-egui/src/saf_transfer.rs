//! Bounded, atomic file transfer helpers for Android Storage Access Framework descriptors.
//!
//! The Android Activity layer is responsible only for launching the system document picker
//! and detaching the selected ParcelFileDescriptor. File copying and size enforcement live in
//! Rust so SAF providers never stream unbounded content through the Java bridge.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub(crate) const COPY_BUFFER_BYTES: usize = 64 * 1024;

#[cfg(target_os = "android")]
pub(crate) const MAX_IMAGE_DECODED_BYTES: u64 = 64 * 1024 * 1024;
#[cfg(target_os = "android")]
pub(crate) const MAX_IMAGE_SOURCE_BYTES: u64 = 256 * 1024 * 1024;
#[cfg(target_os = "android")]
pub(crate) const MAX_PROJECT_TRANSFER_BYTES: u64 = 640 * 1024 * 1024;
#[cfg(target_os = "android")]
pub(crate) const MAX_RASTER_EXPORT_BYTES: u64 = 272 * 1024 * 1024;

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(1);

/// Copies a non-empty stream without ever writing more than `maximum_bytes`.
///
/// The size check happens before each write, so the destination cannot receive a
/// byte beyond the declared transfer budget even when the source is adversarial.
pub(crate) fn copy_bounded<R: Read, W: Write>(
    reader: &mut R,
    writer: &mut W,
    maximum_bytes: u64,
) -> io::Result<u64> {
    if maximum_bytes == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "file transfer limit must be greater than zero",
        ));
    }

    let mut buffer = [0_u8; COPY_BUFFER_BYTES];
    let mut total = 0_u64;
    loop {
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }

        let next = total
            .checked_add(count as u64)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "file size overflow"))?;
        if next > maximum_bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("file exceeds the {maximum_bytes}-byte transfer limit"),
            ));
        }

        writer.write_all(&buffer[..count])?;
        total = next;
    }

    if total == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the selected document is empty",
        ));
    }
    Ok(total)
}

/// Copies an incoming SAF descriptor into an app-private staging file atomically.
///
/// A failed read, size-limit violation, flush, or rename leaves an existing destination
/// untouched and removes the incomplete temporary file.
pub(crate) fn stage_bounded<R: Read>(
    reader: &mut R,
    destination: &Path,
    maximum_bytes: u64,
) -> io::Result<u64> {
    let parent = destination.parent().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "staging destination has no parent directory",
        )
    })?;
    fs::create_dir_all(parent)?;

    let temporary = unique_temporary_path(destination);
    let result = (|| {
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        let copied = copy_bounded(reader, &mut output, maximum_bytes)?;
        output.flush()?;
        output.sync_all()?;
        drop(output);
        fs::rename(&temporary, destination)?;
        Ok(copied)
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

/// Streams a prepared app-private export into the selected SAF output descriptor.
pub(crate) fn copy_path_to_writer<W: Write>(
    source: &Path,
    writer: &mut W,
    maximum_bytes: u64,
) -> io::Result<u64> {
    let mut input = File::open(source)?;
    let metadata_len = input.metadata()?.len();
    if metadata_len == 0 || metadata_len > maximum_bytes {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("export is empty or exceeds the {maximum_bytes}-byte transfer limit"),
        ));
    }

    let copied = copy_bounded(&mut input, writer, maximum_bytes)?;
    if copied != metadata_len {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "prepared export changed while it was being transferred",
        ));
    }
    writer.flush()?;
    Ok(copied)
}

/// Takes ownership of a detached Android/Unix descriptor as a Rust File.
///
/// The caller must pass an owned descriptor (for Android, use
/// `ParcelFileDescriptor.detachFd`). The returned File closes it on drop.
#[cfg(unix)]
pub(crate) fn owned_file_from_fd(fd: i32) -> io::Result<File> {
    if fd < 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "SAF file descriptor is invalid",
        ));
    }

    use std::os::fd::FromRawFd;
    // SAFETY: the API contract requires the caller to transfer ownership of fd.
    Ok(unsafe { File::from_raw_fd(fd) })
}

/// Closes a detached descriptor that could not be handed to a transfer helper.
#[cfg(unix)]
pub(crate) fn close_owned_fd(fd: i32) {
    if fd >= 0 {
        use std::os::fd::FromRawFd;
        // SAFETY: this is called only while the caller still owns the detached fd.
        drop(unsafe { File::from_raw_fd(fd) });
    }
}

/// Takes ownership of a detached Android/Unix descriptor and stages it atomically.
#[cfg(unix)]
pub(crate) fn stage_from_owned_fd(
    fd: i32,
    destination: &Path,
    maximum_bytes: u64,
) -> io::Result<u64> {
    let mut reader = owned_file_from_fd(fd)?;
    stage_bounded(&mut reader, destination, maximum_bytes)
}

/// Takes ownership of a detached Android/Unix descriptor and writes a staged file to it.
#[cfg(unix)]
pub(crate) fn copy_path_to_owned_fd(source: &Path, fd: i32, maximum_bytes: u64) -> io::Result<u64> {
    let mut writer = owned_file_from_fd(fd)?;
    copy_path_to_writer(source, &mut writer, maximum_bytes)
}

/// Validates decoded image dimensions before allocating an RGBA pixel buffer.
pub(crate) fn checked_rgba_bytes(
    width: i32,
    height: i32,
    maximum_dimension: u32,
    maximum_bytes: u64,
) -> Result<(u32, u32, usize), &'static str> {
    if width <= 0 || height <= 0 {
        return Err("Image dimensions must be positive");
    }
    let width = width as u32;
    let height = height as u32;
    if width > maximum_dimension || height > maximum_dimension {
        return Err("Image dimensions exceed the supported maximum");
    }
    let byte_count = (width as u64)
        .checked_mul(height as u64)
        .and_then(|pixels| pixels.checked_mul(4))
        .filter(|bytes| *bytes > 0 && *bytes <= maximum_bytes)
        .ok_or("Decoded image exceeds the configured RGBA byte limit")?;
    let byte_count = usize::try_from(byte_count)
        .map_err(|_| "Decoded image byte count exceeds addressable memory")?;
    Ok((width, height, byte_count))
}

/// Converts Android BitmapFactory ARGB pixels into premultiplied-independent RGBA bytes.
pub(crate) fn argb_row_to_rgba(source: &[i32], destination: &mut [u8]) -> Result<(), &'static str> {
    let expected = source
        .len()
        .checked_mul(4)
        .ok_or("Decoded image row size overflowed")?;
    if destination.len() != expected {
        return Err("Decoded image row buffer has an invalid size");
    }

    let (rgba_pixels, remainder) = destination.as_chunks_mut::<4>();
    if !remainder.is_empty() || rgba_pixels.len() != source.len() {
        return Err("Decoded image row buffer has an invalid size");
    }
    for (argb, rgba) in source.iter().zip(rgba_pixels) {
        let value = *argb as u32;
        rgba[0] = ((value >> 16) & 0xff) as u8;
        rgba[1] = ((value >> 8) & 0xff) as u8;
        rgba[2] = (value & 0xff) as u8;
        rgba[3] = ((value >> 24) & 0xff) as u8;
    }
    Ok(())
}

fn unique_temporary_path(destination: &Path) -> PathBuf {
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("saf-transfer");
    destination.with_file_name(format!(".{name}.{}.{}.tmp", std::process::id(), sequence))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn test_directory() -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        std::env::temp_dir().join(format!(
            "dzp-saf-transfer-test-{}-{nonce}",
            std::process::id()
        ))
    }

    #[test]
    fn bounded_copy_accepts_an_exact_limit_and_preserves_bytes() {
        let source = vec![0x5A; COPY_BUFFER_BYTES * 2 + 17];
        let mut reader = Cursor::new(source.clone());
        let mut output = Vec::new();

        let copied = copy_bounded(&mut reader, &mut output, source.len() as u64).unwrap();

        assert_eq!(copied, source.len() as u64);
        assert_eq!(output, source);
    }

    #[test]
    fn bounded_copy_rejects_oversize_before_writing_past_the_limit() {
        let source = vec![0xA5; COPY_BUFFER_BYTES * 2 + 1];
        let mut reader = Cursor::new(source);
        let mut output = Vec::new();

        let error = copy_bounded(&mut reader, &mut output, COPY_BUFFER_BYTES as u64).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(output.len() <= COPY_BUFFER_BYTES);
    }

    #[test]
    fn bounded_copy_rejects_empty_documents() {
        let mut reader = Cursor::new(Vec::<u8>::new());
        let mut output = Vec::new();

        let error = copy_bounded(&mut reader, &mut output, 1024).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(output.is_empty());
    }

    #[test]
    fn atomic_staging_preserves_existing_destination_on_size_failure() {
        let directory = test_directory();
        fs::create_dir_all(&directory).unwrap();
        let destination = directory.join("project.rpx");
        fs::write(&destination, b"known-good").unwrap();

        let mut source = Cursor::new(vec![7_u8; 32]);
        let error = stage_bounded(&mut source, &destination, 16).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(fs::read(&destination).unwrap(), b"known-good");
        let entries = fs::read_dir(&directory).unwrap().count();
        assert_eq!(entries, 1, "failed staging must remove the temporary file");
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn atomic_staging_replaces_destination_only_after_complete_copy() {
        let directory = test_directory();
        let destination = directory.join("project.rpx");
        let payload = vec![0x3C; COPY_BUFFER_BYTES + 9];
        let mut source = Cursor::new(payload.clone());

        let copied = stage_bounded(&mut source, &destination, payload.len() as u64).unwrap();

        assert_eq!(copied, payload.len() as u64);
        assert_eq!(fs::read(&destination).unwrap(), payload);
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);
        fs::remove_dir_all(directory).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn owned_input_descriptor_is_staged_and_transferred_exactly_once() {
        use std::os::fd::IntoRawFd;

        let directory = test_directory();
        fs::create_dir_all(&directory).unwrap();
        let source = directory.join("provider-input.rpx");
        let destination = directory.join("staged.rpx");
        let payload = vec![0x6D; COPY_BUFFER_BYTES + 11];
        fs::write(&source, &payload).unwrap();
        let descriptor = File::open(&source).unwrap().into_raw_fd();

        let copied = stage_from_owned_fd(descriptor, &destination, payload.len() as u64).unwrap();

        assert_eq!(copied, payload.len() as u64);
        assert_eq!(fs::read(&destination).unwrap(), payload);
        fs::remove_dir_all(directory).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn owned_output_descriptor_receives_the_complete_export() {
        use std::os::fd::IntoRawFd;

        let directory = test_directory();
        fs::create_dir_all(&directory).unwrap();
        let source = directory.join("prepared.png");
        let destination = directory.join("provider-output.png");
        let payload = vec![0x91; COPY_BUFFER_BYTES + 13];
        fs::write(&source, &payload).unwrap();
        let descriptor = File::create(&destination).unwrap().into_raw_fd();

        let copied = copy_path_to_owned_fd(&source, descriptor, payload.len() as u64).unwrap();

        assert_eq!(copied, payload.len() as u64);
        assert_eq!(fs::read(&destination).unwrap(), payload);
        fs::remove_dir_all(directory).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn unclaimed_owned_descriptor_can_be_closed_without_leaking() {
        use std::os::fd::IntoRawFd;

        let directory = test_directory();
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("descriptor.txt");
        fs::write(&path, b"fd").unwrap();
        let descriptor = File::open(&path).unwrap().into_raw_fd();

        close_owned_fd(descriptor);

        assert_eq!(fs::read(&path).unwrap(), b"fd");
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn decoded_image_bounds_accept_exact_rgba_limit() {
        let (width, height, bytes) =
            checked_rgba_bytes(32_768, 512, 32_768, 64 * 1024 * 1024).unwrap();
        assert_eq!((width, height, bytes), (32_768, 512, 64 * 1024 * 1024));
    }

    #[test]
    fn decoded_image_bounds_reject_invalid_dimensions_and_limits() {
        assert!(checked_rgba_bytes(0, 10, 32_768, 64 * 1024 * 1024).is_err());
        assert!(checked_rgba_bytes(-1, 10, 32_768, 64 * 1024 * 1024).is_err());
        assert!(checked_rgba_bytes(32_769, 1, 32_768, 64 * 1024 * 1024).is_err());
        assert!(checked_rgba_bytes(4096, 4097, 32_768, 64 * 1024 * 1024).is_err());
    }

    #[test]
    fn argb_pixels_convert_to_rgba_without_losing_alpha() {
        let source = [0x8040_2010_u32 as i32, 0xFF00_FF7F_u32 as i32];
        let mut output = [0_u8; 8];

        argb_row_to_rgba(&source, &mut output).unwrap();

        assert_eq!(output, [0x40, 0x20, 0x10, 0x80, 0x00, 0xFF, 0x7F, 0xFF]);
    }

    #[test]
    fn argb_conversion_rejects_mismatched_output_lengths() {
        let source = [0xFF00_0000_u32 as i32];
        let mut output = [0_u8; 3];

        assert!(argb_row_to_rgba(&source, &mut output).is_err());
    }

    #[test]
    fn export_copy_checks_file_size_and_flushes_the_destination() {
        let directory = test_directory();
        fs::create_dir_all(&directory).unwrap();
        let source_path = directory.join("export.png");
        let payload = vec![0xC3; COPY_BUFFER_BYTES + 3];
        fs::write(&source_path, &payload).unwrap();
        let mut destination = Vec::new();

        let copied =
            copy_path_to_writer(&source_path, &mut destination, payload.len() as u64).unwrap();

        assert_eq!(copied, payload.len() as u64);
        assert_eq!(destination, payload);
        assert!(
            copy_path_to_writer(&source_path, &mut Vec::new(), 1).is_err(),
            "export size must be validated before transfer"
        );
        fs::remove_dir_all(directory).unwrap();
    }
}
