use eframe::egui::{self, Color32, FontId, Pos2, Rect, Vec2};

#[derive(Clone, Copy)]
pub enum UiIcon {
    EyeOpen,
    EyeClosed,
    Layer,
    Play,
    Pause,
    Undo,
    Redo,
}

pub fn apply_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = Color32::from_rgb(39, 40, 47);
    visuals.panel_fill = Color32::from_rgb(43, 44, 51);
    visuals.extreme_bg_color = Color32::from_rgb(29, 30, 36);
    visuals.faint_bg_color = Color32::from_rgb(48, 49, 57);
    visuals.selection.bg_fill = Color32::from_rgb(73, 91, 147);
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, Color32::from_rgb(117, 143, 222));
    visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(43, 44, 51);
    visuals.widgets.noninteractive.fg_stroke =
        egui::Stroke::new(1.0_f32, Color32::from_rgb(202, 204, 213));
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(52, 53, 61);
    visuals.widgets.inactive.fg_stroke =
        egui::Stroke::new(1.0_f32, Color32::from_rgb(198, 200, 209));
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, Color32::from_rgb(64, 65, 74));
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(65, 68, 80);
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.hovered.bg_stroke =
        egui::Stroke::new(1.0_f32, Color32::from_rgb(101, 117, 164));
    visuals.widgets.active.bg_fill = Color32::from_rgb(76, 96, 153);
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.open.bg_fill = Color32::from_rgb(54, 57, 68);

    let mut style = (*ctx.style()).clone();
    style.visuals = visuals;
    style.spacing.item_spacing = Vec2::new(6.0, 5.0);
    style.spacing.button_padding = Vec2::new(8.0, 4.0);
    style.spacing.interact_size = Vec2::new(22.0, 22.0);
    style.text_styles.insert(
        egui::TextStyle::Body,
        FontId::new(13.0, egui::FontFamily::Proportional),
    );
    ctx.set_style(style);
}

pub fn tool_button(
    ui: &mut egui::Ui,
    left_selected: bool,
    right_selected: bool,
    label: &str,
    shortcut: &str,
    extra_hint: Option<&str>,
) -> Option<egui::PointerButton> {
    let response = ui.add_sized(
        Vec2::new(50.0, 34.0),
        egui::Button::new("").fill(Color32::from_rgb(44, 46, 54)),
    );
    let left_half = Rect::from_min_max(
        response.rect.min,
        Pos2::new(response.rect.center().x, response.rect.bottom()),
    );
    let right_half = Rect::from_min_max(
        Pos2::new(response.rect.center().x, response.rect.top()),
        response.rect.max,
    );
    if left_selected {
        ui.painter()
            .rect_filled(left_half, 0.0, Color32::from_rgb(75, 91, 135));
    }
    if right_selected {
        ui.painter()
            .rect_filled(right_half, 0.0, Color32::from_rgb(75, 91, 135));
    }
    let color = if left_selected || right_selected {
        Color32::from_rgb(181, 197, 255)
    } else {
        Color32::from_rgb(203, 205, 214)
    };
    paint_tool_icon(ui.painter(), response.rect, label, color);
    let border = if response.hovered() {
        Color32::from_rgb(181, 197, 255)
    } else {
        Color32::from_rgb(84, 86, 96)
    };
    ui.painter().rect_stroke(
        response.rect,
        4.0,
        egui::Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );
    let clicked_button = if response.clicked_by(egui::PointerButton::Primary) {
        Some(egui::PointerButton::Primary)
    } else if response.clicked_by(egui::PointerButton::Secondary) {
        Some(egui::PointerButton::Secondary)
    } else {
        None
    };
    let tooltip = match (shortcut.is_empty(), extra_hint) {
        (true, Some(hint)) => format!("{label} · {hint}"),
        (false, Some(hint)) => format!("{label} · {shortcut} · {hint}"),
        (true, None) => label.to_owned(),
        (false, None) => format!("{label} · {shortcut}"),
    };
    response.on_hover_text(tooltip);
    clicked_button
}

pub fn icon_button(
    ui: &mut egui::Ui,
    selected: bool,
    icon: UiIcon,
    tooltip: &str,
    size: Vec2,
) -> bool {
    let response = ui.add_sized(size, egui::Button::new("").selected(selected));
    let color = if selected {
        Color32::from_rgb(181, 197, 255)
    } else {
        Color32::from_rgb(203, 205, 214)
    };
    let icon_rect = Rect::from_center_size(response.rect.center(), Vec2::splat(16.0));
    paint_ui_icon(ui.painter(), icon_rect, icon, color);
    response.on_hover_text(tooltip).clicked()
}

pub fn layer_button(ui: &mut egui::Ui, selected: bool, name: &str, size: Vec2) -> bool {
    let response = ui.add_sized(size, egui::Button::new("").selected(selected));
    let color = if selected {
        Color32::WHITE
    } else {
        Color32::from_rgb(203, 205, 214)
    };
    let icon_rect = Rect::from_center_size(
        Pos2::new(response.rect.left() + 13.0, response.rect.center().y),
        Vec2::splat(16.0),
    );
    paint_ui_icon(ui.painter(), icon_rect, UiIcon::Layer, color);
    ui.painter().text(
        Pos2::new(response.rect.left() + 26.0, response.rect.center().y),
        egui::Align2::LEFT_CENTER,
        name,
        FontId::proportional(12.0),
        color,
    );
    response.on_hover_text(name).clicked()
}

fn paint_ui_icon(painter: &egui::Painter, rect: Rect, icon: UiIcon, color: Color32) {
    let center = rect.center();
    let stroke = egui::Stroke::new(1.6_f32, color);
    match icon {
        UiIcon::EyeOpen | UiIcon::EyeClosed => {
            let eye = vec![
                Pos2::new(rect.left() + 1.0, center.y),
                Pos2::new(center.x - 3.0, rect.top() + 3.0),
                Pos2::new(center.x, rect.top() + 2.0),
                Pos2::new(center.x + 3.0, rect.top() + 3.0),
                Pos2::new(rect.right() - 1.0, center.y),
                Pos2::new(center.x + 3.0, rect.bottom() - 3.0),
                Pos2::new(center.x, rect.bottom() - 2.0),
                Pos2::new(center.x - 3.0, rect.bottom() - 3.0),
                Pos2::new(rect.left() + 1.0, center.y),
            ];
            painter.add(egui::Shape::line(eye, stroke));
            if matches!(icon, UiIcon::EyeOpen) {
                painter.circle_filled(center, 2.0, color);
            } else {
                painter.line_segment(
                    [
                        Pos2::new(rect.left() + 3.0, rect.bottom() - 3.0),
                        Pos2::new(rect.right() - 3.0, rect.top() + 3.0),
                    ],
                    stroke,
                );
            }
        }
        UiIcon::Layer => {
            for offset in [0.0, 3.0, 6.0] {
                painter.rect_stroke(
                    Rect::from_min_size(
                        Pos2::new(rect.left() + offset, rect.top() + offset),
                        Vec2::splat(10.0),
                    ),
                    1.0,
                    stroke,
                    egui::StrokeKind::Inside,
                );
            }
        }
        UiIcon::Play => {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(rect.left() + 4.0, rect.top() + 2.0),
                    Pos2::new(rect.right() - 2.0, center.y),
                    Pos2::new(rect.left() + 4.0, rect.bottom() - 2.0),
                ],
                color,
                egui::Stroke::NONE,
            ));
        }
        UiIcon::Pause => {
            painter.rect_filled(
                Rect::from_min_max(
                    Pos2::new(rect.left() + 3.0, rect.top() + 2.0),
                    Pos2::new(center.x - 1.0, rect.bottom() - 2.0),
                ),
                1.0,
                color,
            );
            painter.rect_filled(
                Rect::from_min_max(
                    Pos2::new(center.x + 1.0, rect.top() + 2.0),
                    Pos2::new(rect.right() - 3.0, rect.bottom() - 2.0),
                ),
                1.0,
                color,
            );
        }
        UiIcon::Undo => {
            let arrow = Pos2::new(rect.left() + 4.0, center.y - 2.0);
            painter.line_segment(
                [
                    Pos2::new(rect.right() - 1.0, center.y + 5.0),
                    Pos2::new(center.x + 2.0, center.y + 5.0),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x + 2.0, center.y + 5.0),
                    Pos2::new(center.x + 2.0, arrow.y),
                ],
                stroke,
            );
            painter.line_segment([arrow, Pos2::new(rect.left() + 8.0, arrow.y)], stroke);
            painter.line_segment([arrow, Pos2::new(rect.left() + 8.0, arrow.y - 4.0)], stroke);
            painter.line_segment([arrow, Pos2::new(rect.left() + 8.0, arrow.y + 4.0)], stroke);
        }
        UiIcon::Redo => {
            let arrow = Pos2::new(rect.right() - 4.0, center.y - 2.0);
            painter.line_segment(
                [
                    Pos2::new(rect.left() + 1.0, center.y + 5.0),
                    Pos2::new(center.x - 2.0, center.y + 5.0),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x - 2.0, center.y + 5.0),
                    Pos2::new(center.x - 2.0, arrow.y),
                ],
                stroke,
            );
            painter.line_segment([arrow, Pos2::new(rect.right() - 8.0, arrow.y)], stroke);
            painter.line_segment(
                [arrow, Pos2::new(rect.right() - 8.0, arrow.y - 4.0)],
                stroke,
            );
            painter.line_segment(
                [arrow, Pos2::new(rect.right() - 8.0, arrow.y + 4.0)],
                stroke,
            );
        }
    }
}

fn paint_tool_icon(painter: &egui::Painter, button: Rect, label: &str, color: Color32) {
    let center = button.center();
    let icon = Rect::from_center_size(center, Vec2::splat(17.0));
    let stroke = egui::Stroke::new(1.8_f32, color);
    let line = |a: Pos2, b: Pos2| painter.line_segment([a, b], stroke);

    match label {
        "Selección" => {
            painter.rect_stroke(icon, 0.0, stroke, egui::StrokeKind::Inside);
            for point in [
                icon.left_top(),
                icon.right_top(),
                icon.left_bottom(),
                icon.right_bottom(),
            ] {
                painter.circle_filled(point, 1.7, color);
            }
        }
        "Lápiz" => {
            line(icon.left_bottom(), icon.right_top());
            line(
                Pos2::new(icon.left() + 2.0, icon.bottom() - 1.0),
                Pos2::new(icon.left() + 5.0, icon.bottom() - 2.0),
            );
            painter.circle_filled(icon.right_top(), 1.5, color);
        }
        "Borrador" => {
            let points = vec![
                Pos2::new(icon.left() + 1.0, center.y),
                Pos2::new(center.x, icon.top() + 1.0),
                Pos2::new(icon.right() - 1.0, icon.top() + 6.0),
                Pos2::new(center.x + 1.0, icon.bottom() - 1.0),
            ];
            painter.add(egui::Shape::convex_polygon(
                points,
                Color32::TRANSPARENT,
                stroke,
            ));
            line(
                Pos2::new(icon.left() + 5.0, center.y + 4.0),
                Pos2::new(icon.center().x + 5.0, icon.bottom() - 3.0),
            );
        }
        "Relleno" => {
            line(
                Pos2::new(icon.left() + 2.0, icon.top() + 5.0),
                Pos2::new(icon.right() - 2.0, icon.top() + 5.0),
            );
            line(
                Pos2::new(icon.left() + 2.0, icon.top() + 5.0),
                Pos2::new(icon.left() + 4.0, icon.bottom() - 2.0),
            );
            line(
                Pos2::new(icon.right() - 2.0, icon.top() + 5.0),
                Pos2::new(icon.right() - 4.0, icon.bottom() - 2.0),
            );
            line(
                Pos2::new(icon.left() + 4.0, icon.bottom() - 2.0),
                Pos2::new(icon.right() - 4.0, icon.bottom() - 2.0),
            );
            line(
                Pos2::new(center.x - 3.0, icon.top() + 4.0),
                Pos2::new(center.x - 3.0, icon.top() - 1.0),
            );
            line(
                Pos2::new(center.x - 3.0, icon.top() - 1.0),
                Pos2::new(center.x + 2.0, icon.top() - 1.0),
            );
        }
        "Cuentagotas" => {
            painter.circle_stroke(Pos2::new(center.x - 2.0, center.y - 2.0), 4.5, stroke);
            line(
                Pos2::new(center.x + 1.0, center.y + 1.0),
                icon.right_bottom(),
            );
            painter.circle_filled(icon.right_bottom(), 1.5, color);
        }
        "Línea" => {
            line(icon.left_bottom(), icon.right_top());
        }
        "Rectángulo" => {
            painter.rect_stroke(icon, 0.0, stroke, egui::StrokeKind::Inside);
        }
        "Rectángulo relleno" => {
            painter.rect_filled(icon.shrink(1.0), 1.0, color);
        }
        "Elipse" => {
            painter.circle_stroke(center, 8.0, stroke);
        }
        "Sello de tile" => {
            let cell = 7.0;
            for y in 0..2 {
                for x in 0..2 {
                    painter.rect_stroke(
                        Rect::from_min_size(
                            Pos2::new(icon.left() + x as f32 * cell, icon.top() + y as f32 * cell),
                            Vec2::splat(cell - 1.0),
                        ),
                        0.0,
                        stroke,
                        egui::StrokeKind::Inside,
                    );
                }
            }
        }
        _ => {}
    }
}

pub fn color_palette(ui: &mut egui::Ui, active: &mut Color32) -> bool {
    let palette = [
        Color32::from_rgb(28, 29, 38),
        Color32::from_rgb(245, 245, 240),
        Color32::from_rgb(240, 92, 82),
        Color32::from_rgb(255, 174, 66),
        Color32::from_rgb(246, 221, 100),
        Color32::from_rgb(107, 197, 119),
        Color32::from_rgb(82, 174, 208),
        Color32::from_rgb(110, 125, 221),
        Color32::from_rgb(180, 119, 205),
        Color32::from_rgb(220, 130, 163),
    ];
    let mut changed = false;
    for row in palette.chunks(5) {
        ui.horizontal(|ui| {
            for color in row {
                if ui
                    .add(
                        egui::Button::new(" ")
                            .fill(*color)
                            .min_size(Vec2::splat(22.0)),
                    )
                    .clicked()
                {
                    *active = *color;
                    changed = true;
                }
            }
        });
    }
    changed
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum ColorSpace {
    #[default]
    Rgba,
    Hsv,
    Linear,
    Oklch,
}

impl ColorSpace {
    fn label(self) -> &'static str {
        match self {
            Self::Rgba => "RGBA",
            Self::Hsv => "HSV",
            Self::Linear => "Lineal",
            Self::Oklch => "OKLCH",
        }
    }
}

#[derive(Clone, Default)]
struct ColorPickerState {
    space: ColorSpace,
    hex: String,
    hex_dirty: bool,
    square_hue: f32,
    rgb: [u8; 3],
}

fn color_rgb(color: Color32) -> [u8; 3] {
    let [red, green, blue, _] = color.to_srgba_unmultiplied();
    [red, green, blue]
}

fn color_matches_rgb(color: Color32, rgb: [u8; 3]) -> bool {
    let expected = Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], color.a());
    color.to_array()[..3] == expected.to_array()[..3]
}

fn sync_picker_rgb(state: &mut ColorPickerState, color: Color32) {
    if color.a() > 0 && !color_matches_rgb(color, state.rgb) {
        state.rgb = color_rgb(color);
    }
}

fn color_with_alpha(rgb: [u8; 3], alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], alpha)
}

fn apply_picker_rgb(state: &mut ColorPickerState, color: &mut Color32, rgb: [u8; 3]) {
    state.rgb = rgb;
    *color = color_with_alpha(rgb, 255);
}

fn apply_picker_alpha(state: &ColorPickerState, color: &mut Color32, alpha: u8) {
    *color = color_with_alpha(state.rgb, alpha);
}

pub fn color_picker(
    ui: &mut egui::Ui,
    id_source: impl std::hash::Hash,
    color: &mut Color32,
) -> bool {
    let ctx = ui.ctx().clone();
    let picker_id = ui.make_persistent_id(id_source);
    let state_id = picker_id.with("state");
    let open_id = picker_id.with("open");
    let mut state = ctx
        .data(|data| data.get_temp::<ColorPickerState>(state_id))
        .unwrap_or_default();
    let mut open = ctx
        .data(|data| data.get_temp::<bool>(open_id))
        .unwrap_or(false);
    let response = ui.add_sized(Vec2::new(30.0, 22.0), egui::Button::new("").fill(*color));
    if response.clicked() {
        open = !open;
        if open {
            sync_picker_rgb(&mut state, *color);
            state.hex = color_to_hex_with_rgb(state.rgb, color.a());
            state.hex_dirty = false;
            state.square_hue = rgb_to_hsv(state.rgb.map(|channel| channel as f32 / 255.0))[0];
        }
    }

    let mut changed = false;
    if open {
        egui::Window::new("Color Picker")
            .id(picker_id.with("window"))
            .default_pos(response.rect.left_bottom() + Vec2::new(0.0, 4.0))
            .default_size(Vec2::new(360.0, 460.0))
            .min_size(Vec2::new(300.0, 360.0))
            .movable(true)
            .collapsible(false)
            .resizable(true)
            .open(&mut open)
            .show(&ctx, |ui| {
                ui.set_min_width(280.0);
                changed = color_picker_contents(ui, picker_id, color, &mut state);
            });
    }

    ctx.data_mut(|data| {
        data.insert_temp(state_id, state);
        data.insert_temp(open_id, open);
    });
    response.on_hover_text(format!("Color {} · clic para editar", color_to_hex(*color)));
    changed
}

pub fn color_picker_panel(
    ui: &mut egui::Ui,
    id_source: impl std::hash::Hash,
    color: &mut Color32,
) -> bool {
    let ctx = ui.ctx().clone();
    let picker_id = ui.make_persistent_id(id_source);
    let state_id = picker_id.with("state");
    let mut state = ctx
        .data(|data| data.get_temp::<ColorPickerState>(state_id))
        .unwrap_or_default();

    ui.heading("Color Picker");
    let changed = color_picker_contents(ui, picker_id, color, &mut state);
    ctx.data_mut(|data| data.insert_temp(state_id, state));
    changed
}

fn color_picker_contents(
    ui: &mut egui::Ui,
    picker_id: egui::Id,
    color: &mut Color32,
    state: &mut ColorPickerState,
) -> bool {
    sync_picker_rgb(state, *color);
    let mut working_color = color_with_alpha(state.rgb, 255);
    let mut changed = false;
    let mut color_value_changed = false;
    ui.horizontal(|ui| {
        ui.label("Vista previa");
        ui.add_sized(Vec2::new(38.0, 24.0), egui::Button::new("").fill(*color));
        ui.label("Espacio");
        egui::ComboBox::from_id_salt(picker_id.with("space"))
            .width(72.0)
            .selected_text(state.space.label())
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut state.space, ColorSpace::Rgba, "RGBA");
                ui.selectable_value(&mut state.space, ColorSpace::Hsv, "HSV");
                ui.selectable_value(&mut state.space, ColorSpace::Linear, "Lineal");
                ui.selectable_value(&mut state.space, ColorSpace::Oklch, "OKLCH");
            });
    });
    ui.separator();

    let [hue, saturation, _] = rgb_to_hsv(state.rgb.map(|channel| channel as f32 / 255.0));
    if saturation > 0.001 {
        state.square_hue = hue;
    }
    let hue_bar_width = 28.0;
    let hue_bar_gap = 4.0;
    let color_area_width = (ui.available_width() - hue_bar_width - hue_bar_gap).clamp(140.0, 288.0);
    let color_area_size = Vec2::new(color_area_width, color_area_width * (222.0 / 288.0));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = hue_bar_gap;
        changed |= edit_color_square(
            ui,
            picker_id.with("color-square"),
            &mut working_color,
            state.square_hue,
            color_area_size,
        );
        let [red, green, blue, _] = working_color.to_srgba_unmultiplied();
        let [_, saturation, value] = rgb_to_hsv([
            red as f32 / 255.0,
            green as f32 / 255.0,
            blue as f32 / 255.0,
        ]);
        if edit_hue_bar(
            ui,
            picker_id.with("hue-bar"),
            &mut state.square_hue,
            color_area_size.y,
        ) {
            let [red, green, blue] = hsv_to_rgb([state.square_hue, saturation, value]);
            working_color = rgb_f32_to_color([red, green, blue, 1.0]);
            changed = true;
            color_value_changed = true;
        }
    });
    color_value_changed |= changed;

    match state.space {
        ColorSpace::Rgba => {
            let edited = edit_rgba(ui, &mut working_color);
            changed |= edited;
            color_value_changed |= edited;
        }
        ColorSpace::Hsv => {
            let edited = edit_hsv(ui, &mut working_color);
            changed |= edited;
            color_value_changed |= edited;
        }
        ColorSpace::Linear => {
            let edited = edit_linear(ui, &mut working_color);
            changed |= edited;
            color_value_changed |= edited;
        }
        ColorSpace::Oklch => {
            let edited = edit_oklch(ui, &mut working_color);
            changed |= edited;
            color_value_changed |= edited;
        }
    }

    if color_value_changed {
        apply_picker_rgb(state, color, color_rgb(working_color));
    }
    let alpha = color.a();
    let mut opacity = alpha as f32 / 255.0;
    if edit_component_slider(ui, "A", &mut opacity, 0.0..=1.0, 0.01, 2, |value| {
        color_with_alpha(state.rgb, (value * 255.0).round() as u8)
    }) {
        apply_picker_alpha(state, color, (opacity * 255.0).round() as u8);
        changed = true;
    }

    ui.separator();
    ui.horizontal(|ui| {
        ui.label("HEX");
        let response = ui.add(
            egui::TextEdit::singleline(&mut state.hex)
                .id(picker_id.with("hex-field"))
                .desired_width(125.0)
                .hint_text("RRGGBB o RRGGBBAA"),
        );
        if response.changed() {
            state.hex_dirty = true;
            if let Some([red, green, blue, alpha]) = parse_hex_channels(&state.hex) {
                apply_picker_rgb(state, color, [red, green, blue]);
                apply_picker_alpha(state, color, alpha);
                changed = true;
            }
        }
        if response.lost_focus() {
            state.hex_dirty = false;
            state.hex = color_to_hex_with_rgb(state.rgb, color.a());
        } else if !response.has_focus() && !state.hex_dirty {
            state.hex = color_to_hex_with_rgb(state.rgb, color.a());
        }
    });
    changed
}

fn edit_color_square(
    ui: &mut egui::Ui,
    id: egui::Id,
    color: &mut Color32,
    hue: f32,
    size: Vec2,
) -> bool {
    const CELLS: usize = 64;
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let mut mesh = egui::Mesh::default();
    for y in 0..=CELLS {
        for x in 0..=CELLS {
            let saturation = x as f32 / CELLS as f32;
            let value = 1.0 - y as f32 / CELLS as f32;
            let [red, green, blue] = hsv_to_rgb([hue, saturation, value]);
            mesh.colored_vertex(
                Pos2::new(
                    rect.left() + rect.width() * x as f32 / CELLS as f32,
                    rect.top() + rect.height() * y as f32 / CELLS as f32,
                ),
                rgb_f32_to_color([red, green, blue, 1.0]),
            );
        }
    }
    for y in 0..CELLS {
        for x in 0..CELLS {
            let top_left = (y * (CELLS + 1) + x) as u32;
            let top_right = top_left + 1;
            let bottom_left = top_left + (CELLS + 1) as u32;
            let bottom_right = bottom_left + 1;
            mesh.add_triangle(top_left, top_right, bottom_left);
            mesh.add_triangle(top_right, bottom_right, bottom_left);
        }
    }
    let painter = ui.painter();
    painter.add(egui::Shape::mesh(mesh));

    let response = ui.interact(rect, id, egui::Sense::click_and_drag());
    let mut changed = false;
    if response.is_pointer_button_down_on() || response.clicked() || response.dragged() {
        if let Some(pointer) = response.interact_pointer_pos() {
            let saturation = ((pointer.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
            let value = (1.0 - (pointer.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
            let [red, green, blue] = hsv_to_rgb([hue, saturation, value]);
            *color = rgb_f32_to_color([red, green, blue, color.a() as f32 / 255.0]);
            changed = true;
        }
    }

    let [red, green, blue, _] = color.to_srgba_unmultiplied();
    let [_, saturation, value] = rgb_to_hsv([
        red as f32 / 255.0,
        green as f32 / 255.0,
        blue as f32 / 255.0,
    ]);
    let marker = Pos2::new(
        rect.left() + saturation * rect.width(),
        rect.bottom() - value * rect.height(),
    );
    painter.rect_stroke(
        rect,
        0.0,
        egui::Stroke::new(1.0_f32, Color32::from_gray(20)),
        egui::StrokeKind::Inside,
    );
    painter.circle_stroke(
        marker,
        5.0,
        egui::Stroke::new(2.0_f32, Color32::from_gray(20)),
    );
    painter.circle_stroke(marker, 4.0, egui::Stroke::new(1.5_f32, Color32::WHITE));
    response.on_hover_cursor(egui::CursorIcon::Crosshair);
    changed
}

fn edit_hue_bar(ui: &mut egui::Ui, id: egui::Id, hue: &mut f32, height: f32) -> bool {
    const SEGMENTS: usize = 64;
    const WIDTH: f32 = 28.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(WIDTH, height), egui::Sense::hover());
    let mut mesh = egui::Mesh::default();
    for y in 0..=SEGMENTS {
        let color = hue_bar_color(y as f32 / SEGMENTS as f32);
        let color = rgb_f32_to_color([color[0], color[1], color[2], 1.0]);
        let top = rect.top() + rect.height() * y as f32 / SEGMENTS as f32;
        mesh.colored_vertex(Pos2::new(rect.left(), top), color);
        mesh.colored_vertex(Pos2::new(rect.right(), top), color);
        if y < SEGMENTS {
            let top_left = (y * 2) as u32;
            let top_right = top_left + 1;
            let bottom_left = top_left + 2;
            let bottom_right = top_left + 3;
            mesh.add_triangle(top_left, top_right, bottom_left);
            mesh.add_triangle(top_right, bottom_right, bottom_left);
        }
    }
    let painter = ui.painter();
    painter.add(egui::Shape::mesh(mesh));

    let response = ui.interact(rect, id, egui::Sense::click_and_drag());
    let mut changed = false;
    if response.is_pointer_button_down_on() || response.clicked() || response.dragged() {
        if let Some(pointer) = response.interact_pointer_pos() {
            *hue = ((pointer.y - rect.top()) / rect.height()).clamp(0.0, 1.0) * 360.0;
            changed = true;
        }
    }

    let marker_y = rect.top() + hue.clamp(0.0, 360.0) / 360.0 * rect.height();
    painter.line_segment(
        [
            Pos2::new(rect.left(), marker_y),
            Pos2::new(rect.right(), marker_y),
        ],
        egui::Stroke::new(3.0_f32, Color32::from_gray(20)),
    );
    painter.line_segment(
        [
            Pos2::new(rect.left(), marker_y),
            Pos2::new(rect.right(), marker_y),
        ],
        egui::Stroke::new(1.0_f32, Color32::WHITE),
    );
    painter.rect_stroke(
        rect,
        0.0,
        egui::Stroke::new(1.0_f32, Color32::from_gray(20)),
        egui::StrokeKind::Inside,
    );
    response.on_hover_cursor(egui::CursorIcon::Crosshair);
    changed
}

fn hue_bar_color(position: f32) -> [f32; 3] {
    hsv_to_rgb([position.clamp(0.0, 1.0) * 360.0, 1.0, 1.0])
}

fn edit_component_slider(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    speed: f64,
    decimals: usize,
    color_at: impl Fn(f32) -> Color32,
) -> bool {
    let min = *range.start();
    let max = *range.end();
    let mut changed = false;
    ui.horizontal(|ui| {
        let is_alpha = label == "A";
        let label_width = 24.0;
        ui.add_sized(Vec2::new(label_width, 18.0), egui::Label::new(label));
        let track_width = (ui.available_width() - 70.0).max(56.0);
        let (track, response) =
            ui.allocate_exact_size(Vec2::new(track_width, 18.0), egui::Sense::click_and_drag());
        if response.is_pointer_button_down_on() || response.clicked() || response.dragged() {
            if let Some(pointer) = response.interact_pointer_pos() {
                let fraction = ((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0);
                *value = min + fraction * (max - min);
                if decimals == 0 {
                    *value = value.round();
                }
                changed = true;
            }
        }

        let painter = ui.painter();
        if is_alpha {
            let checker_size = 6.0;
            let columns = (track.width() / checker_size).ceil() as usize;
            let rows = (track.height() / checker_size).ceil() as usize;
            for y in 0..rows {
                for x in 0..columns {
                    let cell = Rect::from_min_max(
                        Pos2::new(
                            track.left() + x as f32 * checker_size,
                            track.top() + y as f32 * checker_size,
                        ),
                        Pos2::new(
                            (track.left() + (x + 1) as f32 * checker_size).min(track.right()),
                            (track.top() + (y + 1) as f32 * checker_size).min(track.bottom()),
                        ),
                    );
                    let shade = if (x + y) % 2 == 0 { 125 } else { 190 };
                    painter.rect_filled(cell, 0.0, Color32::from_gray(shade));
                }
            }
        }
        const SEGMENTS: usize = 48;
        for segment in 0..SEGMENTS {
            let start = segment as f32 / SEGMENTS as f32;
            let end = (segment + 1) as f32 / SEGMENTS as f32;
            let segment_rect = Rect::from_min_max(
                Pos2::new(track.left() + track.width() * start, track.top()),
                Pos2::new(track.left() + track.width() * end, track.bottom()),
            );
            painter.rect_filled(segment_rect, 0.0, color_at(min + start * (max - min)));
        }
        painter.rect_stroke(
            track,
            3.0,
            egui::Stroke::new(1.0_f32, Color32::from_gray(90)),
            egui::StrokeKind::Inside,
        );
        let fraction = ((*value - min) / (max - min)).clamp(0.0, 1.0);
        let marker_x = track.left() + fraction * track.width();
        painter.line_segment(
            [
                Pos2::new(marker_x, track.top() - 1.0),
                Pos2::new(marker_x, track.bottom() + 1.0),
            ],
            egui::Stroke::new(2.0_f32, Color32::WHITE),
        );
        changed |= ui
            .add_sized(
                Vec2::new(60.0, 18.0),
                egui::DragValue::new(value)
                    .range(range)
                    .speed(speed)
                    .max_decimals(decimals),
            )
            .changed();
    });
    changed
}

fn edit_rgba(ui: &mut egui::Ui, color: &mut Color32) -> bool {
    let [red, green, blue, alpha] = color.to_srgba_unmultiplied();
    let mut channels = [red as f32, green as f32, blue as f32];
    let mut changed = false;
    let green = channels[1];
    let blue = channels[2];
    changed |= edit_component_slider(ui, "R", &mut channels[0], 0.0..=255.0, 1.0, 0, |value| {
        rgb_f32_to_color([value / 255.0, green / 255.0, blue / 255.0, 1.0])
    });
    let red = channels[0];
    let blue = channels[2];
    changed |= edit_component_slider(ui, "G", &mut channels[1], 0.0..=255.0, 1.0, 0, |value| {
        rgb_f32_to_color([red / 255.0, value / 255.0, blue / 255.0, 1.0])
    });
    let red = channels[0];
    let green = channels[1];
    changed |= edit_component_slider(ui, "B", &mut channels[2], 0.0..=255.0, 1.0, 0, |value| {
        rgb_f32_to_color([red / 255.0, green / 255.0, value / 255.0, 1.0])
    });
    if changed {
        *color = Color32::from_rgba_unmultiplied(
            channels[0].round() as u8,
            channels[1].round() as u8,
            channels[2].round() as u8,
            alpha,
        );
    }
    changed
}

fn edit_hsv(ui: &mut egui::Ui, color: &mut Color32) -> bool {
    let [red, green, blue, alpha] = color.to_srgba_unmultiplied();
    let [mut hue, mut saturation, mut value] = rgb_to_hsv([
        red as f32 / 255.0,
        green as f32 / 255.0,
        blue as f32 / 255.0,
    ]);
    let opacity = alpha as f32 / 255.0;
    let mut changed = false;
    changed |= edit_component_slider(ui, "H", &mut hue, 0.0..=360.0, 1.0, 0, |h| {
        let [r, g, b] = hsv_to_rgb([h, saturation, value]);
        rgb_f32_to_color([r, g, b, 1.0])
    });
    changed |= edit_component_slider(ui, "S", &mut saturation, 0.0..=1.0, 0.01, 2, |s| {
        let [r, g, b] = hsv_to_rgb([hue, s, value]);
        rgb_f32_to_color([r, g, b, 1.0])
    });
    changed |= edit_component_slider(ui, "V", &mut value, 0.0..=1.0, 0.01, 2, |v| {
        let [r, g, b] = hsv_to_rgb([hue, saturation, v]);
        rgb_f32_to_color([r, g, b, 1.0])
    });
    if changed {
        let [red, green, blue] = hsv_to_rgb([hue, saturation, value]);
        *color = rgb_f32_to_color([red, green, blue, opacity]);
    }
    changed
}

fn edit_linear(ui: &mut egui::Ui, color: &mut Color32) -> bool {
    let [red, green, blue, alpha] = color.to_srgba_unmultiplied();
    let mut channels = [
        srgb_to_linear(red as f32 / 255.0),
        srgb_to_linear(green as f32 / 255.0),
        srgb_to_linear(blue as f32 / 255.0),
    ];
    let opacity = alpha as f32 / 255.0;
    let mut changed = false;
    let green = channels[1];
    let blue = channels[2];
    changed |= edit_component_slider(ui, "R", &mut channels[0], 0.0..=1.0, 0.005, 3, |value| {
        rgb_f32_to_color([
            linear_to_srgb(value),
            linear_to_srgb(green),
            linear_to_srgb(blue),
            1.0,
        ])
    });
    let red = channels[0];
    let blue = channels[2];
    changed |= edit_component_slider(ui, "G", &mut channels[1], 0.0..=1.0, 0.005, 3, |value| {
        rgb_f32_to_color([
            linear_to_srgb(red),
            linear_to_srgb(value),
            linear_to_srgb(blue),
            1.0,
        ])
    });
    let red = channels[0];
    let green = channels[1];
    changed |= edit_component_slider(ui, "B", &mut channels[2], 0.0..=1.0, 0.005, 3, |value| {
        rgb_f32_to_color([
            linear_to_srgb(red),
            linear_to_srgb(green),
            linear_to_srgb(value),
            1.0,
        ])
    });
    if changed {
        *color = rgb_f32_to_color([
            linear_to_srgb(channels[0]),
            linear_to_srgb(channels[1]),
            linear_to_srgb(channels[2]),
            opacity,
        ]);
    }
    changed
}

fn edit_oklch(ui: &mut egui::Ui, color: &mut Color32) -> bool {
    let [red, green, blue, alpha] = color.to_srgba_unmultiplied();
    let [mut lightness, mut chroma, mut hue] = rgb_to_oklch([
        srgb_to_linear(red as f32 / 255.0),
        srgb_to_linear(green as f32 / 255.0),
        srgb_to_linear(blue as f32 / 255.0),
    ]);
    let opacity = alpha as f32 / 255.0;
    let mut changed = false;
    changed |= edit_component_slider(ui, "L", &mut lightness, 0.0..=1.0, 0.005, 3, |value| {
        color_from_oklch([value, chroma, hue], 1.0)
    });
    changed |= edit_component_slider(ui, "C", &mut chroma, 0.0..=0.4, 0.002, 3, |value| {
        color_from_oklch([lightness, value, hue], 1.0)
    });
    changed |= edit_component_slider(ui, "H°", &mut hue, 0.0..=360.0, 1.0, 0, |value| {
        color_from_oklch([lightness, chroma, value], 1.0)
    });
    if changed {
        *color = color_from_oklch([lightness, chroma, hue], opacity);
    }
    changed
}

fn color_from_oklch([lightness, chroma, hue]: [f32; 3], opacity: f32) -> Color32 {
    let [red, green, blue] = oklch_to_linear([lightness, chroma, hue]);
    rgb_f32_to_color([
        linear_to_srgb(red),
        linear_to_srgb(green),
        linear_to_srgb(blue),
        opacity,
    ])
}

fn color_to_hex(color: Color32) -> String {
    let [red, green, blue, alpha] = color.to_srgba_unmultiplied();
    color_to_hex_with_rgb([red, green, blue], alpha)
}

fn color_to_hex_with_rgb([red, green, blue]: [u8; 3], alpha: u8) -> String {
    format!("{:02X}{:02X}{:02X}{:02X}", red, green, blue, alpha)
}

fn parse_hex_channels(input: &str) -> Option<[u8; 4]> {
    let trimmed = input.trim();
    let digits = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if (digits.len() != 6 && digits.len() != 8)
        || !digits.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return None;
    }
    let red = u8::from_str_radix(&digits[0..2], 16).ok()?;
    let green = u8::from_str_radix(&digits[2..4], 16).ok()?;
    let blue = u8::from_str_radix(&digits[4..6], 16).ok()?;
    let alpha = if digits.len() == 8 {
        u8::from_str_radix(&digits[6..8], 16).ok()?
    } else {
        255
    };
    Some([red, green, blue, alpha])
}

fn rgb_to_hsv([red, green, blue]: [f32; 3]) -> [f32; 3] {
    let maximum = red.max(green).max(blue);
    let minimum = red.min(green).min(blue);
    let delta = maximum - minimum;
    let hue = if delta == 0.0 {
        0.0
    } else if maximum == red {
        60.0 * (((green - blue) / delta).rem_euclid(6.0))
    } else if maximum == green {
        60.0 * ((blue - red) / delta + 2.0)
    } else {
        60.0 * ((red - green) / delta + 4.0)
    };
    let saturation = if maximum == 0.0 { 0.0 } else { delta / maximum };
    [hue, saturation, maximum]
}

fn hsv_to_rgb([hue, saturation, value]: [f32; 3]) -> [f32; 3] {
    let chroma = value * saturation;
    let secondary = chroma * (1.0 - ((hue / 60.0).rem_euclid(2.0) - 1.0).abs());
    let match_value = value - chroma;
    let (red, green, blue) = match hue.rem_euclid(360.0) as u16 / 60 {
        0 => (chroma, secondary, 0.0),
        1 => (secondary, chroma, 0.0),
        2 => (0.0, chroma, secondary),
        3 => (0.0, secondary, chroma),
        4 => (secondary, 0.0, chroma),
        _ => (chroma, 0.0, secondary),
    };
    [red + match_value, green + match_value, blue + match_value]
}

fn srgb_to_linear(channel: f32) -> f32 {
    if channel <= 0.04045 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(channel: f32) -> f32 {
    let channel = channel.clamp(0.0, 1.0);
    if channel <= 0.0031308 {
        channel * 12.92
    } else {
        1.055 * channel.powf(1.0 / 2.4) - 0.055
    }
}

#[allow(clippy::excessive_precision)]
fn rgb_to_oklch([red, green, blue]: [f32; 3]) -> [f32; 3] {
    let l = 0.4122214708 * red + 0.5363325363 * green + 0.0514459929 * blue;
    let m = 0.2119034982 * red + 0.6806995451 * green + 0.1073969566 * blue;
    let s = 0.0883024619 * red + 0.2817188376 * green + 0.6299787005 * blue;
    let l = l.cbrt();
    let m = m.cbrt();
    let s = s.cbrt();
    let lightness = 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s;
    let a = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s;
    let b = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s;
    let chroma = a.hypot(b);
    let hue = b.atan2(a).to_degrees().rem_euclid(360.0);
    [lightness, chroma, hue]
}

#[allow(clippy::excessive_precision)]
fn oklch_to_linear([lightness, chroma, hue]: [f32; 3]) -> [f32; 3] {
    let a = chroma * hue.to_radians().cos();
    let b = chroma * hue.to_radians().sin();
    let l = (lightness + 0.3963377774 * a + 0.2158037573 * b).powi(3);
    let m = (lightness - 0.1055613458 * a - 0.0638541728 * b).powi(3);
    let s = (lightness - 0.0894841775 * a - 1.2914855480 * b).powi(3);
    [
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
    ]
}

fn rgb_f32_to_color([red, green, blue, alpha]: [f32; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(
        (red.clamp(0.0, 1.0) * 255.0).round() as u8,
        (green.clamp(0.0, 1.0) * 255.0).round() as u8,
        (blue.clamp(0.0, 1.0) * 255.0).round() as u8,
        (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

pub fn panel_heading(ui: &mut egui::Ui, title: &str) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("▌").color(Color32::from_rgb(124, 151, 231)));
        ui.label(
            egui::RichText::new(title)
                .strong()
                .color(Color32::from_rgb(225, 227, 234)),
        );
    });
    ui.add_space(3.0);
}

#[cfg(test)]
mod color_picker_tests {
    use super::*;

    #[test]
    fn parses_hex_rgb_and_rgba() {
        assert_eq!(parse_hex_channels("#1a2B3c"), Some([26, 43, 60, 255]));
        assert_eq!(parse_hex_channels("1A2B3C80"), Some([26, 43, 60, 128]));
        assert_eq!(parse_hex_channels("#12"), None);
        assert_eq!(parse_hex_channels("#GG2233"), None);
    }

    #[test]
    fn hsv_and_oklch_conversions_round_trip_rgb() {
        let rgb = [0.2, 0.5, 0.8];
        let hsv_round_trip = hsv_to_rgb(rgb_to_hsv(rgb));
        let oklch_round_trip =
            oklch_to_linear(rgb_to_oklch(rgb.map(srgb_to_linear))).map(linear_to_srgb);
        for index in 0..3 {
            assert!((hsv_round_trip[index] - rgb[index]).abs() < 0.0001);
            assert!((oklch_round_trip[index] - rgb[index]).abs() < 0.0001);
        }
    }

    #[test]
    fn hue_bar_runs_through_the_full_spectrum() {
        let expected = [
            (0.0, [1.0, 0.0, 0.0]),
            (1.0 / 6.0, [1.0, 1.0, 0.0]),
            (1.0 / 3.0, [0.0, 1.0, 0.0]),
            (0.5, [0.0, 1.0, 1.0]),
            (2.0 / 3.0, [0.0, 0.0, 1.0]),
            (5.0 / 6.0, [1.0, 0.0, 1.0]),
            (1.0, [1.0, 0.0, 0.0]),
        ];
        for (position, expected_rgb) in expected {
            let actual = hue_bar_color(position);
            for channel in 0..3 {
                assert!((actual[channel] - expected_rgb[channel]).abs() < 0.0001);
            }
        }
    }

    #[test]
    fn changing_alpha_does_not_change_rgb_channels() {
        let original = Color32::from_rgba_unmultiplied(220, 120, 60, 255);
        let rgb = color_rgb(original);
        let partially_transparent = color_with_alpha(rgb, 100);
        let transparent = color_with_alpha(rgb, 0);
        let restored = color_with_alpha(rgb, 200);

        assert!(color_matches_rgb(partially_transparent, rgb));
        assert!(color_matches_rgb(transparent, rgb));
        assert!(color_matches_rgb(restored, rgb));
    }

    #[test]
    fn alpha_zero_preserves_cached_rgb_and_hex_value() {
        let rgb = [220, 120, 60];
        let mut state = ColorPickerState {
            rgb,
            ..Default::default()
        };
        let mut color = color_with_alpha(rgb, 255);

        apply_picker_alpha(&state, &mut color, 0);
        sync_picker_rgb(&mut state, color);

        assert_eq!(color.a(), 0);
        assert_eq!(state.rgb, rgb);
        assert_eq!(color_to_hex_with_rgb(state.rgb, color.a()), "DC783C00");
        assert_eq!(parse_hex_channels("#DC783C00"), Some([220, 120, 60, 0]));
    }

    #[test]
    fn changing_rgb_restores_alpha_to_opaque() {
        let mut state = ColorPickerState {
            rgb: [220, 120, 60],
            ..Default::default()
        };
        let mut color = color_with_alpha(state.rgb, 0);
        let new_rgb = [30, 140, 230];

        apply_picker_rgb(&mut state, &mut color, new_rgb);

        assert_eq!(state.rgb, new_rgb);
        assert_eq!(color.a(), 255);
        assert_eq!(color_rgb(color), new_rgb);
    }

    #[test]
    fn changing_hue_does_not_move_the_square_marker() {
        let color = Color32::from_rgba_unmultiplied(220, 120, 60, 128);
        let [red, green, blue, alpha] = color.to_srgba_unmultiplied();
        let [_, saturation, value] = rgb_to_hsv([
            red as f32 / 255.0,
            green as f32 / 255.0,
            blue as f32 / 255.0,
        ]);
        let [red, green, blue] = hsv_to_rgb([240.0, saturation, value]);
        let hue_changed = rgb_f32_to_color([red, green, blue, alpha as f32 / 255.0]);
        let [red, green, blue, _] = hue_changed.to_srgba_unmultiplied();
        let [_, changed_saturation, changed_value] = rgb_to_hsv([
            red as f32 / 255.0,
            green as f32 / 255.0,
            blue as f32 / 255.0,
        ]);

        assert!((changed_saturation - saturation).abs() < 0.0001);
        assert!((changed_value - value).abs() < 0.0001);
    }
}
