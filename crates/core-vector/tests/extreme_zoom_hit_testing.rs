use core_model::CanvasSize;
use core_vector::{
    AffineTransform, HitTestOptions, NodeKind, RectGeometry, VectorDocument, VectorNode,
};

#[test]
fn exact_and_fill_hits_survive_extreme_uniform_zoom_scales() {
    let mut document = VectorDocument::new("Extreme zoom", CanvasSize::new(64, 64).unwrap())
        .expect("valid document");
    let layer = document.layers()[0].id();

    for (index, scale) in [1.0e-9_f64, 1.0e200_f64].into_iter().enumerate() {
        let id = document.allocate_node_id().expect("node ID");
        let node = VectorNode::new(
            id,
            NodeKind::Rect(RectGeometry {
                x: 0.0,
                y: 0.0,
                width: 10.0,
                height: 10.0,
                radius_x: 0.0,
                radius_y: 0.0,
            }),
        )
        .with_transform(AffineTransform::new(scale, 0.0, 0.0, scale, 0.0, 0.0))
        .expect("finite zoom transform");
        document
            .add_node(layer, index, node)
            .expect("insert zoomed rectangle");

        let point = core_vector::Point::new(5.0 * scale, 5.0 * scale);
        let fill_hits = document
            .hit_test_fills(point, 0.0)
            .expect("fill hit test should handle invertible zoom");
        assert!(fill_hits.iter().any(|hit| hit.node_id() == id));

        let exact_hits = document
            .hit_test(point, HitTestOptions::new(0.0, 0.25))
            .expect("exact hit test should handle invertible zoom");
        assert!(exact_hits.iter().any(|hit| hit.node_id() == id));
    }
}
