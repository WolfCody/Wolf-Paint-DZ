use core_model::CanvasSize;
use core_vector::{
    MAX_GROUP_DEPTH, NodeKind, Point, RectGeometry, VectorDocument, VectorError, VectorNode,
};

#[test]
fn cross_layer_reparent_rejects_a_tree_depth_overflow_transactionally() {
    let mut document = VectorDocument::new("Reparent depth", CanvasSize::new(64, 64).unwrap())
        .expect("valid document");
    let source_layer = document.layers()[0].id();
    let target_layer = document.add_layer("Target").expect("target layer");

    let mut deepest_group = VectorNode::new(
        document.allocate_node_id().expect("deepest group ID"),
        NodeKind::Group { children: Vec::new() },
    );
    let target_parent_id = deepest_group.id();
    for _ in 0..(MAX_GROUP_DEPTH - 1) {
        deepest_group = VectorNode::new(
            document.allocate_node_id().expect("ancestor group ID"),
            NodeKind::Group {
                children: vec![deepest_group],
            },
        );
    }
    document
        .add_node(target_layer, 0, deepest_group)
        .expect("insert maximum-depth group tree");

    let source_id = document.allocate_node_id().expect("source node ID");
    let source = VectorNode::new(
        source_id,
        NodeKind::Rect(RectGeometry {
            x: 0.0,
            y: 0.0,
            width: 8.0,
            height: 8.0,
            radius_x: 0.0,
            radius_y: 0.0,
        }),
    );
    document
        .add_node(source_layer, 0, source)
        .expect("insert source node");

    assert_eq!(
        document.reparent_node(
            source_layer,
            source_id,
            target_layer,
            Some(target_parent_id),
            0,
        ),
        Err(VectorError::TreeTooDeep)
    );
    assert!(document.node_bounds(source_layer, source_id).is_ok());
    assert_eq!(document.validate(), Ok(()));
    assert!(Point::new(0.0, 0.0).is_finite());
}
