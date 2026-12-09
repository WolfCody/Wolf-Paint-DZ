//! Bounded path flattening for deterministic vector geometry consumers.
//!
//! Curves are subdivided with de Casteljau until their control hull is within the
//! requested distance of the endpoint segment. SVG endpoint arcs are converted to
//! center form and sampled with a sagitta error bound. Every generated segment is
//! charged against a caller-controlled budget.

use crate::{PathCommand, PathGeometry, Point, Result, VectorError, MAX_VECTOR_POINTS};

/// Hard upper bound for recursive curve subdivision.
pub const MAX_FLATTENING_DEPTH: u8 = 20;

/// Options that bound CPU and memory consumption during path flattening.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlattenOptions {
    /// Maximum geometric deviation in document-space units. Must be finite and positive.
    pub tolerance: f64,
    /// Maximum number of binary subdivision levels for quadratic and cubic curves.
    pub max_depth: u8,
    /// Maximum number of output line segments across all subpaths.
    pub max_segments: usize,
}

impl Default for FlattenOptions {
    fn default() -> Self {
        Self {
            tolerance: 0.25,
            max_depth: 16,
            max_segments: 65_536,
        }
    }
}

impl FlattenOptions {
    fn validate(self) -> Result<()> {
        if !self.tolerance.is_finite() || self.tolerance <= 0.0 {
            return Err(VectorError::InvalidGeometry(
                "flattening tolerance must be finite and positive",
            ));
        }
        if self.max_depth == 0 || self.max_depth > MAX_FLATTENING_DEPTH {
            return Err(VectorError::InvalidGeometry(
                "flattening depth is outside the supported range",
            ));
        }
        if self.max_segments == 0 {
            return Err(VectorError::InvalidGeometry(
                "flattening segment budget must be positive",
            ));
        }
        if self.max_segments > MAX_VECTOR_POINTS {
            return Err(VectorError::TooManyVectorPoints);
        }
        Ok(())
    }
}

/// One flattened SVG subpath. Closed paths do not repeat their first point at the end.
#[derive(Debug, Clone, PartialEq)]
pub struct FlattenedSubpath {
    points: Vec<Point>,
    closed: bool,
}

impl FlattenedSubpath {
    /// Points in drawing order. Closed paths connect the last point back to the first.
    pub fn points(&self) -> &[Point] {
        &self.points
    }

    pub const fn is_closed(&self) -> bool {
        self.closed
    }
}

/// Flattened path data with its total segment count.
#[derive(Debug, Clone, PartialEq)]
pub struct FlattenedPath {
    subpaths: Vec<FlattenedSubpath>,
    segment_count: usize,
}

impl FlattenedPath {
    pub fn subpaths(&self) -> &[FlattenedSubpath] {
        &self.subpaths
    }

    pub const fn segment_count(&self) -> usize {
        self.segment_count
    }
}

/// Flattens an editable path using bounded, deterministic subdivision.
///
/// The returned point sequences preserve subpath and close-path boundaries. A resource
/// limit is reported as an error rather than silently returning a lower-quality path.
pub fn flatten_path(path: &PathGeometry, options: FlattenOptions) -> Result<FlattenedPath> {
    path.validate()?;
    options.validate()?;

    let mut output = FlattenedPath {
        subpaths: Vec::new(),
        segment_count: 0,
    };
    let mut active: Option<FlattenedSubpath> = None;
    let mut current: Option<Point> = None;
    let mut subpath_start: Option<Point> = None;

    for command in &path.commands {
        match command {
            PathCommand::MoveTo(point) => {
                finish_subpath(&mut output, active.take())?;
                active = Some(new_subpath(*point)?);
                current = Some(*point);
                subpath_start = Some(*point);
            }
            PathCommand::LineTo(to) => {
                let from = current.ok_or(VectorError::InvalidGeometry(
                    "line command has no current point",
                ))?;
                ensure_active_subpath(&mut active, from)?;
                append_point(
                    active.as_mut().expect("active subpath was initialized"),
                    *to,
                    &mut output.segment_count,
                    options.max_segments,
                )?;
                current = Some(*to);
            }
            PathCommand::QuadTo { control, to } => {
                let from = current.ok_or(VectorError::InvalidGeometry(
                    "quadratic command has no current point",
                ))?;
                ensure_active_subpath(&mut active, from)?;
                flatten_quadratic(
                    from,
                    *control,
                    *to,
                    options,
                    0,
                    active.as_mut().expect("active subpath was initialized"),
                    &mut output.segment_count,
                )?;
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
                ensure_active_subpath(&mut active, from)?;
                flatten_cubic(
                    from,
                    *control1,
                    *control2,
                    *to,
                    options,
                    0,
                    active.as_mut().expect("active subpath was initialized"),
                    &mut output.segment_count,
                )?;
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
                ensure_active_subpath(&mut active, from)?;
                flatten_arc(
                    from,
                    *radius_x,
                    *radius_y,
                    *rotation_degrees,
                    *large_arc,
                    *sweep,
                    *to,
                    options,
                    active.as_mut().expect("active subpath was initialized"),
                    &mut output.segment_count,
                )?;
                current = Some(*to);
            }
            PathCommand::Close => {
                if let Some(mut subpath) = active.take() {
                    close_subpath(
                        &mut subpath,
                        &mut output.segment_count,
                        options.max_segments,
                    )?;
                    finish_subpath(&mut output, Some(subpath))?;
                    current = subpath_start;
                    subpath_start = None;
                }
            }
        }
    }

    finish_subpath(&mut output, active)?;
    Ok(output)
}

fn new_subpath(start: Point) -> Result<FlattenedSubpath> {
    let mut points = Vec::new();
    points
        .try_reserve(1)
        .map_err(|_| VectorError::AllocationFailed)?;
    points.push(start);
    Ok(FlattenedSubpath {
        points,
        closed: false,
    })
}

fn ensure_active_subpath(active: &mut Option<FlattenedSubpath>, current: Point) -> Result<()> {
    if active.is_none() {
        *active = Some(new_subpath(current)?);
    }
    Ok(())
}

fn finish_subpath(
    output: &mut FlattenedPath,
    subpath: Option<FlattenedSubpath>,
) -> Result<()> {
    if let Some(subpath) = subpath {
        output
            .subpaths
            .try_reserve(1)
            .map_err(|_| VectorError::AllocationFailed)?;
        output.subpaths.push(subpath);
    }
    Ok(())
}

fn append_point(
    subpath: &mut FlattenedSubpath,
    point: Point,
    segment_count: &mut usize,
    max_segments: usize,
) -> Result<()> {
    if !point.is_finite() {
        return Err(VectorError::InvalidGeometry(
            "flattening produced a non-finite point",
        ));
    }
    if subpath.points.last().is_some_and(|last| *last == point) {
        return Ok(());
    }
    if *segment_count >= max_segments {
        return Err(VectorError::TooManyVectorPoints);
    }
    subpath
        .points
        .try_reserve(1)
        .map_err(|_| VectorError::AllocationFailed)?;
    subpath.points.push(point);
    *segment_count += 1;
    Ok(())
}

fn close_subpath(
    subpath: &mut FlattenedSubpath,
    segment_count: &mut usize,
    max_segments: usize,
) -> Result<()> {
    if !subpath.closed && subpath.points.len() > 1 {
        if *segment_count >= max_segments {
            return Err(VectorError::TooManyVectorPoints);
        }
        *segment_count += 1;
    }
    subpath.closed = true;
    Ok(())
}

fn midpoint(a: Point, b: Point) -> Point {
    Point::new(a.x * 0.5 + b.x * 0.5, a.y * 0.5 + b.y * 0.5)
}

fn distance_to_segment(point: Point, start: Point, end: Point) -> Result<f64> {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let px = point.x - start.x;
    let py = point.y - start.y;
    if [dx, dy, px, py].iter().any(|value| !value.is_finite()) {
        return Err(VectorError::InvalidGeometry(
            "curve arithmetic exceeded the finite coordinate range",
        ));
    }

    let scale = dx.abs().max(dy.abs()).max(px.abs()).max(py.abs());
    if scale == 0.0 {
        return Ok(0.0);
    }

    let ndx = dx / scale;
    let ndy = dy / scale;
    let npx = px / scale;
    let npy = py / scale;
    let length_squared = ndx * ndx + ndy * ndy;
    let projection = if length_squared == 0.0 {
        0.0
    } else {
        ((npx * ndx + npy * ndy) / length_squared).clamp(0.0, 1.0)
    };
    let residual_x = npx - ndx * projection;
    let residual_y = npy - ndy * projection;
    let distance = residual_x.hypot(residual_y) * scale;
    if distance.is_finite() {
        Ok(distance)
    } else {
        Err(VectorError::InvalidGeometry(
            "curve distance exceeded the finite coordinate range",
        ))
    }
}

fn flatten_quadratic(
    start: Point,
    control: Point,
    end: Point,
    options: FlattenOptions,
    depth: u8,
    output: &mut FlattenedSubpath,
    segment_count: &mut usize,
) -> Result<()> {
    if distance_to_segment(control, start, end)? <= options.tolerance {
        return append_point(output, end, segment_count, options.max_segments);
    }
    if depth >= options.max_depth {
        return Err(VectorError::FlatteningLimitExceeded);
    }

    let start_control = midpoint(start, control);
    let control_end = midpoint(control, end);
    let split = midpoint(start_control, control_end);
    flatten_quadratic(
        start,
        start_control,
        split,
        options,
        depth + 1,
        output,
        segment_count,
    )?;
    flatten_quadratic(
        split,
        control_end,
        end,
        options,
        depth + 1,
        output,
        segment_count,
    )
}

fn flatten_cubic(
    start: Point,
    control1: Point,
    control2: Point,
    end: Point,
    options: FlattenOptions,
    depth: u8,
    output: &mut FlattenedSubpath,
    segment_count: &mut usize,
) -> Result<()> {
    if distance_to_segment(control1, start, end)? <= options.tolerance
        && distance_to_segment(control2, start, end)? <= options.tolerance
    {
        return append_point(output, end, segment_count, options.max_segments);
    }
    if depth >= options.max_depth {
        return Err(VectorError::FlatteningLimitExceeded);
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
        options,
        depth + 1,
        output,
        segment_count,
    )?;
    flatten_cubic(
        split,
        p123,
        p23,
        end,
        options,
        depth + 1,
        output,
        segment_count,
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
    options: FlattenOptions,
    output: &mut FlattenedSubpath,
    segment_count: &mut usize,
) -> Result<()> {
    let mut rx = radius_x.abs();
    let mut ry = radius_y.abs();
    if rx == 0.0 || ry == 0.0 || start == end {
        return append_point(output, end, segment_count, options.max_segments);
    }

    let phi = rotation_degrees.to_radians();
    if !phi.is_finite() {
        return Err(VectorError::InvalidGeometry(
            "arc rotation exceeded the finite coordinate range",
        ));
    }
    let (sin_phi, cos_phi) = phi.sin_cos();
    let half_dx = (start.x - end.x) * 0.5;
    let half_dy = (start.y - end.y) * 0.5;
    let x1_prime = cos_phi * half_dx + sin_phi * half_dy;
    let y1_prime = -sin_phi * half_dx + cos_phi * half_dy;
    if [half_dx, half_dy, x1_prime, y1_prime]
        .iter()
        .any(|value| !value.is_finite())
    {
        return Err(VectorError::InvalidGeometry(
            "arc conversion exceeded the finite coordinate range",
        ));
    }

    let mut rx_squared = rx * rx;
    let mut ry_squared = ry * ry;
    let x_squared = x1_prime * x1_prime;
    let y_squared = y1_prime * y1_prime;
    let mut lambda = x_squared / rx_squared + y_squared / ry_squared;
    if !lambda.is_finite() || !rx_squared.is_finite() || !ry_squared.is_finite() {
        return Err(VectorError::InvalidGeometry(
            "arc radii exceeded the finite arithmetic range",
        ));
    }
    if lambda > 1.0 {
        let correction = lambda.sqrt();
        rx *= correction;
        ry *= correction;
        rx_squared = rx * rx;
        ry_squared = ry * ry;
        lambda = 1.0;
        if !rx.is_finite() || !ry.is_finite() || !rx_squared.is_finite() || !ry_squared.is_finite()
        {
            return Err(VectorError::InvalidGeometry(
                "corrected arc radii exceeded the finite coordinate range",
            ));
        }
    }

    let numerator = (rx_squared * ry_squared
        - rx_squared * y_squared
        - ry_squared * x_squared)
        .max(0.0);
    let denominator = rx_squared * y_squared + ry_squared * x_squared;
    if !denominator.is_finite() {
        return Err(VectorError::InvalidGeometry(
            "arc center exceeded the finite arithmetic range",
        ));
    }
    if denominator == 0.0 {
        return append_point(output, end, segment_count, options.max_segments);
    }

    let direction = if large_arc == sweep { -1.0 } else { 1.0 };
    let factor = direction * (numerator / denominator).sqrt();
    let center_x_prime = factor * (rx * y1_prime / ry);
    let center_y_prime = factor * (-ry * x1_prime / rx);
    let midpoint_x = start.x * 0.5 + end.x * 0.5;
    let midpoint_y = start.y * 0.5 + end.y * 0.5;
    let center_x = cos_phi * center_x_prime - sin_phi * center_y_prime + midpoint_x;
    let center_y = sin_phi * center_x_prime + cos_phi * center_y_prime + midpoint_y;

    let ux = (x1_prime - center_x_prime) / rx;
    let uy = (y1_prime - center_y_prime) / ry;
    let vx = (-x1_prime - center_x_prime) / rx;
    let vy = (-y1_prime - center_y_prime) / ry;
    let start_angle = uy.atan2(ux);
    let cross = ux * vy - uy * vx;
    let dot = ux * vx + uy * vy;
    let mut delta = cross.atan2(dot);
    if !sweep && delta > 0.0 {
        delta -= core::f64::consts::TAU;
    } else if sweep && delta < 0.0 {
        delta += core::f64::consts::TAU;
    }

    if [
        center_x,
        center_y,
        ux,
        uy,
        vx,
        vy,
        start_angle,
        delta,
    ]
    .iter()
    .any(|value| !value.is_finite())
    {
        return Err(VectorError::InvalidGeometry(
            "arc parameters exceeded the finite coordinate range",
        ));
    }

    let largest_radius = rx.max(ry);
    let error_ratio = (options.tolerance / largest_radius).clamp(0.0, 1.0);
    let max_angle = 2.0 * (1.0 - error_ratio).acos();
    if !max_angle.is_finite() || max_angle <= 0.0 {
        return Err(VectorError::FlatteningLimitExceeded);
    }
    let segment_count_float = (delta.abs() / max_angle).ceil().max(1.0);
    let remaining = options.max_segments.saturating_sub(*segment_count);
    if !segment_count_float.is_finite() || segment_count_float > remaining as f64 {
        return Err(VectorError::TooManyVectorPoints);
    }
    let pieces = segment_count_float as usize;

    for index in 1..=pieces {
        let ratio = index as f64 / pieces as f64;
        let angle = start_angle + delta * ratio;
        let (sin_angle, cos_angle) = angle.sin_cos();
        let point = if index == pieces {
            end
        } else {
            Point::new(
                center_x + rx * cos_phi * cos_angle - ry * sin_phi * sin_angle,
                center_y + rx * sin_phi * cos_angle + ry * cos_phi * sin_angle,
            )
        };
        append_point(output, point, segment_count, options.max_segments)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    fn options() -> FlattenOptions {
        FlattenOptions {
            tolerance: 0.1,
            max_depth: 16,
            max_segments: 10_000,
        }
    }

    #[test]
    fn line_and_multiple_subpaths_preserve_order_and_closure() {
        let path = PathGeometry {
            commands: vec![
                PathCommand::MoveTo(point(0.0, 0.0)),
                PathCommand::LineTo(point(10.0, 0.0)),
                PathCommand::Close,
                PathCommand::MoveTo(point(20.0, 20.0)),
                PathCommand::LineTo(point(30.0, 20.0)),
            ],
        };
        let flat = flatten_path(&path, options()).unwrap();
        assert_eq!(flat.subpaths().len(), 2);
        assert!(flat.subpaths()[0].is_closed());
        assert!(!flat.subpaths()[1].is_closed());
        assert_eq!(flat.subpaths()[0].points(), &[point(0.0, 0.0), point(10.0, 0.0)]);
        assert_eq!(flat.subpaths()[1].points(), &[point(20.0, 20.0), point(30.0, 20.0)]);
        assert_eq!(flat.segment_count(), 3);
    }

    #[test]
    fn quadratic_curve_is_subdivided_and_keeps_its_exact_endpoint() {
        let path = PathGeometry {
            commands: vec![
                PathCommand::MoveTo(point(0.0, 0.0)),
                PathCommand::QuadTo {
                    control: point(50.0, 100.0),
                    to: point(100.0, 0.0),
                },
            ],
        };
        let flat = flatten_path(&path, options()).unwrap();
        let points = flat.subpaths()[0].points();
        assert!(points.len() > 2);
        assert_eq!(points.last(), Some(&point(100.0, 0.0)));
        assert!(points.iter().all(|value| value.is_finite()));
    }

    #[test]
    fn cubic_curve_is_subdivided_in_stable_drawing_order() {
        let path = PathGeometry {
            commands: vec![
                PathCommand::MoveTo(point(0.0, 0.0)),
                PathCommand::CubicTo {
                    control1: point(0.0, 100.0),
                    control2: point(100.0, 100.0),
                    to: point(100.0, 0.0),
                },
            ],
        };
        let flat = flatten_path(&path, options()).unwrap();
        let points = flat.subpaths()[0].points();
        assert!(points.len() > 2);
        assert_eq!(points.first(), Some(&point(0.0, 0.0)));
        assert_eq!(points.last(), Some(&point(100.0, 0.0)));
    }

    #[test]
    fn elliptical_arc_keeps_endpoint_and_respects_segment_budget() {
        let path = PathGeometry {
            commands: vec![
                PathCommand::MoveTo(point(20.0, 0.0)),
                PathCommand::ArcTo {
                    radius_x: 20.0,
                    radius_y: 10.0,
                    rotation_degrees: 0.0,
                    large_arc: false,
                    sweep: true,
                    to: point(0.0, 10.0),
                },
            ],
        };
        let flat = flatten_path(&path, options()).unwrap();
        let points = flat.subpaths()[0].points();
        assert!(points.len() > 2);
        assert_eq!(points.first(), Some(&point(20.0, 0.0)));
        assert_eq!(points.last(), Some(&point(0.0, 10.0)));

        let strict_budget = FlattenOptions {
            max_segments: 1,
            ..options()
        };
        assert_eq!(
            flatten_path(&path, strict_budget),
            Err(VectorError::TooManyVectorPoints)
        );
    }

    #[test]
    fn zero_radius_arc_falls_back_to_a_line() {
        let path = PathGeometry {
            commands: vec![
                PathCommand::MoveTo(point(1.0, 2.0)),
                PathCommand::ArcTo {
                    radius_x: 0.0,
                    radius_y: 5.0,
                    rotation_degrees: 0.0,
                    large_arc: false,
                    sweep: true,
                    to: point(8.0, 9.0),
                },
            ],
        };
        let flat = flatten_path(&path, options()).unwrap();
        assert_eq!(flat.subpaths()[0].points(), &[point(1.0, 2.0), point(8.0, 9.0)]);
        assert_eq!(flat.segment_count(), 1);
    }

    #[test]
    fn recursion_depth_and_invalid_options_fail_instead_of_degrading_quality() {
        let path = PathGeometry {
            commands: vec![
                PathCommand::MoveTo(point(0.0, 0.0)),
                PathCommand::CubicTo {
                    control1: point(0.0, 100.0),
                    control2: point(100.0, 100.0),
                    to: point(100.0, 0.0),
                },
            ],
        };
        let too_shallow = FlattenOptions {
            tolerance: 0.001,
            max_depth: 1,
            ..options()
        };
        assert_eq!(
            flatten_path(&path, too_shallow),
            Err(VectorError::FlatteningLimitExceeded)
        );

        let invalid_tolerance = FlattenOptions {
            tolerance: f64::NAN,
            ..options()
        };
        assert!(flatten_path(&path, invalid_tolerance).is_err());
    }

    #[test]
    fn commands_after_close_begin_a_new_open_subpath_at_the_close_point() {
        let path = PathGeometry {
            commands: vec![
                PathCommand::MoveTo(point(0.0, 0.0)),
                PathCommand::LineTo(point(10.0, 0.0)),
                PathCommand::Close,
                PathCommand::LineTo(point(0.0, 10.0)),
            ],
        };
        let flat = flatten_path(&path, options()).unwrap();
        assert_eq!(flat.subpaths().len(), 2);
        assert!(flat.subpaths()[0].is_closed());
        assert!(!flat.subpaths()[1].is_closed());
        assert_eq!(
            flat.subpaths()[1].points(),
            &[point(0.0, 0.0), point(0.0, 10.0)]
        );
        assert_eq!(flat.segment_count(), 3);
    }
}
