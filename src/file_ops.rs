use super::*;

impl PixelEditorApp {
    pub(super) fn save_project(&mut self, ctx: &egui::Context) {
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

    pub(super) fn save_project_as(&mut self, ctx: &egui::Context) {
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

    pub(super) fn open_project_dialog(&mut self, _ctx: &egui::Context) {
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

    pub(super) fn export_project_dialog(&mut self) {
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

    pub(super) fn import_png_dialog(&mut self, _ctx: &egui::Context) {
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

    pub(super) fn import_aseprite_dialog(&mut self, _ctx: &egui::Context) {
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

    pub(super) fn export_png_dialog(&mut self) {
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

    pub(super) fn export_gif_dialog(&mut self) {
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

    pub(super) fn export_spritesheet_dialog(&mut self) {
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

    pub(super) fn add_audio_cue(&mut self, _ctx: &egui::Context) {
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

    pub(super) fn play_audio_cues(&mut self) {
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

    pub(super) fn stop_audio(&mut self) {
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
}
