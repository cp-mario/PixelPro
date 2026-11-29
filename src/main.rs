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

const MAX_CANVAS_ZOOM: f32 = 256.0;
const MIN_CANVAS_ZOOM: f32 = 0.1;
const CANVAS_FIT_MARGIN: f32 = 32.0;
const MIN_CANVAS_FIT_MARGIN: f32 = 4.0;
const MIN_CHECKER_SCREEN_SIZE: f32 = 1.25;
const BRUSH_SCROLL_STEP: f32 = 40.0;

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

#[cfg(target_arch = "wasm32")]
#[derive(Clone, Copy)]
enum BrowserFileAction {
    OpenProject,
    ImportPng,
    ImportAseprite,
}

#[cfg(target_arch = "wasm32")]
struct BrowserFile {
    action: BrowserFileAction,
    name: String,
    bytes: Result<Vec<u8>, String>,
}

struct PixelEditorApp {
    project: PixelProject,
    history: History,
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
    fit_canvas_requested: bool,
    canvas_width: usize,
    canvas_height: usize,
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

        Self {
            project: PixelProject::new(64, 64).expect("dimensiones predeterminadas válidas"),
            history: History::default(),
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
            fit_canvas_requested: true,
            canvas_width: 64,
            canvas_height: 64,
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
    fn settings_snapshot(&self) -> EditorSettings {
        self.settings
            .lock()
            .expect("estado de ajustes bloqueado")
            .clone()
    }

    #[cfg(target_arch = "wasm32")]
    fn pick_browser_file(
        &mut self,
        ctx: &egui::Context,
        extensions: &'static [&'static str],
        action: BrowserFileAction,
    ) {
        use eframe::wasm_bindgen::JsCast as _;

        let Some(document) = web_sys::window().and_then(|window| window.document()) else {
            self.status = "No se pudo abrir el selector de archivos del navegador.".to_owned();
            return;
        };
        let Some(input) = document
            .create_element("input")
            .ok()
            .and_then(|element| element.dyn_into::<web_sys::HtmlInputElement>().ok())
        else {
            self.status = "No se pudo preparar el selector de archivos.".to_owned();
            return;
        };

        input.set_type("file");
        input.set_accept(
            &extensions
                .iter()
                .map(|extension| format!(".{extension}"))
                .collect::<Vec<_>>()
                .join(","),
        );
        let _ = input.set_attribute("id", "pixelpro-file-picker");
        let _ = input.set_attribute(
            "style",
            "position:fixed;left:-10000px;top:0;width:1px;height:1px;opacity:0",
        );
        if let Some(previous_input) = document.get_element_by_id("pixelpro-file-picker") {
            let _ = previous_input.remove();
        }
        let Some(root) = document.document_element() else {
            self.status = "No se encontró el documento del navegador.".to_owned();
            return;
        };
        if root.append_child(&input).is_err() {
            self.status = "No se pudo preparar el selector de archivos.".to_owned();
            return;
        }

        let sender = self.browser_file_sender.clone();
        let repaint_ctx = ctx.clone();
        let selected_input = input.clone();
        let callback =
            eframe::wasm_bindgen::closure::Closure::once_into_js(move |_event: web_sys::Event| {
                if let Some(file) = selected_input.files().and_then(|files| files.get(0)) {
                    let name = file.name();
                    let array_buffer = file.array_buffer();
                    let sender = sender.clone();
                    let repaint_ctx = repaint_ctx.clone();
                    wasm_bindgen_futures::spawn_local(async move {
                        let bytes = match wasm_bindgen_futures::JsFuture::from(array_buffer).await {
                            Ok(buffer) => Ok(js_sys::Uint8Array::new(&buffer).to_vec()),
                            Err(error) => Err(error.as_string().unwrap_or_else(|| {
                                "El navegador no pudo leer el archivo seleccionado.".to_owned()
                            })),
                        };
                        if sender
                            .send(BrowserFile {
                                action,
                                name,
                                bytes,
                            })
                            .is_ok()
                        {
                            repaint_ctx.request_repaint();
                        }
                    });
                }
                let _ = selected_input.remove();
            });
        let callback = callback.unchecked_ref();
        input.set_onchange(Some(callback));
        let _ = input.add_event_listener_with_callback("cancel", callback);
        input.click();
    }

    #[cfg(target_arch = "wasm32")]
    fn export_browser_file(
        &mut self,
        default_name: &str,
        mime_type: &str,
        bytes: Result<Vec<u8>, String>,
    ) {
        let bytes = match bytes {
            Ok(bytes) => bytes,
            Err(error) => {
                self.status = format!("Error al exportar: {error}");
                return;
            }
        };
        match download_browser_file(default_name, mime_type, &bytes) {
            Ok(()) => self.status = format!("Descarga iniciada: {default_name}"),
            Err(error) => self.status = format!("Error al descargar: {error}"),
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn process_browser_files(&mut self) {
        let files: Vec<_> = self.browser_file_receiver.try_iter().collect();
        for file in files {
            let bytes = match file.bytes {
                Ok(bytes) => bytes,
                Err(error) => {
                    self.status = format!("No se pudo leer {}: {error}", file.name);
                    continue;
                }
            };
            match file.action {
                BrowserFileAction::OpenProject => {
                    match pixelpro_formats::load_project_from_bytes(&bytes) {
                        Ok(project) => {
                            self.canvas_width = project.width;
                            self.canvas_height = project.height;
                            self.project = project;
                            self.project_path = file.name.clone();
                            self.history = History::default();
                            self.dirty = false;
                            self.canvas_texture = None;
                            self.onion_texture = None;
                            self.selection = None;
                            self.clipboard = None;
                            self.active_tile = 0;
                            self.status = format!("Proyecto abierto: {}", file.name);
                        }
                        Err(error) => self.status = format!("Error al abrir: {error}"),
                    }
                }
                BrowserFileAction::ImportPng => {
                    match pixelpro_formats::import_png_from_bytes(&bytes) {
                        Ok(image) => {
                            self.project.begin_edit(&mut self.history);
                            self.project.paste_pixels(0, 0, &image);
                            self.mark_changed();
                            self.import_path = file.name.clone();
                            self.status =
                                format!("Imagen importada en la capa activa: {}", file.name);
                        }
                        Err(error) => self.status = format!("Error al importar: {error}"),
                    }
                }
                BrowserFileAction::ImportAseprite => {
                    let name = file
                        .name
                        .rsplit_once('.')
                        .map(|(stem, _)| stem)
                        .unwrap_or(&file.name);
                    match pixelpro_formats::import_aseprite_from_bytes(&bytes, name) {
                        Ok(project) => {
                            self.canvas_width = project.width;
                            self.canvas_height = project.height;
                            self.project = project;
                            self.aseprite_path = file.name.clone();
                            self.history = History::default();
                            self.dirty = false;
                            self.canvas_texture = None;
                            self.onion_texture = None;
                            self.selection = None;
                            self.clipboard = None;
                            self.active_tile = 0;
                            self.status = format!("Aseprite importado: {}", file.name);
                        }
                        Err(error) => self.status = format!("Error al importar Aseprite: {error}"),
                    }
                }
            }
        }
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

    fn save_project(&mut self, ctx: &egui::Context) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if self.project_path.is_empty() {
                self.save_project_as(ctx);
                return;
            }
            match pixelpro_formats::save_project(&self.project, Path::new(&self.project_path)) {
                Ok(()) => {
                    self.dirty = false;
                    self.status = format!("Proyecto guardado: {}", self.project_path);
                }
                Err(error) => self.status = format!("Error al guardar: {error}"),
            }
        }

        #[cfg(target_arch = "wasm32")]
        {
            if self.project_path.is_empty() {
                self.save_project_as(ctx);
                return;
            }
            let filename = self.project_path.clone();
            match pixelpro_formats::save_project_to_bytes(&self.project).and_then(|bytes| {
                download_browser_file(&filename, "application/octet-stream", &bytes)
            }) {
                Ok(()) => {
                    self.dirty = false;
                    self.status = format!("Proyecto descargado: {filename}");
                }
                Err(error) => self.status = format!("Error al descargar: {error}"),
            }
        }
    }

    fn save_project_as(&mut self, ctx: &egui::Context) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Proyecto PixelPro", &["ppr"])
                .set_file_name("pixelpro.ppr")
                .save_file()
            {
                self.project_path = path.to_string_lossy().into_owned();
                self.save_project(ctx);
            }
        }

        #[cfg(target_arch = "wasm32")]
        {
            if self.project_path.is_empty() {
                self.project_path = "pixelpro.ppr".to_owned();
            }
            self.save_project(ctx);
        }
    }

    fn open_project_dialog(&mut self, _ctx: &egui::Context) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Proyecto PixelPro", &["ppr"])
                .pick_file()
            {
                self.project_path = path.to_string_lossy().into_owned();
                self.load_project();
            }
        }

        #[cfg(target_arch = "wasm32")]
        self.pick_browser_file(_ctx, &["ppr"], BrowserFileAction::OpenProject);
    }

    fn export_project_dialog(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Proyecto PixelPro", &["ppr"])
                .set_file_name("pixelpro.ppr")
                .save_file()
            {
                match pixelpro_formats::save_project(&self.project, &path) {
                    Ok(()) => {
                        self.status = format!("Proyecto completo exportado: {}", path.display())
                    }
                    Err(error) => self.status = format!("Error al exportar proyecto: {error}"),
                }
            }
        }

        #[cfg(target_arch = "wasm32")]
        self.export_browser_file(
            "pixelpro.ppr",
            "application/octet-stream",
            pixelpro_formats::save_project_to_bytes(&self.project),
        );
    }

    fn import_png_dialog(&mut self, _ctx: &egui::Context) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Imagen PNG", &["png"])
                .pick_file()
            {
                self.import_path = path.to_string_lossy().into_owned();
                self.import_png();
            }
        }

        #[cfg(target_arch = "wasm32")]
        self.pick_browser_file(_ctx, &["png"], BrowserFileAction::ImportPng);
    }

    fn import_aseprite_dialog(&mut self, _ctx: &egui::Context) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Aseprite", &["ase", "aseprite"])
                .pick_file()
            {
                self.aseprite_path = path.to_string_lossy().into_owned();
                self.import_aseprite();
            }
        }

        #[cfg(target_arch = "wasm32")]
        self.pick_browser_file(
            _ctx,
            &["ase", "aseprite"],
            BrowserFileAction::ImportAseprite,
        );
    }

    fn export_png_dialog(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Imagen PNG", &["png"])
                .set_file_name("pixelpro.png")
                .save_file()
            {
                self.export_path = path.to_string_lossy().into_owned();
                self.export_png();
            }
        }

        #[cfg(target_arch = "wasm32")]
        {
            let result =
                pixelpro_formats::export_png_to_bytes(&self.project, self.project.current_frame);
            self.export_browser_file("pixelpro.png", "image/png", result);
        }
    }

    fn export_gif_dialog(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Animación GIF", &["gif"])
                .set_file_name("animacion.gif")
                .save_file()
            {
                self.gif_path = path.to_string_lossy().into_owned();
                self.export_gif();
            }
        }

        #[cfg(target_arch = "wasm32")]
        self.export_browser_file(
            "animacion.gif",
            "image/gif",
            pixelpro_formats::export_gif_to_bytes(&self.project),
        );
    }

    fn export_spritesheet_dialog(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Imagen PNG", &["png"])
                .set_file_name("spritesheet.png")
                .save_file()
            {
                self.spritesheet_path = path.to_string_lossy().into_owned();
                self.export_spritesheet();
            }
        }

        #[cfg(target_arch = "wasm32")]
        self.export_browser_file(
            "spritesheet.png",
            "image/png",
            pixelpro_formats::export_spritesheet_to_bytes(&self.project, 4),
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn load_project(&mut self) {
        match pixelpro_formats::load_project(Path::new(&self.project_path)) {
            Ok(project) => {
                self.canvas_width = project.width;
                self.canvas_height = project.height;
                self.project = project;
                self.history = History::default();
                self.dirty = false;
                self.canvas_texture = None;
                self.onion_texture = None;
                self.selection = None;
                self.clipboard = None;
                self.active_tile = 0;
                self.status = format!("Proyecto abierto: {}", self.project_path);
            }
            Err(error) => self.status = format!("Error al abrir: {error}"),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn export_png(&mut self) {
        match pixelpro_formats::export_png(
            &self.project,
            self.project.current_frame,
            Path::new(&self.export_path),
        ) {
            Ok(()) => self.status = format!("PNG exportado: {}", self.export_path),
            Err(error) => self.status = format!("Error al exportar: {error}"),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn import_png(&mut self) {
        match pixelpro_formats::import_png(Path::new(&self.import_path)) {
            Ok(image) => {
                self.project.begin_edit(&mut self.history);
                self.project.paste_pixels(0, 0, &image);
                self.mark_changed();
                self.status = format!("Imagen importada en la capa activa: {}", self.import_path);
            }
            Err(error) => self.status = format!("Error al importar: {error}"),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn import_aseprite(&mut self) {
        match pixelpro_formats::import_aseprite(Path::new(&self.aseprite_path)) {
            Ok(project) => {
                self.canvas_width = project.width;
                self.canvas_height = project.height;
                self.project = project;
                self.history = History::default();
                self.dirty = false;
                self.canvas_texture = None;
                self.onion_texture = None;
                self.selection = None;
                self.clipboard = None;
                self.active_tile = 0;
                self.status = format!("Aseprite importado: {}", self.aseprite_path);
            }
            Err(error) => self.status = format!("Error al importar Aseprite: {error}"),
        }
    }

    fn add_audio_cue(&mut self, _ctx: &egui::Context) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Audio WAV", &["wav"])
                .pick_file()
            {
                self.audio_path = path.to_string_lossy().into_owned();
                self.add_selected_audio_cue();
            }
        }

        #[cfg(target_arch = "wasm32")]
        {
            self.status = "Las pistas WAV no están disponibles en la versión web.".to_owned();
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn add_selected_audio_cue(&mut self) {
        let path = Path::new(&self.audio_path);
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("audio.wav")
            .to_owned();
        let audio_data = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.status = format!("No se pudo leer el audio: {error}");
                return;
            }
        };
        self.project.begin_edit(&mut self.history);
        if self.project.add_audio_cue(AudioCue {
            name: name.clone(),
            path: self.audio_path.clone(),
            audio_data,
            start_frame: self.project.current_frame,
            enabled: true,
        }) {
            self.mark_changed();
            self.status = format!("Pista de audio añadida: {name}");
        } else {
            self.status = "No se pudo añadir la pista de audio".to_owned();
        }
    }

    fn play_audio_cues(&mut self) {
        let cues: Vec<(String, String, Vec<u8>)> = self
            .project
            .audio_cues
            .iter()
            .filter(|cue| cue.enabled && cue.start_frame == self.project.current_frame)
            .map(|cue| (cue.name.clone(), cue.path.clone(), cue.audio_data.clone()))
            .collect();
        for (name, path, audio_data) in cues {
            self.stop_audio();
            let result = if audio_data.is_empty() {
                play_wave(&path)
            } else {
                self.audio_playback_buffer = Some(audio_data);
                play_wave_data(self.audio_playback_buffer.as_deref().unwrap())
            };
            if let Err(error) = result {
                self.status = format!("No se pudo reproducir {name}: {error}");
            }
        }
    }

    fn stop_audio(&mut self) {
        stop_wave();
        self.audio_playback_buffer = None;
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn export_spritesheet(&mut self) {
        match pixelpro_formats::export_spritesheet(
            &self.project,
            Path::new(&self.spritesheet_path),
            4,
        ) {
            Ok(()) => self.status = format!("Spritesheet exportado: {}", self.spritesheet_path),
            Err(error) => self.status = format!("Error al exportar spritesheet: {error}"),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn export_gif(&mut self) {
        match pixelpro_formats::export_gif(&self.project, Path::new(&self.gif_path)) {
            Ok(()) => self.status = format!("GIF exportado: {}", self.gif_path),
            Err(error) => self.status = format!("Error al exportar GIF: {error}"),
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

    fn update_onion_texture(&mut self, ctx: &egui::Context) {
        let settings = self.settings_snapshot();
        if !settings.onion_skin || self.project.frames.len() < 2 || self.onion_texture.is_some() {
            return;
        }
        let previous = if self.project.current_frame == 0 {
            self.project.frames.len() - 1
        } else {
            self.project.current_frame - 1
        };
        let pixels = self
            .project
            .composite(previous)
            .into_iter()
            .map(|mut pixel| {
                if pixel.0[3] > 0 {
                    pixel.0[0] = settings.onion_color.r();
                    pixel.0[1] = settings.onion_color.g();
                    pixel.0[2] = settings.onion_color.b();
                    pixel.0[3] = settings.onion_opacity;
                }
                Color32::from_rgba_unmultiplied(pixel.0[0], pixel.0[1], pixel.0[2], pixel.0[3])
            })
            .collect();
        let image = egui::ColorImage {
            size: [self.project.width, self.project.height],
            pixels,
        };
        self.onion_texture =
            Some(ctx.load_texture("pixel-art-onion", image, TextureOptions::NEAREST));
    }

    fn checkerboard_texture(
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

    fn canvas_texture(&mut self, ctx: &egui::Context) -> &TextureHandle {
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
            ui.checkbox(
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
            ui.checkbox(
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
            ui.checkbox(&mut settings.show_tile_grid, "Mostrar guías de tile");
            ui.add_enabled_ui(settings.show_tile_grid, |ui| {
                ui.add(egui::Slider::new(&mut settings.tile_size, 1..=64).text("Tamaño de tile"));
            });

            ui.separator();
            ui.heading("Animación");
            if ui
                .checkbox(&mut settings.onion_skin, "Activar onion skin")
                .changed()
            {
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
                    .suffix("×"),
            );

            ui.separator();
            ui.heading("Interfaz");
            let scale_response = ui.add(
                egui::Slider::new(&mut settings.ui_scale, 0.75..=1.5).text("Escala de interfaz"),
            );
            if scale_response.drag_stopped() {
                settings.applied_ui_scale = settings.ui_scale;
            }
            ui.checkbox(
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

    fn settings_window(&mut self, ctx: &egui::Context) {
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
                self.color = Color32::from_rgba_unmultiplied(
                    self.project.pixel(position.0, position.1).0[0],
                    self.project.pixel(position.0, position.1).0[1],
                    self.project.pixel(position.0, position.1).0[2],
                    self.project.pixel(position.0, position.1).0[3],
                );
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

    fn canvas_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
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
            middle_down,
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
                input.pointer.button_down(egui::PointerButton::Middle),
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
                ui.horizontal(|ui| {
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        let title = ui.add(
                            egui::Label::new(
                                egui::RichText::new("PIXELPRO")
                                    .strong()
                                    .color(Color32::from_rgb(139, 162, 232)),
                            )
                            .sense(Sense::drag()),
                        );
                        if title.drag_started() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                        }
                    }
                    #[cfg(target_arch = "wasm32")]
                    ui.label(
                        egui::RichText::new("PIXELPRO")
                            .strong()
                            .color(Color32::from_rgb(139, 162, 232)),
                    );
                    ui.separator();
                    ui.menu_button("Archivo", |ui| {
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
                    });
                });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("PROYECTO").small().strong().weak());
                    if ui.small_button("Abrir").clicked() {
                        self.open_project_dialog(ctx);
                    }
                    if ui.small_button("Guardar").clicked() {
                        self.save_project(ctx);
                    }
                    ui.separator();
                    ui.label(egui::RichText::new("LIENZO").small().strong().weak());
                    ui.add(
                        egui::DragValue::new(&mut self.canvas_width)
                            .range(1..=pixelpro_core::MAX_DIMENSION)
                            .prefix("W "),
                    );
                    ui.label("×");
                    ui.add(
                        egui::DragValue::new(&mut self.canvas_height)
                            .range(1..=pixelpro_core::MAX_DIMENSION)
                            .prefix("H "),
                    );
                    if ui.small_button("Nuevo lienzo").clicked() {
                        match PixelProject::new(self.canvas_width, self.canvas_height) {
                            Ok(project) => {
                                self.project = project;
                                self.history = History::default();
                                self.canvas_texture = None;
                                self.onion_texture = None;
                                self.selection = None;
                                self.active_tile = 0;
                                self.dirty = false;
                                self.fit_canvas_requested = true;
                                self.status = format!(
                                    "Nuevo lienzo de {} × {} px",
                                    self.canvas_width, self.canvas_height
                                );
                            }
                            Err(error) => self.status = error,
                        }
                    }
                    ui.separator();
                    ui.label(egui::RichText::new("PINCEL").small().strong().weak());
                    ui.horizontal(|ui| {
                        ui.add(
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
                        egui::ComboBox::from_id_salt("brush-shape-selector")
                            .selected_text(match self.brush_shape {
                                BrushShape::Square => "Cuadrado",
                                BrushShape::Circle => "Círculo",
                            })
                            .width(96.0)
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
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if pixelpro_ui::icon_button(
                            ui,
                            false,
                            pixelpro_ui::UiIcon::Redo,
                            "Rehacer · Ctrl+Y / Ctrl+Shift+Z",
                            Vec2::splat(28.0),
                        ) && self.project.redo(&mut self.history)
                        {
                            self.mark_changed();
                        }
                        if pixelpro_ui::icon_button(
                            ui,
                            false,
                            pixelpro_ui::UiIcon::Undo,
                            "Deshacer · Ctrl+Z",
                            Vec2::splat(28.0),
                        ) && self.project.undo(&mut self.history)
                        {
                            self.mark_changed();
                        }
                    });
                });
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
        Box::new(|_creation_context| Ok(Box::<PixelEditorApp>::default())),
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
mod canvas_tests {
    use super::*;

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
                        let (_, response) =
                            ui.allocate_exact_size(ui.available_size(), Sense::hover());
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
}
