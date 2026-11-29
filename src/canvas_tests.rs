use super::*;

#[test]
fn switching_drawings_restores_canvas_history_and_dirty_state() {
    let mut app = PixelEditorApp::default();
    let color = Rgba::new(240, 40, 30, 255);
    app.project.begin_edit(&mut app.history);
    app.project.set_pixel(2, 3, color);
    app.dirty = true;

    app.open_document_tab(
        PixelProject::new(16, 8).unwrap(),
        String::new(),
        "Nuevo dibujo".to_owned(),
    );
    assert_eq!((app.project.width, app.project.height), (16, 8));
    assert_eq!(app.project.pixel(2, 3), Rgba::TRANSPARENT);

    app.switch_document(0);
    assert_eq!((app.project.width, app.project.height), (64, 64));
    assert_eq!(app.project.pixel(2, 3), color);
    assert!(app.dirty);
    assert!(app.project.undo(&mut app.history));
    assert_eq!(app.project.pixel(2, 3), Rgba::TRANSPARENT);
    assert!(app.project.redo(&mut app.history));
    assert_eq!(app.project.pixel(2, 3), color);

    app.switch_document(1);
    assert_eq!((app.project.width, app.project.height), (16, 8));
    assert_eq!(app.project.pixel(2, 3), Rgba::TRANSPARENT);
}

#[test]
fn restoring_all_settings_keeps_the_settings_window_open() {
    let mut settings = EditorSettings {
        show_settings: true,
        ui_scale: 1.4,
        ..EditorSettings::default()
    };

    restore_all_settings(&mut settings);

    assert!(settings.show_settings);
    assert_eq!(settings.ui_scale, EditorSettings::default().ui_scale);
    assert!(settings.onion_settings_changed);
}

#[test]
fn canvas_can_pan_with_middle_button_or_space_and_primary_drag() {
    assert!(canvas_pan_gesture_active(true, false, false));
    assert!(canvas_pan_gesture_active(false, true, true));
    assert!(!canvas_pan_gesture_active(false, true, false));
    assert!(!canvas_pan_gesture_active(false, false, true));
}

#[test]
fn fit_margin_shrinks_for_small_viewports() {
    assert_eq!(canvas_fit_margin(Vec2::new(1_440.0, 920.0)), 32.0);
    assert_eq!(canvas_fit_margin(Vec2::new(100.0, 80.0)), 4.0);
    assert!(canvas_fit_margin(Vec2::new(320.0, 240.0)) < 32.0);
}

#[test]
fn brush_interaction_reaches_outside_canvas_and_stays_inside_viewport() {
    let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::splat(200.0));
    let canvas = Rect::from_min_size(Pos2::new(50.0, 50.0), Vec2::splat(100.0));
    let interaction = canvas_interaction_rect(canvas, viewport, 4, 10.0);

    assert!(interaction.contains(Pos2::new(45.0, 100.0)));
    assert!(interaction.contains(Pos2::new(150.0, 100.0)));
    assert!(!interaction.contains(Pos2::new(-1.0, 100.0)));
    assert!(!interaction.contains(Pos2::new(201.0, 100.0)));
}

#[test]
fn canvas_only_processes_pointer_input_when_uncovered() {
    let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::splat(100.0));
    let pointer = Some(Pos2::new(50.0, 50.0));

    assert_eq!(
        canvas_pointer_is_active(pointer, viewport, true, false),
        pointer
    );
    assert_eq!(
        canvas_pointer_is_active(pointer, viewport, false, false),
        None
    );
    assert_eq!(
        canvas_pointer_is_active(pointer, viewport, false, true),
        pointer
    );
    assert_eq!(
        canvas_pointer_is_active(Some(Pos2::new(101.0, 50.0)), viewport, true, false),
        None
    );
}

#[test]
fn settings_window_blocks_canvas_wheel_hit_test() {
    let context = egui::Context::default();
    let pointer = Pos2::new(100.0, 100.0);
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::splat(400.0));
    let mut canvas_contains_pointer = true;

    for _ in 0..2 {
        let _ = context.run(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(pointer),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: Vec2::new(0.0, 120.0),
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let (_, response) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
                    canvas_contains_pointer = response.contains_pointer();
                });
                egui::Window::new("Ajustes")
                    .fixed_pos(Pos2::new(25.0, 25.0))
                    .fixed_size(Vec2::splat(180.0))
                    .show(ctx, |ui| {
                        ui.label("Ajustes de PixelPro");
                    });
            },
        );
    }

    assert!(!canvas_contains_pointer);
}

#[test]
fn pointer_coordinates_can_be_outside_canvas() {
    let canvas = Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::splat(100.0));

    assert_eq!(
        canvas_pixel_from_pointer(Pos2::new(9.0, 19.0), canvas, 10.0),
        (-1, -1)
    );
}

#[test]
fn brush_stroke_started_outside_canvas_continues_when_entering() {
    let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::splat(200.0));
    let canvas = Rect::from_min_size(Pos2::new(50.0, 50.0), Vec2::splat(100.0));
    let interaction = canvas_interaction_rect(canvas, viewport, 1, 10.0);
    let outside_canvas = Pos2::new(5.0, 100.0);

    assert!(viewport.contains(outside_canvas));
    assert!(!interaction.contains(outside_canvas));
    assert_eq!(
        brush_pixel_at_pointer(Some(outside_canvas), viewport, canvas, 10.0),
        Some((-5, 5))
    );
    assert_eq!(
        brush_pixel_at_pointer(Some(Pos2::new(51.0, 100.0)), viewport, canvas, 10.0),
        Some((0, 5))
    );
    assert!(should_continue_stroke(Some(Tool::Pencil), true, false));
    assert!(should_continue_stroke(Some(Tool::Eraser), true, false));
    assert!(!should_continue_stroke(Some(Tool::Pencil), false, true));
    assert!(!should_continue_stroke(Some(Tool::Line), true, false));
}

#[test]
fn held_brush_button_starts_a_stroke_when_pointer_enters_canvas_area() {
    assert_eq!(
        pending_brush_button(None, true, false, Tool::Pencil, Tool::Eraser),
        Some(egui::PointerButton::Primary)
    );
    assert_eq!(
        pending_brush_button(None, false, true, Tool::Pencil, Tool::Eraser),
        Some(egui::PointerButton::Secondary)
    );
    assert_eq!(
        pending_brush_button(
            Some(egui::PointerButton::Primary),
            true,
            false,
            Tool::Pencil,
            Tool::Eraser
        ),
        None
    );
    assert_eq!(
        pending_brush_button(None, true, false, Tool::Fill, Tool::Eraser),
        None
    );
}

#[test]
fn brush_cursor_contrasts_with_the_hovered_pixel_only_at_one_pixel_size() {
    let hovered_color = Some(Rgba::new(240, 40, 30, 255));
    assert_eq!(
        brush_preview_outline_color(1, hovered_color),
        Color32::from_rgb(15, 215, 225)
    );
    assert_eq!(
        brush_preview_outline_color(1, Some(Rgba::TRANSPARENT)),
        Color32::WHITE
    );
    assert_eq!(brush_preview_outline_color(1, None), Color32::WHITE);
    assert_eq!(
        brush_preview_outline_color(2, hovered_color),
        Color32::WHITE
    );
}

#[test]
fn ctrl_scroll_accumulates_partial_events_into_brush_size_steps() {
    assert_eq!(accumulate_brush_scroll(0.0, 10.0), (0, 10.0));
    assert_eq!(accumulate_brush_scroll(10.0, 30.0), (1, 0.0));
    assert_eq!(accumulate_brush_scroll(0.0, -40.0), (-1, 0.0));
    assert_eq!(
        normalized_brush_wheel_delta(egui::MouseWheelUnit::Line, 3.0),
        40.0
    );
    assert_eq!(
        normalized_brush_wheel_delta(egui::MouseWheelUnit::Point, 120.0),
        40.0
    );
    assert_eq!(
        normalized_brush_wheel_delta(egui::MouseWheelUnit::Point, -10.0),
        -10.0
    );
    assert_eq!(adjust_brush_size_by_steps(1, 1), 2);
    assert_eq!(adjust_brush_size_by_steps(2, -1), 1);
    assert_eq!(adjust_brush_size_by_steps(31, 1), 32);
    assert_eq!(adjust_brush_size_by_steps(100, 1), 101);
    assert_eq!(adjust_brush_size_by_steps(100, -1), 99);
    assert_eq!(adjust_brush_size_by_steps(1, -1), 1);
    assert_eq!(adjust_brush_size_by_steps(usize::MAX, 1), usize::MAX);
}

#[test]
fn ctrl_wheel_reads_modifier_from_the_wheel_event() {
    let event = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, 120.0),
        modifiers: egui::Modifiers::CTRL,
    };
    assert_eq!(
        canvas_wheel_input(&[event], false),
        CanvasWheelInput {
            zoom_delta: 0.0,
            brush_delta: BRUSH_SCROLL_STEP,
        }
    );

    let event_with_ctrl_state = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: Vec2::new(0.0, 3.0),
        modifiers: egui::Modifiers::NONE,
    };
    assert_eq!(
        canvas_wheel_input(&[event_with_ctrl_state], true),
        CanvasWheelInput {
            zoom_delta: 0.0,
            brush_delta: BRUSH_SCROLL_STEP,
        }
    );
}

#[test]
fn normal_wheel_respects_event_units() {
    let point_event = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, 120.0),
        modifiers: egui::Modifiers::NONE,
    };
    assert_eq!(
        canvas_wheel_input(&[point_event], false),
        CanvasWheelInput {
            zoom_delta: 120.0,
            brush_delta: 0.0,
        }
    );

    let line_event = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: Vec2::new(0.0, 3.0),
        modifiers: egui::Modifiers::NONE,
    };
    assert_eq!(
        canvas_wheel_input(&[line_event], false),
        CanvasWheelInput {
            zoom_delta: 120.0,
            brush_delta: 0.0,
        }
    );
}

#[test]
fn no_wheel_event_produces_no_canvas_wheel_input() {
    assert_eq!(canvas_wheel_input(&[], true), CanvasWheelInput::default());
}

#[test]
fn mouse_buttons_assign_tools_independently() {
    let app = PixelEditorApp::default();
    assert_eq!(app.left_tool, Tool::Pencil);
    assert_eq!(app.right_tool, Tool::Eraser);

    let mut left_tool = Tool::Pencil;
    let mut right_tool = Tool::Eraser;

    assign_tool_to_button(
        &mut left_tool,
        &mut right_tool,
        Tool::Fill,
        egui::PointerButton::Primary,
    );
    assert_eq!(left_tool, Tool::Fill);
    assert_eq!(right_tool, Tool::Eraser);

    assign_tool_to_button(
        &mut left_tool,
        &mut right_tool,
        Tool::Picker,
        egui::PointerButton::Secondary,
    );
    assert_eq!(left_tool, Tool::Fill);
    assert_eq!(right_tool, Tool::Picker);
}

#[test]
fn quick_middle_click_requires_a_short_stationary_press() {
    assert!(is_quick_middle_click(Duration::from_millis(100), 0.0));
    assert!(is_quick_middle_click(Duration::from_millis(250), 4.0));
    assert!(!is_quick_middle_click(Duration::from_millis(251), 0.0));
    assert!(!is_quick_middle_click(Duration::from_millis(100), 4.1));
}

#[test]
fn eyedropper_samples_the_visible_composite() {
    let mut app = PixelEditorApp::default();
    let visible_color = Rgba::new(35, 125, 210, 255);
    app.project.set_pixel(0, 0, visible_color);
    app.project.add_layer(&mut app.history);
    assert_eq!(app.project.pixel(0, 0), Rgba::TRANSPARENT);

    app.pick_color_at((0, 0));

    assert_eq!(
        app.color,
        Color32::from_rgba_unmultiplied(35, 125, 210, 255)
    );
}

#[test]
fn checkerboard_is_averaged_only_when_tiles_are_too_small() {
    assert!(checkerboard_needs_downsampling(0.5, 1));
    assert!(!checkerboard_needs_downsampling(1.0, 2));
    assert_eq!(
        checkerboard_average(
            Color32::from_rgb(151, 151, 151),
            Color32::from_rgb(111, 111, 111)
        ),
        Color32::from_rgb(131, 131, 131)
    );
}

#[test]
fn checkerboard_texture_uses_a_repeating_two_by_two_pattern() {
    let light = Color32::from_rgb(151, 151, 151);
    let dark = Color32::from_rgb(111, 111, 111);
    let image = checkerboard_image(light, dark);

    assert_eq!(image.size, [2, 2]);
    assert_eq!(image.pixels, vec![light, dark, dark, light]);
    assert_eq!(
        checkerboard_uv(
            Rect::from_min_size(Pos2::ZERO, Vec2::new(10.0, 8.0)),
            1.0,
            1,
        ),
        Rect::from_min_max(Pos2::ZERO, Pos2::new(5.0, 4.0))
    );
}

#[test]
fn checkerboard_uv_keeps_checker_size_stable_when_zooming() {
    let zoomed_canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(40.0, 32.0));

    assert_eq!(
        checkerboard_uv(zoomed_canvas, 4.0, 1),
        Rect::from_min_max(Pos2::ZERO, Pos2::new(5.0, 4.0))
    );
}

#[test]
fn brush_texture_damage_is_limited_to_the_clipped_brush_path() {
    assert_eq!(
        brush_damage_region((0, 0), (2, 1), 3, 4, 4),
        Some(Region::new(0, 0, 4, 3))
    );
    assert_eq!(brush_damage_region((-20, 0), (-10, 1), 1, 4, 4), None);
    assert_eq!(
        merge_regions(Region::new(1, 1, 1, 1), Region::new(3, 2, 2, 2)),
        Region::new(1, 1, 4, 3)
    );
}
