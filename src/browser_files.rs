use super::*;

#[derive(Clone, Copy)]
pub(super) enum BrowserFileAction {
    OpenProject,
    ImportPng,
    ImportAseprite,
}

pub(super) struct BrowserFile {
    pub(super) action: BrowserFileAction,
    pub(super) name: String,
    pub(super) bytes: Result<Vec<u8>, String>,
}

impl PixelEditorApp {
    pub(super) fn pick_browser_file(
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

    pub(super) fn export_browser_file(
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

    pub(super) fn process_browser_files(&mut self) {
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
}
