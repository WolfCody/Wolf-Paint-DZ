use core_model::CanvasSize;
use core_vector::{HitTestOptions, NodeKind, Point, VectorDocument, VectorNode};

#[test]
fn extreme_finite_polygon_coordinates_do_not_silently_miss_the_fill() {
    let mut document = VectorDocument::new("Extreme hit test", CanvasSize::new(128, 128).unwrap())
        .expect("valid document");
    let layer = document.layers()[0].id();
    let id = document.allocate_node_id().expect("node id");
    let extent = f64::MAX / 4.0;
    let polygon = VectorNode::new(
        id,
        NodeKind::Polygon {
            points: vec![
                Point::new(-extent, -extent),
                Point::new(extent, -extent),
                Point::new(0.0, extent),
            ],
        },
    );
    document
        .add_node(layer, 0, polygon)
        .expect("insert polygon");

    let fill_hits = document
        .hit_test_fills(Point::new(0.0, 0.0), 0.0)
        .expect("finite coordinates should be handled safely");
    assert_eq!(fill_hits.len(), 1);
    assert_eq!(fill_hits[0].node_id(), id);

    let exact_hits = document
        .hit_test(Point::new(0.0, 0.0), HitTestOptions::new(0.0, 0.25))
        .expect("exact hit test should not overflow");
    assert_eq!(exact_hits.len(), 1);
    assert_eq!(exact_hits[0].node_id(), id);

    // The hit lies on the polygon's lower edge and takes the boundary fast path.
    let boundary_hits = document
        .hit_test_fills(Point::new(0.0, -extent), 0.0)
        .expect("boundary hit should be a successful result");
    assert_eq!(boundary_hits.len(), 1);
    assert_eq!(boundary_hits[0].node_id(), id);

    let exact_boundary_hits = document
        .hit_test(Point::new(0.0, -extent), HitTestOptions::new(0.0, 0.25))
        .expect("exact boundary hit should be a successful result");
    assert_eq!(exact_boundary_hits.len(), 1);
    assert_eq!(exact_boundary_hits[0].node_id(), id);
}
