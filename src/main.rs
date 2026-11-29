use eframe::egui::{self, Color32, Pos2, Rect, Sense, TextureHandle, TextureOptions, Vec2};
#[cfg(not(target_arch = "wasm32"))]
use pixelpro_core::AudioCue;
use pixelpro_core::{
    brush_shape_contains_pixel, BrushShape, History, LayerEffect, PixelBuffer, PixelFilter,
    PixelProject, Region, Rgba, Transform,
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
#[cfg(target_arch = "wasm32")]
use browser_files::{BrowserFile, BrowserFileAction};

const MAX_CANVAS_ZOOM: f32 = 256.0;
const MIN_CANVAS_ZOOM: f32 = 0.1;
const CANVAS_FIT_MARGIN: f32 = 32.0;
const MIN_CANVAS_FIT_MARGIN: f32 = 4.0;
const MIN_CHECKER_SCREEN_SIZE: f32 = 1.25;
const BRUSH_SCROLL_STEP: f32 = 40.0;
const MIDDLE_CLICK_MAX_DISTANCE: f32 = 4.0;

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
    let center = response.rect.center();
    let icon_color = ui.visuals().widgets.inactive.fg_stroke.color;
    if response.hovered() {
        let fill = match control {
            NativeWindowControl::Close => Color32::from_rgb(170, 55, 61),
            _ => Color32::from_rgb(65, 68, 80),
        };
        ui.painter().rect_filled(response.rect, 3.0, fill);
    }

    match control {
        NativeWindowControl::Minimize => {
            ui.painter().line_segment(
                [center + Vec2::new(-4.0, 0.0), center + Vec2::new(4.0, 0.0)],
                egui::Stroke::new(1.5_f32, icon_color),
            );
        }
        NativeWindowControl::Maximized(false) => {
            ui.painter().rect_stroke(
                Rect::from_center_size(center, Vec2::splat(9.0)),
                0.0,
                egui::Stroke::new(1.2_f32, icon_color),
                egui::StrokeKind::Inside,
            );
        }
        NativeWindowControl::Maximized(true) => {
            let back = Rect::from_center_size(center + Vec2::new(-1.5, 1.5), Vec2::splat(8.0));
            let front = Rect::from_center_size(center + Vec2::new(1.5, -1.5), Vec2::splat(8.0));
            ui.painter().rect_stroke(
                back,
                0.0,
                egui::Stroke::new(1.2_f32, icon_color),
                egui::StrokeKind::Inside,
            );
            ui.painter().rect_stroke(
                front,
                0.0,
                egui::Stroke::new(1.2_f32, icon_color),
                egui::StrokeKind::Inside,
            );
        }
        NativeWindowControl::Close => {
            ui.painter().line_segment(
                [center + Vec2::new(-3.5, -3.5), center + Vec2::new(3.5, 3.5)],
                egui::Stroke::new(1.5_f32, icon_color),
            );
            ui.painter().line_segment(
                [center + Vec2::new(3.5, -3.5), center + Vec2::new(-3.5, 3.5)],
                egui::Stroke::new(1.5_f32, icon_color),
            );
        }
    }

    let tooltip = match control {
        NativeWindowControl::Minimize => "Minimizar",
        NativeWindowControl::Maximized(false) => "Maximizar ventana",
        NativeWindowControl::Maximized(true) => "Restaurar ventana",
        NativeWindowControl::Close => "Cerrar",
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

fn should_continue_stroke(tool: Option<Tool>, button_down: bool, response_dragged: bool) -> bool {
    button_down && (tool.is_some_and(is_brush_tool) || response_dragged)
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
            if delta.y.abs() <= f32::EPSILON {
                continue;
            }
            if modifiers.ctrl || ctrl_down {
                wheel.brush_delta += normalized_brush_wheel_delta(*unit, delta.y);
            } else {
                wheel.zoom_delta += match unit {
                    egui::MouseWheelUnit::Point => delta.y,
                    egui::MouseWheelUnit::Line => delta.y * BRUSH_SCROLL_STEP,
                    egui::MouseWheelUnit::Page => delta.y * BRUSH_SCROLL_STEP * 4.0,
                };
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

fn canvas_pan_gesture_active(middle_down: bool, space_down: bool, primary_down: bool) -> bool {
    middle_down || (space_down && primary_down)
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
    Select,
    Tile,
}

struct MiddleClick {
    started_at: Instant,
    start_position: Pos2,
    pixel: (usize, usize),
    moved: bool,
}

struct DrawingDocument {
    project: PixelProject,
    history: History,
    project_path: String,
    dirty: bool,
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
    onion_opacity: u8,
    playback_speed: f32,
    ui_scale: f32,
    applied_ui_scale: f32,
    crosshair_cursor: bool,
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
            onion_opacity: 110,
            playback_speed: 1.0,
            ui_scale: 1.0,
            applied_ui_scale: 1.0,
            crosshair_cursor: true,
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
    brush_size: usize,
    brush_shape: BrushShape,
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
    last_pixel: Option<(usize, usize)>,
    last_brush_pixel: Option<(isize, isize)>,
    stroke_start: Option<(usize, usize)>,
    selection: Option<Region>,
    clipboard: Option<PixelBuffer>,
    import_path: String,
    aseprite_path: String,
    audio_path: String,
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
        let project = PixelProject::new(64, 64).expect("dimensiones predeterminadas válidas");

        Self {
            project: project.clone(),
            history: History::default(),
            documents: vec![DrawingDocument {
                project,
                history: History::default(),
                project_path: String::new(),
                dirty: false,
            }],
            active_document: 0,
            left_tool: Tool::Pencil,
            right_tool: Tool::Eraser,
            stroke_tool: None,
            stroke_button: None,
            stroke_edit_started: false,
            color: Color32::from_rgb(240, 92, 82),
            brush_size: 1,
            brush_shape: BrushShape::Square,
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
            clipboard: None,
            import_path: String::new(),
            aseprite_path: String::new(),
            audio_path: String::new(),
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

        let previous_index = self.active_document;
        {
            let previous = &mut self.documents[previous_index];
            std::mem::swap(&mut self.project, &mut previous.project);
            std::mem::swap(&mut self.history, &mut previous.history);
            std::mem::swap(&mut self.project_path, &mut previous.project_path);
            std::mem::swap(&mut self.dirty, &mut previous.dirty);
        }
        {
            let next = &mut self.documents[index];
            std::mem::swap(&mut self.project, &mut next.project);
            std::mem::swap(&mut self.history, &mut next.history);
            std::mem::swap(&mut self.project_path, &mut next.project_path);
            std::mem::swap(&mut self.dirty, &mut next.dirty);
        }

        self.active_document = index;
        self.canvas_width = self.project.width;
        self.canvas_height = self.project.height;
        self.canvas_texture = None;
        self.canvas_texture_dirty = false;
        self.canvas_texture_dirty_region = None;
        self.onion_texture = None;
        self.selection = None;
        self.clipboard = None;
        self.active_tile = 0;
        self.last_pixel = None;
        self.last_brush_pixel = None;
        self.stroke_start = None;
        self.canvas_pan = Vec2::ZERO;
        self.fit_canvas_requested = true;
        self.playing = false;
        self.stop_audio();
        self.status = format!("Dibujo activo: {}", self.project.name);
    }

    fn open_document_tab(
        &mut self,
        project: PixelProject,
        project_path: String,
        status: String,
    ) {
        let index = self.documents.len();
        self.documents.push(DrawingDocument {
            project,
            history: History::default(),
            project_path,
            dirty: false,
        });
        self.switch_document(index);
        self.status = status;
    }

    fn create_new_canvas(&mut self, width: usize, height: usize) {
        match PixelProject::new(width, height) {
            Ok(project) => self.open_document_tab(
                project,
                String::new(),
                format!("Nuevo lienzo de {width} × {height} px"),
            ),
            Err(error) => self.status = error,
        }
    }

    fn resize_active_canvas(&mut self, width: usize, height: usize) {
        if width == self.project.width && height == self.project.height {
            self.status = "El lienzo ya tiene ese tamaño".to_owned();
            return;
        }

        self.project.begin_edit(&mut self.history);
        match self.project.resize_canvas(width, height) {
            Ok(()) => {
                self.canvas_width = width;
                self.canvas_height = height;
                self.canvas_texture = None;
                self.selection = None;
                self.fit_canvas_requested = true;
                self.mark_changed();
                self.status = format!("Lienzo redimensionado a {width} × {height} px");
            }
            Err(error) => self.status = error,
        }
    }

    fn canvas_dialogs(&mut self, ctx: &egui::Context) {
        if self.show_new_canvas_dialog {
            let mut open = self.show_new_canvas_dialog;
            let mut create = false;
            let mut cancel = false;
            egui::Window::new("Nuevo lienzo")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Ancho");
                        ui.add(
                            egui::DragValue::new(&mut self.canvas_width)
                                .range(1..=pixelpro_core::MAX_DIMENSION)
                                .suffix(" px"),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("Alto");
                        ui.add(
                            egui::DragValue::new(&mut self.canvas_height)
                                .range(1..=pixelpro_core::MAX_DIMENSION)
                                .suffix(" px"),
                        );
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Crear lienzo").clicked() {
                            create = true;
                        }
                        if ui.button("Cancelar").clicked() {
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
            egui::Window::new("Redimensionar lienzo")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Ancho");
                        ui.add(
                            egui::DragValue::new(&mut self.canvas_width)
                                .range(1..=pixelpro_core::MAX_DIMENSION)
                                .suffix(" px"),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("Alto");
                        ui.add(
                            egui::DragValue::new(&mut self.canvas_height)
                                .range(1..=pixelpro_core::MAX_DIMENSION)
                                .suffix(" px"),
                        );
                    });
                    ui.label("El contenido conserva su esquina superior izquierda; al reducir, se recorta.");
                    ui.horizontal(|ui| {
                        if ui.button("Aplicar").clicked() {
                            resize = true;
                        }
                        if ui.button("Cancelar").clicked() {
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
            .expect("estado de ajustes bloqueado")
            .clone()
    }

    fn consume_onion_settings_changed(&mut self) {
        let changed = {
            let mut settings = self.settings.lock().expect("estado de ajustes bloqueado");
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

    fn mark_brush_changed(&mut self, from: (isize, isize), to: (isize, isize)) {
        self.dirty = true;
        let Some(region) = brush_damage_region(
            from,
            to,
            self.brush_size,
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
            .filter(|region| region.width > 0 && region.height > 0)
            .unwrap_or(Region::new(0, 0, self.project.width, self.project.height))
    }

    fn apply_filter(&mut self, filter: PixelFilter, label: &str) {
        let region = self.selection;
        self.project.begin_edit(&mut self.history);
        if self.project.apply_filter(filter, region) {
            self.mark_changed();
            self.status = format!("Filtro aplicado: {label}");
        }
    }
}

impl eframe::App for PixelEditorApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(target_arch = "wasm32")]
        self.process_browser_files();
        self.consume_onion_settings_changed();
        let settings = self.settings_snapshot();
        if self.playing {
            let now = Instant::now();
            let duration = Duration::from_millis(
                (self.project.frames[self.project.current_frame].duration_ms as f32
                    / settings.playback_speed.max(0.1))
                .max(10.0) as u64,
            );
            if now.duration_since(self.last_tick) >= duration {
                self.project.current_frame =
                    (self.project.current_frame + 1) % self.project.frames.len();
                self.last_tick = now;
                self.canvas_texture = None;
                self.onion_texture = None;
                self.play_audio_cues();
                ctx.request_repaint_after(duration);
            } else {
                ctx.request_repaint_after(duration - now.duration_since(self.last_tick));
            }
        }
        pixelpro_ui::apply_theme(ctx);
        ctx.set_zoom_factor(settings.applied_ui_scale);

        ctx.input(|input| {
            if input.modifiers.command && input.key_pressed(egui::Key::S) {
                self.save_project(ctx);
            }
            let undo_pressed = input.modifiers.command
                && !input.modifiers.shift
                && input.key_pressed(egui::Key::Z);
            let redo_pressed = input.modifiers.command
                && (input.key_pressed(egui::Key::Y)
                    || (input.modifiers.shift && input.key_pressed(egui::Key::Z)));
            if undo_pressed && self.project.undo(&mut self.history) {
                self.mark_changed();
                self.status = "Deshacer".to_owned();
            }
            if redo_pressed && self.project.redo(&mut self.history) {
                self.mark_changed();
                self.status = "Rehacer".to_owned();
            }
            if input.modifiers.command && input.key_pressed(egui::Key::C) {
                self.clipboard = self.project.copy_region(self.active_region());
                self.status = "Selección copiada".to_owned();
            }
            if input.modifiers.command && input.key_pressed(egui::Key::X) {
                let region = self.active_region();
                self.clipboard = self.project.copy_region(region);
                if self.clipboard.is_some() {
                    self.project.begin_edit(&mut self.history);
                    self.project.cut_region(region);
                    self.mark_changed();
                    self.status = "Selección cortada".to_owned();
                }
            }
            if input.modifiers.command && input.key_pressed(egui::Key::V) {
                if let Some(clipboard) = self.clipboard.clone() {
                    let (x, y) = self
                        .selection
                        .map(|selection| (selection.x, selection.y))
                        .unwrap_or((0, 0));
                    self.project.begin_edit(&mut self.history);
                    if self.project.paste_pixels(x, y, &clipboard) {
                        self.mark_changed();
                        self.status = "Imagen pegada".to_owned();
                    }
                }
            }
            if input.modifiers.command && input.key_pressed(egui::Key::A) {
                self.selection = Some(Region::new(0, 0, self.project.width, self.project.height));
            }
            if input.key_pressed(egui::Key::Delete) || input.key_pressed(egui::Key::Backspace) {
                let region = self.active_region();
                self.project.begin_edit(&mut self.history);
                if self.project.cut_region(region).is_some() {
                    self.mark_changed();
                    self.status = "Selección borrada".to_owned();
                }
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
            if input.key_pressed(egui::Key::B) {
                self.left_tool = Tool::Pencil;
            }
            if input.key_pressed(egui::Key::E) {
                self.left_tool = Tool::Eraser;
            }
            if input.key_pressed(egui::Key::G) {
                self.left_tool = Tool::Fill;
            }
            if input.key_pressed(egui::Key::I) {
                self.left_tool = Tool::Picker;
            }
            if input.key_pressed(egui::Key::L) {
                self.left_tool = Tool::Line;
            }
            if input.key_pressed(egui::Key::R) {
                self.left_tool = Tool::Rectangle;
            }
            if input.key_pressed(egui::Key::M) {
                self.left_tool = Tool::Select;
            }
        });

        let toolbar_settings = Arc::clone(&self.settings);
        egui::TopBottomPanel::top("toolbar")
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(36, 37, 44))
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
                    ui.menu_button("Archivo", |ui| {
                        ui.menu_button("Nuevo", |ui| {
                            for (label, width, height) in [
                                ("Icono pequeño", 16, 16),
                                ("Icono", 32, 32),
                                ("Lienzo", 64, 64),
                                ("Retrato", 128, 128),
                                ("Grande", 256, 256),
                                ("Paisaje", 320, 180),
                                ("HD", 640, 360),
                            ] {
                                if ui.button(format!("{label} · {width} × {height}")).clicked() {
                                    self.create_new_canvas(width, height);
                                    ui.close_menu();
                                }
                            }
                            ui.separator();
                            if ui.button("Tamaño personalizado…").clicked() {
                                self.canvas_width = 64;
                                self.canvas_height = 64;
                                self.show_new_canvas_dialog = true;
                                ui.close_menu();
                            }
                        });
                        if ui.button("Redimensionar lienzo…").clicked() {
                            self.canvas_width = self.project.width;
                            self.canvas_height = self.project.height;
                            self.show_resize_canvas_dialog = true;
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button("Abrir proyecto…").clicked() {
                            self.open_project_dialog(ctx);
                        }
                        if ui.button("Guardar proyecto").clicked() {
                            self.save_project(ctx);
                        }
                        if ui.button("Guardar proyecto como…").clicked() {
                            self.save_project_as(ctx);
                        }
                        ui.separator();
                        if ui.button("Importar imagen PNG…").clicked() {
                            self.import_png_dialog(ctx);
                        }
                        if ui.button("Importar Aseprite…").clicked() {
                            self.import_aseprite_dialog(ctx);
                        }
                        if ui.button("Añadir pista WAV…").clicked() {
                            self.add_audio_cue(ctx);
                        }
                    });
                    ui.menu_button("Edición", |ui| {
                        if ui.button("Deshacer     Ctrl+Z").clicked()
                            && self.project.undo(&mut self.history)
                        {
                            self.mark_changed();
                        }
                        if ui.button("Rehacer     Ctrl+Y / Ctrl+Shift+Z").clicked()
                            && self.project.redo(&mut self.history)
                        {
                            self.mark_changed();
                        }
                        ui.separator();
                        for (transform, label) in [
                            (Transform::FlipHorizontal, "Voltear horizontal"),
                            (Transform::FlipVertical, "Voltear vertical"),
                            (Transform::RotateClockwise, "Rotar 90°"),
                        ] {
                            if ui.button(label).clicked() {
                                let region = self.active_region();
                                self.project.begin_edit(&mut self.history);
                                if self.project.transform_region(region, transform) {
                                    self.mark_changed();
                                }
                            }
                        }
                        ui.separator();
                        if ui.button("Invertir colores").clicked() {
                            self.apply_filter(PixelFilter::Invert, "invertir");
                        }
                        if ui.button("Escala de grises").clicked() {
                            self.apply_filter(PixelFilter::Grayscale, "escala de grises");
                        }
                        if ui.button("Sepia").clicked() {
                            self.apply_filter(PixelFilter::Sepia, "sepia");
                        }
                        ui.separator();
                        if ui.button("Ajustes…").clicked() {
                            toolbar_settings
                                .lock()
                                .expect("estado de ajustes bloqueado")
                                .show_settings = true;
                        }
                    });
                    ui.menu_button("Ver", |ui| {
                        let onion_changed = {
                            let mut settings = toolbar_settings
                                .lock()
                                .expect("estado de ajustes bloqueado");
                            let onion_changed = ui
                                .checkbox(&mut settings.onion_skin, "Onion skin")
                                .changed();
                            ui.checkbox(&mut settings.show_tile_grid, "Guías de tile");
                            ui.add(egui::Slider::new(&mut settings.tile_size, 1..=64).text("Tile"));
                            onion_changed
                        };
                        if onion_changed {
                            self.onion_texture = None;
                        }
                    });
                    ui.menu_button("Exportar", |ui| {
                        if ui.button("Proyecto completo (.ppr)…").clicked() {
                            self.export_project_dialog();
                        }
                        ui.separator();
                        if ui.button("Fotograma actual como PNG…").clicked() {
                            self.export_png_dialog();
                        }
                        if ui.button("Animación como GIF…").clicked() {
                            self.export_gif_dialog();
                        }
                        if ui.button("Animación como spritesheet…").clicked() {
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
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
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
                                "Sin guardar"
                            } else {
                                "Guardado"
                            })
                            .color(if self.dirty {
                                Color32::from_rgb(236, 183, 89)
                            } else {
                                Color32::from_rgb(125, 190, 145)
                            }),
                        );
                        if ui.small_button("+").on_hover_text("Acercar").clicked() {
                            self.zoom = (self.zoom * 1.25).min(MAX_CANVAS_ZOOM);
                        }
                        if ui.small_button("-").on_hover_text("Alejar").clicked() {
                            self.zoom = (self.zoom / 1.25).max(MIN_CANVAS_ZOOM);
                        }
                        if ui
                            .small_button("Ajustar")
                            .on_hover_text("Centrar y ajustar el lienzo al espacio visible")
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
                    let mut selected_document = None;
                    egui::ScrollArea::horizontal()
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                for index in 0..self.documents.len() {
                                    let (project, dirty) = if index == self.active_document {
                                        (&self.project, self.dirty)
                                    } else {
                                        let document = &self.documents[index];
                                        (&document.project, document.dirty)
                                    };
                                    let title = format!(
                                        "{} · {} × {}{}",
                                        project.name,
                                        project.width,
                                        project.height,
                                        if dirty { " •" } else { "" }
                                    );
                                    if ui
                                        .selectable_label(index == self.active_document, title)
                                        .clicked()
                                    {
                                        selected_document = Some(index);
                                    }
                                }
                            });
                        });
                    if let Some(index) = selected_document {
                        self.switch_document(index);
                    }
                }
                #[cfg(not(target_arch = "wasm32"))]
                if drag_response.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
            });

        egui::SidePanel::left("tools")
            .resizable(false)
            .exact_width(64.0)
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(40, 41, 48))
                    .inner_margin(egui::Margin::symmetric(6, 8)),
            )
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(egui::RichText::new("TOOLS").size(9.0).strong().weak());
                    ui.add_space(5.0);
                    for (tool, label, shortcut) in [
                        (Tool::Select, "Selección", "M"),
                        (Tool::Pencil, "Lápiz", "B"),
                        (Tool::Eraser, "Borrador", "E"),
                        (Tool::Fill, "Relleno", "G"),
                        (Tool::Picker, "Cuentagotas", "I"),
                        (Tool::Line, "Línea", "L"),
                        (Tool::Rectangle, "Rectángulo", "R"),
                        (Tool::FilledRectangle, "Rectángulo relleno", ""),
                        (Tool::Ellipse, "Elipse", ""),
                        (Tool::Tile, "Sello de tile", "T"),
                    ] {
                        if let Some(button) = pixelpro_ui::tool_button(
                            ui,
                            self.left_tool == tool,
                            self.right_tool == tool,
                            label,
                            shortcut,
                            (tool == Tool::Picker).then_some("rueda: clic rápido"),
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
                    .fill(Color32::from_rgb(40, 41, 48))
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
                        ui.label(egui::RichText::new("PINCEL").small().strong().weak());
                        ui.horizontal(|ui| {
                            ui.label("Tamaño");
                            let slider_width = (ui.available_width() - 62.0).max(40.0);
                            ui.add_sized(
                                Vec2::new(slider_width, 20.0),
                                egui::Slider::new(&mut self.brush_size, 1..=32)
                                    .show_value(false)
                                    .clamping(egui::SliderClamping::Edits),
                            )
                            .on_hover_text(
                                "El deslizador llega a 32 px; usa el número o Ctrl + rueda para más",
                            );
                            let response = ui.add(
                                egui::DragValue::new(&mut self.brush_size)
                                    .speed(1.0)
                                    .suffix(" px"),
                            );
                            if response.changed() {
                                self.brush_size = self.brush_size.max(1);
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("Forma");
                            egui::ComboBox::from_id_salt("brush-shape-selector")
                                .selected_text(match self.brush_shape {
                                    BrushShape::Square => "Cuadrado",
                                    BrushShape::Circle => "Círculo",
                                })
                                .width(ui.available_width())
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        &mut self.brush_shape,
                                        BrushShape::Square,
                                        "Cuadrado",
                                    );
                                    ui.selectable_value(
                                        &mut self.brush_shape,
                                        BrushShape::Circle,
                                        "Círculo",
                                    );
                                });
                        });
                        ui.separator();

                        egui::CollapsingHeader::new("Propiedades")
                            .default_open(true)
                            .show(ui, |ui| {
                                let layer_index = self.project.current_layer;
                                let frame_index = self.project.current_frame;
                                let mut name = self.project.layers[layer_index].name.clone();
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(&mut name)
                                            .desired_width(ui.available_width())
                                            .hint_text("Nombre de capa"),
                                    )
                                    .changed()
                                {
                                    self.project.begin_edit(&mut self.history);
                                    self.project.layers[layer_index].name = name;
                                    self.mark_changed();
                                }
                                ui.horizontal(|ui| {
                                    ui.label("Opacidad");
                                    ui.checkbox(&mut self.record_opacity, "Clave");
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
                                        "- Quitar clave de opacidad"
                                    } else {
                                        "Crear clave de opacidad"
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

                        egui::CollapsingHeader::new("Efectos de capa")
                            .default_open(false)
                            .show(ui, |ui| {
                                let effect_names = [
                                    "Invertir",
                                    "Escala de grises",
                                    "Sepia",
                                    "Brillo +24",
                                    "Contraste +35",
                                    "Posterizar (4 niveles)",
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
                                if ui.button("Añadir efecto").clicked() {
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
                                        LayerEffect::Invert => "Invertir",
                                        LayerEffect::Grayscale => "Escala de grises",
                                        LayerEffect::Sepia => "Sepia",
                                        LayerEffect::Brightness(_) => "Brillo",
                                        LayerEffect::Contrast(_) => "Contraste",
                                        LayerEffect::Posterize(_) => "Posterizar",
                                    };
                                    let description = match effect {
                                        LayerEffect::Brightness(amount)
                                        | LayerEffect::Contrast(amount) => {
                                            format!("{label} ({amount})")
                                        }
                                        LayerEffect::Posterize(levels) => {
                                            format!("{label} ({levels} niveles)")
                                        }
                                        _ => label.to_owned(),
                                    };
                                    if ui.small_button(format!("Quitar: {description}")).clicked() {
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
                                    ui.label("Tamaño");
                                    let mut settings = inspector_settings
                                        .lock()
                                        .expect("estado de ajustes bloqueado");
                                    ui.add(
                                        egui::DragValue::new(&mut settings.tile_size).range(1..=64),
                                    );
                                });
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.tile_name)
                                            .desired_width(110.0)
                                            .hint_text("Nombre"),
                                    );
                                    if ui.small_button("Crear").clicked() {
                                        if let Some(selection) = self.selection {
                                            self.project.begin_edit(&mut self.history);
                                            if self.project.add_tile_from_region(
                                                selection,
                                                self.tile_name.clone(),
                                            ) {
                                                self.active_tile = self.project.tiles.len() - 1;
                                                self.mark_changed();
                                                self.status =
                                                    format!("Tile creado: {}", self.tile_name);
                                            }
                                        } else {
                                            self.status =
                                                "Selecciona una región antes de crear un tile"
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
                                        self.left_tool = Tool::Tile;
                                    }
                                }
                            });

                        egui::CollapsingHeader::new("Paleta")
                            .default_open(false)
                            .show(ui, |ui| {
                                pixelpro_ui::color_palette(ui, &mut self.color);
                            });
                    });
            });

        egui::TopBottomPanel::bottom("timeline")
            .resizable(true)
            .default_height(205.0)
            .min_height(150.0)
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(39, 40, 47))
                    .inner_margin(egui::Margin::symmetric(10, 7)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    pixelpro_ui::panel_heading(ui, "Animación");
                    if ui.small_button("+ Fotograma").clicked() {
                        self.project.add_frame(&mut self.history);
                        self.mark_changed();
                    }
                    if ui
                        .small_button("-")
                        .on_hover_text("Eliminar fotograma")
                        .clicked()
                        && self.project.remove_current_frame(&mut self.history)
                    {
                        self.mark_changed();
                    }
                    if pixelpro_ui::icon_button(
                        ui,
                        self.playing,
                        if self.playing {
                            pixelpro_ui::UiIcon::Pause
                        } else {
                            pixelpro_ui::UiIcon::Play
                        },
                        if self.playing { "Pausar" } else { "Reproducir" },
                        Vec2::new(30.0, 24.0),
                    ) {
                        self.playing = !self.playing;
                        self.last_tick = Instant::now();
                        if self.playing {
                            self.play_audio_cues();
                        } else {
                            self.stop_audio();
                        }
                    }
                    ui.separator();
                    ui.label("FPS");
                    let mut fps = self.project.fps;
                    if ui
                        .add(egui::DragValue::new(&mut fps).range(1..=60))
                        .changed()
                    {
                        self.project.begin_edit(&mut self.history);
                        self.project.fps = fps.max(1);
                        self.project.frames[self.project.current_frame].duration_ms =
                            1000 / self.project.fps;
                        self.dirty = true;
                    }
                    ui.separator();
                    ui.label("Duración");
                    let mut duration_ms =
                        self.project.frames[self.project.current_frame].duration_ms;
                    if ui
                        .add(
                            egui::DragValue::new(&mut duration_ms)
                                .range(10..=10000)
                                .suffix(" ms"),
                        )
                        .changed()
                    {
                        self.project.begin_edit(&mut self.history);
                        self.project.frames[self.project.current_frame].duration_ms = duration_ms;
                        self.dirty = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "{} fotogramas",
                                self.project.frames.len()
                            ))
                            .weak(),
                        );
                    });
                });
                ui.separator();
                egui::ScrollArea::both()
                    .auto_shrink([false, false])
                    .max_height(105.0)
                    .show(ui, |ui| {
                        egui::Grid::new("timeline-cels")
                            .spacing(Vec2::new(3.0, 3.0))
                            .show(ui, |ui| {
                                ui.add_sized(
                                    Vec2::new(128.0, 24.0),
                                    egui::Label::new(
                                        egui::RichText::new("CAPAS / FOTOGRAMAS")
                                            .small()
                                            .strong()
                                            .weak(),
                                    ),
                                );
                                for frame_index in 0..self.project.frames.len() {
                                    if ui
                                        .add_sized(
                                            Vec2::new(54.0, 24.0),
                                            egui::Button::new(format!("{:02}", frame_index + 1))
                                                .selected(
                                                    self.project.current_frame == frame_index,
                                                ),
                                        )
                                        .clicked()
                                    {
                                        self.project.current_frame = frame_index;
                                        self.canvas_texture = None;
                                        self.onion_texture = None;
                                    }
                                }
                                ui.end_row();
                                for layer_index in (0..self.project.layers.len()).rev() {
                                    if pixelpro_ui::layer_button(
                                        ui,
                                        self.project.current_layer == layer_index,
                                        &self.project.layers[layer_index].name,
                                        Vec2::new(128.0, 25.0),
                                    ) {
                                        self.project.current_layer = layer_index;
                                    }
                                    for frame_index in 0..self.project.frames.len() {
                                        let has_pixels = self.project.frames[frame_index]
                                            .cels
                                            .get(layer_index)
                                            .is_some_and(|cel| {
                                                cel.pixels.iter().any(|pixel| pixel.0[3] > 0)
                                            });
                                        let active = self.project.current_frame == frame_index
                                            && self.project.current_layer == layer_index;
                                        if ui
                                            .add_sized(
                                                Vec2::new(54.0, 25.0),
                                                egui::Button::new(if has_pixels {
                                                    "X"
                                                } else {
                                                    "-"
                                                })
                                                .selected(active),
                                            )
                                            .on_hover_text(format!(
                                                "Capa {} · Fotograma {}",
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
                    });
                egui::CollapsingHeader::new("Audio")
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Pistas WAV");
                            ui.label(egui::RichText::new(&self.audio_path).weak());
                            if ui.small_button("+ Añadir").clicked() {
                                self.add_audio_cue(ctx);
                            }
                            let cues = self.project.audio_cues.clone();
                            for (index, cue) in cues.iter().enumerate() {
                                let mut enabled = cue.enabled;
                                let mut start_frame = cue.start_frame;
                                let mut remove = false;
                                ui.group(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.checkbox(&mut enabled, "");
                                        ui.label(&cue.name);
                                        ui.add(
                                            egui::DragValue::new(&mut start_frame)
                                                .range(0..=self.project.frames.len() - 1)
                                                .prefix("F"),
                                        );
                                        remove = ui.small_button("Quitar").clicked();
                                    });
                                });
                                if enabled != cue.enabled || start_frame != cue.start_frame {
                                    self.project.begin_edit(&mut self.history);
                                    self.project.audio_cues[index].enabled = enabled;
                                    self.project.audio_cues[index].start_frame = start_frame;
                                    self.mark_changed();
                                }
                                if remove {
                                    self.project.begin_edit(&mut self.history);
                                    self.project.audio_cues.remove(index);
                                    self.mark_changed();
                                    break;
                                }
                            }
                        });
                    });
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
                                "{} × {} px   ·   Capa {}   ·   Fotograma {}/{}",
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
            .show(ctx, |ui| self.canvas_ui(ui, ctx));

        self.settings_window(ctx);
        self.canvas_dialogs(ctx);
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
            return Err("Windows no pudo abrir el archivo WAV.".to_owned());
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        Err("La reproducción WAV está disponible en Windows.".to_owned())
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
            return Err("Windows no pudo reproducir el WAV incrustado.".to_owned());
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = data;
        Err("La reproducción WAV está disponible en Windows.".to_owned())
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

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PixelPro · Editor de pixel art")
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
            .expect("No hay una ventana del navegador")
            .document()
            .expect("No hay un documento HTML");
        let canvas = document
            .get_element_by_id("the_canvas_id")
            .expect("Falta el elemento canvas con id the_canvas_id")
            .dyn_into::<web_sys::HtmlCanvasElement>()
            .expect("the_canvas_id no es un canvas");
        eframe::WebRunner::new()
            .start(
                canvas,
                eframe::WebOptions::default(),
                Box::new(|_creation_context| Ok(Box::<PixelEditorApp>::default())),
            )
            .await
            .expect("No se pudo iniciar PixelPro en el navegador");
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
                .unwrap_or_else(|| "No se pudo crear el archivo.".to_owned())
        },
    )?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(|error| {
        error
            .as_string()
            .unwrap_or_else(|| "No se pudo crear la descarga.".to_owned())
    })?;
    let document = web_sys::window()
        .and_then(|window| window.document())
        .ok_or_else(|| "No hay un documento HTML.".to_owned())?;
    let anchor = document
        .create_element("a")
        .map_err(|error| {
            error
                .as_string()
                .unwrap_or_else(|| "No se pudo crear la descarga.".to_owned())
        })?
        .dyn_into::<web_sys::HtmlAnchorElement>()
        .map_err(|_| "No se pudo preparar la descarga.".to_owned())?;
    anchor.set_href(&url);
    anchor.set_download(filename);
    let root = document
        .document_element()
        .ok_or_else(|| "No se encontró el elemento HTML raíz.".to_owned())?;
    root.append_child(&anchor).map_err(|error| {
        error
            .as_string()
            .unwrap_or_else(|| "No se pudo iniciar la descarga.".to_owned())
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
