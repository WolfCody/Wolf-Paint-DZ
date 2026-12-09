//! Deterministic, resource-bounded path flattening.
//!
//! Curves use recursive De Casteljau subdivision in left-to-right order. SVG endpoint arcs
//! are converted to center parameterization and segmented with a conservative sagitta bound.
//! The result remains geometry-only; rendering and hit-testing consume it in later modules.

use crate::{MAX_VECTOR_POINTS, PathCommand, PathGeometry, Point, Result, VectorError};
use std::f64::consts::{PI, TAU};

const MAX_FLATTEN_DEPTH: u8 = 32;
const MAX_ARC_INPUT_ABS: f64 = 1.0e12;

#[derive(Debug, Clone, PartialEq)]
pub struct FlattenedSubpath {
    points: Vec<Point>,
    closed: bool,
}

impl FlattenedSubpath {
    pub fn points(&self) -> &[Point] { &self.points }
    pub const fn is_closed(&self) -> bool { self.closed }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FlattenedPath {
    subpaths: Vec<FlattenedSubpath>,
    segment_count: usize,
}

impl FlattenedPath {
    pub fn subpaths(&self) -> &[FlattenedSubpath] { &self.subpaths }
    pub const fn segment_count(&self) -> usize { self.segment_count }
}

impl PathGeometry {
    /// Flatten a path to line segments in local coordinates.
    ///
    /// Tolerance is the maximum permitted curve-to-polyline deviation in document units.
    /// Depth is limited to 1..=32 and max_segments is a hard cap including close-path edges.
    /// Closed subpaths do not repeat their first point; consumers connect last to first.
    pub fn flatten(
        &self,
        tolerance: f64,
        max_depth: u8,
        max_segments: usize,
    ) -> Result<FlattenedPath> {
        self.validate()?;
        if !tolerance.is_finite()
            || tolerance <= 0.0
            || !(1..=MAX_FLATTEN_DEPTH).contains(&max_depth)
            || max_segments == 0
            || max_segments > MAX_VECTOR_POINTS
        {
            return Err(VectorError::InvalidGeometry(
                "flatten tolerance, depth, or segment limit is outside supported bounds",
            ));
        }

        let mut builder = FlattenBuilder::new(max_segments);
        for command in &self.commands {
            match command {
                PathCommand::MoveTo(point) => builder.move_to(*point)?,
                PathCommand::LineTo(point) => builder.line_to(*point)?,
                PathCommand::QuadTo { control, to } => {
                    let start = builder.current.ok_or(VectorError::InvalidGeometry(
                        "quadratic curve has no current point",
                    ))?;
                    flatten_quadratic(
                        start, *control, *to, tolerance, 0, max_depth, &mut builder,
                    )?;
                }
                PathCommand::CubicTo { control1, control2, to } => {
                    let start = builder.current.ok_or(VectorError::InvalidGeometry(
                        "cubic curve has no current point",
                    ))?;
                    flatten_cubic(
                        start, *control1, *control2, *to, tolerance, 0, max_depth, &mut builder,
                    )?;
                }
                PathCommand::ArcTo {
                    radius_x, radius_y, rotation_degrees, large_arc, sweep, to,
                } => {
                    let start = builder.current.ok_or(VectorError::InvalidGeometry(
                        "arc has no current point",
                    ))?;
                    flatten_arc(
                        start, *radius_x, *radius_y, *rotation_degrees,
                        *large_arc, *sweep, *to, tolerance, &mut builder,
                    )?;
                }
                PathCommand::Close => builder.close()?,
            }
        }
        Ok(builder.finish())
    }
}

struct FlattenBuilder {
    path: FlattenedPath,
    current_index: Option<usize>,
    current: Option<Point>,
    start: Option<Point>,
    max_segments: usize,
}

impl FlattenBuilder {
    fn new(max_segments: usize) -> Self {
        Self {
            path: FlattenedPath { subpaths: Vec::new(), segment_count: 0 },
            current_index: None,
            current: None,
            start: None,
            max_segments,
        }
    }

    fn move_to(&mut self, point: Point) -> Result<()> {
        self.path.subpaths.try_reserve(1).map_err(|_| VectorError::AllocationFailed)?;
        let mut points = Vec::new();
        points.try_reserve(1).map_err(|_| VectorError::AllocationFailed)?;
        points.push(point);
        self.path.subpaths.push(FlattenedSubpath { points, closed: false });
        self.current_index = Some(self.path.subpaths.len() - 1);
        self.current = Some(point);
        self.start = Some(point);
        Ok(())
    }

    fn line_to(&mut self, point: Point) -> Result<()> {
        self.push_endpoint(point)
    }

    fn push_endpoint(&mut self, point: Point) -> Result<()> {
        let next_count = self.path.segment_count.checked_add(1)
            .ok_or(VectorError::TooManyVectorPoints)?;
        if next_count > self.max_segments {
            return Err(VectorError::TooManyVectorPoints);
        }
        let index = self.current_index.ok_or(VectorError::InvalidGeometry(
            "path segment has no active subpath",
        ))?;
        let subpath = self.path.subpaths.get_mut(index).ok_or(VectorError::InvalidGeometry(
            "flattened subpath index is inconsistent",
        ))?;
        subpath.points.try_reserve(1).map_err(|_| VectorError::AllocationFailed)?;
        subpath.points.push(point);
        subpath.closed = false;
        self.path.segment_count = next_count;
        self.current = Some(point);
        Ok(())
    }

    fn close(&mut self) -> Result<()> {
        let index = self.current_index.ok_or(VectorError::InvalidGeometry(
            "close command has no active subpath",
        ))?;
        let start = self.start.ok_or(VectorError::InvalidGeometry(
            "close command has no subpath start",
        ))?;
        let current = self.current.ok_or(VectorError::InvalidGeometry(
            "close command has no current point",
        ))?;
        if current != start {
            let next_count = self.path.segment_count.checked_add(1)
                .ok_or(VectorError::TooManyVectorPoints)?;
            if next_count > self.max_segments {
                return Err(VectorError::TooManyVectorPoints);
            }
            self.path.segment_count = next_count;
        }
        self.path.subpaths.get_mut(index).ok_or(VectorError::InvalidGeometry(
            "flattened subpath index is inconsistent",
        ))?.closed = true;
        self.current = Some(start);
        Ok(())
    }

    fn finish(self) -> FlattenedPath { self.path }
}

fn midpoint(a: Point, b: Point) -> Point {
    Point::new(a.x * 0.5 + b.x * 0.5, a.y * 0.5 + b.y * 0.5)
}

fn distance_to_segment(point: Point, start: Point, end: Point) -> f64 {
    // Scaling avoids overflow in dot products for very large but finite coordinates.
    let scale = point.x.abs().max(point.y.abs())
        .max(start.x.abs()).max(start.y.abs())
        .max(end.x.abs()).max(end.y.abs()).max(1.0);
    let px = point.x / scale;
    let py = point.y / scale;
    let sx = start.x / scale;
    let sy = start.y / scale;
    let ex = end.x / scale;
    let ey = end.y / scale;
    let dx = ex - sx;
    let dy = ey - sy;
    let length_squared = dx * dx + dy * dy;
    let t = if length_squared <= f64::EPSILON {
        0.0
    } else {
        (((px - sx) * dx + (py - sy) * dy) / length_squared).clamp(0.0, 1.0)
    };
    let nearest_x = sx + t * dx;
    let nearest_y = sy + t * dy;
    (px - nearest_x).hypot(py - nearest_y) * scale
}

#[allow(clippy::too_many_arguments)]
fn flatten_quadratic(
    start: Point, control: Point, end: Point, tolerance: f64,
    depth: u8, max_depth: u8, builder: &mut FlattenBuilder,
) -> Result<()> {
    if distance_to_segment(control, start, end) <= tolerance {
        return builder.push_endpoint(end);
    }
    if depth >= max_depth {
        return Err(VectorError::InvalidGeometry(
            "quadratic flattening reached its subdivision-depth limit",
        ));
    }
    let start_control = midpoint(start, control);
    let control_end = midpoint(control, end);
    let middle = midpoint(start_control, control_end);
    flatten_quadratic(
        start, start_control, middle, tolerance, depth + 1, max_depth, builder,
    )?;
    flatten_quadratic(
        middle, control_end, end, tolerance, depth + 1, max_depth, builder,
    )
}

#[allow(clippy::too_many_arguments)]
fn flatten_cubic(
    start: Point, control1: Point, control2: Point, end: Point, tolerance: f64,
    depth: u8, max_depth: u8, builder: &mut FlattenBuilder,
) -> Result<()> {
    let flatness = distance_to_segment(control1, start, end)
        .max(distance_to_segment(control2, start, end));
    if flatness <= tolerance {
        return builder.push_endpoint(end);
    }
    if depth >= max_depth {
        return Err(VectorError::InvalidGeometry(
            "cubic flattening reached its subdivision-depth limit",
        ));
    }
    let p01 = midpoint(start, control1);
    let p12 = midpoint(control1, control2);
    let p23 = midpoint(control2, end);
    let p012 = midpoint(p01, p12);
    let p123 = midpoint(p12, p23);
    let middle = midpoint(p012, p123);
    flatten_cubic(start, p01, p012, middle, tolerance, depth + 1, max_depth, builder)?;
    flatten_cubic(middle, p123, p23, end, tolerance, depth + 1, max_depth, builder)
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
    builder: &mut FlattenBuilder,
) -> Result<()> {
    if start == end {
        return Ok(());
    }
    if radius_x == 0.0 || radius_y == 0.0 {
        return builder.push_endpoint(end);
    }
    if [start.x, start.y, end.x, end.y, radius_x, radius_y]
        .iter().any(|value| value.abs() > MAX_ARC_INPUT_ABS)
    {
        return Err(VectorError::InvalidGeometry(
            "arc coordinates or radii exceed the supported flattening range",
        ));
    }

    let mut rx = radius_x.abs();
    let mut ry = radius_y.abs();
    let phi = rotation_degrees.rem_euclid(360.0).to_radians();
    let cos_phi = phi.cos();
    let sin_phi = phi.sin();
    // SVG endpoint-to-center conversion, including the required radii correction.
    let half_dx = start.x * 0.5 - end.x * 0.5;
    let half_dy = start.y * 0.5 - end.y * 0.5;
    let x_prime = cos_phi * half_dx + sin_phi * half_dy;
    let y_prime = -sin_phi * half_dx + cos_phi * half_dy;
    let lambda = (x_prime / rx).powi(2) + (y_prime / ry).powi(2);
    if !lambda.is_finite() {
        return Err(VectorError::InvalidGeometry(
            "arc conversion produced a non-finite radius ratio",
        ));
    }
    if lambda > 1.0 {
        let scale = lambda.sqrt();
        rx *= scale;
        ry *= scale;
    }

    let rx_squared = rx * rx;
    let ry_squared = ry * ry;
    let x_squared = x_prime * x_prime;
    let y_squared = y_prime * y_prime;
    let denominator = rx_squared * y_squared + ry_squared * x_squared;
    if denominator == 0.0 {
        return builder.push_endpoint(end);
    }
    let numerator = (rx_squared * ry_squared
        - rx_squared * y_squared
        - ry_squared * x_squared).max(0.0);
    let sign = if large_arc == sweep { -1.0 } else { 1.0 };
    let coefficient = sign * (numerator / denominator).sqrt();
    let center_x_prime = coefficient * (rx * y_prime / ry);
    let center_y_prime = coefficient * (-ry * x_prime / rx);
    let midpoint_x = start.x * 0.5 + end.x * 0.5;
    let midpoint_y = start.y * 0.5 + end.y * 0.5;
    let center_x = cos_phi * center_x_prime - sin_phi * center_y_prime + midpoint_x;
    let center_y = sin_phi * center_x_prime + cos_phi * center_y_prime + midpoint_y;
    let unit_start = (
        (x_prime - center_x_prime) / rx,
        (y_prime - center_y_prime) / ry,
    );
    let unit_end = (
        (-x_prime - center_x_prime) / rx,
        (-y_prime - center_y_prime) / ry,
    );
    let start_angle = unit_start.1.atan2(unit_start.0);
    let mut delta_angle = (unit_start.0 * unit_end.1 - unit_start.1 * unit_end.0)
        .atan2(unit_start.0 * unit_end.0 + unit_start.1 * unit_end.1);
    if !sweep && delta_angle > 0.0 {
        delta_angle -= TAU;
    } else if sweep && delta_angle < 0.0 {
        delta_angle += TAU;
    }

    let maximum_radius = rx.max(ry);
    let ratio = tolerance / maximum_radius;
    let maximum_step = if ratio >= 1.0 {
        PI
    } else if ratio < 1.0e-6 {
        (8.0 * ratio).sqrt()
    } else {
        2.0 * (1.0 - ratio).clamp(-1.0, 1.0).acos()
    };
    if !maximum_step.is_finite() || maximum_step <= 0.0 {
        return Err(VectorError::InvalidGeometry(
            "arc tolerance is below floating-point resolution",
        ));
    }
    let required = (delta_angle.abs() / maximum_step).ceil().max(1.0);
    let remaining = builder.max_segments.saturating_sub(builder.path.segment_count);
    if !required.is_finite() || required > remaining as f64 {
        return Err(VectorError::TooManyVectorPoints);
    }
    let segments = required as usize;
    for index in 1..=segments {
        if index == segments {
            builder.push_endpoint(end)?;
            continue;
        }
        let angle = start_angle + delta_angle * index as f64 / segments as f64;
        let ellipse_x = rx * angle.cos();
        let ellipse_y = ry * angle.sin();
        let point = Point::new(
            center_x + cos_phi * ellipse_x - sin_phi * ellipse_y,
            center_y + sin_phi * ellipse_x + cos_phi * ellipse_y,
        );
        if !point.is_finite() {
            return Err(VectorError::InvalidGeometry(
                "arc flattening produced non-finite coordinates",
            ));
        }
        builder.push_endpoint(point)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(x: f64, y: f64) -> Point { Point::new(x, y) }

    #[test]
    fn lines_multiple_subpaths_and_close_edges_keep_topology() {
        let path = PathGeometry { commands: vec![
            PathCommand::MoveTo(point(0.0, 0.0)),
            PathCommand::LineTo(point(10.0, 0.0)),
            PathCommand::LineTo(point(10.0, 10.0)),
            PathCommand::Close,
            PathCommand::MoveTo(point(20.0, 20.0)),
            PathCommand::LineTo(point(30.0, 20.0)),
        ]};
        let flat = path.flatten(0.25, 12, 20).unwrap();
        assert_eq!(flat.subpaths().len(), 2);
        assert!(flat.subpaths()[0].is_closed());
        assert!(!flat.subpaths()[1].is_closed());
        assert_eq!(
            flat.subpaths()[0].points(),
            &[point(0.0, 0.0), point(10.0, 0.0), point(10.0, 10.0)]
        );
        assert_eq!(flat.subpaths()[1].points(), &[point(20.0, 20.0), point(30.0, 20.0)]);
        assert_eq!(flat.segment_count(), 3);
    }

    #[test]
    fn quadratic_and_cubic_curves_are_subdivided_deterministically() {
        let path = PathGeometry { commands: vec![
            PathCommand::MoveTo(point(0.0, 0.0)),
            PathCommand::QuadTo { control: point(50.0, 100.0), to: point(100.0, 0.0) },
            PathCommand::CubicTo {
                control1: point(120.0, -100.0),
                control2: point(180.0, -100.0),
                to: point(200.0, 0.0),
            },
        ]};
        let first = path.flatten(0.5, 16, 4096).unwrap();
        let second = path.flatten(0.5, 16, 4096).unwrap();
        assert_eq!(first, second);
        assert!(first.segment_count() > 2);
        assert_eq!(first.subpaths()[0].points().first(), Some(&point(0.0, 0.0)));
        assert_eq!(first.subpaths()[0].points().last(), Some(&point(200.0, 0.0)));
    }

    #[test]
    fn curve_flattening_rejects_depth_and_segment_exhaustion() {
        let path = PathGeometry { commands: vec![
            PathCommand::MoveTo(point(0.0, 0.0)),
            PathCommand::CubicTo {
                control1: point(0.0, 1000.0),
                control2: point(1000.0, 1000.0),
                to: point(1000.0, 0.0),
            },
        ]};
        assert!(path.flatten(0.000_001, 1, 4096).is_err());
        assert!(matches!(
            path.flatten(0.001, 24, 1),
            Err(VectorError::TooManyVectorPoints)
        ));
    }

    #[test]
    fn svg_arc_uses_exact_endpoints_and_respects_segment_limit() {
        let path = PathGeometry { commands: vec![
            PathCommand::MoveTo(point(0.0, 0.0)),
            PathCommand::ArcTo {
                radius_x: 80.0,
                radius_y: 40.0,
                rotation_degrees: 30.0,
                large_arc: false,
                sweep: true,
                to: point(100.0, 50.0),
            },
        ]};
        let flat = path.flatten(0.2, 16, 4096).unwrap();
        assert_eq!(flat.subpaths()[0].points().first(), Some(&point(0.0, 0.0)));
        assert_eq!(flat.subpaths()[0].points().last(), Some(&point(100.0, 50.0)));
        assert!(flat.segment_count() >= 1);
        assert!(matches!(
            path.flatten(0.000_000_000_1, 16, 1),
            Err(VectorError::TooManyVectorPoints)
        ));
    }

    #[test]
    fn zero_radius_arc_degrades_to_a_line() {
        let path = PathGeometry { commands: vec![
            PathCommand::MoveTo(point(2.0, 3.0)),
            PathCommand::ArcTo {
                radius_x: 0.0,
                radius_y: 20.0,
                rotation_degrees: 0.0,
                large_arc: false,
                sweep: true,
                to: point(30.0, 40.0),
            },
        ]};
        let flat = path.flatten(0.5, 8, 4).unwrap();
        assert_eq!(flat.segment_count(), 1);
        assert_eq!(flat.subpaths()[0].points(), &[point(2.0, 3.0), point(30.0, 40.0)]);
    }

    #[test]
    fn invalid_options_and_oversized_arc_ranges_are_rejected() {
        let path = PathGeometry { commands: vec![
            PathCommand::MoveTo(point(0.0, 0.0)),
            PathCommand::ArcTo {
                radius_x: 4.0,
                radius_y: 4.0,
                rotation_degrees: 0.0,
                large_arc: false,
                sweep: true,
                to: point(1.0e13, 0.0),
            },
        ]};
        assert!(path.flatten(0.0, 8, 100).is_err());
        assert!(path.flatten(f64::NAN, 8, 100).is_err());
        assert!(path.flatten(0.5, 0, 100).is_err());
        assert!(path.flatten(0.5, 33, 100).is_err());
        assert!(path.flatten(0.5, 8, 0).is_err());
        assert!(path.flatten(0.5, 8, MAX_VECTOR_POINTS + 1).is_err());
        assert!(path.flatten(0.5, 8, 100).is_err());
    }
}
