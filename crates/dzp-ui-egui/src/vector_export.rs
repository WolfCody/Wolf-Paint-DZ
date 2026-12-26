//! Full-resolution transparent PNG export from committed vector geometry.

use std::path::Path;

use core_model::{CanvasSize, TILE_SIZE, TileCoord};
use core_vector::{
    VectorDocument,
    rasterize::{RasterizedTile, rasterize_tile},
    scene_io::{decode_scene, encode_scene},
    transform_session::VectorTransformSession,
};

use crate::{png_export::write_rgba_png_atomic, project_paths::safe_project_stem};

// A 4096 × 4096 image fits within this mobile allocation budget.
const MAX_EXPORT_PIXELS: u64 = 16 * 1024 * 1024;

pub(crate) struct VectorPngExport {
    scene: Vec<u8>,
    pub(crate) filename: String,
}

impl VectorPngExport {
    /// Freeze only committed geometry, independent of subsequent editor changes.
    pub(crate) fn capture(session: &VectorTransformSession) -> Result<Self, String> {
        let document = session.committed_document().map_err(|e| e.to_string())?;
        validate_size(document.canvas())?;
        let scene = encode_scene(document).map_err(|e| e.to_string())?;
        let filename = format!("{}.png", safe_project_stem(document.name()));
        Ok(Self { scene, filename })
    }

    /// Called on the export worker. A failed render never writes a partial PNG.
    pub(crate) fn write_png(self, destination: &Path) -> Result<(), String> {
        let document = decode_scene(&self.scene).map_err(|e| e.to_string())?;
        drop(self.scene);
        let rendered = render_full_size(&document)?;
        write_rgba_png_atomic(
            destination,
            rendered.width,
            rendered.height,
            &rendered.pixels,
        )
        .map_err(|e| e.to_string())
    }
}

fn validate_size(canvas: CanvasSize) -> Result<usize, String> {
    if canvas.pixel_count() > MAX_EXPORT_PIXELS {
        return Err("PNG export supports up to 16,777,216 pixels (4096 × 4096).".into());
    }
    Ok(canvas.pixel_count() as usize * 4)
}

fn render_full_size(document: &VectorDocument) -> Result<RasterizedTile, String> {
    let canvas = document.canvas();
    let byte_len = validate_size(canvas)?;
    let width = canvas.width();
    let height = canvas.height();
    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(byte_len)
        .map_err(|_| "Not enough memory for vector PNG export".to_owned())?;
    pixels.resize(byte_len, 0);

    for ty in 0..height.div_ceil(TILE_SIZE) {
        for tx in 0..width.div_ceil(TILE_SIZE) {
            let tile =
                rasterize_tile(document, TileCoord::new(tx, ty)).map_err(|e| e.to_string())?;
            let x = (tx * TILE_SIZE) as usize;
            let y = (ty * TILE_SIZE) as usize;
            let stride = tile.width as usize * 4;
            for (row, source) in tile.pixels.chunks_exact(stride).enumerate() {
                let offset = ((y + row) * width as usize + x) * 4;
                pixels[offset..offset + stride].copy_from_slice(source);
            }
        }
    }
    Ok(RasterizedTile {
        width,
        height,
        pixels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vector_workspace::{Tool, VectorWorkspace};
    use core_vector::{Color, Point};

    #[test]
    fn export_preserves_exact_dimensions_alpha_and_partial_tiles() {
        let width = TILE_SIZE + 7;
        let height = TILE_SIZE + 11;
        let mut workspace =
            VectorWorkspace::new("Sticker", CanvasSize::new(width, height).unwrap()).unwrap();
        let boundary = f64::from(TILE_SIZE);
        workspace
            .add(
                Tool::Rectangle,
                Point::new(boundary - 5.0, boundary - 5.0),
                Point::new(boundary + 4.0, boundary + 4.0),
                vec![],
                Color::rgba(240, 40, 20, 128),
                1.0,
            )
            .unwrap();
        let image = render_full_size(workspace.doc()).unwrap();
        assert_eq!((image.width, image.height), (width, height));
        let pixel = |x, y| {
            let offset = ((y * width + x) * 4) as usize;
            &image.pixels[offset..offset + 4]
        };
        assert_eq!(pixel(0, 0), &[0; 4]);
        for (x, y) in [
            (TILE_SIZE - 1, TILE_SIZE - 1),
            (TILE_SIZE, TILE_SIZE - 1),
            (TILE_SIZE - 1, TILE_SIZE),
            (TILE_SIZE, TILE_SIZE),
        ] {
            assert_eq!(pixel(x, y), &[120, 20, 10, 128]);
        }
        assert_eq!(pixel(width - 1, height - 1), &[0; 4]);
    }

    #[test]
    fn capture_ignores_later_edits_and_refuses_active_transforms() {
        let mut workspace =
            VectorWorkspace::new("Мой стикер", CanvasSize::new(32, 32).unwrap()).unwrap();
        workspace
            .add(
                Tool::Rectangle,
                Point::new(2.0, 2.0),
                Point::new(10.0, 10.0),
                vec![],
                Color::BLACK,
                1.0,
            )
            .unwrap();
        let snapshot = VectorPngExport::capture(&workspace.session).unwrap();
        assert_eq!(snapshot.filename, "Мой-стикер.png");
        workspace.begin_move().unwrap();
        workspace.preview_move(Point::new(5.0, 0.0)).unwrap();
        assert!(VectorPngExport::capture(&workspace.session).is_err());
        workspace.cancel_move();
        workspace.delete().unwrap();
        let document = decode_scene(&snapshot.scene).unwrap();
        assert_eq!(document.node_count(), 1);
        assert_eq!(workspace.doc().node_count(), 0);

        let dir = std::env::temp_dir().join(format!("dzp-vector-png-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(&snapshot.filename);
        snapshot.write_png(&path).unwrap();
        let png = std::fs::read(&path).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(&png[16..24], &[0, 0, 0, 32, 0, 0, 0, 32]);
        assert_eq!(png[25], 6); // RGBA, including transparency.
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn oversized_canvas_is_rejected_before_allocating_pixels() {
        let workspace =
            VectorWorkspace::new("Large", CanvasSize::new(4097, 4096).unwrap()).unwrap();
        assert!(VectorPngExport::capture(&workspace.session).is_err());
        assert!(render_full_size(workspace.doc()).is_err());
        assert_eq!(
            validate_size(CanvasSize::new(4096, 4096).unwrap()),
            Ok(64 * 1024 * 1024)
        );
    }
}
