use eframe::egui::{
    self, Color32, ColorImage, Pos2, Rect, Sense, TextureHandle, TextureOptions, Vec2,
};
use pixelpro_core::{
    brush_shape_contains_pixel, for_each_line_point, BrushShape, History, LayerEffect, PixelBuffer,
    PixelData, PixelProject, PlaybackSpeedMode, Region, Rgba, Transform,
};
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::sync::{Arc, Mutex};
use web_time::{Duration, Instant};

#[cfg(target_arch = "wasm32")]
mod browser_files;
mod canvas;
mod canvas_support;
mod file_ops;
mod selection;
#[cfg(target_arch = "wasm32")]
use browser_files::{BrowserFile, BrowserFileAction};
use selection::{SelectionMask, SelectionMode, SelectionOperation};
#[cfg(not(target_arch = "wasm32"))]
use resvg::{tiny_skia, usvg};

const MAX_CANVAS_ZOOM: f32 = 256.0;
const MIN_CANVAS_ZOOM: f32 = 0.1;
const CANVAS_FIT_MARGIN: f32 = 32.0;
const MIN_CANVAS_FIT_MARGIN: f32 = 4.0;
const MIN_CHECKER_SCREEN_SIZE: f32 = 1.25;
const BRUSH_SCROLL_STEP: f32 = 40.0;
const MIDDLE_CLICK_MAX_DISTANCE: f32 = 4.0;
const TIMELINE_ROW_HEIGHT: f32 = 25.0;
const DOCUMENT_TAB_MAX_WIDTH: f32 = 220.0;
const DOCUMENT_TAB_HEIGHT: f32 = 24.0;

fn text_width(ui: &egui::Ui, text: &str, font_id: &egui::FontId, color: Color32) -> f32 {
    ui.fonts(|fonts| {
        fonts
            .layout_no_wrap(text.to_owned(), font_id.clone(), color)
            .size()
            .x
    })
}

fn with_rounded_editor_style(
    ui: &mut egui::Ui,
    add_editor: impl FnOnce(&mut egui::Ui) -> egui::Response,
) -> egui::Response {
    let radius = egui::CornerRadius::same(4);
    let old_radii = {
        let widgets = &ui.style().visuals.widgets;
        (
            widgets.inactive.corner_radius,
            widgets.inactive.expansion,
            widgets.hovered.corner_radius,
            widgets.hovered.expansion,
            widgets.active.corner_radius,
            widgets.active.expansion,
        )
    };
    {
        let widgets = &mut ui.style_mut().visuals.widgets;
        widgets.inactive.corner_radius = radius;
        widgets.inactive.expansion = 0.0;
        widgets.hovered.corner_radius = radius;
        widgets.hovered.expansion = 0.0;
        widgets.active.corner_radius = radius;
        widgets.active.expansion = 0.0;
    }

    let response = add_editor(ui);

    {
        let widgets = &mut ui.style_mut().visuals.widgets;
        widgets.inactive.corner_radius = old_radii.0;
        widgets.inactive.expansion = old_radii.1;
        widgets.hovered.corner_radius = old_radii.2;
        widgets.hovered.expansion = old_radii.3;
        widgets.active.corner_radius = old_radii.4;
        widgets.active.expansion = old_radii.5;
    }
    response
}

fn truncate_text_to_width(
    ui: &egui::Ui,
    text: &str,
    font_id: &egui::FontId,
    color: Color32,
    max_width: f32,
) -> String {
    if text_width(ui, text, font_id, color) <= max_width {
        return text.to_owned();
    }

    let ellipsis = "…";
    if text_width(ui, ellipsis, font_id, color) > max_width {
        return String::new();
    }

    let chars: Vec<char> = text.chars().collect();
    let mut low = 0;
    let mut high = chars.len();
    while low < high {
        let middle = (low + high + 1) / 2;
        let mut candidate: String = chars[..middle].iter().collect();
        candidate.push_str(ellipsis);
        if text_width(ui, &candidate, font_id, color) <= max_width {
            low = middle;
        } else {
            high = middle - 1;
        }
    }

    loop {
        let mut truncated: String = chars[..low].iter().collect();
        truncated.push_str(ellipsis);
        if text_width(ui, &truncated, font_id, color) <= max_width {
            return truncated;
        }
        if low == 0 {
            return String::new();
        }
        low -= 1;
    }
}

fn app_checkbox(ui: &mut egui::Ui, checked: &mut bool, text: &str) -> egui::Response {
    let response = ui.checkbox(checked, text);
    if *checked {
        let (_, checkbox_rect) = ui.spacing().icon_rectangles(response.rect);
        ui.painter().rect_filled(
            checkbox_rect,
            ui.style().visuals.widgets.inactive.corner_radius,
            ui.visuals().widgets.noninteractive.fg_stroke.color,
        );
        let mark_rect = checkbox_rect.shrink(checkbox_rect.width() * 0.25);
        ui.painter().add(egui::Shape::line(
            vec![
                Pos2::new(mark_rect.left(), mark_rect.center().y),
                Pos2::new(
                    mark_rect.left() + mark_rect.width() * 0.35,
                    mark_rect.bottom(),
                ),
                Pos2::new(mark_rect.right(), mark_rect.top()),
            ],
            egui::Stroke::new(1.7_f32, ui.visuals().extreme_bg_color),
        ));
    }
    response
}

fn paint_cel_thumbnail(ui: &egui::Ui, rect: Rect, pixels: &PixelData, width: usize, height: usize) {
    if width == 0 || height == 0 || pixels.len() != width * height {
        return;
    }

    let preview_rect = rect.shrink(3.0);
    let scale = (preview_rect.width() / width as f32).min(preview_rect.height() / height as f32);
    let preview_width = ((width as f32 * scale).round() as usize).max(1);
    let preview_height = ((height as f32 * scale).round() as usize).max(1);
    let preview_size = Vec2::new(preview_width as f32, preview_height as f32);
    let preview_rect = Rect::from_center_size(rect.center(), preview_size);
    let pixel_size = preview_size / Vec2::new(preview_width as f32, preview_height as f32);
    let mut mesh = egui::Mesh::default();

    for y in 0..preview_height {
        for x in 0..preview_width {
            let source_x = x * width / preview_width;
            let source_y = y * height / preview_height;
            let source = pixels[source_y * width + source_x].0;
            let checker = if (x / 4 + y / 4) % 2 == 0 {
                Color32::from_gray(184)
            } else {
                Color32::from_gray(224)
            };
            let alpha = source[3] as u16;
            let blend = |channel: usize| {
                ((source[channel] as u16 * alpha
                    + checker.to_array()[channel] as u16 * (255 - alpha))
                    / 255) as u8
            };
            let color = Color32::from_rgb(blend(0), blend(1), blend(2));
            let pixel_rect = Rect::from_min_size(
                preview_rect.min + Vec2::new(x as f32, y as f32) * pixel_size,
                pixel_size,
            );
            mesh.add_colored_rect(pixel_rect, color);
        }
    }

    ui.painter().add(egui::Shape::mesh(mesh));
}

fn is_horizontal_tab_drag(start: Pos2, current: Pos2) -> bool {
    let delta = current - start;
    delta.x.abs() > delta.y.abs()
}

fn can_reorder_tab_drag(start: Pos2, current: Pos2, area: Rect) -> bool {
    area.contains(start) && area.contains(current) && is_horizontal_tab_drag(start, current)
}

fn tab_insertion_slot(
    tab_rects: &[Rect],
    pointer: Pos2,
    dragged_center_x: f32,
    area: Rect,
) -> Option<usize> {
    if tab_rects.is_empty() || !area.contains(pointer) {
        return None;
    }

    let first = tab_rects.first()?;
    if pointer.y < first.top() || pointer.y > first.bottom() {
        return None;
    }

    Some(
        tab_rects
            .iter()
            .position(|rect| dragged_center_x < rect.center().x)
            .unwrap_or(tab_rects.len()),
    )
}

fn tab_insertion_line(tab_rects: &[Rect], slot: usize) -> Option<f32> {
    if tab_rects.is_empty() || slot > tab_rects.len() {
        return None;
    }

    if slot == 0 {
        Some(tab_rects[0].left())
    } else if slot == tab_rects.len() {
        Some(tab_rects.last()?.right())
    } else {
        Some((tab_rects[slot - 1].right() + tab_rects[slot].left()) * 0.5)
    }
}

fn tab_reorder_target(tab_rects: &[Rect], source: usize, insertion_slot: usize) -> Option<usize> {
    if tab_rects.is_empty() || source >= tab_rects.len() || insertion_slot > tab_rects.len() {
        return None;
    }

    Some((insertion_slot - usize::from(source < insertion_slot)).min(tab_rects.len() - 1))
}

fn tab_close_hover_rect(tab_rect: Rect) -> Rect {
    Rect::from_center_size(
        Pos2::new(tab_rect.right() - 12.0, tab_rect.center().y),
        Vec2::new(18.0, (tab_rect.height() - 6.0).max(0.0)),
    )
}

fn adjacent_frame_index(frame_index: usize, frame_count: usize, reverse: bool) -> Option<usize> {
    if frame_count == 0 {
        return None;
    }
    let frame_index = frame_index.min(frame_count - 1);
    Some(if reverse {
        if frame_index == 0 {
            frame_count - 1
        } else {
            frame_index - 1
        }
    } else if frame_index + 1 == frame_count {
        0
    } else {
        frame_index + 1
    })
}

fn advance_playback_clock(last_tick: &mut Instant, now: Instant, frame_duration: Duration) -> bool {
    if now.saturating_duration_since(*last_tick) < frame_duration {
        return false;
    }
    *last_tick += frame_duration;
    true
}

fn timeline_insertion_slot(
    item_rects: &[Rect],
    pointer: Pos2,
    horizontal: bool,
    area: Rect,
) -> Option<usize> {
    if item_rects.is_empty() || !area.contains(pointer) {
        return None;
    }

    let pointer_position = if horizontal { pointer.x } else { pointer.y };
    let first = item_rects.first()?;
    let last = item_rects.last()?;
    let start = if horizontal {
        first.left()
    } else {
        first.top()
    };
    let end = if horizontal {
        last.right()
    } else {
        last.bottom()
    };
    if pointer_position < start || pointer_position > end {
        return None;
    }
    if horizontal && (pointer.y < first.top() || pointer.y > first.bottom()) {
        return None;
    }

    Some(
        item_rects
            .iter()
            .position(|rect| {
                let center = if horizontal {
                    rect.center().x
                } else {
                    rect.center().y
                };
                pointer_position < center
            })
            .unwrap_or(item_rects.len()),
    )
}

fn timeline_insertion_line(item_rects: &[Rect], slot: usize, horizontal: bool) -> Option<f32> {
    if item_rects.is_empty() || slot > item_rects.len() {
        return None;
    }

    if slot == 0 {
        Some(if horizontal {
            item_rects[0].left()
        } else {
            item_rects[0].top()
        })
    } else if slot == item_rects.len() {
        let last = item_rects.last()?;
        Some(if horizontal {
            last.right()
        } else {
            last.bottom()
        })
    } else {
        let before = &item_rects[slot - 1];
        let after = &item_rects[slot];
        Some(if horizontal {
            (before.right() + after.left()) * 0.5
        } else {
            (before.bottom() + after.top()) * 0.5
        })
    }
}

fn frame_move_target(source: usize, insertion_slot: usize, count: usize) -> Option<usize> {
    if count == 0 || source >= count || insertion_slot > count {
        return None;
    }

    Some((insertion_slot - usize::from(source < insertion_slot)).min(count - 1))
}

fn layer_move_target(source: usize, visual_slot: usize, count: usize) -> Option<usize> {
    if count == 0 || source >= count || visual_slot > count {
        return None;
    }

    let source_visual_index = count - 1 - source;
    let slot_after_removal = visual_slot - usize::from(source_visual_index < visual_slot);
    Some(count - 1 - slot_after_removal)
}

#[cfg(target_os = "windows")]
fn apply_windows_rounded_corners(creation_context: &eframe::CreationContext<'_>) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Ok(window_handle) = creation_context.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(window_handle) = window_handle.as_raw() else {
        return;
    };
    let preference = 2u32;
    unsafe {
        DwmSetWindowAttribute(
            window_handle.hwnd.get() as *mut std::ffi::c_void,
            33,
            (&preference as *const u32).cast(),
            std::mem::size_of_val(&preference) as u32,
        );
    }
}

#[cfg(target_os = "windows")]
#[link(name = "dwmapi")]
extern "system" {
    fn DwmSetWindowAttribute(
        hwnd: *mut std::ffi::c_void,
        attribute: u32,
        value: *const std::ffi::c_void,
        value_size: u32,
    ) -> i32;
}

#[cfg(not(target_arch = "wasm32"))]
fn native_window_resize_zones(screen: Rect) -> [(egui::viewport::ResizeDirection, Rect, egui::CursorIcon); 8] {
    use egui::viewport::ResizeDirection::{
        East, North, NorthEast, NorthWest, South, SouthEast, SouthWest, West,
    };
    const EDGE: f32 = 1.0;
    const CORNER: f32 = 12.0;
    let (left, right) = (screen.left(), screen.right());
    let (top, bottom) = (screen.top(), screen.bottom());
    let rect = |x0: f32, y0: f32, x1: f32, y1: f32| {
        Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1))
    };
    [
        (NorthWest, rect(left, top, left + CORNER, top + CORNER), egui::CursorIcon::ResizeNorthWest),
        (
            North,
            rect(left + CORNER, top, right - CORNER, top + EDGE),
            egui::CursorIcon::ResizeNorth,
        ),
        (NorthEast, rect(right - CORNER, top, right, top + CORNER), egui::CursorIcon::ResizeNorthEast),
        (
            West,
            rect(left, top + CORNER, left + EDGE, bottom - CORNER),
            egui::CursorIcon::ResizeWest,
        ),
        (
            East,
            rect(right - EDGE, top + CORNER, right, bottom - CORNER),
            egui::CursorIcon::ResizeEast,
        ),
        (SouthWest, rect(left, bottom - CORNER, left + CORNER, bottom), egui::CursorIcon::ResizeSouthWest),
        (
            South,
            rect(left + CORNER, bottom - EDGE, right - CORNER, bottom),
            egui::CursorIcon::ResizeSouth,
        ),
        (SouthEast, rect(right - CORNER, bottom - CORNER, right, bottom), egui::CursorIcon::ResizeSouthEast),
    ]
}

#[cfg(not(target_arch = "wasm32"))]
fn native_window_resize_handles(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
) -> Option<egui::viewport::ResizeDirection> {
    let screen = ctx.screen_rect();
    if screen.width() <= 0.0 || screen.height() <= 0.0 {
        return None;
    }
    let zones = native_window_resize_zones(screen);
    let previous_clip = ui.clip_rect();
    ui.set_clip_rect(screen);
    let mut active = None;
    for (index, (direction, rect, cursor)) in zones.into_iter().enumerate() {
        let response = ui
            .interact(
                rect,
                egui::Id::new(("native-window-resize-handle", index)),
                egui::Sense::click_and_drag(),
            )
            .on_hover_cursor(cursor);
        if response.is_pointer_button_down_on() {
            active = Some(direction);
        }
    }
    ui.set_clip_rect(previous_clip);
    if let Some(direction) = active {
        ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
    }
    active
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy)]
enum NativeWindowControl {
    Minimize,
    Maximized(bool),
    Close,
}

#[cfg(not(target_arch = "wasm32"))]
fn native_window_control_button(ui: &mut egui::Ui, control: NativeWindowControl) -> egui::Response {
    let response = ui.add_sized(
        Vec2::new(30.0, 24.0),
        egui::Button::new("")
            .fill(Color32::TRANSPARENT)
            .stroke(egui::Stroke::NONE),
    );
    let icon_color = ui.visuals().widgets.inactive.fg_stroke.color;
    if response.hovered() {
        let fill = match control {
            NativeWindowControl::Close => Color32::from_rgb(170, 55, 61),
            _ => Color32::from_rgb(65, 68, 80),
        };
        ui.painter().rect_filled(response.rect, 3.0, fill);
    }

    let icon = match control {
        NativeWindowControl::Minimize => pixelpro_ui::UiIcon::WindowMinimize,
        NativeWindowControl::Maximized(false) => pixelpro_ui::UiIcon::WindowMaximize,
        NativeWindowControl::Maximized(true) => pixelpro_ui::UiIcon::WindowRestore,
        NativeWindowControl::Close => pixelpro_ui::UiIcon::Close,
    };
    let icon_rect = Rect::from_center_size(response.rect.center(), Vec2::splat(16.0));
    pixelpro_ui::paint_icon(ui, icon_rect, icon, icon_color);

    let tooltip = match control {
        NativeWindowControl::Minimize => "Minimize",
        NativeWindowControl::Maximized(false) => "Maximize window",
        NativeWindowControl::Maximized(true) => "Restore window",
        NativeWindowControl::Close => "Close",
    };
    response.on_hover_text(tooltip)
}

fn canvas_fit_margin(viewport: Vec2) -> f32 {
    CANVAS_FIT_MARGIN.min((viewport.x.min(viewport.y) * 0.04).max(MIN_CANVAS_FIT_MARGIN))
}

fn canvas_pixel_from_pointer(position: Pos2, canvas: Rect, scale: f32) -> (isize, isize) {
    (
        ((position.x - canvas.left()) / scale).floor() as isize,
        ((position.y - canvas.top()) / scale).floor() as isize,
    )
}

fn brush_pixel_at_pointer(
    position: Option<Pos2>,
    viewport: Rect,
    canvas: Rect,
    scale: f32,
) -> Option<(isize, isize)> {
    position
        .filter(|position| viewport.contains(*position))
        .map(|position| canvas_pixel_from_pointer(position, canvas, scale))
}

fn canvas_pointer_is_active(
    pointer: Option<Pos2>,
    viewport: Rect,
    viewport_contains_pointer: bool,
    canvas_interaction_contains_pointer: bool,
) -> Option<Pos2> {
    pointer.filter(|position| {
        (viewport_contains_pointer || canvas_interaction_contains_pointer)
            && viewport.contains(*position)
    })
}

fn canvas_interaction_rect(canvas: Rect, viewport: Rect, brush_size: usize, scale: f32) -> Rect {
    let brush_reach = (brush_size as f32 * scale)
        .max(scale)
        .min(viewport.width().max(viewport.height()));
    canvas.expand(brush_reach).intersect(viewport)
}

fn canvas_pixel_if_inside(
    position: (isize, isize),
    width: usize,
    height: usize,
) -> Option<(usize, usize)> {
    (position.0 >= 0
        && position.1 >= 0
        && (position.0 as usize) < width
        && (position.1 as usize) < height)
        .then_some((position.0 as usize, position.1 as usize))
}

fn clamp_canvas_pixel(position: (isize, isize), width: usize, height: usize) -> (usize, usize) {
    (
        (position.0 as i128).clamp(0, width.saturating_sub(1) as i128) as usize,
        (position.1 as i128).clamp(0, height.saturating_sub(1) as i128) as usize,
    )
}

fn clipped_region_from_signed(
    from: (isize, isize),
    to: (isize, isize),
    width: usize,
    height: usize,
) -> Option<Region> {
    let left = (from.0.min(to.0) as i128).clamp(0, width as i128);
    let top = (from.1.min(to.1) as i128).clamp(0, height as i128);
    let right = (from.0.max(to.0) as i128 + 1).clamp(0, width as i128);
    let bottom = (from.1.max(to.1) as i128 + 1).clamp(0, height as i128);
    if right <= left || bottom <= top {
        return None;
    }
    Some(Region::new(
        left as usize,
        top as usize,
        (right - left) as usize,
        (bottom - top) as usize,
    ))
}

#[cfg(test)]
fn rasterized_shape_pixels(
    tool: Tool,
    from: (isize, isize),
    to: (isize, isize),
    width: usize,
    height: usize,
    brush_size: usize,
    brush_shape: BrushShape,
) -> Vec<(usize, usize)> {
    rasterized_shape_pixels_with_thickness(
        tool,
        from,
        to,
        width,
        height,
        brush_size,
        brush_shape,
        1,
    )
}

fn rasterized_shape_pixels_with_thickness(
    tool: Tool,
    from: (isize, isize),
    to: (isize, isize),
    width: usize,
    height: usize,
    brush_size: usize,
    brush_shape: BrushShape,
    line_thickness: usize,
) -> Vec<(usize, usize)> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let mut pixels = Vec::new();
    match tool {
        Tool::Line if brush_size > 0 => {
            let full_canvas_brush_size = width.max(height).saturating_mul(match brush_shape {
                BrushShape::Square => 2,
                BrushShape::Circle => 3,
            });
            if brush_size >= full_canvas_brush_size
                && from.0 >= 0
                && from.1 >= 0
                && from.0 < width as isize
                && from.1 < height as isize
            {
                return (0..height)
                    .flat_map(|y| (0..width).map(move |x| (x, y)))
                    .collect();
            }
            let size = brush_size as i128;
            let offset = (size - 1) / 2;
            let mut seen = std::collections::HashSet::new();
            for_each_line_point(from, to, |x, y| {
                let brush_left = x - offset;
                let brush_top = y - offset;
                let left = brush_left.clamp(0, width as i128);
                let top = brush_top.clamp(0, height as i128);
                let right = (brush_left + size).clamp(0, width as i128);
                let bottom = (brush_top + size).clamp(0, height as i128);
                for pixel_y in top..bottom {
                    for pixel_x in left..right {
                        if brush_shape_contains_pixel(
                            (pixel_x - brush_left) as usize,
                            (pixel_y - brush_top) as usize,
                            brush_size,
                            brush_shape,
                        ) {
                            let pixel = (pixel_x as usize, pixel_y as usize);
                            if seen.insert(pixel) {
                                pixels.push(pixel);
                            }
                        }
                    }
                }
            });
        }
        Tool::Rectangle | Tool::FilledRectangle => {
            let left = from.0.min(to.0) as i128;
            let right = from.0.max(to.0) as i128;
            let top = from.1.min(to.1) as i128;
            let bottom = from.1.max(to.1) as i128;
            let line_thickness = line_thickness.max(1) as i128;
            for pixel_y in top.max(0)..=(bottom.min(height as i128 - 1)) {
                for pixel_x in left.max(0)..=(right.min(width as i128 - 1)) {
                    if tool == Tool::FilledRectangle
                        || pixel_x - left < line_thickness
                        || right - pixel_x < line_thickness
                        || pixel_y - top < line_thickness
                        || bottom - pixel_y < line_thickness
                    {
                        pixels.push((pixel_x as usize, pixel_y as usize));
                    }
                }
            }
        }
        Tool::Ellipse | Tool::FilledEllipse => {
            let left = from.0.min(to.0) as i128;
            let right = from.0.max(to.0) as i128;
            let top = from.1.min(to.1) as i128;
            let bottom = from.1.max(to.1) as i128;
            let shape_width = right - left + 1;
            let shape_height = bottom - top + 1;
            let line_thickness = line_thickness.max(1);
            if tool == Tool::Ellipse
                && line_thickness == 1
                && (shape_width * 2 <= shape_height || shape_height * 2 <= shape_width)
            {
                pixels.extend(rasterized_narrow_ellipse_outline(
                    left, top, right, bottom, width, height,
                ));
                return pixels;
            }
            let center_x = (left as f32 + right as f32) / 2.0;
            let center_y = (top as f32 + bottom as f32) / 2.0;
            let radius_x = ((right - left + 1) as f32 / 2.0).max(0.5);
            let radius_y = ((bottom - top + 1) as f32 / 2.0).max(0.5);
            let inner_radius_x = (radius_x - line_thickness as f32).max(0.0);
            let inner_radius_y = (radius_y - line_thickness as f32).max(0.0);
            for pixel_y in top.max(0)..=(bottom.min(height as i128 - 1)) {
                for pixel_x in left.max(0)..=(right.min(width as i128 - 1)) {
                    let dx = (pixel_x as f32 - center_x) / radius_x;
                    let dy = (pixel_y as f32 - center_y) / radius_y;
                    let distance = dx * dx + dy * dy;
                    let inside_inner_ellipse = inner_radius_x > 0.0
                        && inner_radius_y > 0.0
                        && ((pixel_x as f32 - center_x) / inner_radius_x).powi(2)
                            + ((pixel_y as f32 - center_y) / inner_radius_y).powi(2)
                            <= 1.0;
                    if distance <= 1.0 && (tool == Tool::FilledEllipse || !inside_inner_ellipse) {
                        pixels.push((pixel_x as usize, pixel_y as usize));
                    }
                }
            }
        }
        _ => {}
    }
    pixels
}

fn rasterized_narrow_ellipse_outline(
    left: i128,
    top: i128,
    right: i128,
    bottom: i128,
    canvas_width: usize,
    canvas_height: usize,
) -> Vec<(usize, usize)> {
    let center_x = (left as f64 + right as f64) / 2.0;
    let center_y = (top as f64 + bottom as f64) / 2.0;
    let radius_x = (right - left) as f64 / 2.0;
    let radius_y = (bottom - top) as f64 / 2.0;
    let mut pixels = Vec::new();

    if right - left <= bottom - top {
        let first_y = top.max(0);
        let last_y = bottom.min(canvas_height as i128 - 1);
        if first_y <= last_y {
            for y in first_y..=last_y {
                let normalized_y = if radius_y == 0.0 {
                    0.0
                } else {
                    (y as f64 - center_y) / radius_y
                };
                let horizontal_radius =
                    radius_x * (1.0 - normalized_y * normalized_y).max(0.0).sqrt();
                append_nearest_ellipse_pixels(
                    &mut pixels,
                    center_x - horizontal_radius,
                    y,
                    true,
                    canvas_width,
                    canvas_height,
                );
                append_nearest_ellipse_pixels(
                    &mut pixels,
                    center_x + horizontal_radius,
                    y,
                    true,
                    canvas_width,
                    canvas_height,
                );
            }
        }
    } else {
        let first_x = left.max(0);
        let last_x = right.min(canvas_width as i128 - 1);
        if first_x <= last_x {
            for x in first_x..=last_x {
                let normalized_x = if radius_x == 0.0 {
                    0.0
                } else {
                    (x as f64 - center_x) / radius_x
                };
                let vertical_radius =
                    radius_y * (1.0 - normalized_x * normalized_x).max(0.0).sqrt();
                append_nearest_ellipse_pixels(
                    &mut pixels,
                    center_y - vertical_radius,
                    x,
                    false,
                    canvas_width,
                    canvas_height,
                );
                append_nearest_ellipse_pixels(
                    &mut pixels,
                    center_y + vertical_radius,
                    x,
                    false,
                    canvas_width,
                    canvas_height,
                );
            }
        }
    }

    pixels.sort_unstable_by_key(|&(x, y)| (y, x));
    pixels.dedup();
    pixels
}

fn append_nearest_ellipse_pixels(
    pixels: &mut Vec<(usize, usize)>,
    coordinate: f64,
    fixed_coordinate: i128,
    vertical_scan: bool,
    canvas_width: usize,
    canvas_height: usize,
) {
    let lower = coordinate.floor() as i128;
    let fraction = coordinate - lower as f64;
    let candidates = if (fraction - 0.5).abs() < f64::EPSILON * 4.0 {
        [Some(lower), Some(lower + 1)]
    } else {
        [Some(coordinate.round() as i128), None]
    };

    for candidate in candidates.into_iter().flatten() {
        let (x, y) = if vertical_scan {
            (candidate, fixed_coordinate)
        } else {
            (fixed_coordinate, candidate)
        };
        if x >= 0 && y >= 0 && x < canvas_width as i128 && y < canvas_height as i128 {
            pixels.push((x as usize, y as usize));
        }
    }
}

#[cfg(test)]
fn shape_preview_pixels(
    tool: Tool,
    from: (isize, isize),
    to: (isize, isize),
    width: usize,
    height: usize,
    brush_size: usize,
    brush_shape: BrushShape,
) -> Vec<(usize, usize)> {
    shape_preview_pixels_with_thickness(tool, from, to, width, height, brush_size, brush_shape, 1)
}

fn shape_preview_pixels_with_thickness(
    tool: Tool,
    from: (isize, isize),
    to: (isize, isize),
    width: usize,
    height: usize,
    brush_size: usize,
    brush_shape: BrushShape,
    line_thickness: usize,
) -> Vec<(usize, usize)> {
    rasterized_shape_pixels_with_thickness(
        tool,
        from,
        to,
        width,
        height,
        brush_size,
        brush_shape,
        line_thickness,
    )
}

fn shape_preview_outline_edges(pixels: &[(usize, usize)]) -> Vec<((usize, usize), (usize, usize))> {
    let occupied: std::collections::HashSet<_> = pixels.iter().copied().collect();
    let mut seen = std::collections::HashSet::new();
    let mut horizontal_edges = std::collections::BTreeMap::<usize, Vec<usize>>::new();
    let mut vertical_edges = std::collections::BTreeMap::<usize, Vec<usize>>::new();

    for &(x, y) in pixels {
        if !seen.insert((x, y)) {
            continue;
        }
        if y == 0 || !occupied.contains(&(x, y - 1)) {
            horizontal_edges.entry(y).or_default().push(x);
        }
        if !occupied.contains(&(x.saturating_add(1), y)) {
            vertical_edges
                .entry(x.saturating_add(1))
                .or_default()
                .push(y);
        }
        if !occupied.contains(&(x, y.saturating_add(1))) {
            horizontal_edges
                .entry(y.saturating_add(1))
                .or_default()
                .push(x);
        }
        if x == 0 || !occupied.contains(&(x - 1, y)) {
            vertical_edges.entry(x).or_default().push(y);
        }
    }

    let mut edges = Vec::new();
    for (y, starts) in horizontal_edges {
        for (start, end) in merge_shape_preview_spans(starts) {
            edges.push(((start, y), (end, y)));
        }
    }
    for (x, starts) in vertical_edges {
        for (start, end) in merge_shape_preview_spans(starts) {
            edges.push(((x, start), (x, end)));
        }
    }

    edges
}

fn merge_shape_preview_spans(mut starts: Vec<usize>) -> Vec<(usize, usize)> {
    starts.sort_unstable();
    starts.dedup();
    let Some(&first) = starts.first() else {
        return Vec::new();
    };

    let mut spans = Vec::new();
    let mut start = first;
    let mut end = first.saturating_add(1);
    for next in starts.into_iter().skip(1) {
        if next == end {
            end = end.saturating_add(1);
        } else {
            spans.push((start, end));
            start = next;
            end = next.saturating_add(1);
        }
    }
    spans.push((start, end));
    spans
}

fn brush_damage_region(
    from: (isize, isize),
    to: (isize, isize),
    brush_size: usize,
    canvas_width: usize,
    canvas_height: usize,
) -> Option<Region> {
    if brush_size == 0 {
        return None;
    }
    let size = brush_size as i128;
    let offset = (size - 1) / 2;
    let left = (from.0.min(to.0) as i128 - offset).clamp(0, canvas_width as i128);
    let top = (from.1.min(to.1) as i128 - offset).clamp(0, canvas_height as i128);
    let right = (from.0.max(to.0) as i128 - offset + size).clamp(0, canvas_width as i128);
    let bottom = (from.1.max(to.1) as i128 - offset + size).clamp(0, canvas_height as i128);
    if right <= left || bottom <= top {
        return None;
    }
    Some(Region::new(
        left as usize,
        top as usize,
        (right - left) as usize,
        (bottom - top) as usize,
    ))
}

fn merge_regions(first: Region, second: Region) -> Region {
    let left = first.x.min(second.x);
    let top = first.y.min(second.y);
    let right = (first.x + first.width).max(second.x + second.width);
    let bottom = (first.y + first.height).max(second.y + second.height);
    Region::new(left, top, right - left, bottom - top)
}

fn is_brush_tool(tool: Tool) -> bool {
    matches!(tool, Tool::Pencil | Tool::Eraser)
}

fn editor_shortcuts_enabled(wants_keyboard_input: bool) -> bool {
    !wants_keyboard_input
}

fn paste_shortcut_pressed(input: &egui::InputState) -> bool {
    input.modifiers.command && input.key_pressed(egui::Key::V)
}

fn should_continue_stroke(tool: Option<Tool>, button_down: bool, response_dragged: bool) -> bool {
    button_down && (tool.is_some_and(is_brush_tool) || response_dragged)
}

fn stroke_release_detected(button_down: bool, button_released: bool, drag_stopped: bool) -> bool {
    button_released || drag_stopped || !button_down
}

fn brush_preview_outline_color(brush_size: usize, hovered_color: Option<Rgba>) -> Color32 {
    hovered_color
        .filter(|color| brush_size == 1 && color.0[3] > 0)
        .map(|color| Color32::from_rgb(255 - color.0[0], 255 - color.0[1], 255 - color.0[2]))
        .unwrap_or(Color32::WHITE)
}

fn accumulate_brush_scroll(remainder: f32, scroll_y: f32) -> (i32, f32) {
    let total = remainder + scroll_y;
    let steps = (total / BRUSH_SCROLL_STEP).trunc() as i32;
    (steps, total - steps as f32 * BRUSH_SCROLL_STEP)
}

fn is_quick_middle_click(duration: Duration, distance: f32) -> bool {
    duration <= Duration::from_millis(250) && distance <= MIDDLE_CLICK_MAX_DISTANCE
}

fn normalized_wheel_delta(unit: egui::MouseWheelUnit, delta: f32) -> f32 {
    match unit {
        egui::MouseWheelUnit::Point => delta,
        egui::MouseWheelUnit::Line => delta * BRUSH_SCROLL_STEP,
        egui::MouseWheelUnit::Page => delta * BRUSH_SCROLL_STEP * 4.0,
    }
}

fn normalized_brush_wheel_delta(unit: egui::MouseWheelUnit, delta_y: f32) -> f32 {
    match unit {
        egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => {
            delta_y.signum() * BRUSH_SCROLL_STEP
        }
        egui::MouseWheelUnit::Point if delta_y.abs() >= BRUSH_SCROLL_STEP => {
            delta_y.signum() * BRUSH_SCROLL_STEP
        }
        egui::MouseWheelUnit::Point => delta_y,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct CanvasWheelInput {
    zoom_delta: f32,
    brush_delta: f32,
    pan_delta: Vec2,
}

fn canvas_wheel_input(events: &[egui::Event], ctrl_down: bool) -> CanvasWheelInput {
    let mut wheel = CanvasWheelInput::default();
    for event in events {
        if let egui::Event::MouseWheel {
            unit,
            delta,
            modifiers,
        } = event
        {
            if delta.x.abs() <= f32::EPSILON && delta.y.abs() <= f32::EPSILON {
                continue;
            }
            let delta = Vec2::new(
                normalized_wheel_delta(*unit, delta.x),
                normalized_wheel_delta(*unit, delta.y),
            );
            if modifiers.ctrl || ctrl_down {
                wheel.brush_delta += normalized_brush_wheel_delta(*unit, delta.y);
            } else if modifiers.alt {
                wheel.zoom_delta += delta.y;
            } else if modifiers.shift {
                wheel.pan_delta.x += if delta.x.abs() > f32::EPSILON {
                    delta.x
                } else {
                    delta.y
                };
            } else {
                wheel.zoom_delta += delta.y;
                wheel.pan_delta.x += delta.x;
            }
        }
    }
    wheel
}

fn adjust_brush_size_by_steps(brush_size: usize, steps: i32) -> usize {
    if steps > 0 {
        brush_size.saturating_add(steps as usize)
    } else if steps < 0 {
        brush_size
            .saturating_sub(steps.unsigned_abs() as usize)
            .max(1)
    } else {
        brush_size.max(1)
    }
}

fn adjust_tool_settings_for_wheel(
    tool_settings: &mut [ToolSettings; TOOL_COUNT],
    tool: Tool,
    steps: i32,
) {
    let settings = &mut tool_settings[tool.index()];
    match tool {
        Tool::Pencil | Tool::Eraser | Tool::Line => {
            settings.brush_size = adjust_brush_size_by_steps(settings.brush_size, steps);
        }
        Tool::Rectangle | Tool::Ellipse => {
            settings.line_thickness = adjust_brush_size_by_steps(settings.line_thickness, steps);
        }
        _ => {}
    }
}

fn adjust_button_tool_settings_for_wheel(
    tool_settings: &mut [ToolSettings; TOOL_COUNT],
    left_tool: Tool,
    right_tool: Tool,
    target: BrushWheelTarget,
    steps: i32,
) {
    if target != BrushWheelTarget::Right {
        adjust_tool_settings_for_wheel(tool_settings, left_tool, steps);
    }
    if target != BrushWheelTarget::Left
        && (target != BrushWheelTarget::Both || right_tool != left_tool)
    {
        adjust_tool_settings_for_wheel(tool_settings, right_tool, steps);
    }
}

fn pending_brush_button(
    stroke_button: Option<egui::PointerButton>,
    primary_down: bool,
    secondary_down: bool,
    left_tool: Tool,
    right_tool: Tool,
) -> Option<egui::PointerButton> {
    if stroke_button.is_some() {
        return None;
    }
    if primary_down && is_brush_tool(left_tool) {
        Some(egui::PointerButton::Primary)
    } else if secondary_down && is_brush_tool(right_tool) {
        Some(egui::PointerButton::Secondary)
    } else {
        None
    }
}

fn canvas_pan_gesture_active(
    middle_down: bool,
    space_down: bool,
    primary_down: bool,
    secondary_down: bool,
    left_tool: Tool,
    right_tool: Tool,
) -> bool {
    middle_down
        || (space_down && primary_down)
        || (primary_down && left_tool == Tool::Hand)
        || (secondary_down && right_tool == Tool::Hand)
}

fn assign_tool_to_button(
    left_tool: &mut Tool,
    right_tool: &mut Tool,
    tool: Tool,
    button: egui::PointerButton,
) {
    match button {
        egui::PointerButton::Primary => *left_tool = tool,
        egui::PointerButton::Secondary => *right_tool = tool,
        _ => {}
    }
}

fn checkerboard_needs_downsampling(scale: f32, checker_size: usize) -> bool {
    scale * (checker_size.max(1) as f32) < MIN_CHECKER_SCREEN_SIZE
}

fn checkerboard_average(light: Color32, dark: Color32) -> Color32 {
    let average = |a: u8, b: u8| ((a as u16 + b as u16) / 2) as u8;
    Color32::from_rgba_unmultiplied(
        average(light.r(), dark.r()),
        average(light.g(), dark.g()),
        average(light.b(), dark.b()),
        average(light.a(), dark.a()),
    )
}

fn checkerboard_image(light: Color32, dark: Color32) -> egui::ColorImage {
    egui::ColorImage {
        size: [2, 2],
        pixels: vec![light, dark, dark, light],
    }
}

fn checkerboard_uv(canvas: Rect, scale: f32, checker_size: usize) -> Rect {
    let cycle_size = checker_size.max(1).saturating_mul(2) as f32;
    let scale = scale.max(MIN_CANVAS_ZOOM);
    Rect::from_min_max(
        Pos2::ZERO,
        Pos2::new(
            canvas.width() / scale / cycle_size,
            canvas.height() / scale / cycle_size,
        ),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tool {
    Pencil,
    Eraser,
    Fill,
    Picker,
    Line,
    Rectangle,
    FilledRectangle,
    Ellipse,
    FilledEllipse,
    Select,
    Hand,
}

impl Tool {
    fn index(self) -> usize {
        match self {
            Self::Pencil => 0,
            Self::Eraser => 1,
            Self::Fill => 2,
            Self::Picker => 3,
            Self::Line => 4,
            Self::Rectangle => 5,
            Self::FilledRectangle => 6,
            Self::Ellipse => 7,
            Self::FilledEllipse => 8,
            Self::Select => 9,
            Self::Hand => 10,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Pencil => "Pencil",
            Self::Eraser => "Eraser",
            Self::Fill => "Fill",
            Self::Picker => "Color picker",
            Self::Line => "Line",
            Self::Rectangle => "Rectangle",
            Self::FilledRectangle => "Filled rectangle",
            Self::Ellipse => "Ellipse",
            Self::FilledEllipse => "Filled ellipse",
            Self::Select => "Select",
            Self::Hand => "Hand",
        }
    }
}

const TOOL_COUNT: usize = 11;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ToolSettings {
    brush_size: usize,
    brush_shape: BrushShape,
    line_thickness: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum BrushWheelTarget {
    #[default]
    Both,
    Left,
    Right,
}

impl BrushWheelTarget {
    fn label(self) -> &'static str {
        match self {
            Self::Both => "Both buttons",
            Self::Left => "Left button",
            Self::Right => "Right button",
        }
    }
}

impl Default for ToolSettings {
    fn default() -> Self {
        Self {
            brush_size: 1,
            brush_shape: BrushShape::Square,
            line_thickness: 1,
        }
    }
}

struct MiddleClick {
    started_at: Instant,
    start_position: Pos2,
    pixel: (usize, usize),
    moved: bool,
}

struct PastePreview {
    buffer: Arc<PixelBuffer>,
    texture: TextureHandle,
    texture_size: [usize; 2],
    rendered_width: usize,
    rendered_height: usize,
    rendered_rotation: f32,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    rotation: f32,
    dragging: Option<PasteDrag>,
}

#[derive(Clone, Copy)]
enum PasteDrag {
    Move {
        offset: Vec2,
    },
    Resize {
        start: Pos2,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        rotation: f32,
        corner: PasteCorner,
    },
    Rotate {
        last_angle: f32,
        center: Vec2,
    },
}

#[derive(Clone, Copy)]
enum PasteCorner {
    TopLeft,
    TopRight,
    BottomRight,
    BottomLeft,
}

impl PasteCorner {
    fn directions(self) -> (f32, f32) {
        match self {
            Self::TopLeft => (-1.0, -1.0),
            Self::TopRight => (1.0, -1.0),
            Self::BottomRight => (1.0, 1.0),
            Self::BottomLeft => (-1.0, 1.0),
        }
    }
}

fn rotate_paste_vector(vector: Vec2, rotation: f32) -> Vec2 {
    let (sine, cosine) = rotation.sin_cos();
    Vec2::new(
        vector.x * cosine - vector.y * sine,
        vector.x * sine + vector.y * cosine,
    )
}

fn normalized_rotation_components(rotation: f32) -> (f64, f64) {
    let mut cosine = rotation.cos() as f64;
    let mut sine = rotation.sin() as f64;
    if cosine.abs() < 1e-6 {
        cosine = 0.0;
    } else if (cosine.abs() - 1.0).abs() < 1e-6 {
        cosine = cosine.signum();
    }
    if sine.abs() < 1e-6 {
        sine = 0.0;
    } else if (sine.abs() - 1.0).abs() < 1e-6 {
        sine = sine.signum();
    }
    (cosine, sine)
}

fn rotated_pixel_dimensions(width: usize, height: usize, rotation: f32) -> Option<(usize, usize)> {
    if width == 0 || height == 0 || !rotation.is_finite() {
        return None;
    }
    let (cosine, sine) = normalized_rotation_components(rotation);
    Some((
        (width as f64 * cosine.abs() + height as f64 * sine.abs()).ceil() as usize,
        (width as f64 * sine.abs() + height as f64 * cosine.abs()).ceil() as usize,
    ))
}

fn snap_paste_position(position: f32) -> f32 {
    position.round()
}

fn paste_rotation_delta(start_angle: f32, current_angle: f32) -> f32 {
    (current_angle - start_angle + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI
}

fn snapped_paste_transform(x: f32, y: f32, width: f32, height: f32, rotation: f32) -> (f32, f32) {
    let center = Vec2::new(x + width * 0.5, y + height * 0.5);
    let output_size = rotated_pixel_dimensions(width as usize, height as usize, rotation)
        .unwrap_or((width as usize, height as usize));
    let output_width = output_size.0 as f32;
    let output_height = output_size.1 as f32;
    let snapped_center = Vec2::new(
        snap_paste_position(center.x - output_width * 0.5) + output_width * 0.5,
        snap_paste_position(center.y - output_height * 0.5) + output_height * 0.5,
    );
    (
        snapped_center.x - width * 0.5,
        snapped_center.y - height * 0.5,
    )
}

fn resize_paste_preview(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    rotation: f32,
    corner: PasteCorner,
    delta: Vec2,
    uniform: bool,
    max_width: f32,
    max_height: f32,
) -> (f32, f32, f32, f32) {
    let (direction_x, direction_y) = corner.directions();
    let width = width.max(1.0);
    let height = height.max(1.0);
    let (new_width, new_height) = if uniform {
        let scale_delta = (direction_x * delta.x * width + direction_y * delta.y * height)
            / (width * width + height * height);
        let min_scale = (1.0 / width).max(1.0 / height);
        let max_scale = (max_width.max(1.0) / width).min(max_height.max(1.0) / height);
        let scale = (1.0 + scale_delta).clamp(min_scale, max_scale.max(min_scale));
        (
            (width * scale).round().clamp(1.0, max_width.max(1.0)),
            (height * scale).round().clamp(1.0, max_height.max(1.0)),
        )
    } else {
        (
            (width + direction_x * delta.x)
                .round()
                .clamp(1.0, max_width.max(1.0)),
            (height + direction_y * delta.y)
                .round()
                .clamp(1.0, max_height.max(1.0)),
        )
    };

    let center = Vec2::new(x + width * 0.5, y + height * 0.5);
    let opposite_corner = Vec2::new(-direction_x, -direction_y);
    let anchor = center
        + rotate_paste_vector(
            Vec2::new(
                opposite_corner.x * width * 0.5,
                opposite_corner.y * height * 0.5,
            ),
            rotation,
        );
    let new_center = anchor
        - rotate_paste_vector(
            Vec2::new(
                opposite_corner.x * new_width * 0.5,
                opposite_corner.y * new_height * 0.5,
            ),
            rotation,
        );
    (
        new_center.x - new_width * 0.5,
        new_center.y - new_height * 0.5,
        new_width,
        new_height,
    )
}

fn trim_transparent_buffer(buffer: PixelBuffer) -> Option<(PixelBuffer, usize, usize)> {
    let mut left = buffer.width;
    let mut top = buffer.height;
    let mut right = 0;
    let mut bottom = 0;
    for (index, pixel) in buffer.pixels.iter().enumerate() {
        if pixel.0[3] == 0 {
            continue;
        }
        let x = index % buffer.width;
        let y = index / buffer.width;
        left = left.min(x);
        top = top.min(y);
        right = right.max(x + 1);
        bottom = bottom.max(y + 1);
    }
    if right <= left || bottom <= top {
        return None;
    }

    let width = right - left;
    let height = bottom - top;
    let mut pixels = Vec::with_capacity(width.checked_mul(height)?);
    for y in top..bottom {
        let start = y * buffer.width + left;
        pixels.extend_from_slice(&buffer.pixels[start..start + width]);
    }
    Some((
        PixelBuffer {
            width,
            height,
            pixels,
        },
        left,
        top,
    ))
}

fn resize_pixel_buffer(buffer: &PixelBuffer, width: usize, height: usize) -> Option<PixelBuffer> {
    let pixel_count = width.checked_mul(height)?;
    if width == 0 || height == 0 || buffer.width == 0 || buffer.height == 0 {
        return None;
    }
    let mut pixels = vec![Rgba::TRANSPARENT; pixel_count];
    for y in 0..height {
        for x in 0..width {
            let source_x = (((x as f64 + 0.5) * buffer.width as f64 / width as f64).floor()
                as usize)
                .min(buffer.width - 1);
            let source_y = (((y as f64 + 0.5) * buffer.height as f64 / height as f64).floor()
                as usize)
                .min(buffer.height - 1);
            pixels[y * width + x] = buffer.pixels[source_y * buffer.width + source_x];
        }
    }
    Some(PixelBuffer {
        width,
        height,
        pixels,
    })
}

fn transform_paste_buffer(
    buffer: &PixelBuffer,
    width: usize,
    height: usize,
    rotation: f32,
) -> Option<PixelBuffer> {
    rotate_pixel_buffer(resize_pixel_buffer(buffer, width, height)?, rotation)
}

fn pixel_buffer_color_image(buffer: &PixelBuffer) -> ColorImage {
    ColorImage {
        size: [buffer.width, buffer.height],
        pixels: buffer
            .pixels
            .iter()
            .map(|pixel| {
                Color32::from_rgba_unmultiplied(pixel.0[0], pixel.0[1], pixel.0[2], pixel.0[3])
            })
            .collect(),
    }
}

fn rotate_pixel_buffer(buffer: PixelBuffer, rotation: f32) -> Option<PixelBuffer> {
    if !rotation.is_finite() || buffer.width == 0 || buffer.height == 0 {
        return None;
    }
    let (cosine, sine) = normalized_rotation_components(rotation);
    let (rotated_width, rotated_height) =
        rotated_pixel_dimensions(buffer.width, buffer.height, rotation)?;
    let pixel_count = rotated_width.checked_mul(rotated_height)?;
    let mut pixels = vec![Rgba::TRANSPARENT; pixel_count];
    let source_center_x = buffer.width as f64 * 0.5;
    let source_center_y = buffer.height as f64 * 0.5;
    let target_center_x = rotated_width as f64 * 0.5;
    let target_center_y = rotated_height as f64 * 0.5;
    for y in 0..rotated_height {
        for x in 0..rotated_width {
            let target_x = x as f64 + 0.5 - target_center_x;
            let target_y = y as f64 + 0.5 - target_center_y;
            let source_x = (cosine * target_x + sine * target_y + source_center_x).floor();
            let source_y = (-sine * target_x + cosine * target_y + source_center_y).floor();
            if source_x >= 0.0
                && source_y >= 0.0
                && source_x < buffer.width as f64
                && source_y < buffer.height as f64
            {
                pixels[y * rotated_width + x] =
                    buffer.pixels[source_y as usize * buffer.width + source_x as usize];
            }
        }
    }
    Some(PixelBuffer {
        width: rotated_width,
        height: rotated_height,
        pixels,
    })
}

struct DrawingDocument {
    project: PixelProject,
    history: History,
    project_path: String,
    dirty: bool,
    zoom: f32,
    view_initialized: bool,
    tool_settings: Option<[ToolSettings; TOOL_COUNT]>,
}

#[derive(Clone, PartialEq)]
struct EditorSettings {
    tile_size: usize,
    show_tile_grid: bool,
    checker_light: Color32,
    checker_dark: Color32,
    checker_size: usize,
    checkerboard_enabled: bool,
    pixel_grid_enabled: bool,
    pixel_grid_min_zoom: f32,
    pixel_grid_color: Color32,
    workspace_background: Color32,
    onion_skin: bool,
    onion_color: Color32,
    onion_next_color: Color32,
    onion_opacity: u8,
    playback_speed: f32,
    ui_scale: f32,
    applied_ui_scale: f32,
    crosshair_cursor: bool,
    remember_tool_settings_per_document: bool,
    brush_wheel_target: BrushWheelTarget,
    show_settings: bool,
    onion_settings_changed: bool,
}

impl Default for EditorSettings {
    fn default() -> Self {
        Self {
            tile_size: 16,
            show_tile_grid: false,
            checker_light: Color32::from_rgb(151, 151, 151),
            checker_dark: Color32::from_rgb(111, 111, 111),
            checker_size: 1,
            checkerboard_enabled: true,
            pixel_grid_enabled: false,
            pixel_grid_min_zoom: 8.0,
            pixel_grid_color: Color32::from_rgba_unmultiplied(12, 14, 20, 72),
            workspace_background: Color32::from_rgb(31, 32, 38),
            onion_skin: false,
            onion_color: Color32::from_rgb(255, 55, 120),
            onion_next_color: Color32::from_rgb(89, 214, 210),
            onion_opacity: 110,
            playback_speed: 1.0,
            ui_scale: 1.0,
            applied_ui_scale: 1.0,
            crosshair_cursor: true,
            remember_tool_settings_per_document: false,
            brush_wheel_target: BrushWheelTarget::Both,
            show_settings: false,
            onion_settings_changed: false,
        }
    }
}

fn restore_all_settings(settings: &mut EditorSettings) {
    let show_settings = settings.show_settings;
    *settings = EditorSettings::default();
    settings.show_settings = show_settings;
    settings.applied_ui_scale = settings.ui_scale;
    settings.onion_settings_changed = true;
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RenameTarget {
    Document(usize),
    Layer(usize),
}

struct PixelEditorApp {
    project: PixelProject,
    history: History,
    documents: Vec<DrawingDocument>,
    active_document: usize,
    left_tool: Tool,
    right_tool: Tool,
    stroke_tool: Option<Tool>,
    stroke_button: Option<egui::PointerButton>,
    stroke_edit_started: bool,
    color: Color32,
    tool_settings: [ToolSettings; TOOL_COUNT],
    remember_tool_settings_per_document: bool,
    brush_scroll_remainder: f32,
    zoom: f32,
    canvas_pan: Vec2,
    canvas_panning: bool,
    middle_click: Option<MiddleClick>,
    fit_canvas_requested: bool,
    canvas_width: usize,
    canvas_height: usize,
    show_new_canvas_dialog: bool,
    show_resize_canvas_dialog: bool,
    pending_close_document: Option<usize>,
    close_confirmation_for_app: bool,
    app_close_allowed: bool,
    #[cfg(target_arch = "wasm32")]
    unload_listener: Option<eframe::wasm_bindgen::JsValue>,
    #[cfg(target_arch = "wasm32")]
    close_requested_by_app: bool,
    dragging_document: Option<usize>,
    drag_start_position: Option<Pos2>,
    drag_pointer_offset_x: f32,
    rename_target: Option<RenameTarget>,
    rename_buffer: String,
    rename_focus_requested: bool,
    project_path: String,
    #[cfg(not(target_arch = "wasm32"))]
    export_path: String,
    status: String,
    dirty: bool,
    canvas_texture: Option<TextureHandle>,
    canvas_texture_dirty: bool,
    canvas_texture_dirty_region: Option<Region>,
    onion_texture: Option<TextureHandle>,
    checkerboard_texture: Option<TextureHandle>,
    checkerboard_colors: Option<(Color32, Color32)>,
    last_pixel: Option<(isize, isize)>,
    last_brush_pixel: Option<(isize, isize)>,
    stroke_start: Option<(isize, isize)>,
    selection: Option<SelectionMask>,
    selection_before_drag: Option<SelectionMask>,
    selection_mode: SelectionMode,
    selection_operation: SelectionOperation,
    selection_path: Vec<(isize, isize)>,
    clipboard: Option<Arc<PixelBuffer>>,
    clipboard_origin: Option<(usize, usize)>,
    paste_preview: Option<PastePreview>,
    import_path: String,
    effect_choice: usize,
    record_opacity: bool,
    #[cfg(not(target_arch = "wasm32"))]
    spritesheet_path: String,
    #[cfg(not(target_arch = "wasm32"))]
    gif_path: String,
    tile_name: String,
    active_tile: usize,
    settings: Arc<Mutex<EditorSettings>>,
    playing: bool,
    playback_reverse: bool,
    timeline_expanded: bool,
    dragging_frame: Option<usize>,
    dragging_layer: Option<usize>,
    last_tick: Instant,
    audio_playback_buffer: Option<Vec<u8>>,
    #[cfg(target_arch = "wasm32")]
    browser_file_sender: std::sync::mpsc::Sender<BrowserFile>,
    #[cfg(target_arch = "wasm32")]
    browser_file_receiver: std::sync::mpsc::Receiver<BrowserFile>,
}

impl Default for PixelEditorApp {
    fn default() -> Self {
        #[cfg(target_arch = "wasm32")]
        let (browser_file_sender, browser_file_receiver) = std::sync::mpsc::channel();
        let project = PixelProject::new(64, 64).expect("valid default dimensions");

        Self {
            project: project.clone(),
            history: History::default(),
            documents: vec![DrawingDocument {
                project,
                history: History::default(),
                project_path: String::new(),
                dirty: false,
                zoom: 8.0,
                view_initialized: false,
                tool_settings: None,
            }],
            active_document: 0,
            left_tool: Tool::Pencil,
            right_tool: Tool::Eraser,
            stroke_tool: None,
            stroke_button: None,
            stroke_edit_started: false,
            color: Color32::from_rgb(240, 92, 82),
            tool_settings: [ToolSettings::default(); TOOL_COUNT],
            remember_tool_settings_per_document: false,
            brush_scroll_remainder: 0.0,
            zoom: 8.0,
            canvas_pan: Vec2::ZERO,
            canvas_panning: false,
            middle_click: None,
            fit_canvas_requested: true,
            canvas_width: 64,
            canvas_height: 64,
            show_new_canvas_dialog: false,
            show_resize_canvas_dialog: false,
            pending_close_document: None,
            close_confirmation_for_app: false,
            app_close_allowed: false,
            #[cfg(target_arch = "wasm32")]
            unload_listener: None,
            #[cfg(target_arch = "wasm32")]
            close_requested_by_app: false,
            dragging_document: None,
            drag_start_position: None,
            drag_pointer_offset_x: 0.0,
            rename_target: None,
            rename_buffer: String::new(),
            rename_focus_requested: false,
            project_path: String::new(),
            #[cfg(not(target_arch = "wasm32"))]
            export_path: String::new(),
            status: "Listo · 64 × 64 px".to_owned(),
            dirty: false,
            canvas_texture: None,
            canvas_texture_dirty: false,
            canvas_texture_dirty_region: None,
            onion_texture: None,
            checkerboard_texture: None,
            checkerboard_colors: None,
            last_pixel: None,
            last_brush_pixel: None,
            stroke_start: None,
            selection: None,
            selection_before_drag: None,
            selection_mode: SelectionMode::default(),
            selection_operation: SelectionOperation::default(),
            selection_path: Vec::new(),
            clipboard: None,
            clipboard_origin: None,
            paste_preview: None,
            import_path: String::new(),
            effect_choice: 0,
            record_opacity: false,
            #[cfg(not(target_arch = "wasm32"))]
            spritesheet_path: String::new(),
            #[cfg(not(target_arch = "wasm32"))]
            gif_path: String::new(),
            tile_name: "Tile".to_owned(),
            active_tile: 0,
            settings: Arc::new(Mutex::new(EditorSettings::default())),
            playing: false,
            playback_reverse: false,
            timeline_expanded: true,
            dragging_frame: None,
            dragging_layer: None,
            last_tick: Instant::now(),
            audio_playback_buffer: None,
            #[cfg(target_arch = "wasm32")]
            browser_file_sender,
            #[cfg(target_arch = "wasm32")]
            browser_file_receiver,
        }
    }
}

impl PixelEditorApp {
    fn switch_document(&mut self, index: usize) {
        if index >= self.documents.len() || index == self.active_document {
            return;
        }
        if self.rename_target.is_some() {
            self.finish_rename(false);
        }

        let previous_index = self.active_document;
        {
            let previous = &mut self.documents[previous_index];
            std::mem::swap(&mut self.project, &mut previous.project);
            std::mem::swap(&mut self.history, &mut previous.history);
            std::mem::swap(&mut self.project_path, &mut previous.project_path);
            std::mem::swap(&mut self.dirty, &mut previous.dirty);
            previous.zoom = self.zoom;
            if self.remember_tool_settings_per_document {
                previous.tool_settings = Some(self.tool_settings);
            }
        }
        {
            let next = &mut self.documents[index];
            std::mem::swap(&mut self.project, &mut next.project);
            std::mem::swap(&mut self.history, &mut next.history);
            std::mem::swap(&mut self.project_path, &mut next.project_path);
            std::mem::swap(&mut self.dirty, &mut next.dirty);
            self.zoom = next.zoom;
            self.fit_canvas_requested = !next.view_initialized;
            if self.remember_tool_settings_per_document {
                self.tool_settings = next.tool_settings.unwrap_or(self.tool_settings);
            }
        }

        self.active_document = index;
        self.reset_document_view();
        self.status = format!("Active drawing: {}", self.project.name);
    }

    fn reset_document_view(&mut self) {
        self.canvas_width = self.project.width;
        self.canvas_height = self.project.height;
        self.canvas_texture = None;
        self.canvas_texture_dirty = false;
        self.canvas_texture_dirty_region = None;
        self.onion_texture = None;
        self.selection = None;
        self.selection_before_drag = None;
        self.selection_path.clear();
        self.paste_preview = None;
        self.active_tile = 0;
        self.last_pixel = None;
        self.last_brush_pixel = None;
        self.stroke_start = None;
        self.canvas_pan = Vec2::ZERO;
        self.playing = false;
        self.playback_reverse = false;
        self.stop_audio();
    }

    fn toggle_playback(&mut self, reverse: bool) {
        if self.playing && self.playback_reverse == reverse {
            self.playing = false;
            self.stop_audio();
        } else {
            self.playing = true;
            self.playback_reverse = reverse;
            self.last_tick = Instant::now();
            self.play_audio_cues();
        }
    }

    fn select_frame(&mut self, frame_index: usize) {
        if frame_index >= self.project.frames.len() || frame_index == self.project.current_frame {
            return;
        }
        self.project.current_frame = frame_index;
        self.canvas_texture = None;
        self.onion_texture = None;
        self.last_tick = Instant::now();
    }

    fn sync_tool_settings_mode(&mut self, remember_per_document: bool) {
        if self.remember_tool_settings_per_document == remember_per_document {
            return;
        }

        if remember_per_document {
            for document in &mut self.documents {
                document.tool_settings = Some(self.tool_settings);
            }
        } else {
            for document in &mut self.documents {
                document.tool_settings = None;
            }
        }
        self.remember_tool_settings_per_document = remember_per_document;
    }

    fn new_document_tool_settings(&self) -> Option<[ToolSettings; TOOL_COUNT]> {
        self.remember_tool_settings_per_document
            .then_some(self.tool_settings)
    }

    fn tool_brush_size(&self, tool: Tool) -> usize {
        self.tool_settings[tool.index()].brush_size.max(1)
    }

    fn tool_line_thickness(&self, tool: Tool) -> usize {
        self.tool_settings[tool.index()].line_thickness.max(1)
    }

    fn max_tool_interaction_size(&self) -> usize {
        [self.left_tool, self.right_tool]
            .into_iter()
            .map(|tool| match tool {
                Tool::Pencil | Tool::Eraser | Tool::Line => self.tool_brush_size(tool),
                Tool::Rectangle | Tool::Ellipse => self.tool_line_thickness(tool),
                _ => 1,
            })
            .max()
            .unwrap_or(1)
    }

    fn tool_settings_ui(
        ui: &mut egui::Ui,
        tool: Tool,
        settings: &mut ToolSettings,
        selection_mode: &mut SelectionMode,
        selection_operation: &mut SelectionOperation,
    ) {
        match tool {
            Tool::Pencil | Tool::Eraser | Tool::Line => {
                ui.horizontal(|ui| {
                    ui.label(if tool == Tool::Line {
                        "Thickness"
                    } else {
                        "Size"
                    });
                    let slider_width = (ui.available_width() - 62.0).max(40.0);
                    ui.add_sized(
                        Vec2::new(slider_width, 20.0),
                        egui::Slider::new(&mut settings.brush_size, 1..=32)
                            .show_value(false)
                            .clamping(egui::SliderClamping::Edits),
                    )
                    .on_hover_text("The slider goes up to 32 px; use the number for more");
                    let response = ui.add(
                        egui::DragValue::new(&mut settings.brush_size)
                            .speed(1.0)
                            .suffix(" px"),
                    );
                    if response.changed() {
                        settings.brush_size = settings.brush_size.max(1);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Shape");
                    egui::ComboBox::from_id_salt(("brush-shape-selector", tool.index()))
                        .selected_text(match settings.brush_shape {
                            BrushShape::Square => "Square",
                            BrushShape::Circle => "Circle",
                        })
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut settings.brush_shape,
                                BrushShape::Square,
                                "Square",
                            );
                            ui.selectable_value(
                                &mut settings.brush_shape,
                                BrushShape::Circle,
                                "Circle",
                            );
                        });
                });
            }
            Tool::Rectangle | Tool::Ellipse => {
                ui.add(
                    egui::Slider::new(&mut settings.line_thickness, 1..=16)
                        .text("Line thickness")
                        .suffix(" px"),
                );
            }
            Tool::Fill
            | Tool::Picker
            | Tool::FilledRectangle
            | Tool::FilledEllipse
            | Tool::Hand => {
                ui.label(egui::RichText::new("No configurable properties").weak());
            }
            Tool::Select => {
                ui.horizontal(|ui| {
                    ui.label("Shape");
                    egui::ComboBox::from_id_salt("selection-shape-selector")
                        .selected_text(match selection_mode {
                            SelectionMode::Rectangle => "Rectangle",
                            SelectionMode::Ellipse => "Ellipse",
                            SelectionMode::Circle => "Circle",
                            SelectionMode::Freehand => "Freehand lasso",
                        })
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                selection_mode,
                                SelectionMode::Rectangle,
                                "Rectangle",
                            );
                            ui.selectable_value(selection_mode, SelectionMode::Ellipse, "Ellipse");
                            ui.selectable_value(selection_mode, SelectionMode::Circle, "Circle");
                            ui.selectable_value(
                                selection_mode,
                                SelectionMode::Freehand,
                                "Freehand lasso",
                            );
                        });
                });
                ui.horizontal(|ui| {
                    ui.label("Operation");
                    egui::ComboBox::from_id_salt("selection-operation-selector")
                        .selected_text(match selection_operation {
                            SelectionOperation::Replace => "Replace",
                            SelectionOperation::Add => "Add",
                            SelectionOperation::Subtract => "Subtract",
                        })
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                selection_operation,
                                SelectionOperation::Replace,
                                "Replace",
                            );
                            ui.selectable_value(
                                selection_operation,
                                SelectionOperation::Add,
                                "Add",
                            );
                            ui.selectable_value(
                                selection_operation,
                                SelectionOperation::Subtract,
                                "Subtract",
                            );
                        });
                });
            }
        }
    }

    fn open_document_tab(&mut self, project: PixelProject, project_path: String, status: String) {
        let index = self.documents.len();
        let tool_settings = self.new_document_tool_settings();
        self.documents.push(DrawingDocument {
            project,
            history: History::default(),
            project_path,
            dirty: false,
            zoom: 8.0,
            view_initialized: false,
            tool_settings,
        });
        self.switch_document(index);
        self.status = status;
    }

    fn create_new_canvas(&mut self, width: usize, height: usize) {
        match PixelProject::new(width, height) {
            Ok(project) => {
                let status = format!("New {width} × {height} px canvas");
                if self.can_replace_active_canvas() {
                    let tool_settings = self.new_document_tool_settings();
                    self.project = project.clone();
                    self.history = History::default();
                    self.project_path.clear();
                    self.dirty = false;
                    self.documents[self.active_document] = DrawingDocument {
                        project,
                        history: History::default(),
                        project_path: String::new(),
                        dirty: false,
                        zoom: 8.0,
                        view_initialized: false,
                        tool_settings,
                    };
                    self.fit_canvas_requested = true;
                    self.reset_document_view();
                    self.status = status;
                } else {
                    self.open_document_tab(project, String::new(), status);
                }
            }
            Err(error) => self.status = error,
        }
    }

    fn can_replace_active_canvas(&self) -> bool {
        if self.documents.len() != 1
            || self.active_document != 0
            || self.dirty
            || !self.project_path.is_empty()
        {
            return false;
        }

        let project = &self.project;
        let Some(layer) = project.layers.first() else {
            return false;
        };
        let Some(frame) = project.frames.first() else {
            return false;
        };

        project.name == "Untitled"
            && project.fps == 12.0
            && project.layers.len() == 1
            && layer.name == "Layer 1"
            && layer.visible
            && layer.opacity == 255
            && layer.opacity_keyframes.is_empty()
            && layer.effects.is_empty()
            && project.frames.len() == 1
            && frame.cels.len() == 1
            && frame.link_group.is_none()
            && frame
                .cels
                .iter()
                .all(|cel| cel.pixels.iter().all(|pixel| *pixel == Rgba::TRANSPARENT))
            && project.tiles.is_empty()
            && project.audio_cues.is_empty()
    }

    fn request_close_document(&mut self, index: usize) {
        if self.documents.len() <= 1 || index >= self.documents.len() {
            return;
        }
        if self.rename_target.is_some() {
            self.finish_rename(false);
        }

        let dirty = if index == self.active_document {
            self.dirty
        } else {
            self.documents[index].dirty
        };
        if dirty {
            self.pending_close_document = Some(index);
        } else {
            self.close_document(index);
        }
    }

    fn close_document(&mut self, index: usize) {
        if self.documents.len() <= 1 || index >= self.documents.len() {
            return;
        }

        let name = if index == self.active_document {
            self.project.name.clone()
        } else {
            self.documents[index].project.name.clone()
        };
        if index == self.active_document {
            let next_index = if index + 1 < self.documents.len() {
                index + 1
            } else {
                index - 1
            };
            self.switch_document(next_index);
        }
        self.documents.remove(index);
        if self.active_document > index {
            self.active_document -= 1;
        }
        self.pending_close_document = None;
        self.status = format!("Drawing closed: {name}");
    }

    fn move_document(&mut self, source: usize, target: usize) {
        if source >= self.documents.len() || target >= self.documents.len() || source == target {
            return;
        }

        let document = self.documents.remove(source);
        self.documents.insert(target, document);
        if self.active_document == source {
            self.active_document = target;
        } else if source < self.active_document && target >= self.active_document {
            self.active_document -= 1;
        } else if source > self.active_document && target <= self.active_document {
            self.active_document += 1;
        }
    }

    fn has_unsaved_changes(&self) -> bool {
        self.dirty || self.documents.iter().any(|document| document.dirty)
    }

    fn unsaved_document_indices(&self) -> Vec<usize> {
        self.documents
            .iter()
            .enumerate()
            .filter_map(|(index, document)| {
                let dirty = if index == self.active_document {
                    self.dirty
                } else {
                    document.dirty
                };
                dirty.then_some(index)
            })
            .collect()
    }

    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    fn request_close_app(&mut self) {
        if self.pending_close_document.is_some() || !self.has_unsaved_changes() {
            return;
        }
        if self.rename_target.is_some() {
            self.finish_rename(false);
        }
        self.close_confirmation_for_app = true;
        self.pending_close_document = Some(self.active_document);
    }

    fn save_document_and_continue(
        &mut self,
        ctx: &egui::Context,
        index: usize,
        close_for_app: bool,
    ) {
        if close_for_app {
            self.save_all_documents(ctx);
            if !self.has_unsaved_changes() {
                self.finish_app_close(ctx);
            }
        } else {
            if index != self.active_document {
                self.switch_document(index);
            }
            self.save_project(ctx);
            if !self.dirty {
                self.close_document(index);
            }
        }
    }

    fn finish_app_close(&mut self, ctx: &egui::Context) {
        self.close_confirmation_for_app = false;
        self.pending_close_document = None;
        self.app_close_allowed = true;
        #[cfg(target_arch = "wasm32")]
        {
            let _ = ctx;
            self.set_browser_unload_guard(false);
            self.close_requested_by_app = true;
        }
        #[cfg(not(target_arch = "wasm32"))]
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn save_all_documents(&mut self, ctx: &egui::Context) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let active = self.active_document;
            for index in self.unsaved_document_indices() {
                if index != self.active_document {
                    self.switch_document(index);
                }
                self.save_project(ctx);
            }
            for index in self.unsaved_document_indices() {
                if index != self.active_document {
                    self.switch_document(index);
                }
                self.save_project_as(ctx);
            }
            if self.active_document != active {
                self.switch_document(active);
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let indices = self.unsaved_document_indices();
            if let Some(&first) = indices.first() {
                if first != self.active_document {
                    self.switch_document(first);
                }
                self.save_project(ctx);
            }
        }
    }

    fn close_confirmation_dialog(&mut self, ctx: &egui::Context) {
        let Some(index) = self.pending_close_document else {
            return;
        };
        let close_for_app = self.close_confirmation_for_app;
        if index >= self.documents.len() {
            self.pending_close_document = None;
            self.close_confirmation_for_app = false;
            return;
        }

        let title = if close_for_app {
            "Unsaved changes".to_owned()
        } else {
            self.document_name(index).to_owned()
        };
        let message = if close_for_app {
            let unsaved = self.unsaved_document_indices().len();
            if unsaved == 1 {
                format!("{} has unsaved changes.", self.document_name(index))
            } else {
                format!("There are {unsaved} drawings with unsaved changes.")
            }
        } else {
            format!("{} has unsaved changes.", title)
        };
        let mut open = true;
        let mut save_and_close = false;
        let mut discard_and_close = false;
        let mut cancel = false;
        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label(message);
                ui.horizontal(|ui| {
                    let save_label = if close_for_app {
                        "Save and quit"
                    } else {
                        "Save and close"
                    };
                    if ui.button(save_label).clicked() {
                        save_and_close = true;
                    }
                    let discard_label = if close_for_app {
                        "Quit without saving"
                    } else {
                        "Close without saving"
                    };
                    if ui.button(discard_label).clicked() {
                        discard_and_close = true;
                    }
                });
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });

        if cancel {
            open = false;
            self.pending_close_document = None;
            self.close_confirmation_for_app = false;
            #[cfg(not(target_arch = "wasm32"))]
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        if save_and_close {
            self.save_document_and_continue(ctx, index, close_for_app);
        } else if discard_and_close {
            if close_for_app {
                self.finish_app_close(ctx);
            } else {
                self.close_document(index);
            }
        } else if !open {
            self.pending_close_document = None;
            self.close_confirmation_for_app = false;
            #[cfg(not(target_arch = "wasm32"))]
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
    }

    fn document_name(&self, index: usize) -> &str {
        if index == self.active_document {
            &self.project.name
        } else {
            &self.documents[index].project.name
        }
    }

    fn resize_active_canvas(&mut self, width: usize, height: usize) {
        if width == self.project.width && height == self.project.height {
            self.status = "The canvas already has that size".to_owned();
            return;
        }

        self.project.begin_edit(&mut self.history);
        match self.project.resize_canvas(width, height) {
            Ok(()) => {
                self.canvas_width = width;
                self.canvas_height = height;
                self.canvas_texture = None;
                self.selection = None;
                self.selection_before_drag = None;
                self.selection_path.clear();
                self.paste_preview = None;
                self.fit_canvas_requested = true;
                self.mark_changed();
                self.status = format!("Canvas resized to {width} × {height} px");
            }
            Err(error) => self.status = error,
        }
    }

    fn canvas_dialogs(&mut self, ctx: &egui::Context) {
        if self.show_new_canvas_dialog {
            let mut open = self.show_new_canvas_dialog;
            let mut create = false;
            let mut cancel = false;
            egui::Window::new("New canvas")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Width");
                        ui.add(
                            egui::DragValue::new(&mut self.canvas_width)
                                .range(1..=pixelpro_core::MAX_DIMENSION)
                                .suffix(" px"),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("Height");
                        ui.add(
                            egui::DragValue::new(&mut self.canvas_height)
                                .range(1..=pixelpro_core::MAX_DIMENSION)
                                .suffix(" px"),
                        );
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Create canvas").clicked() {
                            create = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                    });
                });
            if cancel {
                open = false;
            }
            self.show_new_canvas_dialog = open && !create;
            if create {
                self.create_new_canvas(self.canvas_width, self.canvas_height);
            }
        }

        if self.show_resize_canvas_dialog {
            let mut open = self.show_resize_canvas_dialog;
            let mut resize = false;
            let mut cancel = false;
            egui::Window::new("Resize canvas")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Width");
                        ui.add(
                            egui::DragValue::new(&mut self.canvas_width)
                                .range(1..=pixelpro_core::MAX_DIMENSION)
                                .suffix(" px"),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("Height");
                        ui.add(
                            egui::DragValue::new(&mut self.canvas_height)
                                .range(1..=pixelpro_core::MAX_DIMENSION)
                                .suffix(" px"),
                        );
                    });
                    ui.label("The content keeps its top-left corner; resizing smaller crops it.");
                    ui.horizontal(|ui| {
                        if ui.button("Aplicar").clicked() {
                            resize = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                    });
                });
            if cancel {
                open = false;
            }
            self.show_resize_canvas_dialog = open && !resize;
            if resize {
                self.resize_active_canvas(self.canvas_width, self.canvas_height);
            }
        }
    }

    fn settings_snapshot(&self) -> EditorSettings {
        self.settings
            .lock()
            .expect("settings state is locked")
            .clone()
    }

    fn consume_onion_settings_changed(&mut self) {
        let changed = {
            let mut settings = self.settings.lock().expect("settings state is locked");
            std::mem::take(&mut settings.onion_settings_changed)
        };
        if changed {
            self.onion_texture = None;
        }
    }

    fn mark_changed(&mut self) {
        self.dirty = true;
        self.canvas_texture_dirty = true;
        self.canvas_texture_dirty_region = None;
        self.onion_texture = None;
    }

    fn start_rename(&mut self, target: RenameTarget, current_name: &str) {
        if self.rename_target.is_some_and(|active| active != target) {
            self.finish_rename(false);
        }
        self.rename_target = Some(target);
        self.rename_buffer = current_name.to_owned();
        self.rename_focus_requested = true;
    }

    fn finish_rename(&mut self, cancel: bool) {
        let target = self.rename_target.take();
        let name = std::mem::take(&mut self.rename_buffer);
        self.rename_focus_requested = false;
        if cancel {
            return;
        }
        let name = name.trim().to_owned();
        if name.is_empty() {
            return;
        }

        match target {
            Some(RenameTarget::Document(index)) if index == self.active_document => {
                if self.project.name != name {
                    self.project.begin_edit(&mut self.history);
                    self.project.name = name;
                    self.mark_changed();
                }
            }
            Some(RenameTarget::Document(index)) => {
                if let Some(document) = self.documents.get_mut(index) {
                    if document.project.name != name {
                        document.project.begin_edit(&mut document.history);
                        document.project.name = name;
                        document.dirty = true;
                    }
                }
            }
            Some(RenameTarget::Layer(index)) => {
                if let Some(layer) = self.project.layers.get(index) {
                    if layer.name != name {
                        self.project.begin_edit(&mut self.history);
                        self.project.layers[index].name = name;
                        self.mark_changed();
                    }
                }
            }
            None => {}
        }
    }

    fn mark_brush_changed(&mut self, tool: Tool, from: (isize, isize), to: (isize, isize)) {
        self.dirty = true;
        let Some(region) = brush_damage_region(
            from,
            to,
            self.tool_brush_size(tool),
            self.project.width,
            self.project.height,
        ) else {
            self.canvas_texture_dirty = true;
            self.canvas_texture_dirty_region = None;
            return;
        };

        if !self.canvas_texture_dirty {
            self.canvas_texture_dirty = true;
            self.canvas_texture_dirty_region = Some(region);
        } else if let Some(dirty_region) = self.canvas_texture_dirty_region {
            self.canvas_texture_dirty_region = Some(merge_regions(dirty_region, region));
        }
    }

    fn active_region(&self) -> Region {
        self.selection
            .as_ref()
            .and_then(SelectionMask::bounds)
            .unwrap_or(Region::new(0, 0, self.project.width, self.project.height))
    }

    fn pixel_is_selected(&self, x: usize, y: usize) -> bool {
        self.selection
            .as_ref()
            .is_none_or(|selection| selection.contains(x, y))
    }

    fn selection_is_empty(&self) -> bool {
        self.selection
            .as_ref()
            .is_some_and(|selection| selection.bounds().is_none())
    }

    fn selection_mask_bits(&self) -> Option<&[u64]> {
        self.selection.as_ref().map(SelectionMask::bits)
    }

    fn set_selection_from_drag(&mut self, from: (isize, isize), to: (isize, isize)) {
        let candidate = SelectionMask::from_drag(
            self.project.width,
            self.project.height,
            from,
            to,
            self.selection_mode,
            &self.selection_path,
        );
        self.selection = match candidate {
            Some(candidate) => SelectionMask::combine(
                self.selection_before_drag.as_ref(),
                candidate,
                self.selection_operation,
            ),
            None if self.selection_operation != SelectionOperation::Replace => {
                self.selection_before_drag.clone()
            }
            None => None,
        };
        if self.selection_is_empty() {
            self.status = "Empty selection: no pixels will be changed".to_owned();
        }
    }

    fn deselect(&mut self) {
        self.selection = None;
        self.selection_before_drag = None;
        self.selection_path.clear();
        self.status = "Selection cleared".to_owned();
    }

    fn invert_selection(&mut self) {
        let mut selection = self
            .selection
            .clone()
            .unwrap_or_else(|| SelectionMask::full(self.project.width, self.project.height));
        selection.invert();
        self.selection = Some(selection);
        self.status = "Selection inverted".to_owned();
    }

    fn resize_selection(&mut self, grow: bool) {
        let Some(mut selection) = self.selection.clone() else {
            return;
        };
        selection.grow_or_shrink(grow);
        self.selection = Some(selection);
        self.status = if grow {
            "Selection expanded".to_owned()
        } else {
            "Selection shrunk".to_owned()
        };
    }

    fn copy_selection(&mut self, cut: bool) {
        if self.selection_is_empty() {
            self.status = "Empty selection: no pixels to copy".to_owned();
            return;
        }
        let region = self.active_region();
        let Some(mut buffer) = self.project.copy_region(region) else {
            return;
        };
        if let Some(selection) = &self.selection {
            for y in 0..region.height {
                for x in 0..region.width {
                    if !selection.contains(region.x + x, region.y + y) {
                        buffer.pixels[y * region.width + x] = Rgba::TRANSPARENT;
                    }
                }
            }
        }
        let Some((buffer, trim_x, trim_y)) = trim_transparent_buffer(buffer) else {
            self.clipboard = None;
            self.clipboard_origin = None;
            self.status = "No visible pixels to copy".to_owned();
            return;
        };
        self.clipboard_origin = Some((region.x + trim_x, region.y + trim_y));
        self.clipboard = Some(Arc::new(buffer));
        if cut {
            let selection_mask = self.selection_mask_bits().map(|mask| mask.to_vec());
            self.project.begin_edit(&mut self.history);
            if self
                .project
                .clear_region_with_mask(region, selection_mask.as_deref())
            {
                self.mark_changed();
            }
            self.status = "Selection cut".to_owned();
        } else {
            self.status = "Selection copied".to_owned();
        }
        self.selection = None;
        self.selection_before_drag = None;
        self.selection_path.clear();
    }

    fn delete_selection(&mut self) {
        let region = self.active_region();
        let has_pixels = (region.y..region.y + region.height).any(|y| {
            (region.x..region.x + region.width).any(|x| {
                self.pixel_is_selected(x, y) && self.project.pixel(x, y) != Rgba::TRANSPARENT
            })
        });
        if !has_pixels {
            return;
        }
        self.project.begin_edit(&mut self.history);
        let selection_mask = self.selection_mask_bits().map(|mask| mask.to_vec());
        if self
            .project
            .clear_region_with_mask(region, selection_mask.as_deref())
        {
            self.mark_changed();
            self.status = "Selection erased".to_owned();
        }
    }

    fn start_paste_preview(&mut self, ctx: &egui::Context) {
        let Some(buffer) = self.clipboard.clone() else {
            return;
        };
        let preferred = self
            .clipboard_origin
            .or_else(|| {
                self.selection
                    .as_ref()
                    .and_then(SelectionMask::bounds)
                    .map(|region| (region.x, region.y))
            })
            .unwrap_or((
                self.project.width.saturating_sub(buffer.width) / 2,
                self.project.height.saturating_sub(buffer.height) / 2,
            ));
        let image = pixel_buffer_color_image(&buffer);
        let texture = ctx.load_texture("paste-preview", image, TextureOptions::NEAREST);
        self.paste_preview = Some(PastePreview {
            texture,
            texture_size: [buffer.width, buffer.height],
            rendered_width: buffer.width,
            rendered_height: buffer.height,
            rendered_rotation: 0.0,
            width: buffer.width as f32,
            height: buffer.height as f32,
            buffer,
            x: preferred.0 as f32,
            y: preferred.1 as f32,
            rotation: 0.0,
            dragging: None,
        });
        self.status =
            "Paste preview: drag, resize, and confirm with Enter".to_owned();
    }

    fn refresh_paste_preview_texture(&mut self, ctx: &egui::Context) {
        let Some(preview) = self.paste_preview.as_mut() else {
            return;
        };
        let width = preview.width.round().max(1.0) as usize;
        let height = preview.height.round().max(1.0) as usize;
        if preview.rendered_width == width
            && preview.rendered_height == height
            && preview.rendered_rotation.to_bits() == preview.rotation.to_bits()
        {
            return;
        }
        let Some(transformed) =
            transform_paste_buffer(&preview.buffer, width, height, preview.rotation)
        else {
            return;
        };
        preview.texture_size = [transformed.width, transformed.height];
        preview.texture.set(
            pixel_buffer_color_image(&transformed),
            TextureOptions::NEAREST,
        );
        preview.rendered_width = width;
        preview.rendered_height = height;
        preview.rendered_rotation = preview.rotation;
        ctx.request_repaint();
    }

    fn commit_paste_preview(&mut self) {
        let Some(preview) = self.paste_preview.take() else {
            return;
        };
        let width = preview.width.round().max(1.0) as usize;
        let height = preview.height.round().max(1.0) as usize;
        let Some(buffer) = transform_paste_buffer(&preview.buffer, width, height, preview.rotation)
        else {
            self.status = "Could not transform the preview".to_owned();
            return;
        };
        let center_x = preview.x + preview.width * 0.5;
        let center_y = preview.y + preview.height * 0.5;
        let origin_x = (center_x - buffer.width as f32 * 0.5).round() as i128;
        let origin_y = (center_y - buffer.height as f32 * 0.5).round() as i128;
        let selection_active = self.selection.is_some();
        let pixels: Vec<_> = buffer
            .pixels
            .iter()
            .enumerate()
            .filter_map(|(index, color)| {
                if color.0[3] == 0 {
                    return None;
                }
                let target_x = origin_x + (index % buffer.width) as i128;
                let target_y = origin_y + (index / buffer.width) as i128;
                if target_x >= 0
                    && target_y >= 0
                    && target_x < self.project.width as i128
                    && target_y < self.project.height as i128
                    && self.pixel_is_selected(target_x as usize, target_y as usize)
                {
                    Some((target_x as usize, target_y as usize, *color))
                } else {
                    None
                }
            })
            .collect();
        if pixels.is_empty() {
            self.status = if selection_active {
                "The paste does not touch the active selection".to_owned()
            } else {
                "The paste is outside the canvas".to_owned()
            };
            return;
        }
        self.project.begin_edit(&mut self.history);
        let mut changed = false;
        for (x, y, color) in pixels {
            changed |= self.project.set_pixel(x, y, color);
        }
        if changed {
            self.mark_changed();
            self.status = "Image pasted".to_owned();
        }
    }

    fn apply_destructive_effect(&mut self, effect: LayerEffect, label: &str) {
        if self.selection_is_empty() {
            return;
        }
        let region = self.selection.as_ref().and_then(SelectionMask::bounds);
        let selection_mask = self.selection_mask_bits().map(|mask| mask.to_vec());
        self.project.begin_edit(&mut self.history);
        if self
            .project
            .apply_destructive_effect(&effect, region, selection_mask.as_deref())
        {
            self.mark_changed();
            self.status = format!("Destructive effect applied: {label}");
        }
    }
}

impl eframe::App for PixelEditorApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(target_arch = "wasm32")]
        self.process_browser_files();
        #[cfg(target_arch = "wasm32")]
        {
            if self.has_unsaved_changes() && !self.app_close_allowed {
                self.ensure_browser_unload_guard();
            } else {
                self.set_browser_unload_guard(false);
            }
            if ctx.input(|input| input.viewport().close_requested()) && self.app_close_allowed {
                self.finish_browser_close();
                return;
            }
            if self.close_requested_by_app {
                self.close_requested_by_app = false;
                self.finish_browser_close();
                return;
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if ctx.input(|input| input.viewport().close_requested()) && !self.app_close_allowed {
            self.request_close_app();
            if self.pending_close_document.is_none() {
                self.app_close_allowed = true;
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
        }
        self.consume_onion_settings_changed();
        let settings = self.settings_snapshot();
        if self.playing {
            let now = Instant::now();
            let duration = Duration::from_nanos(
                (self.project.playback_frame_duration_ns() as f64
                    / settings.playback_speed.max(0.1) as f64)
                    .max(1.0) as u64,
            );
            if advance_playback_clock(&mut self.last_tick, now, duration) {
                if let Some(frame_index) = adjacent_frame_index(
                    self.project.current_frame,
                    self.project.frames.len(),
                    self.playback_reverse,
                ) {
                    self.project.current_frame = frame_index;
                }
                self.canvas_texture = None;
                self.onion_texture = None;
                self.play_audio_cues();
            }
            let elapsed = now.saturating_duration_since(self.last_tick);
            if elapsed >= duration {
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(duration - elapsed);
            }
        }
        pixelpro_ui::apply_theme(ctx);
        ctx.set_zoom_factor(settings.applied_ui_scale);

        let shortcuts_enabled = editor_shortcuts_enabled(ctx.wants_keyboard_input());
        let mut paste_requested = false;
        ctx.input(|input| {
            if input.modifiers.command && input.key_pressed(egui::Key::S) {
                self.save_project(ctx);
            }
            if !shortcuts_enabled {
                return;
            }
            let undo_pressed = input.modifiers.command
                && !input.modifiers.shift
                && input.key_pressed(egui::Key::Z);
            let redo_pressed = input.modifiers.command
                && (input.key_pressed(egui::Key::Y)
                    || (input.modifiers.shift && input.key_pressed(egui::Key::Z)));
            if undo_pressed && self.project.undo(&mut self.history) {
                self.mark_changed();
                self.status = "Undo".to_owned();
            }
            if redo_pressed && self.project.redo(&mut self.history) {
                self.mark_changed();
                self.status = "Redo".to_owned();
            }
            if input.modifiers.command && input.key_pressed(egui::Key::C) {
                self.copy_selection(false);
            }
            if input.modifiers.command && input.key_pressed(egui::Key::X) {
                self.copy_selection(true);
            }
            if paste_shortcut_pressed(input) {
                paste_requested = true;
            }
            if input.modifiers.command && input.key_pressed(egui::Key::A) {
                self.selection = Some(SelectionMask::full(self.project.width, self.project.height));
            }
            if input.modifiers.command && input.modifiers.shift && input.key_pressed(egui::Key::I) {
                self.invert_selection();
            }
            if input.modifiers.command && input.key_pressed(egui::Key::D) {
                self.deselect();
            }
            if input.key_pressed(egui::Key::Enter) && self.paste_preview.is_some() {
                self.commit_paste_preview();
            }
            if input.key_pressed(egui::Key::Escape) {
                if self.paste_preview.take().is_some() {
                    self.status = "Pegado cancelado".to_owned();
                } else {
                    self.deselect();
                }
            }
            if input.key_pressed(egui::Key::Delete) || input.key_pressed(egui::Key::Backspace) {
                self.delete_selection();
            }
            if input.key_pressed(egui::Key::Space) {
                self.playing = !self.playing;
                self.last_tick = Instant::now();
                if self.playing {
                    self.play_audio_cues();
                } else {
                    self.stop_audio();
                }
            }
            if !input.modifiers.command && input.key_pressed(egui::Key::B) {
                self.left_tool = Tool::Pencil;
            }
            if !input.modifiers.command && input.key_pressed(egui::Key::E) {
                self.left_tool = Tool::Eraser;
            }
            if !input.modifiers.command && input.key_pressed(egui::Key::G) {
                self.left_tool = Tool::Fill;
            }
            if !input.modifiers.command && input.key_pressed(egui::Key::I) {
                self.left_tool = Tool::Picker;
            }
            if !input.modifiers.command && input.key_pressed(egui::Key::L) {
                self.left_tool = Tool::Line;
            }
            if !input.modifiers.command && input.key_pressed(egui::Key::R) {
                self.left_tool = Tool::Rectangle;
            }
            if !input.modifiers.command && input.key_pressed(egui::Key::M) {
                self.left_tool = Tool::Select;
            }
            if input.key_pressed(egui::Key::H) {
                self.left_tool = Tool::Hand;
            }
        });
        if paste_requested {
            self.start_paste_preview(ctx);
        }

        let toolbar_settings = Arc::clone(&self.settings);
        egui::TopBottomPanel::top("toolbar")
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(31, 33, 43))
                    .inner_margin(egui::Margin::symmetric(10, 4)),
            )
            .show(ctx, |ui| {
                #[cfg(not(target_arch = "wasm32"))]
                let mut toolbar_left_rect = Rect::NOTHING;
                #[cfg(not(target_arch = "wasm32"))]
                let mut toolbar_right_rect = Rect::NOTHING;
                let toolbar_row = ui.horizontal(|ui| {
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        ui.label(
                            egui::RichText::new("PIXELPRO")
                                .strong()
                                .color(Color32::from_rgb(139, 162, 232)),
                        );
                    }
                    #[cfg(target_arch = "wasm32")]
                    ui.label(
                        egui::RichText::new("PIXELPRO")
                            .strong()
                            .color(Color32::from_rgb(139, 162, 232)),
                    );
                    ui.separator();
                    ui.menu_button("File", |ui| {
                        ui.menu_button("New", |ui| {
                            for (label, width, height) in [
                                ("Small icon", 16, 16),
                                ("Icon", 32, 32),
                                ("Canvas", 64, 64),
                                ("Portrait", 128, 128),
                                ("Large", 256, 256),
                                ("Landscape", 320, 180),
                                ("HD", 640, 360),
                            ] {
                                if ui.button(format!("{label} · {width} × {height}")).clicked() {
                                    self.create_new_canvas(width, height);
                                    ui.close_menu();
                                }
                            }
                            ui.separator();
                            if ui.button("Custom size…").clicked() {
                                self.canvas_width = 64;
                                self.canvas_height = 64;
                                self.show_new_canvas_dialog = true;
                                ui.close_menu();
                            }
                        });
                        if ui.button("Resize canvas…").clicked() {
                            self.canvas_width = self.project.width;
                            self.canvas_height = self.project.height;
                            self.show_resize_canvas_dialog = true;
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button("Open project…").clicked() {
                            self.open_project_dialog(ctx);
                        }
                        if ui.button("Save project").clicked() {
                            self.save_project(ctx);
                        }
                        if ui.button("Save project as…").clicked() {
                            self.save_project_as(ctx);
                        }
                        ui.separator();
                        if ui.button("Import PNG image…").clicked() {
                            self.import_png_dialog(ctx);
                        }
                    });
                    ui.menu_button("Edit", |ui| {
                        if ui.button("Undo     Ctrl+Z").clicked()
                            && self.project.undo(&mut self.history)
                        {
                            self.mark_changed();
                        }
                        if ui.button("Redo     Ctrl+Y / Ctrl+Shift+Z").clicked()
                            && self.project.redo(&mut self.history)
                        {
                            self.mark_changed();
                        }
                        ui.separator();
                        for (transform, label) in [
                            (Transform::FlipHorizontal, "Flip horizontal"),
                            (Transform::FlipVertical, "Flip vertical"),
                            (Transform::RotateClockwise, "Rotate 90°"),
                        ] {
                            if ui.button(label).clicked() {
                                if self.selection_is_empty() {
                                    self.status =
                                        "Empty selection: no pixels to transform".to_owned();
                                } else {
                                    let region = self.active_region();
                                    let selection_mask =
                                        self.selection_mask_bits().map(|mask| mask.to_vec());
                                    self.project.begin_edit(&mut self.history);
                                    if self.project.transform_region_with_mask(
                                        region,
                                        transform,
                                        selection_mask.as_deref(),
                                    ) {
                                        self.mark_changed();
                                    }
                                }
                            }
                        }
                        ui.separator();
                        ui.menu_button("Destructive effects", |ui| {
                            for (effect, label) in [
                                (LayerEffect::Invert, "Invert colors"),
                                (LayerEffect::Grayscale, "Grayscale"),
                                (LayerEffect::Sepia, "Sepia"),
                                (LayerEffect::Brightness(32), "Increase brightness"),
                                (LayerEffect::Brightness(-32), "Decrease brightness"),
                                (LayerEffect::Contrast(24), "Increase contrast"),
                                (LayerEffect::Contrast(-24), "Decrease contrast"),
                                (LayerEffect::Posterize(4), "Posterize (4 levels)"),
                            ] {
                                if ui.button(label).clicked() {
                                    self.apply_destructive_effect(effect, label);
                                }
                            }
                            ui.label("Applies to the current layer and respects the selection.");
                        });
                        ui.separator();
                        if ui.button("Settings…").clicked() {
                            toolbar_settings
                                .lock()
                                .expect("settings state is locked")
                                .show_settings = true;
                        }
                    });
                    ui.menu_button("Selection", |ui| {
                        if ui.button("Select all     Ctrl+A").clicked() {
                            self.selection = Some(SelectionMask::full(
                                self.project.width,
                                self.project.height,
                            ));
                        }
                        if ui.button("Invert selection     Ctrl+Shift+I").clicked() {
                            self.invert_selection();
                        }
                        if ui.button("Deselect     Ctrl+D").clicked() {
                            self.deselect();
                        }
                        ui.horizontal(|ui| {
                            if ui.button("− Shrink").clicked() {
                                self.resize_selection(false);
                            }
                            if ui.button("+ Expand").clicked() {
                                self.resize_selection(true);
                            }
                        });
                        ui.separator();
                        if ui.button("Copy     Ctrl+C").clicked() {
                            self.copy_selection(false);
                        }
                        if ui.button("Cut     Ctrl+X").clicked() {
                            self.copy_selection(true);
                        }
                        if ui.button("Paste…     Ctrl+V").clicked() {
                            self.start_paste_preview(ctx);
                        }
                    });
                    ui.menu_button("View", |ui| {
                        let onion_changed = {
                            let mut settings = toolbar_settings
                                .lock()
                                .expect("settings state is locked");
                            let onion_changed =
                                app_checkbox(ui, &mut settings.onion_skin, "Onion skin").changed();
                            app_checkbox(ui, &mut settings.show_tile_grid, "Tile guides");
                            ui.add(egui::Slider::new(&mut settings.tile_size, 1..=64).text("Tile"));
                            onion_changed
                        };
                        if onion_changed {
                            self.onion_texture = None;
                        }
                    });
                    ui.menu_button("Export", |ui| {
                        if ui.button("Full project (.ppr)…").clicked() {
                            self.export_project_dialog();
                        }
                        ui.separator();
                        if ui.button("Current frame as PNG…").clicked() {
                            self.export_png_dialog();
                        }
                        if ui.button("Animation as GIF…").clicked() {
                            self.export_gif_dialog();
                        }
                        if ui.button("Animation as spritesheet…").clicked() {
                            self.export_spritesheet_dialog();
                        }
                    });
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        toolbar_left_rect = ui.min_rect();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        #[cfg(not(target_arch = "wasm32"))]
                        {
                            ui.scope(|ui| {
                                ui.spacing_mut().item_spacing.x = 0.0;
                                if native_window_control_button(ui, NativeWindowControl::Close)
                                    .clicked()
                                {
                                    if self.has_unsaved_changes() {
                                        self.request_close_app();
                                    } else {
                                        self.app_close_allowed = true;
                                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                    }
                                }
                                let maximized =
                                    ctx.input(|input| input.viewport().maximized.unwrap_or(false));
                                if native_window_control_button(
                                    ui,
                                    NativeWindowControl::Maximized(maximized),
                                )
                                .clicked()
                                {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(
                                        !maximized,
                                    ));
                                }
                                if native_window_control_button(ui, NativeWindowControl::Minimize)
                                    .clicked()
                                {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                                }
                            });
                        }
                        ui.label(
                            egui::RichText::new(if self.dirty {
                                "Unsaved"
                            } else {
                                "Saved"
                            })
                            .color(if self.dirty {
                                Color32::from_rgb(236, 183, 89)
                            } else {
                                Color32::from_rgb(125, 190, 145)
                            }),
                        );
                        if pixelpro_ui::icon_button(
                            ui,
                            false,
                            pixelpro_ui::UiIcon::Redo,
                            "Redo",
                            Vec2::splat(22.0),
                        ) && self.project.redo(&mut self.history)
                        {
                            self.mark_changed();
                            self.status = "Redo".to_owned();
                        }
                        if pixelpro_ui::icon_button(
                            ui,
                            false,
                            pixelpro_ui::UiIcon::Undo,
                            "Undo",
                            Vec2::splat(22.0),
                        ) && self.project.undo(&mut self.history)
                        {
                            self.mark_changed();
                            self.status = "Undo".to_owned();
                        }
                        ui.separator();
                        if pixelpro_ui::icon_button(
                            ui,
                            false,
                            pixelpro_ui::UiIcon::ZoomIn,
                            "Zoom in",
                            Vec2::splat(22.0),
                        ) {
                            self.zoom = (self.zoom * 1.25).min(MAX_CANVAS_ZOOM);
                        }
                        if pixelpro_ui::icon_button(
                            ui,
                            false,
                            pixelpro_ui::UiIcon::ZoomOut,
                            "Zoom out",
                            Vec2::splat(22.0),
                        ) {
                            self.zoom = (self.zoom / 1.25).max(MIN_CANVAS_ZOOM);
                        }
                        if ui
                            .small_button("Fit")
                            .on_hover_text("Center and fit the canvas to the visible area")
                            .clicked()
                        {
                            self.fit_canvas_requested = true;
                        }
                        ui.add_sized(
                            Vec2::new(150.0, 20.0),
                            egui::Slider::new(&mut self.zoom, MIN_CANVAS_ZOOM..=MAX_CANVAS_ZOOM)
                                .show_value(true)
                                .text("Zoom"),
                        );
                        #[cfg(not(target_arch = "wasm32"))]
                        {
                            toolbar_right_rect = ui.min_rect();
                        }
                    });
                });
                #[cfg(not(target_arch = "wasm32"))]
                let drag_response = {
                    let drag_rect = Rect::from_min_max(
                        Pos2::new(toolbar_left_rect.right(), toolbar_row.response.rect.top()),
                        Pos2::new(
                            toolbar_right_rect.left(),
                            toolbar_row.response.rect.bottom(),
                        ),
                    );
                    ui.interact(drag_rect, ui.id().with("window_drag_area"), Sense::drag())
                };
                #[cfg(target_arch = "wasm32")]
                let _ = toolbar_row;
                if self.documents.len() > 1 {
                    ui.separator();
                    let mut pressed_document = None;
                    let mut close_document = None;
                    let mut tab_rects = Vec::new();
                    let scroll_output = egui::ScrollArea::horizontal()
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                for index in 0..self.documents.len() {
                                    let (project_name, project_width, project_height, dirty) =
                                        if index == self.active_document {
                                            (
                                                self.project.name.clone(),
                                                self.project.width,
                                                self.project.height,
                                                self.dirty,
                                            )
                                    } else {
                                        let document = &self.documents[index];
                                        (
                                            document.project.name.clone(),
                                            document.project.width,
                                            document.project.height,
                                            document.dirty,
                                        )
                                    };
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 0.0;
                                        let is_renaming = self.rename_target
                                            == Some(RenameTarget::Document(index));
                                        let mut finish_rename = false;
                                        let mut cancel_rename = false;
                                        let text_color =
                                            ui.visuals().widgets.inactive.fg_stroke.color;
                                        let font_id = ui.style().text_styles
                                            [&egui::TextStyle::Button]
                                            .clone();
                                        let metadata =
                                            format!(" · {} × {}", project_width, project_height);
                                        let trailing_space = "    ";
                                        let button_padding = ui.spacing().button_padding.x;
                                        let metadata_width =
                                            text_width(ui, &metadata, &font_id, text_color);
                                        let trailing_width =
                                            text_width(ui, trailing_space, &font_id, text_color);
                                        let max_name_width = (DOCUMENT_TAB_MAX_WIDTH
                                            - button_padding * 2.0
                                            - 24.0
                                            - metadata_width
                                            - trailing_width)
                                            .max(0.0);
                                        let display_name = truncate_text_to_width(
                                            ui,
                                            &project_name,
                                            &font_id,
                                            text_color,
                                            max_name_width,
                                        );
                                        let tab_width = (button_padding * 2.0
                                            + 24.0
                                            + text_width(
                                                ui,
                                                &display_name,
                                                &font_id,
                                                text_color,
                                            )
                                            + metadata_width
                                            + trailing_width)
                                            .min(DOCUMENT_TAB_MAX_WIDTH);
                                        let mut title = egui::text::LayoutJob::default();
                                        title.append(
                                            &display_name,
                                            0.0,
                                            egui::TextFormat {
                                                font_id: font_id.clone(),
                                                color: text_color,
                                                italics: dirty,
                                                ..Default::default()
                                            },
                                        );
                                        title.append(
                                            &metadata,
                                            0.0,
                                            egui::TextFormat {
                                                font_id: font_id.clone(),
                                                color: text_color,
                                                ..Default::default()
                                            },
                                        );
                                        title.append(
                                            trailing_space,
                                            0.0,
                                            egui::TextFormat {
                                                font_id: font_id.clone(),
                                                color: Color32::from_rgb(190, 193, 205),
                                                ..Default::default()
                                            },
                                        );
                                        let response = if self.pending_close_document.is_some() {
                                            ui.add_sized(
                                                Vec2::new(tab_width, DOCUMENT_TAB_HEIGHT),
                                                egui::Label::new(title).truncate(),
                                            )
                                        } else {
                                            let response = ui.add_sized(
                                                Vec2::new(tab_width, DOCUMENT_TAB_HEIGHT),
                                                egui::Button::new(title)
                                                    .selected(index == self.active_document)
                                                    .corner_radius(egui::CornerRadius::same(6))
                                                    .sense(Sense::click_and_drag())
                                                    .small()
                                                    .min_size(Vec2::new(0.0, DOCUMENT_TAB_HEIGHT))
                                                    .truncate(),
                                            );
                                            if is_renaming {
                                                let edit_rect = Rect::from_min_max(
                                                    Pos2::new(
                                                        response.rect.left() + button_padding,
                                                        response.rect.top(),
                                                    ),
                                                    Pos2::new(
                                                        tab_close_hover_rect(response.rect).left(),
                                                        response.rect.bottom(),
                                                    ),
                                                );
                                                let edit_response = with_rounded_editor_style(
                                                    ui,
                                                    |ui| {
                                                        ui.put(
                                                            edit_rect,
                                                            egui::TextEdit::singleline(
                                                                &mut self.rename_buffer,
                                                            )
                                                            .font(font_id.clone())
                                                            .min_size(edit_rect.size())
                                                            .desired_width(edit_rect.width())
                                                            .vertical_align(egui::Align::Center)
                                                            .hint_text("Project name"),
                                                        )
                                                    },
                                                );
                                                if self.rename_focus_requested {
                                                    edit_response.request_focus();
                                                    self.rename_focus_requested = false;
                                                }
                                                finish_rename = edit_response.lost_focus()
                                                    || ui.input(|input| {
                                                        input.key_pressed(egui::Key::Enter)
                                                    });
                                                cancel_rename = ui.input(|input| {
                                                    input.key_pressed(egui::Key::Escape)
                                                });
                                            }
                                            response
                                        };
                                        let close_hover_rect = tab_close_hover_rect(response.rect);
                                        let close_rect = close_hover_rect;
                                        let close_hovered = response
                                            .hover_pos()
                                            .is_some_and(|position| close_rect.contains(position));
                                        if close_hovered {
                                            ui.painter().rect_filled(
                                                close_hover_rect,
                                                egui::CornerRadius::same(4),
                                                Color32::from_rgba_unmultiplied(89, 101, 145, 90),
                                            );
                                        }
                                        pixelpro_ui::paint_icon(
                                            ui,
                                            close_rect.shrink(3.0),
                                            pixelpro_ui::UiIcon::Close,
                                            if close_hovered {
                                                Color32::WHITE
                                            } else {
                                                Color32::from_rgb(190, 193, 205)
                                            },
                                        );
                                        if !is_renaming {
                                            let (primary_pressed, press_origin) =
                                                ui.input(|input| {
                                                    (
                                                        input.pointer.button_pressed(
                                                            egui::PointerButton::Primary,
                                                        ),
                                                        input.pointer.press_origin(),
                                                    )
                                                });
                                            if primary_pressed
                                                && press_origin.is_some_and(|origin| {
                                                    response.rect.contains(origin)
                                                })
                                            {
                                                pressed_document = press_origin.map(|origin| {
                                                    (index, origin, response.rect.center().x)
                                                });
                                            }
                                        }
                                        tab_rects.push(response.rect);
                                        if response.clicked()
                                            && response.interact_pointer_pos().is_some_and(
                                                |position| close_rect.contains(position),
                                            )
                                        {
                                            close_document = Some(index);
                                        }
                                        if !is_renaming
                                            && response.double_clicked()
                                            && response.interact_pointer_pos().is_some_and(
                                                |position| !close_rect.contains(position),
                                            )
                                        {
                                            self.start_rename(
                                                RenameTarget::Document(index),
                                                &project_name,
                                            );
                                        }
                                        if cancel_rename {
                                            self.finish_rename(true);
                                        } else if finish_rename {
                                            self.finish_rename(false);
                                        }
                                        response.on_hover_text(if is_renaming {
                                            "Enter confirms · Escape cancels"
                                        } else {
                                            "Double-click to rename · drag to reorder · X to close"
                                        });
                                    });
                                }
                            });
                        });
                    let tabs_area = scroll_output.inner_rect;
                    let (pointer, primary_down) = ui.input(|input| {
                        (
                            input.pointer.interact_pos(),
                            input.pointer.button_down(egui::PointerButton::Primary),
                        )
                    });
                    if let Some((index, start, tab_center_x)) = pressed_document {
                        self.switch_document(index);
                        self.dragging_document = Some(index);
                        self.drag_start_position = Some(start);
                        self.drag_pointer_offset_x = start.x - tab_center_x;
                    }
                    let mut tab_drop_slot = None;
                    if let (Some(_), Some(start), Some(pointer)) =
                        (self.dragging_document, self.drag_start_position, pointer)
                    {
                        let moved = start.distance(pointer) >= 6.0;
                        if moved && can_reorder_tab_drag(start, pointer, tabs_area) {
                            tab_drop_slot = tab_insertion_slot(
                                &tab_rects,
                                pointer,
                                pointer.x - self.drag_pointer_offset_x,
                                tabs_area,
                            );
                        }
                    }
                    if let Some(slot) = tab_drop_slot {
                        if let Some(x) = tab_insertion_line(&tab_rects, slot) {
                            ui.painter().with_clip_rect(tabs_area).line_segment(
                                [
                                    Pos2::new(x, tabs_area.top()),
                                    Pos2::new(x, tabs_area.bottom()),
                                ],
                                egui::Stroke::new(3.0_f32, Color32::from_rgb(80, 190, 255)),
                            );
                        }
                    }
                    if !primary_down {
                        if let (Some(source), Some(slot)) = (self.dragging_document, tab_drop_slot)
                        {
                            if let Some(target) = tab_reorder_target(&tab_rects, source, slot) {
                                self.move_document(source, target);
                            }
                        }
                        self.dragging_document = None;
                        self.drag_start_position = None;
                    }
                    if let Some(index) = close_document {
                        self.request_close_document(index);
                    }
                }
                #[cfg(not(target_arch = "wasm32"))]
                if drag_response.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
            });

        egui::SidePanel::left("tools")
            .resizable(false)
            .exact_width(54.0)
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(36, 38, 49))
                    .inner_margin(egui::Margin::symmetric(4, 8)),
            )
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(egui::RichText::new("TOOLS").size(9.0).strong().weak());
                    ui.add_space(5.0);
                    for (tool, label, shortcut) in [
                        (Tool::Select, "Select", "M"),
                        (Tool::Pencil, "Pencil", "B"),
                        (Tool::Eraser, "Eraser", "E"),
                        (Tool::Fill, "Fill", "G"),
                        (Tool::Picker, "Color picker", "I"),
                        (Tool::Line, "Line", "L"),
                        (Tool::Rectangle, "Rectangle", "R"),
                        (Tool::FilledRectangle, "Filled rectangle", ""),
                        (Tool::Ellipse, "Ellipse", ""),
                        (Tool::FilledEllipse, "Filled ellipse", ""),
                        (Tool::Hand, "Hand", "H"),
                    ] {
                        if let Some(button) = pixelpro_ui::tool_button(
                            ui,
                            self.left_tool == tool,
                            self.right_tool == tool,
                            label,
                            shortcut,
                            (tool == Tool::Picker).then_some("wheel: quick click"),
                        ) {
                            assign_tool_to_button(
                                &mut self.left_tool,
                                &mut self.right_tool,
                                tool,
                                button,
                            );
                        }
                    }
                    ui.add_space(6.0);
                });
            });

        let inspector_settings = Arc::clone(&self.settings);
        egui::SidePanel::right("inspector")
            .default_width(258.0)
            .min_width(230.0)
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(36, 38, 49))
                    .inner_margin(egui::Margin::symmetric(10, 8)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        pixelpro_color_picker::color_picker_panel(
                            ui,
                            "brush_color_panel",
                            &mut self.color,
                        );
                        ui.separator();
                        ui.label(
                            egui::RichText::new("TOOL SETTINGS")
                                .small()
                                .strong()
                                .weak(),
                        );
                        for (button_label, tool) in [
                            ("Left button", self.left_tool),
                            ("Right button", self.right_tool),
                        ] {
                            let mut tool_settings = self.tool_settings[tool.index()];
                            ui.group(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(button_label).strong());
                                    ui.label(egui::RichText::new(tool.label()).weak());
                                });
                                Self::tool_settings_ui(
                                    ui,
                                    tool,
                                    &mut tool_settings,
                                    &mut self.selection_mode,
                                    &mut self.selection_operation,
                                );
                            });
                            self.tool_settings[tool.index()] = tool_settings;
                        }
                        ui.separator();

                        egui::CollapsingHeader::new("Properties")
                            .default_open(true)
                            .show(ui, |ui| {
                                let layer_index = self.project.current_layer;
                                let frame_index = self.project.current_frame;
                                let mut name = self.project.layers[layer_index].name.clone();
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(&mut name)
                                            .desired_width(ui.available_width())
                                            .hint_text("Layer name"),
                                    )
                                    .changed()
                                {
                                    self.project.begin_edit(&mut self.history);
                                    self.project.layers[layer_index].name = name;
                                    self.mark_changed();
                                }
                                ui.horizontal(|ui| {
                                    ui.label("Opacity");
                                    app_checkbox(ui, &mut self.record_opacity, "Key");
                                });
                                let mut opacity =
                                    self.project.layer_opacity_at(layer_index, frame_index) as f32
                                        / 255.0;
                                let has_opacity_key = self.project.layers[layer_index]
                                    .opacity_keyframes
                                    .iter()
                                    .any(|keyframe| keyframe.frame_index == frame_index);
                                if ui
                                    .add(
                                        egui::Slider::new(&mut opacity, 0.0..=1.0).show_value(true),
                                    )
                                    .changed()
                                {
                                    self.project.begin_edit(&mut self.history);
                                    let opacity = (opacity * 255.0).round() as u8;
                                    if self.record_opacity || has_opacity_key {
                                        self.project.set_opacity_keyframe(
                                            layer_index,
                                            frame_index,
                                            opacity,
                                        );
                                    } else {
                                        self.project.layers[layer_index].opacity = opacity;
                                    }
                                    self.mark_changed();
                                }
                                if ui
                                    .small_button(if has_opacity_key {
                                        "- Remove opacity key"
                                    } else {
                                        "Create opacity key"
                                    })
                                    .clicked()
                                {
                                    self.project.begin_edit(&mut self.history);
                                    if has_opacity_key {
                                        self.project
                                            .remove_opacity_keyframe(layer_index, frame_index);
                                    } else {
                                        self.project.set_opacity_keyframe(
                                            layer_index,
                                            frame_index,
                                            (opacity * 255.0).round() as u8,
                                        );
                                    }
                                    self.mark_changed();
                                }
                            });

                        egui::CollapsingHeader::new("Layer effects")
                            .default_open(false)
                            .show(ui, |ui| {
                                let effect_names = [
                                    "Invert",
                                    "Grayscale",
                                    "Sepia",
                                    "Brightness +24",
                                    "Contrast +35",
                                    "Posterize (4 levels)",
                                ];
                                egui::ComboBox::from_id_salt("layer-effect-picker")
                                    .selected_text(effect_names[self.effect_choice])
                                    .show_ui(ui, |ui| {
                                        for (index, name) in effect_names.iter().enumerate() {
                                            ui.selectable_value(
                                                &mut self.effect_choice,
                                                index,
                                                *name,
                                            );
                                        }
                                    });
                                if ui.button("Add effect").clicked() {
                                    let effect = match self.effect_choice {
                                        0 => LayerEffect::Invert,
                                        1 => LayerEffect::Grayscale,
                                        2 => LayerEffect::Sepia,
                                        3 => LayerEffect::Brightness(24),
                                        4 => LayerEffect::Contrast(35),
                                        _ => LayerEffect::Posterize(4),
                                    };
                                    self.project.begin_edit(&mut self.history);
                                    self.project
                                        .add_layer_effect(self.project.current_layer, effect);
                                    self.mark_changed();
                                }
                                let effects = self.project.layers[self.project.current_layer]
                                    .effects
                                    .clone();
                                for (index, effect) in effects.iter().enumerate() {
                                    let label = match effect {
                                        LayerEffect::Invert => "Invert",
                                        LayerEffect::Grayscale => "Grayscale",
                                        LayerEffect::Sepia => "Sepia",
                                        LayerEffect::Brightness(_) => "Brightness",
                                        LayerEffect::Contrast(_) => "Contrast",
                                        LayerEffect::Posterize(_) => "Posterize",
                                    };
                                    let mut updated_effect = effect.clone();
                                    let mut effect_changed = false;
                                    let mut move_to = None;
                                    let mut remove_effect = false;
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(label);
                                        match &mut updated_effect {
                                            LayerEffect::Brightness(amount) => {
                                                effect_changed = ui
                                                    .add(
                                                        egui::DragValue::new(amount)
                                                            .range(-255..=255),
                                                    )
                                                    .changed();
                                            }
                                            LayerEffect::Contrast(amount) => {
                                                effect_changed = ui
                                                    .add(
                                                        egui::DragValue::new(amount)
                                                            .range(-100..=300),
                                                    )
                                                    .changed();
                                            }
                                            LayerEffect::Posterize(levels) => {
                                                effect_changed = ui
                                                    .add(
                                                        egui::DragValue::new(levels)
                                                            .range(2..=255)
                                                            .suffix(" levels"),
                                                    )
                                                    .changed();
                                            }
                                            _ => {}
                                        }
                                        if index > 0 && ui.small_button("Move up").clicked() {
                                            move_to = Some(index - 1);
                                        }
                                        if index + 1 < effects.len()
                                            && ui.small_button("Move down").clicked()
                                        {
                                            move_to = Some(index + 1);
                                        }
                                        remove_effect = ui.small_button("Remove").clicked();
                                    });
                                    if effect_changed {
                                        self.project.begin_edit(&mut self.history);
                                        self.project.layers[self.project.current_layer].effects
                                            [index] = updated_effect;
                                        self.mark_changed();
                                    }
                                    if let Some(target) = move_to {
                                        self.project.begin_edit(&mut self.history);
                                        self.project.move_layer_effect(
                                            self.project.current_layer,
                                            index,
                                            target,
                                        );
                                        self.mark_changed();
                                        break;
                                    }
                                    if remove_effect {
                                        self.project.begin_edit(&mut self.history);
                                        self.project
                                            .remove_layer_effect(self.project.current_layer, index);
                                        self.mark_changed();
                                        break;
                                    }
                                }
                            });

                        egui::CollapsingHeader::new("Tiles")
                            .default_open(false)
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label("Size");
                                    let mut settings = inspector_settings
                                        .lock()
                                        .expect("settings state is locked");
                                    ui.add(
                                        egui::DragValue::new(&mut settings.tile_size).range(1..=64),
                                    );
                                });
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.tile_name)
                                            .desired_width(110.0)
                                            .hint_text("Name"),
                                    );
                                    if ui.small_button("Create").clicked() {
                                        if let Some(selection) = self.selection.clone() {
                                            let Some(region) = selection.bounds() else {
                                                return;
                                            };
                                            self.project.begin_edit(&mut self.history);
                                            if self.project.add_tile_from_region(
                                                region,
                                                self.tile_name.clone(),
                                            ) {
                                                if let Some(tile) = self.project.tiles.last_mut() {
                                                    for y in 0..region.height {
                                                        for x in 0..region.width {
                                                            if !selection.contains(
                                                                region.x + x,
                                                                region.y + y,
                                                            ) {
                                                                tile.image.pixels
                                                                    [y * region.width + x] =
                                                                    Rgba::TRANSPARENT;
                                                            }
                                                        }
                                                    }
                                                }
                                                self.active_tile = self.project.tiles.len() - 1;
                                                self.mark_changed();
                                                self.status =
                                                    format!("Tile created: {}", self.tile_name);
                                            }
                                        } else {
                                            self.status =
                                                "Select a region before creating a tile"
                                                    .to_owned();
                                        }
                                    }
                                });
                                for (index, tile) in self.project.tiles.iter().enumerate() {
                                    if ui
                                        .selectable_label(
                                            index == self.active_tile,
                                            format!(
                                                "{} · {}×{}",
                                                tile.name, tile.image.width, tile.image.height
                                            ),
                                        )
                                        .clicked()
                                    {
                                        self.active_tile = index;
                                    }
                                }
                            });

                        egui::CollapsingHeader::new("Palette")
                            .default_open(false)
                            .show(ui, |ui| {
                                pixelpro_ui::color_palette(ui, &mut self.color);
                            });
                    });
            });

        let timeline_panel = egui::TopBottomPanel::bottom("timeline-panel").frame(
            egui::Frame::new()
                .fill(Color32::from_rgb(31, 33, 43))
                .inner_margin(egui::Margin::symmetric(10, 4)),
        );
        let timeline_panel = if self.timeline_expanded {
            timeline_panel
                .resizable(true)
                .default_height(170.0)
                .min_height(125.0)
        } else {
            timeline_panel.resizable(false).exact_height(34.0)
        };
        timeline_panel.show(ctx, |ui| {
            let row_height = if self.timeline_expanded { 34.0 } else { 26.0 };
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), row_height),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.horizontal_centered(|ui| {
                        let button_clicked = pixelpro_ui::icon_button_with_icon_size(
                            ui,
                            false,
                            if self.timeline_expanded {
                                pixelpro_ui::UiIcon::TimelineCollapse
                            } else {
                                pixelpro_ui::UiIcon::TimelineExpand
                            },
                            if self.timeline_expanded {
                                "Collapse animation"
                            } else {
                                "Expand animation"
                            },
                            Vec2::splat(24.0),
                            20.0,
                        );
                if button_clicked {
                    self.timeline_expanded = !self.timeline_expanded;
                    ctx.request_repaint();
                }
                if self.timeline_expanded {
                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            let frame_index = self.project.current_frame;
                            let frame_count = self.project.frames.len();
                            if pixelpro_ui::icon_button(
                                ui,
                                false,
                                pixelpro_ui::UiIcon::FirstFrame,
                                "Go to first frame",
                                Vec2::splat(26.0),
                            ) {
                                self.select_frame(0);
                            }
                            if pixelpro_ui::icon_button(
                                ui,
                                false,
                                pixelpro_ui::UiIcon::PreviousFrame,
                                "Previous frame",
                                Vec2::splat(26.0),
                            ) {
                                if let Some(target_frame) =
                                    adjacent_frame_index(frame_index, frame_count, true)
                                {
                                    self.select_frame(target_frame);
                                }
                            }
                            if pixelpro_ui::icon_button(
                                ui,
                                self.playing && self.playback_reverse,
                                if self.playing && self.playback_reverse {
                                    pixelpro_ui::UiIcon::Pause
                                } else {
                                    pixelpro_ui::UiIcon::PlayReverse
                                },
                                if self.playing && self.playback_reverse {
                                    "Pause reverse playback"
                                } else {
                                    "Play backwards"
                                },
                                Vec2::splat(26.0),
                            ) {
                                self.toggle_playback(true);
                            }
                            if pixelpro_ui::icon_button(
                                ui,
                                self.playing && !self.playback_reverse,
                                if self.playing && !self.playback_reverse {
                                    pixelpro_ui::UiIcon::Pause
                                } else {
                                    pixelpro_ui::UiIcon::Play
                                },
                                if self.playing && !self.playback_reverse {
                                    "Pause forward playback"
                                } else {
                                    "Play forwards"
                                },
                                Vec2::splat(26.0),
                            ) {
                                self.toggle_playback(false);
                            }
                            if pixelpro_ui::icon_button(
                                ui,
                                false,
                                pixelpro_ui::UiIcon::NextFrame,
                                "Next frame",
                                Vec2::splat(26.0),
                            ) {
                                if let Some(target_frame) =
                                    adjacent_frame_index(frame_index, frame_count, false)
                                {
                                    self.select_frame(target_frame);
                                }
                            }
                            if pixelpro_ui::icon_button(
                                ui,
                                false,
                                pixelpro_ui::UiIcon::LastFrame,
                                "Go to last frame",
                                Vec2::splat(26.0),
                            ) {
                                self.select_frame(frame_count - 1);
                            }
                        });
                    });
                    if ui.small_button("Add frame").clicked() {
                        self.project.add_frame(&mut self.history);
                        self.mark_changed();
                    }
                    if ui.small_button("Clone frame").clicked() {
                        self.project.clone_current_frame(&mut self.history);
                        self.mark_changed();
                    }
                    if ui
                        .add_enabled(
                            self.project.frames.len() > 1,
                            egui::Button::new("Delete frame"),
                        )
                        .clicked()
                        && self.project.remove_current_frame(&mut self.history)
                    {
                        self.mark_changed();
                    }
                    ui.separator();
                    let mut speed_mode = self.project.playback_speed_mode;
                    ui.selectable_value(&mut speed_mode, PlaybackSpeedMode::FramesPerSecond, "FPS");
                    ui.selectable_value(&mut speed_mode, PlaybackSpeedMode::Milliseconds, "ms");
                    if speed_mode != self.project.playback_speed_mode {
                        self.project.begin_edit(&mut self.history);
                        self.project.set_playback_speed_mode(speed_mode);
                        self.mark_changed();
                    }
                    if self.project.playback_speed_mode == PlaybackSpeedMode::Milliseconds {
                        let mut duration_ms = self.project.frame_duration_ms;
                        if ui
                            .add(
                                egui::DragValue::new(&mut duration_ms)
                                    .range(1.0..=100_000.0)
                                    .speed(1.0)
                                    .max_decimals(0)
                                    .suffix(" ms"),
                            )
                            .changed()
                        {
                            self.project.begin_edit(&mut self.history);
                            self.project.set_frame_duration_ms(duration_ms);
                            self.mark_changed();
                        }
                    } else {
                        let mut fps = self.project.fps;
                        let response = ui.add(
                            egui::DragValue::new(&mut fps)
                                .range(0.01..=1_000.0)
                                .speed(1.0)
                                .max_decimals(3),
                        );
                        if response.changed() {
                            if response.dragged() {
                                fps = fps.clamp(1.0, 100.0);
                            }
                            self.project.begin_edit(&mut self.history);
                            self.project.set_fps(fps);
                            self.mark_changed();
                        }
                    }
                    ui.separator();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "{} frames",
                                self.project.frames.len()
                            ))
                            .weak(),
                        );
                    });
                        }
                    });
                },
            );
            if self.timeline_expanded {
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new("Layers").small().strong());
                    if ui.small_button("Add layer").clicked() {
                        self.project.add_layer(&mut self.history);
                        self.mark_changed();
                    }
                    if ui.small_button("Duplicate layer").clicked()
                        && self.project.duplicate_current_layer(&mut self.history)
                    {
                        self.mark_changed();
                    }
                    if ui
                        .add_enabled(
                            self.project.layers.len() > 1,
                            egui::Button::new("Delete layer"),
                        )
                        .on_hover_text("Delete the selected layer")
                        .clicked()
                        && self.project.remove_current_layer(&mut self.history)
                    {
                        self.mark_changed();
                    }
                    let layer_index = self.project.current_layer;
                    if ui
                        .add_enabled(
                            layer_index + 1 < self.project.layers.len(),
                            egui::Button::new("Move layer up"),
                        )
                        .on_hover_text("Move the layer up")
                        .clicked()
                    {
                        self.project.begin_edit(&mut self.history);
                        if self.project.move_layer(layer_index, layer_index + 1) {
                            self.mark_changed();
                        }
                    }
                    if ui
                        .add_enabled(layer_index > 0, egui::Button::new("Move layer down"))
                        .on_hover_text("Move the layer down")
                        .clicked()
                    {
                        self.project.begin_edit(&mut self.history);
                        if self.project.move_layer(layer_index, layer_index - 1) {
                            self.mark_changed();
                        }
                    }
                    ui.separator();
                    ui.label(egui::RichText::new("Frame").small().strong());
                    let frame_index = self.project.current_frame;
                    if ui
                        .add_enabled(frame_index > 0, egui::Button::new("Move earlier"))
                        .on_hover_text("Move earlier")
                        .clicked()
                        && self
                            .project
                            .move_frame(frame_index, frame_index - 1, &mut self.history)
                    {
                        self.mark_changed();
                    }
                    if ui
                        .add_enabled(
                            frame_index + 1 < self.project.frames.len(),
                            egui::Button::new("Move later"),
                        )
                        .on_hover_text("Move later")
                        .clicked()
                        && self
                            .project
                            .move_frame(frame_index, frame_index + 1, &mut self.history)
                    {
                        self.mark_changed();
                    }
                    let is_linked = self.project.frames[frame_index].link_group.is_some();
                    if ui
                        .add_enabled(
                            frame_index > 0
                                && self.project.frames[frame_index].link_group
                                    != self.project.frames[frame_index - 1].link_group,
                            egui::Button::new("Link to previous"),
                        )
                        .clicked()
                    {
                        if self
                            .project
                            .link_frames(frame_index - 1, frame_index, &mut self.history)
                        {
                            self.mark_changed();
                        }
                    }
                    if ui
                        .add_enabled(is_linked, egui::Button::new("Unlink"))
                        .clicked()
                        && self.project.unlink_frame(frame_index, &mut self.history)
                    {
                        self.mark_changed();
                    }
                    if is_linked {
                        ui.label("Linked image");
                    }
                });
                ui.separator();
                egui::ScrollArea::both()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let mut frame_rects = Vec::new();
                        let mut layer_rects = Vec::new();
                        egui::Grid::new("timeline-cels")
                            .spacing(Vec2::new(3.0, 3.0))
                            .show(ui, |ui| {
                                ui.add_sized(
                                    Vec2::new(160.0, TIMELINE_ROW_HEIGHT),
                                    egui::Label::new(
                                        egui::RichText::new("LAYERS / FRAMES")
                                            .small()
                                            .strong()
                                            .weak(),
                                    ),
                                );
                                for frame_index in 0..self.project.frames.len() {
                                    let linked =
                                        self.project.frames[frame_index].link_group.is_some();
                                    let frame_response = ui
                                        .add_sized(
                                            Vec2::new(68.0, TIMELINE_ROW_HEIGHT),
                                            egui::Button::new(if linked {
                                                format!("{:02} [L]", frame_index + 1)
                                            } else {
                                                format!("{:02}", frame_index + 1)
                                            })
                                            .selected(self.project.current_frame == frame_index)
                                            .sense(Sense::click_and_drag()),
                                        )
                                        .on_hover_text(if linked {
                                            "Frame with linked image · Drag to reorder"
                                        } else {
                                            "Independent frame · Drag to reorder"
                                        });
                                    frame_rects.push(frame_response.rect);
                                    if frame_response.drag_started() {
                                        self.dragging_frame = Some(frame_index);
                                    }
                                    if frame_response.clicked() && self.dragging_frame.is_none() {
                                        self.select_frame(frame_index);
                                    }
                                }
                                ui.end_row();
                                for layer_index in (0..self.project.layers.len()).rev() {
                                    ui.horizontal(|ui| {
                                        let visible = self.project.layers[layer_index].visible;
                                        if pixelpro_ui::icon_button(
                                            ui,
                                            visible,
                                            if visible {
                                                pixelpro_ui::UiIcon::EyeOpen
                                            } else {
                                                pixelpro_ui::UiIcon::EyeClosed
                                            },
                                            if visible {
                                                "Hide layer"
                                            } else {
                                                "Show layer"
                                            },
                                            Vec2::new(25.0, 25.0),
                                        ) {
                                            self.project.begin_edit(&mut self.history);
                                            self.project.layers[layer_index].visible = !visible;
                                            self.mark_changed();
                                        }
                                        let is_renaming = self.rename_target
                                            == Some(RenameTarget::Layer(layer_index));
                                        let layer_name = self.project.layers[layer_index].name.clone();
                                        let mut finish_rename = false;
                                        let mut cancel_rename = false;
                                        let (layer_response, layer_rect) = if is_renaming {
                                            let (icon_response, response) = ui
                                                .horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 0.0;
                                                    let icon_response = ui.add_sized(
                                                        Vec2::new(26.0, 25.0),
                                                        egui::Button::new("").selected(
                                                            self.project.current_layer
                                                                == layer_index,
                                                        ),
                                                    );
                                                    pixelpro_ui::paint_icon(
                                                        ui,
                                                        Rect::from_center_size(
                                                            icon_response.rect.center(),
                                                            Vec2::splat(18.0),
                                                        ),
                                                        pixelpro_ui::UiIcon::Layer,
                                                        if self.project.current_layer == layer_index {
                                                            Color32::WHITE
                                                        } else {
                                                            Color32::from_rgb(203, 205, 214)
                                                        },
                                                    );
                                                    let edit_size =
                                                        Vec2::new(102.0, TIMELINE_ROW_HEIGHT);
                                                    let response = with_rounded_editor_style(
                                                        ui,
                                                        |ui| {
                                                            ui.add_sized(
                                                                edit_size,
                                                                egui::TextEdit::singleline(
                                                                    &mut self.rename_buffer,
                                                                )
                                                                .font(egui::FontId::proportional(
                                                                    12.0,
                                                                ))
                                                                .min_size(edit_size)
                                                                .vertical_align(egui::Align::Center)
                                                                .hint_text("Layer name"),
                                                            )
                                                        },
                                                    );
                                                    (icon_response, response)
                                                })
                                                .inner;
                                            if self.rename_focus_requested {
                                                response.request_focus();
                                                self.rename_focus_requested = false;
                                            }
                                            finish_rename = response.lost_focus()
                                                || ui.input(|input| {
                                                    input.key_pressed(egui::Key::Enter)
                                                });
                                            cancel_rename = ui.input(|input| {
                                                input.key_pressed(egui::Key::Escape)
                                            });
                                            let layer_rect = icon_response.rect.union(response.rect);
                                            (response, layer_rect)
                                        } else {
                                            let response = pixelpro_ui::layer_button(
                                                ui,
                                                self.project.current_layer == layer_index,
                                                &layer_name,
                                                Vec2::new(128.0, 25.0),
                                            );
                                            let layer_rect = response.rect;
                                            (response, layer_rect)
                                        };
                                        layer_rects.push(layer_rect);
                                        if layer_response.drag_started() {
                                            self.dragging_layer = Some(layer_index);
                                        }
                                        if !is_renaming
                                            && layer_response.clicked()
                                            && self.dragging_layer.is_none()
                                        {
                                            self.project.current_layer = layer_index;
                                        }
                                        if !is_renaming && layer_response.double_clicked() {
                                            self.start_rename(
                                                RenameTarget::Layer(layer_index),
                                                &layer_name,
                                            );
                                        }
                                        if cancel_rename {
                                            self.finish_rename(true);
                                        } else if finish_rename {
                                            self.finish_rename(false);
                                        }
                                    });
                                    for frame_index in 0..self.project.frames.len() {
                                        let active = self.project.current_frame == frame_index
                                            && self.project.current_layer == layer_index;
                                        let cel_response = ui.add_sized(
                                            Vec2::new(68.0, 25.0),
                                            egui::Button::new("").selected(active),
                                        );
                                        paint_cel_thumbnail(
                                            ui,
                                            cel_response.rect,
                                            &self.project.frames[frame_index].cels[layer_index]
                                                .pixels,
                                            self.project.width,
                                            self.project.height,
                                        );
                                        if cel_response
                                            .on_hover_text(format!(
                                                "Layer {} · Frame {}",
                                                layer_index + 1,
                                                frame_index + 1
                                            ))
                                            .clicked()
                                        {
                                            self.project.current_layer = layer_index;
                                            self.project.current_frame = frame_index;
                                            self.canvas_texture = None;
                                            self.onion_texture = None;
                                        }
                                    }
                                    ui.end_row();
                                }
                            });

                        let grid_rect = ui.min_rect().intersect(ui.clip_rect());
                        let pointer_position = ui.input(|input| input.pointer.hover_pos());
                        let frame_drop_slot = self.dragging_frame.and_then(|_| {
                            pointer_position.and_then(|pointer| {
                                timeline_insertion_slot(&frame_rects, pointer, true, grid_rect)
                            })
                        });
                        let layer_drop_slot = self.dragging_layer.and_then(|_| {
                            pointer_position.and_then(|pointer| {
                                timeline_insertion_slot(&layer_rects, pointer, false, grid_rect)
                            })
                        });

                        if let Some(slot) = frame_drop_slot {
                            if let Some(x) = timeline_insertion_line(&frame_rects, slot, true) {
                                ui.painter().line_segment(
                                    [
                                        Pos2::new(x, frame_rects[0].top()),
                                        Pos2::new(x, grid_rect.bottom()),
                                    ],
                                    egui::Stroke::new(3.0_f32, Color32::from_rgb(80, 190, 255)),
                                );
                            }
                        }
                        if let Some(slot) = layer_drop_slot {
                            if let Some(y) = timeline_insertion_line(&layer_rects, slot, false) {
                                ui.painter().line_segment(
                                    [Pos2::new(grid_rect.left(), y), Pos2::new(grid_rect.right(), y)],
                                    egui::Stroke::new(3.0_f32, Color32::from_rgb(80, 190, 255)),
                                );
                            }
                        }

                        if ui.input(|input| {
                            input.pointer.button_released(egui::PointerButton::Primary)
                        }) {
                            if let (Some(source_frame), Some(slot)) =
                                (self.dragging_frame, frame_drop_slot)
                            {
                                if let Some(target_frame) = frame_move_target(
                                    source_frame,
                                    slot,
                                    self.project.frames.len(),
                                ) {
                                    if self.project.move_frame(
                                        source_frame,
                                        target_frame,
                                        &mut self.history,
                                    ) {
                                        self.mark_changed();
                                    }
                                }
                            }
                            if let (Some(source_layer), Some(slot)) =
                                (self.dragging_layer, layer_drop_slot)
                            {
                                if let Some(target_layer) = layer_move_target(
                                    source_layer,
                                    slot,
                                    self.project.layers.len(),
                                ) {
                                    if source_layer != target_layer {
                                        self.project.begin_edit(&mut self.history);
                                        if self.project.move_layer(source_layer, target_layer) {
                                            self.mark_changed();
                                        }
                                    }
                                }
                            }
                        }
                    });
            }
            if ui.input(|input| {
                input.pointer.button_released(egui::PointerButton::Primary)
            }) {
                self.dragging_frame = None;
                self.dragging_layer = None;
            }
        });

        egui::TopBottomPanel::bottom("status")
            .exact_height(25.0)
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(34, 35, 41))
                    .inner_margin(egui::Margin::symmetric(10, 2)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(&self.status).small());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "{} × {} px   ·   Layer {}   ·   Frame {}/{}",
                                self.project.width,
                                self.project.height,
                                self.project.current_layer + 1,
                                self.project.current_frame + 1,
                                self.project.frames.len()
                            ))
                            .small()
                            .weak(),
                        );
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(31, 32, 38))
                    .inner_margin(egui::Margin::same(12)),
            )
            .show(ctx, |ui| {
                self.canvas_ui(ui, ctx);
                #[cfg(not(target_arch = "wasm32"))]
                if !ctx.input(|input| input.viewport().maximized.unwrap_or(false)) {
                    let _ = native_window_resize_handles(ui, ctx);
                }
            });

        self.settings_window(ctx);
        let remember_tool_settings_per_document =
            self.settings_snapshot().remember_tool_settings_per_document;
        self.sync_tool_settings_mode(remember_tool_settings_per_document);
        self.canvas_dialogs(ctx);
        self.close_confirmation_dialog(ctx);
    }
}

#[cfg(target_os = "windows")]
#[link(name = "winmm")]
extern "system" {
    fn PlaySoundW(sound: *const u16, module: *mut std::ffi::c_void, flags: u32) -> i32;
}

fn play_wave(path: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        const SND_ASYNC: u32 = 0x0000_0001;
        const SND_NODEFAULT: u32 = 0x0000_0002;
        const SND_FILENAME: u32 = 0x0002_0000;
        let mut path: Vec<u16> = std::ffi::OsStr::new(path).encode_wide().collect();
        path.push(0);
        let success = unsafe {
            PlaySoundW(
                path.as_ptr(),
                std::ptr::null_mut(),
                SND_ASYNC | SND_FILENAME | SND_NODEFAULT,
            )
        };
        if success == 0 {
            return Err("Windows could not open the WAV file.".to_owned());
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        Err("WAV playback is available on Windows.".to_owned())
    }
}

fn play_wave_data(data: &[u8]) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        const SND_ASYNC: u32 = 0x0000_0001;
        const SND_NODEFAULT: u32 = 0x0000_0002;
        const SND_MEMORY: u32 = 0x0000_0004;
        let success = unsafe {
            PlaySoundW(
                data.as_ptr() as *const u16,
                std::ptr::null_mut(),
                SND_ASYNC | SND_NODEFAULT | SND_MEMORY,
            )
        };
        if success == 0 {
            return Err("Windows could not play the embedded WAV.".to_owned());
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = data;
        Err("WAV playback is available on Windows.".to_owned())
    }
}

fn stop_wave() {
    #[cfg(target_os = "windows")]
    unsafe {
        const SND_PURGE: u32 = 0x0000_0040;
        PlaySoundW(std::ptr::null(), std::ptr::null_mut(), SND_PURGE);
    }
}

impl Drop for PixelEditorApp {
    fn drop(&mut self) {
        stop_wave();
    }
}

#[cfg(test)]
mod timeline_control_tests {
    use super::{
        adjacent_frame_index, advance_playback_clock, canvas_pan_gesture_active,
        editor_shortcuts_enabled, frame_move_target, layer_move_target, timeline_insertion_line,
        timeline_insertion_slot, Tool,
    };
    use eframe::egui::{Pos2, Rect, Vec2};
    use web_time::{Duration, Instant};

    #[test]
    fn adjacent_frames_wrap_in_both_directions() {
        assert_eq!(adjacent_frame_index(0, 3, true), Some(2));
        assert_eq!(adjacent_frame_index(2, 3, false), Some(0));
        assert_eq!(adjacent_frame_index(1, 3, true), Some(0));
        assert_eq!(adjacent_frame_index(1, 3, false), Some(2));
    }

    #[test]
    fn editor_shortcuts_yield_when_a_text_field_has_focus() {
        assert!(editor_shortcuts_enabled(false));
        assert!(!editor_shortcuts_enabled(true));
    }

    #[test]
    fn hand_tool_and_existing_gestures_pan_the_canvas() {
        assert!(canvas_pan_gesture_active(
            false,
            false,
            true,
            false,
            Tool::Hand,
            Tool::Pencil,
        ));
        assert!(canvas_pan_gesture_active(
            false,
            false,
            false,
            true,
            Tool::Pencil,
            Tool::Hand,
        ));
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
            false,
            true,
            false,
            Tool::Pencil,
            Tool::Hand,
        ));
    }

    #[test]
    fn adjacent_frame_navigation_handles_empty_and_single_frame_timelines() {
        assert_eq!(adjacent_frame_index(0, 0, false), None);
        assert_eq!(adjacent_frame_index(0, 1, true), Some(0));
        assert_eq!(adjacent_frame_index(0, 1, false), Some(0));
    }

    #[test]
    fn timeline_insertion_guides_snap_to_the_middle_of_item_gaps() {
        let frame_rects = [
            Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(20.0, 10.0)),
            Rect::from_min_size(Pos2::new(34.0, 20.0), Vec2::new(20.0, 10.0)),
        ];
        let layer_rects = [
            Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(20.0, 10.0)),
            Rect::from_min_size(Pos2::new(10.0, 34.0), Vec2::new(20.0, 10.0)),
        ];
        let area = Rect::from_min_size(Pos2::ZERO, Vec2::new(100.0, 100.0));

        let frame_slot = timeline_insertion_slot(&frame_rects, Pos2::new(32.0, 25.0), true, area);
        assert_eq!(frame_slot, Some(1));
        assert_eq!(
            timeline_insertion_line(&frame_rects, frame_slot.unwrap(), true),
            Some(32.0)
        );

        let layer_slot = timeline_insertion_slot(&layer_rects, Pos2::new(20.0, 32.0), false, area);
        assert_eq!(layer_slot, Some(1));
        assert_eq!(
            timeline_insertion_line(&layer_rects, layer_slot.unwrap(), false),
            Some(32.0)
        );
    }

    #[test]
    fn timeline_insertion_slots_map_to_final_frame_and_layer_indices() {
        assert_eq!(frame_move_target(0, 2, 3), Some(1));
        assert_eq!(frame_move_target(2, 0, 3), Some(0));
        assert_eq!(frame_move_target(1, 1, 3), Some(1));

        assert_eq!(layer_move_target(0, 1, 3), Some(1));
        assert_eq!(layer_move_target(0, 0, 3), Some(2));
        assert_eq!(layer_move_target(0, 3, 3), Some(0));
        assert_eq!(layer_move_target(2, 1, 3), Some(2));
    }

    #[test]
    fn playback_clock_keeps_its_schedule_after_a_late_update() {
        let start = Instant::now();
        let mut last_tick = start;
        let frame_duration = Duration::from_millis(100);

        assert!(!advance_playback_clock(
            &mut last_tick,
            start + Duration::from_millis(99),
            frame_duration,
        ));
        assert!(advance_playback_clock(
            &mut last_tick,
            start + Duration::from_millis(350),
            frame_duration,
        ));
        assert_eq!(last_tick, start + Duration::from_millis(100));
        assert!(advance_playback_clock(
            &mut last_tick,
            start + Duration::from_millis(350),
            frame_duration,
        ));
        assert_eq!(last_tick, start + Duration::from_millis(200));
        assert!(advance_playback_clock(
            &mut last_tick,
            start + Duration::from_millis(350),
            frame_duration,
        ));
        assert_eq!(last_tick, start + Duration::from_millis(300));
        assert!(!advance_playback_clock(
            &mut last_tick,
            start + Duration::from_millis(350),
            frame_duration,
        ));
    }
}


#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result<()> {
    fn pixelpro_native_icon() -> egui::IconData {
        let svg_data = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/icons/icon.svg"
        ));
        let tree = usvg::Tree::from_data(
            svg_data,
            &usvg::Options::default(),
            &usvg::Resolvers::default(),
        )
        .expect("Failed to parse the icon SVG");

        let size = 64;
        let mut pixmap = tiny_skia::Pixmap::new(size, size).unwrap();
        let svg_size = tree.size();
        let transform = tiny_skia::Transform::from_scale(
            size as f32 / svg_size.width(),
            size as f32 / svg_size.height(),
        );
        resvg::render(&tree, transform, &mut pixmap.as_mut());

        let rgba: Vec<u8> = pixmap
            .pixels()
            .iter()
            .flat_map(|p| {
                let c = p.demultiply();
                [c.red(), c.green(), c.blue(), c.alpha()]
            })
            .collect();

        egui::IconData {
            rgba,
            width: size,
            height: size,
        }
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PixelPro · Pixel art editor")
            .with_icon(pixelpro_native_icon())
            .with_decorations(false)
            .with_inner_size([1440.0, 920.0])
            .with_min_inner_size([1000.0, 700.0]),
        ..Default::default()
    };
    eframe::run_native(
        "PixelPro",
        options,
        Box::new(|creation_context| {
            #[cfg(target_os = "windows")]
            apply_windows_rounded_corners(creation_context);
            Ok(Box::<PixelEditorApp>::default())
        }),
    )
}

#[cfg(target_arch = "wasm32")]
fn main() {
    use eframe::wasm_bindgen::JsCast as _;

    wasm_bindgen_futures::spawn_local(async {
        let document = web_sys::window()
            .expect("No browser window")
            .document()
            .expect("No HTML document");
        let canvas = document
            .get_element_by_id("the_canvas_id")
            .expect("Missing canvas element with id the_canvas_id")
            .dyn_into::<web_sys::HtmlCanvasElement>()
            .expect("the_canvas_id is not a canvas");
        eframe::WebRunner::new()
            .start(
                canvas,
                eframe::WebOptions::default(),
                Box::new(|_creation_context| Ok(Box::<PixelEditorApp>::default())),
            )
            .await
            .expect("Could not start PixelPro in the browser");
    });
}

#[cfg(target_arch = "wasm32")]
fn download_browser_file(filename: &str, mime_type: &str, bytes: &[u8]) -> Result<(), String> {
    use eframe::wasm_bindgen::JsCast as _;

    let parts = js_sys::Array::new();
    parts.push(&js_sys::Uint8Array::from(bytes));
    let options = web_sys::BlobPropertyBag::new();
    options.set_type(mime_type);
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options).map_err(
        |error| {
            error
                .as_string()
                .unwrap_or_else(|| "Could not create the file.".to_owned())
        },
    )?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(|error| {
        error
            .as_string()
            .unwrap_or_else(|| "Could not create the download.".to_owned())
    })?;
    let document = web_sys::window()
        .and_then(|window| window.document())
        .ok_or_else(|| "No HTML document.".to_owned())?;
    let anchor = document
        .create_element("a")
        .map_err(|error| {
            error
                .as_string()
                .unwrap_or_else(|| "Could not create the download.".to_owned())
        })?
        .dyn_into::<web_sys::HtmlAnchorElement>()
        .map_err(|_| "Could not prepare the download.".to_owned())?;
    anchor.set_href(&url);
    anchor.set_download(filename);
    let root = document
        .document_element()
        .ok_or_else(|| "Could not find the root HTML element.".to_owned())?;
    root.append_child(&anchor).map_err(|error| {
        error
            .as_string()
            .unwrap_or_else(|| "Could not start the download.".to_owned())
    })?;
    anchor.click();
    let _ = root.remove_child(&anchor);
    if let Some(window) = web_sys::window() {
        let revoke_url = url.clone();
        let callback = eframe::wasm_bindgen::closure::Closure::once_into_js(move || {
            let _ = web_sys::Url::revoke_object_url(&revoke_url);
        });
        let _ = window
            .set_timeout_with_callback_and_timeout_and_arguments_0(callback.unchecked_ref(), 1000);
    }
    Ok(())
}

#[cfg(test)]
mod canvas_tests;
