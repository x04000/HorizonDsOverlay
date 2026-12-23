//! Instalador de Horizon dsOverlay.
//!
//! Un solo ejecutable con Horizon dentro. Instala para el usuario actual (sin administrador) en
//! `%LOCALAPPDATA%\Programs\Horizon dsOverlay`, crea los accesos directos y la entrada de
//! «Aplicaciones instaladas» de Windows. Si Horizon ya está instalado, ofrece actualizarlo o
//! desinstalarlo. Copiado en la carpeta como `uninstall.exe`, abre directamente la
//! desinstalación.
//!
//! Argumentos:
//! - `--lang <código>`: idioma (por defecto inglés).
//! - `--uninstall`: desinstalar (también si el ejecutable se llama `uninstall.exe`).
//! - `--update --pid <n> [--dir ruta]`: lo lanza Horizon para actualizarse: espera a que ese
//!   proceso se cierre, instala encima y vuelve a abrir Horizon.
//! - `--silent [--dir ruta] [--no-desktop]` instala sin ventana; con `--uninstall` desinstala
//!   (`--wipe` borra también los ajustes). Devuelve 0 si todo va bien.

#![windows_subsystem = "windows"]

mod sys;
mod text;

use eframe::egui::{self, pos2, vec2, Align, Color32, CornerRadius, FontData, FontFamily, FontId, Key, Layout, Margin, RichText, Sense, Stroke, TextureHandle, Ui};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use text::Lang;

const APP: &str = "Horizon dsOverlay";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const AUTHOR: &str = "x04000";
const KOFI_URL: &str = "https://ko-fi.com/x04000";
const REPO_URL: &str = "https://github.com/x04000/HorizonDsOverlay";
const EXE: &str = "HorizonDsOverlay.exe";
const UNINSTALLER: &str = "uninstall.exe";
/// Título de la ventana (para encontrarla y redondear sus esquinas).
const WINDOW_TITLE: &str = "Horizon dsOverlay Setup";

static PAYLOAD: &[u8] = include_bytes!(env!("HZ_PAYLOAD"));
static LOGO_PNG: &[u8] = include_bytes!("../../assets/horizon.png");

// Los colores del panel de Horizon, para que el instalador sea la misma pieza.
const BG: Color32 = Color32::from_rgb(0x0A, 0x0E, 0x18);
const CARD: Color32 = Color32::from_rgb(0x12, 0x18, 0x27);
const CARD_HI: Color32 = Color32::from_rgb(0x1A, 0x22, 0x36);
const BORDER: Color32 = Color32::from_rgb(0x22, 0x2C, 0x45);
const TEXT: Color32 = Color32::from_rgb(0xE6, 0xEB, 0xF5);
const MUTED: Color32 = Color32::from_rgb(0x95, 0xA2, 0xBC);
const ACCENT: Color32 = Color32::from_rgb(0x1F, 0xC8, 0xFF);
const ON_ACCENT: Color32 = Color32::from_rgb(0x04, 0x12, 0x1E);
const OK: Color32 = Color32::from_rgb(0x3D, 0xD6, 0x8C);
const ERR: Color32 = Color32::from_rgb(0xF2, 0x5C, 0x70);
const WARN: Color32 = Color32::from_rgb(0xF2, 0xB5, 0x44);

const ICON_CLOSE: &str = "\u{E8BB}";
const ICON_CHECK: &str = "\u{E73E}";
const ICON_FOLDER: &str = "\u{E8B7}";
const ICON_HEART: &str = "\u{EB51}";
const ICON_WARNING: &str = "\u{E7BA}";
const ICON_GLOBE: &str = "\u{E774}";

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Install,
    Uninstall,
    Update,
}

#[derive(Clone, PartialEq)]
enum Page {
    Welcome,
    Working,
    Done,
    Failed(String),
    ConfirmUninstall,
    Uninstalled,
    Updated,
}

/// Lo que comparte el hilo que instala con la ventana.
#[derive(Default)]
struct Job {
    progress: f32,
    step: String,
    result: Option<Result<(), String>>,
}

struct Args(Vec<String>);

impl Args {
    fn has(&self, a: &str) -> bool {
        self.0.iter().any(|x| x == a)
    }

    fn value(&self, a: &str) -> Option<&str> {
        self.0.iter().position(|x| x == a).and_then(|i| self.0.get(i + 1)).map(|s| s.as_str())
    }
}

/// Abierto como `uninstall.exe` (el desinstalador copiado junto a Horizon).
fn named_uninstaller() -> bool {
    std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case(UNINSTALLER))).unwrap_or(false)
}

fn main() {
    let args = Args(std::env::args().skip(1).collect());
    // Inglés salvo que se pida otro (Horizon pasa el suyo al actualizar).
    let env_lang = std::env::var("HZ_SETUP_LANG").ok();
    let lang = args.value("--lang").or(env_lang.as_deref()).and_then(Lang::from_code).unwrap_or(Lang::En);
    let mode = if args.has("--uninstall") || named_uninstaller() {
        Mode::Uninstall
    } else if args.has("--update") {
        Mode::Update
    } else {
        Mode::Install
    };
    let given_dir = args.value("--dir").map(PathBuf::from);
    let pid = args.value("--pid").and_then(|p| p.parse::<u32>().ok());

    if args.has("--silent") {
        let job = Arc::new(Mutex::new(Job::default()));
        let res = match mode {
            Mode::Uninstall => {
                let dir = sys::installed_dir().or_else(own_dir).unwrap_or_else(default_dir);
                let res = uninstall_all(&dir, args.has("--wipe"), lang, &job);
                if res.is_ok() {
                    sys::delete_after_exit(&dir);
                }
                res
            }
            _ => {
                if let Some(pid) = pid {
                    sys::wait_for_exit(pid, Duration::from_secs(20));
                }
                let dir = given_dir.or_else(sys::installed_dir).unwrap_or_else(default_dir);
                install(&dir, !args.has("--no-desktop"), lang, &job)
            }
        };
        if let Err(e) = &res {
            eprintln!("{e}");
        }
        std::process::exit(if res.is_ok() { 0 } else { 1 });
    }

    let logo = decode_png(LOGO_PNG);
    let icon = logo.as_ref().map(|(w, h, rgba)| egui::IconData { rgba: rgba.clone(), width: *w as u32, height: *h as u32 });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(WINDOW_TITLE)
        .with_inner_size([600.0, 440.0])
        .with_resizable(false)
        .with_maximize_button(false)
        .with_decorations(false);
    if let Some(icon) = icon {
        viewport = viewport.with_icon(Arc::new(icon));
    }
    // Solo para capturas: HZ_SETUP_PREVIEW=welcome|installed|working|done|failed|uninstall|
    // uninstalled|updated abre esa página fuera de la pantalla y sin quitar el foco. No instala nada.
    let preview = std::env::var("HZ_SETUP_PREVIEW").ok();
    if preview.is_some() {
        viewport = viewport.with_position([-4000.0, -4000.0]).with_active(false);
    }
    let options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    let _ = eframe::run_native(
        WINDOW_TITLE,
        options,
        Box::new(move |cc| {
            set_fonts(&cc.egui_ctx, lang);
            setup_style(&cc.egui_ctx);
            let mut app = Setup::new(&cc.egui_ctx, lang, mode, given_dir, logo);
            match preview.as_deref() {
                Some(p) => app.preview(p),
                None if mode == Mode::Update => app.start_update(pid),
                None => {}
            }
            Ok(Box::new(app))
        }),
    );
}

fn default_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\"));
    base.join("Programs").join(APP)
}

/// La carpeta del propio ejecutable cuando es el desinstalador copiado junto a Horizon.
fn own_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.to_path_buf();
    dir.join(EXE).exists().then_some(dir)
}

struct Setup {
    lang: Lang,
    mode: Mode,
    page: Page,
    dir: String,
    desktop: bool,
    launch: bool,
    wipe: bool,
    /// Versión ya instalada (si la hay): se ofrece actualizar o desinstalar.
    installed: Option<String>,
    job: Option<Arc<Mutex<Job>>>,
    logo: Option<TextureHandle>,
    styled: u8,
    /// Actualización terminada: cuándo cerrar solo y abrir Horizon.
    close_at: Option<Instant>,
}

impl Setup {
    fn new(ctx: &egui::Context, lang: Lang, mode: Mode, given_dir: Option<PathBuf>, logo: Option<(usize, usize, Vec<u8>)>) -> Self {
        let logo = logo.map(|(w, h, rgba)| ctx.load_texture("logo", egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba), egui::TextureOptions::LINEAR));
        let own = if mode == Mode::Uninstall { own_dir() } else { None };
        let dir = given_dir.or(own).or_else(sys::installed_dir).unwrap_or_else(default_dir);
        Self {
            lang,
            mode,
            page: if mode == Mode::Uninstall { Page::ConfirmUninstall } else { Page::Welcome },
            dir: dir.display().to_string(),
            // Al actualizar se respeta lo que había: solo si ya tenía acceso en el escritorio.
            desktop: mode != Mode::Update || sys::desktop_link().is_some_and(|p| p.exists()),
            launch: true,
            wipe: false,
            installed: sys::installed_version(),
            job: None,
            logo,
            styled: 0,
            close_at: None,
        }
    }

    fn preview(&mut self, page: &str) {
        self.page = match page {
            "installed" => {
                self.installed = Some("0.9.0".into());
                Page::Welcome
            }
            "working" => {
                let job = Job { progress: 0.62, step: self.lang.t("Copying Horizon…").into(), result: None };
                self.job = Some(Arc::new(Mutex::new(job)));
                Page::Working
            }
            "done" => Page::Done,
            "failed" => Page::Failed(running_msg(self.lang)),
            "uninstall" => {
                self.mode = Mode::Uninstall;
                Page::ConfirmUninstall
            }
            "uninstalled" => {
                self.mode = Mode::Uninstall;
                Page::Uninstalled
            }
            "updated" => {
                self.mode = Mode::Update;
                Page::Updated
            }
            // Como en un equipo sin Horizon, aunque este lo tenga instalado.
            _ => {
                self.installed = None;
                Page::Welcome
            }
        };
    }

    fn start(&mut self) {
        let job = Arc::new(Mutex::new(Job::default()));
        self.job = Some(job.clone());
        self.page = Page::Working;
        let (dir, desktop, wipe, lang, mode) = (PathBuf::from(self.dir.trim()), self.desktop, self.wipe, self.lang, self.mode);
        std::thread::spawn(move || {
            let res = if mode == Mode::Uninstall { uninstall_all(&dir, wipe, lang, &job) } else { install(&dir, desktop, lang, &job) };
            job.lock().unwrap().result = Some(res);
        });
    }

    /// Lanzado por Horizon: espera a que se cierre y luego instala encima.
    fn start_update(&mut self, pid: Option<u32>) {
        let job = Arc::new(Mutex::new(Job::default()));
        self.job = Some(job.clone());
        self.page = Page::Working;
        let (dir, desktop, lang) = (PathBuf::from(self.dir.trim()), self.desktop, self.lang);
        std::thread::spawn(move || {
            set_step(&job, 0.0, lang.t("Waiting for Horizon to close…"));
            if let Some(pid) = pid {
                sys::wait_for_exit(pid, Duration::from_secs(20));
            }
            // Windows tarda un instante en soltar el ejecutable tras cerrarse.
            let mut res = install(&dir, desktop, lang, &job);
            for _ in 0..10 {
                if res.is_ok() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(500));
                res = install(&dir, desktop, lang, &job);
            }
            job.lock().unwrap().result = Some(res);
        });
    }

    /// Abierto como desinstalador (por `uninstall.exe` o `--uninstall`), no desde el instalador.
    fn launched_as_uninstaller(&self) -> bool {
        named_uninstaller() || std::env::args().any(|a| a == "--uninstall")
    }
}

impl eframe::App for Setup {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        egui::Rgba::from(BG).to_array()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // La ventana no existe hasta el primer fotograma: se reintenta unas veces.
        if self.styled < 10 && !sys::round_corners(WINDOW_TITLE) {
            self.styled += 1;
        } else {
            self.styled = 10;
        }

        // Fin del trabajo en segundo plano.
        if let Some(job) = &self.job {
            let done = job.lock().unwrap().result.take();
            match done {
                Some(Ok(())) => {
                    self.page = match self.mode {
                        Mode::Uninstall => Page::Uninstalled,
                        Mode::Update => {
                            self.close_at = Some(Instant::now() + Duration::from_millis(1800));
                            Page::Updated
                        }
                        Mode::Install => Page::Done,
                    };
                    self.installed = sys::installed_version();
                    self.job = None;
                }
                Some(Err(e)) => {
                    self.page = Page::Failed(e);
                    self.job = None;
                }
                None => ctx.request_repaint_after(Duration::from_millis(30)),
            }
        }
        if let Some(at) = self.close_at {
            if Instant::now() >= at {
                self.close_at = None;
                self.finish(ctx);
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }

        let busy = self.page == Page::Working;
        if !busy && ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.finish(ctx);
        }

        egui::TopBottomPanel::top("title").exact_height(40.0).frame(egui::Frame::new().fill(BG)).show(ctx, |ui| self.title_bar(ui, busy));
        egui::TopBottomPanel::bottom("actions").frame(egui::Frame::new().fill(CARD).inner_margin(Margin::symmetric(28, 14))).show(ctx, |ui| self.actions(ui));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(Margin { left: 32, right: 32, top: 6, bottom: 16 })).show(ctx, |ui| {
            self.header(ui);
            ui.add_space(20.0);
            self.body(ui);
        });
    }
}

impl Setup {
    fn finish(&mut self, ctx: &egui::Context) {
        let open = (self.page == Page::Done && self.launch) || self.page == Page::Updated;
        if open {
            let dir = PathBuf::from(self.dir.trim());
            let _ = std::process::Command::new(dir.join(EXE)).current_dir(&dir).spawn();
        }
        if self.page == Page::Uninstalled {
            sys::delete_after_exit(&PathBuf::from(self.dir.trim()));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn title_bar(&mut self, ui: &mut Ui, busy: bool) {
        let rect = ui.max_rect();
        let l = self.lang;
        // Toda la barra arrastra la ventana, salvo el idioma y el botón de cerrar.
        let drag = ui.interact(rect, ui.id().with("drag"), Sense::click_and_drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        let title = match self.mode {
            Mode::Install => l.t("Setup"),
            Mode::Uninstall => l.t("Uninstall"),
            Mode::Update => l.t("Updating"),
        };
        ui.painter().text(pos2(rect.left() + 16.0, rect.center().y), egui::Align2::LEFT_CENTER, format!("{APP} · {title}"), FontId::proportional(12.5), MUTED);

        // Idioma del instalador (y, en una instalación nueva, de Horizon).
        let combo_rect = egui::Rect::from_min_size(pos2(rect.right() - 46.0 - 156.0, rect.top() + 6.0), vec2(150.0, rect.height() - 12.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(combo_rect).layout(Layout::right_to_left(Align::Center)), |ui| {
            ui.add_enabled_ui(!busy, |ui| {
                let mut chosen = self.lang;
                let combo = egui::ComboBox::from_id_salt("lang").width(112.0).selected_text(RichText::new(self.lang.native()).size(12.5)).show_ui(ui, |ui| {
                    for lang in Lang::ALL {
                        ui.selectable_value(&mut chosen, lang, lang.native());
                    }
                });
                combo.response.on_hover_text(l.t("Language")).on_hover_cursor(egui::CursorIcon::PointingHand);
                ui.label(RichText::new(ICON_GLOBE).font(icon_font(13.0)).color(MUTED));
                if chosen != self.lang {
                    self.lang = chosen;
                    set_fonts(ui.ctx(), chosen);
                }
            });
        });

        let close = egui::Rect::from_min_size(pos2(rect.right() - 46.0, rect.top()), vec2(46.0, rect.height()));
        let resp = ui.interact(close, ui.id().with("close"), Sense::click()).on_hover_text(l.t("Close"));
        let enabled = !busy;
        if resp.hovered() && enabled {
            ui.painter().rect_filled(close, 0.0, ERR);
        }
        let color = if !enabled { MUTED.gamma_multiply(0.4) } else if resp.hovered() { Color32::WHITE } else { TEXT };
        ui.painter().text(close.center(), egui::Align2::CENTER_CENTER, ICON_CLOSE, icon_font(11.0), color);
        if enabled {
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.clicked() {
                self.finish(ui.ctx());
            }
        }
    }

    fn header(&self, ui: &mut Ui) {
        let l = self.lang;
        ui.horizontal(|ui| {
            if let Some(t) = &self.logo {
                ui.add(egui::Image::new((t.id(), vec2(60.0, 60.0))).alt_text("Horizon"));
                ui.add_space(12.0);
            }
            ui.vertical(|ui| {
                ui.add_space(6.0);
                ui.label(RichText::new(APP).family(semibold()).size(24.0).color(TEXT));
                ui.label(RichText::new(l.f("Version {} · developed by {}", &[VERSION, AUTHOR])).size(13.0).color(MUTED));
            });
        });
        ui.add_space(14.0);
        horizon_line(ui);
    }

    fn body(&mut self, ui: &mut Ui) {
        let l = self.lang;
        match self.page.clone() {
            Page::Welcome => {
                ui.label(RichText::new(l.t("Adds features to Discord without touching the client.")).size(14.0).color(TEXT));
                if let Some(v) = &self.installed {
                    ui.add_space(6.0);
                    ui.label(RichText::new(l.f("Version {} is installed. Your settings are kept.", &[v])).size(13.0).color(ACCENT));
                }
                ui.add_space(16.0);
                ui.label(RichText::new(l.t("Install folder")).size(13.0).color(MUTED));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let w = ui.available_width() - 118.0;
                    let edit = ui.add(egui::TextEdit::singleline(&mut self.dir).desired_width(w).margin(Margin::symmetric(8, 7)).font(FontId::proportional(13.5)));
                    edit.on_hover_text(l.t("Install folder"));
                    if secondary(ui, Some(ICON_FOLDER), l.t("Browse…")).clicked() {
                        if let Some(p) = sys::pick_folder() {
                            let mut p = PathBuf::from(p);
                            // Se elige la carpeta de dentro de la que va Horizon.
                            if p.file_name().is_none_or(|n| n != APP) {
                                p = p.join(APP);
                            }
                            self.dir = p.display().to_string();
                        }
                    }
                });
                ui.add_space(12.0);
                ui.checkbox(&mut self.desktop, RichText::new(l.t("Create a desktop shortcut")).size(13.5).color(TEXT));
                ui.add_space(2.0);
                ui.label(RichText::new(l.t("The Start menu shortcut is always created.")).size(12.5).color(MUTED));
            }
            Page::Working => {
                let (p, step) = self.job.as_ref().map(|j| {
                    let j = j.lock().unwrap();
                    (j.progress, j.step.clone())
                }).unwrap_or((1.0, String::new()));
                ui.add_space(18.0);
                ui.label(RichText::new(step).size(14.0).color(TEXT));
                ui.add_space(10.0);
                ui.add(egui::ProgressBar::new(p).desired_height(6.0).fill(ACCENT).corner_radius(3.0));
            }
            Page::Done => {
                result_title(ui, ICON_CHECK, OK, l.t("Horizon dsOverlay is installed"));
                ui.add_space(8.0);
                ui.label(RichText::new(l.t("You will find it in the Start menu. While Horizon runs, Ctrl+Shift+P opens its panel; it also lives in the tray, next to the clock.")).size(13.5).color(TEXT));
                ui.add_space(14.0);
                ui.checkbox(&mut self.launch, RichText::new(l.t("Open Horizon when closing the installer")).size(13.5).color(TEXT));
                ui.add_space(14.0);
                kofi_line(ui, l);
            }
            Page::Updated => {
                result_title(ui, ICON_CHECK, OK, &l.f("Horizon dsOverlay is now on version {}", &[VERSION]));
                ui.add_space(8.0);
                ui.label(RichText::new(l.t("Horizon opens again by itself in a moment.")).size(13.5).color(TEXT));
            }
            Page::Failed(e) => {
                result_title(ui, ICON_WARNING, WARN, l.t("It could not finish"));
                ui.add_space(8.0);
                ui.label(RichText::new(e).size(13.5).color(TEXT));
            }
            Page::ConfirmUninstall => {
                ui.label(RichText::new(l.t("This removes the program, its shortcuts, its «Installed apps» entry and the start with Windows. Discord is not touched.")).size(14.0).color(TEXT));
                ui.add_space(6.0);
                ui.label(RichText::new(l.f("Folder: {}", &[&self.dir])).size(12.5).color(MUTED));
                ui.add_space(14.0);
                ui.checkbox(&mut self.wipe, RichText::new(l.t("Also delete my settings, the message log and the history")).size(13.5).color(TEXT));
                ui.add_space(2.0);
                ui.label(RichText::new(sys::data_dir().display().to_string()).size(12.5).color(MUTED));
            }
            Page::Uninstalled => {
                result_title(ui, ICON_CHECK, OK, l.t("Horizon dsOverlay has been uninstalled"));
                ui.add_space(8.0);
                let note = if self.wipe { l.t("Your settings were deleted too.") } else { l.t("Your settings stay in their folder in case you install it again.") };
                ui.label(RichText::new(note).size(13.5).color(TEXT));
                ui.add_space(14.0);
                kofi_line(ui, l);
            }
        }
    }

    fn actions(&mut self, ui: &mut Ui) {
        let l = self.lang;
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            // A la izquierda, si ya está instalado: desinstalar desde el propio instalador.
            if self.page == Page::Welcome && self.installed.is_some() && secondary(ui, None, l.t("Uninstall")).clicked() {
                self.mode = Mode::Uninstall;
                self.page = Page::ConfirmUninstall;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| match self.page.clone() {
                Page::Welcome => {
                    let label = match &self.installed {
                        Some(v) if v == VERSION => l.t("Reinstall"),
                        Some(_) => l.t("Update"),
                        None => l.t("Install"),
                    };
                    let ok = !self.dir.trim().is_empty() && Path::new(self.dir.trim()).is_absolute();
                    let go = primary(ui, ok, ACCENT, ON_ACCENT, label);
                    let enter = ok && ctx.input(|i| i.key_pressed(Key::Enter)) && !ctx.wants_keyboard_input();
                    if go.clicked() || enter {
                        self.mode = Mode::Install;
                        self.start();
                    }
                    if secondary(ui, None, l.t("Cancel")).clicked() {
                        self.finish(&ctx);
                    }
                    if !ok {
                        ui.label(RichText::new(l.t("Type a full path, like C:\\Programs")).size(12.5).color(WARN));
                    }
                }
                Page::Working => {}
                Page::Done | Page::Uninstalled | Page::Updated => {
                    if primary(ui, true, ACCENT, ON_ACCENT, l.t("Finish")).clicked() {
                        self.finish(&ctx);
                    }
                }
                Page::Failed(_) => {
                    if primary(ui, true, ACCENT, ON_ACCENT, l.t("Try again")).clicked() {
                        if self.mode == Mode::Update {
                            self.start_update(None);
                        } else {
                            self.start();
                        }
                    }
                    if secondary(ui, None, l.t("Close")).clicked() {
                        self.finish(&ctx);
                    }
                }
                Page::ConfirmUninstall => {
                    if primary(ui, true, ERR, Color32::from_rgb(0x1E, 0x05, 0x0A), l.t("Uninstall")).clicked() {
                        self.start();
                    }
                    if secondary(ui, None, l.t("Cancel")).clicked() {
                        // Abierto como desinstalador: cancelar cierra. Desde el instalador: vuelve.
                        if self.launched_as_uninstaller() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        } else {
                            self.mode = Mode::Install;
                            self.page = Page::Welcome;
                        }
                    }
                }
            });
        });
    }
}

fn result_title(ui: &mut Ui, icon: &str, color: Color32, text: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(icon).font(icon_font(20.0)).color(color));
        ui.label(RichText::new(text).family(semibold()).size(17.0).color(TEXT));
    });
}

/// Línea de horizonte bajo la cabecera: el acento que se apaga hacia la derecha, como el
/// rombo de Horizon sobre la línea del panel.
fn horizon_line(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    let mut mesh = egui::Mesh::default();
    let fade = Color32::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), 0);
    mesh.colored_vertex(rect.left_top(), ACCENT);
    mesh.colored_vertex(rect.right_top(), fade);
    mesh.colored_vertex(rect.right_bottom(), fade);
    mesh.colored_vertex(rect.left_bottom(), ACCENT);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(egui::Shape::mesh(mesh));
}

fn kofi_line(ui: &mut Ui, l: Lang) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(l.t("Horizon is free. If it helps you, you can support it:")).size(13.0).color(MUTED));
        if secondary(ui, Some(ICON_HEART), l.t("Support on Ko-fi")).clicked() {
            sys::open_url(KOFI_URL);
        }
        if ui.link(RichText::new("GitHub").size(13.0).color(ACCENT)).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            sys::open_url(REPO_URL);
        }
    });
}

fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

fn icon_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icons".into()))
}

fn button_text(glyph: Option<&str>, text: &str, color: Color32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    if let Some(g) = glyph {
        job.append(g, 0.0, egui::TextFormat { font_id: icon_font(13.0), color, valign: Align::Center, ..Default::default() });
        job.append("  ", 0.0, egui::TextFormat { font_id: FontId::proportional(13.5), color, ..Default::default() });
    }
    job.append(text, 0.0, egui::TextFormat { font_id: FontId::new(14.0, semibold()), color, valign: Align::Center, ..Default::default() });
    job
}

fn primary(ui: &mut Ui, enabled: bool, fill: Color32, on: Color32, text: &str) -> egui::Response {
    let b = egui::Button::new(button_text(None, text, on)).fill(fill).stroke(Stroke::NONE).min_size(vec2(124.0, 36.0)).corner_radius(CornerRadius::same(6));
    let r = ui.add_enabled(enabled, b);
    if enabled {
        r.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        r.on_hover_cursor(egui::CursorIcon::NotAllowed)
    }
}

fn secondary(ui: &mut Ui, glyph: Option<&str>, text: &str) -> egui::Response {
    let b = egui::Button::new(button_text(glyph, text, TEXT)).fill(CARD_HI).stroke(Stroke::new(1.0, BORDER)).min_size(vec2(0.0, 36.0)).corner_radius(CornerRadius::same(6));
    ui.add(b).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Fuentes de Windows: Segoe UI y sus iconos, más las de japonés, coreano y chino. La del
/// idioma elegido va primero, porque comparten caracteres con formas distintas; la de chino
/// (unos 19 MB) solo se carga con el chino elegido.
fn set_fonts(ctx: &egui::Context, lang: Lang) {
    let mut fonts = egui::FontDefinitions::default();
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let add = |fonts: &mut egui::FontDefinitions, key: &str, file: &str| -> bool {
        match std::fs::read(Path::new(&windir).join("Fonts").join(file)) {
            Ok(b) => {
                fonts.font_data.insert(key.into(), Arc::new(FontData::from_owned(b)));
                true
            }
            Err(_) => false,
        }
    };
    let segoe = add(&mut fonts, "segoe", "segoeui.ttf");
    let semi = add(&mut fonts, "segoe-semibold", "seguisb.ttf");
    let icons = add(&mut fonts, "fluent", "SegoeIcons.ttf") || add(&mut fonts, "fluent", "segmdl2.ttf");
    let cjk = add(&mut fonts, "cjk", "msgothic.ttc");
    let korean = add(&mut fonts, "korean", "malgun.ttf");
    let chinese = lang == Lang::Zh && add(&mut fonts, "chinese", "msyh.ttc");
    let east: &[(bool, &str)] = match lang {
        Lang::Zh => &[(chinese, "chinese"), (cjk, "cjk"), (korean, "korean")],
        Lang::Ko => &[(korean, "korean"), (cjk, "cjk")],
        _ => &[(cjk, "cjk"), (korean, "korean")],
    };
    let fallbacks: Vec<String> = east.iter().filter(|(ok, _)| *ok).map(|(_, k)| k.to_string()).collect();

    let prop = fonts.families.entry(FontFamily::Proportional).or_default();
    if segoe {
        prop.insert(0, "segoe".into());
    }
    prop.extend(fallbacks);
    let base = prop.clone();
    let mut semi_family = vec![if semi { "segoe-semibold".to_string() } else { base.first().cloned().unwrap_or_default() }];
    semi_family.extend(base.iter().cloned());
    fonts.families.insert(semibold(), semi_family);
    let mut icon_family = if icons { vec!["fluent".to_string()] } else { Vec::new() };
    icon_family.extend(base);
    fonts.families.insert(FontFamily::Name("icons".into()), icon_family);
    ctx.set_fonts(fonts);
}

fn setup_style(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = vec2(8.0, 6.0);
    style.spacing.button_padding = vec2(14.0, 6.0);
    style.spacing.interact_size.y = 24.0;
    let v = &mut style.visuals;
    *v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.window_stroke = Stroke::new(1.0, BORDER);
    v.extreme_bg_color = Color32::from_rgb(0x07, 0x0A, 0x12);
    v.selection.bg_fill = ACCENT.gamma_multiply(0.45);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.hyperlink_color = ACCENT;
    for (w, fill, stroke) in [
        (&mut v.widgets.inactive, CARD_HI, BORDER),
        (&mut v.widgets.hovered, Color32::from_rgb(0x24, 0x2E, 0x46), ACCENT.gamma_multiply(0.7)),
        (&mut v.widgets.active, Color32::from_rgb(0x2C, 0x38, 0x55), ACCENT),
        (&mut v.widgets.open, CARD_HI, BORDER),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = Stroke::new(1.0, stroke);
        w.fg_stroke = Stroke::new(1.5, TEXT);
        // Pequeño: las casillas siguen siendo cuadradas (los botones llevan el suyo).
        w.corner_radius = CornerRadius::same(3);
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.hovered.expansion = 1.0;
    ctx.set_style(style);
}

fn decode_png(bytes: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());
    (info.color_type == png::ColorType::Rgba).then_some((info.width as usize, info.height as usize, buf))
}

fn set_step(job: &Arc<Mutex<Job>>, progress: f32, step: &str) {
    let mut j = job.lock().unwrap();
    j.progress = progress;
    j.step = step.to_string();
}

/// Error de Windows al escribir o borrar un ejecutable que está abierto.
fn in_use(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(5) | Some(32))
}

fn running_msg(l: Lang) -> String {
    l.t("Horizon is running. Close it from the tray (right-click its icon, «Quit») and press Try again.").to_string()
}

fn install(dir: &Path, desktop: bool, l: Lang, job: &Arc<Mutex<Job>>) -> Result<(), String> {
    use std::io::Write;
    if !dir.is_absolute() {
        return Err(l.t("The folder must be a full path.").into());
    }
    let write_err = |p: &Path, e: &dyn std::fmt::Display| l.f("Could not write {}: {}", &[&p.display().to_string(), &e.to_string()]);
    set_step(job, 0.02, l.t("Preparing the folder…"));
    std::fs::create_dir_all(dir).map_err(|e| write_err(dir, &e))?;

    set_step(job, 0.05, l.t("Copying Horizon…"));
    let exe = dir.join(EXE);
    let mut f = std::fs::File::create(&exe).map_err(|e| if in_use(&e) { running_msg(l) } else { write_err(&exe, &e) })?;
    let chunk = 512 * 1024;
    for (i, part) in PAYLOAD.chunks(chunk).enumerate() {
        f.write_all(part).map_err(|e| write_err(&exe, &e))?;
        let done = ((i + 1) * chunk).min(PAYLOAD.len()) as f32 / PAYLOAD.len() as f32;
        set_step(job, 0.05 + 0.75 * done, l.t("Copying Horizon…"));
    }
    drop(f);

    // El propio instalador se queda como desinstalador (salvo que ya sea él).
    let uninst = dir.join(UNINSTALLER);
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    if me.canonicalize().ok() != uninst.canonicalize().ok() {
        std::fs::copy(&me, &uninst).map_err(|e| write_err(&uninst, &e))?;
    }

    set_step(job, 0.85, l.t("Creating the shortcuts…"));
    let desc = l.t("Features for Discord without touching the client");
    if let Some(p) = sys::start_menu_link() {
        sys::make_link(&p, &exe, dir, desc).map_err(|e| l.f("Could not create the shortcut: {}", &[&e.to_string()]))?;
    }
    if desktop {
        if let Some(p) = sys::desktop_link() {
            sys::make_link(&p, &exe, dir, desc).map_err(|e| l.f("Could not create the shortcut: {}", &[&e.to_string()]))?;
        }
    }

    set_step(job, 0.95, l.t("Registering with Windows…"));
    sys::register(dir, &exe, &uninst, VERSION, AUTHOR, REPO_URL, (PAYLOAD.len() / 1024) as u32).map_err(|e| l.f("Could not register it in Windows: {}", &[&e]))?;

    // Primera instalación: Horizon arranca en el idioma elegido aquí. Si ya hay ajustes, no se tocan.
    let config = sys::data_dir().join("config.json");
    if !config.exists() {
        let _ = std::fs::create_dir_all(sys::data_dir());
        let _ = std::fs::write(&config, format!("{{\"lang\":\"{}\"}}", l.code()));
    }
    set_step(job, 1.0, l.t("Done"));
    Ok(())
}

fn uninstall_all(dir: &Path, wipe: bool, l: Lang, job: &Arc<Mutex<Job>>) -> Result<(), String> {
    let delete_err = |p: &Path, e: &dyn std::fmt::Display| l.f("Could not delete {}: {}", &[&p.display().to_string(), &e.to_string()]);
    set_step(job, 0.1, l.t("Removing Horizon…"));
    let exe = dir.join(EXE);
    if exe.exists() {
        std::fs::remove_file(&exe).map_err(|e| if in_use(&e) { running_msg(l) } else { delete_err(&exe, &e) })?;
    }
    set_step(job, 0.4, l.t("Removing the shortcuts…"));
    for p in [sys::start_menu_link(), sys::desktop_link()].into_iter().flatten() {
        let _ = std::fs::remove_file(p);
    }
    set_step(job, 0.6, l.t("Removing the Windows entries…"));
    sys::unregister(dir);
    if wipe {
        set_step(job, 0.8, l.t("Deleting your settings…"));
        let data = sys::data_dir();
        if data.exists() {
            std::fs::remove_dir_all(&data).map_err(|e| delete_err(&data, &e))?;
        }
    }
    // Si no es el desinstalador de esa carpeta (que se borra al cerrar), se quita ya.
    let uninst = dir.join(UNINSTALLER);
    let me = std::env::current_exe().ok().and_then(|p| p.canonicalize().ok());
    if uninst.exists() && me != uninst.canonicalize().ok() {
        let _ = std::fs::remove_file(&uninst);
        let _ = std::fs::remove_dir(dir);
    }
    set_step(job, 1.0, l.t("Done"));
    Ok(())
}
