//! Native, temporary state for importing a decoded RGBA image into a raster document.
//!
//! This module owns only the bounded source pixels and their projective mapping.
//! It does not mutate a Document, allocate raster tiles, or render into an Android
//! SurfaceView. Those operations are deliberately separate later stages.

use crate::transform::{Point, ProjectiveTransform, Quad, TransformError};
use core_model::MAX_CANVAS_DIMENSION;
use core_raster::premultiply;
use std::fmt;

/// Maximum decoded source image payload retained by one import session (64 MiB).
///
/// This is an explicit temporary-source cap, separate from the Engine-wide tile
/// allocation budget. It bounds the Rust-owned copy before any document tiles exist.
pub const MAX_IMPORT_SOURCE_BYTES: usize = 64 * 1024 * 1024;

/// Decoded source pixels in row-major, top-to-bottom, straight-alpha RGBA8 order.
#[derive(Debug)]
struct SourceImage {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl SourceImage {
    fn validated_source_byte_count(width: u32, height: u32) -> Result<usize, ImageImportError> {
        if width == 0 || height == 0 {
            return Err(ImageImportError::InvalidDimensions);
        }
        if width > MAX_CANVAS_DIMENSION || height > MAX_CANVAS_DIMENSION {
            return Err(ImageImportError::DimensionLimitExceeded {
                width,
                height,
                max_dimension: MAX_CANVAS_DIMENSION,
            });
        }
        let expected_bytes = u64::from(width)
            .checked_mul(u64::from(height))
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or(ImageImportError::SourceBufferTooLarge {
                requested_bytes: u64::MAX,
                max_bytes: MAX_IMPORT_SOURCE_BYTES,
            })?;
        if expected_bytes > MAX_IMPORT_SOURCE_BYTES as u64 {
            return Err(ImageImportError::SourceBufferTooLarge {
                requested_bytes: expected_bytes,
                max_bytes: MAX_IMPORT_SOURCE_BYTES,
            });
        }
        usize::try_from(expected_bytes).map_err(|_| ImageImportError::SourceBufferTooLarge {
            requested_bytes: expected_bytes,
            max_bytes: MAX_IMPORT_SOURCE_BYTES,
        })
    }

    fn copy_from_rgba8(width: u32, height: u32, rgba: &[u8]) -> Result<Self, ImageImportError> {
        let expected_bytes = Self::validated_source_byte_count(width, height)?;
        if rgba.len() != expected_bytes {
            return Err(ImageImportError::BufferLengthMismatch {
                expected_bytes,
                actual_bytes: rgba.len(),
            });
        }
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(expected_bytes)
            .map_err(|_| ImageImportError::AllocationFailed)?;
        pixels.extend_from_slice(rgba);
        Self::from_rgba8_owned(width, height, pixels)
    }

    fn from_rgba8_owned(
        width: u32,
        height: u32,
        pixels: Vec<u8>,
    ) -> Result<Self, ImageImportError> {
        let expected_bytes = Self::validated_source_byte_count(width, height)?;
        if pixels.len() != expected_bytes {
            return Err(ImageImportError::BufferLengthMismatch {
                expected_bytes,
                actual_bytes: pixels.len(),
            });
        }
        Ok(Self {
            width,
            height,
            pixels,
        })
    }

    /// Bilinear sample at normalized source coordinates, returned premultiplied.
    ///
    /// Interpolation happens after premultiplication so transparent texels cannot
    /// introduce coloured fringes around partially transparent image edges.
    fn sample_bilinear_premultiplied(&self, source: Point) -> [u8; 4] {
        let max_x = f64::from(self.width - 1);
        let max_y = f64::from(self.height - 1);

        // Source coordinates describe image edges (0 and 1). Pixel centres are
        // at (n + 0.5) / dimension, so shift by half a pixel and clamp at edges.
        let sample_x = (source.x * f64::from(self.width) - 0.5).clamp(0.0, max_x);
        let sample_y = (source.y * f64::from(self.height) - 0.5).clamp(0.0, max_y);

        let x0 = sample_x.floor() as u32;
        let y0 = sample_y.floor() as u32;
        let x1 = (x0 + 1).min(self.width - 1);
        let y1 = (y0 + 1).min(self.height - 1);
        let tx = sample_x - f64::from(x0);
        let ty = sample_y - f64::from(y0);

        let top_left = self.premultiplied_pixel(x0, y0);
        let top_right = self.premultiplied_pixel(x1, y0);
        let bottom_left = self.premultiplied_pixel(x0, y1);
        let bottom_right = self.premultiplied_pixel(x1, y1);

        let mut result = [0_u8; 4];
        for channel in 0..4 {
            let top =
                f64::from(top_left[channel]) * (1.0 - tx) + f64::from(top_right[channel]) * tx;
            let bottom = f64::from(bottom_left[channel]) * (1.0 - tx)
                + f64::from(bottom_right[channel]) * tx;
            result[channel] = (top * (1.0 - ty) + bottom * ty).round().clamp(0.0, 255.0) as u8;
        }
        result
    }

    fn premultiplied_pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let offset = ((y as usize * self.width as usize) + x as usize) * 4;
        premultiply([
            self.pixels[offset],
            self.pixels[offset + 1],
            self.pixels[offset + 2],
            self.pixels[offset + 3],
        ])
    }
}

/// Errors raised before or during preparation of a native image-import session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageImportError {
    InvalidDimensions,
    DimensionLimitExceeded {
        width: u32,
        height: u32,
        max_dimension: u32,
    },
    SourceBufferTooLarge {
        requested_bytes: u64,
        max_bytes: usize,
    },
    BufferLengthMismatch {
        expected_bytes: usize,
        actual_bytes: usize,
    },
    AllocationFailed,
    InvalidTransform(TransformError),
}

impl fmt::Display for ImageImportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDimensions => {
                formatter.write_str("image dimensions must both be greater than zero")
            }
            Self::DimensionLimitExceeded {
                width,
                height,
                max_dimension,
            } => write!(
                formatter,
                "image {width}x{height} exceeds the maximum source side of {max_dimension}",
            ),
            Self::SourceBufferTooLarge {
                requested_bytes,
                max_bytes,
            } => write!(
                formatter,
                "decoded image requires {requested_bytes} bytes; import limit is {max_bytes}",
            ),
            Self::BufferLengthMismatch {
                expected_bytes,
                actual_bytes,
            } => write!(
                formatter,
                "RGBA source buffer has {actual_bytes} bytes; expected exactly {expected_bytes}",
            ),
            Self::AllocationFailed => {
                formatter.write_str("unable to reserve memory for the decoded image")
            }
            Self::InvalidTransform(error) => write!(formatter, "invalid image transform: {error}"),
        }
    }
}

impl std::error::Error for ImageImportError {}

impl From<TransformError> for ImageImportError {
    fn from(error: TransformError) -> Self {
        Self::InvalidTransform(error)
    }
}

/// A temporary decoded image and its current document-space projective mapping.
///
/// The session owns one bounded source RGBA copy. Updating the destination quad is
/// transactional: an invalid quad leaves the previous transform usable. Sampling
/// returns premultiplied RGBA8 suitable for the existing document tile format.
///
/// This is not an applied raster layer. DrawingSession may composite it transiently
/// into the opaque editor frame, but the session owns no Document or Android state and
/// does not mutate raster tiles or document history.
#[derive(Debug)]
pub struct ImageImportSession {
    source: SourceImage,
    transform: ProjectiveTransform,
}

impl ImageImportSession {
    /// Copies a decoded straight-alpha RGBA8 buffer into a bounded native session.
    pub fn new(
        width: u32,
        height: u32,
        rgba: &[u8],
        destination: Quad,
    ) -> Result<Self, ImageImportError> {
        let transform = ProjectiveTransform::from_quad(destination)?;
        let source = SourceImage::copy_from_rgba8(width, height, rgba)?;
        Ok(Self { source, transform })
    }

    /// Takes ownership of a previously bounded decoder buffer without a second full copy.
    pub fn new_owned(
        width: u32,
        height: u32,
        rgba: Vec<u8>,
        destination: Quad,
    ) -> Result<Self, ImageImportError> {
        let transform = ProjectiveTransform::from_quad(destination)?;
        let source = SourceImage::from_rgba8_owned(width, height, rgba)?;
        Ok(Self { source, transform })
    }

    pub fn source_dimensions(&self) -> (u32, u32) {
        (self.source.width, self.source.height)
    }

    /// Bytes reserved by the Rust-owned source allocation (excludes caller memory).
    pub fn source_bytes(&self) -> usize {
        self.source.pixels.capacity()
    }

    pub fn destination(&self) -> Quad {
        self.transform.destination()
    }

    /// Replaces the mapping only when all four corners form a valid convex quad.
    pub fn update_destination(&mut self, destination: Quad) -> Result<(), ImageImportError> {
        let transform = ProjectiveTransform::from_quad(destination)?;
        self.transform = transform;
        Ok(())
    }

    /// Samples a document-space point, returning None outside the transformed image.
    pub fn sample_document_point(&self, x: f64, y: f64) -> Option<[u8; 4]> {
        let source = self.transform.sample_coordinates(Point::new(x, y))?;
        Some(self.source.sample_bilinear_premultiplied(source))
    }

    /// Samples the centre of one document pixel.
    pub fn sample_document_pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        self.sample_document_point(f64::from(x) + 0.5, f64::from(y) + 0.5)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rectangle(width: f64, height: f64) -> Quad {
        Quad::new(
            Point::new(0.0, 0.0),
            Point::new(width, 0.0),
            Point::new(width, height),
            Point::new(0.0, height),
        )
    }

    #[test]
    fn session_owns_the_decoded_source_and_samples_exact_pixel_centres() {
        let mut rgba = vec![
            255, 0, 0, 255, // red
            0, 255, 0, 255, // green
        ];
        let session = ImageImportSession::new(2, 1, &rgba, rectangle(2.0, 1.0)).unwrap();
        rgba.fill(0);

        assert_eq!(session.source_dimensions(), (2, 1));
        assert_eq!(session.sample_document_pixel(0, 0), Some([255, 0, 0, 255]));
        assert_eq!(session.sample_document_pixel(1, 0), Some([0, 255, 0, 255]));
        assert_eq!(session.sample_document_pixel(2, 0), None);
    }

    #[test]
    fn bilinear_sampling_interpolates_opaque_source_pixels() {
        let rgba = [
            255, 0, 0, 255, // red
            0, 0, 255, 255, // blue
        ];
        let session = ImageImportSession::new(2, 1, &rgba, rectangle(2.0, 1.0)).unwrap();

        assert_eq!(
            session.sample_document_point(1.0, 0.5),
            Some([128, 0, 128, 255]),
        );
    }

    #[test]
    fn bilinear_sampling_avoids_colour_fringes_from_transparent_texels() {
        let rgba = [
            255, 0, 0, 255, // opaque red
            0, 255, 0, 0, // transparent green; its RGB must not bleed
        ];
        let session = ImageImportSession::new(2, 1, &rgba, rectangle(2.0, 1.0)).unwrap();

        assert_eq!(
            session.sample_document_point(1.0, 0.5),
            Some([128, 0, 0, 128]),
        );
    }

    #[test]
    fn partially_transparent_source_is_premultiplied_once() {
        let rgba = [200, 100, 50, 128];
        let session = ImageImportSession::new(1, 1, &rgba, rectangle(4.0, 4.0)).unwrap();

        assert_eq!(
            session.sample_document_pixel(2, 2),
            Some(premultiply([200, 100, 50, 128])),
        );
    }

    #[test]
    fn invalid_quad_update_keeps_the_last_valid_transform() {
        let rgba = [255, 0, 0, 255];
        let mut session = ImageImportSession::new(1, 1, &rgba, rectangle(2.0, 2.0)).unwrap();
        let previous = session.destination();
        let invalid = Quad::new(
            Point::new(0.0, 0.0),
            Point::new(2.0, 2.0),
            Point::new(0.0, 2.0),
            Point::new(2.0, 0.0),
        );

        assert_eq!(
            session.update_destination(invalid),
            Err(ImageImportError::InvalidTransform(
                TransformError::NonConvexQuad
            )),
        );
        assert_eq!(session.destination(), previous);
        assert_eq!(session.sample_document_pixel(0, 0), Some([255, 0, 0, 255]));
    }

    #[test]
    fn invalid_dimensions_and_buffer_lengths_are_rejected() {
        assert_eq!(
            ImageImportSession::new(0, 1, &[], rectangle(1.0, 1.0)).unwrap_err(),
            ImageImportError::InvalidDimensions,
        );
        assert_eq!(
            ImageImportSession::new(1, 1, &[1, 2, 3], rectangle(1.0, 1.0)).unwrap_err(),
            ImageImportError::BufferLengthMismatch {
                expected_bytes: 4,
                actual_bytes: 3,
            },
        );
    }

    #[test]
    fn source_buffer_cap_is_checked_before_copying() {
        assert_eq!(
            ImageImportSession::new(4097, 4096, &[], rectangle(1.0, 1.0)).unwrap_err(),
            ImageImportError::SourceBufferTooLarge {
                requested_bytes: 4097_u64 * 4096 * 4,
                max_bytes: MAX_IMPORT_SOURCE_BYTES,
            },
        );
    }

    #[test]
    fn source_dimension_cap_is_checked_before_buffer_length() {
        assert_eq!(
            ImageImportSession::new(MAX_CANVAS_DIMENSION + 1, 1, &[], rectangle(1.0, 1.0),)
                .unwrap_err(),
            ImageImportError::DimensionLimitExceeded {
                width: MAX_CANVAS_DIMENSION + 1,
                height: 1,
                max_dimension: MAX_CANVAS_DIMENSION,
            },
        );
    }
}
