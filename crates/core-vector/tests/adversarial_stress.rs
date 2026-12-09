use core_model::CanvasSize;
use core_vector::{
    Bounds, Color, FlattenOptions, MAX_FLATTENED_SEGMENTS, MAX_FLATTENED_SUBPATHS, NodeKind,
    PathCommand, PathGeometry, Point, StrokeCap, StrokeJoin, StrokeStyle, VectorDocument,
    VectorError, VectorNode, flatten_path,
};

fn path(commands: Vec<PathCommand>) -> PathGeometry {
    PathGeometry { commands }
}

fn opts(tolerance: f64, max_segments: usize) -> FlattenOptions {
    FlattenOptions::new(tolerance, max_segments)
}

#[test]
fn empty_path_is_rejected_without_panicking() {
    assert!(matches!(
        flatten_path(&path(Vec::new()), FlattenOptions::default()),
        Err(VectorError::InvalidGeometry(_))
    ));
}

#[test]
fn move_only_and_degenerate_bezier_paths_are_finite_and_deterministic() {
    let move_only = path(vec![PathCommand::MoveTo(Point::new(4.0, -2.0))]);
    let result = flatten_path(&move_only, opts(0.25, 8)).expect("move-only path is valid");
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].points, vec![Point::new(4.0, -2.0)]);

    let degenerate = path(vec![
        PathCommand::MoveTo(Point::new(7.0, 9.0)),
        PathCommand::QuadTo {
            control: Point::new(7.0, 9.0),
            to: Point::new(7.0, 9.0),
        },
        PathCommand::CubicTo {
            control1: Point::new(7.0, 9.0),
            control2: Point::new(7.0, 9.0),
            to: Point::new(7.0, 9.0),
        },
    ]);
    let first = flatten_path(&degenerate, opts(0.25, 8)).expect("degenerate curves are valid");
    let second = flatten_path(&degenerate, opts(0.25, 8)).expect("repeat flatten succeeds");
    assert_eq!(first, second);
    assert_eq!(first[0].points, vec![Point::new(7.0, 9.0)]);
    assert!(first.iter().flat_map(|s| &s.points).all(|p| p.is_finite()));
}

#[test]
fn non_finite_coordinates_and_tolerances_are_rejected() {
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let source = path(vec![PathCommand::MoveTo(Point::new(bad, 0.0))]);
        assert!(matches!(
            flatten_path(&source, opts(0.25, 8)),
            Err(VectorError::InvalidGeometry(_))
        ));
    }

    let source = path(vec![
        PathCommand::MoveTo(Point::new(0.0, 0.0)),
        PathCommand::LineTo(Point::new(1.0, 1.0)),
    ]);
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(matches!(
            flatten_path(&source, opts(bad, 8)),
            Err(VectorError::InvalidGeometry(_))
        ));
    }
}

#[test]
fn finite_but_extreme_coordinates_fail_closed_on_arithmetic_overflow() {
    let source = path(vec![
        PathCommand::MoveTo(Point::new(-f64::MAX, 0.0)),
        PathCommand::CubicTo {
            control1: Point::new(-f64::MAX / 2.0, f64::MAX),
            control2: Point::new(f64::MAX / 2.0, -f64::MAX),
            to: Point::new(f64::MAX, 0.0),
        },
    ]);
    assert!(matches!(
        flatten_path(&source, opts(0.25, 128)),
        Err(VectorError::InvalidGeometry(_))
    ));
}

#[test]
fn caller_segment_budget_is_enforced_before_unbounded_output_growth() {
    let source = path(vec![
        PathCommand::MoveTo(Point::new(0.0, 0.0)),
        PathCommand::CubicTo {
            control1: Point::new(0.0, 100.0),
            control2: Point::new(100.0, -100.0),
            to: Point::new(100.0, 0.0),
        },
    ]);
    assert!(matches!(
        flatten_path(&source, opts(0.001, 1)),
        Err(VectorError::TooManyFlattenedSegments) | Err(VectorError::FlatteningDepthExceeded)
    ));
    assert!(matches!(
        flatten_path(&source, opts(0.25, MAX_FLATTENED_SEGMENTS + 1)),
        Err(VectorError::TooManyFlattenedSegments)
    ));
}

#[test]
fn subpath_budget_is_enforced_for_move_only_input() {
    let commands = (0..=MAX_FLATTENED_SUBPATHS)
        .map(|index| PathCommand::MoveTo(Point::new(index as f64, 0.0)))
        .collect();
    let source = path(commands);
    assert!(matches!(
        flatten_path(&source, opts(0.25, 1)),
        Err(VectorError::TooManyFlattenedSubpaths)
    ));
}

#[test]
fn zero_width_and_non_finite_strokes_are_rejected_at_the_style_boundary() {
    let style = |width| StrokeStyle {
        color: Color::BLACK,
        width,
        cap: StrokeCap::Butt,
        join: StrokeJoin::Miter,
        miter_limit: 4.0,
        dash_array: Vec::new(),
    };

    assert!(matches!(
        style(0.0).validate(),
        Err(VectorError::InvalidStyle(_))
    ));
    assert!(matches!(
        style(f64::NAN).validate(),
        Err(VectorError::InvalidStyle(_))
    ));
    assert!(style(1.0).validate().is_ok());
}

#[test]
fn generated_finite_cubics_are_repeatable_and_respect_the_segment_cap() {
    // Deterministic property-style sweep without adding a runtime dependency.
    for seed in 1_u64..=128 {
        let scale = (seed % 17 + 1) as f64;
        let source = path(vec![
            PathCommand::MoveTo(Point::new(0.0, 0.0)),
            PathCommand::CubicTo {
                control1: Point::new(scale * 1.7, scale * 13.0),
                control2: Point::new(scale * 18.0, -scale * 11.0),
                to: Point::new(scale * 24.0, scale * 0.5),
            },
        ]);
        let first = flatten_path(&source, opts(0.2, 4096)).expect("bounded cubic should flatten");
        let second = flatten_path(&source, opts(0.2, 4096)).expect("repeat flatten succeeds");
        assert_eq!(first, second, "non-deterministic output for seed {seed}");
        let segment_count: usize = first
            .iter()
            .map(|subpath| subpath.points.len().saturating_sub(1))
            .sum();
        assert!(
            segment_count <= 4096,
            "segment cap exceeded for seed {seed}"
        );
        assert!(first.iter().flat_map(|s| &s.points).all(|p| p.is_finite()));
    }
}

#[test]
fn bounds_reject_extents_that_overflow_dimensions() {
    assert!(Bounds::new(-f64::MAX, 0.0, f64::MAX, 1.0).is_err());
    assert!(Bounds::new(0.0, -f64::MAX, 1.0, f64::MAX).is_err());
}

#[test]
fn extreme_finite_polygon_keeps_boundary_and_interior_fill_hits() {
    let extent = f64::MAX / 2.0;
    let mut document = VectorDocument::new(
        "extreme finite polygon",
        CanvasSize::new(256, 256).expect("canvas dimensions are valid"),
    )
    .expect("vector document is valid");
    let layer = document.layers()[0].id();
    let id = document.allocate_node_id().expect("node ID");

    let polygon = VectorNode::new(
        id,
        NodeKind::Polygon {
            points: vec![
                Point::new(-extent, -extent),
                Point::new(extent, -extent),
                Point::new(extent, extent),
                Point::new(-extent, extent),
            ],
        },
    );
    document
        .add_node(layer, 0, polygon)
        .expect("finite extreme polygon is valid");

    let boundary = document
        .hit_test_fills(Point::new(0.0, extent), 0.0)
        .expect("boundary hit test should remain finite");
    assert_eq!(boundary.len(), 1);
    assert_eq!(boundary[0].node_id(), id);

    let interior = document
        .hit_test_fills(Point::new(0.0, 0.0), 0.0)
        .expect("interior hit test should remain finite");
    assert_eq!(interior.len(), 1);
    assert_eq!(interior[0].node_id(), id);
}
