//! Offline vector workspace; egui renders derived pixels, never owns the edit graph.

use std::path::{Path, PathBuf};

use core_model::CanvasSize;
use core_session::vector_project::{VectorProjectSnapshot, open_vector_project};
use core_vector::{
    AffineTransform, Color, EllipseGeometry, HitTestOptions, LineGeometry, NodeKind, NodeStyle,
    Point, RectGeometry, StrokeCap, StrokeJoin, StrokeStyle, VectorDocument, VectorLayerId,
    rasterize::{RasterizeError, RasterizedTile, rasterize_preview},
    transform_session::{LayerSettings, MAX_AUTHORED_STROKE_POINTS, VectorTransformSession},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tool {
    Select,
    Pen,
    Line,
    Rectangle,
    Ellipse,
}

pub(crate) struct VectorWorkspace {
    pub(crate) session: VectorTransformSession,
    path: Option<PathBuf>,
    revision: u64,
    saved_revision: Option<u64>,
}

impl VectorWorkspace {
    pub(crate) fn new(name: &str, canvas: CanvasSize) -> Result<Self, String> {
        let document = VectorDocument::new(name, canvas).map_err(|error| error.to_string())?;
        Ok(Self {
            session: VectorTransformSession::new(document),
            path: None,
            revision: 0,
            saved_revision: None,
        })
    }

    pub(crate) fn open(path: &Path) -> Result<Self, String> {
        let document = open_vector_project(path).map_err(|error| error.to_string())?;
        let candidate = Self {
            session: VectorTransformSession::new(document),
            path: Some(path.to_owned()),
            revision: 0,
            saved_revision: Some(0),
        };
        // Keep the old canvas intact if a project uses features not yet displayed.
        candidate.preview(384)?;
        Ok(candidate)
    }

    pub(crate) fn dirty(&self) -> bool {
        self.saved_revision != Some(self.revision)
    }

    /// Do not create a gallery entry for a new, untouched canvas.
    pub(crate) fn needs_autosave(&self) -> bool {
        self.revision != 0 && self.dirty()
    }

    fn note_change(&mut self, changed: bool) {
        if changed {
            self.revision = self.revision.wrapping_add(1);
        }
    }

    pub(crate) fn doc(&self) -> &VectorDocument {
        self.session.preview_document()
    }

    pub(crate) fn add_layer(&mut self) -> Result<bool, String> {
        let name = (1..=self.doc().layers().len() + 1)
            .map(|n| format!("Layer {n}"))
            .find(|name| !self.doc().layers().iter().any(|layer| layer.name() == name))
            .expect("one free name");
        self.session
            .add_layer(&name)
            .map_err(|error| error.to_string())?;
        self.note_change(true);
        Ok(true)
    }

    pub(crate) fn select_layer(&mut self, id: VectorLayerId) -> Result<bool, String> {
        self.session
            .select_layer(id)
            .map_err(|error| error.to_string())?;
        Ok(false)
    }

    pub(crate) fn remove_layer(&mut self, id: VectorLayerId) -> Result<bool, String> {
        let changed = self
            .session
            .remove_layer(id)
            .map_err(|error| error.to_string())?;
        self.note_change(changed);
        Ok(changed)
    }

    pub(crate) fn move_layer(&mut self, id: VectorLayerId, index: usize) -> Result<bool, String> {
        let changed = self
            .session
            .move_layer(id, index)
            .map_err(|error| error.to_string())?;
        self.note_change(changed);
        Ok(changed)
    }

    pub(crate) fn set_layer_settings(
        &mut self,
        id: VectorLayerId,
        settings: LayerSettings,
    ) -> Result<bool, String> {
        let changed = self
            .session
            .set_layer_settings(id, settings)
            .map_err(|error| error.to_string())?;
        self.note_change(changed);
        Ok(changed)
    }

    pub(crate) fn preview(&self, maximum: u32) -> Result<RasterizedTile, String> {
        let mut edge = maximum.clamp(1, 1024);
        loop {
            match rasterize_preview(self.doc(), edge) {
                Err(RasterizeError::WorkLimit) if edge > 96 => edge /= 2,
                result => return result.map_err(|error| error.to_string()),
            }
        }
    }

    pub(crate) fn add(
        &mut self,
        tool: Tool,
        start: Point,
        end: Point,
        samples: Vec<Point>,
        color: Color,
        stroke_width: f64,
    ) -> Result<bool, String> {
        let width = (end.x - start.x).abs();
        let height = (end.y - start.y).abs();
        let min_x = start.x.min(end.x);
        let min_y = start.y.min(end.y);
        let mut style = NodeStyle {
            fill: Some(color),
            ..NodeStyle::default()
        };
        let dot = tool == Tool::Pen && samples.len() == 1;
        let kind = match tool {
            Tool::Pen if dot && stroke_width.is_finite() && stroke_width > 0.0 => {
                NodeKind::Ellipse(EllipseGeometry {
                    center: samples[0],
                    radius_x: stroke_width / 2.0,
                    radius_y: stroke_width / 2.0,
                })
            }
            Tool::Pen if (2..=MAX_AUTHORED_STROKE_POINTS).contains(&samples.len()) => {
                NodeKind::Polyline { points: samples }
            }
            Tool::Line if width.hypot(height) >= 0.5 => NodeKind::Line(LineGeometry { start, end }),
            Tool::Rectangle if width >= 0.5 && height >= 0.5 => NodeKind::Rect(RectGeometry {
                x: min_x,
                y: min_y,
                width,
                height,
                radius_x: 0.0,
                radius_y: 0.0,
            }),
            Tool::Ellipse if width >= 0.5 && height >= 0.5 => NodeKind::Ellipse(EllipseGeometry {
                center: Point::new(min_x + width / 2.0, min_y + height / 2.0),
                radius_x: width / 2.0,
                radius_y: height / 2.0,
            }),
            _ => return Ok(false),
        };
        if matches!(tool, Tool::Pen | Tool::Line) && !dot {
            style.fill = None;
            style.stroke = Some(StrokeStyle {
                color,
                width: stroke_width,
                cap: StrokeCap::Round,
                join: StrokeJoin::Round,
                miter_limit: 4.0,
                dash_array: Vec::new(),
            });
        }
        self.session
            .add_shape(kind, style)
            .map_err(|error| error.to_string())?;
        self.note_change(true);
        Ok(true)
    }

    pub(crate) fn pick(&mut self, point: Point, tolerance: f64) -> Result<bool, String> {
        self.session
            .pick(
                point,
                HitTestOptions::new(tolerance, (tolerance / 8.0).max(0.05)),
            )
            .map(|target| target.is_some())
            .map_err(|error| error.to_string())
    }

    /// Apply one canvas-space operation around the selected object's center.
    pub(crate) fn transform_selection(&mut self, scale: f64, angle: f64) -> Result<bool, String> {
        let Some(target) = self.session.selected() else {
            return Ok(false);
        };
        let Some(bounds) = self
            .doc()
            .node_bounds(target.layer_id(), target.node_id())
            .map_err(|e| e.to_string())?
        else {
            return Ok(false);
        };
        let x = (bounds.min().x + bounds.max().x) * 0.5;
        let y = (bounds.min().y + bounds.max().y) * 0.5;
        let (sin, cos) = angle.sin_cos();
        let (a, b) = (scale * cos, scale * sin);
        self.begin_move()?;
        if let Err(e) = self.session.update_transform(AffineTransform::new(
            a,
            b,
            -b,
            a,
            x - a * x + b * y,
            y - b * x - a * y,
        )) {
            self.cancel_move();
            return Err(e.to_string());
        }
        self.finish_move()
    }

    pub(crate) fn begin_move(&mut self) -> Result<(), String> {
        self.session
            .begin_transform()
            .map_err(|error| error.to_string())
    }

    pub(crate) fn preview_move(&mut self, delta: Point) -> Result<(), String> {
        self.session
            .update_transform(AffineTransform::new(1.0, 0.0, 0.0, 1.0, delta.x, delta.y))
            .map_err(|error| error.to_string())
    }

    pub(crate) fn finish_move(&mut self) -> Result<bool, String> {
        let changed = self
            .session
            .commit_transform()
            .map_err(|error| error.to_string())?;
        self.note_change(changed);
        Ok(changed)
    }

    pub(crate) fn cancel_move(&mut self) {
        if self.session.has_active_transform() {
            let _ = self.session.cancel_transform();
        }
    }

    pub(crate) fn recolor(&mut self, color: Color) -> Result<bool, String> {
        let changed = self
            .session
            .recolor_selected(color)
            .map_err(|error| error.to_string())?;
        self.note_change(changed);
        Ok(changed)
    }

    pub(crate) fn delete(&mut self) -> Result<bool, String> {
        let changed = self
            .session
            .delete_selected()
            .map_err(|error| error.to_string())?;
        self.note_change(changed);
        Ok(changed)
    }

    pub(crate) fn undo(&mut self) -> Result<bool, String> {
        let changed = self.session.undo().map_err(|error| error.to_string())?;
        self.note_change(changed);
        Ok(changed)
    }

    pub(crate) fn redo(&mut self) -> Result<bool, String> {
        let changed = self.session.redo().map_err(|error| error.to_string())?;
        self.note_change(changed);
        Ok(changed)
    }

    pub(crate) fn prepare_save(&self, directory: &Path) -> Result<PendingSave, String> {
        let snapshot = VectorProjectSnapshot::from_session(&self.session)
            .map_err(|error| error.to_string())?;
        let path = match &self.path {
            Some(path) => path.clone(),
            None => unused_project_path(directory, self.doc().name())?,
        };
        Ok(PendingSave {
            snapshot,
            stamp: SavedRevision {
                path,
                revision: self.revision,
            },
        })
    }

    pub(crate) fn accept_save(&mut self, saved: SavedRevision) {
        self.path = Some(saved.path);
        self.saved_revision = Some(saved.revision);
    }

    pub(crate) fn save(&mut self, directory: &Path) -> Result<PathBuf, String> {
        self.preview(384)?;
        let saved = self.prepare_save(directory)?.write()?;
        let path = saved.path.clone();
        self.accept_save(saved);
        Ok(path)
    }
}

pub(crate) struct PendingSave {
    snapshot: VectorProjectSnapshot,
    stamp: SavedRevision,
}

pub(crate) struct SavedRevision {
    path: PathBuf,
    revision: u64,
}

impl PendingSave {
    pub(crate) fn write(self) -> Result<SavedRevision, String> {
        self.snapshot
            .write(&self.stamp.path)
            .map_err(|error| error.to_string())?;
        Ok(self.stamp)
    }
}

fn unused_project_path(directory: &Path, name: &str) -> Result<PathBuf, String> {
    let stem = crate::project_paths::safe_project_stem(name);
    for index in 0..1000 {
        let filename = if index == 0 {
            format!("{stem}.dzv")
        } else {
            format!("{stem}-{index}.dzv")
        };
        let path = directory.join(filename);
        match path.symlink_metadata() {
            Ok(_) => (),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(path),
            Err(error) => return Err(error.to_string()),
        }
    }
    Err("Too many projects with this name. Try a different name.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let dir = std::env::temp_dir().join(format!(
                "dzp-vector-editor-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn vector_layers_persist_with_order_opacity_and_undo() {
        let dir = Scratch::new();
        let mut work = VectorWorkspace::new("Layers", CanvasSize::new(64, 64).unwrap()).unwrap();
        let first = work.session.active_layer();
        work.add(
            Tool::Rectangle,
            Point::new(5., 5.),
            Point::new(35., 35.),
            vec![],
            Color::BLACK,
            3.,
        )
        .unwrap();
        work.add_layer().unwrap();
        let second = work.session.active_layer();
        assert_ne!(first, second);
        work.add(
            Tool::Rectangle,
            Point::new(10., 10.),
            Point::new(25., 25.),
            vec![],
            Color::rgba(255, 0, 0, 255),
            3.,
        )
        .unwrap();
        let pixel = |w: &VectorWorkspace| {
            let p = w.preview(64).unwrap();
            p.pixels[(15 * 64 + 15) * 4..][..4].to_vec()
        };
        assert_eq!(pixel(&work), vec![255, 0, 0, 255]);
        let mut settings = LayerSettings::from(&work.doc().layers()[1]);
        settings.name = "Ink".into();
        settings.opacity = 128;
        work.set_layer_settings(second, settings.clone()).unwrap();
        assert_eq!(pixel(&work)[3], 255);
        assert!(pixel(&work)[0] > 0 && pixel(&work)[0] < 255);
        settings.visible = false;
        work.set_layer_settings(second, settings.clone()).unwrap();
        assert_eq!(pixel(&work), vec![0, 0, 0, 255]);
        work.undo().unwrap();
        settings.visible = true;
        settings.locked = true;
        work.set_layer_settings(second, settings).unwrap();
        let nodes = work.doc().node_count();
        assert!(
            work.add(
                Tool::Ellipse,
                Point::new(1., 1.),
                Point::new(5., 5.),
                vec![],
                Color::BLACK,
                3.
            )
            .is_err()
        );
        assert_eq!(work.doc().node_count(), nodes);
        work.move_layer(first, 1).unwrap();
        assert_eq!(pixel(&work), vec![0, 0, 0, 255]);
        let path = work.save(&dir.0).unwrap();
        let restored = VectorWorkspace::open(&path).unwrap();
        assert_eq!(restored.doc().layers()[0].name(), "Ink");
        assert!(restored.doc().layers()[0].locked());
        assert_eq!(restored.doc().layers()[0].opacity(), 128);
        assert_eq!(restored.doc().node_count(), 2);
        work.select_layer(first).unwrap();
        assert!(!work.dirty());
        work.remove_layer(first).unwrap();
        assert_eq!(work.doc().node_count(), 1);
        assert!(work.undo().unwrap());
        assert_eq!(work.doc().node_count(), 2);
        assert!(work.redo().unwrap());
        assert_eq!(work.doc().node_count(), 1);
    }

    #[test]
    fn slow_autosave_cleans_only_its_captured_revision_and_reuses_the_path() {
        let dir = Scratch::new();
        let mut work =
            VectorWorkspace::new("checkpoint", CanvasSize::new(160, 160).unwrap()).unwrap();
        assert!(!work.needs_autosave());
        for x in [8.0, 24.0] {
            work.add(
                Tool::Rectangle,
                Point::new(x, 5.0),
                Point::new(x + 10.0, 15.0),
                vec![],
                Color::BLACK,
                4.0,
            )
            .unwrap();
            if x == 8.0 {
                assert!(work.needs_autosave());
                work.begin_move().unwrap();
                work.preview_move(Point::new(12.0, 0.0)).unwrap();
                assert!(work.prepare_save(&dir.0).is_err());
                work.cancel_move();
            }
        }
        let older = work.prepare_save(&dir.0).unwrap();
        assert!(work.delete().unwrap());
        let saved = older.write().unwrap();
        let path = saved.path.clone();
        assert_eq!(VectorWorkspace::open(&path).unwrap().doc().node_count(), 2);
        work.accept_save(saved);
        assert!(work.needs_autosave());
        assert_eq!(work.save(&dir.0).unwrap(), path);
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 1);
        assert_eq!(VectorWorkspace::open(&path).unwrap().doc().node_count(), 1);
        assert!(!work.dirty());
    }

    #[test]
    fn editor_draws_moves_undoes_saves_reopens_and_edits_real_vectors() {
        let dir = Scratch::new();
        let mut editor = VectorWorkspace::new("Волк", CanvasSize::new(100, 60).unwrap()).unwrap();
        let start = Point::new(10.0, 10.0);
        let end = Point::new(30.0, 30.0);
        editor
            .add(
                Tool::Rectangle,
                start,
                end,
                vec![],
                Color::rgba(225, 20, 60, 255),
                4.0,
            )
            .unwrap();
        let id = editor.session.selected().unwrap().node_id();
        assert_eq!(
            &editor.preview(100).unwrap().pixels[(20 * 100 + 20) * 4..][..4],
            &[225, 20, 60, 255]
        );
        assert!(editor.pick(Point::new(20.0, 20.0), 1.0).unwrap());
        editor.begin_move().unwrap();
        editor.preview_move(Point::new(40.0, 0.0)).unwrap();
        assert!(editor.save(&dir.0).is_err());
        editor.finish_move().unwrap();
        assert!(editor.undo().unwrap());
        assert!(editor.undo().unwrap());
        assert_eq!(editor.doc().node_count(), 0);
        assert!(editor.redo().unwrap());
        assert!(editor.redo().unwrap());
        let path = editor.save(&dir.0).unwrap();
        let mut restored = VectorWorkspace::open(&path).unwrap();
        assert_eq!(
            core_vector::scene_io::encode_scene(restored.doc()).unwrap(),
            core_vector::scene_io::encode_scene(editor.doc()).unwrap(),
        );
        assert!(restored.pick(Point::new(60.0, 20.0), 1.0).unwrap());
        assert_eq!(restored.session.selected().unwrap().node_id(), id);
        restored.begin_move().unwrap();
        restored.preview_move(Point::new(-15.0, 0.0)).unwrap();
        restored.cancel_move();
        assert!(!restored.dirty());
        assert_eq!(
            core_vector::scene_io::encode_scene(restored.doc()).unwrap(),
            core_vector::scene_io::encode_scene(editor.doc()).unwrap(),
        );
        restored
            .add(Tool::Ellipse, start, end, vec![], Color::BLACK, 3.0)
            .unwrap();
        assert_eq!(restored.save(&dir.0).unwrap(), path);
        assert_eq!(VectorWorkspace::open(&path).unwrap().doc().node_count(), 2);
    }

    #[test]
    fn pen_and_line_produce_pixels_without_allocating_a_full_canvas() {
        let mut editor = VectorWorkspace::new("Pen", CanvasSize::new(4096, 2048).unwrap()).unwrap();
        let start = Point::new(200.0, 200.0);
        let end = Point::new(1700.0, 800.0);
        for (tool, points) in [
            (Tool::Pen, vec![start, Point::new(900.0, 1100.0), end]),
            (Tool::Line, vec![]),
        ] {
            assert!(
                editor
                    .add(tool, start, end, points, Color::BLACK, 40.0)
                    .unwrap()
            );
        }
        let preview = editor.preview(512).unwrap();
        assert_eq!(
            (preview.width, preview.height, preview.pixels.len()),
            (512, 256, 512 * 256 * 4)
        );
        assert!(
            preview
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|px| px[3] != 0)
        );
        assert_eq!(editor.doc().node_count(), 2);
    }

    #[test]
    fn projects_with_same_title_do_not_replace_other_vectors_or_raster_files() {
        let dir = Scratch::new();
        let rpx = dir.0.join("Same.rpx");
        std::fs::write(&rpx, b"existing raster").unwrap();
        let size = CanvasSize::new(32, 32).unwrap();
        let mut first = VectorWorkspace::new("Same", size).unwrap();
        let mut second = VectorWorkspace::new("Same", size).unwrap();
        let first_path = first.save(&dir.0).unwrap();
        assert_ne!(first_path, second.save(&dir.0).unwrap());
        assert_eq!(std::fs::read(rpx).unwrap(), b"existing raster");
        std::fs::write(first_path, b"corrupt").unwrap();
        assert!(VectorWorkspace::open(&dir.0.join("Same.dzv")).is_err());
    }
}
