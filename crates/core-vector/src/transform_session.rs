//! Vector object picking and undoable transform gestures. A gesture previews any
//! number of pointer samples, then commits exactly one fixed-size history record.

use std::{collections::VecDeque, sync::Arc};

use crate::{
    AffineTransform, Color, HitTestOptions, NodeId, NodeKind, NodeStyle, Point, SelectionTarget,
    VectorDocument, VectorError, VectorLayer, VectorLayerId, VectorNode, VectorSelection,
    editing::inverse_linear_components, find_node, find_parent_of, find_siblings,
};

pub const TRANSFORM_HISTORY_LIMIT: usize = 128;
/// Bound authored polyline data retained by Undo/Redo.
pub const MAX_AUTHORED_STROKE_POINTS: usize = 2048;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransformEditError {
    GestureActive,
    NoGesture,
    NoSelection,
    SingularParent,
    Scene(VectorError),
}

impl std::fmt::Display for TransformEditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::GestureActive => f.write_str("a vector transform gesture is active"),
            Self::NoGesture => f.write_str("no vector transform gesture is active"),
            Self::NoSelection => f.write_str("select a vector object before transforming"),
            Self::SingularParent => f.write_str("parent transform cannot be inverted"),
            Self::Scene(error) => write!(f, "{error}"),
        }
    }
}
impl std::error::Error for TransformEditError {}

impl From<VectorError> for TransformEditError {
    fn from(error: VectorError) -> Self {
        Self::Scene(error)
    }
}
type Result<T> = std::result::Result<T, TransformEditError>;

#[derive(Clone, Copy)]
struct Record {
    target: SelectionTarget,
    before: AffineTransform,
    after: AffineTransform,
}

#[derive(Clone)]
enum Change {
    Transform(Record),
    Recolor {
        target: SelectionTarget,
        before: PaintColors,
        after: PaintColors,
    },
    Delete {
        target: SelectionTarget,
        parent: Option<NodeId>,
        index: usize,
        node: Arc<VectorNode>,
    },
    Add {
        layer: VectorLayerId,
        index: usize,
        node: Arc<VectorNode>,
    },
}

type PaintColors = (Option<Color>, Option<Color>);

fn paint_colors(style: &NodeStyle) -> PaintColors {
    (style.fill, style.stroke.as_ref().map(|stroke| stroke.color))
}

#[derive(Clone, Copy)]
struct Gesture {
    record: Record,
    parent: AffineTransform,
    inverse_parent: AffineTransform,
}

/// Owns the editable vector document so history cannot be applied after an external
/// mutation has invalidated node identities. Selection is UI state, not saved history.
pub struct VectorTransformSession {
    document: VectorDocument,
    selection: VectorSelection,
    gesture: Option<Gesture>,
    undo: VecDeque<Change>,
    redo: Vec<Change>,
}

impl VectorTransformSession {
    pub fn new(document: VectorDocument) -> Self {
        Self {
            document,
            selection: VectorSelection::default(),
            gesture: None,
            undo: VecDeque::new(),
            redo: Vec::new(),
        }
    }

    /// Includes temporary transforms for live canvas preview.
    pub fn preview_document(&self) -> &VectorDocument {
        &self.document
    }

    /// Do not persist an uncommitted preview.
    pub fn committed_document(&self) -> Result<&VectorDocument> {
        self.require_idle()?;
        Ok(&self.document)
    }

    pub fn into_document(mut self) -> Result<VectorDocument> {
        if self.gesture.is_some() {
            self.cancel_transform()?;
        }
        Ok(self.document)
    }

    pub fn selected(&self) -> Option<SelectionTarget> {
        self.selection.target()
    }

    /// Select by ID for a Layers/object list. Locked objects can be inspected
    /// but cannot start an edit.
    pub fn select(&mut self, target: SelectionTarget) -> Result<()> {
        self.require_idle()?;
        self.selection.select(&self.document, target)?;
        Ok(())
    }

    /// Pick the topmost visible, editable object using model geometry, not just its AABB.
    pub fn pick(
        &mut self,
        point: Point,
        options: HitTestOptions,
    ) -> Result<Option<SelectionTarget>> {
        self.require_idle()?;
        let hits = self.document.hit_test(point, options)?;
        let hit = hits.into_iter().find(|hit| {
            self.document
                .layers()
                .iter()
                .any(|layer| layer.id() == hit.layer_id() && !layer.locked())
        });
        if let Some(hit) = hit {
            self.selection.select(
                &self.document,
                SelectionTarget::new(hit.layer_id(), hit.node_id()),
            )?;
        } else {
            self.selection.clear();
        }
        Ok(self.selected())
    }

    /// Add an editor-authored primitive to the topmost visible, unlocked layer.
    /// Unlike imported scenes, these new history entries have a fixed data limit.
    pub fn add_shape(&mut self, kind: NodeKind, style: NodeStyle) -> Result<SelectionTarget> {
        self.require_idle()?;
        let supported = match &kind {
            NodeKind::Rect(_) | NodeKind::Ellipse(_) | NodeKind::Line(_) => true,
            NodeKind::Polyline { points } => {
                (2..=MAX_AUTHORED_STROKE_POINTS).contains(&points.len())
            }
            _ => false,
        };
        if !supported
            || style
                .stroke
                .as_ref()
                .is_some_and(|stroke| !stroke.dash_array.is_empty())
        {
            return Err(VectorError::InvalidGeometry("unsupported authored shape").into());
        }
        self.reserve_undo()?;
        let (layer, index) = self
            .document
            .layers()
            .iter()
            .rev()
            .find(|layer| layer.visible() && !layer.locked())
            .map(|layer| (layer.id(), layer.nodes().len()))
            .ok_or(VectorError::LayerLocked)?;
        // add_node advances the cursor only after validating/inserting the shape.
        let id = NodeId::from_raw(self.document.next_node_id).ok_or(VectorError::IdExhausted)?;
        let node = Arc::new(VectorNode::new(id, kind).with_style(style)?);
        self.document.add_node(layer, index, (*node).clone())?;
        let target = SelectionTarget::new(layer, id);
        self.selection.select(&self.document, target)?;
        self.record(Change::Add { layer, index, node });
        Ok(target)
    }

    fn selected_leaf(&self) -> Option<(SelectionTarget, &VectorLayer, &VectorNode)> {
        let target = self.selected()?;
        let layer =
            self.document.layers().iter().find(|layer| {
                layer.id() == target.layer_id() && layer.visible() && !layer.locked()
            })?;
        let node = find_node(layer.nodes(), target.node_id())?;
        // Keep undo memory bounded even for documents created outside this UI.
        let supported = match node.kind() {
            NodeKind::Rect(_) | NodeKind::Ellipse(_) | NodeKind::Line(_) => true,
            NodeKind::Polyline { points } => points.len() <= MAX_AUTHORED_STROKE_POINTS,
            _ => false,
        };
        (supported
            && node
                .style()
                .stroke
                .as_ref()
                .is_none_or(|s| s.dash_array.is_empty()))
        .then_some((target, layer, node))
    }

    pub fn selected_paint(&self) -> Option<Color> {
        let (_, _, node) = self.selected_leaf()?;
        let (fill, stroke) = paint_colors(node.style());
        fill.or(stroke)
    }

    /// Repaint the selected shape without changing geometry, transform, or paint channels.
    pub fn recolor_selected(&mut self, color: Color) -> Result<bool> {
        self.require_idle()?;
        let Some((target, _, node)) = self.selected_leaf() else {
            return Ok(false);
        };
        let before = paint_colors(node.style());
        let after = (before.0.map(|_| color), before.1.map(|_| color));
        if before == after {
            return Ok(false);
        }
        self.reserve_undo()?;
        self.apply_colors(target, after)?;
        self.record(Change::Recolor {
            target,
            before,
            after,
        });
        Ok(true)
    }

    pub fn can_delete_selected(&self) -> bool {
        self.gesture.is_none() && self.selected_leaf().is_some()
    }

    /// Delete an editable leaf. Undo restores its original ID, parent, and stacking order.
    pub fn delete_selected(&mut self) -> Result<bool> {
        self.require_idle()?;
        let Some((target, layer, _)) = self.selected_leaf() else {
            return Ok(false);
        };
        let parent =
            find_parent_of(layer.nodes(), target.node_id()).ok_or(VectorError::MissingNode)?;
        let index = find_siblings(layer.nodes(), parent)
            .and_then(|nodes| nodes.iter().position(|node| node.id() == target.node_id()))
            .ok_or(VectorError::MissingNode)?;
        self.reserve_undo()?;
        let node = Arc::new(self.remove(target)?);
        self.record(Change::Delete {
            target,
            parent,
            index,
            node,
        });
        Ok(true)
    }

    fn apply_colors(&mut self, target: SelectionTarget, colors: PaintColors) -> Result<()> {
        let layer = self
            .document
            .layers()
            .iter()
            .find(|layer| layer.id() == target.layer_id())
            .ok_or(VectorError::MissingLayer)?;
        let mut style = find_node(layer.nodes(), target.node_id())
            .ok_or(VectorError::MissingNode)?
            .style()
            .clone();
        style.fill = colors.0;
        if let Some((stroke, color)) = style.stroke.as_mut().zip(colors.1) {
            stroke.color = color;
        }
        self.document
            .set_node_style(target.layer_id(), target.node_id(), style)?;
        Ok(())
    }

    fn remove(&mut self, target: SelectionTarget) -> Result<VectorNode> {
        let node = self
            .document
            .remove_node(target.layer_id(), target.node_id())?;
        if self.selected() == Some(target) {
            self.selection.clear();
        }
        Ok(node)
    }

    fn reserve_undo(&mut self) -> Result<()> {
        if self.undo.len() < TRANSFORM_HISTORY_LIMIT {
            self.undo
                .try_reserve(1)
                .map_err(|_| VectorError::AllocationFailed)?;
        }
        Ok(())
    }

    fn record(&mut self, change: Change) {
        if self.undo.len() == TRANSFORM_HISTORY_LIMIT {
            self.undo.pop_front();
        }
        self.undo.push_back(change);
        self.redo.clear();
    }

    pub fn has_active_transform(&self) -> bool {
        self.gesture.is_some()
    }

    pub fn begin_transform(&mut self) -> Result<()> {
        self.require_idle()?;
        let target = self.selected().ok_or(TransformEditError::NoSelection)?;
        let layer = self
            .document
            .layers()
            .iter()
            .find(|layer| layer.id() == target.layer_id())
            .ok_or(VectorError::MissingLayer)?;
        if layer.locked() {
            return Err(VectorError::LayerLocked.into());
        }
        let (node, parent) =
            find_with_parent(layer.nodes(), target.node_id(), AffineTransform::IDENTITY)
                .ok_or(VectorError::MissingNode)?;
        let inverse_parent = inverse_affine(parent).ok_or(TransformEditError::SingularParent)?;
        let before = node.transform();
        self.reserve_undo()?;
        self.gesture = Some(Gesture {
            record: Record {
                target,
                before,
                after: before,
            },
            parent,
            inverse_parent,
        });
        Ok(())
    }

    /// Apply a canvas-space transform relative to the start of the gesture.
    /// Sending the same matrix twice does not compound it. Translate, rotate or
    /// scale about a canvas pivot even when the object is nested under a group.
    pub fn update_transform(&mut self, delta: AffineTransform) -> Result<()> {
        let gesture = self.gesture.ok_or(TransformEditError::NoGesture)?;
        if !delta.is_finite() {
            return Err(VectorError::InvalidGeometry("transform delta must be finite").into());
        }
        let Record { target, before, .. } = gesture.record;
        let after = if delta == AffineTransform::IDENTITY {
            before
        } else {
            before
                .then(gesture.parent)
                .then(delta)
                .then(gesture.inverse_parent)
        };
        self.apply(target, after)?;
        if let Some(active) = &mut self.gesture {
            active.record.after = after;
        }
        Ok(())
    }

    /// Returns false for a no-op gesture. A no-op does not clear Redo.
    pub fn commit_transform(&mut self) -> Result<bool> {
        let gesture = self.gesture.take().ok_or(TransformEditError::NoGesture)?;
        if gesture.record.before == gesture.record.after {
            return Ok(false);
        }
        self.record(Change::Transform(gesture.record));
        Ok(true)
    }

    pub fn cancel_transform(&mut self) -> Result<()> {
        let record = self.gesture.ok_or(TransformEditError::NoGesture)?.record;
        self.apply(record.target, record.before)?;
        self.gesture = None;
        Ok(())
    }

    pub fn can_undo(&self) -> bool {
        self.gesture.is_none() && !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        self.gesture.is_none() && !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> Result<bool> {
        self.require_idle()?;
        let Some(change) = self.undo.back().cloned() else {
            return Ok(false);
        };
        self.redo
            .try_reserve(1)
            .map_err(|_| VectorError::AllocationFailed)?;
        match &change {
            Change::Transform(record) => self.apply(record.target, record.before)?,
            Change::Add { layer, node, .. } => {
                self.remove(SelectionTarget::new(*layer, node.id()))?;
            }
            Change::Recolor { target, before, .. } => self.apply_colors(*target, *before)?,
            Change::Delete {
                target,
                parent,
                index,
                node,
            } => {
                self.document.insert_node_at(
                    target.layer_id(),
                    *parent,
                    *index,
                    (**node).clone(),
                )?;
                self.selection.select(&self.document, *target)?;
            }
        }
        self.undo.pop_back();
        self.redo.push(change);
        Ok(true)
    }

    pub fn redo(&mut self) -> Result<bool> {
        self.require_idle()?;
        let Some(change) = self.redo.last().cloned() else {
            return Ok(false);
        };
        self.reserve_undo()?;
        match &change {
            Change::Transform(record) => self.apply(record.target, record.after)?,
            Change::Add { layer, index, node } => {
                self.document.add_node(*layer, *index, (**node).clone())?;
            }
            Change::Recolor { target, after, .. } => self.apply_colors(*target, *after)?,
            Change::Delete { target, .. } => {
                self.remove(*target)?;
            }
        }
        self.redo.pop();
        self.undo.push_back(change);
        Ok(true)
    }

    fn apply(&mut self, target: SelectionTarget, value: AffineTransform) -> Result<()> {
        self.document
            .set_node_transform(target.layer_id(), target.node_id(), value)?;
        Ok(())
    }

    fn require_idle(&self) -> Result<()> {
        if self.gesture.is_some() {
            Err(TransformEditError::GestureActive)
        } else {
            Ok(())
        }
    }
}

fn find_with_parent(
    nodes: &[VectorNode],
    id: NodeId,
    parent: AffineTransform,
) -> Option<(&VectorNode, AffineTransform)> {
    for node in nodes {
        if node.id() == id {
            return Some((node, parent));
        }
        if let NodeKind::Group { children } = node.kind()
            && let Some(found) = find_with_parent(children, id, node.transform().then(parent))
        {
            return Some(found);
        }
    }
    None
}

fn inverse_affine(transform: AffineTransform) -> Option<AffineTransform> {
    let (a, b, c, d) = inverse_linear_components(transform)?;
    let inverse = AffineTransform::new(
        a,
        b,
        c,
        d,
        -(a * transform.e + c * transform.f),
        -(b * transform.e + d * transform.f),
    );
    inverse.is_finite().then_some(inverse)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RectGeometry, VectorDocument};
    use core_model::CanvasSize;

    fn rect(scene: &mut VectorDocument) -> VectorNode {
        VectorNode::new(
            scene.allocate_node_id().unwrap(),
            NodeKind::Rect(RectGeometry {
                x: 0.0,
                y: 0.0,
                width: 10.0,
                height: 10.0,
                radius_x: 0.0,
                radius_y: 0.0,
            }),
        )
    }

    fn nested(parent: AffineTransform) -> (VectorTransformSession, SelectionTarget) {
        let mut scene = VectorDocument::new("Vector", CanvasSize::new(200, 200).unwrap()).unwrap();
        let layer = scene.layers()[0].id();
        let leaf = rect(&mut scene);
        let target = SelectionTarget::new(layer, leaf.id());
        let group = VectorNode::new(
            scene.allocate_node_id().unwrap(),
            NodeKind::Group {
                children: vec![leaf],
            },
        )
        .with_transform(parent)
        .unwrap();
        scene.add_node(layer, 0, group).unwrap();
        (VectorTransformSession::new(scene), target)
    }

    fn translation(x: f64, y: f64) -> AffineTransform {
        AffineTransform::new(1.0, 0.0, 0.0, 1.0, x, y)
    }

    fn bounds(session: &VectorTransformSession, target: SelectionTarget) -> crate::Bounds {
        session
            .preview_document()
            .node_bounds(target.layer_id(), target.node_id())
            .unwrap()
            .unwrap()
    }

    #[test]
    fn recolor_and_delete_restore_nested_id_geometry_and_stacking_order() {
        let (mut session, target) = nested(translation(4.0, 9.0));
        let other = rect(&mut session.document);
        let group = session.document.layers()[0].nodes()[0].id();
        session
            .document
            .add_node_to_group(target.layer_id(), group, 1, other)
            .unwrap();
        session.select(target).unwrap();
        let original = session.document.layers().to_vec();
        let tint = Color::rgba(17, 30, 251, 37);
        assert!(session.recolor_selected(tint).unwrap());
        assert!(!session.recolor_selected(tint).unwrap());
        let painted = session.document.layers().to_vec();
        assert!(session.delete_selected().unwrap());
        assert!(session.selected().is_none());
        assert!(session.undo().unwrap());
        assert_eq!(session.document.layers(), painted);
        assert_eq!(session.selected(), Some(target));
        assert!(session.undo().unwrap());
        assert_eq!(session.document.layers(), original);
        assert!(session.redo().unwrap());
        assert_eq!(session.document.layers(), painted);
        assert!(session.redo().unwrap());
        assert_eq!(session.document.node_count(), 2);
        assert!(session.selected().is_none());
    }

    #[test]
    fn grouped_drag_is_world_space_and_repeat_samples_form_one_undo() {
        let parent = AffineTransform::new(0.0, 2.0, -2.0, 0.0, 40.0, 20.0);
        let (mut session, target) = nested(parent);
        let initial = bounds(&session, target);
        session.select(target).unwrap();
        session.begin_transform().unwrap();
        session.update_transform(translation(5.0, 6.0)).unwrap();
        assert_eq!(bounds(&session, target).min(), Point::new(25.0, 26.0));
        session.update_transform(translation(5.0, 6.0)).unwrap();
        assert_eq!(bounds(&session, target).min(), Point::new(25.0, 26.0));
        assert!(matches!(
            session.committed_document(),
            Err(TransformEditError::GestureActive)
        ));
        assert!(session.commit_transform().unwrap());
        assert!(session.undo().unwrap());
        assert_eq!(bounds(&session, target), initial);
        assert!(!session.undo().unwrap());
        assert!(session.redo().unwrap());
        assert_eq!(bounds(&session, target).min(), Point::new(25.0, 26.0));
    }

    #[test]
    fn rotation_and_scale_share_one_canvas_pivot_and_one_history_record() {
        let (mut session, target) = nested(AffineTransform::IDENTITY);
        session.select(target).unwrap();
        session.begin_transform().unwrap();
        let pivot_delta = translation(-5.0, -5.0)
            .then(AffineTransform::new(0.0, 2.0, -2.0, 0.0, 0.0, 0.0))
            .then(translation(5.0, 5.0));
        session.update_transform(pivot_delta).unwrap();
        session.commit_transform().unwrap();
        assert_eq!(bounds(&session, target).min(), Point::new(-5.0, -5.0));
        assert_eq!(bounds(&session, target).max(), Point::new(15.0, 15.0));
        assert!(session.undo().unwrap());
        assert_eq!(bounds(&session, target).max(), Point::new(10.0, 10.0));
        assert!(!session.can_undo());
    }

    #[test]
    fn cancel_and_noop_preserve_redo_but_new_edit_clears_it() {
        let (mut session, target) = nested(AffineTransform::IDENTITY);
        session.select(target).unwrap();
        session.begin_transform().unwrap();
        session.update_transform(translation(11.0, 3.0)).unwrap();
        session.commit_transform().unwrap();
        session.undo().unwrap();
        session.begin_transform().unwrap();
        session.update_transform(translation(2.0, 4.0)).unwrap();
        assert!(!session.can_undo());
        assert!(!session.can_redo());
        session.cancel_transform().unwrap();
        assert!(session.can_redo());
        assert_eq!(bounds(&session, target).min(), Point::new(0.0, 0.0));
        session.begin_transform().unwrap();
        assert!(!session.commit_transform().unwrap());
        assert!(session.can_redo());
        session.begin_transform().unwrap();
        session.update_transform(translation(4.0, 0.0)).unwrap();
        session.commit_transform().unwrap();
        assert!(!session.can_redo());
        assert_eq!(bounds(&session, target).min(), Point::new(4.0, 0.0));
    }

    #[test]
    fn singular_parent_and_nonfinite_delta_leave_document_unchanged() {
        let (mut bad, target) = nested(AffineTransform::new(0.0, 0.0, 0.0, 1.0, 0.0, 0.0));
        bad.select(target).unwrap();
        assert_eq!(
            bad.begin_transform(),
            Err(TransformEditError::SingularParent)
        );
        let (mut session, target) = nested(AffineTransform::IDENTITY);
        let original = bounds(&session, target);
        session.select(target).unwrap();
        session.begin_transform().unwrap();
        assert!(
            session
                .update_transform(translation(f64::NAN, 2.0))
                .is_err()
        );
        assert_eq!(bounds(&session, target), original);
        assert!(!session.commit_transform().unwrap());
    }

    #[test]
    fn picking_skips_locked_overlay_and_a_miss_clears_selection() {
        let mut scene = VectorDocument::new("Vector", CanvasSize::new(80, 80).unwrap()).unwrap();
        let layer = scene.layers()[0].id();
        let lower = rect(&mut scene);
        let expected = SelectionTarget::new(layer, lower.id());
        scene.add_node(layer, 0, lower).unwrap();
        let overlay = scene.add_layer("Locked").unwrap();
        let upper = rect(&mut scene);
        let locked_target = SelectionTarget::new(overlay, upper.id());
        scene.add_node(overlay, 0, upper).unwrap();
        scene.set_layer_locked(overlay, true).unwrap();
        let mut session = VectorTransformSession::new(scene);
        let options = HitTestOptions::new(0.0, 0.2);
        assert_eq!(
            session.pick(Point::new(5.0, 5.0), options).unwrap(),
            Some(expected)
        );
        assert_eq!(session.pick(Point::new(40.0, 40.0), options).unwrap(), None);
        session.select(locked_target).unwrap();
        assert_eq!(
            session.begin_transform(),
            Err(VectorError::LayerLocked.into())
        );
    }

    #[test]
    fn history_is_bounded_and_does_not_change_node_ids() {
        let (mut session, target) = nested(AffineTransform::IDENTITY);
        session.select(target).unwrap();
        for _ in 0..TRANSFORM_HISTORY_LIMIT + 3 {
            session.begin_transform().unwrap();
            session.update_transform(translation(1.0, 0.0)).unwrap();
            session.commit_transform().unwrap();
        }
        let mut count = 0;
        while session.undo().unwrap() {
            count += 1;
        }
        assert_eq!(count, TRANSFORM_HISTORY_LIMIT);
        assert_eq!(session.selected(), Some(target));
        assert_eq!(bounds(&session, target).min(), Point::new(3.0, 0.0));
    }
}
