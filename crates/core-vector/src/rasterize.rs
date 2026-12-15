//! CPU rendering of editable geometry into premultiplied RGBA tiles.
//! The renderer never replaces scene data, and an error never returns a partial tile.

use core_model::{TILE_SIZE, TileCoord};
use tiny_skia::{
    FillRule as SkiaFillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, PixmapPaint, Stroke,
    Transform,
};

use crate::{
    AffineTransform, Bounds, Color, FillRule, FlattenOptions, NodeKind, Point, StrokeCap,
    StrokeJoin, VectorDocument, VectorError, VectorNode, editing::path_for_node, flatten_path,
};

const MAX_TILE_POINTS: usize = 131_072;
// Keep geometry within a conservative working range for the backend's f32 scan converter.
const MAX_MAGNITUDE: f64 = 1_048_576.0;
const MAX_TILE_WORK: usize = 16_777_216;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RasterizeError {
    TileOutsideCanvas,
    InvalidPreviewSize,
    InvalidPreviewRegion,
    WorkLimit,
    CoordinateOutOfRange,
    Unsupported(&'static str),
    AllocationFailed,
    Scene(VectorError),
}

impl std::fmt::Display for RasterizeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidPreviewSize => f.write_str("preview edge must be within 1..=1024 pixels"),
            Self::InvalidPreviewRegion => {
                f.write_str("preview region must have positive size and stay within the document")
            }
            Self::TileOutsideCanvas => f.write_str("vector tile is outside the canvas"),
            Self::WorkLimit => f.write_str("vector tile rendering budget exhausted"),
            Self::CoordinateOutOfRange => {
                f.write_str("geometry exceeds the vector renderer's numeric range")
            }
            Self::Unsupported(feature) => {
                write!(f, "unsupported vector rendering feature: {feature}")
            }
            Self::AllocationFailed => f.write_str("could not allocate vector render tile"),
            Self::Scene(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for RasterizeError {}

impl From<VectorError> for RasterizeError {
    fn from(error: VectorError) -> Self {
        Self::Scene(error)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct RasterizedTile {
    pub width: u32,
    pub height: u32,
    /// Tightly packed, row-major premultiplied RGBA8.
    pub pixels: Vec<u8>,
}

type Result<T> = std::result::Result<T, RasterizeError>;

/// Draw a tile in canvas coordinates. Right/bottom edge tiles are cropped to the document.
/// Text, opaque SVG and dashed strokes return an explicit error rather than disappear.
pub fn rasterize_tile(document: &VectorDocument, tile: TileCoord) -> Result<RasterizedTile> {
    let (x, y) = tile.origin().ok_or(RasterizeError::TileOutsideCanvas)?;
    let canvas = document.canvas();
    if x >= canvas.width() || y >= canvas.height() {
        return Err(RasterizeError::TileOutsideCanvas);
    }
    let width = TILE_SIZE.min(canvas.width() - x);
    let height = TILE_SIZE.min(canvas.height() - y);
    let translation = AffineTransform::new(1.0, 0.0, 0.0, 1.0, -f64::from(x), -f64::from(y));
    render(document, width, height, translation)
}

/// Render the whole document at a bounded preview resolution without changing
/// the editable graph or allocating a full-size raster canvas.
pub fn rasterize_preview(document: &VectorDocument, max_edge: u32) -> Result<RasterizedTile> {
    if !(1..=1024).contains(&max_edge) {
        return Err(RasterizeError::InvalidPreviewSize);
    }
    let canvas = document.canvas();
    let scale = f64::from(max_edge) / f64::from(canvas.width().max(canvas.height()));
    let width = (f64::from(canvas.width()) * scale).round().max(1.0) as u32;
    let height = (f64::from(canvas.height()) * scale).round().max(1.0) as u32;
    render(
        document,
        width,
        height,
        AffineTransform::new(
            f64::from(width) / f64::from(canvas.width()),
            0.0,
            0.0,
            f64::from(height) / f64::from(canvas.height()),
            0.0,
            0.0,
        ),
    )
}

/// Render a bounded crop in canvas units directly from geometry, rather than
/// enlarging the full-canvas preview. The output stays within a 4 MiB RGBA buffer.
pub fn rasterize_region(
    document: &VectorDocument,
    region: Bounds,
    width: u32,
    height: u32,
) -> Result<RasterizedTile> {
    if !(1..=1024).contains(&width) || !(1..=1024).contains(&height) {
        return Err(RasterizeError::InvalidPreviewSize);
    }
    let canvas = document.canvas();
    if region.width() <= 0.0
        || region.height() <= 0.0
        || region.min().x < 0.0
        || region.min().y < 0.0
        || region.max().x > f64::from(canvas.width())
        || region.max().y > f64::from(canvas.height())
    {
        return Err(RasterizeError::InvalidPreviewRegion);
    }
    let x = f64::from(width) / region.width();
    let y = f64::from(height) / region.height();
    if !x.is_finite() || !y.is_finite() {
        return Err(RasterizeError::InvalidPreviewRegion);
    }
    render(
        document,
        width,
        height,
        AffineTransform::new(x, 0.0, 0.0, y, -region.min().x * x, -region.min().y * y),
    )
}

fn render(
    document: &VectorDocument,
    width: u32,
    height: u32,
    translation: AffineTransform,
) -> Result<RasterizedTile> {
    let mut target = Pixmap::new(width, height).ok_or(RasterizeError::AllocationFailed)?;
    let mut translucent_layer = None;
    let mut budget = Budget {
        points: MAX_TILE_POINTS,
        work: MAX_TILE_WORK,
    };
    for layer in document.layers() {
        let opacity = layer.opacity();
        if !layer.visible() || opacity == 0 || layer.nodes().is_empty() {
            continue;
        }
        if opacity == 255 {
            draw_nodes(layer.nodes(), translation, &mut target, &mut budget)?;
        } else {
            budget.charge(width as usize * height as usize)?;
            let scratch = if let Some(scratch) = &mut translucent_layer {
                scratch
            } else {
                translucent_layer
                    .insert(Pixmap::new(width, height).ok_or(RasterizeError::AllocationFailed)?)
            };
            scratch.fill(tiny_skia::Color::TRANSPARENT);
            draw_nodes(layer.nodes(), translation, scratch, &mut budget)?;
            let paint = PixmapPaint {
                opacity: f32::from(opacity) / 255.0,
                ..PixmapPaint::default()
            };
            target.draw_pixmap(0, 0, scratch.as_ref(), &paint, Transform::identity(), None);
        }
    }
    Ok(RasterizedTile {
        width,
        height,
        pixels: target.take(),
    })
}

struct Budget {
    points: usize,
    work: usize,
}

impl Budget {
    fn charge(&mut self, amount: usize) -> Result<()> {
        self.work = self
            .work
            .checked_sub(amount)
            .ok_or(RasterizeError::WorkLimit)?;
        Ok(())
    }
}

fn coordinate(value: f64) -> Result<f32> {
    if !value.is_finite() || value.abs() > MAX_MAGNITUDE {
        return Err(RasterizeError::CoordinateOutOfRange);
    }
    Ok(value as f32)
}

fn paint(color: Color) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(color.red, color.green, color.blue, color.alpha);
    paint
}

fn draw_nodes(
    nodes: &[VectorNode],
    parent: AffineTransform,
    target: &mut Pixmap,
    budget: &mut Budget,
) -> Result<()> {
    for node in nodes {
        budget.charge(1)?;
        let world = node.transform().then(parent);
        if !world.is_finite() {
            return Err(RasterizeError::CoordinateOutOfRange);
        }
        match node.kind() {
            NodeKind::Group { children } => draw_nodes(children, world, target, budget)?,
            NodeKind::Text(_) => return Err(RasterizeError::Unsupported("text")),
            NodeKind::OpaqueSvg(_) => return Err(RasterizeError::Unsupported("opaque SVG")),
            _ => draw_leaf(node, world, target, budget)?,
        }
    }
    Ok(())
}

fn draw_leaf(
    node: &VectorNode,
    world: AffineTransform,
    target: &mut Pixmap,
    budget: &mut Budget,
) -> Result<()> {
    let style = node.style();
    let fill = style
        .fill
        .filter(|color| color.alpha != 0 && !matches!(node.kind(), NodeKind::Line(_)));
    let stroke = style
        .stroke
        .as_ref()
        .filter(|stroke| stroke.color.alpha != 0);
    if fill.is_none() && stroke.is_none() {
        return Ok(());
    }
    if stroke.is_some_and(|stroke| !stroke.dash_array.is_empty()) {
        return Err(RasterizeError::Unsupported("dashed stroke"));
    }
    let owned;
    let geometry = match node.kind() {
        NodeKind::Path(geometry) => geometry,
        NodeKind::Polygon { points } | NodeKind::Polyline { points }
            if points.len() > budget.points =>
        {
            return Err(RasterizeError::WorkLimit);
        }
        _ => {
            owned = path_for_node(node)?;
            let Some(geometry) = &owned else {
                return Ok(());
            };
            geometry
        }
    };
    budget.charge(geometry.commands.len())?;
    if geometry.commands.len() > budget.points {
        return Err(RasterizeError::WorkLimit);
    }
    // Use a conservative upper bound on the affine scale to honor device-space
    // flatness for zoomed, sheared and rotated paths while stroking in local space.
    let scale = (world.a.abs() + world.b.abs() + world.c.abs() + world.d.abs()).max(1.0);
    let subpaths = match flatten_path(geometry, FlattenOptions::new(0.25 / scale, budget.points)) {
        Err(VectorError::TooManyFlattenedSegments) => return Err(RasterizeError::WorkLimit),
        result => result?,
    };
    let mut builder = PathBuilder::new();
    for subpath in subpaths {
        let count = subpath.points.len();
        budget.points = budget
            .points
            .checked_sub(count)
            .ok_or(RasterizeError::WorkLimit)?;
        if count < 2 {
            continue;
        }
        for (index, point) in subpath.points.into_iter().enumerate() {
            let mapped = world.transform_point(point);
            coordinate(mapped.x)?;
            coordinate(mapped.y)?;
            let (x, y) = (coordinate(point.x)?, coordinate(point.y)?);
            if index == 0 {
                builder.move_to(x, y);
            } else if !subpath.closed || index + 1 < count {
                builder.line_to(x, y);
            }
        }
        if subpath.closed {
            builder.close();
        }
    }
    let Some(path) = builder.finish() else {
        return Ok(());
    };
    let xform = Transform::from_row(
        coordinate(world.a)?,
        coordinate(world.b)?,
        coordinate(world.c)?,
        coordinate(world.d)?,
        coordinate(world.e)?,
        coordinate(world.f)?,
    );
    // Reject extreme stroke inflation and skip work for shapes outside this tile.
    // Bound using the affine image of the local path AABB plus the outer miter radius.
    let margin = stroke.map_or(0.0, |s| s.width * s.miter_limit.max(2.0) * scale);
    coordinate(margin)?;
    let bounds = path.bounds();
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for x in [bounds.left(), bounds.right()] {
        for y in [bounds.top(), bounds.bottom()] {
            let p = world.transform_point(Point::new(f64::from(x), f64::from(y)));
            min_x = min_x.min(p.x);
            min_y = min_y.min(p.y);
            max_x = max_x.max(p.x);
            max_y = max_y.max(p.y);
        }
    }
    for value in [
        min_x - margin,
        min_y - margin,
        max_x + margin,
        max_y + margin,
    ] {
        coordinate(value)?;
    }
    let w = ((max_x + margin + 1.0).ceil().min(f64::from(target.width()))
        - (min_x - margin - 1.0).floor().max(0.0))
    .max(0.0) as usize;
    let h = ((max_y + margin + 1.0)
        .ceil()
        .min(f64::from(target.height()))
        - (min_y - margin - 1.0).floor().max(0.0))
    .max(0.0) as usize;
    if w == 0 || h == 0 {
        return Ok(());
    }
    budget.charge(w * h)?;
    if let Some(color) = fill {
        let rule = match style.fill_rule {
            FillRule::NonZero => SkiaFillRule::Winding,
            FillRule::EvenOdd => SkiaFillRule::EvenOdd,
        };
        target.fill_path(&path, &paint(color), rule, xform, None);
    }
    if let Some(s) = stroke {
        budget.charge(w * h)?;
        let stroke = Stroke {
            width: coordinate(s.width)?,
            miter_limit: coordinate(s.miter_limit)?,
            line_cap: match s.cap {
                StrokeCap::Butt => LineCap::Butt,
                StrokeCap::Round => LineCap::Round,
                StrokeCap::Square => LineCap::Square,
            },
            line_join: match s.join {
                StrokeJoin::Miter => LineJoin::Miter,
                StrokeJoin::Round => LineJoin::Round,
                StrokeJoin::Bevel => LineJoin::Bevel,
            },
            dash: None,
        };
        target.stroke_path(&path, &paint(s.color), &stroke, xform, None);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NodeStyle, RectGeometry};
    use core_model::CanvasSize;

    fn document(width: u32, height: u32) -> VectorDocument {
        VectorDocument::new("Vector test", CanvasSize::new(width, height).unwrap()).unwrap()
    }

    fn rectangle(document: &mut VectorDocument, x: f64, color: Color) -> VectorNode {
        VectorNode::new(
            document.allocate_node_id().unwrap(),
            NodeKind::Rect(RectGeometry {
                x,
                y: 2.0,
                width: 12.0,
                height: 7.0,
                radius_x: 0.0,
                radius_y: 0.0,
            }),
        )
        .with_style(NodeStyle {
            fill: Some(color),
            ..NodeStyle::default()
        })
        .unwrap()
    }

    fn pixel(tile: &RasterizedTile, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * tile.width + x) * 4) as usize;
        tile.pixels[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn zoom_crop_renders_the_correct_document_region() {
        let mut scene = document(64, 32);
        let node = rectangle(&mut scene, 20.0, Color::rgba(216, 20, 80, 255));
        scene.add_node(scene.layers()[0].id(), 0, node).unwrap();
        let bounds = Bounds::new(24.0, 0.0, 40.0, 16.0).unwrap();
        let detail = rasterize_region(&scene, bounds, 160, 160).unwrap();
        assert_eq!(pixel(&detail, 20, 40), [216, 20, 80, 255]);
        assert_eq!(pixel(&detail, 120, 40), [0; 4]);
        assert_eq!(
            rasterize_region(&scene, bounds, 1025, 128),
            Err(RasterizeError::InvalidPreviewSize)
        );
        let outside = Bounds::new(60.0, 0.0, 70.0, 16.0).unwrap();
        assert_eq!(
            rasterize_region(&scene, outside, 100, 100),
            Err(RasterizeError::InvalidPreviewRegion)
        );
    }

    #[test]
    fn tile_boundary_and_cropped_edge_match_golden_rows() {
        let mut scene = document(TILE_SIZE + 7, 13);
        let node = rectangle(
            &mut scene,
            f64::from(TILE_SIZE) - 6.0,
            Color::rgba(255, 0, 0, 128),
        );
        let id = node.id();
        let layer = scene.layers()[0].id();
        scene.add_node(layer, 0, node).unwrap();
        let left = rasterize_tile(&scene, TileCoord::new(0, 0)).unwrap();
        let right = rasterize_tile(&scene, TileCoord::new(1, 0)).unwrap();
        assert_eq!((left.width, left.height), (TILE_SIZE, 13));
        assert_eq!((right.width, right.height), (7, 13));
        let row: Vec<_> = (TILE_SIZE - 7..TILE_SIZE)
            .map(|x| pixel(&left, x, 3))
            .chain((0..7).map(|x| pixel(&right, x, 3)))
            .collect();
        let mut golden = vec![[0; 4]];
        golden.extend([[128, 0, 0, 128]; 12]);
        golden.push([0; 4]);
        assert_eq!(row, golden);
        assert_eq!(scene.layers()[0].nodes()[0].id(), id);
        assert_eq!(
            rasterize_tile(&scene, TileCoord::new(u32::MAX, 0)),
            Err(RasterizeError::TileOutsideCanvas)
        );
    }

    #[test]
    fn nested_transform_and_layer_opacity_apply_to_the_composited_group() {
        let mut scene = document(32, 32);
        let layer = scene.layers()[0].id();
        let bottom = rectangle(&mut scene, 0.0, Color::rgba(255, 0, 0, 255));
        let top = rectangle(&mut scene, 5.0, Color::rgba(0, 0, 255, 255));
        let group = VectorNode::new(
            scene.allocate_node_id().unwrap(),
            NodeKind::Group {
                children: vec![bottom, top],
            },
        )
        .with_transform(AffineTransform::new(1.0, 0.0, 0.0, 1.0, 4.0, 8.0))
        .unwrap();
        scene.add_node(layer, 0, group).unwrap();
        scene.set_layer_opacity(layer, 128).unwrap();
        let tile = rasterize_tile(&scene, TileCoord::new(0, 0)).unwrap();
        assert_eq!(pixel(&tile, 5, 11), [128, 0, 0, 128]);
        assert_eq!(pixel(&tile, 12, 11), [0, 0, 128, 128]);
        assert_eq!(pixel(&tile, 2, 11), [0; 4]);
        scene.set_layer_visible(layer, false).unwrap();
        let tile = rasterize_tile(&scene, TileCoord::new(0, 0)).unwrap();
        assert!(tile.pixels.iter().all(|&channel| channel == 0));
    }

    #[test]
    fn unsupported_text_is_not_silently_lost() {
        let mut scene = document(20, 20);
        let layer = scene.layers()[0].id();
        let node = VectorNode::new(
            scene.allocate_node_id().unwrap(),
            NodeKind::Text(crate::TextGeometry {
                position: Point::new(2.0, 3.0),
                content: "DZP".to_owned(),
                font_family: "sans-serif".to_owned(),
                font_size: 5.0,
            }),
        );
        scene.add_node(layer, 0, node).unwrap();
        assert_eq!(
            rasterize_tile(&scene, TileCoord::new(0, 0)),
            Err(RasterizeError::Unsupported("text"))
        );
    }

    #[test]
    fn out_of_range_transform_is_rejected_without_a_partial_tile() {
        let mut scene = document(20, 20);
        let layer = scene.layers()[0].id();
        let node = rectangle(&mut scene, 0.0, Color::BLACK)
            .with_transform(AffineTransform::new(1.0, 0.0, 0.0, 1.0, 1e30, 0.0))
            .unwrap();
        scene.add_node(layer, 0, node).unwrap();
        assert_eq!(
            rasterize_tile(&scene, TileCoord::new(0, 0)),
            Err(RasterizeError::CoordinateOutOfRange)
        );
    }
}
