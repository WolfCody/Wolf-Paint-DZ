//! Vector scene editing, geometry bounds, selection and geometric hit testing.
//!
//! Fill-rule-aware path tests use the bounded local-coordinate flattener. Stroke tests use
//! a geometric centerline/dash approximation; renderer-specific cap and join silhouettes
//! remain owned by the rendering layer. Text selection uses conservative font-metric bounds.

use crate::{
    AffineTransform, FillRule, FlattenOptions, MAX_FLATTENED_SEGMENTS, MAX_GROUP_DEPTH, NodeId,
    NodeKind, NodeStyle, PathCommand, PathGeometry, Point, Result, StrokeStyle, VectorDocument,
    VectorError, VectorLayerId, VectorNode, find_node_mut, flatten_path, remove_node_from,
    validate_node_shallow, validate_point,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
}

impl Bounds {
    pub fn new(min_x: f64, min_y: f64, max_x: f64, max_y: f64) -> Result<Self> {
        let width = max_x - min_x;
        let height = max_y - min_y;
        if [min_x, min_y, max_x, max_y, width, height]
            .iter()
            .any(|value| !value.is_finite())
            || min_x > max_x
            || min_y > max_y
        {
            return Err(VectorError::InvalidGeometry(
                "bounds are non-finite, overflowing or inverted",
            ));
        }
        Ok(Self {
            min_x,
            min_y,
            max_x,
            max_y,
        })
    }

    pub const fn min(self) -> Point {
        Point::new(self.min_x, self.min_y)
    }
    pub const fn max(self) -> Point {
        Point::new(self.max_x, self.max_y)
    }
    pub const fn width(self) -> f64 {
        self.max_x - self.min_x
    }
    pub const fn height(self) -> f64 {
        self.max_y - self.min_y
    }

    pub fn union(self, other: Self) -> Result<Self> {
        Self::new(
            self.min_x.min(other.min_x),
            self.min_y.min(other.min_y),
            self.max_x.max(other.max_x),
            self.max_y.max(other.max_y),
        )
    }

    pub fn expanded(self, amount: f64) -> Result<Self> {
        if !amount.is_finite() || amount < 0.0 {
            return Err(VectorError::InvalidGeometry(
                "bounds expansion must be non-negative",
            ));
        }
        Self::new(
            self.min_x - amount,
            self.min_y - amount,
            self.max_x + amount,
            self.max_y + amount,
        )
    }

    pub fn contains(self, point: Point, tolerance: f64) -> bool {
        point.is_finite()
            && tolerance.is_finite()
            && tolerance >= 0.0
            && point.x >= self.min_x - tolerance
            && point.x <= self.max_x + tolerance
            && point.y >= self.min_y - tolerance
            && point.y <= self.max_y + tolerance
    }

    fn transformed(self, transform: AffineTransform) -> Result<Self> {
        let mut builder = BoundsBuilder::default();
        for point in [
            Point::new(self.min_x, self.min_y),
            Point::new(self.max_x, self.min_y),
            Point::new(self.max_x, self.max_y),
            Point::new(self.min_x, self.max_y),
        ] {
            builder.include(transform.transform_point(point))?;
        }
        builder
            .finish()
            .ok_or(VectorError::InvalidGeometry("empty transformed bounds"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VectorHit {
    layer_id: VectorLayerId,
    node_id: NodeId,
    bounds: Bounds,
}

impl VectorHit {
    pub const fn layer_id(self) -> VectorLayerId {
        self.layer_id
    }
    pub const fn node_id(self) -> NodeId {
        self.node_id
    }
    pub const fn bounds(self) -> Bounds {
        self.bounds
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectionTarget {
    layer_id: VectorLayerId,
    node_id: NodeId,
}

impl SelectionTarget {
    pub const fn new(layer_id: VectorLayerId, node_id: NodeId) -> Self {
        Self { layer_id, node_id }
    }
    pub const fn layer_id(self) -> VectorLayerId {
        self.layer_id
    }
    pub const fn node_id(self) -> NodeId {
        self.node_id
    }
}

/// Ephemeral selection state. It stores stable IDs rather than vector addresses.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VectorSelection {
    target: Option<SelectionTarget>,
}

impl VectorSelection {
    pub const fn target(self) -> Option<SelectionTarget> {
        self.target
    }

    pub fn clear(&mut self) {
        self.target = None;
    }

    pub fn select(&mut self, document: &VectorDocument, target: SelectionTarget) -> Result<()> {
        let layer = document
            .layers
            .iter()
            .find(|layer| layer.id == target.layer_id)
            .ok_or(VectorError::MissingLayer)?;
        if find_node(&layer.nodes, target.node_id).is_none() {
            return Err(VectorError::MissingNode);
        }
        self.target = Some(target);
        Ok(())
    }

    /// Select the topmost broad-phase hit; a miss clears the current selection.
    pub fn select_at(
        &mut self,
        document: &VectorDocument,
        point: Point,
        tolerance: f64,
    ) -> Result<Option<SelectionTarget>> {
        let hit = document.hit_test_bounds(point, tolerance)?.first().copied();
        self.target = hit.map(|value| SelectionTarget::new(value.layer_id, value.node_id));
        Ok(self.target)
    }

    /// Clear the selected ID if its node or layer has since been removed.
    pub fn retain_valid(&mut self, document: &VectorDocument) -> bool {
        let Some(target) = self.target else {
            return false;
        };
        let valid = document
            .layers
            .iter()
            .find(|layer| layer.id == target.layer_id)
            .is_some_and(|layer| find_node(&layer.nodes, target.node_id).is_some());
        if !valid {
            self.target = None;
        }
        valid
    }
}

/// Tolerances for vector picking. Both values are measured in document/world units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HitTestOptions {
    /// Additional world-space distance around the visible stroke/fill boundary.
    pub tolerance: f64,
    /// Maximum world-space curve-flattening error before hit testing.
    pub curve_tolerance: f64,
}

impl HitTestOptions {
    pub const fn new(tolerance: f64, curve_tolerance: f64) -> Self {
        Self {
            tolerance,
            curve_tolerance,
        }
    }

    fn validate(self) -> Result<Self> {
        if !self.tolerance.is_finite()
            || self.tolerance < 0.0
            || !self.curve_tolerance.is_finite()
            || self.curve_tolerance <= 0.0
        {
            return Err(VectorError::InvalidGeometry(
                "hit tolerances must be finite; curve tolerance must be positive",
            ));
        }
        Ok(self)
    }
}

impl Default for HitTestOptions {
    fn default() -> Self {
        Self {
            tolerance: 3.0,
            curve_tolerance: 0.25,
        }
    }
}

impl VectorDocument {
    /// Replace a node's style after validating it, without changing its stable ID.
    pub fn set_node_style(
        &mut self,
        layer_id: VectorLayerId,
        id: NodeId,
        style: NodeStyle,
    ) -> Result<()> {
        style.validate()?;
        let layer = self.layer_mut(layer_id)?;
        if layer.locked {
            return Err(VectorError::LayerLocked);
        }
        let node = find_node_mut(&mut layer.nodes, id).ok_or(VectorError::MissingNode)?;
        node.style = style;
        Ok(())
    }

    /// Replace leaf geometry while preserving the stable ID, transform and style.
    /// Group structure is changed only through node insertion/removal/reparenting.
    pub fn set_node_geometry(
        &mut self,
        layer_id: VectorLayerId,
        id: NodeId,
        geometry: NodeKind,
    ) -> Result<()> {
        let layer = self.layer_mut(layer_id)?;
        if layer.locked {
            return Err(VectorError::LayerLocked);
        }
        let node = find_node_mut(&mut layer.nodes, id).ok_or(VectorError::MissingNode)?;
        if matches!(&node.kind, NodeKind::Group { .. })
            || matches!(&geometry, NodeKind::Group { .. })
        {
            return Err(VectorError::InvalidGeometry(
                "group structure cannot be replaced as leaf geometry",
            ));
        }
        let replacement = VectorNode {
            id: node.id,
            transform: node.transform,
            style: node.style.clone(),
            kind: geometry,
        };
        validate_node_shallow(&replacement)?;
        node.kind = replacement.kind;
        Ok(())
    }

    /// Reorder or reparent a node within one layer. target_index is its final sibling index.
    ///
    /// All validation and destination reservation occurs before extraction. Stable IDs and
    /// the ID registry are unchanged by this operation.
    pub fn move_node(
        &mut self,
        layer_id: VectorLayerId,
        id: NodeId,
        new_parent: Option<NodeId>,
        target_index: usize,
    ) -> Result<()> {
        let layer = self.layer_mut(layer_id)?;
        if layer.locked {
            return Err(VectorError::LayerLocked);
        }
        let old_parent = find_parent(&layer.nodes, id, None).ok_or(VectorError::MissingNode)?;

        if old_parent == new_parent {
            let list = siblings_mut(&mut layer.nodes, old_parent)
                .ok_or(VectorError::InvalidGeometry("source group is missing"))?;
            if target_index >= list.len() {
                return Err(VectorError::InvalidIndex);
            }
            let old_index = list
                .iter()
                .position(|node| node.id == id)
                .ok_or(VectorError::MissingNode)?;
            if old_index != target_index {
                let moved = list.remove(old_index);
                list.insert(target_index, moved);
            }
            return Ok(());
        }

        let source = find_node(&layer.nodes, id).ok_or(VectorError::MissingNode)?;
        let height = node_height(source);
        if let Some(parent_id) = new_parent {
            let parent = find_node(&layer.nodes, parent_id).ok_or(VectorError::MissingNode)?;
            if !matches!(parent.kind, NodeKind::Group { .. }) {
                return Err(VectorError::InvalidGeometry("new parent must be a group"));
            }
            if contains_node(source, parent_id) {
                return Err(VectorError::InvalidGeometry(
                    "reparenting would create a cycle",
                ));
            }
        }
        let parent_depth = match new_parent {
            Some(parent_id) => {
                node_depth(&layer.nodes, parent_id, 1).ok_or(VectorError::MissingNode)?
            }
            None => 0,
        };
        if parent_depth
            .checked_add(height)
            .is_none_or(|depth| depth > MAX_GROUP_DEPTH)
        {
            return Err(VectorError::TreeTooDeep);
        }

        let destination_len = siblings(&layer.nodes, new_parent)
            .ok_or(VectorError::InvalidGeometry("destination group is missing"))?
            .len();
        if target_index > destination_len {
            return Err(VectorError::InvalidIndex);
        }
        {
            let destination = siblings_mut(&mut layer.nodes, new_parent)
                .ok_or(VectorError::InvalidGeometry("destination group is missing"))?;
            destination
                .try_reserve(1)
                .map_err(|_| VectorError::AllocationFailed)?;
        }

        let moved = remove_node_from(&mut layer.nodes, id).ok_or(VectorError::MissingNode)?;
        let destination = siblings_mut(&mut layer.nodes, new_parent)
            .ok_or(VectorError::InvalidGeometry("destination group is missing"))?;
        destination.insert(target_index, moved);
        Ok(())
    }

    /// Conservative world-space AABB for a node; unsupported opaque SVG returns None.
    pub fn node_bounds(&self, layer_id: VectorLayerId, id: NodeId) -> Result<Option<Bounds>> {
        let layer = self
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .ok_or(VectorError::MissingLayer)?;
        find_world_bounds(&layer.nodes, id, AffineTransform::IDENTITY)
            .ok_or(VectorError::MissingNode)?
    }

    /// Union of known geometry bounds in a layer, independent of layer visibility.
    pub fn layer_bounds(&self, layer_id: VectorLayerId) -> Result<Option<Bounds>> {
        let layer = self
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .ok_or(VectorError::MissingLayer)?;
        let mut result: Option<Bounds> = None;
        for node in &layer.nodes {
            if let Some(bounds) = world_bounds(node, AffineTransform::IDENTITY)? {
                result = Some(match result {
                    Some(current) => current.union(bounds)?,
                    None => bounds,
                });
            }
        }
        Ok(result)
    }

    /// Broad-phase AABB hit candidates, in paint order with topmost first.
    /// Exact fill and stroke hit evaluation is intentionally deferred to the renderer.
    pub fn hit_test_bounds(&self, point: Point, tolerance: f64) -> Result<Vec<VectorHit>> {
        validate_point(point)?;
        if !tolerance.is_finite() || tolerance < 0.0 {
            return Err(VectorError::InvalidGeometry(
                "hit tolerance must be finite and non-negative",
            ));
        }
        let mut hits = Vec::new();
        for layer in self.layers.iter().rev() {
            if !layer.visible || layer.opacity == 0 {
                continue;
            }
            collect_hits(
                &layer.nodes,
                layer.id,
                AffineTransform::IDENTITY,
                point,
                tolerance,
                &mut hits,
            )?;
        }
        Ok(hits)
    }

    /// Geometric fill and centerline-stroke hit testing in topmost-first paint order.
    ///
    /// Curves are flattened under an explicit error/segment budget. Fill obeys the
    /// node's EvenOdd or NonZero rule, including SVG's implicit closing of open
    /// subpaths. Stroke width and dash intervals are measured against the flattened
    /// centerline in local coordinates. Cap/join silhouettes remain renderer-owned.
    ///
    /// Text uses conservative font-metric bounds until text shaping/outlines are
    /// provided by the renderer. Opaque SVG fragments are intentionally not pickable.
    pub fn hit_test(&self, point: Point, options: HitTestOptions) -> Result<Vec<VectorHit>> {
        validate_point(point)?;
        let options = options.validate()?;
        let mut hits = Vec::new();
        for layer in self.layers.iter().rev() {
            if !layer.visible || layer.opacity == 0 {
                continue;
            }
            collect_exact_hits(
                &layer.nodes,
                layer.id,
                AffineTransform::IDENTITY,
                point,
                options,
                &mut hits,
            )?;
        }
        Ok(hits)
    }
}

const MAX_HIT_TEST_FLATNESS_WORLD: f64 = 0.2;

impl VectorDocument {
    /// Performs fill-aware hit testing after the fast world-space AABB broad phase.
    ///
    /// Paths are flattened with bounded tolerance/segment/subpath budgets. SVG fill semantics
    /// close open subpaths implicitly and apply the node's NonZero or EvenOdd fill rule.
    /// This method tests fills only; strokes, text glyph outlines and opaque SVG payloads
    /// remain excluded until their dedicated geometry is available.
    pub fn hit_test_fills(&self, point: Point, tolerance: f64) -> Result<Vec<VectorHit>> {
        validate_point(point)?;
        if !tolerance.is_finite() || tolerance < 0.0 {
            return Err(VectorError::InvalidGeometry(
                "fill hit-test tolerance must be finite and non-negative",
            ));
        }

        let mut hits = Vec::new();
        for layer in self.layers.iter().rev() {
            if !layer.visible || layer.opacity == 0 {
                continue;
            }
            collect_fill_hits(
                &layer.nodes,
                layer.id,
                AffineTransform::IDENTITY,
                point,
                tolerance,
                &mut hits,
            )?;
        }
        Ok(hits)
    }
}

fn collect_fill_hits(
    nodes: &[VectorNode],
    layer_id: VectorLayerId,
    parent_transform: AffineTransform,
    world_point: Point,
    world_tolerance: f64,
    hits: &mut Vec<VectorHit>,
) -> Result<()> {
    for node in nodes.iter().rev() {
        let bounds = world_bounds(node, parent_transform)?;
        let Some(bounds) = bounds else {
            continue;
        };
        if !bounds.contains(world_point, world_tolerance) {
            continue;
        }

        match &node.kind {
            NodeKind::Group { children } => {
                collect_fill_hits(
                    children,
                    layer_id,
                    node.transform.then(parent_transform),
                    world_point,
                    world_tolerance,
                    hits,
                )?;
            }
            NodeKind::OpaqueSvg(_)
            | NodeKind::Line(_)
            | NodeKind::Polyline { .. }
            | NodeKind::Text(_) => {}
            _ => {
                if node.style.fill.is_none() {
                    continue;
                }
                let world_transform = node.transform.then(parent_transform);
                let Some((local_point, local_tolerance)) =
                    inverse_point_with_tolerance(world_transform, world_point, world_tolerance)
                else {
                    // Singular transforms collapse a filled region to a lower-dimensional
                    // shape; they are not considered fill hits.
                    continue;
                };
                if local_fill_contains(node, world_transform, local_point, local_tolerance)? {
                    hits.try_reserve(1)
                        .map_err(|_| VectorError::AllocationFailed)?;
                    hits.push(VectorHit {
                        layer_id,
                        node_id: node.id,
                        bounds,
                    });
                }
            }
        }
    }
    Ok(())
}

/// Map a world-space query back to node-local coordinates. The Frobenius norm of the inverse
/// linear transform is an upper bound on how much a world tolerance expands in local space.
fn inverse_point_with_tolerance(
    transform: AffineTransform,
    point: Point,
    world_tolerance: f64,
) -> Option<(Point, f64)> {
    let (inv_a, inv_b, inv_c, inv_d) = inverse_linear_components(transform)?;
    let dx = point.x - transform.e;
    let dy = point.y - transform.f;
    let local = Point::new(inv_a * dx + inv_c * dy, inv_b * dx + inv_d * dy);
    if !local.is_finite() {
        return None;
    }

    let inverse_norm = inv_a.hypot(inv_b).hypot(inv_c).hypot(inv_d);
    let local_tolerance = world_tolerance * inverse_norm;
    if !local_tolerance.is_finite() {
        return None;
    }
    Some((local, local_tolerance))
}

fn local_fill_contains(
    node: &VectorNode,
    world_transform: AffineTransform,
    point: Point,
    tolerance: f64,
) -> Result<bool> {
    match &node.kind {
        NodeKind::Rect(rect) => Ok(point_in_rounded_rect(point, rect, tolerance)),
        NodeKind::Circle(circle) => Ok((point.x - circle.center.x)
            .hypot(point.y - circle.center.y)
            <= circle.radius + tolerance),
        NodeKind::Ellipse(ellipse) => {
            let rx = ellipse.radius_x + tolerance;
            let ry = ellipse.radius_y + tolerance;
            if rx <= 0.0 || ry <= 0.0 {
                return Ok(false);
            }
            let x = (point.x - ellipse.center.x) / rx;
            let y = (point.y - ellipse.center.y) / ry;
            Ok(x * x + y * y <= 1.0)
        }
        NodeKind::Polygon { points } => point_in_rings(
            std::iter::once(points.as_slice()),
            point,
            tolerance,
            node.style.fill_rule,
        ),
        NodeKind::Path(path) => {
            let local_scale = world_transform.a.abs()
                + world_transform.b.abs()
                + world_transform.c.abs()
                + world_transform.d.abs();
            let flat_tolerance =
                (MAX_HIT_TEST_FLATNESS_WORLD / local_scale.max(1.0)).max(f64::EPSILON);
            let options = FlattenOptions {
                tolerance: flat_tolerance,
                max_segments: 16_384,
            };
            let flattened = flatten_path(path, options)?;
            point_in_rings(
                flattened.iter().map(|subpath| subpath.points.as_slice()),
                point,
                tolerance,
                node.style.fill_rule,
            )
        }
        NodeKind::Group { .. }
        | NodeKind::Line(_)
        | NodeKind::Polyline { .. }
        | NodeKind::Text(_)
        | NodeKind::OpaqueSvg(_) => Ok(false),
    }
}

fn point_in_rounded_rect(point: Point, rect: &crate::RectGeometry, tolerance: f64) -> bool {
    let x = rect.x;
    let y = rect.y;
    let width = rect.width;
    let height = rect.height;
    let radius_x = rect.radius_x;
    let radius_y = rect.radius_y;
    if point.x < x - tolerance
        || point.y < y - tolerance
        || point.x > x + width + tolerance
        || point.y > y + height + tolerance
    {
        return false;
    }
    let rx = radius_x.clamp(0.0, width * 0.5);
    let ry = radius_y.clamp(0.0, height * 0.5);
    if rx == 0.0 || ry == 0.0 {
        return true;
    }

    let nearest_x = point.x.clamp(x + rx, x + width - rx);
    let nearest_y = point.y.clamp(y + ry, y + height - ry);
    let dx = (point.x - nearest_x).abs();
    let dy = (point.y - nearest_y).abs();
    if dx == 0.0 || dy == 0.0 {
        return true;
    }
    let inflate = tolerance / rx.min(ry);
    let normalized_x = dx / rx;
    let normalized_y = dy / ry;
    normalized_x * normalized_x + normalized_y * normalized_y <= (1.0 + inflate) * (1.0 + inflate)
}

fn point_in_rings<'a>(
    rings: impl IntoIterator<Item = &'a [Point]>,
    point: Point,
    tolerance: f64,
    fill_rule: FillRule,
) -> Result<bool> {
    let mut winding_number = 0_i64;
    let mut crossings = false;

    for ring in rings {
        if ring.len() < 3 {
            continue;
        }
        for index in 0..ring.len() {
            let start = ring[index];
            let end = ring[(index + 1) % ring.len()];

            if distance_to_segment(point, start, end) <= tolerance {
                return Ok(true);
            }

            // Normalize each orientation calculation before multiplying. Finite
            // f64 coordinates can still overflow cross products when their
            // magnitudes are large; the common positive scale preserves signs
            // while keeping all intermediate products bounded.
            let scale = coordinate_scale(point, start, end);
            let point_x = point.x / scale;
            let point_y = point.y / scale;
            let start_x = start.x / scale;
            let start_y = start.y / scale;
            let end_x = end.x / scale;
            let end_y = end.y / scale;

            let cross =
                (end_x - start_x) * (point_y - start_y) - (point_x - start_x) * (end_y - start_y);
            if (start_y > point_y) != (end_y > point_y) {
                let crosses_right = if end_y > start_y {
                    cross > 0.0
                } else {
                    cross < 0.0
                };
                if crosses_right {
                    crossings = !crossings;
                    if end_y > start_y {
                        winding_number += 1;
                    } else {
                        winding_number -= 1;
                    }
                }
            }
        }
    }

    Ok(match fill_rule {
        FillRule::NonZero => winding_number != 0,
        FillRule::EvenOdd => crossings,
    })
}

fn coordinate_scale(point: Point, start: Point, end: Point) -> f64 {
    let scale = point
        .x
        .abs()
        .max(point.y.abs())
        .max(start.x.abs())
        .max(start.y.abs())
        .max(end.x.abs())
        .max(end.y.abs());
    if scale > 0.0 { scale } else { 1.0 }
}

fn distance_to_segment(point: Point, start: Point, end: Point) -> f64 {
    // Scale coordinates before subtraction/squaring so finite but extreme input
    // cannot turn the projection into Inf/Inf (NaN), which previously caused
    // boundary tests to silently miss.
    let scale = coordinate_scale(point, start, end);
    let point = Point::new(point.x / scale, point.y / scale);
    let start = Point::new(start.x / scale, start.y / scale);
    let end = Point::new(end.x / scale, end.y / scale);

    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let length_squared = dx * dx + dy * dy;
    let normalized_distance = if length_squared <= f64::EPSILON {
        (point.x - start.x).hypot(point.y - start.y)
    } else {
        let projection = (((point.x - start.x) * dx + (point.y - start.y) * dy) / length_squared)
            .clamp(0.0, 1.0);
        let nearest_x = start.x + projection * dx;
        let nearest_y = start.y + projection * dy;
        (point.x - nearest_x).hypot(point.y - nearest_y)
    };
    normalized_distance * scale
}

#[cfg(test)]
mod fill_hit_tests {
    use super::*;
    use crate::{PathCommand, PathGeometry, VectorNode};
    use core_model::CanvasSize;

    fn document() -> VectorDocument {
        VectorDocument::new(
            "Fill hit test",
            CanvasSize::new(256, 256).expect("valid canvas"),
        )
        .expect("valid vector document")
    }

    #[test]
    fn polygon_fill_filters_outside_points_inside_its_aabb() {
        let mut doc = document();
        let layer = doc.layers()[0].id();
        let id = doc.allocate_node_id().expect("node ID");
        let node = VectorNode::new(
            id,
            NodeKind::Polygon {
                points: vec![
                    Point::new(0.0, 0.0),
                    Point::new(100.0, 0.0),
                    Point::new(0.0, 100.0),
                ],
            },
        );
        doc.add_node(layer, 0, node).expect("insert polygon");

        let inside = doc.hit_test_fills(Point::new(20.0, 20.0), 0.0).unwrap();
        let outside = doc.hit_test_fills(Point::new(80.0, 80.0), 0.0).unwrap();
        assert_eq!(inside.len(), 1);
        assert_eq!(inside[0].node_id(), id);
        assert!(outside.is_empty());
    }

    #[test]
    fn even_odd_path_fill_respects_holes_and_closes_open_subpaths() {
        let mut doc = document();
        let layer = doc.layers()[0].id();
        let id = doc.allocate_node_id().expect("node ID");
        let path = PathGeometry {
            commands: vec![
                PathCommand::MoveTo(Point::new(10.0, 10.0)),
                PathCommand::LineTo(Point::new(210.0, 10.0)),
                PathCommand::LineTo(Point::new(210.0, 210.0)),
                PathCommand::LineTo(Point::new(10.0, 210.0)),
                PathCommand::MoveTo(Point::new(60.0, 60.0)),
                PathCommand::LineTo(Point::new(160.0, 60.0)),
                PathCommand::LineTo(Point::new(160.0, 160.0)),
                PathCommand::LineTo(Point::new(60.0, 160.0)),
            ],
        };
        let mut node = VectorNode::new(id, NodeKind::Path(path));
        node.style.fill_rule = FillRule::EvenOdd;
        doc.add_node(layer, 0, node).expect("insert path");

        assert_eq!(
            doc.hit_test_fills(Point::new(30.0, 30.0), 0.0)
                .unwrap()
                .len(),
            1
        );
        assert!(
            doc.hit_test_fills(Point::new(100.0, 100.0), 0.0)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn fill_hit_testing_uses_the_composed_group_transform() {
        let mut doc = document();
        let layer = doc.layers()[0].id();
        let leaf_id = doc.allocate_node_id().expect("leaf ID");
        let leaf = VectorNode::new(
            leaf_id,
            NodeKind::Polygon {
                points: vec![
                    Point::new(0.0, 0.0),
                    Point::new(10.0, 0.0),
                    Point::new(0.0, 10.0),
                ],
            },
        );
        let group_id = doc.allocate_node_id().expect("group ID");
        let group = VectorNode::new(
            group_id,
            NodeKind::Group {
                children: vec![leaf],
            },
        )
        .with_transform(AffineTransform::new(1.0, 0.0, 0.0, 1.0, 100.0, 50.0))
        .expect("finite group transform");
        doc.add_node(layer, 0, group).expect("insert group");

        assert_eq!(
            doc.hit_test_fills(Point::new(102.0, 52.0), 0.0).unwrap()[0].node_id(),
            leaf_id
        );
        assert!(
            doc.hit_test_fills(Point::new(120.0, 70.0), 0.0)
                .unwrap()
                .is_empty()
        );
    }

    fn add_triangle_path(document: &mut VectorDocument, extent: f64) -> crate::NodeId {
        let layer = document.layers()[0].id();
        let id = document.allocate_node_id().expect("node ID");
        let path = PathGeometry {
            commands: vec![
                PathCommand::MoveTo(Point::new(-extent, -extent)),
                PathCommand::LineTo(Point::new(extent, -extent)),
                PathCommand::LineTo(Point::new(0.0, extent)),
            ],
        };
        document
            .add_node(layer, 0, VectorNode::new(id, NodeKind::Path(path)))
            .expect("insert triangle path");
        id
    }

    #[test]
    fn exact_path_fill_remains_selectable_at_extreme_finite_coordinates() {
        let mut doc = document();
        let id = add_triangle_path(&mut doc, f64::MAX / 4.0);

        let fill_hits = doc
            .hit_test_fills(Point::new(0.0, 0.0), 0.0)
            .expect("extreme finite path coordinates must be normalized");
        assert_eq!(fill_hits.len(), 1);
        assert_eq!(fill_hits[0].node_id(), id);

        let exact_hits = doc
            .hit_test(Point::new(0.0, 0.0), HitTestOptions::new(0.0, 0.25))
            .expect("exact path hit testing must not overflow");
        assert!(exact_hits.iter().any(|hit| hit.node_id() == id));
    }

    #[test]
    fn exact_path_fill_preserves_tiny_non_degenerate_geometry() {
        let mut doc = document();
        let id = add_triangle_path(&mut doc, 1.0e-200);

        let fill_hits = doc
            .hit_test_fills(Point::new(0.0, 0.0), 0.0)
            .expect("tiny finite path coordinates must be normalized relatively");
        assert_eq!(fill_hits.len(), 1);
        assert_eq!(fill_hits[0].node_id(), id);

        let exact_hits = doc
            .hit_test(Point::new(0.0, 0.0), HitTestOptions::new(0.0, 0.25))
            .expect("tiny non-degenerate path must remain selectable");
        assert!(exact_hits.iter().any(|hit| hit.node_id() == id));
    }
}

#[derive(Default)]
struct BoundsBuilder {
    bounds: Option<Bounds>,
}

impl BoundsBuilder {
    fn include(&mut self, point: Point) -> Result<()> {
        validate_point(point)?;
        let next = Bounds::new(point.x, point.y, point.x, point.y)?;
        self.bounds = Some(match self.bounds {
            Some(bounds) => bounds.union(next)?,
            None => next,
        });
        Ok(())
    }
    fn finish(self) -> Option<Bounds> {
        self.bounds
    }
}

fn local_bounds(node: &VectorNode) -> Result<Option<Bounds>> {
    let mut builder = BoundsBuilder::default();
    match &node.kind {
        NodeKind::Group { .. } | NodeKind::OpaqueSvg(_) => return Ok(None),
        NodeKind::Rect(rect) => {
            builder.include(Point::new(rect.x, rect.y))?;
            builder.include(Point::new(rect.x + rect.width, rect.y + rect.height))?;
        }
        NodeKind::Circle(circle) => {
            builder.include(Point::new(
                circle.center.x - circle.radius,
                circle.center.y - circle.radius,
            ))?;
            builder.include(Point::new(
                circle.center.x + circle.radius,
                circle.center.y + circle.radius,
            ))?;
        }
        NodeKind::Ellipse(ellipse) => {
            builder.include(Point::new(
                ellipse.center.x - ellipse.radius_x,
                ellipse.center.y - ellipse.radius_y,
            ))?;
            builder.include(Point::new(
                ellipse.center.x + ellipse.radius_x,
                ellipse.center.y + ellipse.radius_y,
            ))?;
        }
        NodeKind::Line(line) => {
            builder.include(line.start)?;
            builder.include(line.end)?;
        }
        NodeKind::Polyline { points } | NodeKind::Polygon { points } => {
            for point in points {
                builder.include(*point)?;
            }
        }
        NodeKind::Path(path) => {
            let mut current = None;
            let mut start = None;
            for command in &path.commands {
                match command {
                    crate::PathCommand::MoveTo(point) => {
                        builder.include(*point)?;
                        current = Some(*point);
                        start = Some(*point);
                    }
                    crate::PathCommand::LineTo(point) => {
                        builder.include(*point)?;
                        current = Some(*point);
                    }
                    crate::PathCommand::QuadTo { control, to } => {
                        builder.include(*control)?;
                        builder.include(*to)?;
                        current = Some(*to);
                    }
                    crate::PathCommand::CubicTo {
                        control1,
                        control2,
                        to,
                    } => {
                        builder.include(*control1)?;
                        builder.include(*control2)?;
                        builder.include(*to)?;
                        current = Some(*to);
                    }
                    crate::PathCommand::ArcTo {
                        radius_x,
                        radius_y,
                        to,
                        ..
                    } => {
                        if let Some(from) = current {
                            // Conservative envelope; the exact arc sweep is a later narrow phase.
                            let chord = (to.x - from.x).hypot(to.y - from.y);
                            let radius = chord + radius_x.hypot(*radius_y) * 2.0;
                            builder.include(Point::new(from.x - radius, from.y - radius))?;
                            builder.include(Point::new(from.x + radius, from.y + radius))?;
                            builder.include(Point::new(to.x - radius, to.y - radius))?;
                            builder.include(Point::new(to.x + radius, to.y + radius))?;
                        } else {
                            builder.include(*to)?;
                        }
                        current = Some(*to);
                    }
                    crate::PathCommand::Close => {
                        if let Some(point) = start {
                            builder.include(point)?;
                            current = Some(point);
                        }
                    }
                }
            }
        }
        NodeKind::Text(text) => {
            let line_count = text.content.lines().count().max(1);
            let max_chars = text
                .content
                .lines()
                .map(|line| line.chars().count())
                .max()
                .unwrap_or(0);
            let width = max_chars as f64 * text.font_size * 0.6;
            builder.include(Point::new(
                text.position.x,
                text.position.y - text.font_size,
            ))?;
            builder.include(Point::new(
                text.position.x + width,
                text.position.y + line_count.saturating_sub(1) as f64 * text.font_size,
            ))?;
        }
    }
    let Some(mut bounds) = builder.finish() else {
        return Ok(None);
    };
    if let Some(stroke) = &node.style.stroke {
        let join_factor = if stroke.join == crate::StrokeJoin::Miter {
            stroke.miter_limit
        } else {
            1.0
        };
        bounds = bounds.expanded(stroke.width * 0.5 * join_factor)?;
    }
    Ok(Some(bounds))
}

fn world_bounds(node: &VectorNode, parent: AffineTransform) -> Result<Option<Bounds>> {
    let combined = node.transform.then(parent);
    if !combined.is_finite() {
        return Err(VectorError::InvalidGeometry(
            "combined transform is non-finite",
        ));
    }
    match &node.kind {
        NodeKind::Group { children } => {
            let mut result: Option<Bounds> = None;
            for child in children {
                if let Some(bounds) = world_bounds(child, combined)? {
                    result = Some(match result {
                        Some(current) => current.union(bounds)?,
                        None => bounds,
                    });
                }
            }
            Ok(result)
        }
        _ => local_bounds(node)?
            .map(|bounds| bounds.transformed(combined))
            .transpose(),
    }
}

fn find_world_bounds(
    nodes: &[VectorNode],
    id: NodeId,
    parent: AffineTransform,
) -> Option<Result<Option<Bounds>>> {
    for node in nodes {
        if node.id == id {
            return Some(world_bounds(node, parent));
        }
        if let NodeKind::Group { children } = &node.kind
            && let Some(found) = find_world_bounds(children, id, node.transform.then(parent))
        {
            return Some(found);
        }
    }
    None
}

fn collect_exact_hits(
    nodes: &[VectorNode],
    layer_id: VectorLayerId,
    parent: AffineTransform,
    world_point: Point,
    options: HitTestOptions,
    hits: &mut Vec<VectorHit>,
) -> Result<()> {
    for node in nodes.iter().rev() {
        let Some(bounds) = world_bounds(node, parent)? else {
            continue;
        };
        if !bounds.contains(world_point, options.tolerance) {
            continue;
        }
        let combined = node.transform.then(parent);
        match &node.kind {
            NodeKind::Group { children } => {
                collect_exact_hits(children, layer_id, combined, world_point, options, hits)?;
            }
            NodeKind::OpaqueSvg(_) => {}
            _ => {
                if node_contains_point(node, combined, world_point, options)? {
                    hits.try_reserve(1)
                        .map_err(|_| VectorError::AllocationFailed)?;
                    hits.push(VectorHit {
                        layer_id,
                        node_id: node.id,
                        bounds,
                    });
                }
            }
        }
    }
    Ok(())
}

fn node_contains_point(
    node: &VectorNode,
    transform: AffineTransform,
    world_point: Point,
    options: HitTestOptions,
) -> Result<bool> {
    let has_fill = node.style.fill.is_some_and(|color| color.alpha != 0);
    let has_stroke = node
        .style
        .stroke
        .as_ref()
        .is_some_and(|stroke| stroke.color.alpha != 0);
    if !has_fill && !has_stroke {
        return Ok(false);
    }

    if let NodeKind::Text(_) = &node.kind {
        let Some(bounds) = local_bounds(node)? else {
            return Ok(false);
        };
        let Some((local_point, local_tolerance, _)) =
            inverse_point_and_scales(transform, world_point, options.tolerance)?
        else {
            return Ok(false);
        };
        return Ok(bounds.contains(local_point, local_tolerance));
    }

    let Some(path) = path_for_node(node)? else {
        return Ok(false);
    };
    let Some((local_point, local_tolerance, max_scale)) =
        inverse_point_and_scales(transform, world_point, options.tolerance)?
    else {
        return Ok(false);
    };
    let local_curve_tolerance = options.curve_tolerance / max_scale;
    if !local_curve_tolerance.is_finite() || local_curve_tolerance <= 0.0 {
        return Err(VectorError::InvalidGeometry(
            "transformed curve tolerance is invalid",
        ));
    }

    let subpaths = flatten_path(
        &path,
        FlattenOptions::new(local_curve_tolerance, MAX_FLATTENED_SEGMENTS),
    )?;

    if has_fill
        && path_contains_fill(
            &subpaths,
            local_point,
            node.style.fill_rule,
            local_tolerance,
        )?
    {
        return Ok(true);
    }

    if let Some(stroke) = node
        .style
        .stroke
        .as_ref()
        .filter(|stroke| stroke.color.alpha != 0)
        && stroke_contains_point(&subpaths, local_point, stroke, local_tolerance)?
    {
        return Ok(true);
    }
    Ok(false)
}

fn inverse_point_and_scales(
    transform: AffineTransform,
    point: Point,
    world_tolerance: f64,
) -> Result<Option<(Point, f64, f64)>> {
    let Some((inverse_a, inverse_b, inverse_c, inverse_d)) = inverse_linear_components(transform)
    else {
        // Singular or unrepresentable inverses cannot produce an exact hit.
        return Ok(None);
    };
    let relative_x = point.x - transform.e;
    let relative_y = point.y - transform.f;
    let local = Point::new(
        inverse_a * relative_x + inverse_c * relative_y,
        inverse_b * relative_x + inverse_d * relative_y,
    );
    let inverse_scale = inverse_a.hypot(inverse_b).hypot(inverse_c).hypot(inverse_d);
    let max_scale = transform
        .a
        .hypot(transform.b)
        .hypot(transform.c)
        .hypot(transform.d);
    let local_tolerance = world_tolerance * inverse_scale;
    if !local.is_finite()
        || !inverse_scale.is_finite()
        || !max_scale.is_finite()
        || max_scale == 0.0
        || !local_tolerance.is_finite()
    {
        return Err(VectorError::InvalidGeometry(
            "hit-test transform produced non-finite local coordinates",
        ));
    }
    Ok(Some((local, local_tolerance, max_scale)))
}

/// Inverts the 2×2 linear part after normalization. Using the raw determinant
/// underflows for tiny zooms and overflows for large zooms even when the inverse
/// itself is representable. The normalized determinant avoids both failure modes.
pub(super) fn inverse_linear_components(
    transform: AffineTransform,
) -> Option<(f64, f64, f64, f64)> {
    if !transform.is_finite() {
        return None;
    }
    let scale = transform
        .a
        .abs()
        .max(transform.b.abs())
        .max(transform.c.abs())
        .max(transform.d.abs());
    if scale == 0.0 {
        return None;
    }

    let a = transform.a / scale;
    let b = transform.b / scale;
    let c = transform.c / scale;
    let d = transform.d / scale;
    let determinant = a * d - b * c;
    if !determinant.is_finite() || determinant == 0.0 {
        return None;
    }

    let inverse_a = (d / determinant) / scale;
    let inverse_b = (-b / determinant) / scale;
    let inverse_c = (-c / determinant) / scale;
    let inverse_d = (a / determinant) / scale;
    [inverse_a, inverse_b, inverse_c, inverse_d]
        .iter()
        .all(|value| value.is_finite())
        .then_some((inverse_a, inverse_b, inverse_c, inverse_d))
}

pub(super) fn path_for_node(node: &VectorNode) -> Result<Option<PathGeometry>> {
    match &node.kind {
        NodeKind::Path(path) => {
            let mut commands = Vec::new();
            commands
                .try_reserve(path.commands.len())
                .map_err(|_| VectorError::AllocationFailed)?;
            commands.extend(path.commands.iter().cloned());
            Ok(Some(PathGeometry { commands }))
        }
        NodeKind::Rect(rect) => rectangle_path(*rect).map(Some),
        NodeKind::Circle(circle) => ellipse_path(circle.center, circle.radius, circle.radius),
        NodeKind::Ellipse(ellipse) => {
            ellipse_path(ellipse.center, ellipse.radius_x, ellipse.radius_y)
        }
        NodeKind::Line(line) => path_from_points(&[line.start, line.end], false),
        NodeKind::Polyline { points } => path_from_points(points, false),
        NodeKind::Polygon { points } => path_from_points(points, true),
        NodeKind::Text(_) | NodeKind::Group { .. } | NodeKind::OpaqueSvg(_) => Ok(None),
    }
}

fn path_from_points(points: &[Point], closed: bool) -> Result<Option<PathGeometry>> {
    let Some(first) = points.first().copied() else {
        return Ok(None);
    };
    let command_count = points
        .len()
        .checked_add(usize::from(closed))
        .ok_or(VectorError::TooManyPathCommands)?;
    if command_count > crate::MAX_PATH_COMMANDS {
        return Err(VectorError::TooManyPathCommands);
    }
    let mut commands = Vec::new();
    commands
        .try_reserve(command_count)
        .map_err(|_| VectorError::AllocationFailed)?;
    commands.push(PathCommand::MoveTo(first));
    for point in points.iter().skip(1) {
        commands.push(PathCommand::LineTo(*point));
    }
    if closed {
        commands.push(PathCommand::Close);
    }
    Ok(Some(PathGeometry { commands }))
}

fn rectangle_path(rect: crate::RectGeometry) -> Result<PathGeometry> {
    let left = rect.x;
    let top = rect.y;
    let right = rect.x + rect.width;
    let bottom = rect.y + rect.height;
    let radius_x = rect.radius_x.min(rect.width * 0.5);
    let radius_y = rect.radius_y.min(rect.height * 0.5);
    let rounded = radius_x > 0.0 && radius_y > 0.0;
    let mut commands = Vec::new();
    commands
        .try_reserve(if rounded { 10 } else { 5 })
        .map_err(|_| VectorError::AllocationFailed)?;
    if !rounded {
        commands.push(PathCommand::MoveTo(Point::new(left, top)));
        commands.push(PathCommand::LineTo(Point::new(right, top)));
        commands.push(PathCommand::LineTo(Point::new(right, bottom)));
        commands.push(PathCommand::LineTo(Point::new(left, bottom)));
        commands.push(PathCommand::Close);
    } else {
        commands.push(PathCommand::MoveTo(Point::new(left + radius_x, top)));
        commands.push(PathCommand::LineTo(Point::new(right - radius_x, top)));
        commands.push(PathCommand::ArcTo {
            radius_x,
            radius_y,
            rotation_degrees: 0.0,
            large_arc: false,
            sweep: true,
            to: Point::new(right, top + radius_y),
        });
        commands.push(PathCommand::LineTo(Point::new(right, bottom - radius_y)));
        commands.push(PathCommand::ArcTo {
            radius_x,
            radius_y,
            rotation_degrees: 0.0,
            large_arc: false,
            sweep: true,
            to: Point::new(right - radius_x, bottom),
        });
        commands.push(PathCommand::LineTo(Point::new(left + radius_x, bottom)));
        commands.push(PathCommand::ArcTo {
            radius_x,
            radius_y,
            rotation_degrees: 0.0,
            large_arc: false,
            sweep: true,
            to: Point::new(left, bottom - radius_y),
        });
        commands.push(PathCommand::LineTo(Point::new(left, top + radius_y)));
        commands.push(PathCommand::ArcTo {
            radius_x,
            radius_y,
            rotation_degrees: 0.0,
            large_arc: false,
            sweep: true,
            to: Point::new(left + radius_x, top),
        });
        commands.push(PathCommand::Close);
    }
    Ok(PathGeometry { commands })
}

fn ellipse_path(center: Point, radius_x: f64, radius_y: f64) -> Result<Option<PathGeometry>> {
    let mut commands = Vec::new();
    commands
        .try_reserve(4)
        .map_err(|_| VectorError::AllocationFailed)?;
    if radius_x == 0.0 || radius_y == 0.0 {
        let start = Point::new(center.x - radius_x, center.y - radius_y);
        let end = Point::new(center.x + radius_x, center.y + radius_y);
        commands.push(PathCommand::MoveTo(start));
        commands.push(PathCommand::LineTo(end));
    } else {
        let right = Point::new(center.x + radius_x, center.y);
        let left = Point::new(center.x - radius_x, center.y);
        commands.push(PathCommand::MoveTo(right));
        commands.push(PathCommand::ArcTo {
            radius_x,
            radius_y,
            rotation_degrees: 0.0,
            large_arc: false,
            sweep: true,
            to: left,
        });
        commands.push(PathCommand::ArcTo {
            radius_x,
            radius_y,
            rotation_degrees: 0.0,
            large_arc: false,
            sweep: true,
            to: right,
        });
        commands.push(PathCommand::Close);
    }
    Ok(Some(PathGeometry { commands }))
}

fn subpath_has_non_collinear_area(points: &[Point]) -> bool {
    let Some(origin) = points.first().copied() else {
        return false;
    };
    let Some(axis) = points.iter().copied().find(|point| *point != origin) else {
        return false;
    };

    points.iter().copied().any(|point| {
        // Scale before subtracting/multiplying: valid f64 coordinates can still
        // overflow a raw cross product and make a real area look degenerate.
        let scale = coordinate_scale(origin, axis, point);
        let origin_x = origin.x / scale;
        let origin_y = origin.y / scale;
        let axis_x = axis.x / scale;
        let axis_y = axis.y / scale;
        let point_x = point.x / scale;
        let point_y = point.y / scale;
        let cross =
            (axis_x - origin_x) * (point_y - origin_y) - (axis_y - origin_y) * (point_x - origin_x);
        cross.is_finite() && cross != 0.0
    })
}

fn path_contains_fill(
    subpaths: &[crate::FlattenedSubpath],
    point: Point,
    fill_rule: FillRule,
    tolerance: f64,
) -> Result<bool> {
    // Keep the exact-path API on the same overflow-safe edge and winding logic
    // as polygon fill testing. Degenerate open lines have no fill area, even
    // when tolerance is non-zero; they remain selectable through a stroke.
    let rings = subpaths.iter().filter_map(|subpath| {
        let points = &subpath.points;
        (points.len() >= 3 && subpath_has_non_collinear_area(points)).then_some(points.as_slice())
    });
    point_in_rings(rings, point, tolerance, fill_rule)
}

fn stroke_contains_point(
    subpaths: &[crate::FlattenedSubpath],
    point: Point,
    stroke: &StrokeStyle,
    tolerance: f64,
) -> Result<bool> {
    let radius = stroke.width * 0.5 + tolerance;
    if !radius.is_finite() {
        return Err(VectorError::InvalidStyle("stroke hit radius overflowed"));
    }

    // Accumulated path length is only needed when the stroke has a dash pattern.
    // Solid strokes can still be tested segment-by-segment even when the total
    // length of a very large path is not representable as f64.
    let is_dashed = !stroke.dash_array.is_empty();
    for subpath in subpaths {
        let mut path_distance = 0.0;
        for segment in subpath.points.windows(2) {
            let (distance, projection) = segment_distance(point, segment[0], segment[1])?;
            let length = (segment[1].x - segment[0].x).hypot(segment[1].y - segment[0].y);

            if distance <= radius {
                if !is_dashed {
                    return Ok(true);
                }
                let dash_distance = path_distance + projection * length;
                if !dash_distance.is_finite() {
                    return Err(VectorError::InvalidGeometry(
                        "stroke hit-test path distance overflowed",
                    ));
                }
                if dash_is_on(dash_distance, &stroke.dash_array)? {
                    return Ok(true);
                }
            }

            if is_dashed {
                path_distance += length;
                if !path_distance.is_finite() {
                    return Err(VectorError::InvalidGeometry(
                        "stroke hit-test path length overflowed",
                    ));
                }
            }
        }
    }
    Ok(false)
}

fn dash_is_on(distance: f64, dash_array: &[f64]) -> Result<bool> {
    if !distance.is_finite() {
        return Err(VectorError::InvalidGeometry(
            "stroke dash distance is non-finite",
        ));
    }
    if dash_array.is_empty() {
        return Ok(true);
    }
    let repeats = if dash_array.len().is_multiple_of(2) {
        1
    } else {
        2
    };
    let mut total = 0.0;
    for value in dash_array {
        total += *value;
    }
    if repeats == 2 {
        total *= 2.0;
    }
    if !total.is_finite() || total <= 0.0 {
        return Err(VectorError::InvalidStyle("stroke dash period overflowed"));
    }
    let mut position = distance.rem_euclid(total);
    for index in 0..dash_array.len() * repeats {
        let length = dash_array[index % dash_array.len()];
        if position < length {
            return Ok(index % 2 == 0);
        }
        position -= length;
    }
    Ok(true)
}

fn segment_distance(point: Point, start: Point, end: Point) -> Result<(f64, f64)> {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let length = dx.hypot(dy);
    if !length.is_finite() {
        return Err(VectorError::InvalidGeometry(
            "hit-test segment length overflowed",
        ));
    }
    if length <= f64::EPSILON {
        let distance = (point.x - start.x).hypot(point.y - start.y);
        if !distance.is_finite() {
            return Err(VectorError::InvalidGeometry("hit-test distance overflowed"));
        }
        return Ok((distance, 0.0));
    }
    let unit_x = dx / length;
    let unit_y = dy / length;
    let relative_x = point.x - start.x;
    let relative_y = point.y - start.y;
    let projection = (relative_x * unit_x + relative_y * unit_y) / length;
    if !projection.is_finite() {
        return Err(VectorError::InvalidGeometry(
            "hit-test projection overflowed",
        ));
    }
    let projection = projection.clamp(0.0, 1.0);
    let closest = Point::new(start.x + dx * projection, start.y + dy * projection);
    let distance = (point.x - closest.x).hypot(point.y - closest.y);
    if !distance.is_finite() {
        return Err(VectorError::InvalidGeometry("hit-test distance overflowed"));
    }
    Ok((distance, projection))
}

fn collect_hits(
    nodes: &[VectorNode],
    layer_id: VectorLayerId,
    parent: AffineTransform,
    point: Point,
    tolerance: f64,
    hits: &mut Vec<VectorHit>,
) -> Result<()> {
    for node in nodes.iter().rev() {
        let bounds = world_bounds(node, parent)?;
        match &node.kind {
            NodeKind::Group { children } => {
                if bounds.is_some_and(|value| value.contains(point, tolerance)) {
                    collect_hits(
                        children,
                        layer_id,
                        node.transform.then(parent),
                        point,
                        tolerance,
                        hits,
                    )?;
                }
            }
            NodeKind::OpaqueSvg(_) => {}
            _ => {
                if let Some(bounds) = bounds.filter(|value| value.contains(point, tolerance)) {
                    hits.try_reserve(1)
                        .map_err(|_| VectorError::AllocationFailed)?;
                    hits.push(VectorHit {
                        layer_id,
                        node_id: node.id,
                        bounds,
                    });
                }
            }
        }
    }
    Ok(())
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

fn find_parent(nodes: &[VectorNode], id: NodeId, parent: Option<NodeId>) -> Option<Option<NodeId>> {
    for node in nodes {
        if node.id == id {
            return Some(parent);
        }
        if let NodeKind::Group { children } = &node.kind
            && let Some(found) = find_parent(children, id, Some(node.id))
        {
            return Some(found);
        }
    }
    None
}

fn siblings(nodes: &[VectorNode], parent: Option<NodeId>) -> Option<&[VectorNode]> {
    match parent {
        None => Some(nodes),
        Some(parent_id) => match &find_node(nodes, parent_id)?.kind {
            NodeKind::Group { children } => Some(children),
            _ => None,
        },
    }
}

fn siblings_mut(
    nodes: &mut Vec<VectorNode>,
    parent: Option<NodeId>,
) -> Option<&mut Vec<VectorNode>> {
    match parent {
        None => Some(nodes),
        Some(parent_id) => match &mut find_node_mut(nodes, parent_id)?.kind {
            NodeKind::Group { children } => Some(children),
            _ => None,
        },
    }
}

fn contains_node(root: &VectorNode, target: NodeId) -> bool {
    if root.id == target {
        return true;
    }
    match &root.kind {
        NodeKind::Group { children } => children.iter().any(|child| contains_node(child, target)),
        _ => false,
    }
}

pub(super) fn node_height(node: &VectorNode) -> usize {
    match &node.kind {
        NodeKind::Group { children } => 1 + children.iter().map(node_height).max().unwrap_or(0),
        _ => 1,
    }
}

pub(super) fn node_depth(nodes: &[VectorNode], target: NodeId, depth: usize) -> Option<usize> {
    for node in nodes {
        if node.id == target {
            return Some(depth);
        }
        if let NodeKind::Group { children } = &node.kind
            && let Some(found) = node_depth(children, target, depth + 1)
        {
            return Some(found);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CircleGeometry, Color, FillRule, PathCommand, PathGeometry, RectGeometry, StrokeCap,
        StrokeJoin, StrokeStyle,
    };
    use core_model::CanvasSize;

    fn document() -> VectorDocument {
        VectorDocument::new("Editing", CanvasSize::new(512, 512).expect("canvas"))
            .expect("document")
    }

    fn rectangle(document: &mut VectorDocument, x: f64, y: f64) -> VectorNode {
        let id = document.allocate_node_id().expect("node ID");
        VectorNode::new(
            id,
            NodeKind::Rect(RectGeometry {
                x,
                y,
                width: 30.0,
                height: 20.0,
                radius_x: 0.0,
                radius_y: 0.0,
            }),
        )
    }

    fn group(document: &mut VectorDocument, children: Vec<VectorNode>) -> VectorNode {
        let id = document.allocate_node_id().expect("group ID");
        VectorNode::new(id, NodeKind::Group { children })
    }

    #[test]
    fn world_bounds_compose_nested_transforms() {
        let mut document = document();
        let layer = document.layers()[0].id();
        let child = rectangle(&mut document, 2.0, 3.0)
            .with_transform(AffineTransform::new(2.0, 0.0, 0.0, 2.0, 5.0, 7.0))
            .expect("child transform");
        let child_id = child.id;
        let parent = group(&mut document, vec![child])
            .with_transform(AffineTransform::new(1.0, 0.0, 0.0, 1.0, 11.0, 13.0))
            .expect("group transform");
        document.add_node(layer, 0, parent).expect("insert group");
        let bounds = document.node_bounds(layer, child_id).unwrap().unwrap();
        assert_eq!(bounds.min(), Point::new(20.0, 26.0));
        assert_eq!(bounds.max(), Point::new(80.0, 66.0));
    }

    #[test]
    fn exact_hit_test_obeys_even_odd_and_nonzero_fill_rules() {
        let mut document = document();
        let layer = document.layers()[0].id();
        let id = document.allocate_node_id().unwrap();
        let path = PathGeometry {
            commands: vec![
                PathCommand::MoveTo(Point::new(0.0, 0.0)),
                PathCommand::LineTo(Point::new(100.0, 0.0)),
                PathCommand::LineTo(Point::new(100.0, 100.0)),
                PathCommand::LineTo(Point::new(0.0, 100.0)),
                PathCommand::Close,
                PathCommand::MoveTo(Point::new(25.0, 25.0)),
                PathCommand::LineTo(Point::new(75.0, 25.0)),
                PathCommand::LineTo(Point::new(75.0, 75.0)),
                PathCommand::LineTo(Point::new(25.0, 75.0)),
                PathCommand::Close,
            ],
        };
        let mut node = VectorNode::new(id, NodeKind::Path(path));
        node.style.fill_rule = FillRule::EvenOdd;
        document.add_node(layer, 0, node).unwrap();

        let options = HitTestOptions::new(0.0, 0.1);
        assert_eq!(
            document
                .hit_test(Point::new(10.0, 10.0), options)
                .unwrap()
                .len(),
            1
        );
        assert!(
            document
                .hit_test(Point::new(50.0, 50.0), options)
                .unwrap()
                .is_empty()
        );

        let mut style = find_node(&document.layers[0].nodes, id)
            .unwrap()
            .style
            .clone();
        style.fill_rule = FillRule::NonZero;
        document.set_node_style(layer, id, style).unwrap();
        assert_eq!(
            document
                .hit_test(Point::new(50.0, 50.0), options)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn exact_hit_test_uses_stroke_width_tolerance_and_dash_intervals() {
        let mut document = document();
        let layer = document.layers()[0].id();
        let id = document.allocate_node_id().unwrap();
        let node = VectorNode::new(
            id,
            NodeKind::Line(crate::LineGeometry {
                start: Point::new(10.0, 10.0),
                end: Point::new(50.0, 10.0),
            }),
        );
        document.add_node(layer, 0, node).unwrap();
        document
            .set_node_style(
                layer,
                id,
                NodeStyle {
                    fill: None,
                    stroke: Some(StrokeStyle {
                        color: Color::BLACK,
                        width: 4.0,
                        cap: crate::StrokeCap::Butt,
                        join: crate::StrokeJoin::Bevel,
                        miter_limit: 4.0,
                        dash_array: vec![5.0, 5.0],
                    }),
                    fill_rule: FillRule::NonZero,
                },
            )
            .unwrap();
        let options = HitTestOptions::new(0.6, 0.1);
        assert_eq!(
            document
                .hit_test(Point::new(12.0, 12.5), options)
                .unwrap()
                .len(),
            1
        );
        assert!(
            document
                .hit_test(Point::new(17.0, 10.0), options)
                .unwrap()
                .is_empty()
        );
        assert!(
            document
                .hit_test(Point::new(12.0, 13.0), options)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn exact_hit_test_composes_group_transforms_and_rejects_bad_tolerances() {
        let mut document = document();
        let layer = document.layers()[0].id();
        let child = rectangle(&mut document, 0.0, 0.0)
            .with_transform(AffineTransform::new(2.0, 0.0, 0.0, 2.0, 5.0, 7.0))
            .unwrap();
        let child_id = child.id;
        let parent = group(&mut document, vec![child])
            .with_transform(AffineTransform::new(1.0, 0.0, 0.0, 1.0, 11.0, 13.0))
            .unwrap();
        document.add_node(layer, 0, parent).unwrap();

        assert_eq!(
            document
                .hit_test(Point::new(30.0, 30.0), HitTestOptions::default())
                .unwrap()
                .first()
                .map(|hit| hit.node_id()),
            Some(child_id)
        );
        assert!(
            document
                .hit_test(Point::new(30.0, 30.0), HitTestOptions::new(-1.0, 0.1))
                .is_err()
        );
    }

    #[test]
    fn hit_test_returns_topmost_candidates_and_selection_tracks_stable_ids() {
        let mut document = document();
        let layer = document.layers()[0].id();
        let bottom = rectangle(&mut document, 0.0, 0.0);
        let bottom_id = bottom.id;
        let top = rectangle(&mut document, 10.0, 5.0);
        let top_id = top.id;
        document.add_node(layer, 0, bottom).expect("bottom");
        document.add_node(layer, 1, top).expect("top");
        let hits = document
            .hit_test_bounds(Point::new(15.0, 10.0), 0.0)
            .unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].node_id(), top_id);
        assert_eq!(hits[1].node_id(), bottom_id);

        let mut selection = VectorSelection::default();
        assert_eq!(
            selection
                .select_at(&document, Point::new(15.0, 10.0), 0.0)
                .unwrap(),
            Some(SelectionTarget::new(layer, top_id))
        );
        document
            .remove_node(layer, top_id)
            .expect("remove selected node");
        assert!(!selection.retain_valid(&document));
        assert_eq!(selection.target(), None);
    }

    #[test]
    fn reparenting_preserves_ids_and_rejects_cycles() {
        let mut document = document();
        let layer = document.layers()[0].id();
        let a = rectangle(&mut document, 0.0, 0.0);
        let a_id = a.id;
        let b = rectangle(&mut document, 40.0, 0.0);
        let group_id = document.allocate_node_id().unwrap();
        let group_node = VectorNode::new(group_id, NodeKind::Group { children: vec![] });
        document.add_node(layer, 0, a).unwrap();
        document.add_node(layer, 1, b).unwrap();
        document.add_node(layer, 2, group_node).unwrap();

        document.move_node(layer, a_id, Some(group_id), 0).unwrap();
        let group_node = find_node(&document.layers()[0].nodes, group_id).unwrap();
        let NodeKind::Group { children } = &group_node.kind else {
            unreachable!()
        };
        assert_eq!(children[0].id, a_id);
        assert!(matches!(
            document.move_node(layer, group_id, Some(a_id), 0),
            Err(VectorError::InvalidGeometry(_))
        ));
        assert_eq!(document.node_count(), 3);
        assert_eq!(document.validate(), Ok(()));
    }

    #[test]
    fn moving_between_groups_preserves_order_and_registry() {
        let mut document = document();
        let layer = document.layers()[0].id();
        let a = rectangle(&mut document, 0.0, 0.0);
        let a_id = a.id;
        let b = rectangle(&mut document, 40.0, 0.0);
        let b_id = b.id;
        let first_id = document.allocate_node_id().unwrap();
        let second_id = document.allocate_node_id().unwrap();
        document
            .add_node(
                layer,
                0,
                VectorNode::new(
                    first_id,
                    NodeKind::Group {
                        children: vec![a, b],
                    },
                ),
            )
            .unwrap();
        document
            .add_node(
                layer,
                1,
                VectorNode::new(second_id, NodeKind::Group { children: vec![] }),
            )
            .unwrap();
        document.move_node(layer, a_id, Some(second_id), 0).unwrap();

        let first = find_node(&document.layers()[0].nodes, first_id).unwrap();
        let second = find_node(&document.layers()[0].nodes, second_id).unwrap();
        let NodeKind::Group { children: left } = &first.kind else {
            unreachable!()
        };
        let NodeKind::Group { children: right } = &second.kind else {
            unreachable!()
        };
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, b_id);
        assert_eq!(right.len(), 1);
        assert_eq!(right[0].id, a_id);
        assert_eq!(document.validate(), Ok(()));
    }

    #[test]
    fn z_order_moves_nodes_without_changing_their_ids() {
        let mut document = document();
        let layer = document.layers()[0].id();
        let a = rectangle(&mut document, 0.0, 0.0);
        let a_id = a.id;
        let b = rectangle(&mut document, 40.0, 0.0);
        let b_id = b.id;
        let c = rectangle(&mut document, 80.0, 0.0);
        let c_id = c.id;
        document.add_node(layer, 0, a).unwrap();
        document.add_node(layer, 1, b).unwrap();
        document.add_node(layer, 2, c).unwrap();
        document.move_node(layer, c_id, None, 0).unwrap();
        assert_eq!(
            document.layers()[0]
                .nodes()
                .iter()
                .map(VectorNode::id)
                .collect::<Vec<_>>(),
            vec![c_id, a_id, b_id]
        );
        assert_eq!(document.validate(), Ok(()));
    }

    #[test]
    fn style_and_geometry_updates_validate_before_mutation() {
        let mut document = document();
        let layer = document.layers()[0].id();
        let node = rectangle(&mut document, 1.0, 2.0);
        let id = node.id;
        document.add_node(layer, 0, node).unwrap();

        let style = NodeStyle {
            fill: Some(Color::rgba(255, 0, 0, 255)),
            stroke: Some(StrokeStyle {
                color: Color::BLACK,
                width: 2.0,
                cap: StrokeCap::Round,
                join: StrokeJoin::Bevel,
                miter_limit: 4.0,
                dash_array: vec![3.0, 2.0],
            }),
            fill_rule: FillRule::EvenOdd,
        };
        document.set_node_style(layer, id, style.clone()).unwrap();
        let invalid_style = NodeStyle {
            fill: None,
            stroke: Some(StrokeStyle {
                width: f64::NAN,
                ..style.stroke.clone().unwrap()
            }),
            fill_rule: FillRule::NonZero,
        };
        assert!(document.set_node_style(layer, id, invalid_style).is_err());
        assert_eq!(
            find_node(&document.layers()[0].nodes, id).unwrap().style,
            style
        );

        document
            .set_node_geometry(
                layer,
                id,
                NodeKind::Circle(CircleGeometry {
                    center: Point::new(20.0, 20.0),
                    radius: 5.0,
                }),
            )
            .unwrap();
        let updated = find_node(&document.layers()[0].nodes, id).unwrap();
        assert_eq!(updated.id, id);
        assert!(matches!(&updated.kind, NodeKind::Circle(_)));
        assert_eq!(document.validate(), Ok(()));
    }

    #[test]
    fn invalid_geometry_and_locked_layers_leave_scene_unchanged() {
        let mut document = document();
        let layer = document.layers()[0].id();
        let node = rectangle(&mut document, 1.0, 2.0);
        let id = node.id;
        document.add_node(layer, 0, node).unwrap();
        assert!(
            document
                .set_node_geometry(
                    layer,
                    id,
                    NodeKind::Circle(CircleGeometry {
                        center: Point::new(f64::NAN, 1.0),
                        radius: 4.0,
                    })
                )
                .is_err()
        );
        assert!(matches!(
            &find_node(&document.layers()[0].nodes, id).unwrap().kind,
            NodeKind::Rect(_)
        ));
        document.set_layer_locked(layer, true).unwrap();
        assert_eq!(
            document.move_node(layer, id, None, 0),
            Err(VectorError::LayerLocked)
        );
        assert_eq!(document.validate(), Ok(()));
    }

    #[test]
    fn path_bounds_include_the_cubic_control_hull() {
        let mut document = document();
        let layer = document.layers()[0].id();
        let id = document.allocate_node_id().unwrap();
        let path = PathGeometry {
            commands: vec![
                PathCommand::MoveTo(Point::new(0.0, 0.0)),
                PathCommand::CubicTo {
                    control1: Point::new(10.0, 20.0),
                    control2: Point::new(20.0, 20.0),
                    to: Point::new(30.0, 0.0),
                },
            ],
        };
        document
            .add_node(layer, 0, VectorNode::new(id, NodeKind::Path(path)))
            .unwrap();
        let bounds = document.node_bounds(layer, id).unwrap().unwrap();
        assert_eq!(bounds.min(), Point::new(0.0, 0.0));
        assert_eq!(bounds.max(), Point::new(30.0, 20.0));
    }

    #[test]
    fn invalid_tolerance_and_transform_overflow_are_rejected() {
        let mut document = document();
        let layer = document.layers()[0].id();
        let node = rectangle(&mut document, 0.0, 0.0)
            .with_transform(AffineTransform::new(f64::MAX, 0.0, 0.0, f64::MAX, 0.0, 0.0))
            .unwrap();
        let id = node.id;
        document.add_node(layer, 0, node).unwrap();
        assert!(document.node_bounds(layer, id).is_err());
        assert!(
            document
                .hit_test_bounds(Point::new(1.0, 1.0), f64::NAN)
                .is_err()
        );
    }

    #[test]
    fn reparenting_cannot_exceed_the_configured_tree_depth() {
        let mut document = document();
        let layer = document.layers()[0].id();
        let leaf = rectangle(&mut document, 0.0, 0.0);
        let leaf_id = leaf.id;
        let mut deepest = VectorNode::new(
            document.allocate_node_id().unwrap(),
            NodeKind::Group { children: vec![] },
        );
        let deepest_id = deepest.id;
        for _ in 0..(MAX_GROUP_DEPTH - 1) {
            deepest = group(&mut document, vec![deepest]);
        }
        document.add_node(layer, 0, deepest).unwrap();
        document.add_node(layer, 1, leaf).unwrap();
        assert_eq!(
            document.move_node(layer, leaf_id, Some(deepest_id), 0),
            Err(VectorError::TreeTooDeep)
        );
        assert_eq!(document.validate(), Ok(()));
    }
    #[test]
    fn miter_stroke_bounds_include_the_configured_miter_extension() {
        let mut document = document();
        let layer = document.layers()[0].id();
        let node = rectangle(&mut document, 10.0, 20.0)
            .with_style(NodeStyle {
                fill: None,
                stroke: Some(StrokeStyle {
                    color: Color::BLACK,
                    width: 4.0,
                    cap: StrokeCap::Butt,
                    join: StrokeJoin::Miter,
                    miter_limit: 3.0,
                    dash_array: Vec::new(),
                }),
                fill_rule: FillRule::NonZero,
            })
            .expect("valid stroke style");
        let id = node.id;
        document.add_node(layer, 0, node).expect("insert rectangle");

        let bounds = document.node_bounds(layer, id).unwrap().unwrap();
        assert_eq!(bounds.min(), Point::new(4.0, 14.0));
        assert_eq!(bounds.max(), Point::new(46.0, 46.0));
    }

    #[test]
    fn dashed_stroke_rejects_cumulative_path_distance_overflow() {
        let subpaths = [crate::FlattenedSubpath {
            points: vec![
                Point::new(1.0e307, 1.0e307),
                Point::new(9.0e307, 1.0e307),
                Point::new(9.0e307, 9.0e307),
                Point::new(1.0e307, 9.0e307),
                Point::new(1.0e307, 1.0e307),
                Point::new(0.0, 0.0),
            ],
            closed: false,
        }];
        let stroke = |dash_array| StrokeStyle {
            color: Color::BLACK,
            width: 2.0,
            cap: StrokeCap::Butt,
            join: StrokeJoin::Miter,
            miter_limit: 4.0,
            dash_array,
        };

        // Solid strokes do not depend on the accumulated path distance.
        assert!(
            stroke_contains_point(&subpaths, Point::new(0.0, 0.0), &stroke(Vec::new()), 0.0)
                .expect("solid stroke hit test should remain valid")
        );

        // The total distance of the finite segments exceeds f64::MAX.
        assert!(matches!(
            stroke_contains_point(
                &subpaths,
                Point::new(0.0, 0.0),
                &stroke(vec![1.0, 1.0]),
                0.0,
            ),
            Err(VectorError::InvalidGeometry(_))
        ));
        assert!(matches!(
            dash_is_on(f64::INFINITY, &[1.0, 1.0]),
            Err(VectorError::InvalidGeometry(_))
        ));
    }
}
