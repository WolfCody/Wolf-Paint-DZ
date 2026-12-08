//! Validated projective geometry for image-layer transforms.
//!
//! The source image is normalized to the unit square. A convex destination quad
//! maps that square into document coordinates. Rendering samples through the
//! inverse matrix, so preview and final rasterization can share the same math.

const EPSILON: f64 = 1.0e-10;
const MAX_ABS_COORDINATE: f64 = 1.0e9;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    fn is_valid(self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.x.abs() <= MAX_ABS_COORDINATE
            && self.y.abs() <= MAX_ABS_COORDINATE
    }
}

/// Clockwise or counter-clockwise corners, in perimeter order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quad {
    pub top_left: Point,
    pub top_right: Point,
    pub bottom_right: Point,
    pub bottom_left: Point,
}

impl Quad {
    pub const fn new(
        top_left: Point,
        top_right: Point,
        bottom_right: Point,
        bottom_left: Point,
    ) -> Self {
        Self {
            top_left,
            top_right,
            bottom_right,
            bottom_left,
        }
    }

    pub const fn points(self) -> [Point; 4] {
        [
            self.top_left,
            self.top_right,
            self.bottom_right,
            self.bottom_left,
        ]
    }

    /// Absolute polygon area in destination-coordinate square units.
    pub fn area(self) -> f64 {
        let points = self.points();
        let mut twice_area = 0.0;
        for index in 0..4 {
            let current = points[index];
            let next = points[(index + 1) % 4];
            twice_area += current.x * next.y - next.x * current.y;
        }
        twice_area.abs() * 0.5
    }

    fn validate(self) -> Result<(), TransformError> {
        let points = self.points();
        if points.iter().any(|point| !point.is_valid()) {
            return Err(TransformError::NonFiniteOrOutOfRangePoint);
        }

        let mut orientation = 0.0_f64;
        for index in 0..4 {
            let a = points[index];
            let b = points[(index + 1) % 4];
            let c = points[(index + 2) % 4];
            let ab_x = b.x - a.x;
            let ab_y = b.y - a.y;
            let bc_x = c.x - b.x;
            let bc_y = c.y - b.y;
            let edge_length_sq = ab_x * ab_x + ab_y * ab_y;
            let cross = ab_x * bc_y - ab_y * bc_x;

            if !edge_length_sq.is_finite()
                || edge_length_sq <= EPSILON
                || !cross.is_finite()
                || cross.abs() <= EPSILON
            {
                return Err(TransformError::DegenerateQuad);
            }

            if orientation == 0.0 {
                orientation = cross.signum();
            } else if cross.signum() != orientation {
                return Err(TransformError::NonConvexQuad);
            }
        }

        if !self.area().is_finite() || self.area() <= EPSILON {
            return Err(TransformError::DegenerateQuad);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransformError {
    NonFiniteOrOutOfRangePoint,
    DegenerateQuad,
    NonConvexQuad,
    SingularTransform,
}

impl std::fmt::Display for TransformError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            Self::NonFiniteOrOutOfRangePoint => {
                "perspective corners must be finite and within the supported coordinate range"
            }
            Self::DegenerateQuad => "perspective quad has a zero-length edge or negligible area",
            Self::NonConvexQuad => {
                "perspective corners must form a convex, non-self-intersecting quad"
            }
            Self::SingularTransform => "perspective transform is singular and cannot be inverted",
        };
        formatter.write_str(message)
    }
}

impl std::error::Error for TransformError {}

/// A projective transform between a normalized source square and a destination quad.
///
/// The forward matrix maps source coordinates in [0, 1]² to document coordinates.
/// The inverse matrix maps document coordinates back to source coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProjectiveTransform {
    forward: [f64; 9],
    inverse: [f64; 9],
    destination: Quad,
}

impl ProjectiveTransform {
    pub fn from_quad(destination: Quad) -> Result<Self, TransformError> {
        destination.validate()?;

        let source = [
            Point::new(0.0, 0.0),
            Point::new(1.0, 0.0),
            Point::new(1.0, 1.0),
            Point::new(0.0, 1.0),
        ];
        let target = destination.points();
        let forward = solve_homography(source, target)?;
        let inverse = invert_3x3(forward).ok_or(TransformError::SingularTransform)?;

        Ok(Self {
            forward,
            inverse,
            destination,
        })
    }

    pub fn destination(&self) -> Quad {
        self.destination
    }

    /// Maps normalized source-image coordinates into document coordinates.
    pub fn source_to_destination(&self, source: Point) -> Option<Point> {
        map_point(self.forward, source)
    }

    /// Maps document coordinates to normalized source-image coordinates.
    /// Returns None at infinity or for non-finite results.
    pub fn destination_to_source(&self, destination: Point) -> Option<Point> {
        map_point(self.inverse, destination)
    }

    /// Maps document coordinates and returns only samples inside the source image.
    pub fn sample_coordinates(&self, destination: Point) -> Option<Point> {
        let source = self.destination_to_source(destination)?;
        let epsilon = 1.0e-9;
        (source.x >= -epsilon
            && source.y >= -epsilon
            && source.x <= 1.0 + epsilon
            && source.y <= 1.0 + epsilon)
            .then_some(Point::new(
                source.x.clamp(0.0, 1.0),
                source.y.clamp(0.0, 1.0),
            ))
    }
}

fn map_point(matrix: [f64; 9], point: Point) -> Option<Point> {
    if !point.is_valid() {
        return None;
    }
    let denominator = matrix[6] * point.x + matrix[7] * point.y + matrix[8];
    if !denominator.is_finite() || denominator.abs() <= EPSILON {
        return None;
    }
    let mapped = Point::new(
        (matrix[0] * point.x + matrix[1] * point.y + matrix[2]) / denominator,
        (matrix[3] * point.x + matrix[4] * point.y + matrix[5]) / denominator,
    );
    mapped.is_valid().then_some(mapped)
}

fn solve_homography(source: [Point; 4], target: [Point; 4]) -> Result<[f64; 9], TransformError> {
    // Eight unknowns; h[8] is fixed to 1 to remove homogeneous scale ambiguity.
    let mut matrix = [[0.0_f64; 9]; 8];

    for index in 0..4 {
        let u = source[index].x;
        let v = source[index].y;
        let x = target[index].x;
        let y = target[index].y;
        let row = index * 2;

        matrix[row] = [u, v, 1.0, 0.0, 0.0, 0.0, -x * u, -x * v, x];
        matrix[row + 1] = [0.0, 0.0, 0.0, u, v, 1.0, -y * u, -y * v, y];
    }

    // Partial-pivot Gaussian elimination is stable for this small, validated system.
    for column in 0..8 {
        let pivot_row = (column..8)
            .max_by(|left, right| {
                matrix[*left][column]
                    .abs()
                    .total_cmp(&matrix[*right][column].abs())
            })
            .ok_or(TransformError::SingularTransform)?;

        let pivot = matrix[pivot_row][column];
        if !pivot.is_finite() || pivot.abs() <= EPSILON {
            return Err(TransformError::SingularTransform);
        }
        if pivot_row != column {
            matrix.swap(pivot_row, column);
        }

        let divisor = matrix[column][column];
        for value in matrix[column].iter_mut().skip(column) {
            *value /= divisor;
        }

        for row in 0..8 {
            if row == column {
                continue;
            }
            let factor = matrix[row][column];
            if factor == 0.0 {
                continue;
            }
            let pivot_values = matrix[column];
            for (value, pivot_value) in matrix[row].iter_mut().zip(pivot_values.iter()).skip(column)
            {
                *value -= factor * *pivot_value;
            }
        }
    }

    let mut result = [0.0_f64; 9];
    for index in 0..8 {
        result[index] = matrix[index][8];
    }
    result[8] = 1.0;

    if result.iter().all(|value| value.is_finite()) {
        Ok(result)
    } else {
        Err(TransformError::SingularTransform)
    }
}

fn invert_3x3(matrix: [f64; 9]) -> Option<[f64; 9]> {
    let [a, b, c, d, e, f, g, h, i] = matrix;
    let cofactors = [
        e * i - f * h,
        c * h - b * i,
        b * f - c * e,
        f * g - d * i,
        a * i - c * g,
        c * d - a * f,
        d * h - e * g,
        b * g - a * h,
        a * e - b * d,
    ];
    let determinant = a * cofactors[0] + b * cofactors[3] + c * cofactors[6];
    if !determinant.is_finite() || determinant.abs() <= EPSILON {
        return None;
    }

    let mut inverse = cofactors;
    for value in &mut inverse {
        *value /= determinant;
    }
    inverse
        .iter()
        .all(|value| value.is_finite())
        .then_some(inverse)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < 1.0e-7,
            "expected {actual} ≈ {expected}",
        );
    }

    #[test]
    fn rectangle_maps_as_an_affine_scale_and_translation() {
        let transform = ProjectiveTransform::from_quad(Quad::new(
            Point::new(10.0, 20.0),
            Point::new(50.0, 20.0),
            Point::new(50.0, 80.0),
            Point::new(10.0, 80.0),
        ))
        .unwrap();

        let destination = transform
            .source_to_destination(Point::new(0.25, 0.75))
            .unwrap();
        approx(destination.x, 20.0);
        approx(destination.y, 65.0);

        let source = transform.destination_to_source(destination).unwrap();
        approx(source.x, 0.25);
        approx(source.y, 0.75);
    }

    #[test]
    fn trapezoid_uses_projective_mapping_and_round_trips_interior_points() {
        let transform = ProjectiveTransform::from_quad(Quad::new(
            Point::new(0.0, 0.0),
            Point::new(100.0, 0.0),
            Point::new(78.0, 100.0),
            Point::new(22.0, 100.0),
        ))
        .unwrap();

        for source in [
            Point::new(0.0, 0.0),
            Point::new(1.0, 0.0),
            Point::new(1.0, 1.0),
            Point::new(0.0, 1.0),
            Point::new(0.5, 0.5),
            Point::new(0.13, 0.82),
            Point::new(0.91, 0.27),
        ] {
            let destination = transform.source_to_destination(source).unwrap();
            let actual = transform.destination_to_source(destination).unwrap();
            approx(actual.x, source.x);
            approx(actual.y, source.y);
        }
    }

    #[test]
    fn sampling_rejects_points_outside_the_transformed_image() {
        let transform = ProjectiveTransform::from_quad(Quad::new(
            Point::new(10.0, 10.0),
            Point::new(90.0, 10.0),
            Point::new(70.0, 90.0),
            Point::new(20.0, 90.0),
        ))
        .unwrap();

        assert!(
            transform
                .sample_coordinates(Point::new(50.0, 50.0))
                .is_some()
        );
        assert_eq!(transform.sample_coordinates(Point::new(0.0, 0.0)), None);
    }

    #[test]
    fn rejects_a_bow_tie_or_self_intersecting_quad() {
        let quad = Quad::new(
            Point::new(0.0, 0.0),
            Point::new(100.0, 100.0),
            Point::new(0.0, 100.0),
            Point::new(100.0, 0.0),
        );
        assert_eq!(
            ProjectiveTransform::from_quad(quad).unwrap_err(),
            TransformError::NonConvexQuad,
        );
    }

    #[test]
    fn rejects_degenerate_edges_and_non_finite_coordinates() {
        let flat = Quad::new(
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(20.0, 0.0),
            Point::new(30.0, 0.0),
        );
        assert_eq!(
            ProjectiveTransform::from_quad(flat).unwrap_err(),
            TransformError::DegenerateQuad,
        );

        let invalid = Quad::new(
            Point::new(f64::NAN, 0.0),
            Point::new(10.0, 0.0),
            Point::new(10.0, 10.0),
            Point::new(0.0, 10.0),
        );
        assert_eq!(
            ProjectiveTransform::from_quad(invalid).unwrap_err(),
            TransformError::NonFiniteOrOutOfRangePoint,
        );
    }

    #[test]
    fn rejects_coordinates_outside_the_supported_numeric_range() {
        let quad = Quad::new(
            Point::new(0.0, 0.0),
            Point::new(MAX_ABS_COORDINATE * 2.0, 0.0),
            Point::new(MAX_ABS_COORDINATE * 2.0, 10.0),
            Point::new(0.0, 10.0),
        );
        assert_eq!(
            ProjectiveTransform::from_quad(quad).unwrap_err(),
            TransformError::NonFiniteOrOutOfRangePoint,
        );
    }
}
