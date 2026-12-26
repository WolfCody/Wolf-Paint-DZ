//! Bounded image-dimension checks and Android ARGB-to-RGBA conversion helpers.

/// Validates image dimensions before allocating an RGBA pixel buffer.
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

/// Converts Android BitmapFactory ARGB pixels into straight-alpha RGBA bytes.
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

/// Power-of-two BitmapFactory sampling. Leave images within budget at 1:1.
pub(crate) fn photo_sample(w: i32, h: i32, limit: u64) -> Result<i32, &'static str> {
    let (w, h, _) = checked_rgba_bytes(w, h, 32768, u64::MAX)?;
    if limit < 4 {
        return Err("Insufficient photo budget");
    }
    let mut n = 1;
    while u64::from(w.div_ceil(n)) * u64::from(h.div_ceil(n)) * 4 > limit {
        n *= 2;
    }
    Ok(n as i32)
}

/// Map each source row directly into its EXIF display orientation, without a second full bitmap.
pub(crate) fn orient_row(out: &mut [u8], row: &[u8], y: usize, h: usize, orientation: i32) {
    let w = row.len() / 4;
    if !(2..=8).contains(&orientation) {
        out[y * row.len()..(y + 1) * row.len()].copy_from_slice(row);
        return;
    }
    for (x, pixel) in row.as_chunks::<4>().0.iter().enumerate() {
        let i = match orientation {
            2 => y * w + (w - 1 - x),
            3 => (h - 1 - y) * w + (w - 1 - x),
            4 => (h - 1 - y) * w + x,
            5 => x * h + y,
            6 => x * h + (h - 1 - y),
            7 => (w - 1 - x) * h + (h - 1 - y),
            _ => (w - 1 - x) * h + y,
        };
        out[i * 4..i * 4 + 4].copy_from_slice(pixel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAX_BYTES: u64 = 64 * 1024 * 1024;
    const MAX_DIMENSION: u32 = 32_768;

    #[test]
    fn camera_photo_budget_and_exif() {
        assert_eq!(photo_sample(4000, 3000, 64 << 20), Ok(1));
        assert_eq!(photo_sample(8000, 6000, 64 << 20), Ok(2));
        assert_eq!(photo_sample(8193, 8193, 64 << 20), Ok(4));
        assert!(photo_sample(-1, 5, 64 << 20).is_err());
        for (orientation, expected) in [
            (1, [1, 2, 3, 4, 5, 6]),
            (2, [3, 2, 1, 6, 5, 4]),
            (3, [6, 5, 4, 3, 2, 1]),
            (4, [4, 5, 6, 1, 2, 3]),
            (5, [1, 4, 2, 5, 3, 6]),
            (6, [4, 1, 5, 2, 6, 3]),
            (7, [6, 3, 5, 2, 4, 1]),
            (8, [3, 6, 2, 5, 1, 4]),
        ] {
            let mut rgba = [0; 24];
            for y in 0..2 {
                let row: Vec<_> = (1..=3).flat_map(|x| [x + 3 * y as u8; 4]).collect();
                orient_row(&mut rgba, &row, y, 2, orientation);
            }
            assert_eq!(
                rgba.as_chunks::<4>()
                    .0
                    .iter()
                    .map(|p| p[0])
                    .collect::<Vec<_>>(),
                expected
            );
        }
    }

    #[test]
    fn decoded_image_bounds_accept_exact_rgba_limit() {
        let (width, height, bytes) =
            checked_rgba_bytes(32_768, 512, MAX_DIMENSION, MAX_BYTES).unwrap();
        assert_eq!((width, height, bytes), (32_768, 512, 64 * 1024 * 1024));
    }

    #[test]
    fn decoded_image_bounds_reject_invalid_dimensions_and_limits() {
        assert!(checked_rgba_bytes(0, 10, MAX_DIMENSION, MAX_BYTES).is_err());
        assert!(checked_rgba_bytes(-1, 10, MAX_DIMENSION, MAX_BYTES).is_err());
        assert!(checked_rgba_bytes(32_769, 1, MAX_DIMENSION, MAX_BYTES).is_err());
        assert!(checked_rgba_bytes(4096, 4097, MAX_DIMENSION, MAX_BYTES).is_err());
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
}
