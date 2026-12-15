//! Native stylus arbitration and canvas pointer routing.

use super::*;
use core_brush::StylusInput;

impl DzpApp {
    pub(super) fn restore_hardware_eraser(&mut self) {
        if let Some(settings) = self.hardware_eraser_restore.take() {
            let _ = self.runtime.set_brush_settings(settings);
        }
    }

    fn select_canvas_color(&mut self, x: f32, y: f32) {
        let Some(sampled_color) = self.runtime.sample_visible_color(x, y) else {
            return;
        };
        let mut settings = self.runtime.brush_settings();
        self.previous_color = settings.color;
        settings.color = sampled_color;
        if let Err(error) = self.runtime.set_brush_settings(settings) {
            self.last_error = Some(error.to_string());
        }
    }

    fn finish_quick_eyedropper(&mut self, ui: &egui::Ui, sample: bool, x: f32, y: f32) {
        self.quick_eyedropper_press = None;
        self.last_status = None;
        if sample {
            self.select_canvas_color(x, y);
        }
        self.canvas_input_gate.finish();
        self.stroke_filter.reset();
        ui.ctx().request_repaint();
    }

    pub(super) fn enter_canvas_focus(&mut self) {
        if self.focus_restore.is_none() {
            self.focus_restore = Some((
                self.show_layers,
                self.show_brush,
                self.show_color_picker,
                self.show_settings,
            ));
            self.show_layers = false;
            self.show_brush = false;
            self.show_color_picker = false;
            self.show_settings = false;
        }
    }

    pub(super) fn leave_canvas_focus(&mut self) {
        if let Some((show_layers, show_brush, show_color_picker, show_settings)) =
            self.focus_restore.take()
        {
            self.show_layers = show_layers;
            self.show_brush = show_brush;
            self.show_color_picker = show_color_picker;
            self.show_settings = show_settings;
        }
    }

    pub(super) fn cancel_canvas_pointer_stroke(&mut self) {
        if self.runtime.has_active_stroke() {
            self.runtime.stroke_cancel();
        }
        self.quick_eyedropper_press = None;
        self.last_status = None;
        self.active_pointer_tool = None;
        self.active_native_pointer_id = None;
        self.last_native_pointer_time_ns = None;
        self.stroke_filter.reset();
        self.restore_hardware_eraser();
        self.canvas_input_gate.finish();
        self.leave_canvas_focus();
    }

    pub(super) fn native_pointer_dt(&mut self, event_time_nanos: i64) -> f32 {
        let dt = self
            .last_native_pointer_time_ns
            .map_or(1.0 / 120.0, |previous| {
                (event_time_nanos.saturating_sub(previous) as f32) / 1_000_000_000.0
            });
        self.last_native_pointer_time_ns = Some(event_time_nanos);
        dt
    }

    pub(super) fn route_native_stylus_sample(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        sample: NativePointerSample,
        pixels_per_point: f32,
    ) {
        if !sample.tool.is_stylus() {
            return;
        }

        let pointer_position = egui::pos2(sample.x / pixels_per_point, sample.y / pixels_per_point);
        let inside_canvas = response.rect.contains(pointer_position);
        let canvas_x = sample.x - response.rect.min.x * pixels_per_point;
        let canvas_y = sample.y - response.rect.min.y * pixels_per_point;
        let pressure = sample.pressure.clamp(0.05, 1.0);
        let stylus_input = StylusInput {
            tilt_radians: sample.tilt,
            orientation_radians: sample.orientation,
        };

        // Native stylus contacts use the same configurable quick-sampling gesture
        // as finger input. A pen movement before the delay falls back to a stroke.
        if let Some(mut pending) = self.quick_eyedropper_press {
            if pending.native_pointer_id == Some(sample.pointer_id) {
                let now = sample.event_time_nanos as f64 / 1_000_000_000.0;
                let delay_seconds = f64::from(self.quick_eyedropper_delay_ms) / 1_000.0;
                let was_activated = pending.activated;
                pending.activated |= now - pending.started_at >= delay_seconds;

                match sample.action {
                    PointerAction::Move => {
                        if !inside_canvas {
                            self.cancel_canvas_pointer_stroke();
                            ui.ctx().request_repaint();
                            return;
                        }
                        pending.last_position = pointer_position;
                        pending.pressure = pressure;
                        if pending.activated {
                            if !was_activated {
                                self.last_status = Some(
                                    "Quick eyedropper active — release to sample the color"
                                        .to_owned(),
                                );
                            }
                            self.quick_eyedropper_press = Some(pending);
                            ui.ctx().request_repaint();
                            return;
                        }

                        if (pointer_position - pending.origin).length_sq() > 144.0 {
                            self.quick_eyedropper_press = None;
                            self.last_status = None;
                            let origin_x =
                                (pending.origin.x - response.rect.min.x) * pixels_per_point;
                            let origin_y =
                                (pending.origin.y - response.rect.min.y) * pixels_per_point;
                            let geometry = pending
                                .stylus_input
                                .unwrap_or([sample.tilt, sample.orientation]);
                            self.stroke_filter.reset();
                            let _ = self.stroke_filter.filter([origin_x, origin_y], 1.0 / 120.0);
                            match self.runtime.stroke_begin_with_stylus_input(
                                origin_x,
                                origin_y,
                                pending.pressure,
                                StylusInput {
                                    tilt_radians: geometry[0],
                                    orientation_radians: geometry[1],
                                },
                            ) {
                                Ok(()) => {
                                    self.active_pointer_tool = Some(
                                        pending.native_tool.unwrap_or(PointerToolType::Stylus),
                                    );
                                    self.active_native_pointer_id = Some(sample.pointer_id);
                                    self.enter_canvas_focus();
                                }
                                Err(error) => {
                                    self.last_error = Some(error.to_string());
                                    self.canvas_input_gate.finish();
                                    self.stroke_filter.reset();
                                    return;
                                }
                            }
                            let dt = self.native_pointer_dt(sample.event_time_nanos);
                            let result = self
                                .stroke_filter
                                .filter([canvas_x, canvas_y], dt)
                                .map_or(Ok(()), |[x, y]| {
                                    self.runtime.stroke_move_with_stylus_input(
                                        x,
                                        y,
                                        pressure,
                                        stylus_input,
                                    )
                                });
                            if let Err(error) = result {
                                self.last_error = Some(error.to_string());
                                self.cancel_canvas_pointer_stroke();
                            } else {
                                ui.ctx().request_repaint();
                            }
                            return;
                        }
                        self.quick_eyedropper_press = Some(pending);
                        return;
                    }
                    PointerAction::Up => {
                        if !inside_canvas {
                            self.cancel_canvas_pointer_stroke();
                            ui.ctx().request_repaint();
                            return;
                        }
                        if pending.activated {
                            self.select_canvas_color(canvas_x, canvas_y);
                        } else {
                            let origin_x =
                                (pending.origin.x - response.rect.min.x) * pixels_per_point;
                            let origin_y =
                                (pending.origin.y - response.rect.min.y) * pixels_per_point;
                            let geometry = pending
                                .stylus_input
                                .unwrap_or([sample.tilt, sample.orientation]);
                            if let Err(error) = self
                                .runtime
                                .stroke_begin_with_stylus_input(
                                    origin_x,
                                    origin_y,
                                    pending.pressure,
                                    StylusInput {
                                        tilt_radians: geometry[0],
                                        orientation_radians: geometry[1],
                                    },
                                )
                                .and_then(|()| self.runtime.stroke_end())
                            {
                                self.last_error = Some(error.to_string());
                            }
                        }
                        self.quick_eyedropper_press = None;
                        self.last_status = None;
                        self.canvas_input_gate.finish();
                        self.stroke_filter.reset();
                        ui.ctx().request_repaint();
                        return;
                    }
                    PointerAction::Cancel | PointerAction::HoverExit => {
                        self.cancel_canvas_pointer_stroke();
                        ui.ctx().request_repaint();
                        return;
                    }
                    _ => {}
                }
            }
        }

        match sample.action {
            PointerAction::Down => {
                if self.quick_eyedropper_press.take().is_some() {
                    self.canvas_input_gate.finish();
                    self.last_status = None;
                }
                if self.runtime.has_active_stroke() {
                    self.cancel_canvas_pointer_stroke();
                }
                let started_on_canvas = inside_canvas
                    && self.floating_windows.as_ref().is_none_or(|windows| {
                        windows.canvas_input_allowed(pointer_position.x, pointer_position.y)
                    })
                    && !touch::started_over_widget(
                        ui.ctx(),
                        pointer_position,
                        response.layer_id,
                        response.rect,
                    );
                if !self.canvas_input_gate.begin(started_on_canvas) {
                    return;
                }
                if self.import_preview_active {
                    self.canvas_input_gate.finish();
                    return;
                }

                if sample.tool == PointerToolType::Stylus && self.quick_eyedropper_enabled {
                    self.quick_eyedropper_press = Some(QuickEyedropperPress {
                        started_at: sample.event_time_nanos as f64 / 1_000_000_000.0,
                        origin: pointer_position,
                        last_position: pointer_position,
                        pressure,
                        activated: false,
                        native_pointer_id: Some(sample.pointer_id),
                        native_tool: Some(sample.tool),
                        stylus_input: Some([sample.tilt, sample.orientation]),
                    });
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(u64::from(
                            self.quick_eyedropper_delay_ms,
                        )));
                    return;
                }

                if sample.tool == PointerToolType::Eraser {
                    self.hardware_eraser_restore = Some(self.runtime.brush_settings().clone());
                    let _ = self.runtime.set_eraser_enabled(true);
                }

                self.stroke_filter.reset();
                let dt = self.native_pointer_dt(sample.event_time_nanos);
                let _ = self.stroke_filter.filter([canvas_x, canvas_y], dt);
                match self.runtime.stroke_begin_with_stylus_input(
                    canvas_x,
                    canvas_y,
                    pressure,
                    stylus_input,
                ) {
                    Ok(()) => {
                        self.active_pointer_tool = Some(sample.tool);
                        self.active_native_pointer_id = Some(sample.pointer_id);
                        self.enter_canvas_focus();
                        ui.ctx().request_repaint();
                    }
                    Err(error) => {
                        self.last_error = Some(error.to_string());
                        self.restore_hardware_eraser();
                        self.stroke_filter.reset();
                    }
                }
            }
            PointerAction::Move => {
                if !self.canvas_input_gate.owns_canvas()
                    || self.active_native_pointer_id != Some(sample.pointer_id)
                {
                    return;
                }
                if !inside_canvas {
                    self.cancel_canvas_pointer_stroke();
                    ui.ctx().request_repaint();
                    return;
                }
                let dt = self.native_pointer_dt(sample.event_time_nanos);
                let result =
                    self.stroke_filter
                        .filter([canvas_x, canvas_y], dt)
                        .map_or(Ok(()), |[x, y]| {
                            self.runtime
                                .stroke_move_with_stylus_input(x, y, pressure, stylus_input)
                        });
                if let Err(error) = result {
                    self.last_error = Some(error.to_string());
                    self.cancel_canvas_pointer_stroke();
                } else {
                    ui.ctx().request_repaint();
                }
            }
            PointerAction::Up => {
                if !self.canvas_input_gate.owns_canvas() {
                    self.canvas_input_gate.finish();
                    return;
                }
                match pointer_release_disposition(self.active_native_pointer_id, sample.pointer_id)
                {
                    PointerReleaseDisposition::NoActivePointer => {
                        // A Down was latched to the canvas, but stroke creation
                        // failed before assigning a native pointer owner.
                        self.canvas_input_gate.finish();
                        return;
                    }
                    PointerReleaseDisposition::UnrelatedPointer => {
                        // Do not release another stylus's capture when a secondary
                        // pointer sends Up.
                        return;
                    }
                    PointerReleaseDisposition::CapturedPointer => {}
                }
                let result = if inside_canvas {
                    let dt = self.native_pointer_dt(sample.event_time_nanos);
                    let finish_sample = self.stroke_filter.filter([canvas_x, canvas_y], dt).map_or(
                        Ok(()),
                        |[x, y]| {
                            self.runtime
                                .stroke_move_with_stylus_input(x, y, pressure, stylus_input)
                        },
                    );
                    finish_sample.and_then(|()| self.runtime.stroke_end())
                } else {
                    self.runtime.stroke_cancel();
                    Ok(())
                };
                self.active_pointer_tool = None;
                self.active_native_pointer_id = None;
                self.last_native_pointer_time_ns = None;
                self.stroke_filter.reset();
                self.restore_hardware_eraser();
                self.canvas_input_gate.finish();
                self.leave_canvas_focus();
                if let Err(error) = result {
                    self.last_error = Some(error.to_string());
                }
                ui.ctx().request_repaint();
            }
            PointerAction::Cancel | PointerAction::HoverExit => {
                if sample.action == PointerAction::Cancel
                    || self.active_native_pointer_id == Some(sample.pointer_id)
                {
                    self.cancel_canvas_pointer_stroke();
                    ui.ctx().request_repaint();
                }
            }
            PointerAction::HoverEnter
            | PointerAction::HoverMove
            | PointerAction::ButtonPress
            | PointerAction::ButtonRelease => {}
        }
    }

    pub(super) fn route_canvas_pointer(&mut self, ui: &egui::Ui, response: &egui::Response) {
        let pixels_per_point = ui.ctx().pixels_per_point().max(f32::EPSILON);
        let (overflowed, native_samples) = android_input::take_samples();
        let now = Instant::now();
        let mut palm_seen = false;

        if self.show_settings {
            self.cancel_canvas_pointer_stroke();
            self.stylus_guard.cancel_all();
            self.multi_touch_active = false;
            self.multi_touch_canvas_owned = false;
            self.last_gesture_pivot = None;
            return;
        }

        for sample in native_samples {
            self.stylus_guard
                .observe(sample.pointer_id, sample.tool, sample.action, now);
            if sample.tool.is_palm() {
                palm_seen = true;
                if self.active_pointer_tool == Some(PointerToolType::Finger) {
                    self.cancel_canvas_pointer_stroke();
                }
            }
            if sample.tool.is_stylus() && !self.import_preview_active {
                self.route_native_stylus_sample(ui, response, sample, pixels_per_point);
            } else if sample.action == PointerAction::Cancel
                && self.active_native_pointer_id.is_some()
            {
                self.cancel_canvas_pointer_stroke();
            }
        }

        if overflowed {
            self.cancel_canvas_pointer_stroke();
            self.stylus_guard.cancel_all();
            self.last_error = Some(
                "Native pointer queue overflowed; the active stroke was safely cancelled"
                    .to_owned(),
            );
            ui.ctx().request_repaint();
            return;
        }

        let finger_blocked = palm_seen || self.stylus_guard.blocks_finger_drawing(Instant::now());
        if finger_blocked && self.active_pointer_tool == Some(PointerToolType::Finger) {
            self.cancel_canvas_pointer_stroke();
        }

        // Never let a palm or a second finger cancel a live native pen stroke.
        if self.active_native_pointer_id.is_some() || finger_blocked {
            self.multi_touch_active = false;
            self.multi_touch_canvas_owned = false;
            self.last_gesture_pivot = None;
            return;
        }

        let import_active = self.import_preview_active;
        if let Some(gesture) = ui.input(|input| input.multi_touch()) {
            if !self.multi_touch_active {
                self.multi_touch_active = true;
                self.last_gesture_pivot = None;
                self.multi_touch_canvas_owned = !self.canvas_input_gate.owns_ui()
                    && response.rect.contains(gesture.center_pos)
                    && self.floating_windows.as_ref().is_none_or(|windows| {
                        windows.canvas_input_allowed(gesture.center_pos.x, gesture.center_pos.y)
                    })
                    && !touch::started_over_widget(
                        ui.ctx(),
                        gesture.center_pos,
                        response.layer_id,
                        response.rect,
                    );
            }
            if self.quick_eyedropper_press.take().is_some() {
                self.canvas_input_gate.finish();
                self.last_status = None;
            }

            // A second contact takes ownership from the brush before navigation
            // or image-preview transforms are applied.
            if self.runtime.has_active_stroke() {
                self.cancel_canvas_pointer_stroke();
            }
            if self.multi_touch_canvas_owned {
                let pivot = (gesture.center_pos - response.rect.min) * pixels_per_point;
                let pan = gesture.translation_delta * pixels_per_point;
                let zoom = if gesture.zoom_delta.is_finite() {
                    gesture.zoom_delta.clamp(0.1, 16.0)
                } else {
                    1.0
                };
                let rotation = if gesture.rotation_delta.is_finite() {
                    gesture.rotation_delta
                } else {
                    0.0
                };

                if import_active {
                    match self.runtime.image_import_quad_screen() {
                        Ok(mut points) => {
                            let (sin, cos) = rotation.sin_cos();
                            for corner in 0..4 {
                                let offset = corner * 2;
                                let relative_x = (points[offset] - pivot.x) * zoom;
                                let relative_y = (points[offset + 1] - pivot.y) * zoom;
                                points[offset] =
                                    pivot.x + relative_x * cos - relative_y * sin + pan.x;
                                points[offset + 1] =
                                    pivot.y + relative_x * sin + relative_y * cos + pan.y;
                            }
                            self.update_import_quad(points);
                        }
                        Err(error) => self.last_error = Some(error.to_string()),
                    }
                } else {
                    self.last_gesture_pivot = Some([pivot.x, pivot.y]);
                    self.runtime
                        .apply_viewport_gesture(pan.x, pan.y, zoom, rotation, pivot.x, pivot.y);
                }
                ui.ctx().request_repaint();
            }
            return;
        }

        // Snap once when all multi-touch contacts have been released. Applying
        // a snap to every incremental delta would make cardinal angles sticky.
        if self.multi_touch_active {
            self.multi_touch_active = false;
            self.multi_touch_canvas_owned = false;
            self.canvas_input_gate.finish();
            if let Some([pivot_x, pivot_y]) = self.last_gesture_pivot.take() {
                self.runtime.snap_viewport_rotation(pivot_x, pivot_y);
                ui.ctx().request_repaint();
            }
            // A queued touch release must not start a new stroke after a pinch.
            return;
        }

        // Winit can deliver several Android Touch events before one egui frame.
        // Preserve every phase in order: taking only the last event drops Start/End
        // when a short stroke is fully queued between redraws.
        let samples = ui.input(|input| {
            let touch_samples = input
                .events
                .iter()
                .filter_map(|event| match event {
                    egui::Event::Touch {
                        phase, pos, force, ..
                    } => Some((*phase, *pos, *force)),
                    _ => None,
                })
                .collect::<Vec<_>>();

            if touch_samples.is_empty() {
                vec![(
                    input.pointer.interact_pos(),
                    input.pointer.button_pressed(egui::PointerButton::Primary),
                    input.pointer.button_down(egui::PointerButton::Primary),
                    input.pointer.button_released(egui::PointerButton::Primary),
                    false,
                    1.0,
                )]
            } else {
                touch_samples
                    .into_iter()
                    .map(|(phase, position, force)| {
                        let pressure = force.unwrap_or(1.0).clamp(0.05, 1.0);
                        match phase {
                            egui::TouchPhase::Start => {
                                (Some(position), true, true, false, false, pressure)
                            }
                            egui::TouchPhase::Move => {
                                (Some(position), false, true, false, false, pressure)
                            }
                            egui::TouchPhase::End => {
                                (Some(position), false, false, true, false, pressure)
                            }
                            egui::TouchPhase::Cancel => {
                                (Some(position), false, false, true, true, pressure)
                            }
                        }
                    })
                    .collect()
            }
        });

        for (position, pressed, down, released, cancelled, pressure) in samples {
            let mut active_stroke = self.runtime.has_active_stroke();
            if cancelled {
                self.cancel_canvas_pointer_stroke();
                ui.ctx().request_repaint();
                continue;
            }

            let position = position.or_else(|| {
                self.quick_eyedropper_press
                    .map(|pending| pending.last_position)
            });
            let Some(position) = position else {
                if released {
                    self.canvas_input_gate.finish();
                }
                if released && active_stroke {
                    if let Err(error) = self.runtime.stroke_end() {
                        self.last_error = Some(error.to_string());
                    }
                    self.active_pointer_tool = None;
                    self.stroke_filter.reset();
                    self.leave_canvas_focus();
                    ui.ctx().request_repaint();
                } else if active_stroke {
                    self.cancel_canvas_pointer_stroke();
                }
                if released {
                    self.import_drag = None;
                    self.stroke_filter.reset();
                }
                continue;
            };

            if pressed {
                let started_on_canvas = response.rect.contains(position)
                    && self
                        .floating_windows
                        .as_ref()
                        .is_none_or(|windows| windows.canvas_input_allowed(position.x, position.y))
                    && !touch::started_over_widget(
                        ui.ctx(),
                        position,
                        response.layer_id,
                        response.rect,
                    );
                if !self.canvas_input_gate.begin(started_on_canvas) {
                    if released {
                        self.canvas_input_gate.finish();
                    }
                    continue;
                }
            }
            if !self.canvas_input_gate.owns_canvas() {
                if released {
                    self.canvas_input_gate.finish();
                }
                continue;
            }

            let x = (position.x - response.rect.min.x) * pixels_per_point;
            let y = (position.y - response.rect.min.y) * pixels_per_point;

            // The contact origin is latched by CanvasInputGate. Once a stroke owns
            // the canvas, hover/layer changes must not silently cancel touch input.

            if import_active {
                self.quick_eyedropper_press = None;
                if pressed {
                    match self.runtime.image_import_quad_screen() {
                        Ok(base_quad) => {
                            let corner_radius = 32.0 * pixels_per_point;
                            let mut selected_corner = None;
                            let mut nearest_distance = corner_radius * corner_radius;
                            let mut min_x = f32::INFINITY;
                            let mut max_x = f32::NEG_INFINITY;
                            let mut min_y = f32::INFINITY;
                            let mut max_y = f32::NEG_INFINITY;

                            for corner in 0..4 {
                                let offset = corner * 2;
                                let corner_x = base_quad[offset];
                                let corner_y = base_quad[offset + 1];
                                min_x = min_x.min(corner_x);
                                max_x = max_x.max(corner_x);
                                min_y = min_y.min(corner_y);
                                max_y = max_y.max(corner_y);
                                let dx = corner_x - x;
                                let dy = corner_y - y;
                                let distance = dx * dx + dy * dy;
                                if distance <= nearest_distance {
                                    nearest_distance = distance;
                                    selected_corner = Some(corner);
                                }
                            }

                            let inside_preview_bounds =
                                x >= min_x && x <= max_x && y >= min_y && y <= max_y;
                            if selected_corner.is_some() || inside_preview_bounds {
                                self.import_drag = Some(ImportDragState {
                                    pointer_start: [x, y],
                                    base_quad,
                                    corner: selected_corner,
                                });
                            } else {
                                self.import_drag = None;
                            }
                        }
                        Err(error) => {
                            self.import_drag = None;
                            self.last_error = Some(error.to_string());
                        }
                    }
                } else if down {
                    if let Some(drag) = self.import_drag {
                        let delta_x = x - drag.pointer_start[0];
                        let delta_y = y - drag.pointer_start[1];
                        let mut updated = drag.base_quad;
                        if let Some(corner) = drag.corner {
                            let offset = corner * 2;
                            updated[offset] += delta_x;
                            updated[offset + 1] += delta_y;
                        } else {
                            for corner in 0..4 {
                                let offset = corner * 2;
                                updated[offset] += delta_x;
                                updated[offset + 1] += delta_y;
                            }
                        }
                        self.update_import_quad(updated);
                        ui.ctx().request_repaint();
                    }
                } else if released {
                    self.import_drag = None;
                }
                continue;
            }
            let now = ui.input(|input| input.time);

            // The first contact is held briefly before deciding between a dot/brush
            // stroke and the configurable long-press color sampler.
            if pressed && self.quick_eyedropper_enabled && !active_stroke {
                self.quick_eyedropper_press = Some(QuickEyedropperPress {
                    started_at: now,
                    origin: position,
                    last_position: position,
                    pressure,
                    activated: false,
                    native_pointer_id: None,
                    native_tool: None,
                    stylus_input: None,
                });
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(u64::from(
                        self.quick_eyedropper_delay_ms,
                    )));
                continue;
            }

            if let Some(mut pending) = self.quick_eyedropper_press {
                let delay_seconds = f64::from(self.quick_eyedropper_delay_ms) / 1_000.0;
                let was_activated = pending.activated;
                pending.activated |= now - pending.started_at >= delay_seconds;
                if down {
                    pending.last_position = position;
                    pending.pressure = pressure;
                }
                if pending.activated && !was_activated {
                    self.last_status =
                        Some("Quick eyedropper active — release to sample the color".to_owned());
                    ui.ctx().request_repaint();
                }

                if released {
                    let sample = pending.activated;
                    self.finish_quick_eyedropper(ui, sample, x, y);
                    if !sample && self.finger_drawing {
                        let origin_x = (pending.origin.x - response.rect.min.x) * pixels_per_point;
                        let origin_y = (pending.origin.y - response.rect.min.y) * pixels_per_point;
                        if let Err(error) = self
                            .runtime
                            .stroke_begin(origin_x, origin_y, pending.pressure)
                            .and_then(|()| self.runtime.stroke_end())
                        {
                            self.last_error = Some(error.to_string());
                        }
                        ui.ctx().request_repaint();
                    }
                    continue;
                }

                if pending.activated {
                    self.quick_eyedropper_press = Some(pending);
                    continue;
                }

                let moved_distance_sq = (position - pending.origin).length_sq();
                if down && moved_distance_sq > 144.0 {
                    self.quick_eyedropper_press = None;
                    self.last_status = None;
                    if !self.finger_drawing {
                        self.canvas_input_gate.finish();
                        continue;
                    }

                    let origin_x = (pending.origin.x - response.rect.min.x) * pixels_per_point;
                    let origin_y = (pending.origin.y - response.rect.min.y) * pixels_per_point;
                    let dt = ui.input(|input| input.stable_dt);
                    self.stroke_filter.reset();
                    let _ = self.stroke_filter.filter([origin_x, origin_y], dt);
                    match self
                        .runtime
                        .stroke_begin(origin_x, origin_y, pending.pressure)
                    {
                        Ok(()) => {
                            self.active_pointer_tool = Some(PointerToolType::Finger);
                            self.enter_canvas_focus();
                            active_stroke = true;
                        }
                        Err(error) => {
                            self.last_error = Some(error.to_string());
                            self.canvas_input_gate.finish();
                            self.stroke_filter.reset();
                            continue;
                        }
                    }
                } else {
                    self.quick_eyedropper_press = Some(pending);
                    let remaining_ms = ((delay_seconds - (now - pending.started_at)).max(0.0)
                        * 1_000.0)
                        .ceil() as u64;
                    if remaining_ms > 0 {
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_millis(remaining_ms));
                    }
                    continue;
                }
            }

            if !self.finger_drawing && !active_stroke {
                self.leave_canvas_focus();
                continue;
            }

            let dt = ui.input(|input| input.stable_dt);
            let result = if pressed {
                self.stroke_filter.reset();
                let _ = self.stroke_filter.filter([x, y], dt);
                let result = self.runtime.stroke_begin(x, y, pressure);
                if result.is_ok() {
                    self.active_pointer_tool = Some(PointerToolType::Finger);
                    self.enter_canvas_focus();
                }
                result
            } else if down {
                match self.stroke_filter.filter([x, y], dt) {
                    Some([filtered_x, filtered_y]) => {
                        self.runtime.stroke_move(filtered_x, filtered_y, pressure)
                    }
                    None => Ok(()),
                }
            } else if released {
                let finish = if active_stroke {
                    match self.stroke_filter.filter([x, y], dt) {
                        Some([filtered_x, filtered_y]) => self
                            .runtime
                            .stroke_move(filtered_x, filtered_y, pressure)
                            .and_then(|()| self.runtime.stroke_end()),
                        None => self.runtime.stroke_end(),
                    }
                } else {
                    self.runtime.stroke_end()
                };
                self.active_pointer_tool = None;
                self.stroke_filter.reset();
                self.canvas_input_gate.finish();
                self.leave_canvas_focus();
                finish
            } else {
                continue;
            };

            if let Err(error) = result {
                self.cancel_canvas_pointer_stroke();
                self.last_error = Some(error.to_string());
            } else {
                ui.ctx().request_repaint();
            }
        }
    }
}
