use crate::{
    drive::{self, DriveCommand, DriveEvent},
    ocr::recognize_text,
    store::{Image, Note, Store},
    summary::{summarize_ocr_text, OcrSummary},
};
use arboard::Clipboard;
use chrono::{DateTime, Local, SecondsFormat, Utc};
use eframe::egui::{self, Color32, RichText, TextureHandle, TextureOptions, Vec2};
use image::{ImageBuffer, ImageFormat, Rgba};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, VecDeque},
    io::Cursor,
    sync::{
        mpsc::{self, Receiver, Sender},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

const GREEN: Color32 = Color32::from_rgb(124, 201, 156);
const MUTED: Color32 = Color32::from_rgb(164, 174, 167);
const CANVAS: Color32 = Color32::from_rgb(27, 30, 28);
const SIDEBAR: Color32 = Color32::from_rgb(32, 36, 33);
const CARD: Color32 = Color32::from_rgb(39, 44, 41);
const BORDER: Color32 = Color32::from_rgb(58, 65, 60);
const ERROR: Color32 = Color32::from_rgb(255, 142, 135);
const SAVE_RETRY: Duration = Duration::from_secs(5);

pub fn run() {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 780.0])
            .with_min_inner_size([760.0, 560.0]),
        ..Default::default()
    };
    if let Err(error) = eframe::run_native(
        "Notas",
        options,
        Box::new(|cc| Ok(Box::new(NotesApp::new(cc)))),
    ) {
        eprintln!("não foi possível iniciar o aplicativo: {error}");
    }
}

struct NotesApp {
    store: Option<Arc<Store>>,
    storage_ready: bool,
    notes: Vec<Note>,
    active_note: Option<String>,
    search: String,
    focus_search: bool,
    captures_only: bool,
    editor_open: bool,
    drive_settings_open: bool,
    drive_client_id: String,
    drive_client_secret: String,
    drive_status: String,
    drive_connected: bool,
    drive_busy: bool,
    drive_folder_id: Option<String>,
    drive_command_tx: Option<Sender<DriveCommand>>,
    dirty_since: Option<Instant>,
    save_error: Option<String>,
    toast: Option<(String, Instant)>,
    confirm_delete: bool,
    zoomed_image: Option<String>,
    image_cache: HashMap<String, TextureHandle>,
    capture_rx: Receiver<Result<String, String>>,
    drive_event_rx: Receiver<DriveEvent>,
    analysis_tx: Sender<(String, Result<OcrSummary, String>)>,
    analysis_rx: Receiver<(String, Result<OcrSummary, String>)>,
    analysis_queue: VecDeque<(String, String)>,
    analysis_busy: bool,
}

impl NotesApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = CANVAS;
        visuals.window_fill = CARD;
        visuals.extreme_bg_color = SIDEBAR;
        visuals.faint_bg_color = SIDEBAR;
        visuals.widgets.noninteractive.bg_fill = CARD;
        visuals.widgets.inactive.bg_fill = SIDEBAR;
        visuals.widgets.hovered.bg_fill = BORDER;
        visuals.widgets.active.bg_fill = BORDER;
        visuals.selection.bg_fill = GREEN;
        cc.egui_ctx.set_visuals(visuals);

        let (analysis_tx, analysis_rx) = mpsc::channel();
        let (capture_tx, capture_rx) = mpsc::channel();
        let (drive_event_tx, drive_event_rx) = mpsc::channel();
        let mut app = Self {
            store: None,
            storage_ready: false,
            notes: Vec::new(),
            active_note: None,
            search: String::new(),
            focus_search: false,
            captures_only: false,
            editor_open: false,
            drive_settings_open: false,
            drive_client_id: String::new(),
            drive_client_secret: String::new(),
            drive_status: "Desconectado".into(),
            drive_connected: false,
            drive_busy: false,
            drive_folder_id: None,
            drive_command_tx: None,
            dirty_since: None,
            save_error: None,
            toast: None,
            confirm_delete: false,
            zoomed_image: None,
            image_cache: HashMap::new(),
            capture_rx,
            drive_event_rx,
            analysis_tx,
            analysis_rx,
            analysis_queue: VecDeque::new(),
            analysis_busy: false,
        };

        match directories::BaseDirs::new() {
            Some(dirs) => {
                let data_dir = dirs.config_dir().join("Notas");
                match Store::new(data_dir.clone()) {
                    Ok(store) => {
                        if let Err(error) = store.prune_images() {
                            app.save_error = Some(format!(
                                "não foi possível limpar imagens órfãs: {error}"
                            ));
                        }
                        let store = Arc::new(store);
                        match store.load_notes() {
                            Ok(mut notes) => {
                                app.storage_ready = true;
                                notes.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
                                app.active_note = notes.first().map(|note| note.id.clone());
                                app.notes = notes;
                                app.store = Some(store.clone());
                                let clipboard_store = store.clone();
                                thread::spawn(move || {
                                    watch_clipboard(clipboard_store, capture_tx)
                                });
                                match drive::DriveSettings::load(&data_dir) {
                                    Ok(settings) => {
                                        app.drive_client_id = settings.client_id;
                                        app.drive_folder_id = settings.folder_id;
                                    }
                                    Err(error) => app.drive_status = error,
                                }
                                match drive::start_worker(store, data_dir, drive_event_tx) {
                                    Ok(sender) => {
                                        if !app.drive_client_id.is_empty() {
                                            app.drive_status = "Verificando conexão…".into();
                                            let _ = sender.send(DriveCommand::Resume);
                                        }
                                        app.drive_command_tx = Some(sender);
                                    }
                                    Err(error) => app.drive_status = error,
                                }
                            }
                            Err(error) => app.save_error = Some(error),
                        }
                    }
                    Err(error) => {
                        app.save_error = Some(format!("armazenamento indisponível: {error}"))
                    }
                }
            }
            None => app.save_error = Some("pasta de configuração indisponível".into()),
        }
        app.retry_interrupted_analyses();
        app
    }

    fn retry_interrupted_analyses(&mut self) {
        let retries: Vec<(String, String)> = self
            .notes
            .iter_mut()
            .filter_map(|note| {
                let retry = note.summary_status == "Lendo texto do print localmente…"
                    || note
                        .summary_status
                        .starts_with("Falha na leitura local do print:");
                if !retry {
                    return None;
                }
                let file = note.images.first()?.file.clone();
                note.summary_status = "Lendo texto do print localmente…".into();
                Some((note.id.clone(), file))
            })
            .collect();
        if !retries.is_empty() {
            self.dirty_since = Some(Instant::now());
        }
        for (note_id, file) in retries {
            self.queue_analysis(note_id, file);
        }
    }

    fn store(&self) -> Result<&Store, String> {
        self.store
            .as_deref()
            .ok_or_else(|| "armazenamento indisponível".to_owned())
    }

    fn active_index(&self) -> Option<usize> {
        let id = self.active_note.as_ref()?;
        self.notes.iter().position(|note| &note.id == id)
    }

    fn create_note(&mut self) {
        if !self.storage_ready {
            self.toast("Armazenamento indisponível; não é possível criar notas".into());
            return;
        }
        let now = now_iso();
        let note = Note {
            id: Uuid::new_v4().to_string(),
            title: String::new(),
            summary: String::new(),
            summary_status: String::new(),
            body: String::new(),
            images: Vec::new(),
            created_at: now.clone(),
            updated_at: now,
        };
        self.active_note = Some(note.id.clone());
        self.notes.insert(0, note);
        self.editor_open = true;
        self.dirty_since = Some(Instant::now());
        self.toast("Nova nota criada".into());
    }

    fn add_capture_note(&mut self, file: String) {
        if self.notes.iter().any(|note| {
            note.images
                .iter()
                .any(|image| image.file == file)
        }) {
            return;
        }
        let now = Utc::now();
        let date = now.with_timezone(&Local).format("%d/%m %H:%M").to_string();
        let timestamp = now.to_rfc3339_opts(SecondsFormat::Millis, true);
        let id = Uuid::new_v4().to_string();
        self.notes.insert(
            0,
            Note {
                id: id.clone(),
                title: format!("Captura de tela - {date}"),
                summary: String::new(),
                summary_status: "Lendo texto do print localmente…".into(),
                body: String::new(),
                images: vec![Image {
                    id: Uuid::new_v4().to_string(),
                    name: format!("captura-{date}"),
                    file: file.clone(),
                    drive_file_ids: Default::default(),
                }],
                created_at: timestamp.clone(),
                updated_at: timestamp,
            },
        );
        self.active_note = Some(id.clone());
        self.dirty_since = Some(Instant::now());
        self.queue_analysis(id, file.clone());
        self.upload_capture_if_connected(&file);
        self.toast("Print salvo; preparando título e resumo".into());
    }

    fn attach_clipboard_image(&mut self) -> bool {
        let Some(index) = self.active_index() else {
            return false;
        };
        let image = match Clipboard::new().and_then(|mut clipboard| clipboard.get_image()) {
            Ok(image) => image,
            Err(arboard::Error::ContentNotAvailable) => return false,
            Err(error) => {
                self.toast(format!("Não foi possível ler a área de transferência: {error}"));
                return true;
            }
        };
        let png = match encode_clipboard_image(
            image.width,
            image.height,
            image.bytes.into_owned(),
        ) {
            Ok(png) => png,
            Err(error) => {
                self.toast(error);
                return true;
            }
        };
        let file = match self.store().and_then(|store| store.save_image(&png, ".png")) {
            Ok(file) => file,
            Err(error) => {
                self.toast(error);
                return true;
            }
        };
        if self.notes[index]
            .images
            .iter()
            .any(|image| image.file == file)
        {
            return true;
        }
        let note_id = self.notes[index].id.clone();
        let image_count = self.notes[index].images.len() + 1;
        let drive_file_ids = self
            .notes
            .iter()
            .flat_map(|note| &note.images)
            .find(|image| image.file == file)
            .map(|image| image.drive_file_ids.clone())
            .unwrap_or_default();
        self.notes[index].images.push(Image {
            id: Uuid::new_v4().to_string(),
            name: format!("captura-{image_count}"),
            file: file.clone(),
            drive_file_ids,
        });
        if self.notes[index].summary.trim().is_empty() {
            self.notes[index].summary_status = "Lendo texto do print localmente…".into();
        }
        self.mark_note_changed(index);
        self.queue_analysis(note_id, file.clone());
        self.upload_capture_if_connected(&file);
        self.toast("Captura anexada à nota".into());
        true
    }

    fn delete_active_note(&mut self) {
        let Some(index) = self.active_index() else {
            self.confirm_delete = false;
            return;
        };
        self.notes.remove(index);
        self.active_note = self
            .notes
            .iter()
            .max_by(|a, b| a.updated_at.cmp(&b.updated_at))
            .map(|note| note.id.clone());
        self.editor_open = false;
        self.confirm_delete = false;
        self.dirty_since = Some(Instant::now());
        self.toast("Nota excluída".into());
    }

    fn mark_note_changed(&mut self, index: usize) {
        self.notes[index].updated_at = now_iso();
        self.dirty_since = Some(Instant::now());
    }

    fn save_notes(&mut self) {
        if !self.storage_ready {
            return;
        }
        match self.store().and_then(|store| store.save_notes(&self.notes)) {
            Ok(()) => {
                self.dirty_since = None;
                self.save_error = None;
            }
            Err(error) => {
                // Mantém pendente e tenta de novo em alguns segundos.
                self.dirty_since = Some(Instant::now() + SAVE_RETRY);
                self.save_error = Some(error);
            }
        }
    }

    fn upload_capture_if_connected(&mut self, file: &str) {
        if !self.drive_connected {
            return;
        }
        if self.drive_folder_id.as_ref().is_some_and(|folder_id| {
            self.notes
                .iter()
                .flat_map(|note| &note.images)
                .any(|image| {
                    image.file == file && image.drive_file_ids.contains_key(folder_id)
                })
        }) {
            return;
        }
        let Some(sender) = &self.drive_command_tx else {
            self.toast("Sincronização do Google Drive indisponível".into());
            return;
        };
        match sender.send(DriveCommand::UploadFile(file.to_owned())) {
            Ok(()) => {
                self.drive_busy = true;
                self.drive_status = "Enviando captura…".into();
            }
            Err(error) => {
                self.toast(format!("Não foi possível iniciar o upload: {error}"));
            }
        }
    }

    fn send_drive_command(&mut self, command: DriveCommand) {
        let Some(sender) = &self.drive_command_tx else {
            self.toast("Sincronização do Google Drive indisponível".into());
            return;
        };
        if let Err(error) = sender.send(command) {
            self.drive_busy = false;
            self.toast(format!("Não foi possível iniciar a sincronização: {error}"));
        }
    }

    fn queue_analysis(&mut self, note_id: String, file: String) {
        self.analysis_queue.push_back((note_id, file));
        self.start_next_analysis();
    }

    fn start_next_analysis(&mut self) {
        if self.analysis_busy {
            return;
        }
        let Some((note_id, file)) = self.analysis_queue.pop_front() else {
            return;
        };
        let Some(store) = self.store.clone() else {
            self.finish_analysis(note_id, Err("armazenamento indisponível".into()));
            return;
        };
        let sender = self.analysis_tx.clone();
        self.analysis_busy = true;
        thread::spawn(move || {
            let result = store
                .image_path(&file)
                .and_then(|path| recognize_text(&path))
                .map(|text| summarize_ocr_text(&text));
            let _ = sender.send((note_id, result));
        });
    }

    fn finish_analysis(&mut self, note_id: String, result: Result<OcrSummary, String>) {
        self.analysis_busy = false;
        let Some(index) = self.notes.iter().position(|note| note.id == note_id) else {
            self.start_next_analysis();
            return;
        };
        match result {
            Ok(result) => {
                let note = &mut self.notes[index];
                if !result.title.is_empty()
                    && (note.title.trim().is_empty()
                        || note.title.starts_with("Captura de tela -"))
                {
                    note.title = result.title;
                }
                if note.body.trim().is_empty() && result.recognized {
                    note.body = result.details;
                }
                let edited = note.summary_status == "Resumo editado";
                let pending = note.summary_status == "Lendo texto do print localmente…";
                if !edited && (pending || note.summary.trim().is_empty()) {
                    note.summary = result.summary;
                }
                note.summary_status = if edited {
                    "Resumo editado".into()
                } else if pending || note.summary.trim().is_empty() {
                    if result.recognized {
                        "Gerado localmente a partir do texto reconhecido".into()
                    } else {
                        "Imagem salva sem texto legível".into()
                    }
                } else {
                    note.summary_status.clone()
                };
                note.updated_at = now_iso();
                self.dirty_since = Some(Instant::now());
                self.toast(if result.recognized {
                    "Título, resumo e detalhes preenchidos pelo print".into()
                } else {
                    "Print salvo; não havia texto legível para resumir".into()
                });
            }
            Err(error) => {
                let note = &mut self.notes[index];
                let edited = note.summary_status == "Resumo editado";
                if note.summary.trim().is_empty() && !edited {
                    note.summary = "Não foi possível ler o texto do print. A imagem continua salva e o resumo pode ser escrito manualmente.".into();
                }
                if !edited {
                    note.summary_status = format!("Falha na leitura local do print: {error}");
                }
                self.dirty_since = Some(Instant::now());
                self.toast("Print salvo; não foi possível ler o texto".into());
            }
        }
        self.start_next_analysis();
    }

    fn process_messages(&mut self) {
        while let Ok(message) = self.capture_rx.try_recv() {
            match message {
                Ok(file) => self.add_capture_note(file),
                Err(error) => self.toast(error),
            }
        }
        while let Ok((note_id, result)) = self.analysis_rx.try_recv() {
            self.finish_analysis(note_id, result);
        }
        while let Ok(event) = self.drive_event_rx.try_recv() {
            match event {
                DriveEvent::Status(status) => {
                    self.drive_status = status;
                    self.drive_busy = true;
                }
                DriveEvent::Connected { folder_id } => {
                    self.drive_connected = true;
                    self.drive_folder_id = Some(folder_id);
                    self.drive_status = "Conectado ao Google Drive".into();
                    self.drive_client_secret.clear();
                }
                DriveEvent::Disconnected => {
                    self.drive_connected = false;
                    self.drive_busy = false;
                    self.drive_folder_id = None;
                    self.drive_status = "Desconectado".into();
                }
                DriveEvent::Uploaded {
                    local_file,
                    folder_id,
                    drive_file_id,
                } => {
                    let mut changed = false;
                    for image in self
                        .notes
                        .iter_mut()
                        .flat_map(|note| &mut note.images)
                        .filter(|image| image.file == local_file)
                    {
                        image
                            .drive_file_ids
                            .insert(folder_id.clone(), drive_file_id.clone());
                        changed = true;
                    }
                    if changed {
                        self.dirty_since = Some(Instant::now());
                        self.save_notes();
                    }
                }
                DriveEvent::SyncFinished { uploaded } => {
                    self.drive_connected = true;
                    self.drive_busy = false;
                    self.drive_status = if uploaded == 0 {
                        "Tudo sincronizado".into()
                    } else {
                        format!("{uploaded} captura(s) sincronizada(s)")
                    };
                    if uploaded > 0 {
                        self.toast("Capturas enviadas ao Google Drive".into());
                    }
                }
                DriveEvent::Error(error) => {
                    self.drive_busy = false;
                    self.drive_status = "Erro na sincronização".into();
                    self.toast(error);
                }
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let (new_note, search, save, paste_image) = ctx.input(|input| {
            let control = input.modifiers.ctrl || input.modifiers.command;
            (
                control && input.key_pressed(egui::Key::N),
                control && input.key_pressed(egui::Key::K),
                control && input.key_pressed(egui::Key::S),
                control && input.key_pressed(egui::Key::V),
            )
        });
        if new_note {
            self.create_note();
        }
        if search {
            self.focus_search = true;
        }
        if save {
            self.save_notes();
            if self.save_error.is_none() {
                self.toast("Notas salvas".into());
            }
        }
        if paste_image && self.attach_clipboard_image() {
            ctx.input_mut(|input| input.consume_key(egui::Modifiers::CTRL, egui::Key::V));
        }
    }

    fn show_sidebar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("notes-sidebar")
            .exact_width(238.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(SIDEBAR)
                    .inner_margin(egui::Margin::symmetric(16, 20)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("N")
                            .strong()
                            .size(25.0)
                            .color(GREEN),
                    );
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Caderno").strong().size(18.0));
                        ui.label(RichText::new("notas locais").size(10.0).color(MUTED));
                    });
                });
                ui.add_space(26.0);
                if ui
                    .add_enabled(
                        self.storage_ready,
                        egui::Button::new(
                            RichText::new("＋   Nova nota")
                                .color(Color32::from_rgb(20, 33, 25)),
                        )
                            .fill(GREEN)
                            .corner_radius(egui::CornerRadius::same(12))
                            .min_size(Vec2::new(ui.available_width(), 44.0)),
                    )
                    .clicked()
                {
                    self.create_note();
                }
                ui.add_space(26.0);
                ui.label(RichText::new("BIBLIOTECA").strong().size(10.0).color(MUTED));
                ui.add_space(8.0);
                if ui
                    .selectable_label(!self.captures_only, "▤   Todas as notas")
                    .clicked()
                {
                    self.captures_only = false;
                }
                if ui
                    .selectable_label(self.captures_only, "▧   Capturas")
                    .clicked()
                {
                    self.captures_only = true;
                }
                ui.add_space(18.0);
                ui.separator();
                ui.label(RichText::new("SINCRONIZAÇÃO").strong().size(10.0).color(MUTED));
                if ui
                    .button(if self.drive_connected {
                        "Google Drive · conectado"
                    } else {
                        "Conectar Google Drive"
                    })
                    .clicked()
                {
                    self.drive_settings_open = true;
                }
                ui.label(
                    RichText::new(&self.drive_status)
                        .size(10.0)
                        .color(if self.drive_status.starts_with("Erro") {
                            ERROR
                        } else {
                            MUTED
                        }),
                );
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    let save_status = if self.save_error.is_some() {
                        "Erro ao salvar"
                    } else if self.dirty_since.is_some() {
                        "Salvando alterações…"
                    } else {
                        "Salvo neste dispositivo"
                    };
                    let color = if self.save_error.is_some() {
                        ERROR
                    } else {
                        MUTED
                    };
                    ui.label(RichText::new(save_status).size(10.0).color(color));
                    ui.add_space(4.0);
                    ui.label(RichText::new("Suas ideias, em um só lugar.").size(10.0).color(MUTED));
                });
            });
    }

    fn show_main_panel(&mut self, ctx: &egui::Context) {
        let mut selected = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(CANVAS).inner_margin(egui::Margin::symmetric(28, 22)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("⌕").size(22.0).color(MUTED));
                    let search = ui.add_sized(
                        [ui.available_width().min(520.0), 42.0],
                        egui::TextEdit::singleline(&mut self.search)
                            .hint_text("Buscar notas")
                            .margin(egui::Margin::symmetric(14, 8)),
                    );
                    if self.focus_search {
                        search.request_focus();
                        self.focus_search = false;
                    }
                });
                ui.add_space(22.0);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.heading(if self.captures_only { "Capturas" } else { "Todas as notas" });
                        ui.label(RichText::new("Suas ideias organizadas em cartões.").color(MUTED));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled(
                                self.storage_ready,
                                egui::Button::new("＋ Nova nota")
                                    .fill(GREEN)
                                    .corner_radius(egui::CornerRadius::same(10)),
                            )
                            .clicked()
                        {
                            self.create_note();
                        }
                    });
                });
                ui.add_space(18.0);
                if let Some(error) = &self.save_error {
                    ui.colored_label(ERROR, error);
                }

                let query = fold_for_search(&self.search);
                let mut visible: Vec<Note> = self
                    .notes
                    .iter()
                    .filter(|note| {
                        (!self.captures_only || !note.images.is_empty())
                            && fold_for_search(&format!(
                                "{} {} {}",
                                note.title, note.summary, note.body
                            ))
                            .contains(&query)
                    })
                    .cloned()
                    .collect();
                visible.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
                let has_notes = !self.notes.is_empty();
                ui.label(
                    RichText::new(format!("{} notas", visible.len()))
                        .size(11.0)
                        .color(MUTED),
                );
                ui.add_space(10.0);
                egui::ScrollArea::vertical()
                    .id_salt("notes-card-grid")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if visible.is_empty() {
                            ui.vertical_centered(|ui| {
                                ui.add_space(100.0);
                                if has_notes {
                                    ui.heading("Nenhuma nota encontrada");
                                    ui.label("Tente outra busca ou escolha outra seção.");
                                } else {
                                    ui.heading("Seu caderno está pronto");
                                    ui.label(
                                        "Crie uma nota ou copie uma captura de tela para começar.",
                                    );
                                }
                            });
                            return;
                        }
                        let column_count = if ui.available_width() > 760.0 { 3 } else { 2 };
                        ui.columns(column_count, |columns| {
                            for (index, note) in visible.iter().enumerate() {
                                let column = &mut columns[index % column_count];
                                let card = egui::Frame::new()
                                    .fill(CARD)
                                    .stroke(egui::Stroke::new(1.0, BORDER))
                                    .corner_radius(egui::CornerRadius::same(14))
                                    .inner_margin(egui::Margin::same(15))
                                    .show(column, |ui| {
                                        ui.set_min_width((ui.available_width() - 2.0).max(120.0));
                                        ui.label(
                                            RichText::new(display_title(note))
                                                .strong()
                                                .size(15.0),
                                        );
                                        let preview = if !note.summary.trim().is_empty() {
                                            note.summary.as_str()
                                        } else if !note.body.trim().is_empty() {
                                            note.body.as_str()
                                        } else if !note.images.is_empty() {
                                            "Captura de tela"
                                        } else {
                                            "Nota vazia"
                                        };
                                        ui.add_space(7.0);
                                        ui.label(RichText::new(truncate(preview, 150)).size(12.0));
                                        if let Some(image) = note.images.first() {
                                            if let Ok(texture) = self.load_image(ctx, &image.file) {
                                                ui.add_space(10.0);
                                                ui.add(
                                                    egui::Image::new((
                                                        texture.id(),
                                                        Vec2::new(
                                                            ui.available_width().min(240.0),
                                                            120.0,
                                                        ),
                                                    ))
                                                    .maintain_aspect_ratio(true),
                                                );
                                            }
                                        }
                                        ui.add_space(13.0);
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(display_date(&note.updated_at))
                                                    .size(10.0)
                                                    .color(MUTED),
                                            );
                                            if !note.images.is_empty() {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "· {} captura(s)",
                                                        note.images.len()
                                                    ))
                                                    .size(10.0)
                                                    .color(MUTED),
                                                );
                                            }
                                        });
                                    });
                                let response = column.interact(
                                    card.response.rect,
                                    egui::Id::new(("note-card", &note.id)),
                                    egui::Sense::click(),
                                );
                                if response.clicked() {
                                    selected = Some(note.id.clone());
                                }
                                column.add_space(12.0);
                            }
                        });
                    });
                if let Some(id) = selected {
                    self.active_note = Some(id);
                    self.editor_open = true;
                }
            });
    }

    fn show_editor_window(&mut self, ctx: &egui::Context) {
        let Some(index) = self.active_index() else {
            self.editor_open = false;
            return;
        };
        if !self.editor_open {
            return;
        }
        let mut open = self.editor_open;
        let title = display_title(&self.notes[index]);
        egui::Window::new(title)
            .id(egui::Id::new("note-editor"))
            .open(&mut open)
            .default_size([620.0, 620.0])
            .resizable(true)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.show_editor(ui, ctx, index));
            });
        self.editor_open = open;
        if !open {
            self.confirm_delete = false;
        }
    }

    fn show_drive_settings(&mut self, ctx: &egui::Context) {
        if !self.drive_settings_open {
            return;
        }
        let mut open = self.drive_settings_open;
        egui::Window::new("Google Drive")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(460.0)
            .show(ctx, |ui| {
                ui.label("Sincronize suas capturas em uma pasta privada do seu Drive.");
                ui.add_space(12.0);
                ui.label("ID do cliente OAuth (aplicativo para computador)")
                    .on_hover_text("Crie um cliente OAuth Desktop no mesmo projeto Google Cloud.");
                ui.add(
                    egui::TextEdit::singleline(&mut self.drive_client_id)
                        .desired_width(f32::INFINITY)
                        .hint_text("...apps.googleusercontent.com"),
                );
                ui.add_space(8.0);
                ui.label("Segredo do cliente (se fornecido pelo Google)");
                ui.add(
                    egui::TextEdit::singleline(&mut self.drive_client_secret)
                        .desired_width(f32::INFINITY)
                        .password(true)
                        .hint_text("Deixe vazio para usar o segredo salvo neste dispositivo"),
                );
                ui.add_space(8.0);
                ui.label(
                    RichText::new(
                        "Habilite a Google Drive API no projeto Cloud. Use um cliente OAuth \
                         Desktop (não o cliente Web do Vercel). O app acessa apenas os arquivos \
                         que ele próprio criar; token e segredo ficam no Gerenciador de \
                         Credenciais do Windows.",
                    )
                    .size(11.0)
                    .color(MUTED),
                );
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    if !self.drive_connected {
                        if ui
                            .add_enabled(
                                !self.drive_busy && self.storage_ready,
                                egui::Button::new("Conectar conta")
                                    .fill(GREEN)
                                    .corner_radius(egui::CornerRadius::same(8)),
                            )
                            .clicked()
                        {
                            let client_id = self.drive_client_id.trim().to_owned();
                            if client_id.is_empty() {
                                self.toast("Informe o ID do cliente OAuth.".into());
                            } else {
                                self.drive_busy = true;
                                self.drive_status = "Abrindo autorização do Google…".into();
                                self.send_drive_command(DriveCommand::Connect {
                                    client_id,
                                    client_secret: self.drive_client_secret.clone(),
                                });
                            }
                        }
                    } else {
                        if ui
                            .add_enabled(
                                !self.drive_busy,
                                egui::Button::new("Sincronizar pendências"),
                            )
                            .clicked()
                        {
                            self.save_notes();
                            self.drive_busy = true;
                            self.drive_status = "Procurando capturas pendentes…".into();
                            self.send_drive_command(DriveCommand::Sync);
                        }
                        if ui
                            .add_enabled(
                                !self.drive_busy,
                                egui::Button::new("Desconectar"),
                            )
                            .clicked()
                        {
                            self.drive_busy = true;
                            self.drive_status = "Revogando acesso…".into();
                            self.send_drive_command(DriveCommand::Disconnect);
                        }
                        if let Some(folder_id) = &self.drive_folder_id {
                            if ui.button("Abrir pasta").clicked() {
                                let url =
                                    format!("https://drive.google.com/drive/folders/{folder_id}");
                                if let Err(error) = webbrowser::open(&url) {
                                    self.toast(format!("Não foi possível abrir o Drive: {error}"));
                                }
                            }
                        }
                    }
                });
                if self.drive_busy {
                    ui.add_space(8.0);
                    ui.label(RichText::new(&self.drive_status).color(MUTED));
                }
            });
        self.drive_settings_open = open;
    }

    fn show_editor(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, index: usize) {
        let created_at = display_date(&self.notes[index].created_at);
        ui.label(RichText::new(format!("Criada em {created_at}")).size(10.0).color(MUTED));
        ui.add_space(8.0);

        let mut changed = false;
        let attach_image;
        {
            let note = &mut self.notes[index];
            changed |= ui
                .add_sized(
                    [ui.available_width(), 48.0],
                    egui::TextEdit::singleline(&mut note.title)
                        .font(egui::TextStyle::Heading)
                        .hint_text("Título da nota"),
                )
                .changed();

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("RESUMO DO PRINT").strong().size(10.0).color(MUTED));
                ui.label(RichText::new(&note.summary_status).size(10.0).color(MUTED));
            });
            let summary_changed = ui
                .add(
                    egui::TextEdit::multiline(&mut note.summary)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .hint_text("O resumo extraído da captura aparecerá aqui. Você pode editá-lo."),
                )
                .changed();
            if summary_changed {
                note.summary_status = "Resumo editado".into();
            }
            changed |= summary_changed;
            ui.add_space(10.0);
            ui.separator();
            ui.label(RichText::new("DETALHES").strong().size(10.0).color(MUTED));
            changed |= ui
                .add(
                    egui::TextEdit::multiline(&mut note.body)
                        .desired_rows(12)
                        .desired_width(f32::INFINITY)
                        .hint_text("O texto reconhecido do print e suas anotações aparecerão aqui."),
                )
                .changed();
            attach_image = ui.button("▧  Anexar imagem da área de transferência").clicked();
            if ui.button(RichText::new("Excluir nota").color(ERROR)).clicked() {
                self.confirm_delete = true;
            }
        }

        if attach_image {
            if !self.attach_clipboard_image() {
                self.toast("A área de transferência não contém uma imagem".into());
            }
        }

        if changed {
            self.mark_note_changed(index);
        }

        let images = self.notes[index].images.clone();
        if !images.is_empty() {
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("CAPTURAS DE TELA").strong().size(10.0).color(MUTED));
                ui.label(images.len().to_string());
            });
            ui.add_space(8.0);
            let mut remove_file = None;
            ui.horizontal_wrapped(|ui| {
                for image in &images {
                    ui.vertical(|ui| {
                        if let Some(texture) = self.load_image(ctx, &image.file).ok() {
                            let size = Vec2::new(170.0, 115.0);
                            if ui
                                .add(
                                    egui::Image::new((texture.id(), size))
                                        .sense(egui::Sense::click()),
                                )
                                .clicked()
                            {
                                self.zoomed_image = Some(image.file.clone());
                            }
                        } else {
                            ui.allocate_exact_size(Vec2::new(170.0, 115.0), egui::Sense::hover());
                            ui.label("Imagem indisponível");
                        }
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(truncate(&image.name, 18)).size(10.0));
                            if ui.small_button("×").clicked() {
                                remove_file = Some(image.id.clone());
                            }
                        });
                    });
                }
            });
            if let Some(image_id) = remove_file {
                let file = self.notes[index]
                    .images
                    .iter()
                    .find(|image| image.id == image_id)
                    .map(|image| image.file.clone());
                self.notes[index]
                    .images
                    .retain(|image| image.id != image_id);
                if let Some(file) = file {
                    self.image_cache.remove(&file);
                }
                self.mark_note_changed(index);
            }
        }

        ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
            ui.separator();
            let words = self.notes[index]
                .body
                .split_whitespace()
                .count();
            ui.label(
                RichText::new(format!(
                    "{words} {}",
                    if words == 1 { "palavra" } else { "palavras" }
                ))
                .size(10.0)
                .color(MUTED),
            );
        });
    }

    fn load_image(
        &mut self,
        ctx: &egui::Context,
        file: &str,
    ) -> Result<TextureHandle, String> {
        if let Some(texture) = self.image_cache.get(file) {
            return Ok(texture.clone());
        }
        let path = self.store()?.image_path(file)?;
        let image = image::open(path)
            .map_err(|error| format!("decodificar imagem: {error}"))?
            .to_rgba8();
        let size = [image.width() as usize, image.height() as usize];
        let color_image = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
        let texture = ctx.load_texture(file, color_image, TextureOptions::LINEAR);
        self.image_cache.insert(file.to_owned(), texture.clone());
        Ok(texture)
    }

    fn show_zoomed_image(&mut self, ctx: &egui::Context) {
        let Some(file) = self.zoomed_image.clone() else {
            return;
        };
        let texture = self.load_image(ctx, &file).ok();
        let mut open = true;
        egui::Window::new("Captura de tela")
            .open(&mut open)
            .default_size([850.0, 650.0])
            .resizable(true)
            .show(ctx, |ui| {
                if let Some(texture) = texture {
                    let available = ui.available_size();
                    let source = texture.size_vec2();
                    let scale = (available.x / source.x)
                        .min(available.y / source.y)
                        .min(1.0);
                    ui.image((texture.id(), source * scale));
                } else {
                    ui.label("Não foi possível abrir a imagem.");
                }
            });
        if !open {
            self.zoomed_image = None;
        }
    }

    fn show_delete_confirmation(&mut self, ctx: &egui::Context) {
        if !self.confirm_delete {
            return;
        }
        egui::Window::new("Excluir nota?")
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label("Esta ação não pode ser desfeita.");
                ui.horizontal(|ui| {
                    if ui.button("Cancelar").clicked() {
                        self.confirm_delete = false;
                    }
                    if ui.button("Excluir").clicked() {
                        self.delete_active_note();
                    }
                });
            });
    }

    fn toast(&mut self, message: String) {
        self.toast = Some((message, Instant::now()));
    }
}

impl eframe::App for NotesApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.process_messages();
        self.handle_shortcuts(ctx);
        if self
            .dirty_since
            .is_some_and(|time| time.elapsed() >= Duration::from_millis(350))
        {
            self.save_notes();
        }
        self.show_sidebar(ctx);
        self.show_main_panel(ctx);
        self.show_editor_window(ctx);
        self.show_drive_settings(ctx);
        self.show_zoomed_image(ctx);
        self.show_delete_confirmation(ctx);

        if let Some((message, shown_at)) = &self.toast {
            if shown_at.elapsed() < Duration::from_secs(3) {
                egui::Area::new(egui::Id::new("toast"))
                    .anchor(egui::Align2::RIGHT_BOTTOM, [-20.0, -18.0])
                    .show(ctx, |ui| {
                        egui::Frame::new()
                            .fill(Color32::from_rgb(40, 58, 47))
                            .corner_radius(egui::CornerRadius::same(8))
                            .inner_margin(egui::Margin::same(12))
                            .show(ui, |ui| {
                                ui.label(RichText::new(message).color(GREEN));
                            });
                    });
            } else {
                self.toast = None;
            }
        }
        ctx.request_repaint_after(Duration::from_millis(180));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.dirty_since.is_some() {
            self.save_notes();
        }
    }
}

fn watch_clipboard(store: Arc<Store>, sender: Sender<Result<String, String>>) {
    let mut clipboard = match Clipboard::new() {
        Ok(clipboard) => clipboard,
        Err(error) => {
            let _ = sender.send(Err(format!("área de transferência indisponível: {error}")));
            return;
        }
    };
    let mut last_hash: Option<[u8; 32]> = None;
    let mut last_error: Option<String> = None;
    let mut report = false;
    loop {
        let current = match clipboard.get_image() {
            Ok(image) => match encode_clipboard_image(
                image.width,
                image.height,
                image.bytes.into_owned(),
            ) {
                Ok(png) => {
                    last_error = None;
                    Some(png)
                }
                Err(error) => {
                    if last_error.as_deref() != Some(error.as_str()) {
                        let _ = sender.send(Err(error.clone()));
                        last_error = Some(error);
                    }
                    None
                },
            },
            Err(arboard::Error::ContentNotAvailable) => {
                last_error = None;
                None
            }
            Err(error) => {
                let message = format!("não foi possível ler a área de transferência: {error}");
                if last_error.as_deref() != Some(message.as_str()) {
                    let _ = sender.send(Err(message.clone()));
                    last_error = Some(message);
                }
                None
            }
        };
        match current {
            Some(png) => {
                let hash: [u8; 32] = Sha256::digest(&png).into();
                if report && last_hash != Some(hash) {
                    match store.save_image(&png, ".png") {
                        Ok(file) => {
                            if sender.send(Ok(file)).is_err() {
                                return;
                            }
                        }
                        Err(error) => {
                            if sender.send(Err(error)).is_err() {
                                return;
                            }
                        }
                    }
                }
                last_hash = Some(hash);
            }
            None => last_hash = None,
        }
        report = true;
        thread::sleep(Duration::from_millis(800));
    }
}

fn encode_clipboard_image(width: usize, height: usize, pixels: Vec<u8>) -> Result<Vec<u8>, String> {
    let width = u32::try_from(width).map_err(|error| error.to_string())?;
    let height = u32::try_from(height).map_err(|error| error.to_string())?;
    let image: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_raw(width, height, pixels)
        .ok_or_else(|| "formato de imagem da área de transferência inválido".to_owned())?;
    let mut output = Cursor::new(Vec::new());
    image
        .write_to(&mut output, ImageFormat::Png)
        .map_err(|error| format!("codificar captura: {error}"))?;
    Ok(output.into_inner())
}

fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Minúsculas e sem acentos, para a busca.
fn fold_for_search(value: &str) -> String {
    value
        .to_lowercase()
        .chars()
        // Marcas combinantes, presentes em texto decomposto (NFD).
        .filter(|c| !('\u{0300}'..='\u{036f}').contains(c))
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            other => other,
        })
        .collect()
}

fn display_title(note: &Note) -> String {
    if note.title.trim().is_empty() {
        "Sem título".into()
    } else {
        note.title.clone()
    }
}

fn display_date(value: &str) -> String {
    DateTime::parse_from_rfc3339(value)
        .map(|date| date.with_timezone(&Local).format("%d/%m/%Y").to_string())
        .unwrap_or_else(|_| value.to_owned())
}

fn truncate(value: &str, max_chars: usize) -> String {
    let mut result = value.chars().take(max_chars).collect::<String>();
    if value.chars().count() > max_chars {
        result.push('…');
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_image_is_encoded_as_png() {
        let png = encode_clipboard_image(1, 1, vec![255, 0, 0, 255]).unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    fn search_ignores_case_and_accents() {
        assert_eq!(fold_for_search("REUNIÃO de Ação"), "reuniao de acao");
        assert_eq!(fold_for_search("reunia\u{0303}o"), "reuniao");
    }

    #[test]
    fn truncates_titles_without_splitting_utf8() {
        assert_eq!(truncate(&"ç".repeat(4), 2), "çç…");
    }
}
