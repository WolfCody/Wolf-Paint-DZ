//! Editable vector scene graph for DZP.
//!
//! This crate is independent of raster storage and the Android UI. The vector
//! document is an editable CPU model; rasterization and SVG import/export are
//! separate Stage 3 components.

mod document;
mod geometry;
mod path;

pub use document::{
    ObjectId, TextAnchor, UnknownSvgElementView, VectorDocument, VectorLayer, VectorLayerId,
    VectorObject, VectorObjectKind, VectorShape, VectorText, MAX_CANVAS_DIMENSION,
    MAX_CANVAS_PIXELS, MAX_GROUP_DEPTH, MAX_LAYERS, MAX_NAME_BYTES, MAX_OBJECTS,
    MAX_RAW_SVG_ELEMENT_BYTES, MAX_TEXT_BYTES,
};
pub use geometry::{
    AffineTransform, Color, FillRule, LineCap, LineJoin, Point, VectorStyle,
};
pub use path::{NodeId, PathCommand, PathCommandData, VectorPath, MAX_PATH_COMMANDS};

use std::fmt;

/// Failure to validate or mutate an editable vector document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VectorError {
    InvalidCanvas,
    InvalidName,
    InvalidGeometry,
    InvalidPath,
    InvalidStyle,
    InvalidText,
    InvalidSvgElement,
    LayerNotFound,
    ObjectNotFound,
    NotAGroup,
    LayerLocked,
    DuplicateId,
    IdExhausted,
    LimitExceeded,
    AllocationFailed,
}

impl fmt::Display for VectorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::InvalidCanvas => "invalid vector canvas dimensions",
            Self::InvalidName => "invalid vector document or layer name",
            Self::InvalidGeometry => "vector geometry contains invalid coordinates or dimensions",
            Self::InvalidPath => "invalid vector path command sequence",
            Self::InvalidStyle => "invalid vector paint style",
            Self::InvalidText => "invalid vector text data",
            Self::InvalidSvgElement => "invalid preserved SVG element",
            Self::LayerNotFound => "vector layer was not found",
            Self::ObjectNotFound => "vector object was not found",
            Self::NotAGroup => "vector object is not a group",
            Self::LayerLocked => "vector layer is locked",
            Self::DuplicateId => "duplicate vector identifier",
            Self::IdExhausted => "vector identifier space exhausted",
            Self::LimitExceeded => "vector document exceeds a configured safety limit",
            Self::AllocationFailed => "unable to reserve vector document memory",
        };
        f.write_str(message)
    }
}

impl std::error::Error for VectorError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn circle() -> VectorShape {
        VectorShape::Circle {
            center: Point::new(20.0, 20.0),
            radius: 8.0,
        }
    }

    #[test]
    fn canvas_limits_match_the_raster_document_contract() {
        assert!(VectorDocument::new("Vector", 1024, 768).is_ok());
        assert_eq!(
            VectorDocument::new("Vector", 0, 768).unwrap_err(),
            VectorError::InvalidCanvas
        );
        assert_eq!(
            VectorDocument::new("Vector", 32_769, 1).unwrap_err(),
            VectorError::InvalidCanvas
        );
        assert_eq!(
            VectorDocument::new("Vector", 32_768, 32_768).unwrap_err(),
            VectorError::InvalidCanvas
        );
    }

    #[test]
    fn object_ids_are_stable_and_not_reused_after_removal() {
        let mut document = VectorDocument::new("Vector", 512, 512).unwrap();
        let layer = document.layers()[0].id();
        let first = document
            .add_shape(layer, circle(), AffineTransform::IDENTITY, VectorStyle::default())
            .unwrap();
        let second = document
            .add_shape(
                layer,
                VectorShape::Rect {
                    x: 4.0,
                    y: 4.0,
                    width: 20.0,
                    height: 12.0,
                    rx: 0.0,
                    ry: 0.0,
                },
                AffineTransform::IDENTITY,
                VectorStyle::default(),
            )
            .unwrap();

        assert!(document.remove_object(first).unwrap());
        let third = document
            .add_shape(
                layer,
                VectorShape::Line {
                    start: Point::new(0.0, 0.0),
                    end: Point::new(40.0, 40.0),
                },
                AffineTransform::IDENTITY,
                VectorStyle::default(),
            )
            .unwrap();

        assert!(first.get() < second.get());
        assert!(second.get() < third.get());
        assert!(document.object(first).is_none());
        assert!(document.object(second).is_some());
        assert!(document.object(third).is_some());
        document.validate().unwrap();
    }

    #[test]
    fn groups_own_nested_objects_and_removal_is_recursive() {
        let mut document = VectorDocument::new("Vector", 512, 512).unwrap();
        let layer = document.layers()[0].id();
        let group = document
            .add_group(layer, AffineTransform::IDENTITY, VectorStyle::default())
            .unwrap();
        let child = document
            .add_shape_to_group(
                group,
                VectorShape::Ellipse {
                    center: Point::new(32.0, 32.0),
                    rx: 12.0,
                    ry: 8.0,
                },
                AffineTransform::IDENTITY,
                VectorStyle::default(),
            )
            .unwrap();

        assert_eq!(document.object(group).unwrap().children().len(), 1);
        assert!(document.object(child).is_some());
        assert!(document.remove_object(group).unwrap());
        assert!(document.object(group).is_none());
        assert!(document.object(child).is_none());
        document.validate().unwrap();
    }

    #[test]
    fn locked_layers_reject_object_mutations() {
        let mut document = VectorDocument::new("Vector", 256, 256).unwrap();
        let layer = document.layers()[0].id();
        let object = document
            .add_shape(
                layer,
                circle(),
                AffineTransform::IDENTITY,
                VectorStyle::default(),
            )
            .unwrap();
        document.set_layer_locked(layer, true).unwrap();

        assert_eq!(
            document.set_object_transform(object, AffineTransform::IDENTITY),
            Err(VectorError::LayerLocked)
        );
        assert_eq!(document.remove_object(object), Err(VectorError::LayerLocked));
        assert!(document.object(object).is_some());
    }

    #[test]
    fn path_commands_receive_stable_node_ids() {
        let mut document = VectorDocument::new("Vector", 256, 256).unwrap();
        let layer = document.layers()[0].id();
        let object = document
            .add_path(
                layer,
                vec![
                    PathCommandData::MoveTo(Point::new(1.0, 1.0)),
                    PathCommandData::CubicTo {
                        control1: Point::new(5.0, 1.0),
                        control2: Point::new(5.0, 8.0),
                        to: Point::new(10.0, 8.0),
                    },
                    PathCommandData::Close,
                ],
                AffineTransform::IDENTITY,
                VectorStyle::default(),
            )
            .unwrap();
        let commands = document.object(object).unwrap().path().unwrap().commands();
        assert_eq!(commands.len(), 3);
        assert!(commands[0].id().get() < commands[1].id().get());
        assert!(commands[1].id().get() < commands[2].id().get());

        let old_node_id = commands[0].id();
        document
            .replace_path(
                object,
                vec![
                    PathCommandData::MoveTo(Point::new(2.0, 2.0)),
                    PathCommandData::LineTo(Point::new(20.0, 20.0)),
                ],
            )
            .unwrap();
        let new_node_id = document.object(object).unwrap().path().unwrap().commands()[0].id();
        assert_ne!(old_node_id, new_node_id);
        document.validate().unwrap();
    }

    #[test]
    fn malformed_paths_and_non_finite_geometry_are_rejected() {
        let mut document = VectorDocument::new("Vector", 256, 256).unwrap();
        let layer = document.layers()[0].id();

        assert_eq!(
            document.add_path(
                layer,
                vec![PathCommandData::LineTo(Point::new(4.0, 4.0))],
                AffineTransform::IDENTITY,
                VectorStyle::default(),
            ),
            Err(VectorError::InvalidPath)
        );
        assert_eq!(
            document.add_shape(
                layer,
                VectorShape::Circle {
                    center: Point::new(f64::NAN, 0.0),
                    radius: 4.0,
                },
                AffineTransform::IDENTITY,
                VectorStyle::default(),
            ),
            Err(VectorError::InvalidGeometry)
        );
        assert_eq!(
            document.add_shape(
                layer,
                VectorShape::Rect {
                    x: 0.0,
                    y: 0.0,
                    width: -1.0,
                    height: 10.0,
                    rx: 0.0,
                    ry: 0.0,
                },
                AffineTransform::IDENTITY,
                VectorStyle::default(),
            ),
            Err(VectorError::InvalidGeometry)
        );
    }

    #[test]
    fn unknown_svg_elements_are_preserved_as_bounded_opaque_payloads() {
        let mut document = VectorDocument::new("Vector", 256, 256).unwrap();
        let layer = document.layers()[0].id();
        let raw = "<filter id=\"soft-shadow\"><feGaussianBlur stdDeviation=\"3\"/></filter>";
        let object = document
            .add_shape(
                layer,
                VectorShape::UnknownSvgElement {
                    tag_name: "filter".into(),
                    raw_xml: raw.into(),
                },
                AffineTransform::IDENTITY,
                VectorStyle::default(),
            )
            .unwrap();

        let preserved = document.object(object).unwrap().unknown_svg_element().unwrap();
        assert_eq!(preserved.0, "filter");
        assert_eq!(preserved.1, raw);
        document.validate().unwrap();
    }

    #[test]
    fn layer_ids_are_stable_when_the_order_changes() {
        let mut document = VectorDocument::new("Vector", 256, 256).unwrap();
        let first = document.layers()[0].id();
        let second = document.add_layer("Ink").unwrap();
        document.move_layer(second, 0).unwrap();
        assert_eq!(document.layers()[0].id(), second);
        assert_eq!(document.layers()[1].id(), first);
        document.validate().unwrap();
    }

    #[test]
    fn invalid_style_does_not_publish_a_partial_object() {
        let mut document = VectorDocument::new("Vector", 256, 256).unwrap();
        let layer = document.layers()[0].id();
        let before = document.layers()[0].objects().len();

        let mut invalid_style = VectorStyle::default();
        invalid_style.opacity = f32::NAN;
        assert_eq!(
            document.add_shape(
                layer,
                circle(),
                AffineTransform::IDENTITY,
                invalid_style,
            ),
            Err(VectorError::InvalidStyle)
        );
        assert_eq!(document.layers()[0].objects().len(), before);
    }
}
