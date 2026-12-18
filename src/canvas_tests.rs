use super::*;

#[test]
fn freehand_selection_is_applied_when_pointer_is_released() {
    let mut app = PixelEditorApp::default();
    app.left_tool = Tool::Select;
    app.selection_mode = SelectionMode::Freehand;
    app.zoom = 4.0;
    app.fit_canvas_requested = false;

    let context = egui::Context::default();
    let screen_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
    let points = [
        Pos2::new(400.0, 300.0),
        Pos2::new(440.0, 300.0),
        Pos2::new(440.0, 340.0),
        Pos2::new(400.0, 340.0),
    ];
    let run_frame = |app: &mut PixelEditorApp, events| {
        let _ = context.run(
            egui::RawInput {
                screen_rect: Some(screen_rect),
                events,
                ..Default::default()
            },
            |context| {
                egui::CentralPanel::default().show(context, |ui| app.canvas_ui(ui, context));
            },
        );
    };

    run_frame(&mut app, vec![egui::Event::PointerMoved(points[0])]);
    run_frame(
        &mut app,
        vec![egui::Event::PointerButton {
            pos: points[0],
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::default(),
        }],
    );
    assert_eq!(app.stroke_button, Some(egui::PointerButton::Primary));
    assert_eq!(app.stroke_tool, Some(Tool::Select));
    for point in points.iter().copied().skip(1) {
        run_frame(&mut app, vec![egui::Event::PointerMoved(point)]);
    }
    assert!(app.selection_path.len() >= 4);
    run_frame(
        &mut app,
        vec![egui::Event::PointerButton {
            pos: points[0],
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::default(),
        }],
    );

    let selection = app
        .selection
        .as_ref()
        .expect("the lasso must be applied on release");
    assert!(selection.contains(37, 37));
    assert!(!selection.contains(47, 37));
    assert!(app.selection_path.is_empty());
    assert!(app.stroke_button.is_none());
}

#[test]
fn stroke_finishes_when_button_state_drops_without_release_event() {
    assert!(stroke_release_detected(false, false, false));
    assert!(!stroke_release_detected(true, false, false));
    assert!(stroke_release_detected(true, true, false));
    assert!(stroke_release_detected(true, false, true));
}

#[test]
fn selection_bounds_preview_is_only_active_while_selecting() {
    assert!(canvas::selection_drag_active(
        Some(Tool::Select),
        Some(egui::PointerButton::Primary),
        true,
        false,
    ));
    assert!(!canvas::selection_drag_active(
        Some(Tool::Select),
        Some(egui::PointerButton::Primary),
        false,
        false,
    ));
    assert!(!canvas::selection_drag_active(
        Some(Tool::Pencil),
        Some(egui::PointerButton::Primary),
        true,
        false,
    ));
}

#[test]
fn grid_line_indices_are_limited_to_the_visible_canvas_area() {
    let visible_pixels: Vec<_> =
        canvas::visible_grid_line_indices(-500.0, 100.0, 200.0, 10.0, 100, 1).collect();
    let visible_tiles: Vec<_> =
        canvas::visible_grid_line_indices(-500.0, 100.0, 200.0, 10.0, 100, 16).collect();
    let outside_canvas: Vec<_> =
        canvas::visible_grid_line_indices(0.0, 2_000.0, 2_100.0, 10.0, 100, 1).collect();

    assert_eq!(visible_pixels, (60..=70).collect::<Vec<_>>());
    assert_eq!(visible_tiles, vec![64]);
    assert!(outside_canvas.is_empty());
}

#[test]
fn drawing_and_fill_stay_inside_an_irregular_selection_mask() {
    let mut app = PixelEditorApp::default();
    app.selection = Some(
        SelectionMask::from_drag(
            app.project.width,
            app.project.height,
            (2, 2),
            (6, 6),
            SelectionMode::Freehand,
            &[(2, 2), (6, 2), (4, 6)],
        )
        .unwrap(),
    );
    app.color = Color32::from_rgb(240, 20, 10);
    assert!(app.paint_pixel(Tool::Pencil, (3, 3)));
    assert_eq!(app.project.pixel(3, 3), Rgba::new(240, 20, 10, 255));
    assert_eq!(app.project.pixel(5, 3), Rgba::TRANSPARENT);

    app.color = Color32::from_rgb(20, 40, 240);
    assert!(app.paint_pixel(Tool::Fill, (3, 3)));
    assert_eq!(app.project.pixel(3, 3), Rgba::new(20, 40, 240, 255));
    assert_eq!(app.project.pixel(5, 3), Rgba::TRANSPARENT);
}

#[test]
fn an_empty_selection_blocks_edits_and_inverting_it_selects_the_canvas() {
    let mut app = PixelEditorApp::default();
    let full = SelectionMask::full(app.project.width, app.project.height);
    app.selection = SelectionMask::combine(Some(&full), full.clone(), SelectionOperation::Subtract);

    assert!(app.selection_is_empty());
    assert!(!app.paint_pixel(Tool::Fill, (0, 0)));
    assert_eq!(app.project.pixel(0, 0), Rgba::TRANSPARENT);

    app.invert_selection();
    assert!(app.pixel_is_selected(0, 0));
}

#[test]
fn ctrl_v_starts_a_preview_after_reading_the_keyboard_event() {
    let mut app = PixelEditorApp::default();
    let pixels = vec![Rgba::new(220, 40, 30, 255)];
    app.clipboard = Some(Arc::new(PixelBuffer {
        width: 1,
        height: 1,
        pixels,
    }));
    let context = egui::Context::default();
    let modifiers = egui::Modifiers {
        ctrl: true,
        command: true,
        ..Default::default()
    };
    let _ = context.run(
        egui::RawInput {
            modifiers,
            events: vec![egui::Event::Key {
                key: egui::Key::V,
                physical_key: Some(egui::Key::V),
                pressed: true,
                repeat: false,
                modifiers,
            }],
            ..Default::default()
        },
        |context| {
            let mut paste_requested = false;
            context.input(|input| paste_requested = paste_shortcut_pressed(input));
            if paste_requested {
                app.start_paste_preview(context);
            }
        },
    );

    let preview = app
        .paste_preview
        .as_ref()
        .expect("Ctrl+V creates the paste preview");
    assert_eq!((preview.width, preview.height), (1.0, 1.0));
    assert!(Arc::ptr_eq(
        &app.clipboard.as_ref().unwrap(),
        &preview.buffer,
    ));
}

#[test]
fn copied_selection_trims_transparent_pixels_and_tracks_the_trimmed_origin() {
    let mut app = PixelEditorApp::default();
    app.selection = Some(SelectionMask::from_region(64, 64, Region::new(2, 3, 6, 5)).unwrap());
    let red = Rgba::new(240, 20, 10, 255);
    let blue = Rgba::new(20, 40, 240, 255);
    app.project.set_pixel(3, 4, red);
    app.project.set_pixel(6, 6, blue);

    app.copy_selection(false);

    let clipboard = app.clipboard.as_ref().unwrap();
    assert_eq!((clipboard.width, clipboard.height), (4, 3));
    assert_eq!(clipboard.pixels[0], red);
    assert_eq!(clipboard.pixels[11], blue);
    assert_eq!(app.clipboard_origin, Some((3, 4)));
}

#[test]
fn copying_a_selection_clears_the_active_selection() {
    let mut app = PixelEditorApp::default();
    app.selection = Some(SelectionMask::from_region(64, 64, Region::new(2, 3, 3, 2)).unwrap());
    app.project.set_pixel(2, 3, Rgba::new(240, 20, 10, 255));

    app.copy_selection(false);

    assert!(app.selection.is_none());
    assert_eq!(app.status, "Selection copied");
}

#[test]
fn cutting_a_selection_clears_the_active_selection_after_removing_its_pixels() {
    let mut app = PixelEditorApp::default();
    app.selection = Some(SelectionMask::from_region(64, 64, Region::new(2, 3, 3, 2)).unwrap());
    let red = Rgba::new(240, 20, 10, 255);
    app.project.set_pixel(2, 3, red);

    app.copy_selection(true);

    assert!(app.selection.is_none());
    assert_eq!(app.project.pixel(2, 3), Rgba::TRANSPARENT);
    assert_eq!(app.clipboard.as_ref().unwrap().pixels[0], red);
}

#[test]
fn paste_preview_only_commits_pixels_inside_the_active_selection() {
    let mut app = PixelEditorApp::default();
    app.selection = Some(SelectionMask::from_region(64, 64, Region::new(2, 2, 1, 1)).unwrap());
    app.clipboard = Some(Arc::new(PixelBuffer {
        width: 3,
        height: 3,
        pixels: vec![Rgba::new(240, 20, 10, 255); 9],
    }));
    app.start_paste_preview(&egui::Context::default());
    let preview = app.paste_preview.as_mut().unwrap();
    preview.x = 1.0;
    preview.y = 1.0;

    app.commit_paste_preview();

    assert_eq!(app.project.pixel(1, 1), Rgba::TRANSPARENT);
    assert_eq!(app.project.pixel(2, 2), Rgba::new(240, 20, 10, 255));
    assert_eq!(app.project.pixel(3, 3), Rgba::TRANSPARENT);
}

#[test]
fn paste_preview_can_be_committed_partly_above_and_left_of_the_canvas() {
    let mut app = PixelEditorApp::default();
    app.clipboard = Some(Arc::new(PixelBuffer {
        width: 2,
        height: 2,
        pixels: vec![
            Rgba::new(10, 20, 30, 255),
            Rgba::new(40, 50, 60, 255),
            Rgba::new(70, 80, 90, 255),
            Rgba::new(100, 110, 120, 255),
        ],
    }));
    app.start_paste_preview(&egui::Context::default());
    let preview = app.paste_preview.as_mut().unwrap();
    preview.x = -1.0;
    preview.y = -1.0;

    app.commit_paste_preview();

    assert_eq!(app.project.pixel(0, 0), Rgba::new(100, 110, 120, 255));
}

#[test]
fn circle_selection_keeps_its_shape_when_dragged_past_the_canvas_edge() {
    let selection =
        SelectionMask::from_drag(10, 10, (7, 3), (13, 9), SelectionMode::Circle, &[]).unwrap();

    assert!(selection.contains(9, 3));
    assert!(!selection.contains(7, 3));
}

#[test]
fn paste_resize_is_uniform_when_ctrl_is_held() {
    let (x, y, width, height) = resize_paste_preview(
        10.0,
        20.0,
        8.0,
        6.0,
        0.0,
        PasteCorner::BottomRight,
        Vec2::new(4.0, 0.0),
        true,
        64.0,
        64.0,
    );

    assert_eq!((x, y, width, height), (10.0, 20.0, 11.0, 8.0));
    assert!((width / height - 8.0 / 6.0).abs() < 0.1);
}

#[test]
fn paste_resize_is_free_when_ctrl_is_not_held() {
    let (x, y, width, height) = resize_paste_preview(
        10.0,
        20.0,
        8.0,
        6.0,
        0.0,
        PasteCorner::BottomRight,
        Vec2::new(4.0, 0.0),
        false,
        64.0,
        64.0,
    );

    assert_eq!((x, y, width, height), (10.0, 20.0, 12.0, 6.0));
}

#[test]
fn paste_resize_keeps_the_opposite_corner_fixed_after_rotation() {
    let resized = resize_paste_preview(
        10.0,
        20.0,
        8.0,
        4.0,
        std::f32::consts::FRAC_PI_2,
        PasteCorner::BottomRight,
        Vec2::new(4.0, 2.0),
        true,
        64.0,
        64.0,
    );

    assert_eq!(resized, (7.0, 21.0, 12.0, 6.0));
}

#[test]
fn paste_resize_keeps_the_opposite_corner_fixed_at_arbitrary_rotation() {
    let rotation = std::f32::consts::FRAC_PI_4;
    let corner = PasteCorner::BottomRight;
    let (direction_x, direction_y) = corner.directions();
    let original_center = Vec2::new(14.0, 22.0);
    let anchor = original_center
        + rotate_paste_vector(Vec2::new(-direction_x * 4.0, -direction_y * 2.0), rotation);

    let (x, y, width, height) = resize_paste_preview(
        10.0,
        20.0,
        8.0,
        4.0,
        rotation,
        corner,
        Vec2::new(4.0, 2.0),
        true,
        64.0,
        64.0,
    );
    let resized_anchor = Vec2::new(x + width * 0.5, y + height * 0.5)
        + rotate_paste_vector(
            Vec2::new(-direction_x * width * 0.5, -direction_y * height * 0.5),
            rotation,
        );

    assert!((resized_anchor - anchor).length() < 1e-5);
}

#[test]
fn paste_preview_positions_snap_to_whole_pixels_during_interaction() {
    assert_eq!(snap_paste_position(4.49), 4.0);
    assert_eq!(snap_paste_position(-2.6), -3.0);
}

#[test]
fn paste_rotation_uses_the_short_delta_across_the_angle_wrap() {
    let start = std::f32::consts::PI - 0.1;
    let current = -std::f32::consts::PI + 0.1;

    assert!((paste_rotation_delta(start, current) - 0.2).abs() < 1e-5);
    assert!((paste_rotation_delta(current, start) + 0.2).abs() < 1e-5);
}

#[test]
fn paste_rotation_accumulates_a_full_turn_across_angle_wraps() {
    let angles = [2.8, -2.8, -1.5, 0.0, 1.5, 2.8];
    let rotation: f32 = angles
        .windows(2)
        .map(|pair| paste_rotation_delta(pair[0], pair[1]))
        .sum();

    assert!((rotation - std::f32::consts::TAU).abs() < 1e-5);
}

#[test]
fn rotated_paste_transform_keeps_the_output_pixel_origin_aligned() {
    let (x, y) = snapped_paste_transform(10.0, 20.0, 8.0, 4.0, std::f32::consts::FRAC_PI_4);
    let (output_width, output_height) =
        rotated_pixel_dimensions(8, 4, std::f32::consts::FRAC_PI_4).unwrap();
    let origin_x = x + 4.0 - output_width as f32 * 0.5;
    let origin_y = y + 2.0 - output_height as f32 * 0.5;

    assert_eq!(origin_x.fract(), 0.0);
    assert_eq!(origin_y.fract(), 0.0);
}

#[test]
fn paste_resize_uses_nearest_neighbor_pixel_centers() {
    let red = Rgba::new(240, 20, 10, 255);
    let blue = Rgba::new(20, 40, 240, 255);
    let resized = resize_pixel_buffer(
        &PixelBuffer {
            width: 2,
            height: 1,
            pixels: vec![red, blue],
        },
        3,
        1,
    )
    .unwrap();

    assert_eq!(resized.pixels, vec![red, blue, blue]);
}

#[test]
fn paste_preview_and_commit_share_the_same_rasterized_transform() {
    let red = Rgba::new(240, 20, 10, 255);
    let blue = Rgba::new(20, 40, 240, 255);
    let mut app = PixelEditorApp::default();
    app.clipboard = Some(Arc::new(PixelBuffer {
        width: 2,
        height: 1,
        pixels: vec![red, blue],
    }));
    let context = egui::Context::default();
    app.start_paste_preview(&context);
    let preview = app.paste_preview.as_mut().unwrap();
    preview.x = 10.0;
    preview.y = 10.0;
    preview.width = 3.0;
    preview.height = 1.0;
    preview.rotation = std::f32::consts::FRAC_PI_2;

    app.refresh_paste_preview_texture(&context);

    let expected = transform_paste_buffer(
        app.paste_preview.as_ref().unwrap().buffer.as_ref(),
        3,
        1,
        std::f32::consts::FRAC_PI_2,
    )
    .unwrap();
    let preview = app.paste_preview.as_ref().unwrap();
    assert_eq!(preview.texture_size, [expected.width, expected.height]);
    assert_eq!(preview.rendered_rotation, preview.rotation);
    assert_eq!(
        pixel_buffer_color_image(&expected).pixels,
        vec![
            Color32::from_rgba_unmultiplied(240, 20, 10, 255),
            Color32::from_rgba_unmultiplied(20, 40, 240, 255),
            Color32::from_rgba_unmultiplied(20, 40, 240, 255),
        ]
    );

    app.commit_paste_preview();

    for (index, color) in expected.pixels.iter().enumerate() {
        assert_eq!(app.project.pixel(11, 9 + index), *color);
    }
}

#[test]
fn paste_preview_rotation_transforms_pixels_and_keeps_transparent_holes() {
    let red = Rgba::new(240, 20, 10, 255);
    let blue = Rgba::new(20, 40, 240, 255);
    let rotated = rotate_pixel_buffer(
        PixelBuffer {
            width: 2,
            height: 1,
            pixels: vec![red, blue],
        },
        std::f32::consts::FRAC_PI_2,
    )
    .unwrap();

    assert_eq!((rotated.width, rotated.height), (1, 2));
    assert_eq!(rotated.pixels, vec![red, blue]);
}

#[test]
fn pasting_transparent_pixels_does_not_erase_existing_canvas_pixels() {
    let mut app = PixelEditorApp::default();
    let existing = Rgba::new(10, 20, 30, 255);
    app.project.set_pixel(1, 0, existing);
    app.clipboard = Some(Arc::new(PixelBuffer {
        width: 2,
        height: 1,
        pixels: vec![Rgba::new(200, 30, 20, 255), Rgba::TRANSPARENT],
    }));
    app.start_paste_preview(&egui::Context::default());
    let preview = app.paste_preview.as_mut().unwrap();
    preview.x = 0.0;
    preview.y = 0.0;

    app.commit_paste_preview();

    assert_eq!(app.project.pixel(0, 0), Rgba::new(200, 30, 20, 255));
    assert_eq!(app.project.pixel(1, 0), existing);
    assert_eq!(app.project.pixel(2, 0), Rgba::TRANSPARENT);
}

fn run_canvas_input_frame(
    context: &egui::Context,
    app: &mut PixelEditorApp,
    events: Vec<egui::Event>,
) {
    let _ = context.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::splat(400.0))),
            events,
            ..Default::default()
        },
        |context| {
            egui::CentralPanel::default().show(context, |ui| app.canvas_ui(ui, context));
        },
    );
}

fn pointer_button_event(position: Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos: position,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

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
        "New drawing".to_owned(),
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
fn renaming_a_layer_updates_its_name_and_can_be_undone() {
    let mut app = PixelEditorApp::default();
    app.start_rename(RenameTarget::Layer(0), "Layer 1");
    app.rename_buffer = "  Background  ".to_owned();

    app.finish_rename(false);

    assert_eq!(app.project.layers[0].name, "Background");
    assert!(app.dirty);
    assert!(app.project.undo(&mut app.history));
    assert_eq!(app.project.layers[0].name, "Layer 1");
}

#[test]
fn renaming_an_inactive_document_marks_that_tab_dirty() {
    let mut app = PixelEditorApp::default();
    app.open_document_tab(
        PixelProject::new(16, 8).unwrap(),
        String::new(),
        "New drawing".to_owned(),
    );
    app.start_rename(RenameTarget::Document(0), "Untitled");
    app.rename_buffer = "Main drawing".to_owned();

    app.finish_rename(false);

    assert_eq!(app.documents[0].project.name, "Main drawing");
    assert!(app.documents[0].dirty);
    assert!(!app.dirty);
}

#[test]
fn switching_drawings_preserves_each_canvas_zoom() {
    let mut app = PixelEditorApp::default();
    app.documents[0].view_initialized = true;
    app.zoom = 12.0;
    app.open_document_tab(
        PixelProject::new(16, 8).unwrap(),
        String::new(),
        "New drawing".to_owned(),
    );
    app.documents[1].view_initialized = true;
    app.zoom = 3.5;

    app.switch_document(0);
    assert_eq!(app.zoom, 12.0);
    assert!(!app.fit_canvas_requested);

    app.switch_document(1);
    assert_eq!(app.zoom, 3.5);
    assert!(!app.fit_canvas_requested);
}

#[test]
fn tab_drag_direction_uses_total_pointer_displacement() {
    let start = Pos2::new(100.0, 100.0);

    assert!(is_horizontal_tab_drag(start, Pos2::new(124.0, 105.0)));
    assert!(!is_horizontal_tab_drag(start, Pos2::new(105.0, 124.0)));
}

#[test]
fn tab_drag_can_reorder_only_horizontally_inside_the_tab_bar() {
    let area = Rect::from_min_max(Pos2::new(20.0, 80.0), Pos2::new(320.0, 120.0));
    let start = Pos2::new(60.0, 100.0);

    assert!(can_reorder_tab_drag(start, Pos2::new(100.0, 104.0), area));
    assert!(!can_reorder_tab_drag(start, Pos2::new(100.0, 125.0), area));
    assert!(!can_reorder_tab_drag(start, Pos2::new(330.0, 100.0), area));
}

#[test]
fn tab_insertion_slots_and_guides_match_the_tab_gaps() {
    let tabs = [
        Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(100.0, 32.0)),
        Rect::from_min_max(Pos2::new(100.0, 0.0), Pos2::new(190.0, 32.0)),
        Rect::from_min_max(Pos2::new(200.0, 0.0), Pos2::new(290.0, 32.0)),
    ];
    let area = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(300.0, 32.0));

    assert_eq!(
        tab_insertion_slot(&tabs, Pos2::new(160.0, 16.0), 160.0, area),
        Some(2)
    );
    assert_eq!(
        tab_insertion_slot(&tabs, Pos2::new(160.0, 40.0), 160.0, area),
        None
    );
    assert_eq!(
        tab_insertion_slot(&tabs, Pos2::new(320.0, 16.0), 320.0, area),
        None
    );
    assert_eq!(tab_insertion_line(&tabs, 0), Some(0.0));
    assert_eq!(tab_insertion_line(&tabs, 2), Some(195.0));
    assert_eq!(tab_insertion_line(&tabs, 3), Some(290.0));
    assert_eq!(tab_insertion_line(&tabs, 4), None);
}

#[test]
fn tab_insertion_slots_map_to_final_document_indices() {
    let tabs = [
        Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(100.0, 32.0)),
        Rect::from_min_max(Pos2::new(100.0, 0.0), Pos2::new(190.0, 32.0)),
        Rect::from_min_max(Pos2::new(200.0, 0.0), Pos2::new(290.0, 32.0)),
    ];

    assert_eq!(tab_reorder_target(&tabs, 0, 2), Some(1));
    assert_eq!(tab_reorder_target(&tabs, 0, 3), Some(2));
    assert_eq!(tab_reorder_target(&tabs, 2, 1), Some(1));
    assert_eq!(tab_reorder_target(&tabs, 2, 0), Some(0));
    assert_eq!(tab_reorder_target(&tabs, 1, 1), Some(1));
    assert_eq!(tab_reorder_target(&tabs, 3, 0), None);
    assert_eq!(tab_reorder_target(&tabs, 0, 4), None);
}

#[test]
fn tab_close_hover_background_is_centered_on_the_close_glyph() {
    let tab = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(100.0, 32.0));
    let hover = tab_close_hover_rect(tab);

    assert_eq!(hover.center(), Pos2::new(88.0, 16.0));
    assert_eq!(hover.min, Pos2::new(79.0, 3.0));
    assert_eq!(hover.max, Pos2::new(97.0, 29.0));
}

#[test]
fn creating_canvas_replaces_an_untouched_blank_document() {
    let mut app = PixelEditorApp::default();

    app.create_new_canvas(32, 16);

    assert_eq!(app.documents.len(), 1);
    assert_eq!(app.active_document, 0);
    assert_eq!((app.project.width, app.project.height), (32, 16));
    assert_eq!(
        (
            app.documents[0].project.width,
            app.documents[0].project.height
        ),
        (32, 16)
    );
}

#[test]
fn creating_canvas_keeps_a_tab_after_the_current_document_changes() {
    let mut app = PixelEditorApp::default();
    app.project.begin_edit(&mut app.history);
    app.project.set_pixel(1, 1, Rgba::new(240, 40, 30, 255));
    app.mark_changed();

    app.create_new_canvas(32, 16);

    assert_eq!(app.documents.len(), 2);
    assert_eq!(app.active_document, 1);
    assert_eq!((app.project.width, app.project.height), (32, 16));
    assert!(app.documents[0].dirty);
}

#[test]
fn closing_an_unsaved_document_requests_confirmation() {
    let mut app = PixelEditorApp::default();
    app.mark_changed();
    app.open_document_tab(
        PixelProject::new(16, 8).unwrap(),
        String::new(),
        "New drawing".to_owned(),
    );

    app.request_close_document(0);

    assert_eq!(app.pending_close_document, Some(0));
    assert_eq!(app.documents.len(), 2);

    app.pending_close_document = None;
    app.mark_changed();
    app.request_close_document(1);

    assert_eq!(app.pending_close_document, Some(1));
    assert_eq!(app.documents.len(), 2);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn window_resize_handles_do_not_block_clicks_inside_the_window() {
    let context = egui::Context::default();
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 300.0));
    let center = screen.center();
    let target_rect = Rect::from_center_size(center, Vec2::splat(80.0));
    let corner = Pos2::new(screen.left() + 2.0, screen.top() + 2.0);
    let target_hit = std::cell::Cell::new(None);
    let resize_hit = std::cell::Cell::new(None);
    let run_frame = |events: Vec<egui::Event>| {
        let _ = context.run(
            egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let target = ui.interact(
                        target_rect,
                        egui::Id::new("click-target"),
                        egui::Sense::click_and_drag(),
                    );
                    target_hit.set(Some(target.is_pointer_button_down_on()));
                    resize_hit.set(Some(native_window_resize_handles(ui, ctx).is_some()));
                });
            },
        );
    };
    let press = |pos: Pos2, pressed: bool| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    run_frame(vec![]);
    run_frame(vec![egui::Event::PointerMoved(center)]);
    run_frame(vec![press(center, true)]);
    assert_eq!(target_hit.get(), Some(true));
    assert_eq!(resize_hit.get(), Some(false));
    run_frame(vec![press(center, false)]);
    run_frame(vec![egui::Event::PointerMoved(corner)]);
    run_frame(vec![press(corner, true)]);
    assert_eq!(resize_hit.get(), Some(true));
    assert_eq!(target_hit.get(), Some(false));
}

#[test]
fn closing_the_app_requests_confirmation_for_any_unsaved_change() {
    let mut app = PixelEditorApp::default();
    app.mark_changed();

    app.request_close_app();

    assert!(app.close_confirmation_for_app);
    assert_eq!(app.pending_close_document, Some(0));
    assert!(!app.app_close_allowed);

    let mut clean = PixelEditorApp::default();
    clean.request_close_app();
    assert!(!clean.close_confirmation_for_app);
    assert_eq!(clean.pending_close_document, None);
}

#[test]
fn closing_the_app_detects_unsaved_changes_in_inactive_tabs() {
    let mut app = PixelEditorApp::default();
    app.mark_changed();
    app.open_document_tab(
        PixelProject::new(16, 8).unwrap(),
        String::new(),
        "New drawing".to_owned(),
    );
    assert!(!app.dirty);

    app.request_close_app();

    assert!(app.close_confirmation_for_app);
    assert_eq!(app.unsaved_document_indices(), vec![0]);
}

#[test]
fn reordering_tabs_keeps_the_active_document_and_order() {
    let mut app = PixelEditorApp::default();
    app.project.name = "A".to_owned();
    let mut second = PixelProject::new(16, 8).unwrap();
    second.name = "B".to_owned();
    app.open_document_tab(second, String::new(), "Segundo".to_owned());
    let mut third = PixelProject::new(32, 16).unwrap();
    third.name = "C".to_owned();
    app.open_document_tab(third, String::new(), "Tercero".to_owned());

    app.move_document(2, 0);

    assert_eq!(app.active_document, 0);
    assert_eq!(app.project.name, "C");
    app.switch_document(1);
    assert_eq!(app.project.name, "A");
    app.switch_document(2);
    assert_eq!(app.project.name, "B");

    app.move_document(0, 2);

    assert_eq!(app.active_document, 1);
    assert_eq!(app.project.name, "B");
    app.switch_document(2);
    assert_eq!(app.project.name, "C");
}

#[test]
fn closing_another_clean_tab_keeps_the_active_document() {
    let mut app = PixelEditorApp::default();
    let mut second = PixelProject::new(16, 8).unwrap();
    second.name = "Segundo".to_owned();
    app.open_document_tab(second, String::new(), "Segundo".to_owned());

    app.request_close_document(0);

    assert_eq!(app.documents.len(), 1);
    assert_eq!(app.active_document, 0);
    assert_eq!(app.project.name, "Segundo");
}

#[test]
fn tool_settings_are_restored_per_document_only_when_enabled() {
    let mut app = PixelEditorApp::default();
    let pencil_index = Tool::Pencil.index();
    app.tool_settings[pencil_index].brush_size = 3;
    app.sync_tool_settings_mode(true);

    let second = PixelProject::new(16, 8).unwrap();
    app.open_document_tab(second, String::new(), "Segundo".to_owned());
    app.tool_settings[pencil_index].brush_size = 5;

    app.switch_document(0);
    assert_eq!(app.tool_settings[pencil_index].brush_size, 3);

    app.switch_document(1);
    assert_eq!(app.tool_settings[pencil_index].brush_size, 5);

    app.sync_tool_settings_mode(false);
    app.switch_document(0);
    assert_eq!(app.tool_settings[pencil_index].brush_size, 5);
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
fn ui_scale_commits_after_enter_focus_loss_or_slider_drag() {
    assert!(canvas_support::ui_scale_commit_triggered(
        true, false, false, false
    ));
    assert!(canvas_support::ui_scale_commit_triggered(
        false, true, false, false
    ));
    assert!(canvas_support::ui_scale_commit_triggered(
        false, false, true, true
    ));
    assert!(!canvas_support::ui_scale_commit_triggered(
        false, false, true, false
    ));
    assert!(!canvas_support::ui_scale_commit_triggered(
        false, false, false, true
    ));
}

#[test]
fn active_mouse_button_controls_tool_cursor_outline_colors() {
    assert_eq!(
        canvas::tool_cursor_colors(false),
        (Color32::WHITE, Color32::LIGHT_GRAY)
    );
    assert_eq!(
        canvas::tool_cursor_colors(true),
        (Color32::LIGHT_GRAY, Color32::WHITE)
    );
}

#[test]
fn canvas_can_pan_with_middle_button_or_space_and_primary_drag() {
    assert!(canvas_pan_gesture_active(
        true,
        false,
        false,
        false,
        Tool::Pencil,
        Tool::Pencil,
    ));
    assert!(canvas_pan_gesture_active(
        false,
        true,
        true,
        false,
        Tool::Pencil,
        Tool::Pencil,
    ));
    assert!(!canvas_pan_gesture_active(
        false,
        true,
        false,
        false,
        Tool::Pencil,
        Tool::Pencil,
    ));
    assert!(!canvas_pan_gesture_active(
        false,
        false,
        true,
        false,
        Tool::Pencil,
        Tool::Pencil,
    ));
}

#[test]
fn fit_margin_shrinks_for_small_viewports() {
    assert_eq!(canvas_fit_margin(Vec2::new(1_440.0, 920.0)), 32.0);
    assert_eq!(canvas_fit_margin(Vec2::new(100.0, 80.0)), 4.0);
    assert!(canvas_fit_margin(Vec2::new(320.0, 240.0)) < 32.0);
}

#[test]
fn onion_skin_combines_neighbor_frames_and_preserves_pixel_alpha() {
    let previous_color = Color32::from_rgb(255, 0, 0);
    let next_color = Color32::from_rgb(0, 0, 255);
    let blended = canvas_support::onion_skin_pixel(
        Rgba::new(0, 0, 0, 255),
        Rgba::new(0, 0, 0, 255),
        previous_color,
        next_color,
        128,
    );
    assert!(blended.r() > blended.b());
    assert!(blended.b() > 0);
    assert!(blended.a() > 128);

    let translucent = canvas_support::onion_skin_pixel(
        Rgba::new(0, 0, 0, 128),
        Rgba::TRANSPARENT,
        previous_color,
        next_color,
        128,
    );
    assert_eq!(translucent.a(), 64);
    assert!(translucent.r() > translucent.g());

    assert_eq!(
        canvas_support::onion_skin_pixel(
            Rgba::TRANSPARENT,
            Rgba::TRANSPARENT,
            previous_color,
            next_color,
            128,
        ),
        Color32::TRANSPARENT
    );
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
                egui::Window::new("Settings")
                    .fixed_pos(Pos2::new(25.0, 25.0))
                    .fixed_size(Vec2::splat(180.0))
                    .show(ctx, |ui| {
                        ui.label("PixelPro settings");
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
fn selection_drag_continues_outside_viewport_and_edits_only_selected_pixels() {
    let context = egui::Context::default();
    let mut app = PixelEditorApp::default();
    app.left_tool = Tool::Select;

    run_canvas_input_frame(&context, &mut app, Vec::new());
    let start = Pos2::new(200.0, 200.0);
    let outside_viewport = Pos2::new(410.0, 200.0);
    run_canvas_input_frame(
        &context,
        &mut app,
        vec![
            egui::Event::PointerMoved(start),
            pointer_button_event(start, true),
        ],
    );
    run_canvas_input_frame(
        &context,
        &mut app,
        vec![egui::Event::PointerMoved(outside_viewport)],
    );
    run_canvas_input_frame(
        &context,
        &mut app,
        vec![pointer_button_event(outside_viewport, false)],
    );

    assert!(app.pixel_is_selected(app.project.width - 1, app.project.height / 2));
    assert!(!app.pixel_is_selected(app.project.width / 2 - 1, app.project.height / 2));

    app.color = Color32::from_rgb(240, 40, 30);
    assert!(app.paint_pixel(
        Tool::Pencil,
        (app.project.width - 1, app.project.height / 2)
    ));
    app.paint_pixel(
        Tool::Pencil,
        (app.project.width / 2 - 1, app.project.height / 2),
    );
    assert_eq!(
        app.project
            .pixel(app.project.width / 2 - 1, app.project.height / 2),
        Rgba::TRANSPARENT
    );
}

#[test]
fn canvas_pixel_lookup_rejects_outside_coordinates_without_clamping() {
    assert_eq!(canvas_pixel_if_inside((-1, 3), 8, 8), None);
    assert_eq!(canvas_pixel_if_inside((8, 3), 8, 8), None);
    assert_eq!(canvas_pixel_if_inside((7, 7), 8, 8), Some((7, 7)));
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
fn fill_click_outside_canvas_does_not_fill_the_nearest_edge() {
    let context = egui::Context::default();
    let mut app = PixelEditorApp::default();
    app.left_tool = Tool::Fill;
    app.color = Color32::from_rgb(240, 40, 30);

    run_canvas_input_frame(&context, &mut app, Vec::new());
    let canvas_left = 200.0 - app.project.width as f32 * app.zoom * 0.5;
    let outside = Pos2::new(canvas_left - 1.0, 200.0);
    run_canvas_input_frame(
        &context,
        &mut app,
        vec![
            egui::Event::PointerMoved(outside),
            pointer_button_event(outside, true),
        ],
    );
    run_canvas_input_frame(
        &context,
        &mut app,
        vec![pointer_button_event(outside, false)],
    );

    assert_eq!(
        app.project.pixel(0, app.project.height / 2),
        Rgba::TRANSPARENT
    );
    assert!(!app.dirty);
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
fn ctrl_wheel_changes_brush_size_and_alt_wheel_zooms() {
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
            pan_delta: Vec2::ZERO,
        }
    );

    let event_with_alt = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, 120.0),
        modifiers: egui::Modifiers::ALT,
    };
    assert_eq!(
        canvas_wheel_input(&[event_with_alt], false),
        CanvasWheelInput {
            zoom_delta: 120.0,
            brush_delta: 0.0,
            pan_delta: Vec2::ZERO,
        }
    );

    let event_without_modifier = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, 120.0),
        modifiers: egui::Modifiers::NONE,
    };
    assert_eq!(
        canvas_wheel_input(&[event_without_modifier], true),
        CanvasWheelInput {
            zoom_delta: 0.0,
            brush_delta: BRUSH_SCROLL_STEP,
            pan_delta: Vec2::ZERO,
        }
    );
}

#[test]
fn ctrl_wheel_adjusts_the_selected_button_tools_once() {
    assert_eq!(
        EditorSettings::default().brush_wheel_target,
        BrushWheelTarget::Both
    );

    let mut settings = [ToolSettings::default(); TOOL_COUNT];
    adjust_button_tool_settings_for_wheel(
        &mut settings,
        Tool::Pencil,
        Tool::Eraser,
        BrushWheelTarget::Both,
        1,
    );
    assert_eq!(settings[Tool::Pencil.index()].brush_size, 2);
    assert_eq!(settings[Tool::Eraser.index()].brush_size, 2);

    settings = [ToolSettings::default(); TOOL_COUNT];
    adjust_button_tool_settings_for_wheel(
        &mut settings,
        Tool::Pencil,
        Tool::Eraser,
        BrushWheelTarget::Left,
        1,
    );
    assert_eq!(settings[Tool::Pencil.index()].brush_size, 2);
    assert_eq!(settings[Tool::Eraser.index()].brush_size, 1);

    settings = [ToolSettings::default(); TOOL_COUNT];
    adjust_button_tool_settings_for_wheel(
        &mut settings,
        Tool::Pencil,
        Tool::Eraser,
        BrushWheelTarget::Right,
        1,
    );
    assert_eq!(settings[Tool::Pencil.index()].brush_size, 1);
    assert_eq!(settings[Tool::Eraser.index()].brush_size, 2);

    settings = [ToolSettings::default(); TOOL_COUNT];
    adjust_button_tool_settings_for_wheel(
        &mut settings,
        Tool::Pencil,
        Tool::Pencil,
        BrushWheelTarget::Both,
        1,
    );
    assert_eq!(settings[Tool::Pencil.index()].brush_size, 2);
}

#[test]
fn ctrl_wheel_increases_both_assigned_tool_sizes_by_default() {
    let context = egui::Context::default();
    let mut app = PixelEditorApp::default();
    run_canvas_input_frame(&context, &mut app, Vec::new());

    run_canvas_input_frame(
        &context,
        &mut app,
        vec![
            egui::Event::PointerMoved(Pos2::new(200.0, 200.0)),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, 120.0),
                modifiers: egui::Modifiers::CTRL,
            },
        ],
    );

    assert_eq!(app.tool_settings[Tool::Pencil.index()].brush_size, 2);
    assert_eq!(app.tool_settings[Tool::Eraser.index()].brush_size, 2);
}

#[test]
fn normal_wheel_zooms_and_respects_event_units() {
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
            pan_delta: Vec2::ZERO,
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
            pan_delta: Vec2::ZERO,
        }
    );

    let horizontal_event = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(120.0, 0.0),
        modifiers: egui::Modifiers::NONE,
    };
    assert_eq!(
        canvas_wheel_input(&[horizontal_event], false),
        CanvasWheelInput {
            zoom_delta: 0.0,
            brush_delta: 0.0,
            pan_delta: Vec2::new(120.0, 0.0),
        }
    );
}

#[test]
fn no_wheel_event_produces_no_canvas_wheel_input() {
    assert_eq!(canvas_wheel_input(&[], true), CanvasWheelInput::default());
}

#[test]
fn line_with_both_endpoints_outside_canvas_is_clipped_to_canvas_pixels() {
    let context = egui::Context::default();
    let mut app = PixelEditorApp::default();
    app.project = PixelProject::new(16, 16).unwrap();
    app.documents[0].project = app.project.clone();
    app.zoom = 10.0;
    app.fit_canvas_requested = false;
    app.left_tool = Tool::Line;
    let start = Pos2::new(100.0, 200.0);
    let end = Pos2::new(300.0, 200.0);

    run_canvas_input_frame(&context, &mut app, Vec::new());
    run_canvas_input_frame(
        &context,
        &mut app,
        vec![
            egui::Event::PointerMoved(start),
            pointer_button_event(start, true),
        ],
    );
    assert!(
        app.stroke_start.is_some(),
        "outside press did not start a shape stroke"
    );
    run_canvas_input_frame(&context, &mut app, vec![egui::Event::PointerMoved(end)]);
    run_canvas_input_frame(&context, &mut app, vec![pointer_button_event(end, false)]);

    assert_eq!(app.project.pixel(0, 8), Rgba::new(240, 92, 82, 255));
    assert_eq!(app.project.pixel(15, 8), Rgba::new(240, 92, 82, 255));
}

#[test]
fn fill_drag_started_outside_waits_until_pointer_enters_canvas() {
    let context = egui::Context::default();
    let mut app = PixelEditorApp::default();
    app.project = PixelProject::new(16, 16).unwrap();
    app.documents[0].project = app.project.clone();
    app.zoom = 10.0;
    app.fit_canvas_requested = false;
    app.left_tool = Tool::Fill;
    let outside = Pos2::new(100.0, 200.0);
    let inside = Pos2::new(125.0, 205.0);

    run_canvas_input_frame(&context, &mut app, Vec::new());
    run_canvas_input_frame(
        &context,
        &mut app,
        vec![
            egui::Event::PointerMoved(outside),
            pointer_button_event(outside, true),
        ],
    );
    assert!(
        app.stroke_start.is_some(),
        "outside press did not start a fill stroke"
    );
    assert_eq!(app.project.pixel(0, 8), Rgba::TRANSPARENT);
    run_canvas_input_frame(&context, &mut app, vec![egui::Event::PointerMoved(inside)]);
    run_canvas_input_frame(
        &context,
        &mut app,
        vec![pointer_button_event(inside, false)],
    );

    assert_eq!(app.project.pixel(0, 8), Rgba::new(240, 92, 82, 255));
    assert_eq!(app.project.pixel(15, 8), Rgba::new(240, 92, 82, 255));
}

#[test]
fn wheel_zooms_canvas_without_interrupting_a_shape_stroke() {
    let context = egui::Context::default();
    let mut app = PixelEditorApp::default();
    app.project = PixelProject::new(16, 16).unwrap();
    app.documents[0].project = app.project.clone();
    app.zoom = 10.0;
    app.fit_canvas_requested = false;
    app.left_tool = Tool::Line;
    let start = Pos2::new(100.0, 200.0);
    let end = Pos2::new(200.0, 200.0);

    run_canvas_input_frame(&context, &mut app, Vec::new());
    run_canvas_input_frame(
        &context,
        &mut app,
        vec![
            egui::Event::PointerMoved(start),
            pointer_button_event(start, true),
        ],
    );
    run_canvas_input_frame(
        &context,
        &mut app,
        vec![
            egui::Event::PointerMoved(end),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, 40.0),
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    assert!(app.zoom > 10.0);
    assert_eq!(app.canvas_pan, Vec2::ZERO);
    run_canvas_input_frame(&context, &mut app, vec![pointer_button_event(end, false)]);

    assert!(
        app.project.frames[app.project.current_frame].cels[app.project.current_layer]
            .pixels
            .iter()
            .any(|pixel| *pixel == Rgba::new(240, 92, 82, 255))
    );
}

#[test]
fn shape_masks_clip_to_the_canvas_without_moving_the_original_edges() {
    let outline = rasterized_shape_pixels(
        Tool::Rectangle,
        (-2, -1),
        (3, 3),
        8,
        8,
        1,
        BrushShape::Square,
    );
    assert_eq!(
        outline,
        vec![(3, 0), (3, 1), (3, 2), (0, 3), (1, 3), (2, 3), (3, 3)]
    );

    let ellipse =
        rasterized_shape_pixels(Tool::Ellipse, (-4, 0), (3, 6), 8, 8, 1, BrushShape::Square);
    assert_eq!(
        ellipse,
        vec![
            (0, 0),
            (1, 0),
            (2, 1),
            (3, 2),
            (3, 3),
            (3, 4),
            (2, 5),
            (0, 6),
            (1, 6),
        ]
    );
    assert!(ellipse.iter().all(|(x, y)| *x < 8 && *y < 8));

    let filled = rasterized_shape_pixels(
        Tool::FilledRectangle,
        (-1, -1),
        (1, 1),
        8,
        8,
        1,
        BrushShape::Square,
    );
    assert_eq!(filled, vec![(0, 0), (1, 0), (0, 1), (1, 1)]);
}

#[test]
fn ellipse_outline_stays_one_pixel_thick_as_it_grows() {
    let ellipse = rasterized_shape_pixels(
        Tool::Ellipse,
        (0, 0),
        (40, 40),
        41,
        41,
        1,
        BrushShape::Square,
    );

    assert!(ellipse.contains(&(20, 0)));
    assert!(!ellipse.contains(&(20, 1)));
    assert!(!ellipse.contains(&(20, 20)));
}

#[test]
fn ellipse_outline_thickness_is_configurable_without_filling_its_center() {
    let thin = rasterized_shape_pixels_with_thickness(
        Tool::Ellipse,
        (2, 2),
        (10, 10),
        13,
        13,
        1,
        BrushShape::Square,
        1,
    );
    let thick = rasterized_shape_pixels_with_thickness(
        Tool::Ellipse,
        (2, 2),
        (10, 10),
        13,
        13,
        1,
        BrushShape::Square,
        3,
    );

    assert!(thick.len() > thin.len());
    assert!(thick.contains(&(6, 2)));
    assert!(!thick.contains(&(6, 6)));
    assert_eq!(
        shape_preview_pixels_with_thickness(
            Tool::Ellipse,
            (2, 2),
            (10, 10),
            13,
            13,
            1,
            BrushShape::Square,
            3,
        ),
        thick
    );
}

#[test]
fn narrow_ellipse_outline_keeps_its_tips_connected() {
    let ellipse =
        rasterized_shape_pixels(Tool::Ellipse, (1, 0), (2, 12), 4, 13, 1, BrushShape::Square);

    assert!(ellipse.contains(&(1, 0)));
    assert!(ellipse.contains(&(2, 0)));
    assert!(ellipse.contains(&(1, 12)));
    assert!(ellipse.contains(&(2, 12)));
}

#[test]
fn filled_ellipse_covers_its_interior_and_clips_to_the_canvas() {
    let pixels = rasterized_shape_pixels(
        Tool::FilledEllipse,
        (-2, -2),
        (4, 4),
        7,
        7,
        1,
        BrushShape::Square,
    );

    assert!(pixels.contains(&(2, 2)));
    assert!(pixels.contains(&(1, 2)));
    assert!(!pixels.contains(&(4, 4)));
    assert!(pixels.iter().all(|(x, y)| *x < 7 && *y < 7));
}

#[test]
fn filled_ellipse_preview_keeps_its_interior_clear() {
    let pixels = shape_preview_pixels(
        Tool::FilledEllipse,
        (1, 1),
        (7, 7),
        9,
        9,
        1,
        BrushShape::Square,
    );
    let edges = shape_preview_outline_edges(&pixels);

    assert!(pixels.contains(&(4, 4)));
    assert!(!edges.iter().any(|(from, to)| {
        if from.1 == to.1 {
            from.1 == 4 && from.0.min(to.0) <= 4 && 4 <= from.0.max(to.0)
        } else {
            from.0 == 4 && from.1.min(to.1) <= 4 && 4 <= from.1.max(to.1)
        }
    }));
}

#[test]
fn filled_rectangle_preview_uses_its_full_mask_for_the_outer_outline() {
    let preview = shape_preview_pixels(
        Tool::FilledRectangle,
        (1, 1),
        (3, 3),
        5,
        5,
        1,
        BrushShape::Square,
    );

    assert_eq!(
        preview,
        vec![
            (1, 1),
            (2, 1),
            (3, 1),
            (1, 2),
            (2, 2),
            (3, 2),
            (1, 3),
            (2, 3),
            (3, 3),
        ]
    );
}

#[test]
fn shape_preview_joins_adjacent_pixels_without_drawing_the_shared_edge() {
    let edges = shape_preview_outline_edges(&[(1, 1), (2, 1)]);

    assert_eq!(
        edges,
        vec![
            ((1, 1), (3, 1)),
            ((1, 2), (3, 2)),
            ((1, 1), (1, 2)),
            ((3, 1), (3, 2)),
        ]
    );
}

#[test]
fn filled_shape_preview_draws_only_the_outer_perimeter() {
    let pixels = shape_preview_pixels(
        Tool::FilledRectangle,
        (1, 1),
        (3, 3),
        5,
        5,
        1,
        BrushShape::Square,
    );
    let edges = shape_preview_outline_edges(&pixels);

    assert_eq!(edges.len(), 4);
    assert!(edges.iter().all(|(from, to)| {
        (from.0 == 1 && to.0 == 1)
            || (from.0 == 4 && to.0 == 4)
            || (from.1 == 1 && to.1 == 1)
            || (from.1 == 4 && to.1 == 4)
    }));
}

#[test]
fn unfilled_shape_previews_match_the_pixels_the_tools_draw() {
    for tool in [Tool::Line, Tool::Rectangle, Tool::Ellipse] {
        let preview = shape_preview_pixels(tool, (1, 1), (5, 4), 8, 8, 1, BrushShape::Square);
        let drawn = rasterized_shape_pixels(tool, (1, 1), (5, 4), 8, 8, 1, BrushShape::Square);

        assert_eq!(preview, drawn, "preview mismatch for {tool:?}");
    }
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
