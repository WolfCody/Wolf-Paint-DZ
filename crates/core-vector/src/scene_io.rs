//! Versioned, bounded persistence for the editable scene payload. This module does
//! not accept paths, execute SVG, or read/write files. A project container can
//! write the complete returned payload atomically and validate a candidate first.

use crate::*;

pub const SCENE_MAGIC: &[u8; 8] = b"DZPVEC01";
const HEADER: usize = 16;
pub const MAX_SCENE_BYTES: usize = 16 * 1024 * 1024;
const MAX_DECODE_ALLOCATION: usize = 64 * 1024 * 1024;
const MAX_NAME_BYTES: usize = MAX_VECTOR_NAME_CHARS * 4;
const MIN_NODE_BYTES: usize = 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SceneIoError {
    InvalidFormat(&'static str),
    ChecksumMismatch,
    LimitExceeded,
    InvalidCanvas,
    InvalidScene(VectorError),
}

impl fmt::Display for SceneIoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFormat(reason) => write!(f, "invalid vector scene: {reason}"),
            Self::ChecksumMismatch => f.write_str("vector scene checksum does not match"),
            Self::LimitExceeded => f.write_str("vector scene exceeds the persistence budget"),
            Self::InvalidCanvas => f.write_str("invalid vector canvas dimensions"),
            Self::InvalidScene(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for SceneIoError {}

impl From<VectorError> for SceneIoError {
    fn from(error: VectorError) -> Self {
        Self::InvalidScene(error)
    }
}

type IoResult<T> = std::result::Result<T, SceneIoError>;

/// Encode the scene graph, not derived raster pixels. Includes stable ID allocation
/// cursors so deleting an object and reopening a project does not recycle its ID.
pub fn encode_scene(document: &VectorDocument) -> IoResult<Vec<u8>> {
    let mut writer = Writer(Vec::new(), MAX_DECODE_ALLOCATION);
    writer.bytes(SCENE_MAGIC)?;
    writer.bytes(&[0; HEADER - SCENE_MAGIC.len()])?;
    writer.u32(document.canvas.width())?;
    writer.u32(document.canvas.height())?;
    writer.string(&document.name)?;
    writer.u64(document.next_layer_id)?;
    writer.u64(document.next_node_id)?;
    writer.count(document.layers.len())?;
    for layer in &document.layers {
        writer.charge::<VectorLayer>(1)?;
        writer.u64(layer.id.get())?;
        writer.string(&layer.name)?;
        writer.byte(u8::from(layer.visible))?;
        writer.byte(u8::from(layer.locked))?;
        writer.byte(layer.opacity)?;
        writer.count(layer.nodes.len())?;
        for node in &layer.nodes {
            writer.node(node)?;
        }
    }
    let len = u32::try_from(writer.0.len() - HEADER).map_err(|_| SceneIoError::LimitExceeded)?;
    let crc = crc32fast::hash(&writer.0[HEADER..]);
    writer.0[8..12].copy_from_slice(&len.to_le_bytes());
    writer.0[12..16].copy_from_slice(&crc.to_le_bytes());
    Ok(writer.0)
}

/// Decode into a new document. The caller's current project is unaffected by errors.
pub fn decode_scene(bytes: &[u8]) -> IoResult<VectorDocument> {
    if bytes.len() > MAX_SCENE_BYTES {
        return Err(SceneIoError::LimitExceeded);
    }
    let mut reader = Reader {
        bytes,
        budget: MAX_DECODE_ALLOCATION,
        nodes: 0,
    };
    if reader.take(8)? != SCENE_MAGIC {
        return Err(SceneIoError::InvalidFormat("magic/version"));
    }
    let payload_len = reader.u32()? as usize;
    let crc = reader.u32()?;
    if reader.bytes.len() != payload_len {
        return Err(SceneIoError::InvalidFormat("payload length"));
    }
    if crc32fast::hash(reader.bytes) != crc {
        return Err(SceneIoError::ChecksumMismatch);
    }
    let canvas =
        CanvasSize::new(reader.u32()?, reader.u32()?).map_err(|_| SceneIoError::InvalidCanvas)?;
    let name = reader.name()?;
    let next_layer_id = reader.u64()?;
    let next_node_id = reader.u64()?;
    let count = reader.count(MAX_VECTOR_LAYERS, 19)?;
    if count == 0 {
        return Err(VectorError::LastLayer.into());
    }
    let mut layers = reader.reserve::<VectorLayer>(count)?;
    let mut layer_ids = HashSet::new();
    let mut node_ids = HashSet::new();
    let mut node_count = 0;
    let mut max_layer_id = 0;
    for _ in 0..count {
        let raw_id = reader.u64()?;
        let id = VectorLayerId::from_raw(raw_id).ok_or(VectorError::InvalidLayerId)?;
        layer_ids
            .try_reserve(1)
            .map_err(|_| VectorError::AllocationFailed)?;
        if !layer_ids.insert(id) {
            return Err(VectorError::DuplicateLayerId.into());
        }
        max_layer_id = max_layer_id.max(raw_id);
        let name = reader.name()?;
        let visible = reader.flag()?;
        let locked = reader.flag()?;
        let opacity = reader.byte()?;
        let nodes = reader.nodes(1)?;
        for root in &nodes {
            collect_subtree_ids(root, 1, &mut node_ids, &mut node_count)?;
        }
        layers.push(VectorLayer {
            id,
            name,
            visible,
            locked,
            opacity,
            nodes,
        });
    }
    if !reader.bytes.is_empty() {
        return Err(SceneIoError::InvalidFormat("trailing data"));
    }
    let max_node_id = node_ids.iter().map(|id| id.get()).max().unwrap_or(0);
    if next_node_id <= max_node_id || next_layer_id <= max_layer_id {
        return Err(SceneIoError::InvalidFormat("invalid ID allocation cursor"));
    }
    Ok(VectorDocument {
        name,
        canvas,
        layers,
        node_ids,
        node_count,
        next_layer_id,
        next_node_id,
    })
}

struct Writer(Vec<u8>, usize);

macro_rules! number {
    ($name:ident, $ty:ty) => {
        impl Writer {
            fn $name(&mut self, value: $ty) -> IoResult<()> {
                self.bytes(&value.to_le_bytes())
            }
        }
        impl Reader<'_> {
            fn $name(&mut self) -> IoResult<$ty> {
                let sample = self.take(std::mem::size_of::<$ty>())?;
                let array = sample
                    .try_into()
                    .map_err(|_| SceneIoError::InvalidFormat("short number"))?;
                Ok(<$ty>::from_le_bytes(array))
            }
        }
    };
}

number!(u32, u32);
number!(u64, u64);
number!(f64, f64);

impl Writer {
    fn charge<T>(&mut self, count: usize) -> IoResult<()> {
        let cost = std::mem::size_of::<T>()
            .checked_mul(count)
            .ok_or(SceneIoError::LimitExceeded)?;
        self.1 = self
            .1
            .checked_sub(cost)
            .ok_or(SceneIoError::LimitExceeded)?;
        Ok(())
    }

    fn bytes(&mut self, values: &[u8]) -> IoResult<()> {
        if values.len() > MAX_SCENE_BYTES.saturating_sub(self.0.len()) {
            return Err(SceneIoError::LimitExceeded);
        }
        self.0
            .try_reserve(values.len())
            .map_err(|_| VectorError::AllocationFailed)?;
        self.0.extend_from_slice(values);
        Ok(())
    }

    fn byte(&mut self, value: u8) -> IoResult<()> {
        self.bytes(&[value])
    }

    fn count(&mut self, count: usize) -> IoResult<()> {
        self.u32(u32::try_from(count).map_err(|_| SceneIoError::LimitExceeded)?)
    }

    fn string(&mut self, value: &str) -> IoResult<()> {
        self.charge::<u8>(value.len())?;
        self.count(value.len())?;
        self.bytes(value.as_bytes())
    }

    fn floats(&mut self, values: &[f64]) -> IoResult<()> {
        for value in values {
            self.f64(*value)?;
        }
        Ok(())
    }

    fn point(&mut self, point: Point) -> IoResult<()> {
        self.floats(&[point.x, point.y])
    }

    fn color(&mut self, color: Color) -> IoResult<()> {
        self.bytes(&[color.red, color.green, color.blue, color.alpha])
    }

    fn style(&mut self, style: &NodeStyle) -> IoResult<()> {
        self.byte(match style.fill_rule {
            FillRule::NonZero => 0,
            FillRule::EvenOdd => 1,
        })?;
        self.byte(u8::from(style.fill.is_some()))?;
        if let Some(color) = style.fill {
            self.color(color)?;
        }
        self.byte(u8::from(style.stroke.is_some()))?;
        if let Some(stroke) = &style.stroke {
            self.color(stroke.color)?;
            self.floats(&[stroke.width, stroke.miter_limit])?;
            self.byte(match stroke.cap {
                StrokeCap::Butt => 0,
                StrokeCap::Round => 1,
                StrokeCap::Square => 2,
            })?;
            self.byte(match stroke.join {
                StrokeJoin::Miter => 0,
                StrokeJoin::Round => 1,
                StrokeJoin::Bevel => 2,
            })?;
            self.charge::<f64>(stroke.dash_array.len())?;
            self.count(stroke.dash_array.len())?;
            self.floats(&stroke.dash_array)?;
        }
        Ok(())
    }

    fn command(&mut self, command: &PathCommand) -> IoResult<()> {
        match *command {
            PathCommand::MoveTo(point) => {
                self.byte(0)?;
                self.point(point)
            }
            PathCommand::LineTo(point) => {
                self.byte(1)?;
                self.point(point)
            }
            PathCommand::QuadTo { control, to } => {
                self.byte(2)?;
                self.point(control)?;
                self.point(to)
            }
            PathCommand::CubicTo {
                control1,
                control2,
                to,
            } => {
                self.byte(3)?;
                self.point(control1)?;
                self.point(control2)?;
                self.point(to)
            }
            PathCommand::ArcTo {
                radius_x,
                radius_y,
                rotation_degrees,
                large_arc,
                sweep,
                to,
            } => {
                self.byte(4)?;
                self.floats(&[radius_x, radius_y, rotation_degrees])?;
                self.bytes(&[u8::from(large_arc), u8::from(sweep)])?;
                self.point(to)
            }
            PathCommand::Close => self.byte(5),
        }
    }

    fn node(&mut self, node: &VectorNode) -> IoResult<()> {
        self.charge::<VectorNode>(1)?;
        self.u64(node.id.get())?;
        let AffineTransform { a, b, c, d, e, f } = node.transform;
        self.floats(&[a, b, c, d, e, f])?;
        self.style(&node.style)?;
        match &node.kind {
            NodeKind::Group { children } => {
                self.byte(0)?;
                self.count(children.len())?;
                for child in children {
                    self.node(child)?;
                }
                Ok(())
            }
            NodeKind::Path(path) => {
                self.byte(1)?;
                self.charge::<PathCommand>(path.commands.len())?;
                self.count(path.commands.len())?;
                for command in &path.commands {
                    self.command(command)?;
                }
                Ok(())
            }
            NodeKind::Rect(r) => {
                self.byte(2)?;
                self.floats(&[r.x, r.y, r.width, r.height, r.radius_x, r.radius_y])
            }
            NodeKind::Circle(c) => {
                self.byte(3)?;
                self.point(c.center)?;
                self.f64(c.radius)
            }
            NodeKind::Ellipse(e) => {
                self.byte(4)?;
                self.point(e.center)?;
                self.floats(&[e.radius_x, e.radius_y])
            }
            NodeKind::Line(l) => {
                self.byte(5)?;
                self.point(l.start)?;
                self.point(l.end)
            }
            NodeKind::Polyline { points } | NodeKind::Polygon { points } => {
                self.byte(if matches!(node.kind, NodeKind::Polyline { .. }) {
                    6
                } else {
                    7
                })?;
                self.charge::<Point>(points.len())?;
                self.count(points.len())?;
                for point in points {
                    self.point(*point)?;
                }
                Ok(())
            }
            NodeKind::Text(t) => {
                self.byte(8)?;
                self.point(t.position)?;
                self.string(&t.content)?;
                self.string(&t.font_family)?;
                self.f64(t.font_size)
            }
            NodeKind::OpaqueSvg(o) => {
                self.byte(9)?;
                self.string(&o.qualified_name)?;
                self.string(&o.source_xml)
            }
        }
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    budget: usize,
    nodes: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> IoResult<&'a [u8]> {
        let (head, tail) = self
            .bytes
            .split_at_checked(count)
            .ok_or(SceneIoError::InvalidFormat("truncated payload"))?;
        self.bytes = tail;
        Ok(head)
    }

    fn byte(&mut self) -> IoResult<u8> {
        Ok(self.take(1)?[0])
    }

    fn flag(&mut self) -> IoResult<bool> {
        match self.byte()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(SceneIoError::InvalidFormat("invalid boolean")),
        }
    }

    fn count(&mut self, maximum: usize, minimum_size: usize) -> IoResult<usize> {
        let count = self.u32()? as usize;
        if count > maximum {
            return Err(SceneIoError::LimitExceeded);
        }
        if count > self.bytes.len() / minimum_size {
            return Err(SceneIoError::InvalidFormat("invalid collection length"));
        }
        Ok(count)
    }

    fn charge(&mut self, cost: usize) -> IoResult<()> {
        self.budget = self
            .budget
            .checked_sub(cost)
            .ok_or(SceneIoError::LimitExceeded)?;
        Ok(())
    }

    fn reserve<T>(&mut self, count: usize) -> IoResult<Vec<T>> {
        self.charge(
            std::mem::size_of::<T>()
                .checked_mul(count)
                .ok_or(SceneIoError::LimitExceeded)?,
        )?;
        let mut values = Vec::new();
        values
            .try_reserve_exact(count)
            .map_err(|_| VectorError::AllocationFailed)?;
        Ok(values)
    }

    fn string(&mut self, maximum: usize) -> IoResult<String> {
        let count = self.count(maximum, 1)?;
        self.charge(count)?;
        let decoded = std::str::from_utf8(self.take(count)?)
            .map_err(|_| SceneIoError::InvalidFormat("invalid UTF-8"))?;
        let mut output = String::new();
        output
            .try_reserve_exact(count)
            .map_err(|_| VectorError::AllocationFailed)?;
        output.push_str(decoded);
        Ok(output)
    }

    fn name(&mut self) -> IoResult<String> {
        let name = self.string(MAX_NAME_BYTES)?;
        validate_name(&name)?;
        if name.trim() != name {
            return Err(SceneIoError::InvalidFormat("noncanonical name"));
        }
        Ok(name)
    }

    fn point(&mut self) -> IoResult<Point> {
        Ok(Point::new(self.f64()?, self.f64()?))
    }

    fn color(&mut self) -> IoResult<Color> {
        let color = self.take(4)?;
        Ok(Color::rgba(color[0], color[1], color[2], color[3]))
    }

    fn style(&mut self) -> IoResult<NodeStyle> {
        let fill_rule = match self.byte()? {
            0 => FillRule::NonZero,
            1 => FillRule::EvenOdd,
            _ => return Err(SceneIoError::InvalidFormat("fill rule")),
        };
        let fill = if self.flag()? {
            Some(self.color()?)
        } else {
            None
        };
        let stroke = if self.flag()? {
            let color = self.color()?;
            let width = self.f64()?;
            let miter_limit = self.f64()?;
            let cap = match self.byte()? {
                0 => StrokeCap::Butt,
                1 => StrokeCap::Round,
                2 => StrokeCap::Square,
                _ => return Err(SceneIoError::InvalidFormat("stroke cap")),
            };
            let join = match self.byte()? {
                0 => StrokeJoin::Miter,
                1 => StrokeJoin::Round,
                2 => StrokeJoin::Bevel,
                _ => return Err(SceneIoError::InvalidFormat("stroke join")),
            };
            let count = self.count(MAX_STROKE_DASH_SEGMENTS, 8)?;
            let mut dash_array = self.reserve(count)?;
            for _ in 0..count {
                dash_array.push(self.f64()?);
            }
            Some(StrokeStyle {
                color,
                width,
                cap,
                join,
                miter_limit,
                dash_array,
            })
        } else {
            None
        };
        Ok(NodeStyle {
            fill,
            stroke,
            fill_rule,
        })
    }

    fn command(&mut self) -> IoResult<PathCommand> {
        Ok(match self.byte()? {
            0 => PathCommand::MoveTo(self.point()?),
            1 => PathCommand::LineTo(self.point()?),
            2 => PathCommand::QuadTo {
                control: self.point()?,
                to: self.point()?,
            },
            3 => PathCommand::CubicTo {
                control1: self.point()?,
                control2: self.point()?,
                to: self.point()?,
            },
            4 => PathCommand::ArcTo {
                radius_x: self.f64()?,
                radius_y: self.f64()?,
                rotation_degrees: self.f64()?,
                large_arc: self.flag()?,
                sweep: self.flag()?,
                to: self.point()?,
            },
            5 => PathCommand::Close,
            _ => return Err(SceneIoError::InvalidFormat("path command")),
        })
    }

    fn nodes(&mut self, depth: usize) -> IoResult<Vec<VectorNode>> {
        let count = self.count(MAX_VECTOR_NODES - self.nodes, MIN_NODE_BYTES)?;
        if count != 0 && depth > MAX_GROUP_DEPTH {
            return Err(VectorError::TreeTooDeep.into());
        }
        self.nodes += count;
        let mut nodes = self.reserve(count)?;
        for _ in 0..count {
            nodes.push(self.node(depth)?);
        }
        Ok(nodes)
    }

    fn node(&mut self, depth: usize) -> IoResult<VectorNode> {
        let id = NodeId::from_raw(self.u64()?).ok_or(VectorError::InvalidNodeId)?;
        let transform = AffineTransform::new(
            self.f64()?,
            self.f64()?,
            self.f64()?,
            self.f64()?,
            self.f64()?,
            self.f64()?,
        );
        let style = self.style()?;
        let tag = self.byte()?;
        let kind = match tag {
            0 => NodeKind::Group {
                children: self.nodes(depth + 1)?,
            },
            1 => {
                let count = self.count(MAX_PATH_COMMANDS, 1)?;
                let mut commands = self.reserve(count)?;
                for _ in 0..count {
                    commands.push(self.command()?);
                }
                NodeKind::Path(PathGeometry { commands })
            }
            2 => NodeKind::Rect(RectGeometry {
                x: self.f64()?,
                y: self.f64()?,
                width: self.f64()?,
                height: self.f64()?,
                radius_x: self.f64()?,
                radius_y: self.f64()?,
            }),
            3 => NodeKind::Circle(CircleGeometry {
                center: self.point()?,
                radius: self.f64()?,
            }),
            4 => NodeKind::Ellipse(EllipseGeometry {
                center: self.point()?,
                radius_x: self.f64()?,
                radius_y: self.f64()?,
            }),
            5 => NodeKind::Line(LineGeometry {
                start: self.point()?,
                end: self.point()?,
            }),
            6 | 7 => {
                let count = self.count(MAX_VECTOR_POINTS, 16)?;
                let mut points = self.reserve(count)?;
                for _ in 0..count {
                    points.push(self.point()?);
                }
                if tag == 6 {
                    NodeKind::Polyline { points }
                } else {
                    NodeKind::Polygon { points }
                }
            }
            8 => NodeKind::Text(TextGeometry {
                position: self.point()?,
                content: self.string(MAX_TEXT_BYTES)?,
                font_family: self.string(MAX_FONT_FAMILY_BYTES)?,
                font_size: self.f64()?,
            }),
            9 => NodeKind::OpaqueSvg(OpaqueSvgElement {
                qualified_name: self.string(MAX_OPAQUE_SVG_NAME_BYTES)?,
                source_xml: self.string(MAX_OPAQUE_SVG_BYTES)?,
            }),
            _ => return Err(SceneIoError::InvalidFormat("node kind")),
        };
        Ok(VectorNode {
            id,
            transform,
            style,
            kind,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> VectorDocument {
        let mut scene =
            VectorDocument::new("Карандаш 🐺", CanvasSize::new(512, 900).unwrap()).unwrap();
        let root = scene.layers()[0].id();
        let deleted_layer = scene.add_layer("Deleted").unwrap();
        scene.remove_layer(deleted_layer).unwrap();
        let top = scene.add_layer("Верх").unwrap();
        let point = Point::new(4.0, 5.0);
        let other = Point::new(8.0, 9.0);
        let path = PathGeometry {
            commands: vec![
                PathCommand::MoveTo(point),
                PathCommand::LineTo(other),
                PathCommand::QuadTo {
                    control: point,
                    to: other,
                },
                PathCommand::CubicTo {
                    control1: other,
                    control2: point,
                    to: other,
                },
                PathCommand::ArcTo {
                    radius_x: 2.0,
                    radius_y: 3.0,
                    rotation_degrees: 45.0,
                    large_arc: false,
                    sweep: true,
                    to: point,
                },
                PathCommand::Close,
            ],
        };
        let kinds = [
            NodeKind::Path(path),
            NodeKind::Rect(RectGeometry {
                x: 1.0,
                y: 2.0,
                width: 3.0,
                height: 4.0,
                radius_x: 0.5,
                radius_y: 1.0,
            }),
            NodeKind::Circle(CircleGeometry {
                center: point,
                radius: 5.0,
            }),
            NodeKind::Ellipse(EllipseGeometry {
                center: other,
                radius_x: 2.0,
                radius_y: 3.0,
            }),
            NodeKind::Line(LineGeometry {
                start: point,
                end: other,
            }),
            NodeKind::Polyline {
                points: vec![point, other],
            },
            NodeKind::Polygon {
                points: vec![point, other, Point::new(0.0, 3.0)],
            },
            NodeKind::Text(TextGeometry {
                position: point,
                content: "Текст".into(),
                font_family: "sans-serif".into(),
                font_size: 9.0,
            }),
            NodeKind::OpaqueSvg(OpaqueSvgElement {
                qualified_name: "dz:unknown".into(),
                source_xml: "<dz:unknown />".into(),
            }),
        ];
        let mut children = Vec::new();
        for kind in kinds {
            let node = VectorNode::new(scene.allocate_node_id().unwrap(), kind)
                .with_style(NodeStyle {
                    fill: Some(Color::rgba(1, 2, 3, 4)),
                    stroke: Some(StrokeStyle {
                        color: Color::BLACK,
                        width: 1.5,
                        cap: StrokeCap::Square,
                        join: StrokeJoin::Bevel,
                        miter_limit: 3.0,
                        dash_array: vec![2.0, 3.0],
                    }),
                    fill_rule: FillRule::EvenOdd,
                })
                .unwrap();
            children.push(node);
        }
        let group = VectorNode::new(
            scene.allocate_node_id().unwrap(),
            NodeKind::Group { children },
        )
        .with_transform(AffineTransform::new(2.0, 0.0, 1.0, 2.0, 4.0, -8.0))
        .unwrap();
        scene.add_node(root, 0, group).unwrap();
        scene.allocate_node_id().unwrap(); // Reserve an ID that is not in the saved live tree.
        scene.set_layer_visible(top, false).unwrap();
        scene.set_layer_locked(root, true).unwrap();
        scene.set_layer_opacity(root, 127).unwrap();
        scene
    }

    fn fix_crc(bytes: &mut [u8]) {
        let crc = crc32fast::hash(&bytes[HEADER..]).to_le_bytes();
        bytes[12..16].copy_from_slice(&crc);
    }

    #[test]
    fn round_trip_keeps_every_node_kind_style_id_and_layer_property() {
        let scene = sample();
        let bytes = encode_scene(&scene).unwrap();
        let mut loaded = decode_scene(&bytes).unwrap();
        assert_eq!(encode_scene(&loaded).unwrap(), bytes);
        assert_eq!(loaded.layers(), scene.layers());
        assert_eq!(loaded.canvas(), scene.canvas());
        assert_eq!(loaded.name(), scene.name());
        assert_eq!(loaded.node_count(), 10);
        assert_eq!(loaded.allocate_node_id().unwrap().get(), scene.next_node_id);
        assert_eq!(loaded.add_layer("Next").unwrap().get(), scene.next_layer_id);
        let root = loaded.layers()[0].id();
        loaded.set_layer_locked(root, false).unwrap();
        let node_id = loaded.layers()[0].nodes()[0].id();
        assert!(loaded.remove_node(root, node_id).is_ok());
        assert_eq!(loaded.node_count(), 0);
    }

    #[test]
    fn rejects_checksum_damage_trailing_bytes_and_every_truncated_prefix() {
        let bytes = encode_scene(&sample()).unwrap();
        assert!((0..bytes.len()).all(|end| decode_scene(&bytes[..end]).is_err()));
        let mut dirty = bytes.clone();
        dirty[HEADER] ^= 0x80;
        assert!(matches!(
            decode_scene(&dirty),
            Err(SceneIoError::ChecksumMismatch)
        ));
        dirty.push(0);
        assert!(matches!(
            decode_scene(&dirty),
            Err(SceneIoError::InvalidFormat("payload length"))
        ));
    }

    #[test]
    fn revalidates_bad_allocations_dimensions_and_ids_after_a_valid_checksum() {
        let scene = sample();
        let bytes = encode_scene(&scene).unwrap();
        let cursor = HEADER + 8 + 4 + scene.name.len();
        let layer_count = cursor + 16;
        let mut forged = bytes.clone();
        forged[layer_count..layer_count + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        fix_crc(&mut forged);
        assert!(matches!(
            decode_scene(&forged),
            Err(SceneIoError::LimitExceeded)
        ));
        let mut forged = bytes.clone();
        forged[cursor + 8..cursor + 16].fill(0);
        fix_crc(&mut forged);
        assert!(matches!(
            decode_scene(&forged),
            Err(SceneIoError::InvalidFormat("invalid ID allocation cursor"))
        ));
        let mut forged = bytes.clone();
        forged[HEADER..HEADER + 4].fill(0);
        fix_crc(&mut forged);
        assert!(matches!(
            decode_scene(&forged),
            Err(SceneIoError::InvalidCanvas)
        ));
        let mut forged = bytes;
        let first_layer = layer_count + 4;
        forged[first_layer..first_layer + 8].fill(0);
        fix_crc(&mut forged);
        assert!(matches!(
            decode_scene(&forged),
            Err(SceneIoError::InvalidScene(VectorError::InvalidLayerId))
        ));
    }

    #[test]
    fn rejects_duplicate_nodes_before_publishing_a_document() {
        let mut scene = sample();
        let NodeKind::Group { children } = &mut scene.layers[0].nodes[0].kind else {
            panic!("sample group")
        };
        children[1].id = children[0].id;
        let bytes = encode_scene(&scene).unwrap();
        assert!(matches!(
            decode_scene(&bytes),
            Err(SceneIoError::InvalidScene(VectorError::DuplicateNodeId))
        ));
    }

    #[test]
    fn decoder_rejects_overdeep_groups_even_with_valid_header() {
        let mut scene = VectorDocument::new("Deep", CanvasSize::new(1, 1).unwrap()).unwrap();
        let mut child = VectorNode::new(
            scene.allocate_node_id().unwrap(),
            NodeKind::Group {
                children: Vec::new(),
            },
        );
        for _ in 0..MAX_GROUP_DEPTH {
            child = VectorNode::new(
                scene.allocate_node_id().unwrap(),
                NodeKind::Group {
                    children: vec![child],
                },
            );
        }
        // Forge a file from a graph the public mutation API would not permit.
        scene.layers[0].nodes.push(child);
        let bytes = encode_scene(&scene).unwrap();
        assert!(matches!(
            decode_scene(&bytes),
            Err(SceneIoError::InvalidScene(VectorError::TreeTooDeep))
        ));
    }
}
