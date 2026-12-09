//! Deterministic, bounded conversion of vector paths into line subpaths.
//!
//! This is a geometry preparation primitive only. It does not decide fill rules,
//! stroke joins/caps, clipping or rasterization. Those remain renderer-owned operations.

use crate::{PathCommand, PathGeometry, Point, Result, VectorError};

/// Hard upper bound for emitted line segments in one flattening operation.
pub const MAX_FLATTENED_SEGMENTS: usize = 1_000_000;

/// Maximum number of disconnected subpaths emitted by one flattening operation.
pub const MAX_FLATTENED_SUBPATHS: usize = 65_536;

/// Maximum recursive subdivision depth for quadratic, cubic and elliptical arcs.
pub const MAX_FLATTENING_DEPTH: usize = 16;

/// Caller-controlled flatness tolerance, measured in the path's local coordinate space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlattenOptions {
    pub tolerance: f64,
    pub max_segments: usize,
}

impl FlattenOptions {
    pub const fn new(tolerance: f64, max_segments: usize) -> Self {
        Self {
            tolerance,
            max_segments,
        }
    }
}

impl Default for FlattenOptions {
    fn default() -> Self {
        Self {
            tolerance: 0.25,
            max_segments: MAX_FLATTENED_SEGMENTS,
        }
    }
}

/// One continuous flattened subpath. A closed path includes its start point as its last point.
#[derive(Debug, Clone, PartialEq)]
pub struct FlattenedSubpath {
    pub points: Vec<Point>,
    pub closed: bool,
}

#[derive(Debug, Clone, Copy)]
struct Arc {
    center: Point,
    radius_x: f64,
    radius_y: f64,
    rotation_cos: f64,
    rotation_sin: f64,
    start_angle: f64,
    sweep_angle: f64,
}

impl Arc {
    fn point(self, angle: f64) -> Result<Point> {
        let ellipse_x = self.radius_x * angle.cos();
        let ellipse_y = self.radius_y * angle.sin();
        let point = Point::new(
            self.center.x + self.rotation_cos * ellipse_x - self.rotation_sin * ellipse_y,
            self.center.y + self.rotation_sin * ellipse_x + self.rotation_cos * ellipse_y,
        );
        validate_computed_point(point)?;
        Ok(point)
    }
}

struct Flattener {
    tolerance: f64,
    max_segments: usize,
    segments: usize,
}

impl Flattener {
    fn append(&mut self, points: &mut Vec<Point>, point: Point) -> Result<bool> {
        validate_computed_point(point)?;
        if points.last().is_some_and(|last| *last == point) {
            return Ok(false);
        }
        if self.segments >= self.max_segments {
            return Err(VectorError::TooManyFlattenedSegments);
        }
        points
            .try_reserve(1)
            .map_err(|_| VectorError::AllocationFailed)?;
        points.push(point);
        self.segments += 1;
        Ok(true)
    }

    fn flatten_quad(
        &mut self,
        p0: Point,
        p1: Point,
        p2: Point,
        depth: usize,
        output: &mut Vec<Point>,
    ) -> Result<()> {
        if distance_to_segment(p1, p0, p2)? <= self.tolerance {
            self.append(output, p2)?;
            return Ok(());
        }
        if depth >= MAX_FLATTENING_DEPTH {
            return Err(VectorError::FlatteningDepthExceeded);
        }

        let p01 = midpoint(p0, p1);
        let p12 = midpoint(p1, p2);
        let p012 = midpoint(p01, p12);
        self.flatten_quad(p0, p01, p012, depth + 1, output)?;
        self.flatten_quad(p012, p12, p2, depth + 1, output)
    }

    fn flatten_cubic(
        &mut self,
        p0: Point,
        p1: Point,
        p2: Point,
        p3: Point,
        depth: usize,
        output: &mut Vec<Point>,
    ) -> Result<()> {
        let first_distance = distance_to_segment(p1, p0, p3)?;
        let second_distance = distance_to_segment(p2, p0, p3)?;
        if first_distance.max(second_distance) <= self.tolerance {
            self.append(output, p3)?;
            return Ok(());
        }
        if depth >= MAX_FLATTENING_DEPTH {
            return Err(VectorError::FlatteningDepthExceeded);
        }

        let p01 = midpoint(p0, p1);
        let p12 = midpoint(p1, p2);
        let p23 = midpoint(p2, p3);
        let p012 = midpoint(p01, p12);
        let p123 = midpoint(p12, p23);
        let p0123 = midpoint(p012, p123);
        self.flatten_cubic(p0, p01, p012, p0123, depth + 1, output)?;
        self.flatten_cubic(p0123, p123, p23, p3, depth + 1, output)
    }

    fn flatten_arc(
        &mut self,
        arc: Arc,
        start_angle: f64,
        end_angle: f64,
        start: Point,
        end: Point,
        depth: usize,
        output: &mut Vec<Point>,
    ) -> Result<()> {
        let angle_span = (end_angle - start_angle).abs();
        let max_radius = arc.radius_x.max(arc.radius_y);
        // The ellipse's second derivative is bounded by max_radius. The linear
        // interpolation error over an angular interval is therefore bounded by
        // M * h² / 8, independent of the ellipse's rotation or eccentricity.
        let error_bound = max_radius * angle_span * angle_span / 8.0;
        if !error_bound.is_finite() {
            return Err(VectorError::InvalidGeometry(
                "elliptical arc flattening error bound overflowed",
            ));
        }
        let flat_enough = angle_span <= core::f64::consts::FRAC_PI_2
            && error_bound <= self.tolerance;
        if flat_enough {
            self.append(output, end)?;
            return Ok(());
        }
        if depth >= MAX_FLATTENING_DEPTH {
            return Err(VectorError::FlatteningDepthExceeded);
        }

        let middle_angle = midpoint_scalar(start_angle, end_angle);
        let middle = arc.point(middle_angle)?;
        self.flatten_arc(
            arc,
            start_angle,
            middle_angle,
            start,
            middle,
            depth + 1,
            output,
        )?;
        self.flatten_arc(
            arc,
            middle_angle,
            end_angle,
            middle,
            end,
            depth + 1,
            output,
        )
    }
}

/// Flatten a path into deterministic, bounded line subpaths.
///
/// Quadratic/cubic curves use De Casteljau subdivision. SVG endpoint arcs are converted
/// to center form and subdivided by midpoint deviation. The segment budget is global to
/// this call; allocation and depth failures return errors instead of partial output.
///
/// The input is validated before any output is created. Coordinates remain in local space;
/// callers apply node and parent transforms separately.
pub fn flatten_path(
    path: &PathGeometry,
    options: FlattenOptions,
) -> Result<Vec<FlattenedSubpath>> {
    path.validate()?;
    if !options.tolerance.is_finite() || options.tolerance <= 0.0 {
        return Err(VectorError::InvalidGeometry(
            "flattening tolerance must be finite and positive",
        ));
    }
    if options.max_segments == 0 || options.max_segments > MAX_FLATTENED_SEGMENTS {
        return Err(VectorError::TooManyFlattenedSegments);
    }

    let mut flattener = Flattener {
        tolerance: options.tolerance,
        max_segments: options.max_segments,
        segments: 0,
    };
    let mut subpaths = Vec::new();
    let mut points = Vec::new();
    let mut current = None;
    let mut start = None;
    let mut closed = false;

    for command in &path.commands {
        match command {
            PathCommand::MoveTo(point) => {
                finish_subpath(&mut subpaths, &mut points, closed)?;
                points
                    .try_reserve(1)
                    .map_err(|_| VectorError::AllocationFailed)?;
                points.push(*point);
                current = Some(*point);
                start = Some(*point);
                closed = false;
            }
            PathCommand::LineTo(to) => {
                current.ok_or(VectorError::InvalidGeometry(
                    "line command has no current point",
                ))?;
                if flattener.append(&mut points, *to)? {
                    closed = false;
                }
                current = Some(*to);
            }
            PathCommand::QuadTo { control, to } => {
                let from = current.ok_or(VectorError::InvalidGeometry(
                    "quadratic command has no current point",
                ))?;
                flattener.flatten_quad(from, *control, *to, 0, &mut points)?;
                closed = false;
                current = Some(*to);
            }
            PathCommand::CubicTo {
                control1,
                control2,
                to,
            } => {
                let from = current.ok_or(VectorError::InvalidGeometry(
                    "cubic command has no current point",
                ))?;
                flattener.flatten_cubic(
                    from,
                    *control1,
                    *control2,
                    *to,
                    0,
                    &mut points,
                )?;
                closed = false;
                current = Some(*to);
            }
            PathCommand::ArcTo {
                radius_x,
                radius_y,
                rotation_degrees,
                large_arc,
                sweep,
                to,
            } => {
                let from = current.ok_or(VectorError::InvalidGeometry(
                    "arc command has no current point",
                ))?;
                if *radius_x == 0.0 || *radius_y == 0.0 {
                    if flattener.append(&mut points, *to)? {
                        closed = false;
                    }
                } else if from != *to {
                    let arc = endpoint_to_center_arc(
                        from,
                        *to,
                        *radius_x,
                        *radius_y,
                        *rotation_degrees,
                        *large_arc,
                        *sweep,
                    )?;
                    flattener.flatten_arc(
                        arc,
                        arc.start_angle,
                        arc.start_angle + arc.sweep_angle,
                        from,
                        *to,
                        0,
                        &mut points,
                    )?;
                    closed = false;
                }
                current = Some(*to);
            }
            PathCommand::Close => {
                let close_point = start.ok_or(VectorError::InvalidGeometry(
                    "close command has no current subpath",
                ))?;
                flattener.append(&mut points, close_point)?;
                current = Some(close_point);
                closed = true;
            }
        }
    }

    finish_subpath(&mut subpaths, &mut points, closed)?;
    Ok(subpaths)
}

fn finish_subpath(
    output: &mut Vec<FlattenedSubpath>,
    points: &mut Vec<Point>,
    closed: bool,
) -> Result<()> {
    if points.is_empty() {
        return Ok(());
    }
    if output.len() >= MAX_FLATTENED_SUBPATHS {
        return Err(VectorError::TooManyFlattenedSubpaths);
    }
    output
        .try_reserve(1)
        .map_err(|_| VectorError::AllocationFailed)?;
    output.push(FlattenedSubpath {
        points: core::mem::take(points),
        closed,
    });
    Ok(())
}

fn midpoint(a: Point, b: Point) -> Point {
    Point::new(a.x * 0.5 + b.x * 0.5, a.y * 0.5 + b.y * 0.5)
}

fn midpoint_scalar(a: f64, b: f64) -> f64 {
    a * 0.5 + b * 0.5
}

fn validate_computed_point(point: Point) -> Result<()> {
    if !point.x.is_finite() || !point.y.is_finite() {
        return Err(VectorError::InvalidGeometry(
            "path flattening produced a non-finite coordinate",
        ));
    }
    Ok(())
}

fn distance_to_segment(point: Point, start: Point, end: Point) -> Result<f64> {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let length = dx.hypot(dy);
    if !length.is_finite() {
        return Err(VectorError::InvalidGeometry(
            "path flattening distance overflowed",
        ));
    }
    if length == 0.0 {
        let distance = (point.x - start.x).hypot(point.y - start.y);
        if !distance.is_finite() {
            return Err(VectorError::InvalidGeometry(
                "path flattening distance overflowed",
            ));
        }
        return Ok(distance);
    }

    let unit_x = dx / length;
    let unit_y = dy / length;
    let offset_x = point.x - start.x;
    let offset_y = point.y - start.y;
    let projection = (offset_x * unit_x + offset_y * unit_y).clamp(0.0, length);
    let nearest = Point::new(
        start.x + unit_x * projection,
        start.y + unit_y * projection,
    );
    let distance = (point.x - nearest.x).hypot(point.y - nearest.y);
    if !distance.is_finite() {
        return Err(VectorError::InvalidGeometry(
            "path flattening distance overflowed",
        ));
    }
    Ok(distance)
}

fn endpoint_to_center_arc(
    start: Point,
    end: Point,
    radius_x: f64,
    radius_y: f64,
    rotation_degrees: f64,
    large_arc: bool,
    sweep: bool,
) -> Result<Arc> {
    let phi = rotation_degrees.to_radians();
    let rotation_cos = phi.cos();
    let rotation_sin = phi.sin();
    let half_dx = start.x * 0.5 - end.x * 0.5;
    let half_dy = start.y * 0.5 - end.y * 0.5;
    let x1 = rotation_cos * half_dx + rotation_sin * half_dy;
    let y1 = -rotation_sin * half_dx + rotation_cos * half_dy;
    let mut rx = radius_x.abs();
    let mut ry = radius_y.abs();

    let mut rx2 = rx * rx;
    let mut ry2 = ry * ry;
    let x12 = x1 * x1;
    let y12 = y1 * y1;
    let lambda = x12 / rx2 + y12 / ry2;
    if !lambda.is_finite() {
        return Err(VectorError::InvalidGeometry(
            "elliptical arc conversion overflowed",
        ));
    }
    if lambda > 1.0 {
        let scale = lambda.sqrt();
        rx *= scale;
        ry *= scale;
        rx2 = rx * rx;
        ry2 = ry * ry;
    }

    let numerator = (rx2 * ry2 - rx2 * y12 - ry2 * x12).max(0.0);
    let denominator = rx2 * y12 + ry2 * x12;
    if !denominator.is_finite() || denominator <= 0.0 {
        return Err(VectorError::InvalidGeometry(
            "elliptical arc center is undefined",
        ));
    }
    let sign = if large_arc == sweep { -1.0 } else { 1.0 };
    let coefficient = sign * (numerator / denominator).sqrt();
    let center_x_prime = coefficient * rx * (y1 / ry);
    let center_y_prime = coefficient * -ry * (x1 / rx);
    let center = Point::new(
        rotation_cos * center_x_prime - rotation_sin * center_y_prime
            + start.x * 0.5
            + end.x * 0.5,
        rotation_sin * center_x_prime + rotation_cos * center_y_prime
            + start.y * 0.5
            + end.y * 0.5,
    );

    let ux = (x1 - center_x_prime) / rx;
    let uy = (y1 - center_y_prime) / ry;
    let vx = (-x1 - center_x_prime) / rx;
    let vy = (-y1 - center_y_prime) / ry;
    let start_angle = uy.atan2(ux);
    let mut sweep_angle = (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
    if !sweep && sweep_angle > 0.0 {
        sweep_angle -= core::f64::consts::TAU;
    } else if sweep && sweep_angle < 0.0 {
        sweep_angle += core::f64::consts::TAU;
    }

    if !center.x.is_finite()
        || !center.y.is_finite()
        || !start_angle.is_finite()
        || !sweep_angle.is_finite()
    {
        return Err(VectorError::InvalidGeometry(
            "elliptical arc conversion produced non-finite values",
        ));
    }

    Ok(Arc {
        center,
        radius_x: rx,
        radius_y: ry,
        rotation_cos,
        rotation_sin,
        start_angle,
        sweep_angle,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PathCommand;

    fn options(tolerance: f64) -> FlattenOptions {
        FlattenOptions::new(tolerance, MAX_FLATTENED_SEGMENTS)
    }

    fn path(commands: Vec<PathCommand>) -> PathGeometry {
        PathGeometry { commands }
    }

    fn segment_count(subpaths: &[FlattenedSubpath]) -> usize {
        subpaths
            .iter()
            .map(|subpath| subpath.points.len().saturating_sub(1))
            .sum()
    }

    #[test]
    fn flattens_lines_and_preserves_subpath_boundaries() {
        let source = path(vec![
            PathCommand::MoveTo(Point::new(0.0, 0.0)),
            PathCommand::LineTo(Point::new(10.0, 0.0)),
            PathCommand::MoveTo(Point::new(20.0, 5.0)),
            PathCommand::LineTo(Point::new(20.0, 15.0)),
        ]);
        let flat = flatten_path(&source, options(0.1)).unwrap();
        assert_eq!(flat.len(), 2);
        assert_eq!(flat[0].points, vec![Point::new(0.0, 0.0), Point::new(10.0, 0.0)]);
        assert_eq!(flat[1].points, vec![Point::new(20.0, 5.0), Point::new(20.0, 15.0)]);
        assert!(!flat[0].closed);
        assert!(!flat[1].closed);
    }

    #[test]
    fn quadratic_and_cubic_subdivision_is_repeatable() {
        let source = path(vec![
            PathCommand::MoveTo(Point::new(0.0, 0.0)),
            PathCommand::QuadTo {
                control: Point::new(5.0, 12.0),
                to: Point::new(10.0, 0.0),
            },
            PathCommand::CubicTo {
                control1: Point::new(12.0, -10.0),
                control2: Point::new(18.0, 10.0),
                to: Point::new(20.0, 0.0),
            },
        ]);
        let first = flatten_path(&source, options(0.2)).unwrap();
        let second = flatten_path(&source, options(0.2)).unwrap();
        assert_eq!(first, second);
        assert!(segment_count(&first) > 4);
        assert_eq!(first[0].points.last(), Some(&Point::new(20.0, 0.0)));
    }

    #[test]
    fn tighter_tolerance_never_reduces_curve_segments() {
        let source = path(vec![
            PathCommand::MoveTo(Point::new(0.0, 0.0)),
            PathCommand::CubicTo {
                control1: Point::new(0.0, 100.0),
                control2: Point::new(100.0, -100.0),
                to: Point::new(100.0, 0.0),
            },
        ]);
        let loose = flatten_path(&source, options(2.0)).unwrap();
        let tight = flatten_path(&source, options(0.1)).unwrap();
        assert!(segment_count(&tight) >= segment_count(&loose));
    }

    #[test]
    fn close_adds_the_subpath_start_and_marks_it_closed() {
        let source = path(vec![
            PathCommand::MoveTo(Point::new(0.0, 0.0)),
            PathCommand::LineTo(Point::new(5.0, 0.0)),
            PathCommand::LineTo(Point::new(5.0, 5.0)),
            PathCommand::Close,
        ]);
        let flat = flatten_path(&source, options(0.2)).unwrap();
        assert_eq!(flat.len(), 1);
        assert!(flat[0].closed);
        assert_eq!(flat[0].points.first(), flat[0].points.last());
    }

    #[test]
    fn elliptical_arc_is_flattened_and_keeps_the_exact_endpoint() {
        let source = path(vec![
            PathCommand::MoveTo(Point::new(0.0, 0.0)),
            PathCommand::ArcTo {
                radius_x: 10.0,
                radius_y: 10.0,
                rotation_degrees: 0.0,
                large_arc: false,
                sweep: true,
                to: Point::new(20.0, 0.0),
            },
        ]);
        let flat = flatten_path(&source, options(0.1)).unwrap();
        assert!(segment_count(&flat) > 1);
        assert_eq!(flat[0].points.last(), Some(&Point::new(20.0, 0.0)));
    }

    #[test]
    fn zero_radius_arc_degrades_to_a_line() {
        let source = path(vec![
            PathCommand::MoveTo(Point::new(0.0, 0.0)),
            PathCommand::ArcTo {
                radius_x: 0.0,
                radius_y: 10.0,
                rotation_degrees: 0.0,
                large_arc: false,
                sweep: false,
                to: Point::new(5.0, 5.0),
            },
        ]);
        let flat = flatten_path(&source, options(0.1)).unwrap();
        assert_eq!(segment_count(&flat), 1);
        assert_eq!(flat[0].points.last(), Some(&Point::new(5.0, 5.0)));
    }

    #[test]
    fn same_endpoint_arc_is_a_no_op() {
        let source = path(vec![
            PathCommand::MoveTo(Point::new(2.0, 3.0)),
            PathCommand::ArcTo {
                radius_x: 10.0,
                radius_y: 8.0,
                rotation_degrees: 20.0,
                large_arc: true,
                sweep: true,
                to: Point::new(2.0, 3.0),
            },
        ]);
        let flat = flatten_path(&source, options(0.1)).unwrap();
        assert_eq!(flat[0].points, vec![Point::new(2.0, 3.0)]);
    }

    #[test]
    fn quadratic_segment_budget_error_is_preserved() {
        let source = path(vec![
            PathCommand::MoveTo(Point::new(0.0, 0.0)),
            PathCommand::QuadTo {
                control: Point::new(5.0, 20.0),
                to: Point::new(10.0, 0.0),
            },
        ]);
        let result = flatten_path(&source, FlattenOptions::new(0.01, 1));
        assert_eq!(result, Err(VectorError::TooManyFlattenedSegments));
    }

    #[test]
    fn excessive_subpath_count_is_bounded() {
        let mut commands = Vec::new();
        for index in 0..=MAX_FLATTENED_SUBPATHS {
            commands.push(PathCommand::MoveTo(Point::new(index as f64, 0.0)));
        }
        let source = path(commands);
        let result = flatten_path(&source, options(0.1));
        assert_eq!(result, Err(VectorError::TooManyFlattenedSubpaths));
    }

    #[test]
    fn invalid_tolerance_and_segment_budget_are_rejected() {
        let source = path(vec![
            PathCommand::MoveTo(Point::new(0.0, 0.0)),
            PathCommand::LineTo(Point::new(1.0, 0.0)),
        ]);
        assert!(flatten_path(&source, options(0.0)).is_err());
        assert!(flatten_path(&source, FlattenOptions::new(0.1, 0)).is_err());
        assert!(flatten_path(
            &source,
            FlattenOptions::new(0.1, MAX_FLATTENED_SEGMENTS + 1)
        )
        .is_err());
    }

    #[test]
    fn explicit_segment_budget_is_enforced_without_partial_success() {
        let source = path(vec![
            PathCommand::MoveTo(Point::new(0.0, 0.0)),
            PathCommand::CubicTo {
                control1: Point::new(0.0, 20.0),
                control2: Point::new(20.0, 20.0),
                to: Point::new(20.0, 0.0),
            },
        ]);
        let result = flatten_path(&source, FlattenOptions::new(0.01, 1));
        assert_eq!(result, Err(VectorError::TooManyFlattenedSegments));
    }

    #[test]
    fn excessive_subdivision_depth_is_reported() {
        let source = path(vec![
            PathCommand::MoveTo(Point::new(0.0, 0.0)),
            PathCommand::CubicTo {
                control1: Point::new(0.0, 1.0),
                control2: Point::new(1.0, 1.0),
                to: Point::new(1.0, 0.0),
            },
        ]);
        let result = flatten_path(&source, FlattenOptions::new(f64::MIN_POSITIVE, 100_000));
        assert_eq!(result, Err(VectorError::FlatteningDepthExceeded));
    }
}
