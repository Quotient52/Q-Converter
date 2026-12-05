//! The Q-Converter desktop UI.
//!
//! egui is an immediate mode GUI drawn on the GPU (glow/OpenGL): no web view,
//! no Qt runtime, ~15 MB standalone executable. Conversions run on a pool of
//! worker threads so the window stays at 60 fps even for large files.

use crate::engine::{self, media_conv, ConvertOptions, JobSpec};
use crate::formats::{self, Category};
use crate::settings::Settings;
use crate::theme::{self, Palette};
use crate::update::{self, ReleaseInfo, UpdateStatus};
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Frame, Layout, Margin, RichText, Rounding, Sense, Stroke,
    Vec2,
};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const APP_NAME: &str = "Q-Converter";
pub const REPO: &str = "Quotient52/Q-Converter";
const MAX_FILES: usize = 500;

#[derive(Clone, Debug)]
enum Status {
    Ready,
    Running(f32),
    Done { output: PathBuf, secs: f32 },
    Failed(String),
}

#[derive(Clone, Debug)]
struct FileItem {
    id: u64,
    path: PathBuf,
    size: u64,
    category: Category,
    src_ext: String,
    status: Status,
}

struct WorkItem {
    id: u64,
    spec: JobSpec,
}

enum WorkerMsg {
    Started(u64),
    Progress(u64, f32),
    Finished {
        id: u64,
        result: Result<PathBuf, String>,
        secs: f32,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ToastKind {
    Success,
    Error,
    Info,
}

#[derive(Clone)]
struct Toast {
    text: String,
    kind: ToastKind,
    at: Instant,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Simple,
    Advanced,
}

impl Mode {
    fn key(self) -> &'static str {
        match self {
            Mode::Simple => "simple",
            Mode::Advanced => "advanced",
        }
    }

    fn from_key(key: &str) -> Self {
        if key == "advanced" {
            Mode::Advanced
        } else {
            Mode::Simple
        }
    }
}

pub struct ConverterApp {
    settings: Settings,
    mode: Mode,
    palette: Palette,
    applied_theme: (bool, String),
    files: Vec<FileItem>,
    next_id: u64,
    category: Option<Category>,
    target: String,
    out_dir: Option<PathBuf>,
    job_tx: Sender<WorkItem>,
    msg_rx: Receiver<WorkerMsg>,
    in_flight: usize,
    session_ok: usize,
    session_fail: usize,
    last_output_dir: Option<PathBuf>,
    archive_extract: bool,
    settings_open: bool,
    about_open: bool,
    update_open: bool,
    update: UpdateStatus,
    update_rx: Option<Receiver<Result<Option<ReleaseInfo>, String>>>,
    download_rx: Option<Receiver<DownloadEvent>>,
    hover_drop: bool,
    toast: Option<Toast>,
    ffmpeg_label: String,
    shown_progress: f32,
    last_tick: Instant,
}

fn default_target(category: Category) -> &'static str {
    match category {
        Category::Image => "png",
        Category::Document => "pdf",
        Category::Data => "json",
        Category::Media => "mp3",
        Category::Archive => "zip",
    }
}

fn worker_loop(receiver: Arc<Mutex<Receiver<WorkItem>>>, sender: Sender<WorkerMsg>) {
    loop {
        let item = {
            let guard = match receiver.lock() {
                Ok(guard) => guard,
                Err(_) => return,
            };
            match guard.recv() {
                Ok(item) => item,
                Err(_) => return,
            }
        };

        let id = item.id;
        let _ = sender.send(WorkerMsg::Started(id));
        let started = Instant::now();
        let progress_sender = sender.clone();
        let progress = move |value: f32| {
            let _ = progress_sender.send(WorkerMsg::Progress(id, value));
        };
        let result = engine::run_job(&item.spec, &progress);
        let secs = started.elapsed().as_secs_f32();
        let output = item.spec.output.clone();
        let _ = sender.send(WorkerMsg::Finished {
            id,
            result: result.map(|_| output),
            secs,
        });
    }
}

enum DownloadEvent {
    Progress(f32),
    Done(Result<PathBuf, String>),
}

impl ConverterApp {
    pub fn new(cc: &eframe::CreationContext<'_>, initial_files: Vec<PathBuf>) -> Self {
        let settings = Settings::load();
        crate::fonts::install_ui(&cc.egui_ctx);
        theme::apply(&cc.egui_ctx, settings.dark_mode, &settings.accent);
        let palette = theme::palette(settings.dark_mode, &settings.accent);
        let workers = settings.worker_threads.clamp(1, 16);

        let (job_tx, job_rx) = channel::<WorkItem>();
        let job_rx = Arc::new(Mutex::new(job_rx));
        let (msg_tx, msg_rx) = channel::<WorkerMsg>();
        for _ in 0..workers {
            let receiver = Arc::clone(&job_rx);
            let sender = msg_tx.clone();
            std::thread::spawn(move || worker_loop(receiver, sender));
        }

        let category = Category::from_key(&settings.last_category);
        let target = category.map(default_target).unwrap_or("png").to_string();
        let options: ConvertOptions = (&settings).into();
        let ffmpeg_label = media_conv::find_ffmpeg(options.ffmpeg_path.as_deref())
            .map(|path| media_conv::version(&path).unwrap_or_else(|| path.display().to_string()))
            .unwrap_or_else(|| "Bulunamadı (ses/video kapalı)".to_string());
        let out_dir = settings.output_dir.clone().map(PathBuf::from);

        let mut app = Self {
            mode: Mode::from_key(&settings.mode),
            shown_progress: 0.0,
            last_tick: Instant::now(),
            applied_theme: (settings.dark_mode, settings.accent.clone()),
            palette,
            settings,
            files: Vec::new(),
            next_id: 1,
            category,
            target,
            out_dir,
            job_tx,
            msg_rx,
            in_flight: 0,
            session_ok: 0,
            session_fail: 0,
            last_output_dir: None,
            archive_extract: false,
            settings_open: false,
            about_open: false,
            update_open: false,
            update: UpdateStatus::Idle,
            update_rx: None,
            download_rx: None,
            hover_drop: false,
            toast: None,
            ffmpeg_label,
        };

        if app.settings.check_updates {
            app.start_update_check(cc.egui_ctx.clone());
        }
        for path in initial_files {
            app.add_path(path);
        }
        app
    }

    // ------------------------------------------------------------------
    // File handling
    // ------------------------------------------------------------------

    fn add_path(&mut self, path: PathBuf) {
        if path.is_dir() {
            let mut stack = vec![(path, 0usize)];
            let mut found = 0usize;
            while let Some((dir, depth)) = stack.pop() {
                if depth > 2 || found >= MAX_FILES {
                    continue;
                }
                let Ok(read_dir) = std::fs::read_dir(&dir) else {
                    continue;
                };
                for entry in read_dir.flatten() {
                    let child = entry.path();
                    if child.is_dir() {
                        stack.push((child, depth + 1));
                    } else {
                        self.add_file(child);
                        found += 1;
                        if found >= MAX_FILES {
                            break;
                        }
                    }
                }
            }
            return;
        }
        self.add_file(path);
    }

    fn add_file(&mut self, path: PathBuf) {
        if !path.is_file() || self.files.len() >= MAX_FILES {
            return;
        }
        if self.files.iter().any(|file| file.path == path) {
            return;
        }
        let src_ext = formats::extension(&path);
        let Some(category) = formats::category_of(&src_ext) else {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default();
            self.notify(
                format!("{name}: desteklenmeyen dosya biçimi"),
                ToastKind::Error,
            );
            return;
        };
        let size = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        let id = self.next_id;
        self.next_id += 1;
        self.files.push(FileItem {
            id,
            path,
            size,
            category,
            src_ext,
            status: Status::Ready,
        });
        self.normalize_target();
    }

    fn normalize_target(&mut self) {
        if self.files.is_empty() {
            return;
        }
        let available = self.available_targets();
        if !available.iter().any(|target| *target == self.target) {
            if let Some(first) = available.first() {
                self.target = (*first).to_string();
            }
        }
    }

    fn set_category(&mut self, category: Option<Category>) {
        self.category = category;
        if let Some(cat) = category {
            if !cat.targets().iter().any(|target| *target == self.target) {
                self.target = default_target(cat).to_string();
            }
            self.settings.last_category = cat.key().to_string();
            self.settings.save();
        }
    }

    fn available_targets(&self) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = Vec::new();
        for file in &self.files {
            for target in formats::targets_for(&file.src_ext) {
                if !out.contains(&target) {
                    out.push(target);
                }
            }
        }
        if out.is_empty() {
            match self.category {
                Some(category) => out.extend_from_slice(category.targets()),
                None => out.extend_from_slice(Category::Image.targets()),
            }
        }
        out
    }

    fn counts(&self) -> (usize, usize, usize, usize) {
        let mut ready = 0;
        let mut running = 0;
        let mut done = 0;
        let mut failed = 0;
        for file in &self.files {
            match file.status {
                Status::Ready => ready += 1,
                Status::Running(_) => running += 1,
                Status::Done { .. } => done += 1,
                Status::Failed(_) => failed += 1,
            }
        }
        (ready, running, done, failed)
    }

    fn overall_progress(&self) -> f32 {
        if self.files.is_empty() {
            return 0.0;
        }
        let mut sum = 0.0;
        for file in &self.files {
            sum += match file.status {
                Status::Ready => 0.0,
                Status::Running(value) => value,
                Status::Done { .. } => 1.0,
                Status::Failed(_) => 1.0,
            };
        }
        sum / self.files.len() as f32
    }

    fn notify(&mut self, text: String, kind: ToastKind) {
        self.toast = Some(Toast {
            text,
            kind,
            at: Instant::now(),
        });
    }

    fn ensure_theme(&mut self, ctx: &egui::Context) {
        let wanted = (self.settings.dark_mode, self.settings.accent.clone());
        if self.applied_theme != wanted {
            theme::apply(ctx, wanted.0, &wanted.1);
            self.palette = theme::palette(wanted.0, &wanted.1);
            self.applied_theme = wanted;
        }
    }

    fn set_mode(&mut self, mode: Mode) {
        if self.mode != mode {
            self.mode = mode;
            self.settings.mode = mode.key().to_string();
            self.settings.save();
        }
    }

    /// Smoothly interpolate the progress bars (no jumpy updates).
    fn animate(&mut self, ctx: &egui::Context) {
        let dt = self.last_tick.elapsed().as_secs_f32().clamp(0.001, 0.1);
        self.last_tick = Instant::now();
        let target = self.overall_progress();
        let diff = target - self.shown_progress;
        if diff.abs() > 0.002 {
            self.shown_progress += diff * (dt * 9.0).min(1.0);
            ctx.request_repaint();
        } else {
            self.shown_progress = target;
        }
    }

    // ------------------------------------------------------------------
    // Conversion queue
    // ------------------------------------------------------------------

    fn start_conversion(&mut self) {
        let out_dir = self.out_dir.clone();
        let target = self.target.clone();
        let overwrite = self.settings.overwrite;
        let extract = self.archive_extract;
        let mut options: ConvertOptions = (&self.settings).into();
        options.overwrite = overwrite;
        options.archive_extract = extract;
        let mut queued = 0usize;

        for file in self.files.iter_mut() {
            if matches!(file.status, Status::Running(_)) {
                continue;
            }
            let output = if extract {
                let base = out_dir
                    .clone()
                    .unwrap_or_else(|| file.path.parent().unwrap_or(Path::new(".")).to_path_buf());
                let stem = file
                    .path
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().to_string())
                    .unwrap_or_else(|| "arsiv".to_string());
                base.join(format!("{stem}-cikti"))
            } else {
                engine::plan_output(&file.path, out_dir.as_deref(), &target, overwrite)
            };

            file.status = Status::Running(0.0);
            let spec = JobSpec {
                input: file.path.clone(),
                output,
                options: options.clone(),
            };
            if self.job_tx.send(WorkItem { id: file.id, spec }).is_ok() {
                self.in_flight += 1;
                queued += 1;
            } else {
                file.status = Status::Failed("İş kuyruğu kullanılamıyor.".to_string());
            }
        }

        if queued == 0 {
            self.notify("Dönüştürülecek dosya yok.".to_string(), ToastKind::Info);
        } else {
            self.session_ok = 0;
            self.session_fail = 0;
        }
    }

    fn poll_workers(&mut self) {
        let mut finished = 0usize;
        while let Ok(message) = self.msg_rx.try_recv() {
            match message {
                WorkerMsg::Started(id) => {
                    if let Some(file) = self.files.iter_mut().find(|file| file.id == id) {
                        if matches!(file.status, Status::Running(_)) {
                            file.status = Status::Running(0.02);
                        }
                    }
                }
                WorkerMsg::Progress(id, value) => {
                    if let Some(file) = self.files.iter_mut().find(|file| file.id == id) {
                        if matches!(file.status, Status::Running(_)) {
                            file.status = Status::Running(value.clamp(0.0, 0.99));
                        }
                    }
                }
                WorkerMsg::Finished { id, result, secs } => {
                    self.in_flight = self.in_flight.saturating_sub(1);
                    finished += 1;
                    match result {
                        Ok(output) => {
                            self.session_ok += 1;
                            self.last_output_dir = output.parent().map(|p| p.to_path_buf());
                            if let Some(file) = self.files.iter_mut().find(|file| file.id == id) {
                                file.status = Status::Done { output, secs };
                            }
                        }
                        Err(error) => {
                            self.session_fail += 1;
                            if let Some(file) = self.files.iter_mut().find(|file| file.id == id) {
                                file.status = Status::Failed(error);
                            }
                        }
                    }
                }
            }
        }

        if finished > 0 && self.in_flight == 0 {
            let ok = self.session_ok;
            let fail = self.session_fail;
            if fail == 0 {
                self.notify(
                    format!("{ok} dosya başarıyla dönüştürüldü."),
                    ToastKind::Success,
                );
            } else if ok == 0 {
                self.notify(format!("{fail} dosya dönüştürülemedi."), ToastKind::Error);
            } else {
                self.notify(
                    format!("{ok} başarılı, {fail} hatalı. Ayrıntı için dosya satırına gelin."),
                    ToastKind::Error,
                );
            }
        }
    }

    // ------------------------------------------------------------------
    // Auto update
    // ------------------------------------------------------------------

    fn start_update_check(&mut self, ctx: egui::Context) {
        let (sender, receiver) = channel();
        self.update_rx = Some(receiver);
        self.update = UpdateStatus::Checking;
        std::thread::spawn(move || {
            let result = update::check_latest(REPO);
            let _ = sender.send(result);
            ctx.request_repaint();
        });
    }

    fn start_download(&mut self, ctx: egui::Context, info: ReleaseInfo) {
        let Some(url) = info.installer_url.clone() else {
            self.update = UpdateStatus::Failed(
                "Bu sürümde kurulum dosyası yok. Sürüm sayfasından indirin.".to_string(),
            );
            self.update_open = true;
            return;
        };
        let (sender, receiver) = channel();
        self.download_rx = Some(receiver);
        self.update = UpdateStatus::Downloading(0.0);
        self.update_open = true;
        let tag = info.tag.clone();
        std::thread::spawn(move || {
            let repaint_ctx = ctx.clone();
            let progress_sender = sender.clone();
            let progress = move |value: f32| {
                let _ = progress_sender.send(DownloadEvent::Progress(value));
                repaint_ctx.request_repaint();
            };
            let result = update::download_installer(&url, &tag, &progress);
            let _ = sender.send(DownloadEvent::Done(result));
            ctx.request_repaint();
        });
    }

    fn poll_update(&mut self) {
        if let Some(receiver) = self.update_rx.take() {
            match receiver.try_recv() {
                Ok(Ok(Some(info))) => {
                    if update::is_newer(&info.version, update::current_version()) {
                        self.update = UpdateStatus::Available(info);
                        self.update_open = true;
                    } else {
                        self.update = UpdateStatus::UpToDate;
                    }
                }
                Ok(Ok(None)) => self.update = UpdateStatus::UpToDate,
                Ok(Err(error)) => self.update = UpdateStatus::Failed(error),
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    self.update_rx = Some(receiver);
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.update = UpdateStatus::UpToDate;
                }
            }
        }

        if let Some(receiver) = &self.download_rx {
            while let Ok(event) = receiver.try_recv() {
                match event {
                    DownloadEvent::Progress(value) => {
                        self.update = UpdateStatus::Downloading(value);
                    }
                    DownloadEvent::Done(Ok(path)) => {
                        self.update = UpdateStatus::Ready(path);
                    }
                    DownloadEvent::Done(Err(error)) => {
                        self.update = UpdateStatus::Failed(error);
                    }
                }
            }
        }
    }
}

impl eframe::App for ConverterApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.ensure_theme(ctx);
        self.handle_dropped(ctx);
        self.shortcuts(ctx);
        self.poll_workers();
        self.poll_update();
        self.animate(ctx);

        let palette = self.palette.clone();
        theme::paint_glows(ctx, &palette);
        self.top_bar(ctx, &palette);
        self.sidebar(ctx, &palette);
        self.bottom_bar(ctx, &palette);
        self.central(ctx, &palette);
        self.dialogs(ctx, &palette);
        self.draw_toast(ctx, &palette);

        if self.hover_drop {
            let screen = ctx.screen_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("qconv-drop-overlay"),
            ));
            painter.rect_filled(
                screen,
                Rounding::same(0.0),
                Color32::from_rgba_unmultiplied(0, 0, 0, 150),
            );
            let inner = screen.shrink(22.0);
            painter.rect_stroke(
                inner,
                Rounding::same(20.0),
                Stroke::new(2.0_f32, palette.accent),
            );
            painter.text(
                screen.center(),
                Align2::CENTER_CENTER,
                "Dönüştürmek için dosyaları bırakın",
                FontId::proportional(22.0),
                palette.text,
            );
            ctx.request_repaint();
        }

        if self.in_flight > 0 {
            ctx.request_repaint_after(Duration::from_millis(80));
        }
        if matches!(
            self.update,
            UpdateStatus::Checking | UpdateStatus::Downloading(_)
        ) {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
    }
}

impl ConverterApp {
    fn handle_dropped(&mut self, ctx: &egui::Context) {
        let (hovering, paths) = ctx.input(|input| {
            let hovering = !input.raw.hovered_files.is_empty();
            let paths: Vec<PathBuf> = input
                .raw
                .dropped_files
                .iter()
                .filter_map(|file| file.path.clone())
                .collect();
            (hovering, paths)
        });
        self.hover_drop = hovering;
        for path in paths {
            self.add_path(path);
        }
    }

    fn top_bar(&mut self, ctx: &egui::Context, p: &Palette) {
        egui::TopBottomPanel::top("qconv-topbar")
            .exact_height(78.0)
            .frame(
                Frame::none()
                    .fill(p.panel)
                    .inner_margin(Margin::symmetric(18.0, 12.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    logo(ui, p);
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new("Q-Converter")
                                .size(20.0)
                                .family(crate::fonts::bold_family()),
                        );
                        ui.label(
                            RichText::new("Hafif · Hızlı · Her Şeyi Dönüştürür")
                                .size(11.0)
                                .color(p.muted),
                        );
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        self.mode_switch(ui, p);
                        ui.add_space(6.0);
                        let theme_label = if self.settings.dark_mode {
                            "Açık tema"
                        } else {
                            "Koyu tema"
                        };
                        if ui.add(ghost_button(theme_label, p)).clicked() {
                            self.settings.dark_mode = !self.settings.dark_mode;
                            self.settings.save();
                        }
                        if ui.add(ghost_button("Güncelleme", p)).clicked() {
                            self.update_open = true;
                            if matches!(self.update, UpdateStatus::Idle) {
                                self.start_update_check(ui.ctx().clone());
                            }
                        }
                        if ui.add(ghost_button("Ayarlar", p)).clicked() {
                            self.settings_open = true;
                        }
                        if ui.add(ghost_button("Hakkında", p)).clicked() {
                            self.about_open = true;
                        }
                    });
                });
            });
    }

    /// Animated Simple / Advanced segmented control.
    fn mode_switch(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(176.0, 32.0), Sense::hover());
        ui.painter().rect_filled(rect, Rounding::same(10.0), p.card);
        ui.painter()
            .rect_stroke(rect, Rounding::same(10.0), Stroke::new(1.0_f32, p.border));

        let advanced = self.mode == Mode::Advanced;
        let t = ui
            .ctx()
            .animate_bool_with_time(egui::Id::new("qconv-mode-switch"), advanced, 0.16);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);

        let half = rect.width() / 2.0;
        let pill = egui::Rect::from_min_size(
            egui::pos2(rect.left() + 3.0 + (half - 3.0) * t, rect.top() + 3.0),
            Vec2::new(half - 6.0, rect.height() - 6.0),
        );
        ui.painter()
            .rect_filled(pill, Rounding::same(8.0), p.accent.gamma_multiply(0.92));

        let font = FontId::new(12.0, crate::fonts::bold_family());
        let simple_rect = egui::Rect::from_min_size(rect.min, Vec2::new(half, rect.height()));
        let advanced_rect = egui::Rect::from_min_size(
            egui::pos2(rect.left() + half, rect.top()),
            Vec2::new(half, rect.height()),
        );

        ui.painter().text(
            simple_rect.center(),
            Align2::CENTER_CENTER,
            "Simple",
            font.clone(),
            theme::lerp_color(p.on_accent, p.muted, t),
        );
        ui.painter().text(
            advanced_rect.center(),
            Align2::CENTER_CENTER,
            "Advanced",
            font,
            theme::lerp_color(p.muted, p.on_accent, t),
        );

        if ui
            .interact(
                simple_rect,
                egui::Id::new("qconv-mode-simple"),
                Sense::click(),
            )
            .clicked()
        {
            self.set_mode(Mode::Simple);
        }
        if ui
            .interact(
                advanced_rect,
                egui::Id::new("qconv-mode-advanced"),
                Sense::click(),
            )
            .clicked()
        {
            self.set_mode(Mode::Advanced);
        }
    }

    fn sidebar(&mut self, ctx: &egui::Context, p: &Palette) {
        egui::SidePanel::left("qconv-sidebar")
            .exact_width(220.0)
            .resizable(false)
            .frame(
                Frame::none()
                    .fill(p.panel)
                    .inner_margin(Margin::symmetric(12.0, 14.0)),
            )
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("KATEGORİLER")
                        .size(10.0)
                        .strong()
                        .color(p.muted),
                );
                ui.add_space(4.0);
                for category in Category::ALL {
                    let selected = self.category == Some(category);
                    let response = category_row(ui, p, category, selected);
                    if response.clicked() {
                        self.set_category(if selected { None } else { Some(category) });
                    }
                    response.on_hover_text(category.hint());
                    ui.add_space(2.0);
                }

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);
                ui.label(
                    RichText::new("HIZLI İŞLEM")
                        .size(10.0)
                        .strong()
                        .color(p.muted),
                );
                ui.add_space(4.0);
                let width = ui.available_width();
                if ui
                    .add_sized([width, 30.0], ghost_button("Dosya seç", p))
                    .clicked()
                {
                    self.pick_files();
                }
                if self.mode == Mode::Advanced {
                    if ui
                        .add_sized([width, 30.0], ghost_button("Klasör ekle", p))
                        .clicked()
                    {
                        self.pick_folder();
                    }
                    if ui
                        .add_sized([width, 30.0], ghost_button("Listeyi temizle", p))
                        .clicked()
                    {
                        self.files.clear();
                    }
                }

                let space = (ui.available_height() - 56.0).max(0.0);
                ui.add_space(space);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Quotient tarafından")
                            .size(9.5)
                            .color(p.muted),
                    );
                    let ffmpeg_ok = !self.ffmpeg_label.starts_with("Bulunamadı");
                    ui.label(
                        RichText::new(if ffmpeg_ok {
                            "FFmpeg hazır · ses/video açık"
                        } else {
                            "FFmpeg yok · ses/video kapalı"
                        })
                        .size(9.5)
                        .color(if ffmpeg_ok {
                            p.success
                        } else {
                            p.warning
                        }),
                    );
                    ui.label(
                        RichText::new(format!("sürüm {}", update::current_version()))
                            .size(10.0)
                            .color(p.muted),
                    );
                });
            });
    }

    fn central(&mut self, ctx: &egui::Context, p: &Palette) {
        egui::CentralPanel::default()
            .frame(Frame::none().inner_margin(Margin::same(16.0)))
            .show(ctx, |ui| {
                if self.files.is_empty() {
                    self.empty_state(ui, p);
                } else {
                    self.file_list(ui, p);
                }
            });
    }

    fn empty_state(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let height = (ui.available_height() - 4.0).max(320.0);
        Frame::none()
            .fill(p.card)
            .stroke(Stroke::new(1.0_f32, p.border))
            .rounding(Rounding::same(20.0))
            .inner_margin(Margin::same(20.0))
            .show(ui, |ui| {
                ui.set_min_height(height);
                ui.vertical_centered(|ui| {
                    ui.add_space((height * 0.12).clamp(16.0, 80.0));
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(96.0), Sense::hover());
                    let painter = ui.painter();
                    let time = ui.ctx().input(|input| input.time) as f32;
                    let pulse = (time * 2.0).sin() * 0.5 + 0.5;
                    painter.circle_filled(rect.center(), 46.0, p.accent.gamma_multiply(0.14));
                    painter.circle_stroke(
                        rect.center(),
                        47.0 + pulse * 4.0,
                        Stroke::new(1.0_f32, p.accent.gamma_multiply(0.18 + 0.3 * pulse)),
                    );
                    painter.text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        "+",
                        FontId::proportional(44.0),
                        p.accent,
                    );

                    ui.add_space(16.0);
                    ui.label(
                        RichText::new("Dosyalarını buraya bırak")
                            .size(23.0)
                            .strong(),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "veya bilgisayarından seç. Her şey cihazında kalır,\n\
                             dönüşümler tüm çekirdeklerde paralel çalışır.",
                        )
                        .size(12.5)
                        .color(p.muted),
                    );
                    ui.add_space(18.0);
                    if theme::gradient_button(
                        ui,
                        "empty-pick",
                        "Bilgisayardan Dosya Seç",
                        p,
                        true,
                        248.0,
                    )
                    .clicked()
                    {
                        self.pick_files();
                    }
                    ui.add_space(6.0);
                    if ui
                        .add_sized([248.0, 32.0], ghost_button("Klasör Seç", p))
                        .clicked()
                    {
                        self.pick_folder();
                    }
                    ui.add_space(16.0);
                    ui.label(
                        RichText::new("Görsel · Belge · Veri · Ses/Video · Arşiv — 100+ biçim")
                            .size(10.5)
                            .color(p.muted),
                    );
                });
            });
    }

    fn file_list(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let (_, running, done, failed) = self.counts();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Dosyalar")
                    .size(17.0)
                    .family(crate::fonts::bold_family()),
            );
            ui.add_space(2.0);
            ui.label(
                RichText::new(format!("{} adet", self.files.len()))
                    .size(11.5)
                    .color(p.muted),
            );
            if done > 0 {
                ui.label(
                    RichText::new(format!("· {done} tamam"))
                        .size(11.5)
                        .color(p.success),
                );
            }
            if failed > 0 {
                ui.label(
                    RichText::new(format!("· {failed} hata"))
                        .size(11.5)
                        .color(p.error),
                );
            }
            if running > 0 {
                ui.label(
                    RichText::new(format!("· {running} çalışıyor"))
                        .size(11.5)
                        .color(p.accent),
                );
            }
            let incompatible = self
                .files
                .iter()
                .filter(|file| !formats::targets_for(&file.src_ext).contains(&self.target.as_str()))
                .count();
            if incompatible > 0 {
                ui.label(
                    RichText::new(format!("· {incompatible} dosya bu hedefe uygun değil"))
                        .size(11.5)
                        .color(p.warning),
                );
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(ghost_button("Listeyi temizle", p)).clicked() {
                    self.files.clear();
                }
                if ui.add(ghost_button("+ Dosya Ekle", p)).clicked() {
                    self.pick_files();
                }
                if let Some(dir) = self.last_output_dir.clone() {
                    if ui.add(ghost_button("Çıktıyı Aç", p)).clicked() {
                        engine::reveal(&dir);
                    }
                }
            });
        });

        ui.add_space(6.0);
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 46.0), Sense::click());
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let painter = ui.painter();
        painter.rect_filled(rect, Rounding::same(12.0), p.card);
        painter.rect_stroke(rect, Rounding::same(12.0), Stroke::new(1.0_f32, p.border));
        painter.text(
            rect.left_center() + Vec2::new(16.0, 0.0),
            Align2::LEFT_CENTER,
            "Dosya eklemek için sürükleyip bırakın ya da tıklayın",
            FontId::proportional(12.5),
            p.muted,
        );
        if response.clicked() {
            self.pick_files();
        }

        ui.add_space(8.0);
        let mut remove: Option<u64> = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for file in &self.files {
                    if let Some(id) = file_row(ui, p, file) {
                        remove = Some(id);
                    }
                    ui.add_space(6.0);
                }
            });
        if let Some(id) = remove {
            self.files.retain(|file| file.id != id);
            self.normalize_target();
        }
    }

    fn bottom_bar(&mut self, ctx: &egui::Context, p: &Palette) {
        let bar_height = if self.mode == Mode::Advanced {
            164.0
        } else {
            104.0
        };
        egui::TopBottomPanel::bottom("qconv-bottombar")
            .exact_height(bar_height)
            .frame(
                Frame::none()
                    .fill(p.panel)
                    .inner_margin(Margin::symmetric(18.0, 8.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Hedef biçim").size(11.5).color(p.muted));
                    let targets = self.available_targets();
                    egui::ComboBox::from_id_salt("qconv-target")
                        .selected_text(RichText::new(formats::label(&self.target)).strong())
                        .width(90.0)
                        .show_ui(ui, |ui| {
                            for target in &targets {
                                ui.selectable_value(
                                    &mut self.target,
                                    (*target).to_string(),
                                    formats::label(target),
                                );
                            }
                        });

                    if self.mode == Mode::Advanced {
                        ui.add_space(6.0);
                        if matches!(self.target.as_str(), "jpg" | "webp") {
                            ui.label(RichText::new("Kalite").size(11.5).color(p.muted));
                            ui.add(
                                egui::Slider::new(&mut self.settings.image_quality, 40..=100)
                                    .show_value(true),
                            );
                        }
                        if formats::IMAGE_TARGETS.contains(&self.target.as_str())
                            && self.target != "svg"
                        {
                            ui.label(RichText::new("Boyut").size(11.5).color(p.muted));
                            ui.add(
                                egui::DragValue::new(&mut self.settings.max_image_size)
                                    .speed(8.0)
                                    .range(0..=16384)
                                    .suffix(" px"),
                            )
                            .on_hover_text("0 = orijinal boyut (en uzun kenar)");
                        }
                        if formats::MEDIA_TARGETS.contains(&self.target.as_str())
                            && !matches!(self.target.as_str(), "png" | "jpg")
                        {
                            ui.label(RichText::new("Bit hızı").size(11.5).color(p.muted));
                            ui.add(
                                egui::Slider::new(&mut self.settings.audio_bitrate, 64..=320)
                                    .suffix(" kbps"),
                            );
                            if matches!(self.target.as_str(), "mp4" | "mkv" | "webm" | "mov") {
                                ui.label(RichText::new("CRF").size(11.5).color(p.muted));
                                ui.add(egui::Slider::new(&mut self.settings.video_crf, 12..=40));
                            }
                        }
                        if formats::ARCHIVE_TARGETS.contains(&self.target.as_str()) {
                            ui.label(RichText::new("Seviye").size(11.5).color(p.muted));
                            ui.add(egui::Slider::new(&mut self.settings.archive_level, 1..=9));
                            ui.checkbox(
                                &mut self.archive_extract,
                                RichText::new("Arşivi çıkar").size(11.0),
                            );
                        }
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let label = if self.in_flight > 0 {
                            "Dönüştür (devam)"
                        } else {
                            "Dönüştür"
                        };
                        if theme::gradient_button(
                            ui,
                            "convert",
                            label,
                            p,
                            !self.files.is_empty(),
                            176.0,
                        )
                        .clicked()
                        {
                            self.start_conversion();
                        }
                    });
                });

                if self.mode == Mode::Advanced {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui.add(ghost_button("Çıktı klasörü", p)).clicked() {
                            self.pick_output_dir();
                        }
                        if ui.add(ghost_button("Sıfırla", p)).clicked() {
                            self.out_dir = None;
                            self.settings.output_dir = None;
                            self.settings.save();
                        }
                        if let Some(dir) = self.out_dir.clone() {
                            if ui.add(ghost_button("Aç", p)).clicked() {
                                engine::reveal(&dir);
                            }
                        }
                        let dir_label = self
                            .out_dir
                            .as_ref()
                            .map(|dir| dir.display().to_string())
                            .unwrap_or_else(|| "kaynak dosyanın yanına".to_string());
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!(
                                    "Çıktı: {}",
                                    truncate_middle(&dir_label, 56)
                                ))
                                .size(10.5)
                                .color(p.muted),
                            )
                            .truncate(),
                        )
                        .on_hover_text(dir_label);
                    });
                }

                ui.add_space(8.0);
                let (ready, running, done, failed) = self.counts();
                ui.horizontal(|ui| {
                    let text = if self.in_flight > 0 {
                        format!("{running} işlem sürüyor · {done} tamamlandı")
                    } else if done + failed > 0 {
                        format!("{done} tamamlandı · {failed} hata")
                    } else {
                        format!("{ready} dosya hazır")
                    };
                    let width = (ui.available_width() - 250.0).max(120.0);
                    progress_bar(ui, p, self.shown_progress, width, Some(&text));
                    ui.checkbox(
                        &mut self.settings.overwrite,
                        RichText::new("Üzerine yaz").size(11.0),
                    );
                    ui.label(
                        RichText::new(format!("{} iş parçacığı", self.settings.worker_threads))
                            .size(10.5)
                            .color(p.muted),
                    )
                    .on_hover_text("Ayarlar > Performans bölümünden değiştirilebilir");
                });
            });
    }

    fn dialogs(&mut self, ctx: &egui::Context, p: &Palette) {
        self.settings_dialog(ctx, p);
        self.about_dialog(ctx, p);
        self.update_dialog(ctx, p);
    }

    fn settings_dialog(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.settings_open {
            return;
        }
        let mut open = true;
        egui::Window::new("Ayarlar")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(470.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(RichText::new("GÖRÜNÜM").size(10.5).strong().color(p.muted));
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.settings.dark_mode, "Koyu tema");
                    ui.add_space(10.0);
                    ui.label(RichText::new("Vurgu").size(11.0).color(p.muted));
                    for (key, r, g, b) in theme::ACCENTS {
                        let color = Color32::from_rgb(r, g, b);
                        let selected = self.settings.accent == key;
                        let (rect, response) =
                            ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                        if response.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        ui.painter().circle_filled(rect.center(), 8.0, color);
                        if selected {
                            ui.painter().circle_stroke(
                                rect.center(),
                                11.0,
                                Stroke::new(2.0_f32, p.text),
                            );
                        }
                        if response.clicked() {
                            self.settings.accent = key.to_string();
                        }
                    }
                });

                ui.add_space(8.0);
                ui.separator();
                ui.label(
                    RichText::new("PERFORMANS")
                        .size(10.5)
                        .strong()
                        .color(p.muted),
                );
                ui.add(
                    egui::Slider::new(&mut self.settings.worker_threads, 1..=16)
                        .text("Paralel iş parçacığı"),
                );
                ui.label(
                    RichText::new("Değişiklik, uygulama yeniden başlatılınca etkin olur.")
                        .size(10.0)
                        .color(p.muted),
                );

                ui.add_space(8.0);
                ui.separator();
                ui.label(RichText::new("ÇIKTI").size(10.5).strong().color(p.muted));
                ui.horizontal(|ui| {
                    let label = self
                        .settings
                        .output_dir
                        .clone()
                        .unwrap_or_else(|| "Kaynak dosyanın yanına".to_string());
                    ui.label(
                        RichText::new(truncate_middle(&label, 42))
                            .size(10.5)
                            .color(p.muted),
                    );
                    if ui.add(ghost_button("Klasör seç", p)).clicked() {
                        if let Some(dir) = rfd::FileDialog::new()
                            .set_title("Varsayılan çıktı klasörü")
                            .pick_folder()
                        {
                            self.settings.output_dir = Some(dir.display().to_string());
                            self.out_dir = Some(dir);
                        }
                    }
                });
                ui.checkbox(
                    &mut self.settings.overwrite,
                    "Mevcut dosyaların üzerine yaz (yedek adı üretme)",
                );

                ui.add_space(8.0);
                ui.separator();
                ui.label(
                    RichText::new("SES / VİDEO (FFMPEG)")
                        .size(10.5)
                        .strong()
                        .color(p.muted),
                );
                let ffmpeg_label = self.ffmpeg_label.clone();
                ui.label(
                    RichText::new(truncate_middle(&ffmpeg_label, 54))
                        .size(10.0)
                        .color(p.muted),
                );
                ui.horizontal(|ui| {
                    if ui.add(ghost_button("Otomatik bul", p)).clicked() {
                        let found = media_conv::find_ffmpeg(None);
                        match found {
                            Some(path) => {
                                self.settings.ffmpeg_path = Some(path.display().to_string());
                                self.ffmpeg_label = media_conv::version(&path)
                                    .unwrap_or_else(|| path.display().to_string());
                            }
                            None => {
                                self.settings.ffmpeg_path = None;
                                self.ffmpeg_label = "Bulunamadı (ses/video kapalı)".to_string();
                            }
                        }
                    }
                    if ui.add(ghost_button("Dosya seç", p)).clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .set_title("ffmpeg.exe seç")
                            .add_filter("ffmpeg", &["exe", ""])
                            .pick_file()
                        {
                            self.settings.ffmpeg_path = Some(path.display().to_string());
                            self.ffmpeg_label = media_conv::version(&path)
                                .unwrap_or_else(|| path.display().to_string());
                        }
                    }
                    if ui.add(ghost_button("Yolu temizle", p)).clicked() {
                        self.settings.ffmpeg_path = None;
                        self.ffmpeg_label = media_conv::find_ffmpeg(None)
                            .map(|path| {
                                media_conv::version(&path)
                                    .unwrap_or_else(|| path.display().to_string())
                            })
                            .unwrap_or_else(|| "Bulunamadı (ses/video kapalı)".to_string());
                    }
                });

                ui.add_space(8.0);
                ui.separator();
                ui.label(
                    RichText::new("GÜNCELLEME")
                        .size(10.5)
                        .strong()
                        .color(p.muted),
                );
                ui.checkbox(
                    &mut self.settings.check_updates,
                    "Açılışta yeni sürümü kontrol et",
                );
                ui.horizontal(|ui| {
                    if ui.add(ghost_button("Şimdi kontrol et", p)).clicked() {
                        self.start_update_check(ui.ctx().clone());
                        self.update_open = true;
                    }
                    ui.label(
                        RichText::new(format!("Mevcut sürüm: {}", update::current_version()))
                            .size(10.0)
                            .color(p.muted),
                    );
                });

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui
                        .add_sized([120.0, 32.0], accent_button("Kaydet", p))
                        .clicked()
                    {
                        self.settings.save();
                        self.settings_open = false;
                    }
                    if ui.add(ghost_button("Vazgeç", p)).clicked() {
                        self.settings_open = false;
                    }
                });
            });
        self.settings_open = open;
        if !open {
            self.settings.save();
        }
    }

    fn about_dialog(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.about_open {
            return;
        }
        let mut open = true;
        egui::Window::new("Hakkında")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(440.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    logo(ui, p);
                    ui.add_space(8.0);
                    ui.label(RichText::new(APP_NAME).size(20.0).strong());
                    ui.label(
                        RichText::new(format!("sürüm {} · MIT lisansı", update::current_version()))
                            .size(11.0)
                            .color(p.muted),
                    );
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(
                            "Hafif, hızlı ve tamamen yerel çalışan\ndosya & veri dönüştürücü.",
                        )
                        .size(12.5),
                    );
                    ui.label(
                        RichText::new("Rust + egui (GPU) · çok iş parçacıklı dönüşüm motoru")
                            .size(10.5)
                            .color(p.muted),
                    );
                    ui.add_space(8.0);
                    ui.hyperlink_to(
                        "github.com/Quotient52/Q-Converter",
                        "https://github.com/Quotient52/Q-Converter",
                    );
                    ui.add_space(10.0);
                    ui.separator();
                    ui.label(
                        RichText::new("KISAYOLLAR")
                            .size(10.0)
                            .strong()
                            .color(p.muted),
                    );
                    ui.label(
                        RichText::new(
                            "Ctrl+O  dosya ekle · Ctrl+Enter  dönüştür · Ctrl+,  ayarlar",
                        )
                        .size(10.5)
                        .color(p.muted),
                    );
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(
                            "Görsel: PNG JPG WEBP ICO TIFF BMP GIF SVG\n\
                             Belge: PDF DOCX TXT MD HTML · Veri: JSON YAML XML CSV XLSX\n\
                             Ses/Video: MP3 WAV FLAC MP4 MKV AVI GIF · Arşiv: ZIP TAR GZ",
                        )
                        .size(10.0)
                        .color(p.muted),
                    );
                });
            });
        self.about_open = open;
    }

    fn update_dialog(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.update_open {
            return;
        }
        let mut open = true;
        let mut download_request: Option<ReleaseInfo> = None;
        let mut install_path: Option<PathBuf> = None;
        let mut retry = false;

        egui::Window::new("Güncelleme")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(500.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| match &self.update {
                UpdateStatus::Idle | UpdateStatus::Checking => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("GitHub sürümleri kontrol ediliyor...");
                    });
                }
                UpdateStatus::UpToDate => {
                    ui.label(RichText::new("En son sürümü kullanıyorsunuz.").strong());
                    ui.label(
                        RichText::new(format!("Sürüm {}", update::current_version()))
                            .size(10.5)
                            .color(p.muted),
                    );
                }
                UpdateStatus::Available(info) => {
                    ui.label(
                        RichText::new(format!("Yeni sürüm hazır: {}", info.tag))
                            .size(16.0)
                            .strong()
                            .color(p.accent),
                    );
                    if !info.published_at.is_empty() {
                        ui.label(
                            RichText::new(format!("Yayın tarihi: {}", info.published_at))
                                .size(10.0)
                                .color(p.muted),
                        );
                    }
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical()
                        .max_height(190.0)
                        .show(ui, |ui| {
                            ui.label(RichText::new(&info.notes).size(11.5));
                        });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.add(accent_button("İndir ve Yükle", p)).clicked() {
                            download_request = Some(info.clone());
                        }
                        if ui.add(ghost_button("Sürüm sayfası", p)).clicked() {
                            open_url(&info.page_url);
                        }
                    });
                }
                UpdateStatus::Downloading(value) => {
                    ui.label(RichText::new("Kurulum dosyası indiriliyor...").strong());
                    ui.add(
                        egui::ProgressBar::new(*value)
                            .show_percentage()
                            .fill(p.accent),
                    );
                }
                UpdateStatus::Ready(path) => {
                    ui.label(RichText::new("Kurulum dosyası hazır.").strong());
                    ui.label(
                        RichText::new(path.display().to_string())
                            .size(10.0)
                            .color(p.muted),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add(accent_button("Yükle ve Yeniden Başlat", p))
                            .clicked()
                        {
                            install_path = Some(path.clone());
                        }
                        if ui.add(ghost_button("Klasörü aç", p)).clicked() {
                            engine::reveal(path);
                        }
                    });
                }
                UpdateStatus::Failed(error) => {
                    ui.label(
                        RichText::new("Güncelleme tamamlanamadı")
                            .strong()
                            .color(p.error),
                    );
                    ui.label(RichText::new(error).size(11.0).color(p.muted));
                    ui.add_space(6.0);
                    if ui.add(ghost_button("Yeniden dene", p)).clicked() {
                        retry = true;
                    }
                }
            });

        self.update_open = open;

        if retry {
            self.start_update_check(ctx.clone());
            self.update_open = true;
        }
        if let Some(info) = download_request {
            self.start_download(ctx.clone(), info);
        }
        if let Some(path) = install_path {
            match update::launch_installer(&path) {
                Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                Err(error) => self.notify(error, ToastKind::Error),
            }
        }
    }

    fn draw_toast(&mut self, ctx: &egui::Context, p: &Palette) {
        let expired = self
            .toast
            .as_ref()
            .map(|toast| toast.at.elapsed() > Duration::from_secs(4))
            .unwrap_or(false);
        if expired {
            self.toast = None;
        }
        let Some(toast) = self.toast.clone() else {
            return;
        };
        let color = match toast.kind {
            ToastKind::Success => p.success,
            ToastKind::Error => p.error,
            ToastKind::Info => p.accent,
        };
        // Fade in (160 ms), slide up, fade out near the end.
        let age = toast.at.elapsed().as_secs_f32();
        let fade_in = (age / 0.16).clamp(0.0, 1.0);
        let fade_out = ((4.0 - age) / 0.35).clamp(0.0, 1.0);
        let alpha = fade_in.min(fade_out);
        let slide = (1.0 - fade_in) * 12.0;
        let tint =
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), (alpha * 255.0) as u8);
        let background =
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), (alpha * 42.0) as u8);
        egui::Area::new(egui::Id::new("qconv-toast"))
            .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -132.0 + slide))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                Frame::none()
                    .fill(background)
                    .stroke(Stroke::new(1.0_f32, tint.gamma_multiply(0.6)))
                    .rounding(Rounding::same(11.0))
                    .inner_margin(Margin::symmetric(15.0, 10.0))
                    .show(ui, |ui| {
                        ui.label(RichText::new(&toast.text).size(12.0).color(tint));
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(120));
    }

    // ------------------------------------------------------------------
    // Native file dialogs
    // ------------------------------------------------------------------

    fn pick_files(&mut self) {
        let extensions = formats::all_input_extensions();
        let refs: Vec<&str> = extensions.iter().map(|ext| ext.as_str()).collect();
        let mut dialog = rfd::FileDialog::new()
            .set_title("Dönüştürülecek dosyaları seç")
            .add_filter("Desteklenen dosyalar", &refs)
            .add_filter("Tüm dosyalar", &["*"]);
        if let Some(dir) = self.last_dir() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(paths) = dialog.pick_files() {
            for path in paths {
                self.add_path(path);
            }
        }
    }

    fn pick_folder(&mut self) {
        let mut dialog = rfd::FileDialog::new().set_title("Dosya içeren klasörü seç");
        if let Some(dir) = self.last_dir() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(dir) = dialog.pick_folder() {
            self.add_path(dir);
        }
    }

    fn pick_output_dir(&mut self) {
        let mut dialog = rfd::FileDialog::new().set_title("Çıktı klasörünü seç");
        if let Some(dir) = &self.out_dir {
            dialog = dialog.set_directory(dir);
        }
        if let Some(dir) = dialog.pick_folder() {
            self.settings.output_dir = Some(dir.display().to_string());
            self.out_dir = Some(dir);
            self.settings.save();
        }
    }

    fn last_dir(&self) -> Option<PathBuf> {
        self.files
            .last()
            .and_then(|file| file.path.parent().map(|parent| parent.to_path_buf()))
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
            return;
        }
        let (open_files, convert, settings) = ctx.input(|input| {
            let command = input.modifiers.command;
            (
                command && input.key_pressed(egui::Key::O),
                command && input.key_pressed(egui::Key::Enter),
                command && input.key_pressed(egui::Key::Comma),
            )
        });
        if open_files {
            self.pick_files();
        }
        if convert && !self.files.is_empty() {
            self.start_conversion();
        }
        if settings {
            self.settings_open = true;
        }
    }
}

impl Drop for ConverterApp {
    fn drop(&mut self) {
        // Persist the last used quality/threads/theme even if the user closes
        // the window without pressing "Kaydet".
        self.settings.save();
    }
}

// ---------------------------------------------------------------------------
// Small reusable widgets
// ---------------------------------------------------------------------------

fn logo(ui: &mut egui::Ui, p: &Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(42.0), Sense::hover());
    let time = ui.ctx().input(|input| input.time) as f32;
    let pulse = (time * 1.6).sin() * 0.5 + 0.5;
    let painter = ui.painter();
    painter.rect_filled(
        rect.expand(2.0 + pulse * 1.5),
        Rounding::same(14.0),
        p.accent.gamma_multiply(0.06 + 0.05 * pulse),
    );
    painter.rect_filled(rect, Rounding::same(12.0), p.accent);
    let top = egui::Rect::from_min_size(rect.min, Vec2::new(rect.width(), rect.height() * 0.58));
    painter.rect_filled(top, Rounding::same(12.0), p.accent2.gamma_multiply(0.42));
    let highlight = egui::Rect::from_min_size(
        rect.min + Vec2::new(3.0, 3.0),
        Vec2::new(rect.width() - 6.0, rect.height() * 0.38),
    );
    painter.rect_filled(
        highlight,
        Rounding::same(9.0),
        Color32::from_white_alpha(24),
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        "Q",
        FontId::new(25.0, crate::fonts::bold_family()),
        p.on_accent,
    );
    ui.ctx().request_repaint_after(Duration::from_millis(60));
}

fn ghost_button(text: impl Into<String>, p: &Palette) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text.into()).size(12.5).color(p.text))
        .fill(p.card)
        .stroke(Stroke::new(1.0_f32, p.border))
        .rounding(Rounding::same(9.0))
}

fn accent_button(text: impl Into<String>, p: &Palette) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(text.into())
            .size(13.0)
            .strong()
            .color(p.on_accent),
    )
    .fill(p.accent)
    .stroke(Stroke::NONE)
    .rounding(Rounding::same(10.0))
}

fn category_color(p: &Palette, category: Category) -> Color32 {
    match category {
        Category::Image => p.accent,
        Category::Document => Color32::from_rgb(0xA5, 0x7B, 0xFF),
        Category::Data => p.success,
        Category::Media => Color32::from_rgb(0xF4, 0x5B, 0x7A),
        Category::Archive => p.warning,
    }
}

fn category_row(
    ui: &mut egui::Ui,
    p: &Palette,
    category: Category,
    selected: bool,
) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 46.0), Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let sel = ui.ctx().animate_bool_with_time(
        egui::Id::new(("qconv-cat-sel", category.tag())),
        selected,
        0.16,
    );
    let hover = ui.ctx().animate_bool_with_time(
        egui::Id::new(("qconv-cat-hover", category.tag())),
        response.hovered(),
        0.12,
    );

    let painter = ui.painter();
    if hover > 0.001 {
        painter.rect_filled(
            rect,
            Rounding::same(11.0),
            theme::lerp_color(Color32::TRANSPARENT, p.card_hover, hover),
        );
    }
    if sel > 0.001 {
        painter.rect_filled(
            rect,
            Rounding::same(11.0),
            p.accent.gamma_multiply(0.16 * sel),
        );
        painter.rect_stroke(
            rect,
            Rounding::same(11.0),
            Stroke::new(1.0_f32, p.accent.gamma_multiply(0.5 * sel)),
        );
    }

    let tile = egui::Rect::from_min_size(rect.min + Vec2::new(9.0, 11.0), Vec2::splat(24.0));
    let color = category_color(p, category);
    painter.rect_filled(
        tile,
        Rounding::same(7.0),
        color.gamma_multiply(0.18 + 0.12 * sel),
    );
    painter.text(
        tile.center(),
        Align2::CENTER_CENTER,
        category.tag(),
        FontId::new(8.5, crate::fonts::bold_family()),
        color,
    );

    painter.text(
        rect.min + Vec2::new(43.0, 8.0),
        Align2::LEFT_TOP,
        category.label(),
        FontId::new(13.0, crate::fonts::bold_family()),
        p.text,
    );
    painter.text(
        rect.min + Vec2::new(43.0, 26.0),
        Align2::LEFT_TOP,
        match category {
            Category::Image => "PNG · JPG · SVG · ICO",
            Category::Document => "PDF · Word · TXT · MD",
            Category::Data => "JSON · YAML · XML · Excel",
            Category::Media => "MP3 · MP4 · MKV · GIF",
            Category::Archive => "ZIP · TAR · GZ",
        },
        FontId::proportional(9.0),
        p.muted,
    );

    response
}

fn progress_bar(ui: &mut egui::Ui, p: &Palette, value: f32, width: f32, text: Option<&str>) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 20.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(10.0), p.card_hover);
    let fraction = value.clamp(0.0, 1.0);
    if fraction > 0.0 {
        let filled = egui::Rect::from_min_size(
            rect.min,
            Vec2::new((rect.width() * fraction).max(8.0), rect.height()),
        );
        painter.rect_filled(filled, Rounding::same(10.0), p.accent);
        let sheen =
            egui::Rect::from_min_size(filled.min, Vec2::new(filled.width(), filled.height() * 0.5));
        painter.rect_filled(sheen, Rounding::same(10.0), p.accent2.gamma_multiply(0.35));
    }
    painter.rect_stroke(rect, Rounding::same(10.0), Stroke::new(1.0_f32, p.border));
    if let Some(label) = text {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::new(10.5, crate::fonts::bold_family()),
            p.text,
        );
    }
}

fn file_row(ui: &mut egui::Ui, p: &Palette, file: &FileItem) -> Option<u64> {
    let mut remove: Option<u64> = None;
    let appear =
        ui.ctx()
            .animate_bool_with_time(egui::Id::new(("qconv-file-row", file.id)), true, 0.28);
    let fill =
        Color32::from_rgba_unmultiplied(p.card.r(), p.card.g(), p.card.b(), (appear * 255.0) as u8);
    Frame::none()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, p.border))
        .rounding(Rounding::same(12.0))
        .inner_margin(Margin::symmetric(12.0, 9.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                let color = category_color(p, file.category);
                let painter = ui.painter();
                painter.rect_filled(rect, Rounding::same(9.0), color.gamma_multiply(0.16));
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    formats::label(&file.src_ext),
                    FontId::proportional(9.0),
                    color,
                );

                ui.add_space(2.0);
                ui.vertical(|ui| {
                    let name = file
                        .path
                        .file_name()
                        .map(|name| name.to_string_lossy().to_string())
                        .unwrap_or_else(|| "dosya".to_string());
                    ui.add(egui::Label::new(RichText::new(name).size(13.0).strong()).truncate());
                    let folder = file
                        .path
                        .parent()
                        .map(|parent| parent.display().to_string())
                        .unwrap_or_default();
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!(
                                "{} · {}",
                                crate::engine::text_util::human_size(file.size),
                                truncate_middle(&folder, 52)
                            ))
                            .size(9.5)
                            .color(p.muted),
                        )
                        .truncate(),
                    );
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(ghost_button("Sil", p)).clicked() {
                        remove = Some(file.id);
                    }
                    match &file.status {
                        Status::Ready => {
                            ui.label(RichText::new("hazır").size(10.5).color(p.muted));
                        }
                        Status::Running(value) => {
                            let label = format!("{:.0}%", value * 100.0);
                            progress_bar(ui, p, *value, 110.0, Some(&label));
                        }
                        Status::Done { output, secs } => {
                            ui.label(
                                RichText::new(format!("tamam · {secs:.1} sn"))
                                    .size(10.5)
                                    .color(p.success),
                            );
                            if ui
                                .add(ghost_button("Aç", p))
                                .on_hover_text(output.display().to_string())
                                .clicked()
                            {
                                engine::reveal(output);
                            }
                        }
                        Status::Failed(error) => {
                            let short: String = if error.chars().count() > 34 {
                                format!("{}…", error.chars().take(34).collect::<String>())
                            } else {
                                error.clone()
                            };
                            ui.label(RichText::new(short).size(10.5).color(p.error))
                                .on_hover_text(error);
                        }
                    }
                });
            });
        });
    remove
}

fn truncate_middle(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max || max < 8 {
        return text.to_string();
    }
    let head: String = text.chars().take(max / 2 - 1).collect();
    let tail: String = text.chars().skip(count - (max / 2 - 1)).collect::<String>();
    format!("{head}…{tail}")
}

fn open_url(url: &str) {
    if url.is_empty() {
        return;
    }
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer").arg(url).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}
