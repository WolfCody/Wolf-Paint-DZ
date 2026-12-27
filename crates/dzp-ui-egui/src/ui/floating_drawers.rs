use crate::ui::egui::{self, Button, Color32, Id, Order, Rect, ScrollArea, Ui, Vec2, vec2};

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
        ctx.data_mut(|data| data.remove::<egui::Pos2>(Id::unique((id, "position"))));
    }
}

/// Move only from a dedicated title response, never from panel contents.
#[cfg(target_os = "android")]
fn update_title_drag(ctx: &egui::Context, position: &mut egui::Pos2, response: &egui::Response) {
    if response.dragged() {
        *position += response.drag_delta();
        ctx.request_repaint();
    }
}

fn clamp_position(position: egui::Pos2, size: Vec2, safe_rect: Rect) -> egui::Pos2 {
    egui::pos2(
        position.x.clamp(
            safe_rect.left(),
            (safe_rect.right() - size.x).max(safe_rect.left()),
        ),
        position.y.clamp(
            safe_rect.top(),
            (safe_rect.bottom() - size.y).max(safe_rect.top()),
        ),
    )
}

/// Shows a touch-sized floating panel whose title can be dragged immediately.
#[cfg(target_os = "android")]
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
    // The frame has 8 points of margin on both sides plus its border.
    let width = width.min((safe_rect.width() - 18.0).max(1.0));
    let max_height = max_height.min(safe_rect.height()).max(1.0);
    let position_id = Id::unique((id, "position"));
    let size_id = Id::unique((id, "measured-size", collapsed));
    let estimated_size = vec2(width + 18.0, if collapsed { 62.0 } else { max_height });
    let measured_size = ctx
        .data(|data| data.get_temp::<Vec2>(size_id))
        .unwrap_or(estimated_size)
        .min(safe_rect.size());
    let mut position = clamp_position(
        ctx.data(|data| data.get_temp::<egui::Pos2>(position_id))
            .unwrap_or(initial_pos),
        measured_size,
        safe_rect,
    );

    let response = egui::Area::new(Id::unique(id))
        .order(Order::Foreground)
        .fixed_pos(position)
        .show(ctx, |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(safe_rect));
            egui::Frame::default()
                .fill(Color32::from_rgba_unmultiplied(32, 32, 35, 248))
                .stroke(egui::Stroke::new(1.0, Color32::from_white_alpha(48)))
                .corner_radius(12.0)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.horizontal(|ui| {
                        let buttons_width = if collapsed { 48.0 } else { 144.0 };
                        let header = ui
                            .add_sized(
                                vec2((width - buttons_width).max(1.0), 44.0),
                                egui::Label::new(title)
                                    .truncate()
                                    .sense(egui::Sense::click_and_drag()),
                            )
                            .on_hover_text("Drag title to move panel");
                        update_title_drag(ctx, &mut position, &header);
                        if collapsed && header.clicked() {
                            action = DrawerAction::Expand;
                        }
                        if !collapsed {
                            if ui
                                .add_sized(Vec2::splat(44.0), Button::new("R"))
                                .on_hover_text("Rotate panel layout")
                                .clicked()
                            {
                                action = DrawerAction::Rotate;
                            }
                            if ui.add_sized(Vec2::splat(44.0), Button::new("-")).clicked() {
                                action = DrawerAction::Collapse;
                            }
                        }
                        if ui.add_sized(Vec2::splat(44.0), Button::new("X")).clicked() {
                            action = DrawerAction::Close;
                        }
                    });
                    if !collapsed {
                        ui.separator();
                        ScrollArea::vertical()
                            .max_height((max_height - 82.0).max(1.0))
                            .auto_shrink([false, false])
                            .show(ui, add_contents);
                    }
                })
                .response
                .rect
        });
    let drawer_rect = response.inner;
    position = clamp_position(position, drawer_rect.size(), safe_rect);
    if position != drawer_rect.min {
        ctx.request_repaint();
    }
    ctx.data_mut(|data| {
        data.insert_temp(position_id, position);
        data.insert_temp(size_id, drawer_rect.size());
    });

    // Hit testing must describe the rectangle painted this frame, not the
    // prospective position which will only be applied on the next frame.
    (drawer_rect.intersect(safe_rect), action)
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

fn editor_sheet_rect(safe_rect: Rect, id: &str) -> Rect {
    let phone = safe_rect.width() < PHONE_MAX_WIDTH;
    let available_width = (safe_rect.width() - 16.0).max(1.0);
    let available_height = (safe_rect.height() - 16.0).max(1.0);
    let quick = id == "dzp-quick-brush";
    let tool = matches!(
        id,
        "dzp-brush-studio" | "dzp-layers-sheet" | "dzp-color-sheet"
    );
    let anchor_bottom = quick || (tool && phone && safe_rect.height() >= 480.0);
    let width = if quick {
        available_width.min(420.0)
    } else if anchor_bottom {
        // Leave a visible strip of canvas beside the side-aligned tool panels.
        let fraction = if id == "dzp-layers-sheet" { 0.88 } else { 0.84 };
        available_width.min((safe_rect.width() * fraction).max(284.0))
    } else if phone {
        available_width
    } else {
        available_width.min(560.0)
    };
    let height = if quick {
        available_height.min(210.0)
    } else if anchor_bottom {
        available_height.min((safe_rect.height() * 0.82).max(380.0))
    } else {
        available_height
    };
    let size = vec2(width, height);
    let mut position = safe_rect.center() - size * 0.5;
    if anchor_bottom {
        position.y = safe_rect.bottom() - height - 8.0;
        if tool {
            position.x = if id == "dzp-layers-sheet" {
                safe_rect.right() - width - 8.0
            } else {
                safe_rect.left() + 8.0
            };
        }
    }
    Rect::from_min_size(position, size)
}

/// Shared sheet shell. Scrollable lists can manage their own scroll viewport.
pub fn show_editor_sheet(
    ctx: &egui::Context,
    safe_rect: Rect,
    id: &'static str,
    title: &'static str,
    scroll_body: bool,
    add_contents: impl FnOnce(&mut Ui),
) -> bool {
    let panel = editor_sheet_rect(safe_rect, id);
    let panel_size = panel.size();
    let mut close_requested = false;
    let dismiss_on_outside = matches!(
        id,
        "dzp-quick-brush" | "dzp-brush-studio" | "dzp-layers-sheet" | "dzp-color-sheet"
    );

    // Two sibling foreground areas can swap z-order when a drag begins on
    // the backdrop. Keep both in one fixed area so no invisible input layer
    // can ever rise above the sheet. Leave the dock outside the input rect.
    let popup_open = egui::Popup::is_any_open(ctx);
    egui::Area::new(Id::unique((id, "sheet")))
        .order(Order::Foreground)
        .fixed_pos(safe_rect.min)
        .constrain(false)
        .show(ctx, |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(safe_rect));
            ui.set_min_size(safe_rect.size());
            ui.set_max_size(safe_rect.size());
            let dim = if dismiss_on_outside { 26 } else { 132 };
            ui.painter().rect_filled(
                safe_rect,
                0.0,
                Color32::from_rgba_unmultiplied(0, 0, 0, dim),
            );
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(panel));
            child.set_clip_rect(child.clip_rect().intersect(panel));
            let ui = &mut child;
            egui::Frame::default()
                .fill(Color32::from_rgb(32, 32, 35))
                .stroke(egui::Stroke::new(1.0, Color32::from_white_alpha(44)))
                .corner_radius(16.0)
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    // Frame margins are part of the visible sheet size.
                    let content_size = (panel_size - vec2(26.0, 26.0)).max(vec2(1.0, 1.0));
                    ui.set_min_size(content_size);
                    ui.set_max_size(content_size);
                    ui.set_width(content_size.x);

                    ui.spacing_mut().item_spacing = vec2(5.0, 4.0);
                    ui.horizontal(|ui| {
                        ui.heading(title);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let done = ui.add_sized(vec2(76.0, 48.0), Button::new("Done"));
                            if super::tap::clicked(ui, &done) {
                                close_requested = true;
                            }
                        });
                    });
                    ui.separator();

                    if scroll_body {
                        let scroll_height = (content_size.y - 64.0).max(1.0);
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

    if dismiss_on_outside
        && !popup_open
        && ctx.input(|input| {
            input.pointer.primary_clicked()
                && input
                    .pointer
                    .interact_pos()
                    .is_some_and(|p| safe_rect.contains(p) && !panel.contains(p))
        })
    {
        close_requested = true;
    }
    if !popup_open && ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
        close_requested = true;
    }

    close_requested
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_sheet_stays_in_workspace_in_both_orientations() {
        for size in [vec2(312.0, 620.0), vec2(820.0, 224.0), vec2(768.0, 960.0)] {
            let safe = Rect::from_min_size(egui::pos2(10.0, 40.0), size);
            let panel = editor_sheet_rect(safe, "dzp-quick-brush");
            assert!(safe.contains_rect(panel));
            assert_eq!(panel.bottom(), safe.bottom() - 8.0);
            assert!(panel.height() <= 210.0);
        }
    }

    #[test]
    fn tool_sheets_leave_art_visible_on_tall_phones() {
        let safe = Rect::from_min_size(egui::pos2(10.0, 40.0), vec2(360.0, 600.0));
        for id in ["dzp-brush-studio", "dzp-color-sheet", "dzp-layers-sheet"] {
            let panel = editor_sheet_rect(safe, id);
            assert!(safe.contains_rect(panel));
            assert_eq!(panel.bottom(), safe.bottom() - 8.0);
            assert!(panel.top() - safe.top() >= 90.0);
            assert!(panel.width() < safe.width() - 20.0);
            if id == "dzp-layers-sheet" {
                assert_eq!(panel.right(), safe.right() - 8.0);
            } else {
                assert_eq!(panel.left(), safe.left() + 8.0);
            }
        }
    }

    #[test]
    fn outside_tap_dismisses_tool_sheet_but_not_an_inside_tap() {
        fn tap(position: egui::Pos2) -> bool {
            let ctx = egui::Context::default();
            let safe = Rect::from_min_size(egui::Pos2::ZERO, vec2(360.0, 600.0));
            let mut closed = false;
            for pressed in [None, Some(true), Some(false)] {
                let events = pressed.map_or_else(Vec::new, |pressed| {
                    vec![
                        egui::Event::PointerMoved(position),
                        egui::Event::PointerButton {
                            pos: position,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ]
                });
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(safe),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        closed |= show_editor_sheet(
                            ui.ctx(),
                            safe,
                            "dzp-quick-brush",
                            "Size",
                            true,
                            |ui| {
                                ui.label("Opacity");
                            },
                        );
                    },
                );
                output.textures_delta.clear();
            }
            closed
        }
        assert!(tap(egui::pos2(180.0, 90.0)));
        assert!(!tap(egui::pos2(180.0, 500.0)));
    }

    #[test]
    fn panel_position_is_clamped_inside_offset_workspace() {
        let safe = Rect::from_min_size(egui::pos2(12.0, 64.0), vec2(320.0, 200.0));
        assert_eq!(
            clamp_position(egui::pos2(400.0, 900.0), vec2(220.0, 120.0), safe),
            egui::pos2(112.0, 144.0)
        );
        assert_eq!(
            clamp_position(egui::pos2(-10.0, -20.0), vec2(400.0, 300.0), safe),
            safe.min
        );
    }
}

#[cfg(test)]
mod studio_tests {
    use super::*;
    fn button(pos: egui::Pos2, pressed: bool) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: Default::default(),
            },
        ]
    }
    #[test]
    fn studio_remains_interactive_after_drag_on_dimmed_canvas() {
        let ctx = egui::Context::default();
        let safe = Rect::from_min_size(egui::pos2(0., 50.), vec2(508., 940.));
        let frame = |events| {
            let mut closed = false;
            let mut chosen = false;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(508., 1100.))),
                    events,
                    focused: true,
                    ..Default::default()
                },
                |ui| {
                    closed |= show_editor_sheet(
                        ui.ctx(),
                        safe,
                        "dzp-brush-studio",
                        "Brush Studio",
                        false,
                        |ui| {
                            let brush = ui.button("Crowquill");
                            chosen |= crate::ui::tap::clicked(ui, &brush);
                        },
                    );
                },
            );
            output.textures_delta.clear();
            (closed, chosen, output)
        };
        for _ in 0..3 {
            frame(vec![]);
        }
        let (_, _, out) = frame(vec![]);
        let center = |label: &str| {
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap()
        };
        let outside = egui::pos2(110., 95.);
        frame(button(outside, true));
        let end = outside + vec2(38., 25.);
        frame(vec![egui::Event::PointerMoved(end)]);
        assert!(!frame(button(end, false)).0);
        frame(vec![]);
        let brush = center("Crowquill");
        frame(button(brush, true));
        assert!(frame(button(brush, false)).1, "brush tap was intercepted");
        let done = center("Done");
        frame(button(done, true));
        assert!(
            frame(button(done + vec2(8., 1.), false)).0,
            "Done was intercepted"
        );
    }
}
