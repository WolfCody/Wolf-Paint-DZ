//! Validated editable vector document and nested scene graph.

use std::collections::HashSet;

use crate::{
    AffineTransform, NodeId, PathCommandData, Point, VectorError, VectorPath, VectorStyle,
    MAX_PATH_COMMANDS,
};

pub const MAX_CANVAS_DIMENSION: u32 = 32_768;
pub const MAX_CANVAS_PIXELS: u64 = 1 << 30;
pub const MAX_NAME_BYTES: usize = 512;
pub const MAX_LAYERS: usize = 4_096;
pub const MAX_OBJECTS: usize = 100_000;
pub const MAX_GROUP_DEPTH: usize = 64;
pub const MAX_TEXT_BYTES: usize = 1_048_576;
pub const MAX_RAW_SVG_ELEMENT_BYTES: usize = 1_048_576;
const MAX_FONT_FAMILY_BYTES: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct VectorLayerId(u64);

impl VectorLayerId {
    pub fn get(self) -> u64 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ObjectId(u64);

impl ObjectId {
    pub fn get(self) -> u64 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAnchor {
    Start,
    Middle,
    End,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VectorText {
    pub position: Point,
    pub content: String,
    pub font_family: String,
    pub font_size: f64,
    pub anchor: TextAnchor,
}

#[derive(Debug, Clone, PartialEq)]
pub enum VectorShape {
    Rect {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        rx: f64,
        ry: f64,
    },
    Circle {
        center: Point,
        radius: f64,
    },
    Ellipse {
        center: Point,
        rx: f64,
        ry: f64,
    },
    Line {
        start: Point,
        end: Point,
    },
    Polyline(Vec<Point>),
    Polygon(Vec<Point>),
    Text(VectorText),
    /// Unsupported SVG element retained as a bounded opaque source fragment.
    ///
    /// It is data only: the vector core does not execute scripts, resolve
    /// external URLs or hand this fragment directly to a renderer.
    UnknownSvgElement {
        tag_name: String,
        raw_xml: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum VectorObjectKind {
    Path(VectorPath),
    Shape(VectorShape),
    Group,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VectorObject {
    id: ObjectId,
    transform: AffineTransform,
    style: VectorStyle,
    kind: VectorObjectKind,
    children: Vec<VectorObject>,
}

impl VectorObject {
    pub fn id(&self) -> ObjectId {
        self.id
    }

    pub fn transform(&self) -> AffineTransform {
        self.transform
    }

    pub fn style(&self) -> VectorStyle {
        self.style
    }

    pub fn kind(&self) -> &VectorObjectKind {
        &self.kind
    }

    pub fn path(&self) -> Option<&VectorPath> {
        match &self.kind {
            VectorObjectKind::Path(path) => Some(path),
            _ => None,
        }
    }

    pub fn shape(&self) -> Option<&VectorShape> {
        match &self.kind {
            VectorObjectKind::Shape(shape) => Some(shape),
            _ => None,
        }
    }

    pub fn unknown_svg_element(&self) -> Option<(&str, &str)> {
        match &self.kind {
            VectorObjectKind::Shape(VectorShape::UnknownSvgElement { tag_name, raw_xml }) => {
                Some((tag_name.as_str(), raw_xml.as_str()))
            }
            _ => None,
        }
    }

    pub fn children(&self) -> &[VectorObject] {
        &self.children
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct VectorLayer {
    id: VectorLayerId,
    name: String,
    visible: bool,
    locked: bool,
    opacity: f32,
    objects: Vec<VectorObject>,
}

impl VectorLayer {
    pub fn id(&self) -> VectorLayerId {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn visible(&self) -> bool {
        self.visible
    }

    pub fn locked(&self) -> bool {
        self.locked
    }

    pub fn opacity(&self) -> f32 {
        self.opacity
    }

    pub fn objects(&self) -> &[VectorObject] {
        &self.objects
    }
}

/// Standalone editable vector document. Raster pixels remain owned by core-model.
#[derive(Debug, Clone, PartialEq)]
pub struct VectorDocument {
    name: String,
    width: u32,
    height: u32,
    layers: Vec<VectorLayer>,
    next_layer_id: u64,
    next_object_id: u64,
    next_node_id: u64,
}

impl VectorDocument {
    pub fn new(name: &str, width: u32, height: u32) -> Result<Self, VectorError> {
        validate_name(name)?;
        validate_canvas(width, height)?;

        let owned_name = try_copy_str(name)?;
        let mut document = Self {
            name: owned_name,
            width,
            height,
            layers: Vec::new(),
            next_layer_id: 1,
            next_object_id: 1,
            next_node_id: 1,
        };
        document.add_layer("Layer 1")?;
        Ok(document)
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn layers(&self) -> &[VectorLayer] {
        &self.layers
    }

    pub fn object(&self, id: ObjectId) -> Option<&VectorObject> {
        self.layers
            .iter()
            .find_map(|layer| find_object(&layer.objects, id))
    }

    pub fn add_layer(&mut self, name: &str) -> Result<VectorLayerId, VectorError> {
        validate_name(name)?;
        if self.layers.len() >= MAX_LAYERS {
            return Err(VectorError::LimitExceeded);
        }

        let id = self.next_layer_id;
        let next_id = id.checked_add(1).ok_or(VectorError::IdExhausted)?;
        if id == 0 {
            return Err(VectorError::IdExhausted);
        }
        let owned_name = try_copy_str(name)?;
        self.layers
            .try_reserve(1)
            .map_err(|_| VectorError::AllocationFailed)?;
        self.layers.push(VectorLayer {
            id: VectorLayerId(id),
            name: owned_name,
            visible: true,
            locked: false,
            opacity: 1.0,
            objects: Vec::new(),
        });
        self.next_layer_id = next_id;
        Ok(VectorLayerId(id))
    }

    pub fn rename_layer(
        &mut self,
        layer_id: VectorLayerId,
        name: &str,
    ) -> Result<(), VectorError> {
        validate_name(name)?;
        let owned_name = try_copy_str(name)?;
        let layer = self.layer_mut(layer_id)?;
        layer.name = owned_name;
        Ok(())
    }

    pub fn set_layer_visible(
        &mut self,
        layer_id: VectorLayerId,
        visible: bool,
    ) -> Result<(), VectorError> {
        self.layer_mut(layer_id)?.visible = visible;
        Ok(())
    }

    pub fn set_layer_locked(
        &mut self,
        layer_id: VectorLayerId,
        locked: bool,
    ) -> Result<(), VectorError> {
        self.layer_mut(layer_id)?.locked = locked;
        Ok(())
    }

    pub fn set_layer_opacity(
        &mut self,
        layer_id: VectorLayerId,
        opacity: f32,
    ) -> Result<(), VectorError> {
        if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
            return Err(VectorError::InvalidStyle);
        }
        self.layer_mut(layer_id)?.opacity = opacity;
        Ok(())
    }

    pub fn move_layer(
        &mut self,
        layer_id: VectorLayerId,
        target_index: usize,
    ) -> Result<(), VectorError> {
        if target_index >= self.layers.len() {
            return Err(VectorError::LayerNotFound);
        }
        let current = self
            .layers
            .iter()
            .position(|layer| layer.id == layer_id)
            .ok_or(VectorError::LayerNotFound)?;
        if current != target_index {
            let layer = self.layers.remove(current);
            self.layers.insert(target_index, layer);
        }
        Ok(())
    }

    pub fn remove_layer(&mut self, layer_id: VectorLayerId) -> Result<(), VectorError> {
        if self.layers.len() <= 1 {
            return Err(VectorError::LimitExceeded);
        }
        let index = self
            .layers
            .iter()
            .position(|layer| layer.id == layer_id)
            .ok_or(VectorError::LayerNotFound)?;
        self.layers.remove(index);
        Ok(())
    }

    pub fn add_shape(
        &mut self,
        layer_id: VectorLayerId,
        shape: VectorShape,
        transform: AffineTransform,
        style: VectorStyle,
    ) -> Result<ObjectId, VectorError> {
        validate_shape(&shape)?;
        validate_object_paint(transform, style)?;
        let index = self.editable_layer_index(layer_id)?;
        self.ensure_object_capacity()?;
        self.layers[index]
            .objects
            .try_reserve(1)
            .map_err(|_| VectorError::AllocationFailed)?;

        let id = self.next_object_id;
        let next_id = id.checked_add(1).ok_or(VectorError::IdExhausted)?;
        if id == 0 {
            return Err(VectorError::IdExhausted);
        }
        self.layers[index].objects.push(VectorObject {
            id: ObjectId(id),
            transform,
            style,
            kind: VectorObjectKind::Shape(shape),
            children: Vec::new(),
        });
        self.next_object_id = next_id;
        Ok(ObjectId(id))
    }

    pub fn add_path(
        &mut self,
        layer_id: VectorLayerId,
        commands: &[PathCommandData],
        transform: AffineTransform,
        style: VectorStyle,
    ) -> Result<ObjectId, VectorError> {
        validate_object_paint(transform, style)?;
        let index = self.editable_layer_index(layer_id)?;
        self.ensure_object_capacity()?;
        self.layers[index]
            .objects
            .try_reserve(1)
            .map_err(|_| VectorError::AllocationFailed)?;

        let id = self.next_object_id;
        let next_id = id.checked_add(1).ok_or(VectorError::IdExhausted)?;
        if id == 0 {
            return Err(VectorError::IdExhausted);
        }
        let (path, next_node_id) = VectorPath::build(commands, self.next_node_id)?;
        self.layers[index].objects.push(VectorObject {
            id: ObjectId(id),
            transform,
            style,
            kind: VectorObjectKind::Path(path),
            children: Vec::new(),
        });
        self.next_object_id = next_id;
        self.next_node_id = next_node_id;
        Ok(ObjectId(id))
    }

    pub fn add_group(
        &mut self,
        layer_id: VectorLayerId,
        transform: AffineTransform,
        style: VectorStyle,
    ) -> Result<ObjectId, VectorError> {
        validate_object_paint(transform, style)?;
        let index = self.editable_layer_index(layer_id)?;
        self.ensure_object_capacity()?;
        self.layers[index]
            .objects
            .try_reserve(1)
            .map_err(|_| VectorError::AllocationFailed)?;
        let object = self.new_object(VectorObjectKind::Group, transform, style)?;
        let id = object.id;
        self.layers[index].objects.push(object);
        Ok(id)
    }

    pub fn add_shape_to_group(
        &mut self,
        group_id: ObjectId,
        shape: VectorShape,
        transform: AffineTransform,
        style: VectorStyle,
    ) -> Result<ObjectId, VectorError> {
        validate_shape(&shape)?;
        self.add_object_to_group(group_id, VectorObjectKind::Shape(shape), transform, style, None)
    }

    pub fn add_path_to_group(
        &mut self,
        group_id: ObjectId,
        commands: &[PathCommandData],
        transform: AffineTransform,
        style: VectorStyle,
    ) -> Result<ObjectId, VectorError> {
        let (path, next_node_id) = VectorPath::build(commands, self.next_node_id)?;
        let id = self.add_object_to_group(
            group_id,
            VectorObjectKind::Path(path),
            transform,
            style,
            Some(next_node_id),
        )?;
        Ok(id)
    }

    pub fn add_group_to_group(
        &mut self,
        group_id: ObjectId,
        transform: AffineTransform,
        style: VectorStyle,
    ) -> Result<ObjectId, VectorError> {
        self.add_object_to_group(group_id, VectorObjectKind::Group, transform, style, None)
    }

    fn add_object_to_group(
        &mut self,
        group_id: ObjectId,
        kind: VectorObjectKind,
        transform: AffineTransform,
        style: VectorStyle,
        next_node_id: Option<u64>,
    ) -> Result<ObjectId, VectorError> {
        validate_object_paint(transform, style)?;
        self.ensure_object_capacity()?;
        let layer_index = self.layer_index_for_object(group_id)?;
        if self.layers[layer_index].locked {
            return Err(VectorError::LayerLocked);
        }
        let depth = object_depth(&self.layers[layer_index].objects, group_id, 0)
            .ok_or(VectorError::ObjectNotFound)?;
        if depth >= MAX_GROUP_DEPTH {
            return Err(VectorError::LimitExceeded);
        }
        let parent = find_object_mut(&mut self.layers[layer_index].objects, group_id)
            .ok_or(VectorError::ObjectNotFound)?;
        if !matches!(&parent.kind, VectorObjectKind::Group) {
            return Err(VectorError::NotAGroup);
        }
        parent
            .children
            .try_reserve(1)
            .map_err(|_| VectorError::AllocationFailed)?;

        let object = self.new_object(kind, transform, style)?;
        let id = object.id;
        let parent = find_object_mut(&mut self.layers[layer_index].objects, group_id)
            .ok_or(VectorError::ObjectNotFound)?;
        parent.children.push(object);
        if let Some(next_node_id) = next_node_id {
            self.next_node_id = next_node_id;
        }
        Ok(id)
    }

    pub fn set_object_transform(
        &mut self,
        object_id: ObjectId,
        transform: AffineTransform,
    ) -> Result<(), VectorError> {
        if !transform.is_finite() {
            return Err(VectorError::InvalidGeometry);
        }
        let layer_index = self.layer_index_for_object(object_id)?;
        if self.layers[layer_index].locked {
            return Err(VectorError::LayerLocked);
        }
        let object = find_object_mut(&mut self.layers[layer_index].objects, object_id)
            .ok_or(VectorError::ObjectNotFound)?;
        object.transform = transform;
        Ok(())
    }

    pub fn set_object_style(
        &mut self,
        object_id: ObjectId,
        style: VectorStyle,
    ) -> Result<(), VectorError> {
        validate_style(style)?;
        let layer_index = self.layer_index_for_object(object_id)?;
        if self.layers[layer_index].locked {
            return Err(VectorError::LayerLocked);
        }
        let object = find_object_mut(&mut self.layers[layer_index].objects, object_id)
            .ok_or(VectorError::ObjectNotFound)?;
        object.style = style;
        Ok(())
    }

    pub fn replace_path(
        &mut self,
        object_id: ObjectId,
        commands: &[PathCommandData],
    ) -> Result<(), VectorError> {
        let layer_index = self.layer_index_for_object(object_id)?;
        if self.layers[layer_index].locked {
            return Err(VectorError::LayerLocked);
        }
        if !matches!(
            find_object(&self.layers[layer_index].objects, object_id).map(|object| &object.kind),
            Some(VectorObjectKind::Path(_))
        ) {
            return Err(VectorError::InvalidPath);
        }
        let (replacement, next_node_id) = VectorPath::build(commands, self.next_node_id)?;
        let object = find_object_mut(&mut self.layers[layer_index].objects, object_id)
            .ok_or(VectorError::ObjectNotFound)?;
        object.kind = VectorObjectKind::Path(replacement);
        self.next_node_id = next_node_id;
        Ok(())
    }

    pub fn remove_object(&mut self, object_id: ObjectId) -> Result<bool, VectorError> {
        let layer_index = self.layer_index_for_object(object_id)?;
        if self.layers[layer_index].locked {
            return Err(VectorError::LayerLocked);
        }
        Ok(remove_object(&mut self.layers[layer_index].objects, object_id))
    }

    pub fn validate(&self) -> Result<(), VectorError> {
        validate_name(&self.name)?;
        validate_canvas(self.width, self.height)?;
        if self.layers.is_empty() || self.layers.len() > MAX_LAYERS {
            return Err(VectorError::LimitExceeded);
        }

        let mut layer_ids = HashSet::new();
        layer_ids
            .try_reserve(self.layers.len())
            .map_err(|_| VectorError::AllocationFailed)?;
        let mut object_ids = HashSet::new();
        let mut node_ids = HashSet::new();
        let mut object_count = 0usize;
        let mut max_layer_id = 0u64;
        let mut max_object_id = 0u64;
        let mut max_node_id = 0u64;

        for layer in &self.layers {
            if layer.id.0 == 0 || !layer_ids.insert(layer.id) {
                return Err(VectorError::DuplicateId);
            }
            max_layer_id = max_layer_id.max(layer.id.0);
            validate_name(&layer.name)?;
            if !layer.opacity.is_finite() || !(0.0..=1.0).contains(&layer.opacity) {
                return Err(VectorError::InvalidStyle);
            }
            validate_objects(
                &layer.objects,
                0,
                &mut object_count,
                &mut object_ids,
                &mut node_ids,
                &mut max_object_id,
                &mut max_node_id,
            )?;
        }

        if self.next_layer_id <= max_layer_id
            || self.next_object_id <= max_object_id
            || self.next_node_id <= max_node_id
        {
            return Err(VectorError::IdExhausted);
        }
        Ok(())
    }

    fn new_object(
        &mut self,
        kind: VectorObjectKind,
        transform: AffineTransform,
        style: VectorStyle,
    ) -> Result<VectorObject, VectorError> {
        let id = self.next_object_id;
        let next_id = id.checked_add(1).ok_or(VectorError::IdExhausted)?;
        if id == 0 {
            return Err(VectorError::IdExhausted);
        }
        self.next_object_id = next_id;
        Ok(VectorObject {
            id: ObjectId(id),
            transform,
            style,
            kind,
            children: Vec::new(),
        })
    }

    fn ensure_object_capacity(&self) -> Result<(), VectorError> {
        if object_count_in_layers(&self.layers) >= MAX_OBJECTS {
            return Err(VectorError::LimitExceeded);
        }
        Ok(())
    }

    fn editable_layer_index(&self, layer_id: VectorLayerId) -> Result<usize, VectorError> {
        let index = self.layer_index(layer_id)?;
        if self.layers[index].locked {
            return Err(VectorError::LayerLocked);
        }
        Ok(index)
    }

    fn layer_mut(&mut self, layer_id: VectorLayerId) -> Result<&mut VectorLayer, VectorError> {
        self.layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .ok_or(VectorError::LayerNotFound)
    }

    fn layer_index(&self, layer_id: VectorLayerId) -> Result<usize, VectorError> {
        self.layers
            .iter()
            .position(|layer| layer.id == layer_id)
            .ok_or(VectorError::LayerNotFound)
    }

    fn layer_index_for_object(&self, object_id: ObjectId) -> Result<usize, VectorError> {
        self.layers
            .iter()
            .position(|layer| find_object(&layer.objects, object_id).is_some())
            .ok_or(VectorError::ObjectNotFound)
    }
}

fn validate_canvas(width: u32, height: u32) -> Result<(), VectorError> {
    let pixels = u64::from(width) * u64::from(height);
    if width == 0
        || height == 0
        || width > MAX_CANVAS_DIMENSION
        || height > MAX_CANVAS_DIMENSION
        || pixels > MAX_CANVAS_PIXELS
    {
        return Err(VectorError::InvalidCanvas);
    }
    Ok(())
}

fn validate_name(name: &str) -> Result<(), VectorError> {
    if name.trim().is_empty()
        || name.len() > MAX_NAME_BYTES
        || name.chars().any(char::is_control)
    {
        return Err(VectorError::InvalidName);
    }
    Ok(())
}

fn try_copy_str(value: &str) -> Result<String, VectorError> {
    let mut result = String::new();
    result
        .try_reserve_exact(value.len())
        .map_err(|_| VectorError::AllocationFailed)?;
    result.push_str(value);
    Ok(result)
}

fn validate_object_paint(
    transform: AffineTransform,
    style: VectorStyle,
) -> Result<(), VectorError> {
    if !transform.is_finite() {
        return Err(VectorError::InvalidGeometry);
    }
    validate_style(style)
}

fn validate_style(style: VectorStyle) -> Result<(), VectorError> {
    if !style.stroke_width.is_finite()
        || style.stroke_width < 0.0
        || !style.opacity.is_finite()
        || !(0.0..=1.0).contains(&style.opacity)
    {
        return Err(VectorError::InvalidStyle);
    }
    Ok(())
}

fn validate_shape(shape: &VectorShape) -> Result<(), VectorError> {
    match shape {
        VectorShape::Rect {
            x,
            y,
            width,
            height,
            rx,
            ry,
        } => {
            if !x.is_finite()
                || !y.is_finite()
                || !width.is_finite()
                || !height.is_finite()
                || !rx.is_finite()
                || !ry.is_finite()
                || *width <= 0.0
                || *height <= 0.0
                || *rx < 0.0
                || *ry < 0.0
            {
                return Err(VectorError::InvalidGeometry);
            }
        }
        VectorShape::Circle { center, radius } => {
            if !center.is_finite() || !radius.is_finite() || *radius <= 0.0 {
                return Err(VectorError::InvalidGeometry);
            }
        }
        VectorShape::Ellipse { center, rx, ry } => {
            if !center.is_finite() || !rx.is_finite() || !ry.is_finite() || *rx <= 0.0 || *ry <= 0.0 {
                return Err(VectorError::InvalidGeometry);
            }
        }
        VectorShape::Line { start, end } => {
            if !start.is_finite() || !end.is_finite() || *start == *end {
                return Err(VectorError::InvalidGeometry);
            }
        }
        VectorShape::Polyline(points) => {
            if points.len() < 2 || points.len() > MAX_PATH_COMMANDS || points.iter().any(|point| !point.is_finite()) {
                return Err(VectorError::InvalidGeometry);
            }
        }
        VectorShape::Polygon(points) => {
            if points.len() < 3 || points.len() > MAX_PATH_COMMANDS || points.iter().any(|point| !point.is_finite()) {
                return Err(VectorError::InvalidGeometry);
            }
        }
        VectorShape::Text(text) => {
            if !text.position.is_finite()
                || !text.font_size.is_finite()
                || text.font_size <= 0.0
                || text.content.len() > MAX_TEXT_BYTES
                || text.font_family.is_empty()
                || text.font_family.len() > MAX_FONT_FAMILY_BYTES
                || text.font_family.chars().any(char::is_control)
            {
                return Err(VectorError::InvalidText);
            }
        }
        VectorShape::UnknownSvgElement { tag_name, raw_xml } => {
            if !valid_xml_name(tag_name)
                || raw_xml.is_empty()
                || raw_xml.len() > MAX_RAW_SVG_ELEMENT_BYTES
            {
                return Err(VectorError::InvalidSvgElement);
            }
        }
    }
    Ok(())
}

fn valid_xml_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_' || first == ':')
        && chars.all(|ch| {
            ch.is_ascii_alphanumeric() || matches!(ch, '_' | ':' | '-' | '.')
        })
}

fn validate_objects(
    objects: &[VectorObject],
    depth: usize,
    object_count: &mut usize,
    object_ids: &mut HashSet<ObjectId>,
    node_ids: &mut HashSet<NodeId>,
    max_object_id: &mut u64,
    max_node_id: &mut u64,
) -> Result<(), VectorError> {
    if depth > MAX_GROUP_DEPTH {
        return Err(VectorError::LimitExceeded);
    }
    for object in objects {
        *object_count = object_count
            .checked_add(1)
            .ok_or(VectorError::LimitExceeded)?;
        if *object_count > MAX_OBJECTS {
            return Err(VectorError::LimitExceeded);
        }
        object_ids
            .try_reserve(1)
            .map_err(|_| VectorError::AllocationFailed)?;
        if object.id.0 == 0 || !object_ids.insert(object.id) {
            return Err(VectorError::DuplicateId);
        }
        *max_object_id = (*max_object_id).max(object.id.0);
        validate_object_paint(object.transform, object.style)?;
        match &object.kind {
            VectorObjectKind::Path(path) => {
                path.validate()?;
                for command in path.commands() {
                    node_ids
                        .try_reserve(1)
                        .map_err(|_| VectorError::AllocationFailed)?;
                    if command.id().get() == 0 || !node_ids.insert(command.id()) {
                        return Err(VectorError::DuplicateId);
                    }
                    *max_node_id = (*max_node_id).max(command.id().get());
                }
                if !object.children.is_empty() {
                    return Err(VectorError::InvalidGeometry);
                }
            }
            VectorObjectKind::Shape(shape) => {
                validate_shape(shape)?;
                if !object.children.is_empty() {
                    return Err(VectorError::InvalidGeometry);
                }
            }
            VectorObjectKind::Group => {
                validate_objects(
                    &object.children,
                    depth + 1,
                    object_count,
                    object_ids,
                    node_ids,
                    max_object_id,
                    max_node_id,
                )?;
            }
        }
    }
    Ok(())
}

fn find_object(objects: &[VectorObject], id: ObjectId) -> Option<&VectorObject> {
    for object in objects {
        if object.id == id {
            return Some(object);
        }
        if let Some(found) = find_object(&object.children, id) {
            return Some(found);
        }
    }
    None
}

fn find_object_mut(objects: &mut [VectorObject], id: ObjectId) -> Option<&mut VectorObject> {
    for object in objects {
        if object.id == id {
            return Some(object);
        }
        if let Some(found) = find_object_mut(&mut object.children, id) {
            return Some(found);
        }
    }
    None
}

fn object_depth(objects: &[VectorObject], id: ObjectId, depth: usize) -> Option<usize> {
    for object in objects {
        if object.id == id {
            return Some(depth);
        }
        if let Some(found) = object_depth(&object.children, id, depth + 1) {
            return Some(found);
        }
    }
    None
}

fn object_count_in_layers(layers: &[VectorLayer]) -> usize {
    fn count(objects: &[VectorObject]) -> usize {
        objects.iter().fold(0usize, |total, object| {
            total.saturating_add(1).saturating_add(count(&object.children))
        })
    }
    layers
        .iter()
        .map(|layer| count(&layer.objects))
        .fold(0usize, usize::saturating_add)
}

fn remove_object(objects: &mut Vec<VectorObject>, id: ObjectId) -> bool {
    if let Some(index) = objects.iter().position(|object| object.id == id) {
        objects.remove(index);
        return true;
    }
    for object in objects {
        if remove_object(&mut object.children, id) {
            return true;
        }
    }
    false
}
