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
pub(crate) fn argb_row_to_rgba(
    source: &[i32],
    destination: &mut [u8],
) -> Result<(), &'static str> {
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

#[cfg(test)]
mod tests {
    use super::*;

    const MAX_BYTES: u64 = 64 * 1024 * 1024;
    const MAX_DIMENSION: u32 = 32_768;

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
