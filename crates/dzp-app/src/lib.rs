//! DZP's Pure Rust drawing workspace.
//!
//! eframe owns the winit event loop; egui owns every visible editor surface;
//! the retained CPU raster engine remains the document/pixel source of truth.

use std::path::PathBuf;
use std::sync::OnceLock;

use core_brush::{Brush, BrushKind};
use core_model::raster_layer::LayerId;
use core_model::{CanvasSize, DocumentMode, Engine, EngineConfig, Handle};
use core_session::DrawingSession;
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Slider, TextureHandle, Vec2};

const APP_NAME: &str = "Wolf Paint DZ";
const DEFAULT_PANEL_OPACITY: f32 = 0.82;
const DEFAULT_CANVAS_SIZE: u32 = 2048;
const MAX_SURFACE_BYTES: usize = 64 * 1024 * 1024;

static APP_DATA_DIRECTORY: OnceLock<PathBuf> = OnceLock::new();

fn app_work_directory() -> PathBuf {
    APP_DATA_DIRECTORY
        .get()
        .cloned()
        .unwrap_or_else(|| {
            std::env::var_os("TMPDIR")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir)
        })
        .join("wolf-paint-dz")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DockTab {
    Brush,
    Layers,
}

#[derive(Clone, Copy)]
struct DirtyRect {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

impl DirtyRect {
    fn around_line(
        start: Pos2,
        end: Pos2,
        radius: f32,
        width: u32,
        height: u32,
    ) -> Option<Self> {
        if width == 0 || height == 0 {
            return None;
        }
        let margin = radius.max(2.0) + 2.0;
        let left = (start.x.min(end.x) - margin).floor().max(0.0) as u32;
        let top = (start.y.min(end.y) - margin).floor().max(0.0) as u32;
        let right = (start.x.max(end.x) + margin).ceil().max(0.0) as u32;
        let bottom = (start.y.max(end.y) + margin).ceil().max(0.0) as u32;
        let left = left.min(width);
        let top = top.min(height);
        let right = right.min(width);
        let bottom = bottom.min(height);
        (right > left && bottom > top).then_some(Self {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        })
    }

    fn union(self, other: Self) -> Self {
        let left = self.x.min(other.x);
        let top = self.y.min(other.y);
        let right = self.x.saturating_add(self.width).max(other.x.saturating_add(other.width));
        let bottom = self.y.saturating_add(self.height).max(other.y.saturating_add(other.height));
        Self {
            x: left,
            y: top,
            width: right.saturating_sub(left),
            height: bottom.saturating_sub(top),
        }
    }
}

struct ActiveDocument {
    handle: Handle,
    name: String,
    session: DrawingSession,
    texture: Option<TextureHandle>,
    surface_size: [usize; 2],
    last_pointer: Option<Pos2>,
    stroke_active: bool,
    stroke_bounds: Option<DirtyRect>,
    active_layer: u64,
    hardware_eraser_restore: Option<BrushKind>,
}

impl ActiveDocument {
    fn new(handle: Handle, name: String, active_layer: u64) -> Self {
        Self {
            handle,
            name,
            session: DrawingSession::new(1, 1),
            texture: None,
            surface_size: [0, 0],
            last_pointer: None,
            stroke_active: false,
            stroke_bounds: None,
            active_layer,
            hardware_eraser_restore: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum TouchTool {
    Finger,
    Stylus(f32),
    Eraser,
    Palm,
}

impl TouchTool {
    fn from_force(force: Option<f32>) -> Self {
        match force {
            Some(value) if value == -2.0 => Self::Palm,
            Some(value) if value == -1.0 => Self::Eraser,
            Some(value) if value.is_finite() && (0.0..=1.0).contains(&value) => Self::Stylus(value),
            _ => Self::Finger,
        }
    }

    fn pressure(self) -> f32 {
        match self {
            Self::Stylus(value) => value.clamp(0.01, 1.0),
            Self::Finger | Self::Eraser | Self::Palm => 1.0,
        }
    }

    fn is_pen(self) -> bool {
        matches!(self, Self::Stylus(_) | Self::Eraser)
    }
}

#[derive(Clone, Copy)]
struct TouchPoint {
    position: Pos2,
    tool: TouchTool,
}

#[derive(Default)]
struct TouchTracker {
    active: Vec<(egui::TouchId, TouchPoint)>,
    ignored: Vec<egui::TouchId>,
    stroke_touch: Option<egui::TouchId>,
    pan_touch: Option<egui::TouchId>,
}

impl TouchTracker {
    fn index_of(&self, id: egui::TouchId) -> Option<usize> {
        self.active.iter().position(|(active_id, _)| *active_id == id)
    }

    fn is_ignored(&self, id: egui::TouchId) -> bool {
        self.ignored.contains(&id)
    }

    fn add_ignored(&mut self, id: egui::TouchId) {
        if !self.is_ignored(id) {
            self.ignored.push(id);
        }
    }

    fn positions(&self) -> Option<[Pos2; 2]> {
        (self.active.len() >= 2).then(|| [self.active[0].1.position, self.active[1].1.position])
    }

    fn update_or_insert(&mut self, id: egui::TouchId, point: TouchPoint) {
        if let Some(index) = self.index_of(id) {
            self.active[index].1 = point;
        } else {
            self.active.push((id, point));
        }
    }

    fn remove(&mut self, id: egui::TouchId) {
        if let Some(index) = self.index_of(id) {
            self.active.remove(index);
        }
        self.ignored.retain(|ignored| *ignored != id);
        if self.stroke_touch == Some(id) {
            self.stroke_touch = None;
        }
        if self.pan_touch == Some(id) {
            self.pan_touch = None;
        }
    }

    fn has_pen_contact(&self) -> bool {
        self.active.iter().any(|(_, point)| point.tool.is_pen())
    }

    fn reset(&mut self) {
        self.active.clear();
        self.ignored.clear();
        self.stroke_touch = None;
        self.pan_touch = None;
    }
}

pub struct DzpApp {
    engine: Option<Engine>,
    engine_error: Option<String>,
    active_document: Option<ActiveDocument>,
    panel_opacity: f32,
    finger_drawing: bool,
    show_debug_hud: bool,
    dock_tab: DockTab,
    touch_tracker: TouchTracker,
    brush_profile: usize,
    status: Option<String>,
}

impl DzpApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_graphite_theme(&cc.egui_ctx);
        let (engine, engine_error) = match Engine::new(EngineConfig::new(app_work_directory())) {
            Ok(engine) => (Some(engine), None),
            Err(error) => (None, Some(error.to_string())),
        };

        Self {
            engine,
            engine_error,
            active_document: None,
            panel_opacity: DEFAULT_PANEL_OPACITY,
            finger_drawing: false,
            show_debug_hud: true,
            dock_tab: DockTab::Brush,
            touch_tracker: TouchTracker::default(),
            brush_profile: 1,
            status: None,
        }
    }

    fn create_document(&mut self) {
        let Some(engine) = self.engine.as_ref() else {
            self.status = self.engine_error.clone();
            return;
        };

        let canvas = match CanvasSize::new(DEFAULT_CANVAS_SIZE, DEFAULT_CANVAS_SIZE) {
            Ok(canvas) => canvas,
            Err(error) => {
                self.status = Some(error.to_string());
                return;
            }
        };
        let handle = match engine.create_document("Untitled", DocumentMode::Raster, canvas) {
            Ok(handle) => handle,
            Err(error) => {
                self.status = Some(error.to_string());
                return;
            }
        };
        let layer_id = match engine.add_layer(handle, "Layer 1".to_owned()) {
            Ok(layer_id) => layer_id,
            Err(error) => {
                let _ = engine.close_document(handle);
                self.status = Some(error.to_string());
                return;
            }
        };

        let mut active = ActiveDocument::new(handle, "Untitled".to_owned(), layer_id);
        if let Ok(document) = engine.document(handle) {
            let document = document.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            active.session.add_layer(LayerId(layer_id));
            active.session.set_active_layer(&document, LayerId(layer_id)).ok();
        }

        self.active_document = Some(active);
        self.touch_tracker.reset();
        self.status = Some("New 2048 × 2048 raster document".to_owned());
    }

    fn close_document(&mut self) {
        if let (Some(engine), Some(active)) = (self.engine.as_ref(), self.active_document.take()) {
            let _ = engine.close_document(active.handle);
        }
        self.touch_tracker.reset();
    }

    fn ensure_surface(&mut self, ctx: &egui::Context, size: [usize; 2]) {
        let unchanged = self.active_document.as_ref()
            .is_some_and(|active| active.surface_size == size && active.texture.is_some());
        if unchanged {
            if let (Some(engine), Some(active)) = (self.engine.as_ref(), self.active_document.as_mut()) {
                if let Ok(document) = engine.document(active.handle) {
                    let document = document.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    active.session.prepare_viewport(&document, size[0] as u32, size[1] as u32);
                }
            }
            return;
        }

        self.render_full_surface_to_size(ctx, size);
    }

    fn render_full_surface_to_size(&mut self, ctx: &egui::Context, size: [usize; 2]) {
        let [width, height] = size;
        if width == 0 || height == 0 {
            return;
        }
        let byte_len = match width.checked_mul(height).and_then(|pixels| pixels.checked_mul(4)) {
            Some(bytes) if bytes <= MAX_SURFACE_BYTES => bytes,
            _ => {
                self.status = Some("Canvas viewport is larger than the 64 MiB presentation-buffer limit".to_owned());
                return;
            }
        };
        let Some(engine) = self.engine.as_ref() else { return; };
        let Some(active) = self.active_document.as_mut() else { return; };
        let Ok(document) = engine.document(active.handle) else { return; };
        let document = document.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        active.session.prepare_viewport(&document, width as u32, height as u32);
        let mut pixels = vec![0_u8; byte_len];
        active.session.render_editor_frame_to_buffer(&document, &mut pixels);
        let image = egui::ColorImage::from_rgba_premultiplied(size, &pixels);
        match active.texture.as_mut() {
            Some(texture) => texture.set(image, egui::TextureOptions::LINEAR),
            None => active.texture = Some(ctx.load_texture("dzp-editor-canvas", image, egui::TextureOptions::LINEAR)),
        }
        active.surface_size = size;
    }

    fn render_dirty_region(&mut self, dirty: DirtyRect) {
        let Some(engine) = self.engine.as_ref() else { return; };
        let Some(active) = self.active_document.as_mut() else { return; };
        let width = dirty.width as usize;
        let height = dirty.height as usize;
        let byte_len = match width.checked_mul(height).and_then(|pixels| pixels.checked_mul(4)) {
            Some(bytes) if bytes > 0 && bytes <= MAX_SURFACE_BYTES => bytes,
            _ => return,
        };
        let Ok(document) = engine.document(active.handle) else { return; };
        let document = document.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut pixels = vec![0_u8; byte_len];
        active.session.render_editor_region_to_buffer(
            &document,
            dirty.x,
            dirty.y,
            dirty.width,
            dirty.height,
            &mut pixels,
        );
        if let Some(texture) = active.texture.as_mut() {
            let image = egui::ColorImage::from_rgba_premultiplied([width, height], &pixels);
            texture.set_partial([dirty.x as usize, dirty.y as usize], image, egui::TextureOptions::LINEAR);
        }
    }

    fn refresh_full_surface(&mut self, ctx: &egui::Context) {
        let size = self.active_document.as_ref().map(|active| active.surface_size);
        if let Some(size) = size {
            self.render_full_surface_to_size(ctx, size);
        }
    }

    fn begin_stroke(&mut self, _ctx: &egui::Context, point: Pos2, tool: TouchTool) {
        let mut dirty = None;
        let mut failure = None;
        {
            let Some(engine) = self.engine.as_ref() else { return; };
            let Some(active) = self.active_document.as_mut() else { return; };
            let Ok(document) = engine.document(active.handle) else { return; };
            let mut document = document.lock().unwrap_or_else(|poisoned| poisoned.into_inner());

            if tool == TouchTool::Eraser {
                active.hardware_eraser_restore = Some(active.session.brush.kind);
                active.session.brush.kind = BrushKind::Eraser;
            }
            match active.session.stroke_begin(&mut document, point.x, point.y, tool.pressure()) {
                Ok(()) => {
                    active.stroke_active = true;
                    active.last_pointer = Some(point);
                    let radius = active.session.brush.size * active.session.viewport.zoom * 0.5 + 4.0;
                    dirty = DirtyRect::around_line(
                        point, point, radius,
                        active.surface_size[0] as u32,
                        active.surface_size[1] as u32,
                    );
                    active.stroke_bounds = dirty;
                }
                Err(error) => {
                    if let Some(kind) = active.hardware_eraser_restore.take() {
                        active.session.brush.kind = kind;
                    }
                    failure = Some(error.to_string());
                }
            }
        }
        if let Some(error) = failure {
            self.status = Some(error);
        }
        if let Some(dirty) = dirty {
            self.render_dirty_region(dirty);
        }
    }

    fn move_stroke(&mut self, ctx: &egui::Context, point: Pos2, pressure: f32) {
        let mut dirty = None;
        let mut failure = None;
        {
            let Some(engine) = self.engine.as_ref() else { return; };
            let Some(active) = self.active_document.as_mut() else { return; };
            if !active.stroke_active {
                return;
            }
            let previous = active.last_pointer.unwrap_or(point);
            let Ok(document) = engine.document(active.handle) else { return; };
            let mut document = document.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            match active.session.stroke_move(&mut document, point.x, point.y, pressure) {
                Ok(()) => {
                    active.last_pointer = Some(point);
                    let radius = active.session.brush.size * active.session.viewport.zoom * 0.5 + 4.0;
                    dirty = DirtyRect::around_line(
                        previous, point, radius,
                        active.surface_size[0] as u32,
                        active.surface_size[1] as u32,
                    );
                    if let Some(rect) = dirty {
                        active.stroke_bounds = Some(active.stroke_bounds.map_or(rect, |bounds| bounds.union(rect)));
                    }
                }
                Err(error) => {
                    active.stroke_active = false;
                    active.last_pointer = None;
                    active.stroke_bounds = None;
                    if let Some(kind) = active.hardware_eraser_restore.take() {
                        active.session.brush.kind = kind;
                    }
                    failure = Some(error.to_string());
                }
            }
        }
        if let Some(error) = failure {
            self.status = Some(error);
            self.refresh_full_surface(ctx);
        } else if let Some(dirty) = dirty {
            self.render_dirty_region(dirty);
        }
    }

    fn finish_stroke(&mut self, ctx: &egui::Context, cancel: bool) {
        let mut bounds = None;
        let mut failure = None;
        let mut changed = false;
        {
            let Some(engine) = self.engine.as_ref() else { return; };
            let Some(active) = self.active_document.as_mut() else { return; };
            if !active.stroke_active {
                return;
            }
            bounds = active.stroke_bounds;
            let Ok(document) = engine.document(active.handle) else { return; };
            let mut document = document.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            if cancel {
                active.session.stroke_cancel(&mut document);
            } else if let Err(error) = active.session.stroke_end(&mut document) {
                failure = Some(error.to_string());
            }
            changed = true;
            active.stroke_active = false;
            active.last_pointer = None;
            active.stroke_bounds = None;
            if let Some(kind) = active.hardware_eraser_restore.take() {
                active.session.brush.kind = kind;
            }
        }
        if let Some(error) = failure {
            self.status = Some(error);
        }
        if changed {
            if let Some(bounds) = bounds {
                self.render_dirty_region(bounds);
            } else {
                self.refresh_full_surface(ctx);
            }
        }
    }

    fn process_touch_event(
        &mut self,
        ctx: &egui::Context,
        canvas_rect: Rect,
        id: egui::TouchId,
        phase: egui::TouchPhase,
        position: Pos2,
        force: Option<f32>,
    ) {
        if self.touch_tracker.is_ignored(id) {
            if matches!(phase, egui::TouchPhase::End | egui::TouchPhase::Cancel) {
                self.touch_tracker.remove(id);
            }
            return;
        }

        let tool = TouchTool::from_force(force);
        if tool == TouchTool::Palm {
            if self.touch_tracker.stroke_touch == Some(id) {
                self.finish_stroke(ctx, true);
            }
            self.touch_tracker.add_ignored(id);
            return;
        }

        match phase {
            egui::TouchPhase::Start => {
                if !canvas_rect.contains(position) {
                    return;
                }

                // Pen/eraser contacts take priority. Fingers arriving during
                // an active pen stroke are ignored until their matching End event.
                if self.touch_tracker.has_pen_contact() && !tool.is_pen() {
                    self.touch_tracker.add_ignored(id);
                    return;
                }
                if tool.is_pen() && !self.touch_tracker.active.is_empty() {
                    self.finish_stroke(ctx, true);
                    self.touch_tracker.reset();
                }

                let local = position - canvas_rect.min.to_vec2();
                let point = TouchPoint { position: local, tool };
                self.touch_tracker.update_or_insert(id, point);
                if self.touch_tracker.active.len() >= 2 {
                    self.finish_stroke(ctx, true);
                    self.touch_tracker.stroke_touch = None;
                    self.touch_tracker.pan_touch = None;
                    self.refresh_full_surface(ctx);
                } else if tool.is_pen() || self.finger_drawing {
                    self.touch_tracker.stroke_touch = Some(id);
                    self.begin_stroke(ctx, local_pixel(local, ctx.pixels_per_point()), tool);
                    self.touch_tracker.stroke_touch = Some(id);
                } else {
                    self.touch_tracker.pan_touch = Some(id);
                }
            }
            egui::TouchPhase::Move => {
                let Some(index) = self.touch_tracker.index_of(id) else { return; };
                let local = position - canvas_rect.min.to_vec2();
                let previous_pair = self.touch_tracker.positions();
                let previous_position = self.touch_tracker.active[index].1.position;
                self.touch_tracker.update_or_insert(id, TouchPoint { position: local, tool });

                if self.touch_tracker.active.len() >= 2 {
                    if let Some(old_pair) = previous_pair {
                        if let Some(new_pair) = self.touch_tracker.positions() {
                            self.apply_camera_gesture(ctx, old_pair, new_pair);
                        }
                    }
                } else if self.touch_tracker.stroke_touch == Some(id) {
                    self.move_stroke(ctx, local_pixel(local, ctx.pixels_per_point()), tool.pressure());
                } else if self.touch_tracker.pan_touch == Some(id) {
                    let delta = (local - previous_position) * ctx.pixels_per_point();
                    self.pan_viewport(ctx, delta);
                }
            }
            egui::TouchPhase::End => {
                let was_stroke = self.touch_tracker.stroke_touch == Some(id);
                self.touch_tracker.remove(id);
                if was_stroke {
                    self.finish_stroke(ctx, false);
                }
            }
            egui::TouchPhase::Cancel => {
                let was_stroke = self.touch_tracker.stroke_touch == Some(id);
                self.touch_tracker.remove(id);
                if was_stroke {
                    self.finish_stroke(ctx, true);
                }
            }
        }
    }

    fn apply_camera_gesture(&mut self, ctx: &egui::Context, old: [Pos2; 2], new: [Pos2; 2]) {
        let old_centroid = old[0].lerp(old[1], 0.5);
        let new_centroid = new[0].lerp(new[1], 0.5);
        let old_vector = old[1] - old[0];
        let new_vector = new[1] - new[0];
        let old_distance = old_vector.length().max(1.0);
        let new_distance = new_vector.length().max(1.0);
        let zoom = new_distance / old_distance;
        let old_angle = old_vector.angle();
        let new_angle = new_vector.angle();
        let rotation = (new_angle - old_angle).to_degrees();
        let ppp = ctx.pixels_per_point();
        let pivot = local_pixel(new_centroid, ppp);
        let delta = (new_centroid - old_centroid) * ppp;

        if let Some(active) = self.active_document.as_mut() {
            active.session.viewport.apply_pan(delta.x, delta.y);
            active.session.viewport.apply_zoom(zoom, pivot.x, pivot.y);
            active.session.viewport.apply_rotation_at(rotation, pivot.x, pivot.y);
        }
        self.refresh_full_surface(ctx);
    }

    fn pan_viewport(&mut self, ctx: &egui::Context, delta: Vec2) {
        if let Some(active) = self.active_document.as_mut() {
            active.session.viewport.apply_pan(delta.x, delta.y);
        }
        self.refresh_full_surface(ctx);
    }

    fn process_canvas_input(&mut self, ctx: &egui::Context, rect: Rect, response: &egui::Response) {
        let events = ctx.input(|input| input.raw.events.clone());
        let mut handled_touch = false;
        for event in events {
            if let egui::Event::Touch { id, phase, pos, force, .. } = event {
                handled_touch = true;
                self.process_touch_event(ctx, rect, id, phase, pos, force);
            }
        }

        // Mouse/stylus-as-mouse fallback. Android backends that send Touch events use
        // the force-aware path above, avoiding duplicate strokes from pointer synthesis.
        if handled_touch {
            return;
        }
        if let Some(position) = response.interact_pointer_pos() {
            let local = position - rect.min.to_vec2();
            let point = local_pixel(local, ctx.pixels_per_point());
            if response.drag_started() {
                if self.finger_drawing || ctx.input(|input| input.pointer.any_down()) {
                    self.begin_stroke(ctx, point, TouchTool::Finger);
                }
            } else if response.dragged() {
                self.move_stroke(ctx, point, 1.0);
            } else if response.drag_stopped() {
                self.finish_stroke(ctx, false);
            }
        } else if response.drag_stopped() {
            self.finish_stroke(ctx, false);
        }
    }
}

fn local_pixel(position: Pos2, pixels_per_point: f32) -> Pos2 {
    Pos2::new(position.x * pixels_per_point, position.y * pixels_per_point)
}

fn apply_graphite_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = Color32::from_rgb(23, 29, 37);
    visuals.window_fill = Color32::from_rgb(31, 39, 49);
    visuals.extreme_bg_color = Color32::from_rgb(13, 17, 23);
    visuals.faint_bg_color = Color32::from_rgb(38, 47, 59);
    visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(35, 43, 54);
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(48, 59, 73);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(64, 79, 97);
    visuals.widgets.active.bg_fill = Color32::from_rgb(78, 99, 121);
    visuals.selection.bg_fill = Color32::from_rgb(86, 112, 139);
    visuals.selection.stroke = egui::Stroke::new(1.0, Color32::from_rgb(188, 205, 223));
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.interact_size = Vec2::splat(48.0);
    style.spacing.item_spacing = Vec2::new(10.0, 9.0);
    style.spacing.button_padding = Vec2::new(12.0, 9.0);
    ctx.set_style(style);
}

fn preset_brush(index: usize) -> Brush {
    let mut brush = Brush::default();
    match index {
        0 => {
            brush.kind = BrushKind::Round;
            brush.size = 3.5;
            brush.hardness = 0.96;
            brush.opacity = 0.95;
            brush.flow = 0.85;
            brush.spacing = 0.16;
        }
        1 => {
            brush.kind = BrushKind::Round;
            brush.size = 8.0;
            brush.hardness = 0.94;
            brush.opacity = 1.0;
            brush.flow = 1.0;
            brush.spacing = 0.18;
        }
        2 => {
            brush.kind = BrushKind::Round;
            brush.size = 26.0;
            brush.hardness = 0.72;
            brush.opacity = 0.9;
            brush.flow = 0.78;
            brush.spacing = 0.22;
        }
        3 => {
            brush.kind = BrushKind::Round;
            brush.size = 42.0;
            brush.hardness = 0.08;
            brush.opacity = 0.42;
            brush.flow = 0.3;
            brush.spacing = 0.12;
        }
        _ => {
            brush.kind = BrushKind::Eraser;
            brush.size = 28.0;
            brush.hardness = 0.86;
            brush.opacity = 1.0;
            brush.flow = 1.0;
            brush.spacing = 0.2;
        }
    }
    brush
}

fn show_brush_dock(ui: &mut egui::Ui, active: &mut ActiveDocument, profile: &mut usize) {
    ui.heading("Brush settings");
    ui.label(RichText::new("Five ready-to-use profiles").color(Color32::from_rgb(150, 167, 186)));
    let presets = ["Pencil", "Ink", "Paint", "Airbrush", "Eraser"];
    egui::ComboBox::from_id_salt("dzp_brush_profiles")
        .selected_text(presets[*profile])
        .show_ui(ui, |ui| {
            for (index, name) in presets.iter().enumerate() {
                if ui.selectable_value(profile, index, *name).clicked() {
                    let colour = active.session.brush.color;
                    active.session.brush = preset_brush(index);
                    active.session.brush.color = colour;
                }
            }
        });

    ui.separator();
    let brush = &mut active.session.brush;
    ui.horizontal(|ui| {
        ui.label("Mode");
        ui.selectable_value(&mut brush.kind, BrushKind::Round, "Brush");
        ui.selectable_value(&mut brush.kind, BrushKind::Eraser, "Eraser");
    });
    ui.add(Slider::new(&mut brush.size, 1.0..=240.0).text("Size"));
    ui.add(Slider::new(&mut brush.hardness, 0.0..=1.0).text("Hardness"));
    ui.add(Slider::new(&mut brush.opacity, 0.01..=1.0).text("Opacity"));
    ui.add(Slider::new(&mut brush.flow, 0.01..=1.0).text("Flow"));
    ui.add(Slider::new(&mut brush.spacing, 0.05..=1.0).text("Spacing"));
    ui.horizontal(|ui| {
        ui.label("Colour");
        ui.color_edit_button_srgba_unmultiplied(&mut brush.color);
    });
}

fn show_layers_dock(ui: &mut egui::Ui, engine: &Engine, active: &mut ActiveDocument) {
    ui.heading("Layers");
    ui.horizontal(|ui| {
        if ui.button("＋ Add layer").clicked() {
            if let Ok(document) = engine.document(active.handle) {
                let mut document = document.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                let next_layer_name = format!("Layer {}", document.layer_ids().len() + 1);
                match document.add_layer(&next_layer_name) {
                    Ok(id) => {
                        active.active_layer = id.0;
                        active.session.add_layer(id);
                        let _ = active.session.set_active_layer(&document, id);
                    }
                    Err(error) => {
                        ui.label(RichText::new(error.to_string()).color(Color32::LIGHT_RED));
                    }
                }
            }
        }
    });

    let Ok(document) = engine.document(active.handle) else { return; };
    let mut document = document.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let layer_ids = document.layer_ids().to_vec();
    for id in layer_ids.iter().rev() {
        let Some(meta) = document.layer(*id) else { continue; };
        let mut visible = meta.visible;
        let mut locked = meta.locked;
        let mut opacity = meta.opacity;
        let mut name = meta.name.clone();

        ui.group(|ui| {
            ui.horizontal(|ui| {
                let selected = active.active_layer == id.0;
                if ui.selectable_label(selected, "Layer").clicked() {
                    active.active_layer = id.0;
                    let _ = active.session.set_active_layer(&document, *id);
                }
                if ui.checkbox(&mut visible, "").changed() {
                    let _ = document.set_layer_visible(*id, visible);
                }
                if ui.checkbox(&mut locked, "Lock").changed() {
                    let _ = active.session.set_layer_locked(&mut document, *id, locked);
                }
            });
            if ui.add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY)).changed() {
                if let Err(error) = document.rename_layer(*id, &name) {
                    ui.label(RichText::new(error.to_string()).small().color(Color32::LIGHT_RED));
                }
            }
            if ui.add(Slider::new(&mut opacity, 0.0..=1.0).text("Opacity")).changed() {
                let _ = document.set_layer_opacity(*id, opacity);
            }
        });
    }
}

impl eframe::App for DzpApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.active_document.is_none() {
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(Color32::from_rgb(23, 29, 37)))
                .show_inside(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space((ui.available_height() * 0.18).max(28.0));
                        ui.label(RichText::new("DZP").size(58.0).strong().color(Color32::from_rgb(192, 207, 224)));
                        ui.label(RichText::new("Dzek Wolf Paint").size(22.0).color(Color32::from_rgb(152, 171, 193)));
                        ui.add_space(28.0);
                        ui.label(RichText::new("Sparse-tile raster engine • Pure Rust UI • Offline").color(Color32::from_rgb(133, 151, 172)));
                        ui.add_space(24.0);
                        if ui.add_sized(Vec2::new(250.0, 54.0), egui::Button::new(RichText::new("Create new canvas").strong())).clicked() {
                            self.create_document();
                        }
                        if let Some(error) = &self.engine_error {
                            ui.add_space(12.0);
                            ui.label(RichText::new(error).color(Color32::LIGHT_RED));
                        }
                        if let Some(status) = &self.status {
                            ui.add_space(12.0);
                            ui.label(RichText::new(status).color(Color32::from_rgb(155, 179, 201)));
                        }
                    });
                });
            return;
        }

        egui::TopBottomPanel::top("dzp_top_bar")
            .frame(egui::Frame::new().fill(Color32::from_rgb(18, 23, 30)))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("← Back").clicked() {
                        self.close_document();
                    }
                    if let Some(active) = self.active_document.as_mut() {
                        ui.label(RichText::new(&active.name).strong().color(Color32::from_rgb(218, 227, 237)));
                        if ui.button("↶ Undo").clicked() {
                            if let Some(engine) = self.engine.as_ref() {
                                if let Ok(document) = engine.document(active.handle) {
                                    let mut document = document.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                                    active.session.undo(&mut document);
                                }
                            }
                            self.refresh_full_surface(ui.ctx());
                        }
                        if ui.button("↷ Redo").clicked() {
                            if let Some(engine) = self.engine.as_ref() {
                                if let Ok(document) = engine.document(active.handle) {
                                    let mut document = document.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                                    active.session.redo(&mut document);
                                }
                            }
                            self.refresh_full_surface(ui.ctx());
                        }
                    }
                    ui.separator();
                    ui.toggle_value(&mut self.finger_drawing, "Finger draw");
                    ui.toggle_value(&mut self.show_debug_hud, "Debug HUD");
                    ui.add(Slider::new(&mut self.panel_opacity, 0.55..=1.0).show_value(false).text("Panels"));
                    ui.label(format!("{:.0}%", self.panel_opacity * 100.0));
                    if let Some(status) = &self.status {
                        ui.label(RichText::new(status).small().color(Color32::from_rgb(150, 174, 196)));
                    }
                });
            });

        if self.active_document.is_none() {
            return;
        }

        egui::SidePanel::left("dzp_tools")
            .resizable(false)
            .exact_width(74.0)
            .frame(egui::Frame::new().fill(Color32::from_rgba_unmultiplied(27, 34, 44, (self.panel_opacity * 255.0) as u8)))
            .show_inside(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.heading("Tools");
                    ui.separator();
                    if let Some(active) = self.active_document.as_mut() {
                        if ui.selectable_label(active.session.brush.kind == BrushKind::Round, "✎ Brush").clicked() {
                            active.session.brush.kind = BrushKind::Round;
                        }
                        if ui.selectable_label(active.session.brush.kind == BrushKind::Eraser, "⌫ Erase").clicked() {
                            active.session.brush.kind = BrushKind::Eraser;
                        }
                    }
                    if ui.button("Brush\nsettings").clicked() {
                        self.dock_tab = DockTab::Brush;
                    }
                    if ui.button("Layers").clicked() {
                        self.dock_tab = DockTab::Layers;
                    }
                    ui.separator();
                    ui.label(RichText::new("Offline").small().color(Color32::from_rgb(141, 163, 185)));
                });
            });

        if let (Some(engine), Some(active)) = (self.engine.as_ref(), self.active_document.as_mut()) {
            egui::SidePanel::right("dzp_editor_dock")
                .default_width(236.0)
                .width_range(196.0..=320.0)
                .frame(egui::Frame::new().fill(Color32::from_rgba_unmultiplied(28, 36, 47, (self.panel_opacity * 255.0) as u8)))
                .show_inside(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.dock_tab, DockTab::Brush, "Brush");
                        ui.selectable_value(&mut self.dock_tab, DockTab::Layers, "Layers");
                    });
                    ui.separator();
                    match self.dock_tab {
                        DockTab::Brush => show_brush_dock(ui, active, &mut self.brush_profile),
                        DockTab::Layers => show_layers_dock(ui, engine, active),
                    }
                });
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::from_rgb(29, 36, 46)))
            .show_inside(ui, |ui| {
                let available = ui.available_size();
                let size = Vec2::new(available.x.max(1.0), available.y.max(1.0));
                let (canvas_rect, response) = ui.allocate_exact_size(size, Sense::drag());
                let ppp = ui.ctx().pixels_per_point();
                let pixel_size = [
                    (canvas_rect.width() * ppp).round().max(1.0) as usize,
                    (canvas_rect.height() * ppp).round().max(1.0) as usize,
                ];
                self.ensure_surface(ui.ctx(), pixel_size);
                self.process_canvas_input(ui.ctx(), canvas_rect, &response);

                ui.painter().rect_filled(canvas_rect, 0.0, Color32::from_rgb(38, 46, 58));
                if let Some(texture) = self.active_document.as_ref().and_then(|active| active.texture.as_ref()) {
                    ui.painter().image(
                        texture.id(),
                        canvas_rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                } else {
                    ui.painter().text(
                        canvas_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "Preparing canvas…",
                        egui::FontId::proportional(16.0),
                        Color32::LIGHT_GRAY,
                    );
                }

                if self.show_debug_hud {
                    let fps = ui.ctx().input(|input| 1.0 / input.predicted_dt.max(0.0001));
                    let memory = if let (Some(engine), Some(active)) = (self.engine.as_ref(), self.active_document.as_ref()) {
                        engine.document(active.handle).ok().map(|document| {
                            let document = document.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                            active.session.memory_usage(&document)
                        })
                    } else {
                        None
                    };
                    let text = memory.map(|memory| format!(
                        "FPS {:.0}\nTiles {:.1}/{:.0} MiB\nStroke {:.1}/{:.0} MiB\nUndo {:.1}/256 MiB\nRender {:.1} MiB",
                        fps,
                        memory.engine_tile_payload_bytes as f32 / 1_048_576.0,
                        memory.engine_tile_payload_budget_bytes as f32 / 1_048_576.0,
                        memory.engine_active_stroke_bytes as f32 / 1_048_576.0,
                        memory.engine_active_stroke_budget_bytes as f32 / 1_048_576.0,
                        memory.history_snapshot_bytes as f32 / 1_048_576.0,
                        memory.render_workspace_bytes as f32 / 1_048_576.0,
                    )).unwrap_or_else(|| format!("FPS {:.0}", fps));
                    let hud_rect = Rect::from_min_size(
                        canvas_rect.min + Vec2::new(10.0, 10.0),
                        Vec2::new(190.0, 116.0),
                    );
                    ui.painter().rect_filled(hud_rect, 8.0, Color32::from_rgba_unmultiplied(12, 16, 22, 190));
                    ui.painter().text(
                        hud_rect.min + Vec2::new(9.0, 8.0),
                        egui::Align2::LEFT_TOP,
                        text,
                        egui::FontId::monospace(11.0),
                        Color32::from_rgb(191, 208, 226),
                    );
                }
            });
    }
}

/// Desktop runner is useful for host-side UI and integration tests.
pub fn run_desktop() -> eframe::Result {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(APP_NAME, options, Box::new(|cc| Ok(Box::new(DzpApp::new(cc)))))
}

/// Android's GameActivity backend uses an explicit Winit event loop.
/// ControlFlow::Wait parks the UI thread between input/lifecycle events and
/// egui repaint requests. The runner changes the flow when a repaint is due.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub fn android_main(app: winit::platform::android::activity::AndroidApp) {
    use winit::event_loop::ControlFlow;
    use winit::platform::android::EventLoopBuilderExtAndroid as _;

    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("DZP"),
    );

    let app_data = app
        .internal_data_path()
        .expect("Android did not provide its app-private internal data directory");
    if APP_DATA_DIRECTORY.set(app_data.join("files")).is_err() {
        log::warn!("Android app data directory was already initialized");
    }

    let event_loop = winit::event_loop::EventLoop::<eframe::UserEvent>::with_user_event()
        .with_android_app(app.clone())
        .build()
        .expect("failed to create Android GameActivity event loop");
    event_loop.set_control_flow(ControlFlow::Wait);

    let options = eframe::NativeOptions {
        android_app: Some(app),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    let mut runner = eframe::create_native(
        APP_NAME,
        options,
        Box::new(|cc| Ok(Box::new(DzpApp::new(cc)))),
        &event_loop,
    );
    event_loop.run_app(&mut runner).expect("egui event loop failed");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_tool_type_sentinels_are_decoded_without_pressure_heuristics() {
        assert_eq!(TouchTool::from_force(None), TouchTool::Finger);
        assert_eq!(TouchTool::from_force(Some(0.37)), TouchTool::Stylus(0.37));
        assert_eq!(TouchTool::from_force(Some(-1.0)), TouchTool::Eraser);
        assert_eq!(TouchTool::from_force(Some(-2.0)), TouchTool::Palm);
    }

    #[test]
    fn finger_contact_is_not_misclassified_as_a_pen_contact() {
        let mut tracker = TouchTracker::default();
        tracker.update_or_insert(
            egui::TouchId(1),
            TouchPoint { position: Pos2::ZERO, tool: TouchTool::Finger },
        );
        assert!(!tracker.has_pen_contact());
        tracker.update_or_insert(
            egui::TouchId(2),
            TouchPoint { position: Pos2::ZERO, tool: TouchTool::Stylus(0.5) },
        );
        assert!(tracker.has_pen_contact());
    }

    #[test]
    fn panel_opacity_default_is_supported() {
        assert!((0.55..=1.0).contains(&DEFAULT_PANEL_OPACITY));
    }

    #[test]
    fn dirty_rect_unions_touching_stroke_segments() {
        let first = DirtyRect { x: 10, y: 12, width: 8, height: 8 };
        let second = DirtyRect { x: 16, y: 8, width: 10, height: 12 };
        let merged = first.union(second);
        assert_eq!((merged.x, merged.y, merged.width, merged.height), (10, 8, 16, 12));
    }

    #[test]
    fn dirty_rect_clamps_to_surface() {
        let rect = DirtyRect::around_line(
            Pos2::new(98.0, 98.0),
            Pos2::new(105.0, 105.0),
            10.0,
            100,
            100,
        ).unwrap();
        assert!(rect.x + rect.width <= 100);
        assert!(rect.y + rect.height <= 100);
    }

    #[test]
    fn five_brush_presets_are_distinct_and_last_one_is_eraser() {
        let brushes: Vec<_> = (0..5).map(preset_brush).collect();
        assert_eq!(brushes.len(), 5);
        assert_eq!(brushes[4].kind, BrushKind::Eraser);
        assert_ne!(brushes[0].size, brushes[1].size);
        assert_ne!(brushes[2].hardness, brushes[3].hardness);
    }
}
