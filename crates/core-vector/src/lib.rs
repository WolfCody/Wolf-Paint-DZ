//! Platform-independent editable vector scene graph for Wolf Paint DZ.
//!
//! This first Stage 3 slice provides stable object/layer identities, bounded scene-tree
//! validation, editable geometry/style values and safe mutation primitives. SVG parsing,
//! rasterization, gradients, masks and boolean path operations are deliberately layered
//! on top in subsequent slices. The crate owns no Android/UI state and performs no I/O.

use core_model::CanvasSize;
use std::collections::HashSet;
use std::fmt;
use std::num::NonZeroU64;

mod editing;
pub use editing::{Bounds, SelectionTarget, VectorHit, VectorSelection};

pub const MAX_VECTOR_LAYERS: usize = 4_096;
pub const MAX_VECTOR_NODES: usize = 100_000;
pub const MAX_GROUP_DEPTH: usize = 64;
pub const MAX_PATH_COMMANDS: usize = 1_000_000;
pub const MAX_VECTOR_POINTS: usize = 1_000_000;
pub const MAX_STROKE_DASH_SEGMENTS: usize = 4_096;
pub const MAX_TEXT_BYTES: usize = 1_048_576;
pub const MAX_FONT_FAMILY_BYTES: usize = 1_024;
pub const MAX_OPAQUE_SVG_BYTES: usize = 1_048_576;
pub const MAX_OPAQUE_SVG_NAME_BYTES: usize = 1_024;
pub const MAX_VECTOR_NAME_CHARS: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VectorError {
    InvalidDocumentName,
    InvalidLayerName,
    InvalidLayerId,
    InvalidNodeId,
    DuplicateLayerId,
    DuplicateNodeId,
    MissingLayer,
    MissingNode,
    InvalidReparentTarget,
    LayerLocked,
    LastLayer,
    InvalidIndex,
    InvalidGeometry(&'static str),
    InvalidStyle(&'static str),
    TreeTooDeep,
    TooManyLayers,
    TooManyNodes,
    TooManyPathCommands,
    TooManyVectorPoints,
    TooManyDashSegments,
    TextTooLarge,
    FontFamilyTooLarge,
    OpaqueElementTooLarge,
    OpaqueElementNameTooLarge,
    IdExhausted,
    AllocationFailed,
}

impl fmt::Display for VectorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDocumentName => f.write_str("invalid vector document name"),
            Self::InvalidLayerName => f.write_str("invalid vector layer name"),
            Self::InvalidLayerId => f.write_str("vector layer ID must be non-zero"),
            Self::InvalidNodeId => f.write_str("vector node ID must be non-zero"),
            Self::DuplicateLayerId => f.write_str("duplicate vector layer ID"),
            Self::DuplicateNodeId => f.write_str("duplicate vector node ID"),
            Self::MissingLayer => f.write_str("vector layer was not found"),
            Self::MissingNode => f.write_str("vector node was not found"),
            Self::InvalidReparentTarget => {
                f.write_str("vector reparent target must be a different group node")
            }
            Self::LayerLocked => f.write_str("vector layer is locked"),
            Self::LastLayer => f.write_str("a vector document must retain at least one layer"),
            Self::InvalidIndex => f.write_str("vector insertion or reorder index is out of range"),
            Self::InvalidGeometry(message) => write!(f, "invalid vector geometry: {message}"),
            Self::InvalidStyle(message) => write!(f, "invalid vector style: {message}"),
            Self::TreeTooDeep => f.write_str("vector group nesting exceeds the configured limit"),
            Self::TooManyLayers => f.write_str("vector layer count exceeds the configured limit"),
            Self::TooManyNodes => f.write_str("vector node count exceeds the configured limit"),
            Self::TooManyPathCommands => {
                f.write_str("vector path command count exceeds the configured limit")
            }
            Self::TooManyVectorPoints => {
                f.write_str("vector point count exceeds the configured limit")
            }
            Self::TooManyDashSegments => {
                f.write_str("stroke dash segment count exceeds the configured limit")
            }
            Self::TextTooLarge => f.write_str("vector text exceeds the configured byte limit"),
            Self::FontFamilyTooLarge => {
                f.write_str("vector font family exceeds the configured byte limit")
            }
            Self::OpaqueElementTooLarge => {
                f.write_str("preserved SVG element exceeds the configured byte limit")
            }
            Self::OpaqueElementNameTooLarge => {
                f.write_str("preserved SVG element name exceeds the configured byte limit")
            }
            Self::IdExhausted => f.write_str("vector stable ID space is exhausted"),
            Self::AllocationFailed => {
                f.write_str("unable to reserve memory for vector scene mutation")
            }
        }
    }
}

impl std::error::Error for VectorError {}

pub type Result<T> = std::result::Result<T, VectorError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct VectorLayerId(NonZeroU64);

impl VectorLayerId {
    pub const fn from_raw(raw: u64) -> Option<Self> {
        match NonZeroU64::new(raw) {
            Some(value) => Some(Self(value)),
            None => None,
        }
    }

    pub const fn get(self) -> u64 {
        self.0.get()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(NonZeroU64);

impl NodeId {
    pub const fn from_raw(raw: u64) -> Option<Self> {
        match NonZeroU64::new(raw) {
            Some(value) => Some(Self(value)),
            None => None,
        }
    }

    pub const fn get(self) -> u64 {
        self.0.get()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

/// SVG-compatible affine transform: x'=a*x+c*y+e, y'=b*x+d*y+f.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AffineTransform {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
}

impl AffineTransform {
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };

    pub const fn new(a: f64, b: f64, c: f64, d: f64, e: f64, f: f64) -> Self {
        Self { a, b, c, d, e, f }
    }

    pub fn is_finite(self) -> bool {
        self.a.is_finite()
            && self.b.is_finite()
            && self.c.is_finite()
            && self.d.is_finite()
            && self.e.is_finite()
            && self.f.is_finite()
    }

    pub fn transform_point(self, point: Point) -> Point {
        Point {
            x: self.a * point.x + self.c * point.y + self.e,
            y: self.b * point.x + self.d * point.y + self.f,
        }
    }

    /// Returns self followed by rhs: rhs is applied to the result of self.
    pub fn then(self, rhs: Self) -> Self {
        Self {
            a: rhs.a * self.a + rhs.c * self.b,
            b: rhs.b * self.a + rhs.d * self.b,
            c: rhs.a * self.c + rhs.c * self.d,
            d: rhs.b * self.c + rhs.d * self.d,
            e: rhs.a * self.e + rhs.c * self.f + rhs.e,
            f: rhs.b * self.e + rhs.d * self.f + rhs.f,
        }
    }
}

impl Default for AffineTransform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    pub alpha: u8,
}

impl Color {
    pub const BLACK: Self = Self::rgba(0, 0, 0, 255);
    pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0);

    pub const fn rgba(red: u8, green: u8, blue: u8, alpha: u8) -> Self {
        Self {
            red,
            green,
            blue,
            alpha,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FillRule {
    NonZero,
    EvenOdd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrokeCap {
    Butt,
    Round,
    Square,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrokeJoin {
    Miter,
    Round,
    Bevel,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StrokeStyle {
    pub color: Color,
    pub width: f64,
    pub cap: StrokeCap,
    pub join: StrokeJoin,
    pub miter_limit: f64,
    pub dash_array: Vec<f64>,
}

impl StrokeStyle {
    pub fn validate(&self) -> Result<()> {
        if self.dash_array.len() > MAX_STROKE_DASH_SEGMENTS {
            return Err(VectorError::TooManyDashSegments);
        }
        if !self.width.is_finite() || self.width <= 0.0 {
            return Err(VectorError::InvalidStyle(
                "stroke width must be finite and positive",
            ));
        }
        if !self.miter_limit.is_finite() || self.miter_limit < 1.0 {
            return Err(VectorError::InvalidStyle(
                "miter limit must be finite and at least one",
            ));
        }
        if self
            .dash_array
            .iter()
            .any(|value| !value.is_finite() || *value <= 0.0)
        {
            return Err(VectorError::InvalidStyle(
                "dash lengths must be finite and positive",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NodeStyle {
    pub fill: Option<Color>,
    pub stroke: Option<StrokeStyle>,
    pub fill_rule: FillRule,
}

impl Default for NodeStyle {
    fn default() -> Self {
        Self {
            fill: Some(Color::BLACK),
            stroke: None,
            fill_rule: FillRule::NonZero,
        }
    }
}

impl NodeStyle {
    pub fn validate(&self) -> Result<()> {
        if let Some(stroke) = &self.stroke {
            stroke.validate()?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RectGeometry {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub radius_x: f64,
    pub radius_y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CircleGeometry {
    pub center: Point,
    pub radius: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EllipseGeometry {
    pub center: Point,
    pub radius_x: f64,
    pub radius_y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineGeometry {
    pub start: Point,
    pub end: Point,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PathCommand {
    MoveTo(Point),
    LineTo(Point),
    QuadTo {
        control: Point,
        to: Point,
    },
    CubicTo {
        control1: Point,
        control2: Point,
        to: Point,
    },
    ArcTo {
        radius_x: f64,
        radius_y: f64,
        rotation_degrees: f64,
        large_arc: bool,
        sweep: bool,
        to: Point,
    },
    Close,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PathGeometry {
    pub commands: Vec<PathCommand>,
}

impl PathGeometry {
    pub fn validate(&self) -> Result<()> {
        if self.commands.is_empty() {
            return Err(VectorError::InvalidGeometry(
                "a path must contain at least one command",
            ));
        }
        if self.commands.len() > MAX_PATH_COMMANDS {
            return Err(VectorError::TooManyPathCommands);
        }

        let mut has_subpath = false;
        for command in &self.commands {
            match command {
                PathCommand::MoveTo(point) => {
                    validate_point(*point)?;
                    has_subpath = true;
                }
                PathCommand::LineTo(point) => {
                    require_subpath(has_subpath)?;
                    validate_point(*point)?;
                }
                PathCommand::QuadTo { control, to } => {
                    require_subpath(has_subpath)?;
                    validate_point(*control)?;
                    validate_point(*to)?;
                }
                PathCommand::CubicTo {
                    control1,
                    control2,
                    to,
                } => {
                    require_subpath(has_subpath)?;
                    validate_point(*control1)?;
                    validate_point(*control2)?;
                    validate_point(*to)?;
                }
                PathCommand::ArcTo {
                    radius_x,
                    radius_y,
                    rotation_degrees,
                    to,
                    ..
                } => {
                    require_subpath(has_subpath)?;
                    if !radius_x.is_finite()
                        || !radius_y.is_finite()
                        || *radius_x < 0.0
                        || *radius_y < 0.0
                    {
                        return Err(VectorError::InvalidGeometry(
                            "arc radii must be finite and non-negative",
                        ));
                    }
                    if !rotation_degrees.is_finite() {
                        return Err(VectorError::InvalidGeometry("arc rotation must be finite"));
                    }
                    validate_point(*to)?;
                }
                PathCommand::Close => require_subpath(has_subpath)?,
            }
        }
        if !self
            .commands
            .iter()
            .any(|command| matches!(command, PathCommand::MoveTo(_)))
        {
            return Err(VectorError::InvalidGeometry(
                "a path must begin with a move command",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextGeometry {
    pub position: Point,
    pub content: String,
    pub font_family: String,
    pub font_size: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OpaqueSvgElement {
    /// Qualified XML name, including a prefix where one was present.
    pub qualified_name: String,
    /// Original XML source for round-trip preservation; never interpreted by this crate.
    pub source_xml: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum NodeKind {
    Group { children: Vec<VectorNode> },
    Path(PathGeometry),
    Rect(RectGeometry),
    Circle(CircleGeometry),
    Ellipse(EllipseGeometry),
    Line(LineGeometry),
    Polyline { points: Vec<Point> },
    Polygon { points: Vec<Point> },
    Text(TextGeometry),
    OpaqueSvg(OpaqueSvgElement),
}

#[derive(Debug, Clone, PartialEq)]
pub struct VectorNode {
    id: NodeId,
    transform: AffineTransform,
    style: NodeStyle,
    kind: NodeKind,
}

impl VectorNode {
    pub fn new(id: NodeId, kind: NodeKind) -> Self {
        Self {
            id,
            transform: AffineTransform::IDENTITY,
            style: NodeStyle::default(),
            kind,
        }
    }

    pub fn with_transform(mut self, transform: AffineTransform) -> Result<Self> {
        if !transform.is_finite() {
            return Err(VectorError::InvalidGeometry(
                "node transform must be finite",
            ));
        }
        self.transform = transform;
        Ok(self)
    }

    pub fn with_style(mut self, style: NodeStyle) -> Result<Self> {
        style.validate()?;
        self.style = style;
        Ok(self)
    }

    pub const fn id(&self) -> NodeId {
        self.id
    }

    pub const fn transform(&self) -> AffineTransform {
        self.transform
    }

    pub fn style(&self) -> &NodeStyle {
        &self.style
    }

    pub fn kind(&self) -> &NodeKind {
        &self.kind
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct VectorLayer {
    id: VectorLayerId,
    name: String,
    visible: bool,
    locked: bool,
    opacity: u8,
    nodes: Vec<VectorNode>,
}

impl VectorLayer {
    fn new(id: VectorLayerId, name: String) -> Self {
        Self {
            id,
            name,
            visible: true,
            locked: false,
            opacity: 255,
            nodes: Vec::new(),
        }
    }

    pub const fn id(&self) -> VectorLayerId {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub const fn visible(&self) -> bool {
        self.visible
    }

    pub const fn locked(&self) -> bool {
        self.locked
    }

    pub const fn opacity(&self) -> u8 {
        self.opacity
    }

    pub fn nodes(&self) -> &[VectorNode] {
        &self.nodes
    }
}

#[derive(Debug)]
pub struct VectorDocument {
    name: String,
    canvas: CanvasSize,
    layers: Vec<VectorLayer>,
    node_ids: HashSet<NodeId>,
    node_count: usize,
    next_layer_id: u64,
    next_node_id: u64,
}

impl VectorDocument {
    pub fn new(name: &str, canvas: CanvasSize) -> Result<Self> {
        validate_name(name).map_err(|_| VectorError::InvalidDocumentName)?;
        let mut layers = Vec::new();
        layers
            .try_reserve_exact(1)
            .map_err(|_| VectorError::AllocationFailed)?;
        let first_id = VectorLayerId::from_raw(1).ok_or(VectorError::IdExhausted)?;
        layers.push(VectorLayer::new(first_id, String::from("Layer 1")));
        Ok(Self {
            name: name.trim().to_owned(),
            canvas,
            layers,
            node_ids: HashSet::new(),
            node_count: 0,
            next_layer_id: 2,
            next_node_id: 1,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub const fn canvas(&self) -> CanvasSize {
        self.canvas
    }

    pub fn layers(&self) -> &[VectorLayer] {
        &self.layers
    }

    pub const fn node_count(&self) -> usize {
        self.node_count
    }

    pub fn allocate_node_id(&mut self) -> Result<NodeId> {
        let id = NodeId::from_raw(self.next_node_id).ok_or(VectorError::IdExhausted)?;
        self.next_node_id = self
            .next_node_id
            .checked_add(1)
            .ok_or(VectorError::IdExhausted)?;
        Ok(id)
    }

    pub fn add_layer(&mut self, name: &str) -> Result<VectorLayerId> {
        validate_name(name).map_err(|_| VectorError::InvalidLayerName)?;
        if self.layers.len() >= MAX_VECTOR_LAYERS {
            return Err(VectorError::TooManyLayers);
        }
        self.layers
            .try_reserve(1)
            .map_err(|_| VectorError::AllocationFailed)?;
        let id = VectorLayerId::from_raw(self.next_layer_id).ok_or(VectorError::IdExhausted)?;
        let next_id = self
            .next_layer_id
            .checked_add(1)
            .ok_or(VectorError::IdExhausted)?;
        self.layers
            .push(VectorLayer::new(id, name.trim().to_owned()));
        self.next_layer_id = next_id;
        Ok(id)
    }

    pub fn remove_layer(&mut self, id: VectorLayerId) -> Result<VectorLayer> {
        if self.layers.len() == 1 {
            return Err(VectorError::LastLayer);
        }
        let index = self
            .layers
            .iter()
            .position(|layer| layer.id == id)
            .ok_or(VectorError::MissingLayer)?;
        if self.layers[index].locked {
            return Err(VectorError::LayerLocked);
        }
        let removed = self.layers.remove(index);
        for node in &removed.nodes {
            remove_subtree_ids(node, &mut self.node_ids, &mut self.node_count);
        }
        Ok(removed)
    }

    pub fn move_layer(&mut self, id: VectorLayerId, target_index: usize) -> Result<()> {
        if target_index >= self.layers.len() {
            return Err(VectorError::InvalidIndex);
        }
        let current_index = self
            .layers
            .iter()
            .position(|layer| layer.id == id)
            .ok_or(VectorError::MissingLayer)?;
        if current_index == target_index {
            return Ok(());
        }
        let layer = self.layers.remove(current_index);
        self.layers.insert(target_index, layer);
        Ok(())
    }

    pub fn rename_layer(&mut self, id: VectorLayerId, name: &str) -> Result<()> {
        validate_name(name).map_err(|_| VectorError::InvalidLayerName)?;
        let layer = self.layer_mut(id)?;
        layer.name = name.trim().to_owned();
        Ok(())
    }

    pub fn set_layer_visible(&mut self, id: VectorLayerId, visible: bool) -> Result<()> {
        self.layer_mut(id)?.visible = visible;
        Ok(())
    }

    pub fn set_layer_locked(&mut self, id: VectorLayerId, locked: bool) -> Result<()> {
        self.layer_mut(id)?.locked = locked;
        Ok(())
    }

    pub fn set_layer_opacity(&mut self, id: VectorLayerId, opacity: u8) -> Result<()> {
        self.layer_mut(id)?.opacity = opacity;
        Ok(())
    }

    /// Inserts a new node at the root of a vector layer.
    pub fn add_node(
        &mut self,
        layer_id: VectorLayerId,
        index: usize,
        node: VectorNode,
    ) -> Result<()> {
        self.insert_node_at(layer_id, None, index, node)
    }

    /// Inserts a new node into an existing group without changing its stable ID.
    pub fn add_node_to_group(
        &mut self,
        layer_id: VectorLayerId,
        parent_id: NodeId,
        index: usize,
        node: VectorNode,
    ) -> Result<()> {
        self.insert_node_at(layer_id, Some(parent_id), index, node)
    }

    fn insert_node_at(
        &mut self,
        layer_id: VectorLayerId,
        parent_id: Option<NodeId>,
        index: usize,
        node: VectorNode,
    ) -> Result<()> {
        let layer_index = self
            .layers
            .iter()
            .position(|layer| layer.id == layer_id)
            .ok_or(VectorError::MissingLayer)?;
        if self.layers[layer_index].locked {
            return Err(VectorError::LayerLocked);
        }

        if let Some(parent_id) = parent_id {
            let parent = find_node(&self.layers[layer_index].nodes, parent_id)
                .ok_or(VectorError::MissingNode)?;
            if !matches!(parent.kind, NodeKind::Group { .. }) {
                return Err(VectorError::NodeNotGroup);
            }
        }

        let siblings = find_siblings(&self.layers[layer_index].nodes, parent_id)
            .ok_or(VectorError::MissingNode)?;
        if index > siblings.len() {
            return Err(VectorError::InvalidIndex);
        }

        let mut incoming_ids = HashSet::new();
        let mut incoming_count = 0usize;
        collect_subtree_ids(&node, 1, &mut incoming_ids, &mut incoming_count)?;
        let new_count = self
            .node_count
            .checked_add(incoming_count)
            .ok_or(VectorError::TooManyNodes)?;
        if new_count > MAX_VECTOR_NODES {
            return Err(VectorError::TooManyNodes);
        }
        if incoming_ids.iter().any(|id| self.node_ids.contains(id)) {
            return Err(VectorError::DuplicateNodeId);
        }

        let max_id = incoming_ids
            .iter()
            .map(|id| id.get())
            .max()
            .ok_or(VectorError::InvalidNodeId)?;
        let next_node_id = max_id.checked_add(1).ok_or(VectorError::IdExhausted)?;

        // Reserve both registries before mutation. The subsequent inserts cannot
        // allocate, so an allocation failure leaves the document unchanged.
        self.node_ids
            .try_reserve(incoming_ids.len())
            .map_err(|_| VectorError::AllocationFailed)?;
        let siblings = find_siblings_mut(&mut self.layers[layer_index].nodes, parent_id)
            .ok_or(VectorError::MissingNode)?;
        siblings
            .try_reserve(1)
            .map_err(|_| VectorError::AllocationFailed)?;

        siblings.insert(index, node);
        self.node_ids.extend(incoming_ids);
        self.node_count = new_count;
        self.next_node_id = self.next_node_id.max(next_node_id);
        Ok(())
    }

    /// Moves an existing node to a root list or into a group, preserving every node ID.
    ///
    /// target_index is the final index after the source node has been removed.
    /// Moving a group into itself or any of its descendants is rejected.
    pub fn reparent_node(
        &mut self,
        source_layer_id: VectorLayerId,
        node_id: NodeId,
        target_layer_id: VectorLayerId,
        target_parent_id: Option<NodeId>,
        target_index: usize,
    ) -> Result<()> {
        let source_layer_index = self
            .layers
            .iter()
            .position(|layer| layer.id == source_layer_id)
            .ok_or(VectorError::MissingLayer)?;
        let target_layer_index = self
            .layers
            .iter()
            .position(|layer| layer.id == target_layer_id)
            .ok_or(VectorError::MissingLayer)?;

        if self.layers[source_layer_index].locked || self.layers[target_layer_index].locked {
            return Err(VectorError::LayerLocked);
        }

        let source_nodes = &self.layers[source_layer_index].nodes;
        let source_parent_id =
            find_parent_of(source_nodes, node_id).ok_or(VectorError::MissingNode)?;
        let moving_node = find_node(source_nodes, node_id).ok_or(VectorError::MissingNode)?;

        if let Some(parent_id) = target_parent_id {
            let parent = find_node(&self.layers[target_layer_index].nodes, parent_id)
                .ok_or(VectorError::MissingNode)?;
            if !matches!(parent.kind, NodeKind::Group { .. }) {
                return Err(VectorError::NodeNotGroup);
            }
            if node_contains_id(moving_node, parent_id) {
                return Err(VectorError::ReparentCycle);
            }
        }

        let target_siblings =
            find_siblings(&self.layers[target_layer_index].nodes, target_parent_id)
                .ok_or(VectorError::MissingNode)?;
        let same_sibling_list =
            source_layer_id == target_layer_id && source_parent_id == target_parent_id;
        let maximum_index = if same_sibling_list {
            target_siblings.len().saturating_sub(1)
        } else {
            target_siblings.len()
        };
        if target_index > maximum_index {
            return Err(VectorError::InvalidIndex);
        }

        // Reserve destination capacity before detaching the source node. This
        // prevents an allocation failure from leaving the document half-mutated.
        if !same_sibling_list {
            let target_siblings =
                find_siblings_mut(&mut self.layers[target_layer_index].nodes, target_parent_id)
                    .ok_or(VectorError::MissingNode)?;
            target_siblings
                .try_reserve(1)
                .map_err(|_| VectorError::AllocationFailed)?;
        }

        let moved = remove_node_from(&mut self.layers[source_layer_index].nodes, node_id)
            .ok_or(VectorError::MissingNode)?;
        let target_siblings =
            find_siblings_mut(&mut self.layers[target_layer_index].nodes, target_parent_id)
                .ok_or(VectorError::MissingNode)?;
        target_siblings.insert(target_index, moved);
        Ok(())
    }

    /// Reorders a node amongst its current siblings without changing its parent or ID.
    pub fn reorder_node(
        &mut self,
        layer_id: VectorLayerId,
        node_id: NodeId,
        target_index: usize,
    ) -> Result<()> {
        let layer_index = self
            .layers
            .iter()
            .position(|layer| layer.id == layer_id)
            .ok_or(VectorError::MissingLayer)?;
        let parent_id = find_parent_of(&self.layers[layer_index].nodes, node_id)
            .ok_or(VectorError::MissingNode)?;
        self.reparent_node(layer_id, node_id, layer_id, parent_id, target_index)
    }

    pub fn remove_node(&mut self, layer_id: VectorLayerId, id: NodeId) -> Result<VectorNode> {
        let layer_index = self
            .layers
            .iter()
            .position(|layer| layer.id == layer_id)
            .ok_or(VectorError::MissingLayer)?;
        if self.layers[layer_index].locked {
            return Err(VectorError::LayerLocked);
        }
        let removed = remove_node_from(&mut self.layers[layer_index].nodes, id)
            .ok_or(VectorError::MissingNode)?;
        remove_subtree_ids(&removed, &mut self.node_ids, &mut self.node_count);
        Ok(removed)
    }

    /// Moves a node to a new z-order index within its current parent group or layer.
    ///
    /// The index is the final index after the move. Node and descendant IDs remain stable.
    pub fn move_node(
        &mut self,
        layer_id: VectorLayerId,
        id: NodeId,
        target_index: usize,
    ) -> Result<()> {
        let parent = {
            let layer = self
                .layers
                .iter()
                .find(|layer| layer.id == layer_id)
                .ok_or(VectorError::MissingLayer)?;
            if layer.locked {
                return Err(VectorError::LayerLocked);
            }
            find_node_parent(&layer.nodes, id, None).ok_or(VectorError::MissingNode)?
        };
        self.reparent_node(layer_id, id, parent, target_index)
    }

    /// Reparents a node within a layer without changing its stable identity.
    ///
    /// `new_parent == None` moves the node to the layer root. Otherwise the target
    /// must be a group. Cycles, over-deep trees and invalid indices are rejected before
    /// the source tree is mutated. Destination capacity is reserved first so a failed
    /// allocation leaves the document unchanged.
    pub fn reparent_node(
        &mut self,
        layer_id: VectorLayerId,
        id: NodeId,
        new_parent: Option<NodeId>,
        target_index: usize,
    ) -> Result<()> {
        let layer = self
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .ok_or(VectorError::MissingLayer)?;
        if layer.locked {
            return Err(VectorError::LayerLocked);
        }

        let current_parent =
            find_node_parent(&layer.nodes, id, None).ok_or(VectorError::MissingNode)?;
        let source_depth = {
            let source = find_node(&layer.nodes, id).ok_or(VectorError::MissingNode)?;
            if new_parent.is_some_and(|parent_id| contains_node_id(source, parent_id)) {
                return Err(VectorError::InvalidReparentTarget);
            }
            subtree_depth(source)
        };

        let destination_parent_depth = match new_parent {
            Some(parent_id) => {
                let parent = find_node(&layer.nodes, parent_id).ok_or(VectorError::MissingNode)?;
                if !matches!(&parent.kind, NodeKind::Group { .. }) {
                    return Err(VectorError::InvalidReparentTarget);
                }
                find_node_depth(&layer.nodes, parent_id, 1).ok_or(VectorError::MissingNode)?
            }
            None => 0,
        };
        if destination_parent_depth + source_depth > MAX_GROUP_DEPTH {
            return Err(VectorError::TreeTooDeep);
        }

        if current_parent == new_parent {
            let siblings = find_parent_nodes_mut(&mut layer.nodes, new_parent)
                .ok_or(VectorError::InvalidReparentTarget)?;
            if target_index >= siblings.len() {
                return Err(VectorError::InvalidIndex);
            }
            let current_index = siblings
                .iter()
                .position(|node| node.id == id)
                .ok_or(VectorError::MissingNode)?;
            if current_index != target_index {
                let node = siblings.remove(current_index);
                siblings.insert(target_index, node);
            }
            return Ok(());
        }

        {
            let destination = find_parent_nodes_mut(&mut layer.nodes, new_parent)
                .ok_or(VectorError::InvalidReparentTarget)?;
            if target_index > destination.len() {
                return Err(VectorError::InvalidIndex);
            }
            destination
                .try_reserve(1)
                .map_err(|_| VectorError::AllocationFailed)?;
        }

        let moved = remove_node_from(&mut layer.nodes, id).ok_or(VectorError::MissingNode)?;
        let destination = find_parent_nodes_mut(&mut layer.nodes, new_parent)
            .ok_or(VectorError::InvalidReparentTarget)?;
        destination.insert(target_index, moved);
        Ok(())
    }

    pub fn set_node_transform(
        &mut self,
        layer_id: VectorLayerId,
        id: NodeId,
        transform: AffineTransform,
    ) -> Result<()> {
        if !transform.is_finite() {
            return Err(VectorError::InvalidGeometry(
                "node transform must be finite",
            ));
        }
        let layer = self.layer_mut(layer_id)?;
        if layer.locked {
            return Err(VectorError::LayerLocked);
        }
        let node = find_node_mut(&mut layer.nodes, id).ok_or(VectorError::MissingNode)?;
        node.transform = transform;
        Ok(())
    }

    pub fn validate(&self) -> Result<()> {
        if self.layers.is_empty() || self.layers.len() > MAX_VECTOR_LAYERS {
            return Err(VectorError::TooManyLayers);
        }
        let mut layer_ids = HashSet::new();
        layer_ids
            .try_reserve(self.layers.len())
            .map_err(|_| VectorError::AllocationFailed)?;
        let mut all_node_ids = HashSet::new();
        let mut total = 0usize;
        for layer in &self.layers {
            validate_name(&layer.name).map_err(|_| VectorError::InvalidLayerName)?;
            if !layer_ids.insert(layer.id) {
                return Err(VectorError::DuplicateLayerId);
            }
            for node in &layer.nodes {
                collect_subtree_ids(node, 1, &mut all_node_ids, &mut total)?;
                if total > MAX_VECTOR_NODES {
                    return Err(VectorError::TooManyNodes);
                }
            }
        }
        if total != self.node_count || all_node_ids != self.node_ids {
            return Err(VectorError::DuplicateNodeId);
        }
        Ok(())
    }

    fn layer_mut(&mut self, id: VectorLayerId) -> Result<&mut VectorLayer> {
        self.layers
            .iter_mut()
            .find(|layer| layer.id == id)
            .ok_or(VectorError::MissingLayer)
    }
}

fn validate_name(name: &str) -> Result<()> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > MAX_VECTOR_NAME_CHARS
        || trimmed.chars().any(char::is_control)
    {
        return Err(VectorError::InvalidDocumentName);
    }
    Ok(())
}

fn validate_point(point: Point) -> Result<()> {
    if point.is_finite() {
        Ok(())
    } else {
        Err(VectorError::InvalidGeometry("coordinates must be finite"))
    }
}

fn require_subpath(has_subpath: bool) -> Result<()> {
    if has_subpath {
        Ok(())
    } else {
        Err(VectorError::InvalidGeometry(
            "path drawing command appears before MoveTo",
        ))
    }
}

fn validate_node_shallow(node: &VectorNode) -> Result<()> {
    if !node.transform.is_finite() {
        return Err(VectorError::InvalidGeometry(
            "node transform must be finite",
        ));
    }
    node.style.validate()?;
    match &node.kind {
        NodeKind::Group { .. } => {}
        NodeKind::Path(path) => path.validate()?,
        NodeKind::Rect(rect) => {
            let values = [
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                rect.radius_x,
                rect.radius_y,
            ];
            if values.iter().any(|value| !value.is_finite())
                || rect.width <= 0.0
                || rect.height <= 0.0
                || rect.radius_x < 0.0
                || rect.radius_y < 0.0
            {
                return Err(VectorError::InvalidGeometry(
                    "rectangle dimensions or corner radii are invalid",
                ));
            }
        }
        NodeKind::Circle(circle) => {
            validate_point(circle.center)?;
            if !circle.radius.is_finite() || circle.radius <= 0.0 {
                return Err(VectorError::InvalidGeometry(
                    "circle radius must be finite and positive",
                ));
            }
        }
        NodeKind::Ellipse(ellipse) => {
            validate_point(ellipse.center)?;
            if !ellipse.radius_x.is_finite()
                || !ellipse.radius_y.is_finite()
                || ellipse.radius_x <= 0.0
                || ellipse.radius_y <= 0.0
            {
                return Err(VectorError::InvalidGeometry(
                    "ellipse radii must be finite and positive",
                ));
            }
        }
        NodeKind::Line(line) => {
            validate_point(line.start)?;
            validate_point(line.end)?;
        }
        NodeKind::Polyline { points } => {
            if points.len() > MAX_VECTOR_POINTS {
                return Err(VectorError::TooManyVectorPoints);
            }
            if points.len() < 2 {
                return Err(VectorError::InvalidGeometry(
                    "polyline requires at least two points",
                ));
            }
            if points.iter().any(|point| !point.is_finite()) {
                return Err(VectorError::InvalidGeometry(
                    "polyline coordinates must be finite",
                ));
            }
        }
        NodeKind::Polygon { points } => {
            if points.len() > MAX_VECTOR_POINTS {
                return Err(VectorError::TooManyVectorPoints);
            }
            if points.len() < 3 {
                return Err(VectorError::InvalidGeometry(
                    "polygon requires at least three points",
                ));
            }
            if points.iter().any(|point| !point.is_finite()) {
                return Err(VectorError::InvalidGeometry(
                    "polygon coordinates must be finite",
                ));
            }
        }
        NodeKind::Text(text) => {
            validate_point(text.position)?;
            if text.content.len() > MAX_TEXT_BYTES {
                return Err(VectorError::TextTooLarge);
            }
            if text.font_family.len() > MAX_FONT_FAMILY_BYTES {
                return Err(VectorError::FontFamilyTooLarge);
            }
            if text.font_family.trim().is_empty() || text.font_family.chars().any(char::is_control)
            {
                return Err(VectorError::InvalidGeometry("text font family is invalid"));
            }
            if !text.font_size.is_finite() || text.font_size <= 0.0 {
                return Err(VectorError::InvalidGeometry(
                    "text font size must be finite and positive",
                ));
            }
        }
        NodeKind::OpaqueSvg(element) => {
            if element.qualified_name.trim().is_empty() || element.source_xml.is_empty() {
                return Err(VectorError::InvalidGeometry(
                    "opaque SVG element must retain its name and source",
                ));
            }
            if element.qualified_name.len() > MAX_OPAQUE_SVG_NAME_BYTES {
                return Err(VectorError::OpaqueElementNameTooLarge);
            }
            if element.source_xml.len() > MAX_OPAQUE_SVG_BYTES {
                return Err(VectorError::OpaqueElementTooLarge);
            }
        }
    }
    Ok(())
}

fn collect_subtree_ids(
    node: &VectorNode,
    depth: usize,
    ids: &mut HashSet<NodeId>,
    total: &mut usize,
) -> Result<()> {
    if depth > MAX_GROUP_DEPTH {
        return Err(VectorError::TreeTooDeep);
    }
    validate_node_shallow(node)?;
    ids.try_reserve(1)
        .map_err(|_| VectorError::AllocationFailed)?;
    if !ids.insert(node.id) {
        return Err(VectorError::DuplicateNodeId);
    }
    *total = total.checked_add(1).ok_or(VectorError::TooManyNodes)?;
    if *total > MAX_VECTOR_NODES {
        return Err(VectorError::TooManyNodes);
    }
    if let NodeKind::Group { children } = &node.kind {
        for child in children {
            collect_subtree_ids(child, depth + 1, ids, total)?;
        }
    }
    Ok(())
}

fn remove_subtree_ids(node: &VectorNode, ids: &mut HashSet<NodeId>, total: &mut usize) {
    ids.remove(&node.id);
    *total = total.saturating_sub(1);
    if let NodeKind::Group { children } = &node.kind {
        for child in children {
            remove_subtree_ids(child, ids, total);
        }
    }
}

fn find_node(nodes: &[VectorNode], id: NodeId) -> Option<&VectorNode> {
    for node in nodes {
        if node.id == id {
            return Some(node);
        }
        if let NodeKind::Group { children } = &node.kind
            && let Some(found) = find_node(children, id)
        {
            return Some(found);
        }
    }
    None
}

/// Returns the immediate parent group, or `None` for a layer-root node.
fn find_node_parent(
    nodes: &[VectorNode],
    id: NodeId,
    parent: Option<NodeId>,
) -> Option<Option<NodeId>> {
    for node in nodes {
        if node.id == id {
            return Some(parent);
        }
        if let NodeKind::Group { children } = &node.kind
            && let Some(found) = find_node_parent(children, id, Some(node.id))
        {
            return Some(found);
        }
    }
    None
}

fn find_node_depth(nodes: &[VectorNode], id: NodeId, depth: usize) -> Option<usize> {
    for node in nodes {
        if node.id == id {
            return Some(depth);
        }
        if let NodeKind::Group { children } = &node.kind
            && let Some(found) = find_node_depth(children, id, depth + 1)
        {
            return Some(found);
        }
    }
    None
}

fn subtree_depth(node: &VectorNode) -> usize {
    match &node.kind {
        NodeKind::Group { children } => 1 + children.iter().map(subtree_depth).max().unwrap_or(0),
        _ => 1,
    }
}

fn contains_node_id(node: &VectorNode, id: NodeId) -> bool {
    if node.id == id {
        return true;
    }
    match &node.kind {
        NodeKind::Group { children } => children.iter().any(|child| contains_node_id(child, id)),
        _ => false,
    }
}

fn find_parent_nodes_mut(
    nodes: &mut Vec<VectorNode>,
    parent: Option<NodeId>,
) -> Option<&mut Vec<VectorNode>> {
    match parent {
        None => Some(nodes),
        Some(id) => match &mut find_node_mut(nodes, id)?.kind {
            NodeKind::Group { children } => Some(children),
            _ => None,
        },
    }
}

fn remove_node_from(nodes: &mut Vec<VectorNode>, id: NodeId) -> Option<VectorNode> {
    if let Some(index) = nodes.iter().position(|node| node.id == id) {
        return Some(nodes.remove(index));
    }
    for node in nodes {
        if let NodeKind::Group { children } = &mut node.kind
            && let Some(removed) = remove_node_from(children, id)
        {
            return Some(removed);
        }
    }
    None
}

fn find_node(nodes: &[VectorNode], id: NodeId) -> Option<&VectorNode> {
    for node in nodes {
        if node.id == id {
            return Some(node);
        }
        if let NodeKind::Group { children } = &node.kind
            && let Some(found) = find_node(children, id)
        {
            return Some(found);
        }
    }
    None
}

fn find_siblings(nodes: &[VectorNode], parent_id: Option<NodeId>) -> Option<&[VectorNode]> {
    match parent_id {
        None => Some(nodes),
        Some(parent_id) => match &find_node(nodes, parent_id)?.kind {
            NodeKind::Group { children } => Some(children),
            _ => None,
        },
    }
}

fn find_siblings_mut(
    nodes: &mut Vec<VectorNode>,
    parent_id: Option<NodeId>,
) -> Option<&mut Vec<VectorNode>> {
    match parent_id {
        None => Some(nodes),
        Some(parent_id) => match &mut find_node_mut(nodes, parent_id)?.kind {
            NodeKind::Group { children } => Some(children),
            _ => None,
        },
    }
}

fn find_parent_of(nodes: &[VectorNode], id: NodeId) -> Option<Option<NodeId>> {
    for node in nodes {
        if node.id == id {
            return Some(None);
        }
        if let NodeKind::Group { children } = &node.kind {
            match find_parent_of(children, id) {
                Some(Some(parent_id)) => return Some(Some(parent_id)),
                Some(None) => return Some(Some(node.id)),
                None => {}
            }
        }
    }
    None
}

fn node_contains_id(node: &VectorNode, id: NodeId) -> bool {
    if node.id == id {
        return true;
    }
    match &node.kind {
        NodeKind::Group { children } => children.iter().any(|child| node_contains_id(child, id)),
        _ => false,
    }
}

fn find_node_mut(nodes: &mut [VectorNode], id: NodeId) -> Option<&mut VectorNode> {
    for node in nodes {
        if node.id == id {
            return Some(node);
        }
        if let NodeKind::Group { children } = &mut node.kind
            && let Some(found) = find_node_mut(children, id)
        {
            return Some(found);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::CanvasSize;

    fn document() -> VectorDocument {
        VectorDocument::new(
            "Vectors",
            CanvasSize::new(2048, 2048).expect("valid canvas"),
        )
        .expect("valid vector document")
    }

    fn rect_node(document: &mut VectorDocument, x: f64) -> VectorNode {
        let id = document.allocate_node_id().expect("node id");
        VectorNode::new(
            id,
            NodeKind::Rect(RectGeometry {
                x,
                y: 8.0,
                width: 40.0,
                height: 30.0,
                radius_x: 0.0,
                radius_y: 0.0,
            }),
        )
    }

    #[test]
    fn document_starts_with_one_stable_layer() {
        let document = document();
        assert_eq!(document.layers().len(), 1);
        assert_eq!(document.layers()[0].id().get(), 1);
        assert_eq!(document.layers()[0].name(), "Layer 1");
        assert_eq!(document.canvas().width(), 2048);
        assert_eq!(document.validate(), Ok(()));
    }

    #[test]
    fn layer_order_changes_without_changing_stable_ids() {
        let mut document = document();
        let first = document.layers()[0].id();
        let second = document.add_layer("Ink").expect("add layer");
        let third = document.add_layer("Sketch").expect("add layer");
        document.move_layer(third, 0).expect("reorder");
        assert_eq!(document.layers()[0].id(), third);
        assert_eq!(document.layers()[1].id(), first);
        assert_eq!(document.layers()[2].id(), second);
        assert_eq!(document.validate(), Ok(()));
    }

    #[test]
    fn nested_groups_keep_stable_ids_and_remove_as_a_subtree() {
        let mut document = document();
        let layer = document.layers()[0].id();
        let group_id = document.allocate_node_id().expect("group id");
        let child_id = document.allocate_node_id().expect("child id");
        let child = VectorNode::new(
            child_id,
            NodeKind::Circle(CircleGeometry {
                center: Point::new(30.0, 40.0),
                radius: 12.0,
            }),
        );
        let group = VectorNode::new(
            group_id,
            NodeKind::Group {
                children: vec![child],
            },
        );
        document.add_node(layer, 0, group).expect("insert group");
        assert_eq!(document.node_count(), 2);
        let removed = document.remove_node(layer, group_id).expect("remove group");
        assert!(matches!(removed.kind(), NodeKind::Group { .. }));
        assert_eq!(document.node_count(), 0);
        assert!(document.remove_node(layer, child_id).is_err());
        assert_eq!(document.validate(), Ok(()));
    }

    #[test]
    fn node_z_order_changes_without_changing_stable_ids() {
        let mut document = document();
        let layer = document.layers()[0].id();
        let first = rect_node(&mut document, 1.0);
        let first_id = first.id();
        let second = rect_node(&mut document, 2.0);
        let second_id = second.id();
        document.add_node(layer, 0, first).expect("first node");
        document.add_node(layer, 1, second).expect("second node");

        document
            .move_node(layer, first_id, 1)
            .expect("move to front");
        assert_eq!(document.layers()[0].nodes()[0].id(), second_id);
        assert_eq!(document.layers()[0].nodes()[1].id(), first_id);
        assert_eq!(document.node_count(), 2);
        assert_eq!(document.validate(), Ok(()));
    }

    #[test]
    fn reparenting_between_groups_preserves_the_complete_id_registry() {
        let mut document = document();
        let layer = document.layers()[0].id();
        let source_id = document.allocate_node_id().expect("source group id");
        let child_id = document.allocate_node_id().expect("child id");
        let destination_id = document.allocate_node_id().expect("destination group id");
        let child = VectorNode::new(
            child_id,
            NodeKind::Circle(CircleGeometry {
                center: Point::new(5.0, 8.0),
                radius: 3.0,
            }),
        );
        let source = VectorNode::new(
            source_id,
            NodeKind::Group {
                children: vec![child],
            },
        );
        let destination = VectorNode::new(
            destination_id,
            NodeKind::Group {
                children: Vec::new(),
            },
        );
        document.add_node(layer, 0, source).expect("source group");
        document
            .add_node(layer, 1, destination)
            .expect("destination group");

        document
            .reparent_node(layer, child_id, Some(destination_id), 0)
            .expect("move child to destination group");

        let [source, destination] = match document.layers()[0].nodes() {
            [source, destination] => [source, destination],
            _ => panic!("expected two root groups"),
        };
        let NodeKind::Group {
            children: source_children,
        } = source.kind()
        else {
            panic!("source group expected");
        };
        let NodeKind::Group {
            children: destination_children,
        } = destination.kind()
        else {
            panic!("destination group expected");
        };
        assert!(source_children.is_empty());
        assert_eq!(destination_children.len(), 1);
        assert_eq!(destination_children[0].id(), child_id);
        assert_eq!(document.node_count(), 3);
        assert_eq!(document.validate(), Ok(()));
    }

    #[test]
    fn reparenting_rejects_cycles_non_groups_and_invalid_indices_transactionally() {
        let mut document = document();
        let layer = document.layers()[0].id();
        let outer_id = document.allocate_node_id().expect("outer group id");
        let inner_id = document.allocate_node_id().expect("inner group id");
        let leaf_id = document.allocate_node_id().expect("leaf id");
        let leaf = VectorNode::new(
            leaf_id,
            NodeKind::Circle(CircleGeometry {
                center: Point::new(4.0, 4.0),
                radius: 2.0,
            }),
        );
        let inner = VectorNode::new(
            inner_id,
            NodeKind::Group {
                children: vec![leaf],
            },
        );
        let outer = VectorNode::new(
            outer_id,
            NodeKind::Group {
                children: vec![inner],
            },
        );
        let plain_id = document.allocate_node_id().expect("plain node id");
        let plain = VectorNode::new(
            plain_id,
            NodeKind::Circle(CircleGeometry {
                center: Point::new(10.0, 10.0),
                radius: 2.0,
            }),
        );
        document.add_node(layer, 0, outer).expect("insert tree");
        document
            .add_node(layer, 1, plain)
            .expect("insert plain node");
        let before = document.node_count();

        assert_eq!(
            document.reparent_node(layer, outer_id, Some(inner_id), 0),
            Err(VectorError::InvalidReparentTarget)
        );
        assert_eq!(
            document.reparent_node(layer, leaf_id, Some(plain_id), 0),
            Err(VectorError::InvalidReparentTarget)
        );
        assert_eq!(
            document.reparent_node(layer, leaf_id, Some(leaf_id), 0),
            Err(VectorError::InvalidReparentTarget)
        );
        assert_eq!(
            document.reparent_node(layer, leaf_id, None, 3),
            Err(VectorError::InvalidIndex)
        );
        assert_eq!(document.node_count(), before);
        assert_eq!(document.validate(), Ok(()));
    }

    #[test]
    fn reparenting_never_exceeds_the_configured_group_depth() {
        let mut document = document();
        let layer = document.layers()[0].id();
        let mut nested = None;
        let mut deepest_group = None;
        for _ in 0..MAX_GROUP_DEPTH {
            let id = document.allocate_node_id().expect("deep group id");
            let node = VectorNode::new(
                id,
                NodeKind::Group {
                    children: nested.into_iter().collect(),
                },
            );
            nested = Some(node);
            if deepest_group.is_none() {
                deepest_group = Some(id);
            }
        }
        let deep_root = nested.expect("deep root");
        let source = VectorNode::new(
            document.allocate_node_id().expect("source id"),
            NodeKind::Rect(RectGeometry {
                x: 0.0,
                y: 0.0,
                width: 2.0,
                height: 2.0,
                radius_x: 0.0,
                radius_y: 0.0,
            }),
        );
        let source_id = source.id();
        let deep_parent = deepest_group.expect("deepest group");
        document.add_node(layer, 0, deep_root).expect("deep tree");
        document.add_node(layer, 1, source).expect("source node");
        let before = document.node_count();

        assert_eq!(
            document.reparent_node(layer, source_id, Some(deep_parent), 0),
            Err(VectorError::TreeTooDeep)
        );
        assert_eq!(document.node_count(), before);
        assert_eq!(document.validate(), Ok(()));
    }

    #[test]
    fn duplicate_ids_inside_a_subtree_are_rejected() {
        let mut document = document();
        let layer = document.layers()[0].id();
        let duplicate = document.allocate_node_id().expect("node id");
        let child = VectorNode::new(
            duplicate,
            NodeKind::Circle(CircleGeometry {
                center: Point::new(1.0, 1.0),
                radius: 2.0,
            }),
        );
        let group = VectorNode::new(
            duplicate,
            NodeKind::Group {
                children: vec![child],
            },
        );
        assert_eq!(
            document.add_node(layer, 0, group),
            Err(VectorError::DuplicateNodeId)
        );
        assert_eq!(document.node_count(), 0);
    }

    #[test]
    fn nodes_can_be_inserted_directly_into_nested_groups() {
        let mut document = document();
        let layer = document.layers()[0].id();
        let group_id = document.allocate_node_id().expect("group id");
        let group = VectorNode::new(
            group_id,
            NodeKind::Group {
                children: Vec::new(),
            },
        );
        document.add_node(layer, 0, group).expect("insert group");

        let node = rect_node(&mut document, 3.0);
        let node_id = node.id();
        document
            .add_node_to_group(layer, group_id, 0, node)
            .expect("insert child");
        assert_eq!(document.node_count(), 2);
        assert_eq!(
            find_node(&document.layers()[0].nodes, node_id).map(VectorNode::id),
            Some(node_id)
        );
        assert_eq!(document.validate(), Ok(()));
    }

    #[test]
    fn reparenting_preserves_ids_and_node_count_across_layers() {
        let mut document = document();
        let source_layer = document.layers()[0].id();
        let target_layer = document.add_layer("Vectors 2").expect("target layer");

        let child = rect_node(&mut document, 12.0);
        let child_id = child.id();
        let source_group_id = document.allocate_node_id().expect("source group id");
        let source_group = VectorNode::new(
            source_group_id,
            NodeKind::Group {
                children: vec![child],
            },
        );
        document
            .add_node(source_layer, 0, source_group)
            .expect("insert source group");

        let target_group_id = document.allocate_node_id().expect("target group id");
        let target_group = VectorNode::new(
            target_group_id,
            NodeKind::Group {
                children: Vec::new(),
            },
        );
        document
            .add_node(target_layer, 0, target_group)
            .expect("insert target group");

        assert_eq!(document.node_count(), 3);
        document
            .reparent_node(
                source_layer,
                child_id,
                target_layer,
                Some(target_group_id),
                0,
            )
            .expect("move child into target group");

        assert_eq!(document.node_count(), 3);
        assert!(find_node(&document.layers()[0].nodes, child_id).is_none());
        assert!(find_node(&document.layers()[1].nodes, child_id).is_some());
        assert_eq!(
            find_node(&document.layers()[1].nodes, child_id).map(VectorNode::id),
            Some(child_id)
        );
        assert_eq!(document.validate(), Ok(()));
    }

    #[test]
    fn reparenting_rejects_cycles_without_mutating_the_document() {
        let mut document = document();
        let layer = document.layers()[0].id();
        let child_id = document.allocate_node_id().expect("child id");
        let child = VectorNode::new(
            child_id,
            NodeKind::Group {
                children: Vec::new(),
            },
        );
        let parent_id = document.allocate_node_id().expect("parent id");
        let parent = VectorNode::new(
            parent_id,
            NodeKind::Group {
                children: vec![child],
            },
        );
        document.add_node(layer, 0, parent).expect("insert parent");
        let before = document.layers()[0].nodes().to_vec();

        assert_eq!(
            document.reparent_node(layer, parent_id, layer, Some(child_id), 0),
            Err(VectorError::ReparentCycle)
        );
        assert_eq!(document.layers()[0].nodes(), before);
        assert_eq!(document.validate(), Ok(()));
    }

    #[test]
    fn reorder_node_uses_final_sibling_index_and_preserves_ids() {
        let mut document = document();
        let layer = document.layers()[0].id();
        let first = rect_node(&mut document, 1.0);
        let first_id = first.id();
        let second = rect_node(&mut document, 2.0);
        let second_id = second.id();
        let third = rect_node(&mut document, 3.0);
        let third_id = third.id();
        document.add_node(layer, 0, first).expect("insert first");
        document.add_node(layer, 1, second).expect("insert second");
        document.add_node(layer, 2, third).expect("insert third");

        document
            .reorder_node(layer, first_id, 2)
            .expect("move first to end");
        let ids = document.layers()[0]
            .nodes()
            .iter()
            .map(VectorNode::id)
            .collect::<Vec<_>>();
        assert_eq!(ids, vec![second_id, third_id, first_id]);
        assert_eq!(document.node_count(), 3);
        assert_eq!(document.validate(), Ok(()));
    }

    #[test]
    fn invalid_group_targets_and_indices_leave_the_document_unchanged() {
        let mut document = document();
        let layer = document.layers()[0].id();
        let node = rect_node(&mut document, 1.0);
        let node_id = node.id();
        let parent = rect_node(&mut document, 2.0);
        let parent_id = parent.id();
        let child = rect_node(&mut document, 4.0);
        document.add_node(layer, 0, node).expect("insert node");
        document
            .add_node(layer, 1, parent)
            .expect("insert non-group");
        let before = document.layers()[0].nodes().to_vec();

        assert_eq!(
            document.add_node_to_group(layer, parent_id, 0, child),
            Err(VectorError::NodeNotGroup)
        );
        assert_eq!(
            document.reparent_node(layer, node_id, layer, Some(parent_id), 0),
            Err(VectorError::NodeNotGroup)
        );
        assert_eq!(
            document.reorder_node(layer, node_id, 2),
            Err(VectorError::InvalidIndex)
        );
        assert_eq!(document.layers()[0].nodes(), before);
        assert_eq!(document.validate(), Ok(()));
    }

    #[test]
    fn reparenting_respects_locked_source_and_target_layers() {
        let mut document = document();
        let source_layer = document.layers()[0].id();
        let target_layer = document.add_layer("Locked target").expect("target layer");
        let node = rect_node(&mut document, 1.0);
        let node_id = node.id();
        document
            .add_node(source_layer, 0, node)
            .expect("insert node");

        document
            .set_layer_locked(target_layer, true)
            .expect("lock target");
        let before_source = document.layers()[0].nodes().to_vec();
        assert_eq!(
            document.reparent_node(source_layer, node_id, target_layer, None, 0),
            Err(VectorError::LayerLocked)
        );
        assert_eq!(document.layers()[0].nodes(), before_source);

        document
            .set_layer_locked(target_layer, false)
            .expect("unlock target");
        document
            .set_layer_locked(source_layer, true)
            .expect("lock source");
        assert_eq!(
            document.reparent_node(source_layer, node_id, target_layer, None, 0),
            Err(VectorError::LayerLocked)
        );
        assert_eq!(document.layers()[0].nodes(), before_source);
        assert_eq!(document.validate(), Ok(()));
    }

    #[test]
    fn locked_layers_reject_document_mutations() {
        let mut document = document();
        let layer = document.layers()[0].id();
        document.set_layer_locked(layer, true).expect("lock");
        let node = rect_node(&mut document, 2.0);
        assert_eq!(
            document.add_node(layer, 0, node),
            Err(VectorError::LayerLocked)
        );
        assert_eq!(document.node_count(), 0);
        document.set_layer_locked(layer, false).expect("unlock");
        assert_eq!(document.node_count(), 0);
    }

    #[test]
    fn invalid_geometry_is_rejected_before_it_enters_the_document() {
        let mut document = document();
        let layer = document.layers()[0].id();
        let id = document.allocate_node_id().expect("node id");
        let node = VectorNode::new(
            id,
            NodeKind::Circle(CircleGeometry {
                center: Point::new(2.0, f64::NAN),
                radius: 3.0,
            }),
        );
        assert!(matches!(
            document.add_node(layer, 0, node),
            Err(VectorError::InvalidGeometry(_))
        ));
        assert_eq!(document.node_count(), 0);
    }

    #[test]
    fn non_finite_transforms_are_rejected() {
        let transform = AffineTransform::new(1.0, 0.0, 0.0, 1.0, f64::INFINITY, 0.0);
        assert!(
            VectorNode::new(
                NodeId::from_raw(1).expect("non-zero"),
                NodeKind::Rect(RectGeometry {
                    x: 0.0,
                    y: 0.0,
                    width: 1.0,
                    height: 1.0,
                    radius_x: 0.0,
                    radius_y: 0.0,
                }),
            )
            .with_transform(transform)
            .is_err()
        );
    }

    #[test]
    fn path_validation_requires_a_move_and_finite_points() {
        let invalid = PathGeometry {
            commands: vec![PathCommand::LineTo(Point::new(1.0, 2.0))],
        };
        assert!(invalid.validate().is_err());

        let valid = PathGeometry {
            commands: vec![
                PathCommand::MoveTo(Point::new(0.0, 0.0)),
                PathCommand::CubicTo {
                    control1: Point::new(2.0, 0.0),
                    control2: Point::new(2.0, 2.0),
                    to: Point::new(4.0, 2.0),
                },
                PathCommand::Close,
            ],
        };
        assert_eq!(valid.validate(), Ok(()));
    }

    #[test]
    fn opaque_svg_source_is_retained_without_parsing() {
        let mut document = document();
        let layer = document.layers()[0].id();
        let id = document.allocate_node_id().expect("node id");
        let source = String::from("<vendor:mesh data-x='1'><vendor:point/></vendor:mesh>");
        let node = VectorNode::new(
            id,
            NodeKind::OpaqueSvg(OpaqueSvgElement {
                qualified_name: String::from("vendor:mesh"),
                source_xml: source.clone(),
            }),
        );
        document
            .add_node(layer, 0, node)
            .expect("insert opaque element");
        let NodeKind::OpaqueSvg(element) = document.layers()[0].nodes()[0].kind() else {
            panic!("opaque SVG node expected");
        };
        assert_eq!(element.source_xml, source);
    }

    #[test]
    fn vector_point_lists_are_bounded_before_document_mutation() {
        let mut document = document();
        let layer = document.layers()[0].id();
        let id = document.allocate_node_id().expect("node id");
        let points = vec![Point::new(1.0, 2.0); MAX_VECTOR_POINTS + 1];
        let node = VectorNode::new(id, NodeKind::Polyline { points });

        assert_eq!(
            document.add_node(layer, 0, node),
            Err(VectorError::TooManyVectorPoints)
        );
        assert_eq!(document.node_count(), 0);
        assert_eq!(document.validate(), Ok(()));
    }

    #[test]
    fn oversized_stroke_dash_arrays_are_rejected() {
        let style = StrokeStyle {
            color: Color::BLACK,
            width: 2.0,
            cap: StrokeCap::Butt,
            join: StrokeJoin::Miter,
            miter_limit: 4.0,
            dash_array: vec![1.0; MAX_STROKE_DASH_SEGMENTS + 1],
        };

        assert_eq!(style.validate(), Err(VectorError::TooManyDashSegments));
    }

    #[test]
    fn font_family_and_opaque_element_names_are_bounded() {
        let mut document = document();
        let layer = document.layers()[0].id();

        let text_id = document.allocate_node_id().expect("text node id");
        let text = VectorNode::new(
            text_id,
            NodeKind::Text(TextGeometry {
                position: Point::new(0.0, 0.0),
                content: String::from("Hello"),
                font_family: "f".repeat(MAX_FONT_FAMILY_BYTES + 1),
                font_size: 12.0,
            }),
        );
        assert_eq!(
            document.add_node(layer, 0, text),
            Err(VectorError::FontFamilyTooLarge)
        );

        let opaque_id = document.allocate_node_id().expect("opaque node id");
        let opaque = VectorNode::new(
            opaque_id,
            NodeKind::OpaqueSvg(OpaqueSvgElement {
                qualified_name: "x".repeat(MAX_OPAQUE_SVG_NAME_BYTES + 1),
                source_xml: String::from("<x/>"),
            }),
        );
        assert_eq!(
            document.add_node(layer, 0, opaque),
            Err(VectorError::OpaqueElementNameTooLarge)
        );

        assert_eq!(document.node_count(), 0);
        assert_eq!(document.validate(), Ok(()));
    }

    #[test]
    fn deleting_a_layer_removes_its_nodes_from_the_id_registry() {
        let mut document = document();
        let layer = document.add_layer("Temporary").expect("add layer");
        let id = document.allocate_node_id().expect("node id");
        document
            .add_node(
                layer,
                0,
                VectorNode::new(
                    id,
                    NodeKind::Rect(RectGeometry {
                        x: 0.0,
                        y: 0.0,
                        width: 5.0,
                        height: 5.0,
                        radius_x: 0.0,
                        radius_y: 0.0,
                    }),
                ),
            )
            .expect("add node");
        document.remove_layer(layer).expect("remove layer");
        assert_eq!(document.node_count(), 0);
        assert_eq!(document.validate(), Ok(()));
        let next = document.allocate_node_id().expect("next id");
        assert!(next.get() > id.get());
    }
}
