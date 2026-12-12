use super::*;

pub(super) fn onion_skin_pixel(
    previous: Rgba,
    next: Rgba,
    previous_color: Color32,
    next_color: Color32,
    opacity: u8,
) -> Color32 {
    let previous_alpha = previous.0[3] as u16 * opacity as u16 / 255;
    let next_alpha = next.0[3] as u16 * opacity as u16 / 255;
    let next_contribution = next_alpha * (255 - previous_alpha) / 255;
    let output_alpha = previous_alpha + next_contribution;
    if output_alpha == 0 {
        return Color32::TRANSPARENT;
    }

    let channel = |previous_channel: u8, next_channel: u8| {
        ((previous_channel as u16 * previous_alpha
            + next_channel as u16 * next_contribution
            + output_alpha / 2)
            / output_alpha) as u8
    };
    Color32::from_rgba_unmultiplied(
        channel(previous_color.r(), next_color.r()),
        channel(previous_color.g(), next_color.g()),
        channel(previous_color.b(), next_color.b()),
        output_alpha as u8,
    )
}

pub(super) fn ui_scale_commit_triggered(
    drag_stopped: bool,
    lost_focus: bool,
    field_focused: bool,
    enter_pressed: bool,
) -> bool {
    drag_stopped || lost_focus || (field_focused && enter_pressed)
}

impl PixelEditorApp {
    pub(super) fn update_onion_texture(&mut self, ctx: &egui::Context) {
        let settings = self.settings_snapshot();
        if !settings.onion_skin || self.project.frames.len() < 2 || self.onion_texture.is_some() {
            return;
        }
        let frame_count = self.project.frames.len();
        let previous_frame = (self.project.current_frame + frame_count - 1) % frame_count;
        let next_frame = (self.project.current_frame + 1) % frame_count;
        let previous_pixels = self.project.composite(previous_frame);
        let next_pixels = if previous_frame == next_frame {
            vec![Rgba::TRANSPARENT; previous_pixels.len()]
        } else {
            self.project.composite(next_frame)
        };
        let pixels = previous_pixels
            .into_iter()
            .zip(next_pixels)
            .map(|(previous, next)| {
                onion_skin_pixel(
                    previous,
                    next,
                    settings.onion_color,
                    settings.onion_next_color,
                    settings.onion_opacity,
                )
            })
            .collect();
        let image = egui::ColorImage {
            size: [self.project.width, self.project.height],
            pixels,
        };
        self.onion_texture =
            Some(ctx.load_texture("pixel-art-onion", image, TextureOptions::NEAREST));
    }

    pub(super) fn checkerboard_texture(
        &mut self,
        ctx: &egui::Context,
        light: Color32,
        dark: Color32,
    ) -> &TextureHandle {
        if self.checkerboard_colors != Some((light, dark)) {
            self.checkerboard_texture = Some(ctx.load_texture(
                "pixel-art-checkerboard",
                checkerboard_image(light, dark),
                TextureOptions::NEAREST_REPEAT,
            ));
            self.checkerboard_colors = Some((light, dark));
        }
        self.checkerboard_texture
            .as_ref()
            .expect("el damero se acaba de crear")
    }

    fn canvas_color_image(&self, region: Region) -> egui::ColorImage {
        let pixels = self
            .project
            .composite_region(self.project.current_frame, region)
            .into_iter()
            .map(|pixel| {
                Color32::from_rgba_unmultiplied(pixel.0[0], pixel.0[1], pixel.0[2], pixel.0[3])
            })
            .collect();
        egui::ColorImage {
            size: [region.width, region.height],
            pixels,
        }
    }

    pub(super) fn canvas_texture(&mut self, ctx: &egui::Context) -> &TextureHandle {
        if self.canvas_texture.is_none() {
            let image =
                self.canvas_color_image(Region::new(0, 0, self.project.width, self.project.height));
            self.canvas_texture =
                Some(ctx.load_texture("pixel-art-canvas", image, TextureOptions::NEAREST));
            self.canvas_texture_dirty = false;
            self.canvas_texture_dirty_region = None;
        } else if self.canvas_texture_dirty {
            let full_region = Region::new(0, 0, self.project.width, self.project.height);
            let region = self
                .canvas_texture_dirty_region
                .filter(|region| {
                    region
                        .x
                        .checked_add(region.width)
                        .is_some_and(|right| right <= self.project.width)
                        && region
                            .y
                            .checked_add(region.height)
                            .is_some_and(|bottom| bottom <= self.project.height)
                })
                .unwrap_or(full_region);
            let image = self.canvas_color_image(region);
            if let Some(texture) = self.canvas_texture.as_mut() {
                if region == full_region {
                    texture.set(image, TextureOptions::NEAREST);
                } else {
                    texture.set_partial([region.x, region.y], image, TextureOptions::NEAREST);
                }
            }
            self.canvas_texture_dirty = false;
            self.canvas_texture_dirty_region = None;
        }
        self.canvas_texture
            .as_ref()
            .expect("la textura se acaba de crear")
    }

    fn settings_contents(ui: &mut egui::Ui, settings: &mut EditorSettings) -> bool {
        let previous_settings = settings.clone();
        ui.label(egui::RichText::new("Personaliza tu espacio de trabajo").weak());
        ui.add_space(8.0);
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.heading("Lienzo y transparencia");
            app_checkbox(
                ui,
                &mut settings.checkerboard_enabled,
                "Mostrar tablero de transparencia",
            );
            ui.add_enabled_ui(settings.checkerboard_enabled, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Color claro");
                    pixelpro_color_picker::color_picker(
                        ui,
                        "settings_checker_light",
                        &mut settings.checker_light,
                    );
                    ui.label("Color oscuro");
                    pixelpro_color_picker::color_picker(
                        ui,
                        "settings_checker_dark",
                        &mut settings.checker_dark,
                    );
                });
                ui.add(
                    egui::Slider::new(&mut settings.checker_size, 1..=16)
                        .text("Tamaño de cuadros (px)"),
                );
            });
            ui.horizontal(|ui| {
                ui.label("Fondo del área de trabajo");
                pixelpro_color_picker::color_picker(
                    ui,
                    "settings_workspace_background",
                    &mut settings.workspace_background,
                );
            });

            ui.separator();
            ui.heading("Cuadrícula de píxeles");
            app_checkbox(
                ui,
                &mut settings.pixel_grid_enabled,
                "Mostrar cuadrícula en el lienzo",
            );
            ui.add_enabled_ui(settings.pixel_grid_enabled, |ui| {
                ui.add(
                    egui::Slider::new(&mut settings.pixel_grid_min_zoom, 2.0..=20.0)
                        .text("Mostrar desde el zoom"),
                );
                ui.horizontal(|ui| {
                    ui.label("Color de líneas");
                    pixelpro_color_picker::color_picker(
                        ui,
                        "settings_pixel_grid",
                        &mut settings.pixel_grid_color,
                    );
                });
            });
            app_checkbox(ui, &mut settings.show_tile_grid, "Mostrar guías de tile");
            ui.add_enabled_ui(settings.show_tile_grid, |ui| {
                ui.add(egui::Slider::new(&mut settings.tile_size, 1..=64).text("Tamaño de tile"));
            });

            ui.separator();
            ui.heading("Animación");
            if app_checkbox(ui, &mut settings.onion_skin, "Activar onion skin").changed() {
                settings.onion_settings_changed = true;
            }
            ui.add_enabled_ui(settings.onion_skin, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Color de fotograma anterior");
                    if pixelpro_color_picker::color_picker(
                        ui,
                        "settings_onion_color",
                        &mut settings.onion_color,
                    ) {
                        settings.onion_settings_changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Color de fotograma siguiente");
                    if pixelpro_color_picker::color_picker(
                        ui,
                        "settings_onion_next_color",
                        &mut settings.onion_next_color,
                    ) {
                        settings.onion_settings_changed = true;
                    }
                });
                if ui
                    .add(egui::Slider::new(&mut settings.onion_opacity, 0..=255).text("Opacidad"))
                    .changed()
                {
                    settings.onion_settings_changed = true;
                }
            });
            ui.add(
                egui::Slider::new(&mut settings.playback_speed, 0.25..=4.0)
                    .text("Velocidad de reproducción")
                    .suffix("x"),
            );

            ui.separator();
            ui.heading("Herramientas");
            app_checkbox(
                ui,
                &mut settings.remember_tool_settings_per_document,
                "Conservar ajustes de herramienta por lienzo durante la sesión",
            );
            ui.horizontal(|ui| {
                ui.label("Ctrl + rueda cambia el tamaño en");
                egui::ComboBox::from_id_salt("brush-wheel-target")
                    .selected_text(settings.brush_wheel_target.label())
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut settings.brush_wheel_target,
                            BrushWheelTarget::Both,
                            BrushWheelTarget::Both.label(),
                        );
                        ui.selectable_value(
                            &mut settings.brush_wheel_target,
                            BrushWheelTarget::Left,
                            BrushWheelTarget::Left.label(),
                        );
                        ui.selectable_value(
                            &mut settings.brush_wheel_target,
                            BrushWheelTarget::Right,
                            BrushWheelTarget::Right.label(),
                        );
                    });
            });

            ui.separator();
            ui.heading("Interfaz");
            let scale_response = ui.add(
                egui::Slider::new(&mut settings.ui_scale, 0.75..=1.5).text("Escala de interfaz"),
            );
            let enter_pressed = ui.input(|input| input.key_pressed(egui::Key::Enter));
            if ui_scale_commit_triggered(
                scale_response.drag_stopped(),
                scale_response.lost_focus(),
                scale_response.has_focus(),
                enter_pressed,
            ) {
                settings.applied_ui_scale = settings.ui_scale;
            }
            app_checkbox(
                ui,
                &mut settings.crosshair_cursor,
                "Usar cursor en cruz sobre el lienzo",
            );

            ui.separator();
            if ui.button("Restaurar ajustes predeterminados").clicked() {
                restore_all_settings(settings);
            }
        });
        *settings != previous_settings
    }

    pub(super) fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_snapshot().show_settings {
            return;
        }

        let mut is_open = true;
        let settings = Arc::clone(&self.settings);
        egui::Window::new("Ajustes de PixelPro")
            .id(egui::Id::new("settings-window"))
            .open(&mut is_open)
            .default_pos(ctx.available_rect().center() - Vec2::new(280.0, 310.0))
            .default_size(Vec2::new(560.0, 620.0))
            .min_size(Vec2::new(400.0, 360.0))
            .movable(true)
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| {
                let mut settings = settings.lock().expect("estado de ajustes bloqueado");
                let changed = Self::settings_contents(ui, &mut settings);
                ctx.set_zoom_factor(settings.applied_ui_scale);
                if changed {
                    ctx.request_repaint();
                }
            });
        self.settings
            .lock()
            .expect("estado de ajustes bloqueado")
            .show_settings = is_open;
    }
}
