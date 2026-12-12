use super::*;

const ACTIVE_CURSOR_OUTLINE_WIDTH: f32 = 1.5;
const INACTIVE_CURSOR_OUTLINE_WIDTH: f32 = 3.0;

pub(super) fn visible_grid_line_indices(
    canvas_start: f32,
    clip_start: f32,
    clip_end: f32,
    scale: f32,
    canvas_size: usize,
    step: usize,
) -> std::iter::StepBy<std::ops::RangeInclusive<usize>> {
    if !scale.is_finite() || scale <= 0.0 || clip_start >= clip_end {
        return (1..=0).step_by(1);
    }

    let start = ((clip_start - canvas_start) / scale).ceil().max(0.0) as usize;
    let end = ((clip_end - canvas_start) / scale)
        .floor()
        .clamp(0.0, canvas_size as f32) as usize;
    let step = step.max(1);
    (start.div_ceil(step) * step..=end).step_by(step)
}

pub(super) fn selection_drag_active(
    tool: Option<Tool>,
    button: Option<egui::PointerButton>,
    primary_down: bool,
    secondary_down: bool,
) -> bool {
    tool == Some(Tool::Select)
        && match button {
            Some(egui::PointerButton::Primary) => primary_down,
            Some(egui::PointerButton::Secondary) => secondary_down,
            _ => false,
        }
}

pub(super) fn tool_cursor_colors(right_button_active: bool) -> (Color32, Color32) {
    if right_button_active {
        (Color32::LIGHT_GRAY, Color32::WHITE)
    } else {
        (Color32::WHITE, Color32::LIGHT_GRAY)
    }
}

fn canvas_pixel_rect(
    canvas: Rect,
    position: (isize, isize),
    width: usize,
    height: usize,
    scale: f32,
) -> Rect {
    Rect::from_min_max(
        Pos2::new(
            canvas.left() + position.0 as f32 * scale,
            canvas.top() + position.1 as f32 * scale,
        ),
        Pos2::new(
            canvas.left() + (position.0 + width as isize) as f32 * scale,
            canvas.top() + (position.1 + height as isize) as f32 * scale,
        ),
    )
}

fn rotate_preview_point(center: Pos2, local: Vec2, rotation: f32) -> Pos2 {
    let (sine, cosine) = rotation.sin_cos();
    center
        + Vec2::new(
            local.x * cosine - local.y * sine,
            local.x * sine + local.y * cosine,
        )
}

fn paste_preview_corners(canvas: Rect, preview: &PastePreview, scale: f32) -> [Pos2; 4] {
    let center = Pos2::new(
        canvas.left() + (preview.x + preview.width * 0.5) * scale,
        canvas.top() + (preview.y + preview.height * 0.5) * scale,
    );
    let half_width = preview.width * scale * 0.5;
    let half_height = preview.height * scale * 0.5;
    [
        rotate_preview_point(
            center,
            Vec2::new(-half_width, -half_height),
            preview.rotation,
        ),
        rotate_preview_point(
            center,
            Vec2::new(half_width, -half_height),
            preview.rotation,
        ),
        rotate_preview_point(center, Vec2::new(half_width, half_height), preview.rotation),
        rotate_preview_point(
            center,
            Vec2::new(-half_width, half_height),
            preview.rotation,
        ),
    ]
}

fn paste_preview_contains(canvas: Rect, preview: &PastePreview, scale: f32, pointer: Pos2) -> bool {
    let center = Pos2::new(
        canvas.left() + (preview.x + preview.width * 0.5) * scale,
        canvas.top() + (preview.y + preview.height * 0.5) * scale,
    );
    let relative = pointer - center;
    let (sine, cosine) = preview.rotation.sin_cos();
    let local_x = relative.x * cosine + relative.y * sine;
    let local_y = -relative.x * sine + relative.y * cosine;
    local_x.abs() <= preview.width * scale * 0.5 && local_y.abs() <= preview.height * scale * 0.5
}

fn paste_rotation_handle(canvas: Rect, preview: &PastePreview, scale: f32) -> Pos2 {
    let center = Pos2::new(
        canvas.left() + (preview.x + preview.width * 0.5) * scale,
        canvas.top() + (preview.y + preview.height * 0.5) * scale,
    );
    rotate_preview_point(
        center,
        Vec2::new(0.0, -(preview.height * scale * 0.5 + 18.0)),
        preview.rotation,
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct ToolBase {
    hover_fill: Color32,
    hover_outline: Color32,
    hover_outline_width: f32,
}

impl ToolBase {
    fn for_tool(tool: Tool, brush_size: usize, hovered_color: Option<Rgba>) -> Self {
        match tool {
            Tool::Fill => Self {
                hover_fill: Color32::from_rgba_unmultiplied(181, 197, 255, 45),
                hover_outline: Color32::WHITE,
                hover_outline_width: ACTIVE_CURSOR_OUTLINE_WIDTH,
            },
            Tool::Line
            | Tool::Rectangle
            | Tool::FilledRectangle
            | Tool::Ellipse
            | Tool::FilledEllipse => Self {
                hover_fill: Color32::TRANSPARENT,
                hover_outline: Color32::WHITE,
                hover_outline_width: ACTIVE_CURSOR_OUTLINE_WIDTH,
            },
            Tool::Select => Self {
                hover_fill: Color32::TRANSPARENT,
                hover_outline: Color32::from_rgb(255, 215, 90),
                hover_outline_width: ACTIVE_CURSOR_OUTLINE_WIDTH,
            },
            _ => Self {
                hover_fill: Color32::TRANSPARENT,
                hover_outline: brush_preview_outline_color(brush_size, hovered_color),
                hover_outline_width: ACTIVE_CURSOR_OUTLINE_WIDTH,
            },
        }
    }

    fn apply_hover(self, painter: &egui::Painter, bounds: Rect) {
        painter.rect_filled(bounds, 0.0, self.hover_fill);
        painter.rect_stroke(
            bounds,
            0.0,
            egui::Stroke::new(self.hover_outline_width, self.hover_outline),
            egui::StrokeKind::Inside,
        );
    }
}

trait CanvasTool {
    fn base(&self, brush_size: usize, hovered_color: Option<Rgba>) -> ToolBase;
}

impl CanvasTool for Tool {
    fn base(&self, brush_size: usize, hovered_color: Option<Rgba>) -> ToolBase {
        ToolBase::for_tool(*self, brush_size, hovered_color)
    }
}

impl PixelEditorApp {
    fn paint_tool_cursor(
        &self,
        tool: Tool,
        painter: &egui::Painter,
        canvas: Rect,
        position: (isize, isize),
        start: Option<(isize, isize)>,
        scale: f32,
        hovered_color: Option<Rgba>,
        outline_color: Color32,
        outline_width: f32,
    ) {
        if tool == Tool::Hand {
            return;
        }
        if is_brush_tool(tool) {
            self.paint_brush_cursor(
                tool,
                painter,
                canvas,
                position,
                scale,
                hovered_color,
                outline_color,
                outline_width,
            );
        } else {
            self.paint_tool_preview(
                tool,
                painter,
                canvas,
                position,
                start,
                scale,
                hovered_color,
                outline_color,
                outline_width,
            );
        }
    }

    fn paint_brush_cursor(
        &self,
        tool: Tool,
        painter: &egui::Painter,
        canvas: Rect,
        position: (isize, isize),
        scale: f32,
        hovered_color: Option<Rgba>,
        outline_color: Color32,
        outline_width: f32,
    ) {
        let tool_settings = self.tool_settings[tool.index()];
        let brush_size = match tool {
            Tool::Rectangle | Tool::Ellipse => tool_settings.line_thickness.max(1),
            _ => tool_settings.brush_size.max(1),
        };
        let mut base = ToolBase::for_tool(tool, brush_size, hovered_color);
        base.hover_outline = outline_color;
        base.hover_outline_width = outline_width;
        let offset = (brush_size.saturating_sub(1) / 2) as f32;
        let preview_min = canvas.min
            + Vec2::new(
                (position.0 as f32 - offset) * scale,
                (position.1 as f32 - offset) * scale,
            );
        let preview = Rect::from_min_size(preview_min, Vec2::splat(brush_size as f32 * scale));
        let stroke = egui::Stroke::new(base.hover_outline_width, base.hover_outline);
        if tool_settings.brush_shape == BrushShape::Circle
            && brush_size > 1
            && brush_size <= 64
            && scale >= 0.75
        {
            for y in 0..brush_size {
                for x in 0..brush_size {
                    if !brush_shape_contains_pixel(x, y, brush_size, tool_settings.brush_shape) {
                        continue;
                    }
                    let left = preview.left() + x as f32 * scale;
                    let right = left + scale;
                    let top = preview.top() + y as f32 * scale;
                    let bottom = top + scale;
                    if y == 0
                        || !brush_shape_contains_pixel(
                            x,
                            y - 1,
                            brush_size,
                            tool_settings.brush_shape,
                        )
                    {
                        painter.line_segment([Pos2::new(left, top), Pos2::new(right, top)], stroke);
                    }
                    if y + 1 == brush_size
                        || !brush_shape_contains_pixel(
                            x,
                            y + 1,
                            brush_size,
                            tool_settings.brush_shape,
                        )
                    {
                        painter.line_segment(
                            [Pos2::new(left, bottom), Pos2::new(right, bottom)],
                            stroke,
                        );
                    }
                    if x == 0
                        || !brush_shape_contains_pixel(
                            x - 1,
                            y,
                            brush_size,
                            tool_settings.brush_shape,
                        )
                    {
                        painter
                            .line_segment([Pos2::new(left, top), Pos2::new(left, bottom)], stroke);
                    }
                    if x + 1 == brush_size
                        || !brush_shape_contains_pixel(
                            x + 1,
                            y,
                            brush_size,
                            tool_settings.brush_shape,
                        )
                    {
                        painter.line_segment(
                            [Pos2::new(right, top), Pos2::new(right, bottom)],
                            stroke,
                        );
                    }
                }
            }
        } else if tool_settings.brush_shape == BrushShape::Circle && brush_size > 1 {
            painter.circle_stroke(
                preview.center(),
                preview.width().min(preview.height()) * 0.5,
                stroke,
            );
        } else {
            base.apply_hover(painter, preview);
        }
    }

    pub(super) fn paint_pixel(&mut self, tool: Tool, position: (usize, usize)) -> bool {
        if !self.pixel_is_selected(position.0, position.1)
            && matches!(tool, Tool::Fill | Tool::Picker)
        {
            return false;
        }
        match tool {
            Tool::Pencil => {
                let tool_settings = self.tool_settings[tool.index()];
                let selection_mask = self.selection_mask_bits().map(|mask| mask.to_vec());
                self.project.paint_line_signed_with_shape_mask(
                    (position.0 as isize, position.1 as isize),
                    (position.0 as isize, position.1 as isize),
                    Rgba(self.color.to_array()),
                    tool_settings.brush_size,
                    tool_settings.brush_shape,
                    selection_mask.as_deref(),
                );
                true
            }
            Tool::Eraser => {
                let tool_settings = self.tool_settings[tool.index()];
                let selection_mask = self.selection_mask_bits().map(|mask| mask.to_vec());
                self.project.paint_line_signed_with_shape_mask(
                    (position.0 as isize, position.1 as isize),
                    (position.0 as isize, position.1 as isize),
                    Rgba::TRANSPARENT,
                    tool_settings.brush_size,
                    tool_settings.brush_shape,
                    selection_mask.as_deref(),
                );
                true
            }
            Tool::Fill => {
                let color = Rgba(self.color.to_array());
                if self.project.pixel(position.0, position.1) != color {
                    self.project.begin_edit(&mut self.history);
                    let selection_mask = self.selection_mask_bits().map(|mask| mask.to_vec());
                    self.project.fill_at_with_mask(
                        position.0,
                        position.1,
                        color,
                        selection_mask.as_deref(),
                    )
                } else {
                    false
                }
            }
            Tool::Picker => {
                self.pick_color_at(position);
                false
            }
            Tool::Line
            | Tool::Rectangle
            | Tool::FilledRectangle
            | Tool::Ellipse
            | Tool::FilledEllipse
            | Tool::Select
            | Tool::Hand => false,
        }
    }

    fn fill_drag_position(&mut self, position: (usize, usize)) -> bool {
        if !self.pixel_is_selected(position.0, position.1) {
            return false;
        }
        let color = Rgba(self.color.to_array());
        if self.project.pixel(position.0, position.1) == color {
            return false;
        }
        if !self.stroke_edit_started {
            self.project.begin_edit(&mut self.history);
            self.stroke_edit_started = true;
        }
        let selection_mask = self.selection_mask_bits().map(|mask| mask.to_vec());
        self.project
            .fill_at_with_mask(position.0, position.1, color, selection_mask.as_deref())
    }

    pub(super) fn pick_color_at(&mut self, position: (usize, usize)) {
        if !self.pixel_is_selected(position.0, position.1) {
            return;
        }
        let pixel =
            self.project
                .composite_pixel(self.project.current_frame, position.0, position.1);
        self.color =
            Color32::from_rgba_unmultiplied(pixel.0[0], pixel.0[1], pixel.0[2], pixel.0[3]);
    }

    fn paint_tool_preview(
        &self,
        tool: Tool,
        painter: &egui::Painter,
        canvas: Rect,
        position: (isize, isize),
        start: Option<(isize, isize)>,
        scale: f32,
        hovered_color: Option<Rgba>,
        outline_color: Color32,
        outline_width: f32,
    ) {
        let mut base = tool.base(1, hovered_color);
        if tool != Tool::Select {
            base.hover_outline = outline_color;
        }
        base.hover_outline_width = outline_width;
        if start.is_none()
            && matches!(
                tool,
                Tool::Line
                    | Tool::Rectangle
                    | Tool::FilledRectangle
                    | Tool::Ellipse
                    | Tool::FilledEllipse
            )
        {
            self.paint_brush_cursor(
                tool,
                painter,
                canvas,
                position,
                scale,
                hovered_color,
                outline_color,
                outline_width,
            );
            return;
        }
        if tool == Tool::Select {
            let preview = canvas_pixel_rect(canvas, position, 1, 1, scale);
            base.apply_hover(painter, preview);
            if self.selection_mode == SelectionMode::Rectangle {
                if let Some(start) = start {
                    if let Some(region) = clipped_region_from_signed(
                        start,
                        position,
                        self.project.width,
                        self.project.height,
                    ) {
                        let selection = canvas_pixel_rect(
                            canvas,
                            (region.x as isize, region.y as isize),
                            region.width,
                            region.height,
                            scale,
                        );
                        base.apply_hover(painter, selection);
                    }
                }
            }
        } else if matches!(
            tool,
            Tool::Line
                | Tool::Rectangle
                | Tool::FilledRectangle
                | Tool::Ellipse
                | Tool::FilledEllipse
        ) {
            let from = start.unwrap_or(position);
            let pixels = shape_preview_pixels_with_thickness(
                tool,
                from,
                position,
                self.project.width,
                self.project.height,
                self.tool_settings[tool.index()].brush_size,
                self.tool_settings[tool.index()].brush_shape,
                self.tool_settings[tool.index()].line_thickness,
            );
            for (from, to) in shape_preview_outline_edges(&pixels) {
                let from = Pos2::new(
                    canvas.left() + from.0 as f32 * scale,
                    canvas.top() + from.1 as f32 * scale,
                );
                let to = Pos2::new(
                    canvas.left() + to.0 as f32 * scale,
                    canvas.top() + to.1 as f32 * scale,
                );
                painter.line_segment([from, to], egui::Stroke::new(outline_width, outline_color));
            }
        } else if tool == Tool::Fill {
            let cursor = Rect::from_min_size(
                Pos2::new(
                    canvas.left() + position.0 as f32 * scale,
                    canvas.top() + position.1 as f32 * scale,
                ),
                Vec2::splat(scale),
            );
            base.apply_hover(painter, cursor);
        } else {
            let preview = canvas_pixel_rect(canvas, position, 1, 1, scale);
            base.apply_hover(painter, preview);
        }
    }

    pub(super) fn canvas_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let settings = self.settings_snapshot();
        let available = ui.available_size();
        let (viewport, canvas_hover_response) = ui.allocate_exact_size(available, Sense::hover());
        let keyboard_input_captured = ctx.wants_keyboard_input();
        if self.fit_canvas_requested {
            let margin = canvas_fit_margin(viewport.size());
            let fit_width = (viewport.width() - margin * 2.0).max(1.0);
            let fit_height = (viewport.height() - margin * 2.0).max(1.0);
            self.zoom = (fit_width / self.project.width as f32)
                .min(fit_height / self.project.height as f32)
                .clamp(MIN_CANVAS_ZOOM, MAX_CANVAS_ZOOM);
            if let Some(document) = self.documents.get_mut(self.active_document) {
                document.zoom = self.zoom;
                document.view_initialized = true;
            }
            self.canvas_pan = Vec2::ZERO;
            self.fit_canvas_requested = false;
        }
        let (
            pointer_pos,
            primary_pressed,
            primary_down,
            primary_released,
            secondary_pressed,
            secondary_down,
            secondary_released,
            middle_pressed,
            middle_down,
            middle_released,
            space_down,
            ctrl_down,
            pointer_delta,
            wheel_input,
        ) = ctx.input(|input| {
            (
                input.pointer.hover_pos(),
                input.pointer.button_pressed(egui::PointerButton::Primary),
                input.pointer.button_down(egui::PointerButton::Primary),
                input.pointer.button_released(egui::PointerButton::Primary),
                input.pointer.button_pressed(egui::PointerButton::Secondary),
                input.pointer.button_down(egui::PointerButton::Secondary),
                input
                    .pointer
                    .button_released(egui::PointerButton::Secondary),
                input.pointer.button_pressed(egui::PointerButton::Middle),
                input.pointer.button_down(egui::PointerButton::Middle),
                input.pointer.button_released(egui::PointerButton::Middle),
                input.key_down(egui::Key::Space) && !keyboard_input_captured,
                input.modifiers.ctrl,
                input.pointer.delta(),
                canvas_wheel_input(&input.events, input.modifiers.ctrl),
            )
        });
        let pan_gesture_down = canvas_pan_gesture_active(
            middle_down,
            space_down,
            primary_down,
            secondary_down,
            self.left_tool,
            self.right_tool,
        );
        let viewport_pointer = canvas_pointer_is_active(
            pointer_pos,
            viewport,
            canvas_hover_response.contains_pointer(),
            false,
        );

        if let Some(pointer) = viewport_pointer {
            if wheel_input.brush_delta.abs() > f32::EPSILON {
                let (steps, remainder) =
                    accumulate_brush_scroll(self.brush_scroll_remainder, wheel_input.brush_delta);
                self.brush_scroll_remainder = remainder;
                adjust_button_tool_settings_for_wheel(
                    &mut self.tool_settings,
                    self.left_tool,
                    self.right_tool,
                    settings.brush_wheel_target,
                    steps,
                );
            }
            if wheel_input.pan_delta != Vec2::ZERO {
                self.canvas_pan += wheel_input.pan_delta;
                ctx.request_repaint();
            }
            if wheel_input.zoom_delta.abs() > f32::EPSILON {
                self.brush_scroll_remainder = 0.0;
                let old_scale = self.zoom.max(MIN_CANVAS_ZOOM);
                let old_size = Vec2::new(
                    self.project.width as f32 * old_scale,
                    self.project.height as f32 * old_scale,
                );
                let old_rect =
                    Rect::from_center_size(viewport.center() + self.canvas_pan, old_size);
                let pixel_under_pointer = (pointer - old_rect.min) / old_scale;
                self.zoom = (self.zoom
                    * 1.1_f32.powf((wheel_input.zoom_delta / BRUSH_SCROLL_STEP).clamp(-8.0, 8.0)))
                .clamp(MIN_CANVAS_ZOOM, MAX_CANVAS_ZOOM);
                let new_scale = self.zoom.max(MIN_CANVAS_ZOOM);
                let new_center = pointer
                    - Vec2::new(
                        (pixel_under_pointer.x - self.project.width as f32 * 0.5) * new_scale,
                        (pixel_under_pointer.y - self.project.height as f32 * 0.5) * new_scale,
                    );
                self.canvas_pan = new_center - viewport.center();
            }
            if pan_gesture_down {
                self.canvas_panning = true;
            }
        } else {
            self.brush_scroll_remainder = 0.0;
        }
        if self.canvas_panning {
            if pan_gesture_down {
                self.canvas_pan += pointer_delta;
                ctx.request_repaint();
            } else {
                self.canvas_panning = false;
            }
        }
        let pan_active = self.canvas_panning && pan_gesture_down;

        let scale = self.zoom.max(MIN_CANVAS_ZOOM);
        let size = Vec2::new(
            self.project.width as f32 * scale,
            self.project.height as f32 * scale,
        );
        let pan_limit = Vec2::new(
            (viewport.width() + size.x) * 0.5 - 24.0,
            (viewport.height() + size.y) * 0.5 - 24.0,
        )
        .max(Vec2::ZERO);
        self.canvas_pan = Vec2::new(
            self.canvas_pan.x.clamp(-pan_limit.x, pan_limit.x),
            self.canvas_pan.y.clamp(-pan_limit.y, pan_limit.y),
        );
        let rect = Rect::from_center_size(viewport.center() + self.canvas_pan, size);
        let interaction_rect =
            canvas_interaction_rect(rect, viewport, self.max_tool_interaction_size(), scale);
        let response = ui.interact(
            interaction_rect,
            ui.id().with("pixel-canvas"),
            Sense::click_and_drag(),
        );
        let canvas_pointer = canvas_pointer_is_active(
            pointer_pos,
            viewport,
            canvas_hover_response.contains_pointer(),
            response.contains_pointer() || response.dragged(),
        );
        let active_hand_tool = if secondary_down {
            self.right_tool == Tool::Hand
        } else {
            self.left_tool == Tool::Hand
        };
        if canvas_pointer.is_some() && active_hand_tool {
            ui.output_mut(|output| {
                output.cursor_icon = if pan_active {
                    egui::CursorIcon::Grabbing
                } else {
                    egui::CursorIcon::Grab
                };
            });
        }
        self.refresh_paste_preview_texture(ctx);
        let painter = ui.painter_at(viewport);
        painter.rect_filled(viewport, 0.0, settings.workspace_background);
        painter.rect_filled(rect, 3.0, Color32::from_rgb(24, 27, 35));

        if settings.checkerboard_enabled {
            let checker_size = settings.checker_size.max(1);
            if checkerboard_needs_downsampling(scale, checker_size) {
                painter.rect_filled(
                    rect,
                    3.0,
                    checkerboard_average(settings.checker_light, settings.checker_dark),
                );
            } else {
                let texture =
                    self.checkerboard_texture(ctx, settings.checker_light, settings.checker_dark);
                painter.image(
                    texture.id(),
                    rect,
                    checkerboard_uv(rect, scale, checker_size),
                    Color32::WHITE,
                );
            }
        }

        self.update_onion_texture(ctx);
        if let Some(texture) = self.onion_texture.as_ref() {
            painter.image(
                texture.id(),
                rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }

        let texture = self.canvas_texture(ctx);
        painter.image(
            texture.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        let visible_rect = viewport.intersect(rect);
        if visible_rect.is_positive()
            && settings.pixel_grid_enabled
            && scale >= settings.pixel_grid_min_zoom
        {
            for x in visible_grid_line_indices(
                rect.left(),
                visible_rect.left(),
                visible_rect.right(),
                scale,
                self.project.width,
                1,
            ) {
                let xpos = rect.left() + x as f32 * scale;
                painter.line_segment(
                    [Pos2::new(xpos, rect.top()), Pos2::new(xpos, rect.bottom())],
                    (0.5, settings.pixel_grid_color),
                );
            }
            for y in visible_grid_line_indices(
                rect.top(),
                visible_rect.top(),
                visible_rect.bottom(),
                scale,
                self.project.height,
                1,
            ) {
                let ypos = rect.top() + y as f32 * scale;
                painter.line_segment(
                    [Pos2::new(rect.left(), ypos), Pos2::new(rect.right(), ypos)],
                    (0.5, settings.pixel_grid_color),
                );
            }
        }
        if visible_rect.is_positive() && settings.show_tile_grid {
            let tile_color = Color32::from_rgba_unmultiplied(235, 190, 90, 150);
            for x in visible_grid_line_indices(
                rect.left(),
                visible_rect.left(),
                visible_rect.right(),
                scale,
                self.project.width,
                settings.tile_size,
            ) {
                let xpos = rect.left() + x as f32 * scale;
                painter.line_segment(
                    [Pos2::new(xpos, rect.top()), Pos2::new(xpos, rect.bottom())],
                    (1.0, tile_color),
                );
            }
            for y in visible_grid_line_indices(
                rect.top(),
                visible_rect.top(),
                visible_rect.bottom(),
                scale,
                self.project.height,
                settings.tile_size,
            ) {
                let ypos = rect.top() + y as f32 * scale;
                painter.line_segment(
                    [Pos2::new(rect.left(), ypos), Pos2::new(rect.right(), ypos)],
                    (1.0, tile_color),
                );
            }
        }
        if let Some(selection) = &self.selection {
            if let Some(bounds) = selection.bounds() {
                let selection_preview_active = selection_drag_active(
                    self.stroke_tool,
                    self.stroke_button,
                    primary_down,
                    secondary_down,
                );
                let min_x = bounds.x.max(
                    ((visible_rect.left() - rect.left()) / scale)
                        .floor()
                        .max(0.0) as usize,
                );
                let min_y = bounds
                    .y
                    .max(((visible_rect.top() - rect.top()) / scale).floor().max(0.0) as usize);
                let max_x = (bounds.x + bounds.width).min(
                    ((visible_rect.right() - rect.left()) / scale)
                        .ceil()
                        .max(0.0) as usize,
                );
                let max_y = (bounds.y + bounds.height).min(
                    ((visible_rect.bottom() - rect.top()) / scale)
                        .ceil()
                        .max(0.0) as usize,
                );
                let outline = egui::Stroke::new(1.25_f32, Color32::from_rgb(255, 215, 90));
                if selection.is_rectangular() {
                    let selection_rect = Rect::from_min_max(
                        Pos2::new(
                            rect.left() + bounds.x as f32 * scale,
                            rect.top() + bounds.y as f32 * scale,
                        ),
                        Pos2::new(
                            rect.left() + (bounds.x + bounds.width) as f32 * scale,
                            rect.top() + (bounds.y + bounds.height) as f32 * scale,
                        ),
                    );
                    painter.rect_stroke(selection_rect, 0.0, outline, egui::StrokeKind::Inside);
                } else {
                    let selection_rect = Rect::from_min_max(
                        Pos2::new(
                            rect.left() + bounds.x as f32 * scale,
                            rect.top() + bounds.y as f32 * scale,
                        ),
                        Pos2::new(
                            rect.left() + (bounds.x + bounds.width) as f32 * scale,
                            rect.top() + (bounds.y + bounds.height) as f32 * scale,
                        ),
                    );
                    if selection_preview_active {
                        painter.rect_stroke(
                            selection_rect,
                            0.0,
                            egui::Stroke::new(outline.width, Color32::WHITE),
                            egui::StrokeKind::Inside,
                        );
                    }
                    for y in min_y..max_y {
                        for x in min_x..max_x {
                            if !selection.contains(x, y) {
                                continue;
                            }
                            let left = rect.left() + x as f32 * scale;
                            let top = rect.top() + y as f32 * scale;
                            let right = left + scale;
                            let bottom = top + scale;
                            if y == 0 || !selection.contains(x, y - 1) {
                                painter.line_segment(
                                    [Pos2::new(left, top), Pos2::new(right, top)],
                                    outline,
                                );
                            }
                            if x + 1 == self.project.width || !selection.contains(x + 1, y) {
                                painter.line_segment(
                                    [Pos2::new(right, top), Pos2::new(right, bottom)],
                                    outline,
                                );
                            }
                            if y + 1 == self.project.height || !selection.contains(x, y + 1) {
                                painter.line_segment(
                                    [Pos2::new(left, bottom), Pos2::new(right, bottom)],
                                    outline,
                                );
                            }
                            if x == 0 || !selection.contains(x - 1, y) {
                                painter.line_segment(
                                    [Pos2::new(left, top), Pos2::new(left, bottom)],
                                    outline,
                                );
                            }
                        }
                    }
                }
            }
        }
        if let Some(preview) = &self.paste_preview {
            let corners = paste_preview_corners(rect, preview, scale);
            let center_x = preview.x + preview.width * 0.5;
            let center_y = preview.y + preview.height * 0.5;
            let raster_origin_x = (center_x - preview.texture_size[0] as f32 * 0.5).round();
            let raster_origin_y = (center_y - preview.texture_size[1] as f32 * 0.5).round();
            let raster_rect = Rect::from_min_size(
                Pos2::new(
                    rect.left() + raster_origin_x * scale,
                    rect.top() + raster_origin_y * scale,
                ),
                Vec2::new(
                    preview.texture_size[0] as f32 * scale,
                    preview.texture_size[1] as f32 * scale,
                ),
            );
            painter.image(
                preview.texture.id(),
                raster_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );

            let outline = egui::Stroke::new(1.5_f32, Color32::from_rgb(92, 190, 255));
            for index in 0..4 {
                painter.line_segment([corners[index], corners[(index + 1) % 4]], outline);
            }
            for corner in corners {
                painter.rect_filled(
                    Rect::from_center_size(corner, Vec2::splat(8.0)),
                    1.0,
                    Color32::from_rgb(92, 190, 255),
                );
            }
            let top_center = corners[0].lerp(corners[1], 0.5);
            let rotate_handle = paste_rotation_handle(rect, preview, scale);
            painter.line_segment([top_center, rotate_handle], outline);
            painter.circle_filled(rotate_handle, 5.0, Color32::from_rgb(255, 190, 92));
        }
        let canvas_position =
            canvas_pointer.map(|position| canvas_pixel_from_pointer(position, rect, scale));
        let selection_position =
            if self.stroke_tool == Some(Tool::Select) && self.stroke_button.is_some() {
                pointer_pos
                    .map(|position| canvas_pixel_from_pointer(position, rect, scale))
                    .or(canvas_position)
            } else {
                canvas_position
            };
        let pointer_pixel = canvas_position.and_then(|position| {
            canvas_pixel_if_inside(position, self.project.width, self.project.height)
        });
        let brush_position = brush_pixel_at_pointer(canvas_pointer, viewport, rect, scale);
        let paste_pending_at_frame_start = self.paste_preview.is_some();
        if let Some(pointer) = pointer_pos {
            if primary_pressed {
                if let Some(preview) = &self.paste_preview {
                    let corners = paste_preview_corners(rect, preview, scale);
                    let rotate_handle = paste_rotation_handle(rect, preview, scale);
                    if pointer.distance(rotate_handle) <= 9.0 {
                        let center = Pos2::new(
                            rect.left() + (preview.x + preview.width * 0.5) * scale,
                            rect.top() + (preview.y + preview.height * 0.5) * scale,
                        );
                        if let Some(preview) = self.paste_preview.as_mut() {
                            preview.dragging = Some(PasteDrag::Rotate {
                                last_angle: (pointer.y - center.y).atan2(pointer.x - center.x),
                                center: Vec2::new(
                                    preview.x + preview.width * 0.5,
                                    preview.y + preview.height * 0.5,
                                ),
                            });
                        }
                    } else if let Some((_, corner)) = corners
                        .iter()
                        .zip([
                            PasteCorner::TopLeft,
                            PasteCorner::TopRight,
                            PasteCorner::BottomRight,
                            PasteCorner::BottomLeft,
                        ])
                        .find(|(position, _)| pointer.distance(**position) <= 8.0)
                    {
                        if let Some(preview) = self.paste_preview.as_mut() {
                            preview.dragging = Some(PasteDrag::Resize {
                                start: pointer,
                                x: preview.x,
                                y: preview.y,
                                width: preview.width,
                                height: preview.height,
                                rotation: preview.rotation,
                                corner,
                            });
                        }
                    } else if paste_preview_contains(rect, preview, scale, pointer) {
                        if let Some(preview) = self.paste_preview.as_mut() {
                            preview.dragging = Some(PasteDrag::Move {
                                offset: pointer
                                    - Pos2::new(
                                        rect.left() + preview.x * scale,
                                        rect.top() + preview.y * scale,
                                    ),
                            });
                        }
                    } else {
                        self.commit_paste_preview();
                    }
                }
            }
            if primary_down {
                if let Some(preview) = self.paste_preview.as_mut() {
                    match preview.dragging {
                        Some(PasteDrag::Move { offset }) => {
                            let x = (pointer.x - rect.left() - offset.x) / scale;
                            let y = (pointer.y - rect.top() - offset.y) / scale;
                            (preview.x, preview.y) = snapped_paste_transform(
                                x,
                                y,
                                preview.width,
                                preview.height,
                                preview.rotation,
                            );
                        }
                        Some(PasteDrag::Resize {
                            start,
                            x,
                            y,
                            width,
                            height,
                            rotation,
                            corner,
                        }) => {
                            let screen_delta = pointer - start;
                            let (sine, cosine) = rotation.sin_cos();
                            let local_delta = Vec2::new(
                                (screen_delta.x * cosine + screen_delta.y * sine) / scale,
                                (-screen_delta.x * sine + screen_delta.y * cosine) / scale,
                            );
                            (preview.x, preview.y, preview.width, preview.height) =
                                resize_paste_preview(
                                    x,
                                    y,
                                    width,
                                    height,
                                    rotation,
                                    corner,
                                    local_delta,
                                    ctrl_down,
                                    self.project.width as f32,
                                    self.project.height as f32,
                                );
                        }
                        Some(PasteDrag::Rotate { last_angle, center }) => {
                            let center_screen = Pos2::new(
                                rect.left() + center.x * scale,
                                rect.top() + center.y * scale,
                            );
                            let current_angle =
                                (pointer.y - center_screen.y).atan2(pointer.x - center_screen.x);
                            preview.rotation += paste_rotation_delta(last_angle, current_angle);
                            preview.x = center.x - preview.width * 0.5;
                            preview.y = center.y - preview.height * 0.5;
                            preview.dragging = Some(PasteDrag::Rotate {
                                last_angle: current_angle,
                                center,
                            });
                        }
                        None => {}
                    }
                }
            }
        } else if primary_pressed && self.paste_preview.is_some() {
            self.commit_paste_preview();
        }
        if primary_released {
            if let Some(preview) = self.paste_preview.as_mut() {
                if matches!(
                    preview.dragging,
                    Some(PasteDrag::Resize { .. } | PasteDrag::Rotate { .. })
                ) {
                    (preview.x, preview.y) = snapped_paste_transform(
                        preview.x,
                        preview.y,
                        preview.width,
                        preview.height,
                        preview.rotation,
                    );
                }
                preview.dragging = None;
            }
        }
        if middle_pressed {
            self.middle_click = canvas_pointer
                .zip(pointer_pixel)
                .map(|(start_position, pixel)| MiddleClick {
                    started_at: Instant::now(),
                    start_position,
                    pixel,
                    moved: false,
                });
        }
        if middle_down {
            if let Some(click) = self.middle_click.as_mut() {
                if pointer_pos.is_some_and(|position| {
                    position.distance(click.start_position) > MIDDLE_CLICK_MAX_DISTANCE
                }) {
                    click.moved = true;
                }
            }
        }
        if middle_released {
            if let Some(click) = self.middle_click.take() {
                let distance = pointer_pos
                    .map(|position| position.distance(click.start_position))
                    .unwrap_or(f32::INFINITY);
                if !click.moved
                    && is_quick_middle_click(
                        Instant::now().duration_since(click.started_at),
                        distance,
                    )
                {
                    self.pick_color_at(click.pixel);
                }
            }
        } else if !middle_down && !middle_pressed {
            self.middle_click = None;
        }
        if pan_active && primary_down {
            if let Some(position) = canvas_position {
                self.last_pixel = Some(position);
            }
        }
        let preview_tool = self.stroke_tool.unwrap_or(if secondary_down {
            self.right_tool
        } else {
            self.left_tool
        });
        let stroke_down = self.stroke_button.is_some_and(|button| match button {
            egui::PointerButton::Primary => primary_down,
            egui::PointerButton::Secondary => secondary_down,
            _ => false,
        });
        let hovered_color = pointer_pixel.map(|(x, y)| {
            self.project
                .composite_pixel(self.project.current_frame, x, y)
        });
        let right_button_active =
            secondary_down || self.stroke_button == Some(egui::PointerButton::Secondary);
        let (left_cursor_color, right_cursor_color) = tool_cursor_colors(right_button_active);
        if let Some(position) = canvas_position {
            if stroke_down {
                self.paint_tool_cursor(
                    preview_tool,
                    &painter,
                    rect,
                    position,
                    self.stroke_start,
                    scale,
                    hovered_color,
                    Color32::WHITE,
                    ACTIVE_CURSOR_OUTLINE_WIDTH,
                );
            } else if self.left_tool == self.right_tool {
                self.paint_tool_cursor(
                    preview_tool,
                    &painter,
                    rect,
                    position,
                    None,
                    scale,
                    hovered_color,
                    Color32::WHITE,
                    ACTIVE_CURSOR_OUTLINE_WIDTH,
                );
            } else if right_button_active {
                self.paint_tool_cursor(
                    self.left_tool,
                    &painter,
                    rect,
                    position,
                    None,
                    scale,
                    hovered_color,
                    left_cursor_color,
                    INACTIVE_CURSOR_OUTLINE_WIDTH,
                );
                self.paint_tool_cursor(
                    self.right_tool,
                    &painter,
                    rect,
                    position,
                    None,
                    scale,
                    hovered_color,
                    right_cursor_color,
                    ACTIVE_CURSOR_OUTLINE_WIDTH,
                );
            } else {
                self.paint_tool_cursor(
                    self.right_tool,
                    &painter,
                    rect,
                    position,
                    None,
                    scale,
                    hovered_color,
                    right_cursor_color,
                    INACTIVE_CURSOR_OUTLINE_WIDTH,
                );
                self.paint_tool_cursor(
                    self.left_tool,
                    &painter,
                    rect,
                    position,
                    None,
                    scale,
                    hovered_color,
                    left_cursor_color,
                    ACTIVE_CURSOR_OUTLINE_WIDTH,
                );
            }
        }
        if !pan_active && !paste_pending_at_frame_start {
            let pressed_button = if primary_pressed {
                Some(egui::PointerButton::Primary)
            } else if secondary_pressed {
                Some(egui::PointerButton::Secondary)
            } else {
                None
            };
            let held_brush_button = if canvas_pointer.is_some() {
                pending_brush_button(
                    self.stroke_button,
                    primary_down,
                    secondary_down,
                    self.left_tool,
                    self.right_tool,
                )
            } else {
                None
            };
            if let Some(button) = pressed_button.or(held_brush_button) {
                let tool = if button == egui::PointerButton::Primary {
                    self.left_tool
                } else {
                    self.right_tool
                };
                if is_brush_tool(tool) {
                    if let Some(position) = brush_position {
                        self.stroke_button = Some(button);
                        self.stroke_tool = Some(tool);
                        self.stroke_start = None;
                        self.last_pixel = None;
                        self.last_brush_pixel = Some(position);
                        self.stroke_edit_started = canvas_pointer
                            .is_some_and(|pointer| interaction_rect.contains(pointer));
                        if self.stroke_edit_started {
                            self.project.begin_edit(&mut self.history);
                        }
                        let color = if tool == Tool::Eraser {
                            Rgba::TRANSPARENT
                        } else {
                            Rgba(self.color.to_array())
                        };
                        let tool_settings = self.tool_settings[tool.index()];
                        let selection_mask = self.selection_mask_bits().map(|mask| mask.to_vec());
                        if self.stroke_edit_started
                            && self.project.paint_line_signed_with_shape_mask(
                                position,
                                position,
                                color,
                                tool_settings.brush_size,
                                tool_settings.brush_shape,
                                selection_mask.as_deref(),
                            )
                        {
                            self.mark_brush_changed(tool, position, position);
                        }
                    }
                } else if let Some(position) = canvas_position {
                    let pixel =
                        clamp_canvas_pixel(position, self.project.width, self.project.height);
                    self.stroke_button = Some(button);
                    self.stroke_tool = Some(tool);
                    self.stroke_start = Some(position);
                    self.last_pixel = Some(position);
                    self.last_brush_pixel = None;
                    if tool == Tool::Select {
                        self.selection_before_drag = self.selection.clone();
                        self.selection_path.clear();
                        self.selection_path.push(position);
                        self.set_selection_from_drag(position, position);
                    }
                    self.stroke_edit_started = false;
                    let changed = if tool == Tool::Fill {
                        pointer_pixel.is_some_and(|position| self.paint_pixel(tool, position))
                    } else {
                        self.paint_pixel(tool, pixel)
                    };
                    if tool == Tool::Fill {
                        self.stroke_edit_started = changed;
                    }
                    if changed {
                        self.mark_changed();
                    }
                }
            } else if should_continue_stroke(
                self.stroke_tool,
                stroke_down,
                self.stroke_button.is_some_and(|button| {
                    response.dragged_by(button)
                        || canvas_pointer.is_some()
                        || self.stroke_tool == Some(Tool::Select)
                }),
            ) {
                let tool = self.stroke_tool.unwrap_or(self.left_tool);
                if is_brush_tool(tool) {
                    if let Some(position) = brush_position {
                        let last = self.last_brush_pixel.unwrap_or(position);
                        if !self.stroke_edit_started
                            && canvas_pointer
                                .is_some_and(|pointer| interaction_rect.contains(pointer))
                        {
                            self.project.begin_edit(&mut self.history);
                            self.stroke_edit_started = true;
                        }
                        let color = if tool == Tool::Eraser {
                            Rgba::TRANSPARENT
                        } else {
                            Rgba(self.color.to_array())
                        };
                        let tool_settings = self.tool_settings[tool.index()];
                        let selection_mask = self.selection_mask_bits().map(|mask| mask.to_vec());
                        if self.stroke_edit_started
                            && self.project.paint_line_signed_with_shape_mask(
                                last,
                                position,
                                color,
                                tool_settings.brush_size,
                                tool_settings.brush_shape,
                                selection_mask.as_deref(),
                            )
                        {
                            self.mark_brush_changed(tool, last, position);
                        }
                        self.last_brush_pixel = Some(position);
                    }
                } else if let Some(position) = if tool == Tool::Select {
                    selection_position
                } else {
                    canvas_position
                } {
                    match tool {
                        Tool::Select => {
                            if let Some(start) = self.stroke_start {
                                if self.selection_mode == SelectionMode::Freehand {
                                    let last = self.selection_path.last().copied().unwrap_or(start);
                                    let mut points = Vec::new();
                                    for_each_line_point(last, position, |x, y| {
                                        points.push((x as isize, y as isize));
                                    });
                                    self.selection_path.extend(points.into_iter().skip(1));
                                }
                                self.set_selection_from_drag(start, position);
                                self.last_pixel = Some(position);
                            }
                        }
                        Tool::Fill => {
                            if let Some(position) = pointer_pixel {
                                if self.fill_drag_position(position) {
                                    self.mark_changed();
                                }
                            }
                        }
                        _ => self.last_pixel = Some(position),
                    }
                }
            }
        }
        let stroke_released = self.stroke_button.is_some_and(|button| {
            let (button_down, button_released) = match button {
                egui::PointerButton::Primary => (primary_down, primary_released),
                egui::PointerButton::Secondary => (secondary_down, secondary_released),
                _ => (false, false),
            };
            stroke_release_detected(
                button_down,
                button_released,
                response.drag_stopped_by(button),
            )
        });
        if stroke_released {
            let tool = self.stroke_tool.unwrap_or(self.left_tool);
            let end_position = if tool == Tool::Select {
                selection_position
            } else {
                canvas_position
            };
            if let (Some(start), Some(position)) =
                (self.stroke_start, end_position.or(self.last_pixel))
            {
                let color = Rgba(self.color.to_array());
                match tool {
                    Tool::Line
                    | Tool::Rectangle
                    | Tool::FilledRectangle
                    | Tool::Ellipse
                    | Tool::FilledEllipse => {
                        let tool_settings = self.tool_settings[tool.index()];
                        let pixels = rasterized_shape_pixels_with_thickness(
                            tool,
                            start,
                            position,
                            self.project.width,
                            self.project.height,
                            tool_settings.brush_size,
                            tool_settings.brush_shape,
                            tool_settings.line_thickness,
                        )
                        .into_iter()
                        .filter(|(x, y)| self.pixel_is_selected(*x, *y))
                        .collect::<Vec<_>>();
                        if !pixels.is_empty() {
                            self.project.begin_edit(&mut self.history);
                            for (x, y) in pixels {
                                self.project.set_pixel(x, y, color);
                            }
                            self.mark_changed();
                        }
                    }
                    Tool::Select => {
                        if self.selection_mode == SelectionMode::Freehand {
                            let last = self.selection_path.last().copied().unwrap_or(start);
                            let mut points = Vec::new();
                            for_each_line_point(last, position, |x, y| {
                                points.push((x as isize, y as isize));
                            });
                            self.selection_path.extend(points.into_iter().skip(1));
                        }
                        self.set_selection_from_drag(start, position);
                        self.selection_before_drag = None;
                        self.selection_path.clear();
                    }
                    _ => {}
                }
            }
            self.last_pixel = None;
            self.last_brush_pixel = None;
            self.stroke_start = None;
            self.stroke_tool = None;
            self.stroke_button = None;
            self.stroke_edit_started = false;
        } else if !primary_down && !secondary_down && !response.dragged() {
            self.last_pixel = None;
            self.last_brush_pixel = None;
            self.stroke_start = None;
            self.stroke_tool = None;
            self.stroke_button = None;
            self.stroke_edit_started = false;
        }
        if self.canvas_panning {
            ctx.set_cursor_icon(egui::CursorIcon::Grab);
        } else if canvas_pointer.is_some() && settings.crosshair_cursor {
            ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_uses_the_pencil_hover_style() {
        let hovered_color = Some(Rgba::new(20, 40, 60, 255));
        let pencil_base = Tool::Pencil.base(1, hovered_color);

        assert_eq!(Tool::Picker.base(1, hovered_color), pencil_base);
    }

    #[test]
    fn shape_tool_hover_outlines_stay_white_over_any_canvas_color() {
        let hovered_color = Some(Rgba::new(20, 40, 60, 255));

        for tool in [
            Tool::Line,
            Tool::Rectangle,
            Tool::FilledRectangle,
            Tool::Ellipse,
            Tool::FilledEllipse,
        ] {
            assert_eq!(tool.base(1, hovered_color).hover_outline, Color32::WHITE);
        }
    }

    #[test]
    fn selection_uses_yellow_hover_before_release() {
        let selection_base = Tool::Select.base(1, None);

        assert_eq!(selection_base.hover_fill, Color32::TRANSPARENT);
        assert_eq!(
            selection_base.hover_outline,
            Color32::from_rgb(255, 215, 90)
        );
    }

    #[test]
    fn hover_pixel_rect_keeps_the_cursor_position_outside_the_canvas() {
        let canvas = Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(40.0, 40.0));

        assert_eq!(
            canvas_pixel_rect(canvas, (-2, 3), 1, 1, 4.0),
            Rect::from_min_max(Pos2::new(2.0, 32.0), Pos2::new(6.0, 36.0))
        );
    }

    #[test]
    fn dragging_fill_reaches_new_regions_and_undoes_as_one_edit() {
        let mut app = PixelEditorApp::default();
        let divider = Rgba::new(30, 40, 50, 255);
        for y in 0..app.project.height {
            app.project.set_pixel(1, y, divider);
        }
        app.color = Color32::from_rgb(240, 40, 30);

        let changed = app.paint_pixel(Tool::Fill, (0, 0));
        app.stroke_edit_started = changed;
        assert!(changed);
        assert!(app.fill_drag_position((2, 0)));
        assert_eq!(app.project.pixel(0, 0), Rgba::new(240, 40, 30, 255));
        assert_eq!(app.project.pixel(2, 0), Rgba::new(240, 40, 30, 255));

        assert!(app.project.undo(&mut app.history));
        assert_eq!(app.project.pixel(0, 0), Rgba::TRANSPARENT);
        assert_eq!(app.project.pixel(2, 0), Rgba::TRANSPARENT);
        assert_eq!(app.project.pixel(1, 0), divider);
    }
}
