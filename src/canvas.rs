use super::*;

impl PixelEditorApp {
    fn paint_brush_cursor(
        &self,
        painter: &egui::Painter,
        canvas: Rect,
        position: (isize, isize),
        scale: f32,
        hovered_color: Option<Rgba>,
    ) {
        let brush_size = self.brush_size.max(1);
        let offset = (brush_size.saturating_sub(1) / 2) as f32;
        let preview_min = canvas.min
            + Vec2::new(
                (position.0 as f32 - offset) * scale,
                (position.1 as f32 - offset) * scale,
            );
        let preview = Rect::from_min_size(preview_min, Vec2::splat(brush_size as f32 * scale));
        let stroke = egui::Stroke::new(
            1.5_f32,
            brush_preview_outline_color(brush_size, hovered_color),
        );
        if self.brush_shape == BrushShape::Circle
            && brush_size > 1
            && brush_size <= 64
            && scale >= 0.75
        {
            for y in 0..brush_size {
                for x in 0..brush_size {
                    if !brush_shape_contains_pixel(x, y, brush_size, BrushShape::Circle) {
                        continue;
                    }
                    let left = preview.left() + x as f32 * scale;
                    let right = left + scale;
                    let top = preview.top() + y as f32 * scale;
                    let bottom = top + scale;
                    if y == 0
                        || !brush_shape_contains_pixel(x, y - 1, brush_size, BrushShape::Circle)
                    {
                        painter.line_segment([Pos2::new(left, top), Pos2::new(right, top)], stroke);
                    }
                    if y + 1 == brush_size
                        || !brush_shape_contains_pixel(x, y + 1, brush_size, BrushShape::Circle)
                    {
                        painter.line_segment(
                            [Pos2::new(left, bottom), Pos2::new(right, bottom)],
                            stroke,
                        );
                    }
                    if x == 0
                        || !brush_shape_contains_pixel(x - 1, y, brush_size, BrushShape::Circle)
                    {
                        painter
                            .line_segment([Pos2::new(left, top), Pos2::new(left, bottom)], stroke);
                    }
                    if x + 1 == brush_size
                        || !brush_shape_contains_pixel(x + 1, y, brush_size, BrushShape::Circle)
                    {
                        painter.line_segment(
                            [Pos2::new(right, top), Pos2::new(right, bottom)],
                            stroke,
                        );
                    }
                }
            }
        } else if self.brush_shape == BrushShape::Circle && brush_size > 1 {
            painter.circle_stroke(
                preview.center(),
                preview.width().min(preview.height()) * 0.5,
                stroke,
            );
        } else {
            painter.rect_stroke(preview, 0.0, stroke, egui::StrokeKind::Inside);
        }
    }

    fn paint_pixel(&mut self, tool: Tool, position: (usize, usize)) -> bool {
        match tool {
            Tool::Pencil => {
                self.project.paint_line_with_shape(
                    position,
                    position,
                    Rgba(self.color.to_array()),
                    self.brush_size,
                    self.brush_shape,
                );
                true
            }
            Tool::Eraser => {
                self.project.paint_line_with_shape(
                    position,
                    position,
                    Rgba::TRANSPARENT,
                    self.brush_size,
                    self.brush_shape,
                );
                true
            }
            Tool::Fill => {
                let color = Rgba(self.color.to_array());
                if self.project.pixel(position.0, position.1) != color {
                    self.project.begin_edit(&mut self.history);
                    self.project.fill_at(position.0, position.1, color)
                } else {
                    false
                }
            }
            Tool::Picker => {
                self.pick_color_at(position);
                false
            }
            Tool::Tile => {
                if self.active_tile < self.project.tiles.len() {
                    self.project.begin_edit(&mut self.history);
                    let changed = self
                        .project
                        .stamp_tile(self.active_tile, position.0, position.1);
                    if changed {
                        self.mark_changed();
                    }
                    changed
                } else {
                    false
                }
            }
            Tool::Line | Tool::Rectangle | Tool::FilledRectangle | Tool::Ellipse | Tool::Select => {
                false
            }
        }
    }

    pub(super) fn pick_color_at(&mut self, position: (usize, usize)) {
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
        position: (usize, usize),
        scale: f32,
        dragging: bool,
    ) {
        let pixel_rect = |x: usize, y: usize, width: usize, height: usize| {
            Rect::from_min_max(
                Pos2::new(
                    canvas.left() + x as f32 * scale,
                    canvas.top() + y as f32 * scale,
                ),
                Pos2::new(
                    canvas.left() + (x + width) as f32 * scale,
                    canvas.top() + (y + height) as f32 * scale,
                ),
            )
        };
        let color =
            Color32::from_rgba_unmultiplied(self.color.r(), self.color.g(), self.color.b(), 190);

        if matches!(tool, Tool::Pencil | Tool::Eraser) {
            let brush_size = self.brush_size.max(1);
            let size = brush_size as i128;
            let offset = (size - 1) / 2;
            let left = (position.0 as i128 - offset).clamp(0, self.project.width as i128) as usize;
            let top = (position.1 as i128 - offset).clamp(0, self.project.height as i128) as usize;
            let right =
                (position.0 as i128 - offset + size).clamp(0, self.project.width as i128) as usize;
            let bottom =
                (position.1 as i128 - offset + size).clamp(0, self.project.height as i128) as usize;
            let preview = pixel_rect(
                left,
                top,
                right.saturating_sub(left),
                bottom.saturating_sub(top),
            );
            let fill = if tool == Tool::Pencil {
                Color32::from_rgba_unmultiplied(self.color.r(), self.color.g(), self.color.b(), 80)
            } else {
                Color32::from_rgba_unmultiplied(220, 235, 255, 115)
            };
            if self.brush_shape == BrushShape::Circle && brush_size > 1 {
                let radius = preview.width().min(preview.height()) * 0.5;
                painter.circle_filled(preview.center(), radius, fill);
                painter.circle_stroke(preview.center(), radius, egui::Stroke::new(1.5_f32, color));
            } else {
                painter.rect_filled(preview, 0.0, fill);
                painter.rect_stroke(
                    preview,
                    0.0,
                    egui::Stroke::new(1.5_f32, color),
                    egui::StrokeKind::Inside,
                );
            }
        } else if tool == Tool::Tile {
            let (tile_width, tile_height) = self
                .project
                .tiles
                .get(self.active_tile)
                .map(|tile| (tile.image.width, tile.image.height))
                .unwrap_or((1, 1));
            let preview = pixel_rect(
                position.0,
                position.1,
                tile_width.min(self.project.width - position.0),
                tile_height.min(self.project.height - position.1),
            );
            painter.rect_filled(
                preview,
                0.0,
                Color32::from_rgba_unmultiplied(181, 197, 255, 35),
            );
            painter.rect_stroke(
                preview,
                0.0,
                egui::Stroke::new(1.5_f32, Color32::from_rgb(181, 197, 255)),
                egui::StrokeKind::Inside,
            );
        } else {
            let preview = pixel_rect(position.0, position.1, 1, 1);
            painter.rect_filled(
                preview,
                0.0,
                Color32::from_rgba_unmultiplied(181, 197, 255, 45),
            );
            painter.rect_stroke(
                preview,
                0.0,
                egui::Stroke::new(1.5_f32, Color32::from_rgb(181, 197, 255)),
                egui::StrokeKind::Inside,
            );
        }

        if dragging {
            if let Some(start) = self.stroke_start {
                let center = |point: (usize, usize)| {
                    Pos2::new(
                        canvas.left() + (point.0 as f32 + 0.5) * scale,
                        canvas.top() + (point.1 as f32 + 0.5) * scale,
                    )
                };
                let left = start.0.min(position.0);
                let top = start.1.min(position.1);
                let width = start.0.abs_diff(position.0) + 1;
                let height = start.1.abs_diff(position.1) + 1;
                let shape_rect = pixel_rect(left, top, width, height);
                let stroke = egui::Stroke::new(1.5_f32, color);

                match tool {
                    Tool::Line => {
                        painter.line_segment([center(start), center(position)], stroke);
                    }
                    Tool::Rectangle | Tool::FilledRectangle => {
                        if tool == Tool::FilledRectangle {
                            painter.rect_filled(
                                shape_rect,
                                0.0,
                                Color32::from_rgba_unmultiplied(
                                    self.color.r(),
                                    self.color.g(),
                                    self.color.b(),
                                    55,
                                ),
                            );
                        }
                        painter.rect_stroke(shape_rect, 0.0, stroke, egui::StrokeKind::Inside);
                    }
                    Tool::Ellipse => {
                        let center = shape_rect.center();
                        let radius = shape_rect.size() / 2.0;
                        let points = (0..=32)
                            .map(|step| {
                                let angle = std::f32::consts::TAU * step as f32 / 32.0;
                                Pos2::new(
                                    center.x + radius.x * angle.cos(),
                                    center.y + radius.y * angle.sin(),
                                )
                            })
                            .collect();
                        painter.add(egui::Shape::line(points, stroke));
                    }
                    Tool::Select => {
                        painter.rect_stroke(
                            shape_rect,
                            0.0,
                            egui::Stroke::new(1.5_f32, Color32::from_rgb(255, 215, 90)),
                            egui::StrokeKind::Inside,
                        );
                    }
                    _ => {}
                }
            }
        }
    }

    pub(super) fn canvas_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let settings = self.settings_snapshot();
        let available = ui.available_size();
        let (viewport, canvas_hover_response) = ui.allocate_exact_size(available, Sense::hover());
        if self.fit_canvas_requested {
            let margin = canvas_fit_margin(viewport.size());
            let fit_width = (viewport.width() - margin * 2.0).max(1.0);
            let fit_height = (viewport.height() - margin * 2.0).max(1.0);
            self.zoom = (fit_width / self.project.width as f32)
                .min(fit_height / self.project.height as f32)
                .clamp(MIN_CANVAS_ZOOM, MAX_CANVAS_ZOOM);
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
                input.key_down(egui::Key::Space),
                input.pointer.delta(),
                canvas_wheel_input(&input.events, input.modifiers.ctrl),
            )
        });
        let pan_gesture_down = canvas_pan_gesture_active(middle_down, space_down, primary_down);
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
                self.brush_size = adjust_brush_size_by_steps(self.brush_size, steps);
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
        let interaction_rect = canvas_interaction_rect(rect, viewport, self.brush_size, scale);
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
        if settings.pixel_grid_enabled && scale >= settings.pixel_grid_min_zoom {
            for x in 0..=self.project.width {
                let xpos = rect.left() + x as f32 * scale;
                painter.line_segment(
                    [Pos2::new(xpos, rect.top()), Pos2::new(xpos, rect.bottom())],
                    (0.5, settings.pixel_grid_color),
                );
            }
            for y in 0..=self.project.height {
                let ypos = rect.top() + y as f32 * scale;
                painter.line_segment(
                    [Pos2::new(rect.left(), ypos), Pos2::new(rect.right(), ypos)],
                    (0.5, settings.pixel_grid_color),
                );
            }
        }
        if settings.show_tile_grid {
            let tile_color = Color32::from_rgba_unmultiplied(235, 190, 90, 150);
            for x in (0..=self.project.width).step_by(settings.tile_size.max(1)) {
                let xpos = rect.left() + x as f32 * scale;
                painter.line_segment(
                    [Pos2::new(xpos, rect.top()), Pos2::new(xpos, rect.bottom())],
                    (1.0, tile_color),
                );
            }
            for y in (0..=self.project.height).step_by(settings.tile_size.max(1)) {
                let ypos = rect.top() + y as f32 * scale;
                painter.line_segment(
                    [Pos2::new(rect.left(), ypos), Pos2::new(rect.right(), ypos)],
                    (1.0, tile_color),
                );
            }
        }
        if let Some(selection) = self.selection {
            let selection_rect = Rect::from_min_max(
                Pos2::new(
                    rect.left() + selection.x as f32 * scale,
                    rect.top() + selection.y as f32 * scale,
                ),
                Pos2::new(
                    rect.left() + (selection.x + selection.width) as f32 * scale,
                    rect.top() + (selection.y + selection.height) as f32 * scale,
                ),
            );
            painter.rect_stroke(
                selection_rect,
                0.0,
                egui::Stroke::new(1.5_f32, Color32::from_rgb(255, 215, 90)),
                egui::StrokeKind::Inside,
            );
        }
        let pixel_at = |position: Pos2| -> Option<(usize, usize)> {
            if !rect.contains(position) {
                return None;
            }
            Some((
                (((position.x - rect.left()) / scale) as usize).min(self.project.width - 1),
                (((position.y - rect.top()) / scale) as usize).min(self.project.height - 1),
            ))
        };
        let pointer_pixel = canvas_pointer.and_then(pixel_at);
        let brush_position = brush_pixel_at_pointer(canvas_pointer, viewport, rect, scale);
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
            if let Some(position) = pointer_pixel {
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
        if is_brush_tool(preview_tool) {
            if let Some(position) =
                canvas_pointer.map(|position| canvas_pixel_from_pointer(position, rect, scale))
            {
                let hovered_color = pointer_pixel.map(|(x, y)| {
                    self.project
                        .composite_pixel(self.project.current_frame, x, y)
                });
                self.paint_brush_cursor(&painter, rect, position, scale, hovered_color);
            }
        } else if let Some(position) = pointer_pixel {
            self.paint_tool_preview(
                preview_tool,
                &painter,
                rect,
                position,
                scale,
                stroke_down && self.stroke_start.is_some(),
            );
            let pixel_rect = Rect::from_min_size(
                rect.min + Vec2::new(position.0 as f32 * scale, position.1 as f32 * scale),
                Vec2::splat(scale),
            );
            painter.rect_stroke(
                pixel_rect,
                0.0,
                egui::Stroke::new(1.0_f32, Color32::WHITE),
                egui::StrokeKind::Inside,
            );
        }
        if !pan_active {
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
                        if self.stroke_edit_started
                            && self.project.paint_line_signed_with_shape(
                                position,
                                position,
                                color,
                                self.brush_size,
                                self.brush_shape,
                            )
                        {
                            self.mark_brush_changed(position, position);
                        }
                    }
                } else if let Some(position) = pointer_pixel {
                    self.stroke_button = Some(button);
                    self.stroke_tool = Some(tool);
                    self.stroke_start = Some(position);
                    self.last_pixel = Some(position);
                    self.last_brush_pixel = None;
                    if tool == Tool::Select {
                        self.selection = Some(Region::new(position.0, position.1, 1, 1));
                    }
                    let changed = self.paint_pixel(tool, position);
                    if changed {
                        self.mark_changed();
                    }
                }
            } else if should_continue_stroke(
                self.stroke_tool,
                stroke_down,
                self.stroke_button
                    .is_some_and(|button| response.dragged_by(button)),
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
                        if self.stroke_edit_started
                            && self.project.paint_line_signed_with_shape(
                                last,
                                position,
                                color,
                                self.brush_size,
                                self.brush_shape,
                            )
                        {
                            self.mark_brush_changed(last, position);
                        }
                        self.last_brush_pixel = Some(position);
                    }
                } else if let Some(position) = pointer_pixel {
                    match tool {
                        Tool::Select => {
                            if let Some(start) = self.stroke_start {
                                self.selection = Some(Region::new(
                                    start.0.min(position.0),
                                    start.1.min(position.1),
                                    start.0.abs_diff(position.0) + 1,
                                    start.1.abs_diff(position.1) + 1,
                                ));
                            }
                        }
                        _ => self.last_pixel = Some(position),
                    }
                }
            }
        }
        let stroke_released = self.stroke_button.is_some_and(|button| {
            let button_released = match button {
                egui::PointerButton::Primary => primary_released,
                egui::PointerButton::Secondary => secondary_released,
                _ => false,
            };
            button_released || response.drag_stopped_by(button)
        });
        if stroke_released {
            if let (Some(start), Some(position)) =
                (self.stroke_start, pointer_pixel.or(self.last_pixel))
            {
                let color = Rgba(self.color.to_array());
                let tool = self.stroke_tool.unwrap_or(self.left_tool);
                match tool {
                    Tool::Line => {
                        self.project.begin_edit(&mut self.history);
                        self.project.paint_line_with_shape(
                            start,
                            position,
                            color,
                            self.brush_size,
                            self.brush_shape,
                        );
                        self.mark_changed();
                    }
                    Tool::Rectangle | Tool::FilledRectangle => {
                        self.project.begin_edit(&mut self.history);
                        self.project.draw_rectangle(
                            start,
                            position,
                            color,
                            tool == Tool::FilledRectangle,
                        );
                        self.mark_changed();
                    }
                    Tool::Ellipse => {
                        self.project.begin_edit(&mut self.history);
                        self.project.draw_ellipse(start, position, color, false);
                        self.mark_changed();
                    }
                    Tool::Select => {
                        self.selection = Some(Region::new(
                            start.0.min(position.0),
                            start.1.min(position.1),
                            start.0.abs_diff(position.0) + 1,
                            start.1.abs_diff(position.1) + 1,
                        ));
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
