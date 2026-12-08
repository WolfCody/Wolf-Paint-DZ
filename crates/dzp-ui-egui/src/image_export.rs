//! Bounded, atomic JPEG and WebP encoders for flattened RGBA8 canvas exports.
//!
//! The raster compositor supplies premultiplied-alpha RGBA8. JPEG is composited over
//! white because the format has no alpha channel; WebP is encoded losslessly with
//! straight alpha. Both codecs stream their output to a same-directory staging file
//! and enforce the same size limit as the Android SAF transfer layer.

use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

const MAX_ENCODED_IMAGE_BYTES: usize = 272 * 1024 * 1024;
const WEBP_MAX_DIMENSION: u32 = 16_384;

fn invalid_input(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn validate_rgba(width: u32, height: u32, rgba: &[u8]) -> io::Result<()> {
    if width == 0 || height == 0 {
        return Err(invalid_input("image dimensions must be non-zero"));
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| invalid_input("image dimensions overflow addressable memory"))?;
    if rgba.len() != expected {
        return Err(invalid_input(
            "RGBA buffer length does not match image dimensions",
        ));
    }
    Ok(())
}

fn temporary_path(destination: &Path, suffix: &'static str) -> io::Result<PathBuf> {
    let name = destination
        .file_name()
        .ok_or_else(|| invalid_input("image destination must have a filename"))?;
    let mut temporary_name = OsString::from(".");
    temporary_name.push(name);
    temporary_name.push(".");
    temporary_name.push(suffix);
    temporary_name.push(".tmp");
    Ok(destination.with_file_name(temporary_name))
}

struct LimitedWriter<'a, W: Write> {
    inner: &'a mut W,
    written: usize,
}

impl<'a, W: Write> LimitedWriter<'a, W> {
    fn new(inner: &'a mut W) -> Self {
        Self { inner, written: 0 }
    }
}

impl<W: Write> Write for LimitedWriter<'_, W> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        if buffer.len() > MAX_ENCODED_IMAGE_BYTES.saturating_sub(self.written) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "encoded image exceeds the 272 MiB transfer limit",
            ));
        }
        let written = self.inner.write(buffer)?;
        self.written = self.written.saturating_add(written);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

fn atomic_encode(
    destination: &Path,
    suffix: &'static str,
    encode: impl FnOnce(&mut LimitedWriter<'_, BufWriter<std::fs::File>>) -> io::Result<()>,
) -> io::Result<()> {
    let parent = destination
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let temporary = temporary_path(destination, suffix)?;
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
        {
            let mut limited = LimitedWriter::new(&mut writer);
            encode(&mut limited)?;
        }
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

fn composite_premultiplied_over_white(rgba: &mut [u8]) {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let inverse_alpha = 255_u16 - u16::from(pixel[3]);
        pixel[0] = (u16::from(pixel[0]) + inverse_alpha).min(255) as u8;
        pixel[1] = (u16::from(pixel[1]) + inverse_alpha).min(255) as u8;
        pixel[2] = (u16::from(pixel[2]) + inverse_alpha).min(255) as u8;
        pixel[3] = 255;
    }
}

fn unpremultiply_rgba(rgba: &mut [u8]) {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        if alpha == 0 {
            pixel[..3].fill(0);
        } else if alpha < 255 {
            for channel in &mut pixel[..3] {
                let straight = (u32::from(*channel) * 255 + alpha / 2) / alpha;
                *channel = straight.min(255) as u8;
            }
        }
    }
}

/// Writes a JPEG with transparent pixels composited over white.
///
/// The compositor buffer is changed in-place to avoid allocating another full-size
/// image. Quality is fixed at 90 for the current UI export action.
pub(crate) fn write_rgba_jpeg_atomic(
    destination: &Path,
    width: u32,
    height: u32,
    premultiplied_rgba: &mut [u8],
) -> io::Result<()> {
    validate_rgba(width, height, premultiplied_rgba)?;
    let width = u16::try_from(width)
        .map_err(|_| invalid_input("JPEG width exceeds the 65,535 pixel format limit"))?;
    let height = u16::try_from(height)
        .map_err(|_| invalid_input("JPEG height exceeds the 65,535 pixel format limit"))?;

    composite_premultiplied_over_white(premultiplied_rgba);
    atomic_encode(destination, "jpeg", |writer| {
        jpeg_encoder::Encoder::new(writer, 90)
            .encode(
                premultiplied_rgba,
                width,
                height,
                jpeg_encoder::ColorType::Rgba,
            )
            .map_err(|error| io::Error::other(format!("JPEG encoding failed: {error}")))
    })
}

/// Writes a lossless WebP with its alpha channel preserved.
///
/// WebP's 14-bit canvas dimensions are checked before entering the codec. The encoder
/// consumes straight-alpha RGBA8, so the supplied compositor buffer is unpremultiplied
/// in-place. Output is limited to 272 MiB to match the Android SAF copy boundary.
pub(crate) fn write_rgba_webp_atomic(
    destination: &Path,
    width: u32,
    height: u32,
    premultiplied_rgba: &mut [u8],
) -> io::Result<()> {
    validate_rgba(width, height, premultiplied_rgba)?;
    if width > WEBP_MAX_DIMENSION || height > WEBP_MAX_DIMENSION {
        return Err(invalid_input(
            "WebP dimensions exceed the 16,384 pixel format limit",
        ));
    }

    unpremultiply_rgba(premultiplied_rgba);
    atomic_encode(destination, "webp", |writer| {
        image_webp::WebPEncoder::new(writer)
            .encode(
                premultiplied_rgba,
                width,
                height,
                image_webp::ColorType::Rgba8,
            )
            .map_err(|error| io::Error::other(format!("WebP encoding failed: {error}")))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temporary_image_path(extension: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "dzp-image-export-{}-{nonce}.{extension}",
            std::process::id()
        ))
    }

    #[test]
    fn jpeg_is_written_atomically_and_has_valid_markers() {
        let path = temporary_image_path("jpg");
        let mut rgba = [128, 0, 0, 128];
        write_rgba_jpeg_atomic(&path, 1, 1, &mut rgba).unwrap();

        let encoded = fs::read(&path).unwrap();
        assert!(encoded.len() > 4);
        assert_eq!(&encoded[..2], &[0xff, 0xd8]);
        assert_eq!(&encoded[encoded.len() - 2..], &[0xff, 0xd9]);
        assert_eq!(rgba, [255, 127, 127, 255]);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn webp_is_lossless_and_preserves_straight_alpha() {
        let path = temporary_image_path("webp");
        let mut rgba = [128, 0, 0, 128];
        write_rgba_webp_atomic(&path, 1, 1, &mut rgba).unwrap();

        let encoded = fs::read(&path).unwrap();
        assert!(encoded.len() > 16);
        assert_eq!(&encoded[..4], b"RIFF");
        assert_eq!(&encoded[8..12], b"WEBP");
        assert_eq!(rgba, [255, 0, 0, 128]);

        let mut decoder = image_webp::WebPDecoder::new(Cursor::new(encoded)).unwrap();
        let mut decoded = [0_u8; 4];
        decoder.read_image(&mut decoded).unwrap();
        assert_eq!(decoded, [255, 0, 0, 128]);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn invalid_dimensions_are_rejected_before_creating_staging_files() {
        let jpeg = temporary_image_path("jpg");
        let webp = temporary_image_path("webp");
        let mut rgba = [0_u8; 4];
        assert!(write_rgba_jpeg_atomic(&jpeg, 0, 1, &mut rgba).is_err());
        assert!(write_rgba_webp_atomic(&webp, 1, 1, &mut rgba[..0]).is_err());
        assert!(!jpeg.exists());
        assert!(!webp.exists());
    }

    #[test]
    fn webp_rejects_dimensions_outside_its_canvas_limit() {
        let path = temporary_image_path("webp");
        let mut rgba = [];
        assert!(write_rgba_webp_atomic(&path, 16_385, 1, &mut rgba).is_err());
        assert!(!path.exists());
    }

    #[test]
    fn alpha_conversion_helpers_handle_fully_transparent_and_opaque_pixels() {
        let mut rgba = [0, 0, 0, 0, 10, 20, 30, 255];
        composite_premultiplied_over_white(&mut rgba);
        assert_eq!(rgba, [255, 255, 255, 255, 10, 20, 30, 255]);

        let mut rgba = [0, 0, 0, 0, 128, 0, 0, 128];
        unpremultiply_rgba(&mut rgba);
        assert_eq!(rgba, [0, 0, 0, 0, 255, 0, 0, 128]);
    }
}
