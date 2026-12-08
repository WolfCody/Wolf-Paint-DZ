//! Dependency-free, streaming PNG export for flattened premultiplied RGBA8 pixels.
//!
//! The encoder uses RFC 1950 zlib with RFC 1951 stored blocks. PNG IDAT chunks are
//! emitted incrementally, so export never allocates a second canvas-sized compressed
//! buffer. The input is converted from premultiplied to straight alpha one scanline at
//! a time, as required by the PNG format.

use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
const DEFLATE_STORED_BLOCK_BYTES: usize = 65_535;

fn invalid_input(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn temporary_path(destination: &Path) -> io::Result<PathBuf> {
    let name = destination
        .file_name()
        .ok_or_else(|| invalid_input("PNG destination must have a filename"))?;
    let mut temporary_name = OsString::from(".");
    temporary_name.push(name);
    temporary_name.push(".tmp");
    Ok(destination.with_file_name(temporary_name))
}

fn write_chunk(writer: &mut impl Write, kind: &[u8; 4], data: &[u8]) -> io::Result<()> {
    let length = u32::try_from(data.len())
        .map_err(|_| invalid_input("PNG chunk exceeds the 32-bit chunk limit"))?;
    writer.write_all(&length.to_be_bytes())?;
    writer.write_all(kind)?;
    writer.write_all(data)?;
    let checksum = crc32_update(crc32_update(0xffff_ffff, kind), data) ^ 0xffff_ffff;
    writer.write_all(&checksum.to_be_bytes())
}

const fn make_crc_table() -> [u32; 256] {
    let mut table = [0; 256];
    let mut index = 0;
    while index < table.len() {
        let mut value = index as u32;
        let mut bit = 0;
        while bit < 8 {
            value = if value & 1 == 0 {
                value >> 1
            } else {
                (value >> 1) ^ 0xedb8_8320
            };
            bit += 1;
        }
        table[index] = value;
        index += 1;
    }
    table
}

const CRC_TABLE: [u32; 256] = make_crc_table();

fn crc32_update(mut checksum: u32, bytes: &[u8]) -> u32 {
    for byte in bytes {
        let index = ((checksum ^ u32::from(*byte)) & 0xff) as usize;
        checksum = CRC_TABLE[index] ^ (checksum >> 8);
    }
    checksum
}

struct Adler32 {
    a: u32,
    b: u32,
}

impl Default for Adler32 {
    fn default() -> Self {
        Self { a: 1, b: 0 }
    }
}

impl Adler32 {
    fn update(&mut self, bytes: &[u8]) {
        const MODULUS: u32 = 65_521;
        // 5,552 input bytes keep both accumulators safely below u32::MAX.
        for block in bytes.chunks(5_552) {
            for byte in block {
                self.a += u32::from(*byte);
                self.b += self.a;
            }
            self.a %= MODULUS;
            self.b %= MODULUS;
        }
    }

    fn finish(&self) -> u32 {
        (self.b << 16) | self.a
    }
}

fn unpremultiply_rgba_row(source: &[u8], destination: &mut [u8]) {
    let (source_pixels, _) = source.as_chunks::<4>();
    let (destination_pixels, _) = destination.as_chunks_mut::<4>();

    for (source, destination) in source_pixels.iter().zip(destination_pixels.iter_mut()) {
        let alpha = u32::from(source[3]);
        destination[3] = source[3];
        if alpha == 0 {
            destination[..3].fill(0);
        } else if alpha == 255 {
            destination[..3].copy_from_slice(&source[..3]);
        } else {
            for (source_channel, destination_channel) in
                source[..3].iter().zip(destination[..3].iter_mut())
            {
                let value = (u32::from(*source_channel) * 255 + alpha / 2) / alpha;
                *destination_channel = value.min(255) as u8;
            }
        }
    }
}

/// Writes an RGBA8 PNG to a same-directory temporary file, then atomically replaces
/// the destination after the complete stream has been flushed and synced.
///
/// `premultiplied_rgba` is the document compositor's premultiplied RGBA8 output.
pub(crate) fn write_rgba_png_atomic(
    destination: &Path,
    width: u32,
    height: u32,
    premultiplied_rgba: &[u8],
) -> io::Result<()> {
    if width == 0 || height == 0 {
        return Err(invalid_input("PNG dimensions must be non-zero"));
    }
    let pixel_bytes = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| invalid_input("PNG dimensions overflow addressable memory"))?;
    if premultiplied_rgba.len() != pixel_bytes {
        return Err(invalid_input(
            "RGBA buffer length does not match PNG dimensions",
        ));
    }

    let parent = destination
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let temporary = temporary_path(destination)?;
    match fs::remove_file(&temporary) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }

    let write_result = (|| -> io::Result<()> {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        let mut writer = BufWriter::new(file);
        writer.write_all(PNG_SIGNATURE)?;

        let mut header = [0u8; 13];
        header[0..4].copy_from_slice(&width.to_be_bytes());
        header[4..8].copy_from_slice(&height.to_be_bytes());
        header[8] = 8; // bit depth
        header[9] = 6; // truecolor with alpha (RGBA)
        write_chunk(&mut writer, b"IHDR", &header)?;

        let row_bytes = (width as usize)
            .checked_mul(4)
            .ok_or_else(|| invalid_input("PNG row width overflows addressable memory"))?;
        let filtered_row_bytes = row_bytes
            .checked_add(1)
            .ok_or_else(|| invalid_input("PNG filtered row size overflows"))?;
        let total_filtered_bytes = filtered_row_bytes
            .checked_mul(height as usize)
            .ok_or_else(|| invalid_input("PNG filtered image size overflows"))?;
        let block_count = total_filtered_bytes.div_ceil(DEFLATE_STORED_BLOCK_BYTES);

        let mut straight_row = Vec::new();
        straight_row
            .try_reserve_exact(row_bytes)
            .map_err(|_| io::Error::other("unable to reserve PNG scanline"))?;
        straight_row.resize(row_bytes, 0);

        let mut filtered_row = Vec::new();
        filtered_row
            .try_reserve_exact(filtered_row_bytes)
            .map_err(|_| io::Error::other("unable to reserve filtered PNG scanline"))?;
        filtered_row.resize(filtered_row_bytes, 0);

        let mut payload = Vec::new();
        payload
            .try_reserve_exact(DEFLATE_STORED_BLOCK_BYTES + 16)
            .map_err(|_| io::Error::other("unable to reserve PNG deflate block"))?;

        let mut adler = Adler32::default();
        let mut remaining = total_filtered_bytes;
        let mut row_index = 0usize;
        let mut row_offset = 0usize;

        for block_index in 0..block_count {
            let is_final = block_index + 1 == block_count;
            let block_len = remaining.min(DEFLATE_STORED_BLOCK_BYTES);
            payload.clear();
            if block_index == 0 {
                // CMF=0x78, FLG=0x01: DEFLATE, 32 KiB window, no compression.
                payload.extend_from_slice(&[0x78, 0x01]);
            }

            // BFINAL in bit 0; BTYPE=00 (stored), already byte-aligned.
            payload.push(u8::from(is_final));
            let length = block_len as u16;
            payload.extend_from_slice(&length.to_le_bytes());
            payload.extend_from_slice(&(!length).to_le_bytes());

            let mut block_remaining = block_len;
            while block_remaining > 0 {
                if row_offset == 0 {
                    filtered_row[0] = 0; // PNG filter type None.
                    let start = row_index * row_bytes;
                    unpremultiply_rgba_row(
                        &premultiplied_rgba[start..start + row_bytes],
                        &mut straight_row,
                    );
                    filtered_row[1..].copy_from_slice(&straight_row);
                }

                let available = filtered_row_bytes - row_offset;
                let count = available.min(block_remaining);
                let bytes = &filtered_row[row_offset..row_offset + count];
                payload.extend_from_slice(bytes);
                adler.update(bytes);
                row_offset += count;
                block_remaining -= count;
                if row_offset == filtered_row_bytes {
                    row_index += 1;
                    row_offset = 0;
                }
            }

            remaining -= block_len;
            if is_final {
                payload.extend_from_slice(&adler.finish().to_be_bytes());
            }
            write_chunk(&mut writer, b"IDAT", &payload)?;
        }

        write_chunk(&mut writer, b"IEND", &[])?;
        writer.flush()?;
        writer.get_ref().sync_all()?;
        Ok(())
    })();

    if let Err(error) = write_result {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }

    if let Err(error) = fs::rename(&temporary, destination) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temporary_png_path() -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("dzp-png-{}-{nonce}.png", std::process::id()))
    }

    #[test]
    fn one_pixel_export_is_a_valid_rgba_png_with_straight_alpha() {
        // The compositor stores this as premultiplied half-opacity red.
        let path = temporary_png_path();
        write_rgba_png_atomic(&path, 1, 1, &[128, 0, 0, 128]).unwrap();
        let encoded = fs::read(&path).unwrap();

        assert_eq!(&encoded[..8], PNG_SIGNATURE);
        assert_eq!(&encoded[12..16], b"IHDR");
        assert_eq!(&encoded[16..20], &1u32.to_be_bytes());
        assert_eq!(&encoded[20..24], &1u32.to_be_bytes());

        let mut cursor = 8usize;
        let mut idat = Vec::new();
        while cursor < encoded.len() {
            let length =
                u32::from_be_bytes(encoded[cursor..cursor + 4].try_into().unwrap()) as usize;
            let kind = &encoded[cursor + 4..cursor + 8];
            let data_start = cursor + 8;
            let data_end = data_start + length;
            let stored_crc =
                u32::from_be_bytes(encoded[data_end..data_end + 4].try_into().unwrap());
            let actual_crc = crc32_update(
                crc32_update(0xffff_ffff, kind),
                &encoded[data_start..data_end],
            ) ^ 0xffff_ffff;
            assert_eq!(stored_crc, actual_crc);
            if kind == b"IDAT" {
                idat.extend_from_slice(&encoded[data_start..data_end]);
            }
            cursor = data_end + 4;
            if kind == b"IEND" {
                break;
            }
        }

        assert_eq!(&idat[..2], &[0x78, 0x01]);
        assert_eq!(idat[2], 1, "the single stored block must be final");
        let length = u16::from_le_bytes(idat[3..5].try_into().unwrap());
        assert_eq!(length, 5);
        assert_eq!(&idat[7..12], &[0, 255, 0, 0, 128]);
        assert_eq!(idat.len(), 16);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn adler32_preserves_the_initial_seed_across_incremental_updates() {
        let input = vec![255u8; 11_105];
        let mut incremental = Adler32::default();
        incremental.update(&input[..5_552]);
        incremental.update(&input[5_552..]);

        let mut single_pass = Adler32::default();
        single_pass.update(&input);

        let mut reference_a = 1u64;
        let mut reference_b = 0u64;
        for byte in input {
            reference_a = (reference_a + u64::from(byte)) % 65_521;
            reference_b = (reference_b + reference_a) % 65_521;
        }
        let reference = ((reference_b as u32) << 16) | reference_a as u32;

        assert_eq!(incremental.finish(), reference);
        assert_eq!(single_pass.finish(), reference);
    }

    #[test]
    fn rejects_mismatched_or_zero_sized_images_before_creating_a_file() {
        let path = temporary_png_path();
        assert!(write_rgba_png_atomic(&path, 0, 1, &[]).is_err());
        assert!(write_rgba_png_atomic(&path, 1, 1, &[0, 0, 0]).is_err());
        assert!(!path.exists());
    }

    #[test]
    fn unpremultiply_handles_transparent_and_opaque_pixels() {
        let mut output = [0u8; 8];
        unpremultiply_rgba_row(&[0, 0, 0, 0, 20, 30, 40, 255], &mut output);
        assert_eq!(output, [0, 0, 0, 0, 20, 30, 40, 255]);
    }
}
