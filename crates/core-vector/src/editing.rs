//! Vector scene editing, conservative geometry bounds and broad-phase selection.
//!
//! Hit testing in this module intentionally returns AABB candidates. Exact fill/stroke
//! evaluation is a renderer-owned narrow phase and is kept out of this model crate.

use crate::{
    AffineTransform, MAX_GROUP_DEPTH, NodeId, NodeKind, NodeStyle, Point, Result, VectorDocument,
    VectorError, VectorLayerId, VectorNode, find_node_mut, remove_node_from, validate_node_shallow,
    validate_point,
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
        if [min_x, min_y, max_x, max_y].iter().any(|v| !v.is_finite())
            || min_x > max_x
            || min_y > max_y
        {
            return Err(VectorError::InvalidGeometry(
                "bounds are non-finite or inverted",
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

/// Maximum number of points produced by one bounded path-flattening operation.
pub const MAX_FLATTENED_PATH_POINTS: usize = 65_536;
/// Maximum recursive subdivision depth for quadratic and cubic Bézier curves.
pub const MAX_PATH_FLATTEN_DEPTH: usize = 16;

/// One flattened path subpath. Closed contours omit a duplicate copy of the first point.
#[derive(Debug, Clone, PartialEq)]
pub struct FlattenedSubpath {
    points: Vec<Point>,
    closed: bool,
}

impl FlattenedSubpath {
    pub fn points(&self) -> &[Point] {
        &self.points
    }

    pub const fn is_closed(&self) -> bool {
        self.closed
    }
}

impl crate::PathGeometry {
    /// Flattens this path deterministically into line segments.
    ///
    /// The positive local-space tolerance controls recursive curve subdivision.
    /// The result is bounded by MAX_FLATTENED_PATH_POINTS. Reaching the depth or
    /// point limit before meeting tolerance returns TooManyVectorPoints.
    pub fn flatten(&self, tolerance: f64) -> Result<Vec<FlattenedSubpath>> {
        if !tolerance.is_finite() || tolerance <= 0.0 {
            return Err(VectorError::InvalidGeometry(
                "path flatten tolerance must be finite and positive",
            ));
        }
        self.validate()?;

        let mut output = Vec::new();
        let mut points = Vec::new();
        let mut total_points = 0usize;
        let mut current = None;
        let mut start = None;
        let mut closed = false;

        for command in &self.commands {
            match command {
                crate::PathCommand::MoveTo(point) => {
                    finish_subpath(&mut output, &mut points, &mut closed)?;
                    push_flat_point(&mut points, &mut total_points, *point)?;
                    current = Some(*point);
                    start = Some(*point);
                }
                crate::PathCommand::LineTo(to) => {
                    start_open_subpath_after_close(
                        &mut output,
                        &mut points,
                        &mut total_points,
                        &mut current,
                        &mut closed,
                    )?;
                    push_flat_point(&mut points, &mut total_points, *to)?;
                    current = Some(*to);
                }
                crate::PathCommand::QuadTo { control, to } => {
                    start_open_subpath_after_close(
                        &mut output,
                        &mut points,
                        &mut total_points,
                        &mut current,
                        &mut closed,
                    )?;
                    let from = current.ok_or(VectorError::InvalidGeometry(
                        "quadratic curve has no current point",
                    ))?;
                    flatten_quadratic(
                        from,
                        *control,
                        *to,
                        tolerance,
                        0,
                        &mut points,
                        &mut total_points,
                    )?;
                    current = Some(*to);
                }
                crate::PathCommand::CubicTo {
                    control1,
                    control2,
                    to,
                } => {
                    start_open_subpath_after_close(
                        &mut output,
                        &mut points,
                        &mut total_points,
                        &mut current,
                        &mut closed,
                    )?;
                    let from = current.ok_or(VectorError::InvalidGeometry(
                        "cubic curve has no current point",
                    ))?;
                    flatten_cubic(
                        from,
                        *control1,
                        *control2,
                        *to,
                        tolerance,
                        0,
                        &mut points,
                        &mut total_points,
                    )?;
                    current = Some(*to);
                }
                crate::PathCommand::ArcTo {
                    radius_x,
                    radius_y,
                    rotation_degrees,
                    large_arc,
                    sweep,
                    to,
                } => {
                    start_open_subpath_after_close(
                        &mut output,
                        &mut points,
                        &mut total_points,
                        &mut current,
                        &mut closed,
                    )?;
                    let from = current.ok_or(VectorError::InvalidGeometry(
                        "arc has no current point",
                    ))?;
                    flatten_arc(
                        from,
                        *radius_x,
                        *radius_y,
                        *rotation_degrees,
                        *large_arc,
                        *sweep,
                        *to,
                        tolerance,
                        &mut points,
                        &mut total_points,
                    )?;
                    current = Some(*to);
                }
                crate::PathCommand::Close => {
                    if !points.is_empty() {
                        closed = true;
                        current = start;
                    }
                }
            }
        }

        finish_subpath(&mut output, &mut points, &mut closed)?;
        Ok(output)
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
}

fn push_flat_point(
    points: &mut Vec<Point>,
    total_points: &mut usize,
    point: Point,
) -> Result<()> {
    validate_point(point)?;
    if points
        .last()
        .is_some_and(|previous| previous.x == point.x && previous.y == point.y)
    {
        return Ok(());
    }
    if *total_points >= MAX_FLATTENED_PATH_POINTS {
        return Err(VectorError::TooManyVectorPoints);
    }
    points
        .try_reserve(1)
        .map_err(|_| VectorError::AllocationFailed)?;
    points.push(point);
    *total_points += 1;
    Ok(())
}

fn finish_subpath(
    output: &mut Vec<FlattenedSubpath>,
    points: &mut Vec<Point>,
    closed: &mut bool,
) -> Result<()> {
    if points.is_empty() {
        *closed = false;
        return Ok(());
    }
    output
        .try_reserve(1)
        .map_err(|_| VectorError::AllocationFailed)?;
    output.push(FlattenedSubpath {
        points: core::mem::take(points),
        closed: *closed,
    });
    *closed = false;
    Ok(())
}

fn start_open_subpath_after_close(
    output: &mut Vec<FlattenedSubpath>,
    points: &mut Vec<Point>,
    total_points: &mut usize,
    current: &mut Option<Point>,
    closed: &mut bool,
) -> Result<()> {
    if *closed {
        finish_subpath(output, points, closed)?;
        if let Some(point) = *current {
            push_flat_point(points, total_points, point)?;
        }
    }
    Ok(())
}

fn midpoint(a: Point, b: Point) -> Point {
    Point::new(a.x * 0.5 + b.x * 0.5, a.y * 0.5 + b.y * 0.5)
}

fn point_line_distance(point: Point, start: Point, end: Point) -> f64 {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let length = dx.hypot(dy);
    if !length.is_finite() {
        return f64::INFINITY;
    }
    if length <= f64::EPSILON {
        return (point.x - start.x).hypot(point.y - start.y);
    }

    let relative_x = point.x - start.x;
    let relative_y = point.y - start.y;
    if !relative_x.is_finite() || !relative_y.is_finite() {
        return f64::INFINITY;
    }
    let unit_x = dx / length;
    let unit_y = dy / length;
    let projection = relative_x * unit_x + relative_y * unit_y;
    if !projection.is_finite() {
        return f64::INFINITY;
    }
    if projection <= 0.0 {
        return relative_x.hypot(relative_y);
    }
    if projection >= length {
        return (point.x - end.x).hypot(point.y - end.y);
    }
    (relative_x * unit_y - relative_y * unit_x).abs()
}

fn flatten_quadratic(
    start: Point,
    control: Point,
    end: Point,
    tolerance: f64,
    depth: usize,
    points: &mut Vec<Point>,
    total_points: &mut usize,
) -> Result<()> {
    let chord_length = (end.x - start.x).hypot(end.y - start.y);
    let control_polygon_length = (control.x - start.x)
        .hypot(control.y - start.y)
        + (end.x - control.x).hypot(end.y - control.y);
    let flatness = point_line_distance(control, start, end)
        .max(((control_polygon_length - chord_length).max(0.0)) * 0.5);
    if flatness <= tolerance {
        return push_flat_point(points, total_points, end);
    }
    if depth >= MAX_PATH_FLATTEN_DEPTH {
        return Err(VectorError::TooManyVectorPoints);
    }

    let start_control = midpoint(start, control);
    let control_end = midpoint(control, end);
    let split = midpoint(start_control, control_end);
    flatten_quadratic(
        start,
        start_control,
        split,
        tolerance,
        depth + 1,
        points,
        total_points,
    )?;
    flatten_quadratic(
        split,
        control_end,
        end,
        tolerance,
        depth + 1,
        points,
        total_points,
    )
}

fn flatten_cubic(
    start: Point,
    control1: Point,
    control2: Point,
    end: Point,
    tolerance: f64,
    depth: usize,
    points: &mut Vec<Point>,
    total_points: &mut usize,
) -> Result<()> {
    let chord_length = (end.x - start.x).hypot(end.y - start.y);
    let control_polygon_length = (control1.x - start.x)
        .hypot(control1.y - start.y)
        + (control2.x - control1.x).hypot(control2.y - control1.y)
        + (end.x - control2.x).hypot(end.y - control2.y);
    let flatness = point_line_distance(control1, start, end)
        .max(point_line_distance(control2, start, end))
        .max(((control_polygon_length - chord_length).max(0.0)) / 3.0);
    if flatness <= tolerance {
        return push_flat_point(points, total_points, end);
    }
    if depth >= MAX_PATH_FLATTEN_DEPTH {
        return Err(VectorError::TooManyVectorPoints);
    }

    let p01 = midpoint(start, control1);
    let p12 = midpoint(control1, control2);
    let p23 = midpoint(control2, end);
    let p012 = midpoint(p01, p12);
    let p123 = midpoint(p12, p23);
    let split = midpoint(p012, p123);
    flatten_cubic(
        start,
        p01,
        p012,
        split,
        tolerance,
        depth + 1,
        points,
        total_points,
    )?;
    flatten_cubic(
        split,
        p123,
        p23,
        end,
        tolerance,
        depth + 1,
        points,
        total_points,
    )
}

#[allow(clippy::too_many_arguments)]
fn flatten_arc(
    start: Point,
    radius_x: f64,
    radius_y: f64,
    rotation_degrees: f64,
    large_arc: bool,
    sweep: bool,
    end: Point,
    tolerance: f64,
    points: &mut Vec<Point>,
    total_points: &mut usize,
) -> Result<()> {
    if start.x == end.x && start.y == end.y {
        return Ok(());
    }
    let mut rx = radius_x.abs();
    let mut ry = radius_y.abs();
    if rx == 0.0 || ry == 0.0 {
        return push_flat_point(points, total_points, end);
    }

    let phi = rotation_degrees.rem_euclid(360.0).to_radians();
    let cos_phi = phi.cos();
    let sin_phi = phi.sin();
    let half_dx = (start.x - end.x) * 0.5;
    let half_dy = (start.y - end.y) * 0.5;
    let x_prime = cos_phi * half_dx + sin_phi * half_dy;
    let y_prime = -sin_phi * half_dx + cos_phi * half_dy;

    let rx_sq = rx * rx;
    let ry_sq = ry * ry;
    let x_sq = x_prime * x_prime;
    let y_sq = y_prime * y_prime;
    let radii_scale = x_sq / rx_sq + y_sq / ry_sq;
    if !radii_scale.is_finite() {
        return Err(VectorError::InvalidGeometry("arc conversion overflowed"));
    }
    if radii_scale > 1.0 {
        let scale = radii_scale.sqrt();
        rx *= scale;
        ry *= scale;
    }

    let rx_sq = rx * rx;
    let ry_sq = ry * ry;
    let numerator = (rx_sq * ry_sq - rx_sq * y_sq - ry_sq * x_sq).max(0.0);
    let denominator = rx_sq * y_sq + ry_sq * x_sq;
    let sign = if large_arc == sweep { -1.0 } else { 1.0 };
    let coefficient = if denominator <= f64::EPSILON {
        0.0
    } else {
        sign * (numerator / denominator).sqrt()
    };
    let center_x_prime = coefficient * (rx * y_prime / ry);
    let center_y_prime = coefficient * (-ry * x_prime / rx);
    let center = Point::new(
        cos_phi * center_x_prime - sin_phi * center_y_prime
            + (start.x + end.x) * 0.5,
        sin_phi * center_x_prime + cos_phi * center_y_prime
            + (start.y + end.y) * 0.5,
    );
    if !center.is_finite() {
        return Err(VectorError::InvalidGeometry("arc center is non-finite"));
    }

    let ux = (x_prime - center_x_prime) / rx;
    let uy = (y_prime - center_y_prime) / ry;
    let vx = (-x_prime - center_x_prime) / rx;
    let vy = (-y_prime - center_y_prime) / ry;
    let start_angle = uy.atan2(ux);
    let mut delta = (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
    if !sweep && delta > 0.0 {
        delta -= core::f64::consts::TAU;
    } else if sweep && delta < 0.0 {
        delta += core::f64::consts::TAU;
    }

    let max_radius = rx.max(ry);
    let ratio = (tolerance / max_radius).clamp(0.0, 2.0);
    let max_step = (2.0 * (1.0 - ratio).acos()).min(core::f64::consts::FRAC_PI_2);
    if !max_step.is_finite() || max_step <= f64::EPSILON {
        return Err(VectorError::TooManyVectorPoints);
    }
    let required = (delta.abs() / max_step).ceil().max(1.0);
    if !required.is_finite() || required > MAX_FLATTENED_PATH_POINTS as f64 {
        return Err(VectorError::TooManyVectorPoints);
    }
    let segments = required as usize;
    points
        .try_reserve(segments)
        .map_err(|_| VectorError::AllocationFailed)?;
    for index in 1..=segments {
        let fraction = index as f64 / segments as f64;
        let angle = start_angle + delta * fraction;
        let ellipse_x = rx * angle.cos();
        let ellipse_y = ry * angle.sin();
        let point = if index == segments {
            end
        } else {
            Point::new(
                center.x + cos_phi * ellipse_x - sin_phi * ellipse_y,
                center.y + sin_phi * ellipse_x + cos_phi * ellipse_y,
            )
        };
        push_flat_point(points, total_points, point)?;
    }
    Ok(())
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

fn node_height(node: &VectorNode) -> usize {
    match &node.kind {
        NodeKind::Group { children } => 1 + children.iter().map(node_height).max().unwrap_or(0),
        _ => 1,
    }
}

fn node_depth(nodes: &[VectorNode], target: NodeId, depth: usize) -> Option<usize> {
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
    fn path_flattening_preserves_endpoints_and_subpath_closure() {
        let path = PathGeometry {
            commands: vec![
                PathCommand::MoveTo(Point::new(0.0, 0.0)),
                PathCommand::QuadTo {
                    control: Point::new(10.0, 20.0),
                    to: Point::new(20.0, 0.0),
                },
                PathCommand::Close,
                PathCommand::MoveTo(Point::new(30.0, 0.0)),
                PathCommand::CubicTo {
                    control1: Point::new(35.0, 15.0),
                    control2: Point::new(45.0, 15.0),
                    to: Point::new(50.0, 0.0),
                },
            ],
        };
        let flattened = path.flatten(0.25).unwrap();
        assert_eq!(flattened.len(), 2);
        assert!(flattened[0].is_closed());
        assert!(!flattened[1].is_closed());
        assert_eq!(flattened[0].points().first(), Some(&Point::new(0.0, 0.0)));
        assert_eq!(flattened[0].points().last(), Some(&Point::new(20.0, 0.0)));
        assert_eq!(flattened[1].points().first(), Some(&Point::new(30.0, 0.0)));
        assert_eq!(flattened[1].points().last(), Some(&Point::new(50.0, 0.0)));
        assert!(flattened[0].points().len() > 2);
        assert!(flattened[1].points().len() > 2);
    }

    #[test]
    fn path_flattening_subdivides_collinear_curves_with_reversing_controls() {
        let path = PathGeometry {
            commands: vec![
                PathCommand::MoveTo(Point::new(0.0, 0.0)),
                PathCommand::CubicTo {
                    control1: Point::new(8.0, 0.0),
                    control2: Point::new(2.0, 0.0),
                    to: Point::new(10.0, 0.0),
                },
            ],
        };
        let flattened = path.flatten(0.1).unwrap();
        assert!(flattened[0].points().len() > 2);
        assert_eq!(flattened[0].points().first(), Some(&Point::new(0.0, 0.0)));
        assert_eq!(flattened[0].points().last(), Some(&Point::new(10.0, 0.0)));
    }

    #[test]
    fn path_flattening_handles_svg_arcs_and_zero_radii() {
        let arc = PathGeometry {
            commands: vec![
                PathCommand::MoveTo(Point::new(10.0, 0.0)),
                PathCommand::ArcTo {
                    radius_x: 10.0,
                    radius_y: 10.0,
                    rotation_degrees: 0.0,
                    large_arc: false,
                    sweep: true,
                    to: Point::new(0.0, 10.0),
                },
            ],
        };
        let flattened = arc.flatten(0.1).unwrap();
        assert_eq!(flattened.len(), 1);
        assert_eq!(flattened[0].points().first(), Some(&Point::new(10.0, 0.0)));
        assert_eq!(flattened[0].points().last(), Some(&Point::new(0.0, 10.0)));
        assert!(flattened[0].points().len() > 2);

        let line_arc = PathGeometry {
            commands: vec![
                PathCommand::MoveTo(Point::new(1.0, 2.0)),
                PathCommand::ArcTo {
                    radius_x: 0.0,
                    radius_y: 4.0,
                    rotation_degrees: 0.0,
                    large_arc: false,
                    sweep: false,
                    to: Point::new(8.0, 9.0),
                },
            ],
        };
        assert_eq!(
            line_arc.flatten(0.5).unwrap()[0].points(),
            &[Point::new(1.0, 2.0), Point::new(8.0, 9.0)]
        );
    }

    #[test]
    fn path_flattening_rejects_invalid_tolerance_and_bounded_work_overflow() {
        let path = PathGeometry {
            commands: vec![
                PathCommand::MoveTo(Point::new(0.0, 0.0)),
                PathCommand::CubicTo {
                    control1: Point::new(0.0, 1_000_000.0),
                    control2: Point::new(1_000_000.0, 1_000_000.0),
                    to: Point::new(1_000_000.0, 0.0),
                },
            ],
        };
        assert!(path.flatten(0.0).is_err());
        assert!(path.flatten(f64::NAN).is_err());
        assert!(matches!(
            path.flatten(f64::MIN_POSITIVE),
            Err(VectorError::TooManyVectorPoints)
        ));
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
}
