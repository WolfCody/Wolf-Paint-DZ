use eframe::egui::{self, Button, Color32, Id, Order, Rect, ScrollArea, Sense, Ui, Vec2, vec2};

/// Phone/tablet breakpoint shared by editor panels.
pub const PHONE_MAX_WIDTH: f32 = 600.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawerAction {
    None,
    Close,
    Collapse,
    Expand,
    Rotate,
}

pub fn is_phone(ctx: &egui::Context) -> bool {
    ctx.content_rect().width() < PHONE_MAX_WIDTH
}

/// Clears transient touch positions so the editor can restore the
/// persistent model's default panel placement after a workspace reset.
pub fn reset_floating_drawer_positions(ctx: &egui::Context) {
    for id in [
        "dzp-brush-window",
        "dzp-layers-window",
        "dzp-color-window",
        "dzp-editor-settings-window",
    ] {
        ctx.data_mut(|data| data.remove::<egui::Pos2>(Id::new((id, "position"))));
    }
}

#[derive(Clone, Copy)]
struct HeaderPressState {
    pressed_at: f64,
    start_position: egui::Pos2,
    start_pointer: egui::Pos2,
}

#[derive(Clone, Copy)]
struct HandleDragState {
    start_position: egui::Pos2,
    start_pointer: egui::Pos2,
}

fn update_header_drag(
    ctx: &egui::Context,
    id: &'static str,
    position: &mut egui::Pos2,
    response: &egui::Response,
) {
    const LONG_PRESS_SECONDS: f64 = 0.4;
    let press_id = Id::new((id, "header-long-press"));
    if response.is_pointer_button_down_on() {
        if let Some(pointer) = response.interact_pointer_pos() {
            let now = ctx.input(|input| input.time);
            let state = ctx.data(|data| data.get_temp::<HeaderPressState>(press_id));
            match state {
                Some(state) if now - state.pressed_at >= LONG_PRESS_SECONDS => {
                    *position = state.start_position + (pointer - state.start_pointer);
                }
                Some(_) => {}
                None => {
                    ctx.data_mut(|data| {
                        data.insert_temp(
                            press_id,
                            HeaderPressState {
                                pressed_at: now,
                                start_position: *position,
                                start_pointer: pointer,
                            },
                        )
                    });
                }
            }
        }
    } else {
        ctx.data_mut(|data| data.remove::<HeaderPressState>(press_id));
    }
}

/// A dedicated corner grip starts moving immediately, without the header long-press delay.
fn update_handle_drag(
    ctx: &egui::Context,
    id: &'static str,
    position: &mut egui::Pos2,
    response: &egui::Response,
) {
    let drag_id = Id::new((id, "corner-handle-drag"));
    if response.drag_started() {
        if let Some(pointer) = response.interact_pointer_pos() {
            ctx.data_mut(|data| {
                data.insert_temp(
                    drag_id,
                    HandleDragState {
                        start_position: *position,
                        start_pointer: pointer,
                    },
                )
            });
        }
    }

    if response.dragged() {
        if let (Some(pointer), Some(state)) = (
            response.interact_pointer_pos(),
            ctx.data(|data| data.get_temp::<HandleDragState>(drag_id)),
        ) {
            *position = state.start_position + (pointer - state.start_pointer);
        }
    }

    if !response.is_pointer_button_down_on() {
        ctx.data_mut(|data| data.remove::<HandleDragState>(drag_id));
    }
}

/// Shows a touch-sized floating editor panel. A dedicated corner grip moves it
/// immediately; the title also supports a deliberate long-press drag as a fallback.
pub fn show_floating_drawer(
    ctx: &egui::Context,
    safe_rect: Rect,
    id: &'static str,
    title: &'static str,
    initial_pos: egui::Pos2,
    width: f32,
    max_height: f32,
    collapsed: bool,
    add_contents: impl FnOnce(&mut Ui),
) -> (Rect, DrawerAction) {
    let mut action = DrawerAction::None;
    let width = width.min((safe_rect.width() - 16.0).max(160.0));
    let max_height = max_height.min((safe_rect.height() - 16.0).max(160.0));
    let position_id = Id::new((id, "position"));
    let mut position = ctx
        .data(|data| data.get_temp::<egui::Pos2>(position_id))
        .unwrap_or(initial_pos);

    if collapsed {
        let response = egui::Area::new(Id::new(id))
            .order(Order::Foreground)
            .fixed_pos(position)
            .show(ctx, |ui| {
                egui::Frame::default()
                    .fill(Color32::from_rgba_unmultiplied(25, 31, 40, 248))
                    .stroke(egui::Stroke::new(1.0, Color32::from_white_alpha(48)))
                    .corner_radius(12.0)
                    .inner_margin(egui::Margin::same(4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let handle = ui
                                .add_sized(
                                    vec2(44.0, 44.0),
                                    egui::Label::new("≡").sense(Sense::drag()),
                                )
                                .on_hover_text("Drag this corner to move the panel");
                            update_handle_drag(ctx, id, &mut position, &handle);

                            let header = ui.add_sized(
                                vec2(width.min(150.0), 44.0),
                                egui::Label::new(title).sense(Sense::click_and_drag()),
                            );
                            if header.clicked() {
                                action = DrawerAction::Expand;
                            }
                            update_header_drag(ctx, id, &mut position, &header);
                            if ui.add_sized(Vec2::splat(44.0), Button::new("×")).clicked() {
                                action = DrawerAction::Close;
                            }
                        });
                    })
                    .response
                    .rect
            });
        let mut drawer_rect = response.inner;
        position.x = position.x.clamp(
            safe_rect.left(),
            (safe_rect.right() - drawer_rect.width()).max(safe_rect.left()),
        );
        position.y = position.y.clamp(
            safe_rect.top(),
            (safe_rect.bottom() - drawer_rect.height()).max(safe_rect.top()),
        );
        drawer_rect = drawer_rect.translate(position - drawer_rect.min);
        ctx.data_mut(|data| data.insert_temp(position_id, position));
        return (drawer_rect, action);
    }

    let response = egui::Area::new(Id::new(id))
        .order(Order::Foreground)
        .fixed_pos(position)
        .show(ctx, |ui| {
            egui::Frame::default()
                .fill(Color32::from_rgba_unmultiplied(25, 31, 40, 242))
                .stroke(egui::Stroke::new(1.0, Color32::from_white_alpha(34)))
                .corner_radius(14.0)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.horizontal(|ui| {
                        let handle = ui
                            .add_sized(vec2(44.0, 44.0), egui::Label::new("≡").sense(Sense::drag()))
                            .on_hover_text("Drag this corner to move the panel");
                        update_handle_drag(ctx, id, &mut position, &handle);

                        let header_width = (width - 184.0).max(40.0);
                        let header = ui.add_sized(
                            vec2(header_width, 44.0),
                            egui::Label::new(title).sense(Sense::drag()),
                        );
                        update_header_drag(ctx, id, &mut position, &header);

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add_sized(Vec2::splat(44.0), Button::new("×")).clicked() {
                                action = DrawerAction::Close;
                            }
                            if ui.add_sized(Vec2::splat(44.0), Button::new("—")).clicked() {
                                action = DrawerAction::Collapse;
                            }
                            if ui
                                .add_sized(Vec2::splat(44.0), Button::new("↻"))
                                .on_hover_text("Rotate panel layout by 90°")
                                .clicked()
                            {
                                action = DrawerAction::Rotate;
                            }
                        });
                    });
                    ui.separator();
                    let available_scroll_height = (safe_rect.height() - 112.0).max(88.0);
                    let preferred_scroll_height =
                        (max_height - 100.0).clamp(88.0, available_scroll_height);
                    ScrollArea::vertical()
                        .max_height(preferred_scroll_height)
                        .auto_shrink([false, false])
                        .show(ui, add_contents);
                })
                .response
                .rect
        });
    let mut drawer_rect = response.inner;
    position.x = position.x.clamp(
        safe_rect.left(),
        (safe_rect.right() - drawer_rect.width()).max(safe_rect.left()),
    );
    position.y = position.y.clamp(
        safe_rect.top(),
        (safe_rect.bottom() - drawer_rect.height()).max(safe_rect.top()),
    );
    drawer_rect = drawer_rect.translate(position - drawer_rect.min);
    ctx.data_mut(|data| data.insert_temp(position_id, position));

    (drawer_rect, action)
}

/// Shows app-wide settings as a stable, nearly full-screen sheet.
///
/// Unlike tool drawers this panel is not draggable or collapsible: its width and
/// scroll viewport are derived only from the current safe content rectangle.
pub fn show_settings_sheet(
    ctx: &egui::Context,
    safe_rect: Rect,
    add_contents: impl FnOnce(&mut Ui),
) -> bool {
    show_editor_sheet(
        ctx,
        safe_rect,
        "dzp-editor-settings",
        "Settings",
        true,
        add_contents,
    )
}

/// Shared modal shell; the brush studio manages its own list scroll area.
pub fn show_editor_sheet(
    ctx: &egui::Context,
    safe_rect: Rect,
    id: &'static str,
    title: &'static str,
    scroll_body: bool,
    add_contents: impl FnOnce(&mut Ui),
) -> bool {
    let phone = safe_rect.width() < PHONE_MAX_WIDTH;
    let width = if phone {
        (safe_rect.width() - 16.0).max(180.0)
    } else {
        (safe_rect.width() - 32.0).clamp(280.0, 560.0)
    };
    let height = (safe_rect.height() - 16.0).max(180.0);
    let panel_size = vec2(width, height);
    let panel_position = safe_rect.center() - panel_size * 0.5;
    let mut close_requested = false;

    // The foreground backdrop prevents a settings gesture from reaching the canvas.
    egui::Area::new(Id::new((id, "backdrop")))
        .order(Order::Foreground)
        .fixed_pos(safe_rect.min)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(safe_rect.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(0, 0, 0, 132));
        });

    egui::Area::new(Id::new((id, "sheet")))
        .order(Order::Foreground)
        .fixed_pos(panel_position)
        .show(ctx, |ui| {
            egui::Frame::default()
                .fill(Color32::from_rgb(34, 41, 50))
                .stroke(egui::Stroke::new(1.0, Color32::from_white_alpha(44)))
                .corner_radius(16.0)
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    // Frame margins are part of the visible sheet size.
                    let content_size = (panel_size - vec2(24.0, 24.0)).max(vec2(144.0, 120.0));
                    ui.set_min_size(content_size);
                    ui.set_max_size(content_size);
                    ui.set_width(content_size.x);

                    ui.horizontal(|ui| {
                        ui.heading(title);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add_sized(Vec2::splat(44.0), Button::new("✓"))
                                .on_hover_text("Done")
                                .clicked()
                            {
                                close_requested = true;
                            }
                        });
                    });
                    ui.separator();

                    if scroll_body {
                        let scroll_height = (content_size.y - 64.0).max(72.0);
                        ScrollArea::vertical()
                            .id_salt((id, "scroll"))
                            .max_height(scroll_height)
                            .auto_shrink([false, false])
                            .show(ui, add_contents);
                    } else {
                        add_contents(ui);
                    }
                });
        });

    if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
        close_requested = true;
    }

    close_requested
}
