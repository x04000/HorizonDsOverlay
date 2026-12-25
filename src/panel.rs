//! Panel de control de Horizon dsOverlay.
//!
//! Organización: cada página responde a una pregunta.
//! - Inicio: ¿qué está funcionando y qué me falta?
//! - Registro / Amigos / Canales ocultos: lo que se ha detectado.
//! - Overlay: qué se pinta encima de Discord.
//! - Detección: de dónde salen los datos y qué se avisa.
//! - Aplicación de Discord: el asistente que activa voz, Rich Presence y comandos.
//! - Rich Presence / Comandos: el uso de esa aplicación.
//! - Utilidades y Ajustes.

mod notch_page;
mod game_page;
mod calls_page;
mod stats_page;
mod messages_page;
mod focus_page;
mod guide;
mod emoji_text;

use crate::bot;
use crate::clipboard::fix_url;
use crate::config::{data_dir, Reminder, Snippet, APP_NAME};
use crate::dcache::{EventKind, LogKind};
use crate::devapp::{self, AppInfo, BotInfo};
use crate::state::{ServiceStatus, SharedRef, ToastKind};
use crate::theme::{self, card, ic, muted, section, semibold, toggle_row, accent, col_border, col_card_hi, col_err, col_muted, col_ok, col_sidebar, col_text, col_warn};
use crate::util;
use crate::win;
use base64::Engine;
use eframe::egui::{self, pos2, vec2, Color32, CornerRadius, Margin, Rect, RichText, Stroke, Ui, ViewportCommand};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab {
    Home,
    Log,
    Friends,
    Hidden,
    Plugins,
    Look,
    Overlay,
    Notch,
    Detect,
    App,
    Presence,
    Game,
    Commands,
    Emojis,
    Utils,
    Settings,
    Calls,
    Stats,
    Messages,
}

/// Vista previa de la isla (página «Isla»).
struct NotchPreview {
    notch: crate::notch::Notch,
    mode: crate::notch::Mode,
}

/// Estado de la pestaña «Emojis y stickers».
#[derive(Default)]
struct EmojiTab {
    /// Servidor de origen elegido.
    source: Option<u64>,
    source_search: String,
    asked: Option<u64>,
    /// Emojis y stickers marcados (por id).
    picked: std::collections::HashSet<u64>,
    filter: String,
    /// Servidores del bot: None sin pedir; Some(Err) si falló.
    bot_guilds: Arc<Mutex<Option<Result<Vec<(u64, String, bool)>, String>>>>,
    dest: Option<u64>,
    job: Arc<Mutex<EmojiJob>>,
}

/// Descarga o copia en marcha (o la última que terminó).
#[derive(Default)]
struct EmojiJob {
    running: bool,
    /// «Descargando» o «Copiando».
    what: &'static str,
    total: usize,
    done: usize,
    ok: usize,
    errors: Vec<String>,
    folder: Option<std::path::PathBuf>,
    /// Se paró antes de acabar (p. ej. el servidor no tiene más huecos de emoji).
    stopped: Option<String>,
}

/// Nombre válido como archivo de Windows (y no vacío).
fn file_safe(s: &str) -> String {
    let t: String = s.chars().map(|c| if r#"<>:"/\|?*"#.contains(c) || c.is_control() { '_' } else { c }).collect();
    let t = t.trim().trim_end_matches('.').to_string();
    if t.is_empty() {
        tr!("sin nombre").into()
    } else {
        t
    }
}

/// (grupo, pestañas). El grupo vacío no lleva título. Cada pestaña: (pestaña, icono, nombre,
/// ayuda de una línea; sale al pasar el ratón y la usa el buscador).
const NAV: [(&str, &[(Tab, &str, &str, &str)]); 6] = [
    ("", &[(Tab::Home, ic::HOME, trk!("Inicio"), trk!("Resumen, accesos rápidos y tu perfil"))]),
    (
        trk!("Actividad"),
        &[
            (Tab::Messages, ic::MESSAGE, trk!("Mensajes"), trk!("Tus menciones y un buscador de mensajes")),
            (Tab::Log, ic::HISTORY, trk!("Registro"), trk!("Mensajes borrados y editados, y cambios de amigos")),
            (Tab::Friends, ic::PEOPLE, trk!("Amigos"), trk!("Desde cuándo sois amigos y quién se fue")),
            (Tab::Hidden, ic::LOCK, trk!("Canales ocultos"), trk!("Canales que no puedes ver y quién habla en ellos")),
            (Tab::Calls, ic::PHONE, trk!("Llamadas"), trk!("Con quién estuviste en llamada y cuánto tiempo")),
            (Tab::Stats, ic::CHART, trk!("Estadísticas"), trk!("Tu actividad por días, servidores y personas")),
        ],
    ),
    (
        trk!("Personalizar"),
        &[
            (Tab::Plugins, ic::PUZZLE, trk!("Plugins"), trk!("Funciones extra que se encienden una a una")),
            (Tab::Look, ic::PALETTE, trk!("Apariencia"), trk!("Temas, marco, cursor y efectos sobre Discord")),
            (Tab::Overlay, ic::MONITOR, trk!("Overlay y widgets"), trk!("Widgets encima de Discord y avisos")),
            (Tab::Notch, ic::NOTCH, trk!("Isla"), trk!("La isla de arriba: música, llamada y avisos")),
        ],
    ),
    (
        trk!("Herramientas"),
        &[
            (Tab::Commands, ic::COMMAND, trk!("Comandos"), trk!("Comandos de barra para usar en cualquier chat")),
            (Tab::Emojis, ic::EMOJI, trk!("Emojis y stickers"), trk!("Descargar o copiar emojis de un servidor")),
            (Tab::Utils, ic::WRENCH, trk!("Utilidades"), trk!("Traductor, recordatorios, snippets y más")),
        ],
    ),
    (
        trk!("Avanzado"),
        &[
            (Tab::App, ic::KEY, trk!("Aplicación de Discord"), trk!("Tu aplicación de Discord para el bot y la presencia")),
            (Tab::Presence, ic::GAME, "Rich Presence", trk!("Lo que sale en tu perfil como actividad")),
            (Tab::Game, ic::CONSOLE, trk!("Juego simulado"), trk!("Enseñar en el perfil un juego que no estás jugando")),
            (Tab::Detect, ic::PULSE, trk!("Detección"), trk!("Cómo lee Horizon la ventana de Discord")),
        ],
    ),
    ("", &[(Tab::Settings, ic::SETTINGS, trk!("Ajustes"), trk!("Idioma, arranque, actualizaciones y atajos"))]),
];

/// Bordes para cambiar el tamaño de la ventana (sin la barra de Windows no hay marco del que
/// tirar): 6 px en cada lado y algo más en las esquinas, con su cursor.
fn resize_edges(ctx: &egui::Context) {
    use egui::viewport::ResizeDirection as D;
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
        return;
    }
    let screen = ctx.screen_rect();
    let Some(p) = ctx.input(|i| i.pointer.hover_pos()) else { return };
    let (e, c) = (6.0, 12.0);
    let (l, r, t, b) = (p.x - screen.left(), screen.right() - p.x, p.y - screen.top(), screen.bottom() - p.y);
    let dir = match () {
        _ if t < c && l < c => Some((D::NorthWest, egui::CursorIcon::ResizeNorthWest)),
        _ if t < c && r < c => Some((D::NorthEast, egui::CursorIcon::ResizeNorthEast)),
        _ if b < c && l < c => Some((D::SouthWest, egui::CursorIcon::ResizeSouthWest)),
        _ if b < c && r < c => Some((D::SouthEast, egui::CursorIcon::ResizeSouthEast)),
        _ if l < e => Some((D::West, egui::CursorIcon::ResizeWest)),
        _ if r < e => Some((D::East, egui::CursorIcon::ResizeEast)),
        _ if t < e => Some((D::North, egui::CursorIcon::ResizeNorth)),
        _ if b < e => Some((D::South, egui::CursorIcon::ResizeSouth)),
        _ => None,
    };
    if let Some((d, cursor)) = dir {
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(d));
        }
    }
}

fn all_tabs() -> Vec<Tab> {
    NAV.iter().flat_map(|(_, t)| t.iter().map(|x| x.0)).collect()
}

/// (icono, nombre, ayuda) de una pestaña.
fn tab_info(tab: Tab) -> (&'static str, &'static str, &'static str) {
    NAV.iter().flat_map(|(_, t)| t.iter()).find(|x| x.0 == tab).map(|x| (x.1, x.2, x.3)).unwrap_or((ic::HOME, "", ""))
}

#[derive(Clone, Default, PartialEq)]
enum Check<T> {
    #[default]
    Idle,
    Running,
    Ok(T),
    Err(String),
}

#[derive(Default)]
struct Wizard {
    app: Check<AppInfo>,
    secret: Check<()>,
    bot: Check<BotInfo>,
    install: Check<()>,
}

pub struct Panel {
    /// La X de la barra de título propia: `main` cierra el panel al verlo.
    pub close_requested: bool,
    tab: Tab,
    tab_changed: Instant,
    nav_rects: Vec<(Tab, egui::Rect)>,
    logo: Option<egui::TextureHandle>,
    rt: tokio::runtime::Handle,
    copied: Option<(String, Instant)>,
    // Registro / amigos / ocultos
    log_filter: usize,
    log_search: String,
    /// Entradas del registro marcadas para borrar.
    log_sel: std::collections::HashSet<crate::dcache::LogKey>,
    /// Borrado pendiente de confirmar.
    log_confirm: Option<PendingDelete>,
    debug_confirm: bool,
    friends_view: usize,
    friend_search: String,
    friend_sort: usize,
    hidden_search: String,
    /// 0: ocultos ahora, 1: registro de canales.
    hidden_view: usize,
    hidden_asked: bool,
    // Filtro de sitios del registro de mensajes
    place_search: String,
    places_asked: bool,
    emoji: EmojiTab,
    // Plugins
    plugin_search: String,
    plugin_filter: usize,
    plugin_open: Option<&'static str>,
    /// Imagen elegida en el diálogo de archivos (lo rellena su hilo).
    picked_icon: Arc<Mutex<Option<String>>>,
    /// Imagen elegida para el icono de la isla.
    picked_notch_icon: Arc<Mutex<Option<String>>>,
    notch_preview: NotchPreview,
    game: game_page::GameUi,
    /// Cursor elegido en el diálogo: (papel, copia en la carpeta de Horizon o el error).
    picked_cursor: Arc<Mutex<Option<(usize, Result<String, String>)>>>,
    cursor_err: Option<String>,
    /// Vistas previas de los cursores, por ruta (`None`: no se pudo dibujar).
    cursor_tex: std::collections::HashMap<String, Option<egui::TextureHandle>>,
    /// Iconos de servidores y avatares (lista de sitios del registro).
    icons: crate::avatars::Avatars,
    /// Tu perfil (inicio): banner, avatar, efecto… en grande, y cuándo se leyó.
    profile_imgs: crate::avatars::Avatars,
    profile: Arc<Mutex<ProfileSlot>>,
    /// Reproducción del efecto de perfil.
    fx: EffectPlay,
    name_fonts: crate::namefont::NameFonts,
    /// Imágenes de las vistas previas del registro.
    embed_imgs: crate::avatars::Avatars,
    /// Todas las insignias a la vista (si no, 6 y «+N»).
    badges_open: bool,
    /// Vista previa de los efectos del cuadro de mensaje (Apariencia): cuándo empezó.
    fx_preview: Option<Instant>,
    /// Estela de la vista previa de Apariencia: posiciones del ratón encima de ella.
    trail_preview: std::collections::VecDeque<(egui::Pos2, Instant)>,
    // Asistente
    wiz: Arc<Mutex<Wizard>>,
    wiz_open: Option<u8>,
    wiz_started: bool,
    id_input: String,
    secret_input: String,
    token_input: String,
    // Utilidades
    utils_tab: usize,
    ts_input: String,
    fx_input: String,
    fx_out: String,
    calc_input: String,
    tr_input: String,
    tr_output: Arc<Mutex<Check<String>>>,
    link_test: String,
    rem_when: String,
    rem_text: String,
    /// Buscador de ajustes (Ctrl+K).
    palette: guide::Palette,
    /// Caja de «Avisos por palabras».
    word_input: String,
    /// Buscador de zonas de «Hora en el mundo».
    zone_search: String,
    /// Pestaña «Mensajes»: 0 menciones, 1 buscar.
    msg_view: usize,
    /// Buscar: texto, de quién y dónde.
    msg_query: [String; 3],
    /// Últimos resultados: (consulta, cuándo, resultados, coincidencias, mensajes en el índice).
    msg_cache: Option<([String; 3], Instant, Vec<crate::inbox::Msg>, usize, usize)>,
    /// Menciones sin leer al abrir la pestaña (se marcan como leídas al entrar).
    msg_unread: Option<std::collections::HashSet<(u64, u64)>>,
    /// Paso de la guía de la primera vez (None: cerrada).
    guide_step: Option<usize>,
    /// Confirmación de borrar el historial de llamadas o las estadísticas.
    confirm_clear: Option<(&'static str, Instant)>,
}

fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

impl Panel {
    pub fn new(rt: tokio::runtime::Handle) -> Self {
        // Solo en depuración: HZ_TAB=n abre directamente la pestaña n (para capturas).
        let tab = if cfg!(debug_assertions) {
            std::env::var("HZ_TAB").ok().and_then(|v| v.parse::<usize>().ok()).and_then(|i| all_tabs().get(i).copied()).unwrap_or(Tab::Home)
        } else {
            Tab::Home
        };
        Self {
            close_requested: false,
            tab,
            tab_changed: Instant::now(),
            nav_rects: Vec::new(),
            logo: None,
            rt: rt.clone(),
            copied: None,
            log_filter: 0,
            log_search: String::new(),
            log_sel: Default::default(),
            // Solo depuración: HZ_LOG_CONFIRM=1 abre la confirmación de borrar la entrada más
            // reciente del registro (capturas).
            log_confirm: None,
            debug_confirm: cfg!(debug_assertions) && std::env::var_os("HZ_LOG_CONFIRM").is_some(),
            friends_view: 0,
            friend_search: String::new(),
            friend_sort: 0,
            hidden_search: String::new(),
            // Solo en depuración: HZ_HIDDEN_VIEW abre el registro (para capturas).
            hidden_view: usize::from(cfg!(debug_assertions) && std::env::var_os("HZ_HIDDEN_VIEW").is_some()),
            hidden_asked: false,
            place_search: String::new(),
            places_asked: false,
            emoji: EmojiTab::default(),
            // Solo depuración: HZ_PLUGIN_SEARCH=<texto> rellena el buscador (capturas).
            plugin_search: if cfg!(debug_assertions) { std::env::var("HZ_PLUGIN_SEARCH").unwrap_or_default() } else { String::new() },
            plugin_filter: 0,
            // Solo depuración: HZ_PLUGIN_OPEN=<id> abre los ajustes de ese plugin (capturas).
            plugin_open: if cfg!(debug_assertions) {
                std::env::var("HZ_PLUGIN_OPEN").ok().and_then(|v| ["hidden", "peek", "logger", "animate", "tools", "narrator", "boost", "words", "links"].into_iter().find(|id| *id == v))
            } else {
                None
            },
            picked_icon: Arc::default(),
            picked_notch_icon: Arc::default(),
            notch_preview: NotchPreview::new(rt.clone()),
            game: Default::default(),
            picked_cursor: Arc::default(),
            cursor_err: None,
            cursor_tex: Default::default(),
            icons: crate::avatars::Avatars::new(rt.clone()),
            profile_imgs: {
                emoji_text::init(rt.clone());
                crate::avatars::Avatars::with_side(rt.clone(), 640)
            },
            profile: Arc::default(),
            fx: EffectPlay { armed: true, ..Default::default() },
            badges_open: false,
            fx_preview: None,
            trail_preview: Default::default(),
            name_fonts: crate::namefont::NameFonts::new(rt.clone()),
            embed_imgs: crate::avatars::Avatars::with_side(rt.clone(), 720),
            wiz: Arc::default(),
            wiz_open: None,
            wiz_started: false,
            id_input: String::new(),
            secret_input: String::new(),
            token_input: String::new(),
            utils_tab: 0,
            ts_input: tr!("mañana 18:00").into(),
            fx_input: String::new(),
            fx_out: String::new(),
            calc_input: String::new(),
            tr_input: String::new(),
            tr_output: Arc::new(Mutex::new(Check::Idle)),
            link_test: String::new(),
            rem_when: String::new(),
            rem_text: String::new(),
            palette: guide::Palette::default(),
            word_input: String::new(),
            zone_search: String::new(),
            msg_view: 0,
            msg_query: Default::default(),
            msg_cache: None,
            msg_unread: None,
            guide_step: None,
            confirm_clear: None,
        }
    }

    fn go(&mut self, tab: Tab) {
        if self.tab != tab {
            if self.tab == Tab::Messages {
                self.msg_unread = None;
            }
            self.tab = tab;
            self.tab_changed = Instant::now();
        }
    }

    fn copy_btn(&mut self, ui: &mut Ui, key: &str, text: &str) {
        let recent = self.copied.as_ref().is_some_and(|(k, t)| k == key && t.elapsed().as_secs_f32() < 1.5);
        let (glyph, label, col) = if recent { (ic::CHECK, tr!("Copiado"), col_ok()) } else { (ic::COPY, tr!("Copiar"), col_text()) };
        if ui.add(egui::Button::new(theme::icon_text(glyph, label, 13.0, col)).small()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            ui.ctx().copy_text(text.to_string());
            self.copied = Some((key.to_string(), Instant::now()));
        }
        if recent {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, shared: &SharedRef) {
        if self.logo.is_none() {
            let img = egui::ColorImage::from_rgba_unmultiplied([128, 128], theme::ICON_128);
            self.logo = Some(ctx.load_texture("horizon-logo", img, egui::TextureOptions::LINEAR));
        }
        self.title_bar(ctx);
        resize_edges(ctx);
        egui::SidePanel::left("nav")
            .exact_width(232.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(col_sidebar()).inner_margin(Margin { left: 12, right: 12, top: 16, bottom: 12 }).stroke(Stroke::new(1.0, col_border())))
            .show(ctx, |ui| self.sidebar(ui, shared));

        egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::col_bg()).inner_margin(Margin::symmetric(32, 24))).show(ctx, |ui| {
            // Al cambiar de pestaña el contenido entra con un fundido y un desplazamiento
            // corto: confirma que la página ha cambiado sin hacer esperar.
            let dur = theme::anim(0.26);
            let t = if dur == 0.0 { 1.0 } else { ease_out(self.tab_changed.elapsed().as_secs_f32() / dur) };
            if t < 1.0 {
                ctx.request_repaint();
            }
            ui.set_opacity(t);
            let mut area = egui::ScrollArea::vertical().id_salt(self.tab as u8).auto_shrink([false, false]);
            // Solo depuración: HZ_SCROLL=<px> fija el desplazamiento (capturas de partes bajas).
            if let Some(y) = cfg!(debug_assertions).then(|| std::env::var("HZ_SCROLL").ok().and_then(|v| v.parse::<f32>().ok())).flatten() {
                area = area.vertical_scroll_offset(y);
            }
            area.show(ui, |ui| {
                ui.add_space((1.0 - t) * 14.0);
                ui.set_max_width(ui.available_width().min(780.0));
                match self.tab {
                    Tab::Home => self.home(ui, shared),
                    Tab::Log => self.log(ui, shared),
                    Tab::Friends => self.friends(ui, shared),
                    Tab::Hidden => self.hidden(ui, shared),
                    Tab::Plugins => self.plugins(ui, shared),
                    Tab::Overlay => self.overlay(ui, shared),
                    Tab::Notch => self.notch_page(ui, shared),
                    Tab::Look => self.look(ui, shared),
                    Tab::Detect => self.detect(ui, shared),
                    Tab::App => self.app(ui, shared),
                    Tab::Presence => self.presence(ui, shared),
                    Tab::Game => self.game_page(ui, shared),
                    Tab::Commands => self.commands(ui, shared),
                    Tab::Utils => self.utils(ui, shared),
                    Tab::Emojis => self.emojis(ui, shared),
                    Tab::Settings => self.settings(ui, shared),
                    Tab::Calls => self.calls_page(ui, shared),
                    Tab::Stats => self.stats_page(ui, shared),
                    Tab::Messages => self.messages_page(ui, shared),
                }
                self.confirm_delete_ui(ui.ctx(), shared);
                ui.add_space(28.0);
            });
        });
        self.palette_ui(ctx);
        self.guide_ui(ctx, shared);
    }

    /// Barra de título propia (la ventana va sin la de Windows): marca y sección a la
    /// izquierda, zona para arrastrar (doble clic: maximizar) y los tres botones de ventana.
    fn title_bar(&mut self, ctx: &egui::Context) {
        const H: f32 = 34.0;
        const BTN_W: f32 = 46.0;
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let section = NAV.iter().flat_map(|(_, t)| t.iter()).find(|t| t.0 == self.tab).map_or("", |t| crate::i18n::tr(t.2));
        egui::TopBottomPanel::top("titlebar")
            .exact_height(H)
            .frame(egui::Frame::new().fill(col_sidebar()).stroke(Stroke::new(1.0, col_border())))
            .show(ctx, |ui| {
                let bar = ui.max_rect();
                let p = ui.painter();
                // Zona de arrastre: todo lo que no son botones (se registra primero para que los
                // botones queden encima y reciban sus clics).
                let drag = ui.interact(Rect::from_min_max(bar.min, pos2(bar.right() - BTN_W * 3.0, bar.bottom())), ui.id().with("drag"), egui::Sense::click_and_drag());
                if drag.drag_started_by(egui::PointerButton::Primary) {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }
                if drag.double_clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
                }
                // El logo, el nombre y la sección abierta (la marca va solo aquí, no repetida
                // en la barra lateral).
                if let Some(t) = &self.logo {
                    let r = Rect::from_center_size(pos2(bar.left() + 24.0, bar.center().y), vec2(20.0, 20.0));
                    p.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                let mut x = bar.left() + 42.0;
                for (text, font, color) in [
                    ("Horizon".to_string(), egui::FontId::new(13.5, egui::FontFamily::Name("semibold".into())), col_text()),
                    ("dsOverlay".to_string(), egui::FontId::proportional(13.0), col_muted()),
                    (if section.is_empty() { String::new() } else { format!("/   {section}") }, egui::FontId::proportional(13.0), col_muted()),
                ] {
                    let g = p.layout_no_wrap(text, font, color);
                    let w = g.size().x;
                    p.galley(pos2(x, bar.center().y - g.size().y / 2.0), g, color);
                    x += w + 6.0;
                }
                // Botones: minimizar, maximizar/restaurar, cerrar (cierra el panel; la app sigue
                // en la bandeja, igual que con la X de Windows).
                let buttons: [(&str, &str, u8); 3] = [
                    (ic::WIN_MIN, tr!("Minimizar"), 0),
                    (if maximized { ic::WIN_RESTORE } else { ic::WIN_MAX }, if maximized { tr!("Restaurar") } else { tr!("Maximizar") }, 1),
                    (ic::WIN_CLOSE, tr!("Cerrar el panel (sigue en la bandeja)"), 2),
                ];
                for (i, (glyph, label, action)) in buttons.into_iter().enumerate() {
                    let r = Rect::from_min_size(pos2(bar.right() - BTN_W * (3 - i) as f32, bar.top()), vec2(BTN_W, H));
                    let resp = ui.interact(r, ui.id().with(("winbtn", action)), egui::Sense::click()).on_hover_text(label);
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
                    let close = action == 2;
                    let hot = resp.hovered() || resp.has_focus();
                    // Cerrar se pone rojo al pasar por encima, como en Windows: es la acción que
                    // quita la ventana y conviene que se distinga.
                    let fill = match (close, hot, resp.is_pointer_button_down_on()) {
                        (true, true, _) => Color32::from_rgb(0xC4, 0x2B, 0x1C),
                        (false, true, true) => col_border(),
                        (false, true, false) => col_card_hi(),
                        _ => Color32::TRANSPARENT,
                    };
                    ui.painter().rect_filled(r, 0.0, fill);
                    let fg = if close && hot { Color32::WHITE } else if hot { col_text() } else { col_muted() };
                    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, glyph, theme::icon_font(10.0), fg);
                    if resp.has_focus() {
                        ui.painter().rect_stroke(r.shrink(2.0), 4.0, Stroke::new(1.5, accent()), egui::StrokeKind::Inside);
                    }
                    if resp.clicked() {
                        match action {
                            0 => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
                            1 => ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized)),
                            _ => self.close_requested = true,
                        }
                    }
                }
            });
    }

    fn sidebar(&mut self, ui: &mut Ui, shared: &SharedRef) {
        // El estado de Discord va fijo abajo; las pestañas se desplazan si no caben (ventana baja).
        let mut open_settings = false;
        egui::TopBottomPanel::bottom("nav-foot").frame(egui::Frame::new().inner_margin(Margin { left: 0, right: 0, top: 8, bottom: 0 })).show_separator_line(false).show_inside(ui, |ui| {
            // Versión nueva: un clic actualiza y lleva a Ajustes, donde se ve el progreso.
            let state = shared.rt().update.clone();
            if let crate::update::UpdateState::Available { version, .. } = &state {
                let one_click = crate::update::can_self_update(&state);
                let (label, hint) = if one_click {
                    (tr!("Actualizar a {}", version), tr!("Descarga la versión nueva, la pone en su sitio y vuelve a abrir Horizon"))
                } else {
                    (tr!("Actualización {}", version), tr!("Ver en Ajustes"))
                };
                let text = theme::icon_text(ic::DOWNLOAD, &label, 12.5, accent());
                let r = ui.add(egui::Label::new(text).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(hint);
                if r.clicked() {
                    if one_click {
                        shared.rt().update_req = Some(crate::update::UpdateReq::Install);
                    }
                    open_settings = true;
                }
                ui.add_space(4.0);
            }
            let d = shared.rt().discord;
            let (txt, col) = if !d.found {
                (tr!("Discord no está abierto"), col_warn())
            } else if d.minimized {
                (tr!("Discord minimizado"), col_muted())
            } else {
                (tr!("Discord a la vista"), col_ok())
            };
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(8.0, 14.0), egui::Sense::hover());
                ui.painter().circle_filled(r.center(), 3.5, col);
                ui.label(RichText::new(txt).color(col).size(12.5));
            });
        });
        self.search_button(ui);
        ui.add_space(6.0);
        egui::ScrollArea::vertical().id_salt("nav-scroll").auto_shrink([false, false]).show(ui, |ui| self.nav_list(ui));
        if open_settings {
            self.tab = Tab::Settings;
        }
    }

    fn nav_list(&mut self, ui: &mut Ui) {
        // Marca de la pestaña activa: fondo suave + rombo de la marca que se desliza.
        if let Some((_, target)) = self.nav_rects.iter().find(|(t, _)| *t == self.tab).copied() {
            let y = ui.ctx().animate_value_with_time(egui::Id::new("nav-sel-y"), target.top(), theme::anim(0.22));
            let r = egui::Rect::from_min_size(pos2(target.left(), y), target.size());
            ui.painter().rect_filled(r, 7.0, theme::accent_soft());
            theme::diamond(ui.painter(), pos2(r.left() + 9.0, r.center().y), 4.0, 1.0);
        }
        let mut rects = Vec::new();
        for (group, tabs) in NAV {
            if !group.is_empty() {
                ui.add_space(8.0);
                ui.label(muted(crate::i18n::tr(group)).size(12.0));
            } else if !rects.is_empty() {
                ui.add_space(8.0);
            }
            for (tab, glyph, name, help) in tabs.iter() {
                let name = &crate::i18n::tr(name);
                let selected = self.tab == *tab;
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), egui::Sense::click());
                rects.push((*tab, rect));
                let h = ui.ctx().animate_bool_with_time(resp.id, resp.hovered() && !selected, theme::anim(0.15));
                if h > 0.0 {
                    ui.painter().rect_filled(rect, 7.0, col_card_hi().gamma_multiply(h));
                }
                let color = if selected { theme::col_strong() } else { theme::lerp(col_muted(), col_text(), h) };
                let icon_col = if selected { accent() } else { color };
                ui.painter().text(rect.min + vec2(26.0, 16.0), egui::Align2::LEFT_CENTER, *glyph, theme::icon_font(15.0), icon_col);
                let font = if selected { egui::FontId::new(14.5, egui::FontFamily::Name("semibold".into())) } else { egui::FontId::proportional(14.5) };
                // Una línea; si no cabe (idiomas con nombres largos), acaba en «…».
                let mut job = egui::text::LayoutJob::single_section(name.to_string(), egui::TextFormat::simple(font, color));
                job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 58.0);
                let galley = ui.fonts(|f| f.layout_job(job));
                ui.painter().galley(rect.min + vec2(52.0, 16.0 - galley.size().y / 2.0), galley, color);
                // Menciones sin leer: un número a la derecha.
                if *tab == Tab::Messages && self.msg_unread.is_none() {
                    let n = crate::inbox::unread();
                    if n > 0 {
                        let text = if n > 99 { "99+".to_string() } else { n.to_string() };
                        let g = ui.fonts(|f| f.layout_no_wrap(text, egui::FontId::proportional(11.5), theme::col_on_accent()));
                        let w = (g.size().x + 12.0).max(20.0);
                        let pill = egui::Rect::from_center_size(pos2(rect.right() - 8.0 - w / 2.0, rect.center().y), vec2(w, 18.0));
                        ui.painter().rect_filled(pill, 9.0, accent());
                        ui.painter().galley(pill.center() - g.size() / 2.0, g, theme::col_on_accent());
                    }
                }
                if resp.has_focus() {
                    theme::focus_ring(ui, rect, 7.0);
                }
                resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, *name));
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text_at_pointer(crate::i18n::tr(help));
                if resp.clicked() {
                    self.go(*tab);
                }
                ui.add_space(-6.0);
            }
        }
        self.nav_rects = rects;
    }

    fn header(ui: &mut Ui, title: &str, subtitle: &str) {
        ui.label(semibold(title, 25.0).color(col_text()));
        if !subtitle.is_empty() {
            ui.label(muted(subtitle).size(14.0));
        }
        ui.add_space(14.0);
    }

    // ================================================================ Inicio
    /// Botón «cuenta ▾» con un menú: «Automática» o una cuenta concreta (se guarda).
    fn account_picker(&mut self, ui: &mut Ui, shared: &SharedRef, accounts: &[(u64, String)], pinned: Option<u64>) {
        let mut list = accounts.to_vec();
        list.sort_by_key(|(id, _)| *id);
        let signed = shared.rt().signed_in;
        let name_of = |id: Option<u64>| id.and_then(|i| list.iter().find(|(x, _)| *x == i)).map(|(_, n)| n.clone());
        let pinned = pinned.filter(|p| list.iter().any(|(id, _)| id == p));
        // En automático, la cuenta que se está enseñando (la abierta en Discord o la del perfil).
        let profile_name = self.profile.lock().unwrap().data.as_ref().map(|p| p.name.clone());
        let named = name_of(pinned).or_else(|| name_of(signed)).or(profile_name);
        let shown = named.clone().unwrap_or_else(|| tr!("Automática").to_string());
        // El menú y el botón necesitan identificadores distintos (el menú es otra capa).
        let id = ui.make_persistent_id("account_picker_menu");
        let button_id = ui.make_persistent_id("account_picker_button");
        let open = ui.memory(|m| m.is_popup_open(id));
        let hovered = ui.ctx().read_response(button_id).is_some_and(|r| r.hovered());
        let stroke = if open || hovered { Stroke::new(1.0, accent()) } else { Stroke::new(1.0, col_border()) };
        let inner = egui::Frame::new().fill(theme::col_card()).stroke(stroke).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(10, 5)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(theme::icon(ic::PERSON, 14.0).color(col_muted()));
                emoji_text::line(ui, &shown, egui::FontId::proportional(13.5), col_text(), 260.0);
                if pinned.is_none() && named.is_some() {
                    ui.label(muted(tr!("automática")).size(12.0));
                }
                ui.label(theme::icon(if open { ic::CHEVRON_UP } else { ic::CHEVRON_DOWN }, 11.0).color(col_muted()));
            });
        });
        let button = ui
            .interact(inner.response.rect, button_id, egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(tr!("Cambia la cuenta que se enseña en Inicio. «Automática» usa la abierta en Discord."));
        // Solo depuración: HZ_ACCOUNT_MENU=1 abre el menú al empezar (para capturas).
        static DEMO: std::sync::Once = std::sync::Once::new();
        let demo = cfg!(debug_assertions) && std::env::var_os("HZ_ACCOUNT_MENU").is_some() && !DEMO.is_completed();
        if demo {
            DEMO.call_once(|| {});
        }
        if button.clicked() || demo {
            ui.memory_mut(|m| m.toggle_popup(id));
        }
        let mut pick: Option<Option<u64>> = None;
        egui::popup_below_widget(ui, id, &button, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| {
            ui.set_min_width(inner.response.rect.width().max(220.0));
            let options: Vec<(Option<u64>, String)> = std::iter::once((None, tr!("Automática").to_string())).chain(list.iter().map(|(i, n)| (Some(*i), n.clone()))).collect();
            for (value, label) in options {
                let selected = value == pinned;
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), egui::Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(r, CornerRadius::same(6), theme::col_card_hi());
                }
                ui.scope_builder(egui::UiBuilder::new().max_rect(r.shrink2(vec2(8.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
                    ui.label(theme::icon(ic::CHECK, 12.0).color(if selected { accent() } else { Color32::TRANSPARENT }));
                    emoji_text::line(ui, &label, egui::FontId::proportional(13.5), col_text(), r.width() - 40.0);
                });
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    pick = Some(value);
                }
            }
        });
        if let Some(value) = pick {
            ui.memory_mut(|m| m.close_popup());
            shared.edit_cfg(move |c| c.home_account = value);
        }
    }

    /// Lee tu perfil de la caché en otro hilo (tarda unos ms) y lo vuelve a leer cada minuto.
    /// `want`: la cuenta con la que has entrado en Discord, si Horizon ya la ha visto; si no,
    /// la de la caché más reciente.
    fn load_profile(&self, ctx: &egui::Context, want: Option<u64>) {
        {
            let mut slot = self.profile.lock().unwrap();
            let other = want != slot.asked;
            if slot.loading || (!other && slot.at.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(60))) {
                return;
            }
            slot.loading = true;
        }
        let slot = self.profile.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let accounts = crate::dcache::find_accounts();
            let a = want.and_then(|w| accounts.iter().find(|a| a.id == w)).or(accounts.first());
            let p = a.and_then(|a| crate::dcache::CacheDb::open(&a.db).ok()).and_then(|db| crate::profile::read(&db));
            let mut s = slot.lock().unwrap();
            *s = ProfileSlot { at: Some(Instant::now()), loading: false, asked: want, data: p };
            ctx.request_repaint();
        });
    }

    /// Tarjeta de perfil como la de Discord (banner, avatar con marco, efecto de perfil, nombre
    /// con su estilo, etiqueta de servidor, insignias, biografía y placa de nombre) con el
    /// aspecto de Horizon: fondo de tarjeta y reborde en degradado del tema.
    fn profile_card(&mut self, ui: &mut Ui, p: &crate::profile::MyProfile, w: f32) {
        let ctx = ui.ctx().clone();
        let motion = theme::motion();
        // El efecto se reproduce una vez cada vez que entras en Inicio.
        let pass = ctx.cumulative_pass_nr();
        if self.fx.seen + 1 < pass {
            self.fx.start = None;
            self.fx.armed = true;
        }
        self.fx.seen = pass;
        let imgs = &mut self.profile_imgs;
        let mut next: Option<u64> = None;
        let mut frame = |url: &str| {
            let f = imgs.frame(&ctx, url);
            if let Some(ms) = f.as_ref().and_then(|f| f.next_ms) {
                next = Some(next.map_or(ms, |n| n.min(ms)));
            }
            f
        };
        const R: u8 = 12;
        // La fuente del estilo de nombre de Discord (la normal mientras se descarga).
        let name_family = self.name_fonts.family(&ctx, p.name_font);
        let bg_slot = ui.painter().add(egui::Shape::Noop);
        let top = ui.cursor().min;
        let content = ui
            .vertical(|ui| {
                ui.set_width(w);
                ui.spacing_mut().item_spacing.y = 4.0;
                // ---- banner (imagen, o su color)
                let (banner, _) = ui.allocate_exact_size(vec2(w, (w / 2.5).round()), egui::Sense::hover());
                let round = CornerRadius { nw: R, ne: R, sw: 0, se: 0 };
                let fill = p.banner_color.map(theme::rgb).or(p.theme.map(|t| theme::rgb(t[0]))).unwrap_or(col_card_hi());
                ui.painter().rect_filled(banner, round, fill);
                if let Some(f) = p.banner.as_deref().and_then(&mut frame) {
                    ui.painter().add(egui::epaint::RectShape::filled(banner, round, Color32::WHITE).with_texture(f.tex, f.uv));
                }
                // Funde el banner con la tarjeta: el avatar y el nombre se leen siempre.
                let fade_h = banner.height() * 0.45;
                let mut mesh = egui::epaint::Mesh::default();
                let (t, b) = (banner.bottom() - fade_h, banner.bottom());
                for (x, y, c) in [(banner.left(), t, Color32::TRANSPARENT), (banner.right(), t, Color32::TRANSPARENT), (banner.right(), b, theme::col_card().gamma_multiply(0.85)), (banner.left(), b, theme::col_card().gamma_multiply(0.85))] {
                    mesh.colored_vertex(pos2(x, y), c);
                }
                mesh.add_triangle(0, 1, 2);
                mesh.add_triangle(0, 2, 3);
                ui.painter().add(egui::Shape::mesh(mesh));
                // ---- avatar con marco, mitad sobre el banner
                let side = 80.0;
                let c = pos2(banner.left() + 20.0 + side / 2.0, banner.bottom());
                ui.painter().circle_filled(c, side / 2.0 + 5.0, theme::col_card());
                let av = Rect::from_center_size(c, vec2(side, side));
                match p.look.as_ref().and_then(|l| frame(&l.avatar)) {
                    Some(f) => {
                        ui.painter().add(egui::epaint::RectShape::filled(av, side / 2.0, Color32::WHITE).with_texture(f.tex, f.uv));
                    }
                    None => {
                        ui.painter().circle_filled(c, side / 2.0, col_card_hi());
                    }
                }
                if let Some(d) = p.look.as_ref().and_then(|l| l.deco.as_ref()) {
                    let url = if motion { &d.moving } else { &d.still };
                    if let Some(f) = frame(url) {
                        ui.painter().image(f.tex, Rect::from_center_size(c, vec2(side, side) * crate::uia::DECO_SCALE), f.uv, Color32::WHITE);
                    }
                }
                ui.add_space(side / 2.0 + 8.0);
                egui::Frame::new().inner_margin(Margin { left: 20, right: 20, top: 0, bottom: 16 }).show(ui, |ui| {
                    ui.set_width(w - 40.0);
                    ui.spacing_mut().item_spacing.y = 3.0;
                    // ---- nombre con su estilo y etiqueta de servidor
                    ui.horizontal_wrapped(|ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            styled_name(ui, &p.name, 22.0, name_family.clone(), p.name_effect, &p.name_colors, &mut frame);
                        });
                        if let Some((tag, badge)) = &p.tag {
                            egui::Frame::new().fill(col_card_hi()).stroke(Stroke::new(1.0, col_border())).corner_radius(CornerRadius::same(5)).inner_margin(Margin::symmetric(6, 2)).show(ui, |ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                if let Some(f) = badge.as_deref().and_then(&mut frame) {
                                    let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), egui::Sense::hover());
                                    ui.painter().image(f.tex, r, f.uv, Color32::WHITE);
                                }
                                ui.label(semibold(tag, 12.5).color(col_text()));
                            });
                        }
                    });
                    let mut handle = format!("@{}", p.username);
                    if !p.pronouns.is_empty() {
                        handle = format!("{handle} · {}", p.pronouns);
                    }
                    ui.label(RichText::new(drawable(ui, &handle, 13.5)).color(col_muted()).size(13.5));
                    // ---- insignias
                    if !p.badges.is_empty() {
                        ui.add_space(8.0);
                        egui::Frame::new().fill(col_card_hi()).stroke(Stroke::new(1.0, col_border())).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
                                // Como Discord: unas pocas y el resto detrás de «+N».
                                const SHOWN: usize = 6;
                                let all = self.badges_open || p.badges.len() <= SHOWN + 1;
                                let n = if all { p.badges.len() } else { SHOWN };
                                for b in &p.badges[..n] {
                                    let (r, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), egui::Sense::hover());
                                    if let Some(f) = frame(&b.icon) {
                                        ui.painter().image(f.tex, r, f.uv, Color32::WHITE);
                                    }
                                    if !b.label.is_empty() {
                                        resp.on_hover_text(&b.label);
                                    }
                                }
                                if p.badges.len() > SHOWN + 1 {
                                    let label = if self.badges_open { tr!("Menos").to_string() } else { format!("+{}", p.badges.len() - SHOWN) };
                                    let b = ui.add(egui::Button::new(RichText::new(label).color(col_text()).size(12.5)).fill(theme::col_card()).stroke(Stroke::new(1.0, col_border())).corner_radius(CornerRadius::same(6)).min_size(vec2(30.0, 22.0)));
                                    let b = b.on_hover_cursor(egui::CursorIcon::PointingHand);
                                    let b = if self.badges_open { b } else { b.on_hover_text(tr!("Ver las {} insignias", p.badges.len())) };
                                    if b.clicked() {
                                        self.badges_open = !self.badges_open;
                                    }
                                }
                            });
                        });
                    }
                    // ---- biografía
                    if !p.bio.is_empty() {
                        ui.add_space(10.0);
                        ui.label(muted(tr!("Sobre mí")).size(12.0));
                        rich_text(ui, &p.bio, 13.5, &mut frame);
                    }
                    // ---- placa de nombre: así se ve tu fila en la lista de miembros
                    if let Some((url, label)) = &p.nameplate {
                        ui.add_space(10.0);
                        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), egui::Sense::hover());
                        ui.painter().rect_filled(r, 8.0, col_card_hi());
                        if let Some(f) = frame(url) {
                            ui.painter().add(egui::epaint::RectShape::filled(r, 8.0, Color32::WHITE).with_texture(f.tex, f.uv));
                        }
                        let ac = pos2(r.left() + 22.0, r.center().y);
                        if let Some(f) = p.look.as_ref().and_then(|l| frame(&l.avatar)) {
                            ui.painter().add(egui::epaint::RectShape::filled(Rect::from_center_size(ac, vec2(28.0, 28.0)), 14.0, Color32::WHITE).with_texture(f.tex, f.uv));
                        }
                        ui.painter().text(pos2(ac.x + 22.0, ac.y), egui::Align2::LEFT_CENTER, drawable(ui, &p.name, 14.0), egui::FontId::new(14.0, egui::FontFamily::Name("semibold".into())), col_text());
                        if !label.is_empty() {
                            resp.on_hover_text(tr!("Placa de nombre: {}", label));
                        }
                    }
                    // ---- desde cuándo, con el rombo de Horizon
                    if let Some(c) = &p.created {
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(10.0, 14.0), egui::Sense::hover());
                            theme::diamond(ui.painter(), r.center(), 3.5, 1.0);
                            ui.label(muted(tr!("En Discord desde el {}", util::ts_preview(*c, "D"))).size(12.5));
                        });
                    }
                });
            })
            .response
            .rect;
        let card = Rect::from_min_max(top, pos2(top.x + w, content.bottom()));
        let shape = crate::marks::rounded_path(card, [R as f32; 4]);
        ui.painter().set(bg_slot, egui::Shape::rect_filled(card, R, theme::col_card()));
        // ---- efecto de perfil, recortado con la forma de la tarjeta (una vez al entrar)
        if let Some(e) = &p.effect {
            let ref_w = e.layers.iter().map(|l| l.pos[0] + l.size[0]).fold(1.0, f32::max);
            let k = w / ref_w;
            let painter = ui.painter();
            if !motion || e.layers.is_empty() {
                if let Some(f) = e.reduced.as_deref().and_then(|u| imgs.frame(&ctx, u)) {
                    image_in_shape(painter, &shape, Rect::from_min_size(card.min, vec2(w, w * f.uv.height() / f.uv.width().max(1e-3) * 880.0 / 450.0)), &f);
                }
            } else {
                // No arranca hasta que están todas las capas: si no, se perdería el principio.
                if self.fx.armed && e.layers.iter().all(|l| imgs.frame_at(&ctx, &l.src, Some(0)).is_some()) {
                    self.fx.start = Some(Instant::now());
                    self.fx.armed = false;
                }
                let t = self.fx.start.map(|s| s.elapsed().as_secs_f32() * 1000.0);
                let playing = t.map(|t| e.at(t)).unwrap_or_default();
                if !playing.is_empty() {
                    for (i, local) in playing {
                        let l = &e.layers[i];
                        if let Some(f) = imgs.frame_at(&ctx, &l.src, Some(local)) {
                            let r = Rect::from_min_size(card.min + vec2(l.pos[0], l.pos[1]) * k, vec2(l.size[0], l.size[1]) * k);
                            image_in_shape(painter, &shape, r, &f);
                        }
                    }
                    ctx.request_repaint_after(std::time::Duration::from_millis(30));
                } else if let Some(f) = e.still.as_deref().and_then(|u| imgs.frame(&ctx, u)) {
                    image_in_shape(painter, &shape, Rect::from_min_size(card.min, vec2(ref_w, 880.0) * k), &f);
                }
            }
        }
        // ---- reborde con los colores del tema, como el marco de Apariencia
        crate::marks::paint_border(ui.painter(), &shape, crate::config::BorderStyle::Line, [accent().gamma_multiply(0.7), theme::indigo().gamma_multiply(0.7)], 1.0, false, 8.0, 0.0, 1.0 / ctx.pixels_per_point());
        if let Some(ms) = next {
            ctx.request_repaint_after(std::time::Duration::from_millis(ms.max(16)));
        }
    }

    /// Lo que pesa de tu cuenta: amigos y servidores con su límite, y el resto en una rejilla.
    fn account_facts(ui: &mut Ui, p: &crate::profile::MyProfile) {
        let date = |d: &chrono::DateTime<chrono::Local>| util::ts_preview(*d, "D");
        // ---- los dos límites de Discord
        let gauge = |ui: &mut Ui, label: &str, n: usize, max: usize, note: String| {
            egui::Frame::new().fill(theme::col_card()).stroke(Stroke::new(1.0, col_border())).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(16)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(muted(label).size(13.0));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label(semibold(&n.to_string(), 30.0).color(col_text()));
                    ui.label(RichText::new(format!("/ {max}")).color(col_muted()).size(16.0));
                });
                let k = (n as f32 / max.max(1) as f32).clamp(0.0, 1.0);
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), egui::Sense::hover());
                ui.painter().rect_filled(r, 3.0, col_card_hi());
                let fill = Rect::from_min_size(r.min, vec2((r.width() * k).max(6.0), r.height()));
                if k >= 0.9 {
                    ui.painter().rect_filled(fill, 3.0, col_warn());
                } else {
                    let mut mesh = egui::epaint::Mesh::default();
                    for (pt, c) in [(fill.left_top(), accent()), (fill.right_top(), theme::indigo()), (fill.right_bottom(), theme::indigo()), (fill.left_bottom(), accent())] {
                        mesh.colored_vertex(pt, c);
                    }
                    mesh.add_triangle(0, 1, 2);
                    mesh.add_triangle(0, 2, 3);
                    ui.painter().add(egui::Shape::mesh(mesh));
                }
                ui.add_space(2.0);
                ui.label(muted(note).size(12.0));
            });
        };
        let half = (ui.available_width() - 12.0) / 2.0;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let lim = crate::profile::MyProfile::FRIEND_LIMIT;
            ui.allocate_ui_with_layout(vec2(half, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| gauge(ui, tr!("Amigos"), p.friends, lim, tr!("Quedan {}", lim.saturating_sub(p.friends))));
            let gl = p.guild_limit();
            let note = if p.premium == 2 { tr!("Quedan {}", gl.saturating_sub(p.guilds)) } else { tr!("Quedan {} · 200 con Nitro", gl.saturating_sub(p.guilds)) };
            ui.allocate_ui_with_layout(vec2(half, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| gauge(ui, tr!("Servidores"), p.guilds, gl, note));
        });
        ui.add_space(12.0);
        // ---- el resto, en dos columnas
        let nitro = match p.premium {
            1 => "Nitro Classic".to_string(),
            2 => "Nitro".to_string(),
            3 => "Nitro Basic".to_string(),
            _ => tr!("Sin Nitro").to_string(),
        };
        let mut facts: Vec<(&str, String, String)> = vec![(tr!("Suscripción"), nitro, p.premium_since.as_ref().map(|d| tr!("Desde el {}", date(d))).unwrap_or_default())];
        if let Some(b) = &p.boost_since {
            facts.push((tr!("Mejoras de servidor"), tr!("Desde el {}", date(b)), String::new()));
        }
        if let Some(c) = &p.created {
            facts.push((tr!("Cuenta creada"), date(c), util::relative(*c)));
        }
        facts.push((tr!("Solicitudes"), tr!("{} recibidas · {} enviadas", p.incoming, p.outgoing), String::new()));
        facts.push((tr!("Bloqueados"), p.blocked.to_string(), String::new()));
        facts.push((tr!("Insignias"), p.badges.len().to_string(), String::new()));
        if p.collectibles > 0 {
            facts.push((tr!("Colección"), tr!("{} objetos", p.collectibles), p.effect.as_ref().filter(|e| !e.title.is_empty()).map(|e| tr!("Efecto de perfil: {}", e.title)).unwrap_or_default()));
        }
        facts.push((tr!("Conexiones"), p.connections.len().to_string(), p.connections.join(", ")));
        egui::Frame::new().fill(theme::col_card()).stroke(Stroke::new(1.0, col_border())).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(16)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let col = (ui.available_width() - 20.0) / 2.0;
            egui::Grid::new("account-facts").num_columns(2).spacing(vec2(20.0, 14.0)).min_col_width(col).max_col_width(col).show(ui, |ui| {
                for (i, (label, value, sub)) in facts.iter().enumerate() {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(muted(*label).size(12.0));
                        ui.label(RichText::new(value).color(col_text()).size(14.5));
                        if !sub.is_empty() {
                            ui.add(egui::Label::new(muted(sub).size(12.0)).wrap());
                        }
                    });
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
            ui.add_space(12.0);
            ui.separator();
            ui.add_space(4.0);
            let (glyph, col, text) = match (p.mfa, p.verified) {
                (true, true) => (ic::CHECK, col_ok(), tr!("Verificación en dos pasos · correo verificado")),
                (true, false) => (ic::WARNING, col_warn(), tr!("Verificación en dos pasos · correo sin verificar")),
                (false, true) => (ic::WARNING, col_warn(), tr!("Sin verificación en dos pasos · correo verificado")),
                (false, false) => (ic::WARNING, col_warn(), tr!("Sin verificación en dos pasos · correo sin verificar")),
            };
            ui.horizontal(|ui| {
                ui.label(theme::icon(glyph, 13.0).color(col));
                ui.label(RichText::new(text).color(col_text()).size(13.0));
            });
        });
    }

    fn home(&mut self, ui: &mut Ui, shared: &SharedRef) {
        Self::header(ui, tr!("Inicio"), tr!("Qué está funcionando ahora y qué te falta por activar."));
        let cfg = shared.cfg().clone();
        let (accounts, cache_status, voice_status, rpc, bot_status, adorn_ms, fixed, discord) = {
            let rt = shared.rt();
            (rt.accounts.clone(), rt.cache_status.clone(), rt.voice_status, rt.rpc, rt.bot, rt.adorn.scan_ms, rt.fixed_links.len(), rt.discord)
        };
        let app_ready = !cfg.app.client_id.is_empty() && !cfg.app.name.is_empty();

        // Lo más importante primero: si algo bloquea, es lo único que se ve destacado.
        if accounts.is_empty() && !cache_status.is_empty() {
            theme::notice(ui, ic::WARNING, col_err(), &cache_status);
            ui.add_space(12.0);
        } else if !app_ready {
            egui::Frame::new().fill(theme::accent_soft()).stroke(Stroke::new(1.0, accent().gamma_multiply(0.5))).corner_radius(CornerRadius::same(10)).inner_margin(Margin::same(18)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(semibold(tr!("Siguiente paso: crea tu aplicación de Discord"), 17.0).color(col_text()));
                ui.label(RichText::new(tr!("Con una sola aplicación del Developer Portal se activan la voz con colores de rol, Rich Presence y los comandos en cualquier DM. El asistente te guía y comprueba cada dato.")).color(col_text()).size(14.0));
                ui.add_space(6.0);
                if theme::primary(ui, Some(ic::KEY), tr!("Abrir el asistente")).clicked() {
                    self.go(Tab::App);
                }
            });
            ui.add_space(14.0);
        }
        // ---- tu perfil y tu cuenta
        // Con varias cuentas, se puede elegir cuál enseñar (la detección automática a veces coge
        // la secundaria): un botón con la cuenta y un menú al pulsarlo.
        if accounts.len() > 1 {
            self.account_picker(ui, shared, &accounts, cfg.home_account);
            ui.add_space(10.0);
        }
        let pinned = cfg.home_account.filter(|h| accounts.iter().any(|(id, _)| id == h));
        let want = pinned.or(shared.rt().signed_in);
        self.load_profile(ui.ctx(), want);
        let (profile, loading) = {
            let s = self.profile.lock().unwrap();
            (s.data.clone(), s.loading || s.at.is_none())
        };
        match profile {
            Some(p) => {
                let full = ui.available_width();
                let w = 320.0_f32.min(full);
                if full >= w + 320.0 {
                    ui.horizontal_top(|ui| {
                        self.profile_card(ui, &p, w);
                        ui.add_space(12.0);
                        ui.vertical(|ui| Self::account_facts(ui, &p));
                    });
                } else {
                    self.profile_card(ui, &p, w);
                    ui.add_space(12.0);
                    Self::account_facts(ui, &p);
                }
                if !p.full {
                    ui.add_space(6.0);
                    ui.label(muted(tr!("Faltan las insignias y la biografía: abre tu perfil una vez en Discord (clic en tu avatar) y Discord lo guardará.")));
                }
                ui.add_space(14.0);
            }
            None if loading => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(muted(tr!("Leyendo tu perfil de la caché de Discord…")));
                });
                ui.add_space(12.0);
            }
            None if !accounts.is_empty() => {
                ui.label(muted(tr!("No encuentro tu cuenta en la caché de Discord.")));
                ui.add_space(12.0);
            }
            None => {}
        }

        // Accesos rápidos debajo de la información de tu cuenta.
        self.quick_toggles(ui, shared);
        ui.add_space(14.0);

        section(ui, tr!("Estado"), "");
        let since = chrono::Utc::now().timestamp() - 86400;
        let deleted_today = shared.rt().msg_log.iter().take_while(|e| e.at >= since).filter(|e| e.kind == LogKind::Deleted).count();
        let det_status = if accounts.is_empty() { ServiceStatus::Error } else if cfg.logger.enabled { ServiceStatus::On } else { ServiceStatus::Off };
        let over_status = if !cfg.overlay.enabled { ServiceStatus::Off } else if discord.found { ServiceStatus::On } else { ServiceStatus::Connecting };
        let rows: Vec<(&str, &str, ServiceStatus, String, Tab)> = vec![
            (ic::PULSE, tr!("Detección"), det_status, if accounts.is_empty() { tr!("Sin caché de Discord").into() } else { tr!("{} cuenta(s) · {} borrados en 24 h", accounts.len(), deleted_today) }, Tab::Detect),
            (ic::MONITOR, tr!("Encima de Discord"), over_status, if !discord.found { tr!("Esperando a Discord").into() } else if adorn_ms > 0 { tr!("Leyendo la interfaz en {} ms", adorn_ms) } else { tr!("Discord detectado").into() }, Tab::Overlay),
            (ic::VOLUME, tr!("Voz con colores de rol"), voice_status, if app_ready { shared.rt().voice_error.clone() } else { tr!("Necesita tu aplicación").into() }, Tab::App),
            (ic::GAME, "Rich Presence", rpc, if app_ready { cfg.rpc.details.clone() } else { tr!("Necesita tu aplicación").into() }, Tab::Presence),
            (ic::COMMAND, tr!("Comandos en cualquier DM"), bot_status, if cfg.bot.token_protected.is_empty() { tr!("Necesita el token del bot").into() } else { shared.rt().bot_user.clone() }, Tab::Commands),
            (ic::LINK, tr!("Arreglo de enlaces"), if cfg.clipboard.enabled { ServiceStatus::On } else { ServiceStatus::Off }, tr!("{} arreglados en esta sesión", fixed), Tab::Utils),
        ];
        card(ui, "", |ui| {
            for (i, (glyph, name, status, desc, tab)) in rows.into_iter().enumerate() {
                if i > 0 {
                    ui.separator();
                }
                let resp = ui
                    .horizontal(|ui| {
                        ui.label(theme::icon(glyph, 16.0).color(accent()));
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.label(RichText::new(name).color(col_text()));
                            ui.add(egui::Label::new(muted(desc)).truncate());
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let open = ui.add(egui::Button::new(theme::icon(ic::CHEVRON, 12.0).color(col_muted())).frame(false)).on_hover_text(tr!("Ir a {}", name));
                            theme::status_pill(ui, status);
                            open.clicked()
                        })
                        .inner
                    })
                    .inner;
                if resp {
                    self.go(tab);
                }
            }
        });

        ui.add_space(14.0);
        section(ui, tr!("Lo último que ha pasado"), "");
        let recent: Vec<(i64, &'static str, Color32, String)> = {
            let rt = shared.rt();
            let mut v: Vec<(i64, &'static str, Color32, String)> = rt
                .msg_log
                .iter()
                .take(6)
                .map(|e| {
                    if e.kind == LogKind::Deleted {
                        (e.at, ic::DELETE, col_err(), tr!("{} borró un mensaje en {}", e.author, e.channel))
                    } else {
                        (e.at, ic::EDIT, col_warn(), tr!("{} editó un mensaje en {}", e.author, e.channel))
                    }
                })
                .collect();
            v.extend(rt.events.iter().take(6).map(|e| (e.at, event_glyph(&e.kind).0, event_glyph(&e.kind).1, e.describe())));
            v.sort_by_key(|x| std::cmp::Reverse(x.0));
            v.truncate(6);
            v
        };
        card(ui, "", |ui| {
            if recent.is_empty() {
                ui.label(muted(tr!("Todavía no se ha detectado nada. Cuando alguien borre o edite un mensaje, o cambie algo en tu lista de amigos, aparecerá aquí.")));
            }
            for (at, g, c, text) in recent {
                ui.horizontal(|ui| {
                    ui.label(theme::icon(g, 13.0).color(c));
                    ui.add(egui::Label::new(RichText::new(text).color(col_text()).size(13.5)).truncate());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(d) = chrono::DateTime::from_timestamp(at, 0) {
                            ui.label(muted(util::relative(d.with_timezone(&chrono::Local))).size(12.0));
                        }
                    });
                });
            }
        });

        ui.add_space(14.0);
        ui.horizontal_wrapped(|ui| {
            if theme::secondary(ui, Some(ic::EDIT), tr!("Colocar widgets")).clicked() {
                shared.interactive.store(true, Ordering::Relaxed);
                shared.overlay_hidden.store(false, Ordering::Relaxed);
            }
            let hidden = shared.overlay_hidden.load(Ordering::Relaxed);
            if theme::secondary(ui, Some(if hidden { ic::EYE } else { ic::HIDE }), if hidden { tr!("Mostrar overlay") } else { tr!("Ocultar overlay") }).clicked() {
                shared.overlay_hidden.store(!hidden, Ordering::Relaxed);
            }
            if theme::secondary(ui, Some(ic::BELL), tr!("Probar un aviso")).clicked() {
                shared.toast(ToastKind::Info, tr!("Así se ven los avisos de Horizon dsOverlay"));
            }
        });
    }

    // ================================================================ Overlay
    fn overlay(&mut self, ui: &mut Ui, shared: &SharedRef) {
        Self::header(ui, tr!("Overlay y widgets"), tr!("La capa transparente encima de Discord. No modifica el cliente y deja pasar tus clics."));
        let orig = shared.cfg().overlay.clone();
        let mut c = orig.clone();
        card(ui, "", |ui| {
            toggle_row(ui, tr!("Overlay activado"), tr!("Se ve siempre que Discord esté a la vista, tenga o no el foco. Si pones otra ventana delante de Discord, también queda delante del overlay."), &mut c.enabled);
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr!("Lo que se pinta pegado a Discord está en")).color(col_text()));
                if ui.link(RichText::new(tr!("Plugins")).color(accent())).clicked() {
                    self.go(Tab::Plugins);
                }
            });
        });
        ui.add_space(14.0);
        section(ui, tr!("Rapidez"), tr!("Cada cuánto se relee la interfaz de Discord. Al cambiar de canal o hacer clic se lee al momento en cualquier modo."));
        card(ui, "", |ui| {
            use crate::config::ScanSpeed;
            let mut i = match c.speed {
                ScanSpeed::Fast => 0,
                ScanSpeed::Balanced => 1,
                ScanSpeed::Saver => 2,
            };
            if theme::segmented(ui, &mut i, &[tr!("Rápido"), tr!("Equilibrado"), tr!("Ahorro")]) {
                c.speed = [ScanSpeed::Fast, ScanSpeed::Balanced, ScanSpeed::Saver][i];
            }
            ui.add_space(4.0);
            ui.label(muted(match c.speed {
                ScanSpeed::Fast => tr!("Mientras usas Discord las marcas siguen al chat casi sin retraso. Usa algo más de CPU solo mientras interactúas."),
                ScanSpeed::Balanced => tr!("Retraso de alrededor de una décima de segundo mientras usas Discord."),
                ScanSpeed::Saver => tr!("Lecturas espaciadas: el mínimo de CPU, con las marcas algo más lentas en seguir al chat."),
            }));
            let ms = shared.rt().adorn.scan_ms;
            if ms > 0 {
                ui.label(muted(tr!("Última lectura de la interfaz: {} ms", ms)));
            }
            ui.add_space(6.0);
            toggle_row(
                ui,
                tr!("Seguimiento ultrarrápido"),
                tr!("Mira la imagen de Discord fotograma a fotograma (~1 ms cada uno) y mueve marcas y avatares exactamente lo que se desplaza cada lista, a la vez que Discord. Si Windows no deja capturar su ventana, comprueba la posición por accesibilidad cada 2 ms (solo con Discord delante)."),
                &mut c.ultra_focused,
            );
        });
        ui.add_space(14.0);
        section(ui, tr!("Widgets"), tr!("Paneles pequeños que puedes colocar donde quieras sobre Discord."));
        card(ui, "", |ui| {
            toggle_row(ui, tr!("Voz"), tr!("Quién está en tu canal, quién habla y cuánto tiempo llevas, con el color de su rol (necesita tu aplicación)"), &mut c.voice);
            ui.separator();
            toggle_row(ui, tr!("Registro en vivo"), tr!("Los últimos borrados y ediciones (30 min)"), &mut c.log_feed);
            ui.separator();
            toggle_row(ui, tr!("Avisos"), tr!("Borrados, cambios de amistad, recordatorios y enlaces arreglados"), &mut c.toasts);
            ui.separator();
            ui.columns(2, |cols| {
                toggle_row(&mut cols[0], tr!("Reloj"), "", &mut c.clock);
                toggle_row(&mut cols[1], tr!("CPU y RAM"), "", &mut c.system);
                toggle_row(&mut cols[0], tr!("Temporizador"), "", &mut c.timer);
                toggle_row(&mut cols[1], tr!("Notas"), "", &mut c.notes);
                toggle_row(&mut cols[0], tr!("Snippets"), "", &mut c.snippets);
                toggle_row(&mut cols[1], tr!("Estado de servicios"), "", &mut c.status);
            });
            if c.clock {
                toggle_row(ui, tr!("Reloj con segundos"), "", &mut c.seconds);
            }
            ui.separator();
            toggle_row(ui, tr!("Lo que suena"), tr!("La canción de Spotify, el navegador o el reproductor de Windows. En modo edición trae botones para pausar y cambiar."), &mut c.now_playing);
            ui.separator();
            toggle_row(ui, tr!("Hora en el mundo"), tr!("La hora de otras ciudades, con los cambios de horario de verano de Windows."), &mut c.world);
            if c.world {
                self.zone_picker(ui, &mut c.world_zones);
            }
            ui.separator();
            toggle_row(ui, tr!("Concentración"), tr!("Un temporizador Pomodoro: cuánto queda de concentración o de descanso. Se maneja abajo, en el icono de la bandeja o en modo edición."), &mut c.focus);
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr!("Opacidad de los widgets")).color(col_text()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(muted(format!("{:.0} %", c.opacity * 100.0)));
                    ui.add(egui::Slider::new(&mut c.opacity, 0.3..=1.0).show_value(false));
                });
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if theme::primary(ui, Some(ic::EDIT), tr!("Colocar widgets")).clicked() {
                    shared.interactive.store(true, Ordering::Relaxed);
                    shared.overlay_hidden.store(false, Ordering::Relaxed);
                }
                if theme::secondary(ui, Some(ic::REFRESH), tr!("Volver a las posiciones iniciales")).clicked() {
                    c.positions.clear();
                }
            });
            ui.label(muted(tr!("En modo edición (Ctrl+Shift+O) arrastra cada widget; se ancla a la esquina más cercana de Discord.")));
        });
        if c != orig {
            shared.edit_cfg(|cfg| cfg.overlay = c);
        }
        ui.add_space(14.0);
        self.focus_settings(ui, shared);
        ui.add_space(14.0);
        self.dnd_settings(ui, shared);
    }

    /// Zonas del widget «Hora en el mundo»: las elegidas (con su nombre editable) y un buscador.
    fn zone_picker(&mut self, ui: &mut Ui, chosen: &mut Vec<(String, String)>) {
        let mut remove = None;
        for (i, (key, label)) in chosen.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(label).desired_width(160.0).char_limit(24));
                let time = crate::worldclock::find(key).and_then(crate::worldclock::now_in).map(|(h, m, _)| format!("{h:02}:{m:02}")).unwrap_or_default();
                ui.label(RichText::new(time).color(col_text()).monospace());
                if theme::icon_button(ui, ic::DELETE, tr!("Quitar")).clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            chosen.remove(i);
        }
        if chosen.len() >= 6 {
            ui.label(muted(tr!("Caben 6 zonas: quita una para añadir otra.")).size(12.5));
            return;
        }
        ui.add(egui::TextEdit::singleline(&mut self.zone_search).hint_text(tr!("Buscar ciudad o UTC+9")).desired_width(260.0));
        let q = crate::activity::fold(self.zone_search.trim());
        if q.is_empty() {
            return;
        }
        let found: Vec<_> = crate::worldclock::zones().iter().filter(|z| crate::activity::fold(&z.display).contains(&q) || crate::activity::fold(&z.key).contains(&q)).take(6).collect();
        if found.is_empty() {
            ui.label(muted(tr!("Ninguna zona coincide.")).size(12.5));
        }
        for z in found {
            if ui.add(egui::Button::new(RichText::new(&z.display).color(col_text()).size(13.0)).frame(false)).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !chosen.iter().any(|(k, _)| *k == z.key) {
                chosen.push((z.key.clone(), crate::worldclock::short_label(&z.display)));
                self.zone_search.clear();
            }
        }
    }

    // ================================================================ Plugins
    /// Una fila por plugin, como en la lista de Vencord: todas iguales a propósito, porque
    /// son elementos del mismo tipo que se recorren y se comparan.
    #[allow(clippy::too_many_arguments)]
    fn plugin(&mut self, ui: &mut Ui, id: &'static str, glyph: &str, name: &str, like: &str, desc: &str, on: &mut bool, needs: Option<&str>, settings: Option<&mut dyn FnMut(&mut Ui)>) -> bool {
        let q = self.plugin_search.trim().to_lowercase();
        let matches = q.is_empty() || [name, like, desc].iter().any(|s| s.to_lowercase().contains(&q));
        let filtered = match self.plugin_filter {
            1 => !*on,
            2 => *on,
            _ => false,
        };
        if !matches || filtered {
            return false;
        }
        let before = *on;
        let open = self.plugin_open == Some(id);
        egui::Frame::new()
            .fill(theme::col_card())
            .stroke(Stroke::new(1.0, if open { accent().gamma_multiply(0.5) } else { col_border() }))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(theme::icon(glyph, 18.0).color(if *on { accent() } else { col_muted() }));
                    ui.add_space(4.0);
                    let w = ui.available_width() - 110.0;
                    ui.vertical(|ui| {
                        ui.set_max_width(w);
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.horizontal_wrapped(|ui| {
                            ui.label(semibold(name, 15.0).color(col_text()));
                            if !like.is_empty() {
                                ui.label(muted(like).size(12.0));
                            }
                        });
                        ui.label(RichText::new(desc).color(col_muted()).size(13.0));
                        if let Some(n) = needs {
                            ui.horizontal(|ui| {
                                ui.label(theme::icon(ic::KEY, 11.0).color(col_warn()));
                                ui.label(RichText::new(n).color(col_warn()).size(12.0));
                            });
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        theme::toggle(ui, on);
                        if settings.is_some() {
                            let glyph = if open { ic::CHEVRON_UP } else { ic::CHEVRON_DOWN };
                            let b = ui.add(egui::Button::new(theme::icon(glyph, 12.0).color(col_text())).fill(col_card_hi()).min_size(vec2(30.0, 26.0))).on_hover_text(tr!("Ajustes")).on_hover_cursor(egui::CursorIcon::PointingHand);
                            b.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tr!("Ajustes de {}", name)));
                            if b.clicked() {
                                self.plugin_open = if open { None } else { Some(id) };
                            }
                        }
                    });
                });
                if let (true, Some(s)) = (self.plugin_open == Some(id), settings) {
                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(2.0);
                    s(ui);
                }
            });
        ui.add_space(8.0);
        *on != before
    }

    fn plugins(&mut self, ui: &mut Ui, shared: &SharedRef) {
        Self::header(ui, tr!("Plugins"), tr!("Funciones al estilo Vencord que se dibujan encima de Discord. Ninguna modifica el cliente ni su tráfico de red."));
        let orig = shared.cfg().clone();
        let mut c = orig.clone();
        // Respuestas recientes del RPC por los canales de voz ocultos: cuántas con datos y el
        // motivo de la última que no los dio.
        let (voice_status, hidden_ok, hidden_err) = {
            let rt = shared.rt();
            let recent = rt.hidden_voice.values().filter(|v| v.at.elapsed() < std::time::Duration::from_secs(30));
            let (mut ok, mut err) = (0, None);
            for v in recent {
                match &v.error {
                    Some(e) => err = Some(e.clone()),
                    None => ok += 1,
                }
            }
            (rt.voice_status, ok, err)
        };
        let voice_ready = voice_status == ServiceStatus::On;
        let needs_voice = (!voice_ready).then_some(tr!("Necesita la voz conectada (Aplicación de Discord, paso 4)"));

        ui.horizontal(|ui| {
            ui.label(theme::icon(ic::SEARCH, 14.0).color(col_muted()));
            ui.add(egui::TextEdit::singleline(&mut self.plugin_search).hint_text(tr!("Buscar plugin (nombre o el de Vencord)")).desired_width(300.0));
            ui.add_space(12.0);
            theme::segmented(ui, &mut self.plugin_filter, &[tr!("Todos"), tr!("Apagados"), tr!("Activados")]);
        });
        if !c.overlay.enabled {
            ui.add_space(8.0);
            theme::notice(ui, ic::WARNING, col_warn(), tr!("El overlay está desactivado: los plugins no se verán hasta que lo actives en «Overlay y widgets»."));
        }
        ui.add_space(10.0);

        // ---- ShowHiddenChannels
        let mut hv = c.overlay.hidden_voice;
        self.plugin(
            ui,
            "hidden",
            ic::LOCK,
            tr!("Canales ocultos"),
            "ShowHiddenChannels",
            tr!("Fila «Canales ocultos» encima de la lista de canales del servidor abierto. Un clic despliega los canales que tus roles no te dejan ver, con su tema y quién está en los de voz."),
            &mut c.overlay.hidden_badge,
            None,
            Some(&mut |ui: &mut Ui| {
                toggle_row(ui, tr!("Quién está en los canales de voz ocultos"), tr!("Se pregunta al RPC local de Discord cada 8 segundos mientras el servidor está abierto. El número en verde de la fila es la gente conectada."), &mut hv);
                if !voice_ready {
                    ui.label(RichText::new(tr!("Necesita la voz conectada en «Aplicación de Discord» (paso 4).")).color(col_warn()).size(12.5));
                } else if let Some(e) = &hidden_err {
                    ui.label(RichText::new(tr!("Discord no dio datos de algún canal: {}", e)).color(col_warn()).size(12.5));
                } else if hidden_ok > 0 {
                    ui.label(theme::muted(&tr!("Funcionando: Discord responde por {} canales de voz ocultos.", hidden_ok)).size(12.5));
                }
            }),
        );
        c.overlay.hidden_voice = hv;

        // ---- Voz al pasar el ratón por un servidor (propio)
        self.plugin(
            ui,
            "peek",
            ic::VOLUME,
            tr!("Voz al pasar por un servidor"),
            "",
            tr!("Al pasar el ratón por un servidor de la barra, las caras de quien está en voz y, aparte, de quien está en canales de voz ocultos."),
            &mut c.overlay.guild_peek,
            needs_voice,
            None,
        );

        // ---- RoleColorEverywhere
        self.plugin(ui, "rolecolor", ic::PALETTE, tr!("Colores de rol en voz"), "RoleColorEverywhere", tr!("Los usuarios de los canales de voz de la barra lateral con el color de su rol, aunque no estés en el canal ni hablen."), &mut c.overlay.voice_colors, None, None);

        // ---- MessageLogger
        let mut logger_on = c.overlay.deleted_markers || c.overlay.edited_markers;
        let (mut del, mut edit) = (c.overlay.deleted_markers, c.overlay.edited_markers);
        let changed = self.plugin(
            ui,
            "logger",
            ic::HISTORY,
            tr!("Mensajes borrados y editados en el chat"),
            "MessageLogger",
            tr!("«Mensaje borrado» en el hueco donde estaba el mensaje y «ver original» en los editados. Un clic muestra el contenido."),
            &mut logger_on,
            None,
            Some(&mut |ui: &mut Ui| {
                toggle_row(ui, tr!("Marcas de borrados"), "", &mut del);
                toggle_row(ui, tr!("Marcas de ediciones"), "", &mut edit);
                ui.label(muted(tr!("Qué se registra y qué se avisa se elige en «Detección».")));
            }),
        );
        if changed {
            del = logger_on;
            edit = logger_on;
        }
        (c.overlay.deleted_markers, c.overlay.edited_markers) = (del, edit);

        // ---- AlwaysAnimate
        let a = c.overlay.animate.clone();
        let mut anim_on = a.mine || a.others || a.servers;
        let (mut mine, mut others, mut servers) = (a.mine, a.others, a.servers);
        let changed = self.plugin(
            ui,
            "animate",
            ic::VIDEO,
            tr!("Animar siempre"),
            "AlwaysAnimate",
            tr!("Avatares, marcos de perfil e iconos de servidor animados todo el tiempo, no solo al pasar el ratón. Solo se animan los que ya son animados en Discord."),
            &mut anim_on,
            None,
            Some(&mut |ui: &mut Ui| {
                toggle_row(ui, tr!("Mi avatar"), tr!("Abajo a la izquierda y donde aparezcas"), &mut mine);
                toggle_row(ui, tr!("Avatares de los demás"), tr!("Lista de miembros, canales de voz y llamadas"), &mut others);
                toggle_row(ui, tr!("Iconos de servidores"), tr!("Barra de servidores de la izquierda"), &mut servers);
                ui.label(muted(tr!("Los GIF se descargan una vez del CDN público de Discord y se guardan en memoria.")));
            }),
        );
        if changed {
            (mine, others, servers) = (anim_on, anim_on && a.others, anim_on && a.servers);
            if anim_on && !a.others && !a.servers {
                mine = true;
            }
        }
        c.overlay.animate = crate::config::AnimateCfg { mine, others, servers };


        // ---- Tarjeta de usuario
        self.plugin(
            ui,
            "card",
            ic::PERSON,
            tr!("Tarjeta de usuario con Alt"),
            "FriendsSince · MemberSince · ShowMeYourName · MutualServers",
            tr!("Mantén Alt sobre un nombre: @usuario, cuenta creada, en el servidor desde, amigos desde, roles y servidores en común."),
            &mut c.overlay.user_cards,
            None,
            None,
        );

        // ---- Herramientas de mensaje
        let mut lang = c.translate_to.clone();
        self.plugin(
            ui,
            "tools",
            ic::TRANSLATE,
            tr!("Herramientas de mensaje con Alt"),
            "Translate · ViewRaw",
            tr!("Mantén Alt sobre un mensaje: Traducir, Copiar texto y Datos (el JSON del mensaje)."),
            &mut c.overlay.message_tools,
            None,
            Some(&mut |ui: &mut Ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr!("Traducir al idioma")).color(col_text()));
                    ui.add(egui::TextEdit::singleline(&mut lang).desired_width(60.0));
                    ui.label(muted(tr!("código de dos letras: es, en, fr…")));
                });
            }),
        );
        c.translate_to = lang;

        // ---- VcNarrator
        let mut n = c.narrator.clone();
        let mut test = false;
        self.plugin(
            ui,
            "narrator",
            ic::VOLUME,
            tr!("Narrador de voz"),
            "VcNarrator",
            tr!("Dice en voz alta quién entra y sale de tu canal de voz, con la voz de Windows."),
            &mut n.enabled,
            needs_voice,
            Some(&mut |ui: &mut Ui| {
                toggle_row(ui, tr!("Al entrar alguien"), "", &mut n.joins);
                toggle_row(ui, tr!("Al irse alguien"), "", &mut n.leaves);
                toggle_row(ui, tr!("Al silenciarse o activar el micro"), "", &mut n.mutes);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr!("Volumen")).color(col_text()));
                    ui.add(egui::Slider::new(&mut n.volume, 0..=100).suffix(" %"));
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr!("Velocidad")).color(col_text()));
                    ui.add(egui::Slider::new(&mut n.rate, -5..=6));
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr!("Al entrar")).color(col_text()));
                    ui.add(egui::TextEdit::singleline(&mut n.join_text).desired_width(220.0));
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr!("Al irse")).color(col_text()));
                    ui.add(egui::TextEdit::singleline(&mut n.leave_text).desired_width(220.0));
                });
                ui.label(muted(tr!("{nombre} se sustituye por el nombre de la persona.")));
                if theme::secondary(ui, Some(ic::PLAY), tr!("Probar la voz")).clicked() {
                    test = true;
                }
            }),
        );
        if test {
            crate::tts::say(crate::tts::fill(&n.join_text, "Horizon"), n.volume, n.rate);
        }
        c.narrator = n;

        // ---- VolumeBooster
        let (call, can_write, amp_on, amp_err, rpc_err) = {
            let rt = shared.rt();
            (rt.voice.clone(), rt.voice_write, rt.boost_active, rt.boost_error.clone(), rt.boost_rpc_error.clone())
        };
        let mut levels = c.boost.levels.clone();
        let mut grant = false;
        self.plugin(
            ui,
            "boost",
            ic::VOLUME,
            tr!("Volumen hasta 1000 %"),
            "VolumeBooster",
            tr!("Sube a cada persona de tu canal de voz hasta el 1000 %. Discord solo llega al 200 %: lo que pase de ahí lo pone Horizon amplificando el audio de Discord."),
            &mut c.boost.enabled,
            needs_voice,
            Some(&mut |ui: &mut Ui| {
                if voice_ready && !can_write {
                    theme::notice(ui, ic::KEY, col_warn(), tr!("Falta un permiso: tu autorización de la voz es de antes de este plugin y no deja cambiar volúmenes. Discord te pedirá aceptar otra vez."));
                    ui.add_space(4.0);
                    if theme::primary(ui, Some(ic::KEY), tr!("Dar permiso en Discord")).clicked() {
                        grant = true;
                    }
                    return;
                }
                match call.as_ref().map(|v| (v, v.members.iter().filter(|m| m.id != v.me).collect::<Vec<_>>())) {
                    None => {
                        ui.label(muted(tr!("Entra en un canal de voz y aquí aparecerá cada persona con su volumen.")));
                    }
                    Some((_, people)) if people.is_empty() => {
                        ui.label(muted(tr!("Estás solo en el canal. Cuando entre alguien, aparecerá aquí.")));
                    }
                    Some((v, people)) => {
                        ui.label(theme::muted(&tr!("En «{}»", v.channel)).size(12.5));
                        ui.add_space(2.0);
                        for m in people {
                            let key = m.id.to_string();
                            let set = levels.get(&key).copied();
                            ui.horizontal(|ui| {
                                ui.add_sized(vec2(150.0, 20.0), egui::Label::new(RichText::new(theme::drawable(ui, &m.name, 14.0)).color(col_text())).truncate());
                                let mut val = set.unwrap_or(100);
                                let r = ui.add(egui::Slider::new(&mut val, 0..=1000).suffix(" %").step_by(5.0));
                                r.widget_info(|| egui::WidgetInfo::slider(true, val as f64, tr!("Volumen de {}", m.name)));
                                if r.changed() {
                                    levels.insert(key.clone(), val);
                                }
                                if set.is_some() {
                                    if theme::icon_button(ui, ic::REFRESH, tr!("Dejar el volumen de Discord")).clicked() {
                                        levels.remove(&key);
                                    }
                                } else {
                                    ui.label(muted(tr!("como en Discord")).size(12.0));
                                }
                            });
                        }
                    }
                }
                ui.add_space(4.0);
                let g = crate::boost::gain();
                if amp_on && g > 1.001 {
                    ui.label(theme::icon_text(ic::VOLUME, &tr!("Amplificador encendido: audio de Discord ×{}", format!("{g:.1}")), 12.5, col_ok()));
                }
                for e in [&amp_err, &rpc_err].into_iter().filter(|e| !e.is_empty()) {
                    ui.label(RichText::new(tr!("No se pudo completar: {}", e)).color(col_warn()).size(12.5));
                }
                ui.label(muted(tr!("Por encima del 200 %, Horizon baja a todos en Discord y vuelve a reproducir su audio 6 veces más fuerte por la misma salida que usa Discord (también con Sonar u otros mezcladores). También suben los sonidos de Discord y los directos. Usa cascos: con altavoces, tu micro puede coger el audio amplificado.")).size(12.0));
                ui.label(muted(tr!("Al apagar el plugin o salir del canal, cada persona vuelve al volumen que tenía en Discord.")).size(12.0));
            }),
        );
        c.boost.levels = levels;
        if grant {
            shared.edit_cfg(|cfg| cfg.voice.token_protected.clear());
            shared.voice_auth_requested.store(true, Ordering::Relaxed);
        }

        // ---- Avisos por palabras
        let hits = shared.rt().word_hits.clone();
        let mut word_input = std::mem::take(&mut self.word_input);
        self.plugin(
            ui,
            "words",
            ic::TAG,
            tr!("Avisos por palabras"),
            "KeywordNotify",
            tr!("Un aviso cuando un mensaje nuevo dice una de tus palabras: tu nombre, un juego, un tema. Sin distinguir mayúsculas ni tildes."),
            &mut c.words.enabled,
            None,
            Some(&mut |ui: &mut Ui| {
                ui.label(muted(tr!("Solo ve los mensajes de los canales que Discord carga: los que tienes abiertos y los que le llegan mientras está abierto.")).size(12.5));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let edit = ui.add(egui::TextEdit::singleline(&mut word_input).hint_text(tr!("Palabra o frase")).desired_width(240.0));
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let add = theme::secondary(ui, Some(ic::ADD), tr!("Añadir")).clicked();
                    let w = word_input.trim().to_string();
                    if (enter || add) && !w.is_empty() && !c.words.words.iter().any(|x| crate::activity::fold(x) == crate::activity::fold(&w)) {
                        c.words.words.push(w);
                        word_input.clear();
                    }
                });
                if c.words.words.is_empty() {
                    ui.label(muted(tr!("Aún no hay palabras. Añade la primera arriba.")).size(12.5));
                }
                let mut remove = None;
                ui.horizontal_wrapped(|ui| {
                    for (i, w) in c.words.words.iter().enumerate() {
                        let b = ui.add(egui::Button::new(theme::icon_text(ic::CLOSE, w, 12.5, col_text())).fill(col_card_hi())).on_hover_text(tr!("Quitar")).on_hover_cursor(egui::CursorIcon::PointingHand);
                        if b.clicked() {
                            remove = Some(i);
                        }
                    }
                });
                if let Some(i) = remove {
                    c.words.words.remove(i);
                }
                ui.checkbox(&mut c.words.ignore_bots, tr!("No avisar de mensajes de bots"));
                if !hits.is_empty() {
                    ui.add_space(4.0);
                    ui.label(semibold(tr!("Últimos avisos"), 13.5).color(col_text()));
                    for h in hits.iter().take(5) {
                        ui.label(RichText::new(format!("{} · «{}» · {}: {}", h.at.format("%H:%M"), h.word, h.channel, h.author)).color(col_text()).size(12.5));
                        ui.label(muted(&h.preview).size(12.0));
                    }
                }
            }),
        );
        self.word_input = word_input;

        // ---- Arreglo de enlaces
        let mut go_utils = false;
        self.plugin(
            ui,
            "links",
            ic::LINK,
            tr!("Arreglo de enlaces"),
            "FixLinks · ClearURLs",
            tr!("Al copiar un enlace de X, Instagram, TikTok o Reddit lo cambia por uno que se ve bien en Discord y le quita los rastreadores."),
            &mut c.clipboard.enabled,
            None,
            Some(&mut |ui: &mut Ui| {
                if theme::secondary(ui, Some(ic::WRENCH), tr!("Elegir qué sitios en Utilidades")).clicked() {
                    go_utils = true;
                }
            }),
        );
        if go_utils {
            self.utils_tab = 1;
            self.go(Tab::Utils);
        }

        if self.plugin_filter != 0 || !self.plugin_search.trim().is_empty() {
            ui.label(muted(tr!("¿No aparece lo que buscas? Quita el filtro o la búsqueda para ver todos los plugins.")));
        }
        // Solo los campos de esta página: otros hilos pueden estar guardando a la vez (tokens).
        if c != orig {
            shared.edit_cfg(|cfg| {
                let (o, n) = (&mut cfg.overlay, &c.overlay);
                o.hidden_badge = n.hidden_badge;
                o.hidden_voice = n.hidden_voice;
                o.guild_peek = n.guild_peek;
                o.voice_colors = n.voice_colors;
                o.deleted_markers = n.deleted_markers;
                o.edited_markers = n.edited_markers;
                o.animate = n.animate.clone();
                o.transition = n.transition.clone();
                o.user_cards = n.user_cards;
                o.message_tools = n.message_tools;
                cfg.translate_to = c.translate_to.trim().to_lowercase();
                cfg.narrator = c.narrator;
                // `saved` lo lleva el hilo de la voz.
                cfg.boost.enabled = c.boost.enabled;
                cfg.boost.levels = c.boost.levels;
                cfg.clipboard.enabled = c.clipboard.enabled;
                cfg.words = c.words.clone();
            });
        }
    }

    // ================================================================ Detección
    /// Una fila de servidor o DM: casilla (o marca de elegido si `single`), su icono de
    /// Discord y el nombre. Devuelve la respuesta y si el icono aún se está descargando.
    fn place_row(&mut self, ui: &mut Ui, ctx: &egui::Context, p: &crate::dcache::PlaceInfo, on: bool, single: bool) -> (egui::Response, bool) {
        let indent = if p.folder.is_some() { 14.0 } else { 0.0 };
        let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), egui::Sense::click());
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        let painter = ui.painter().clone();
        if resp.hovered() || on {
            painter.rect_filled(row, 6.0, if on { theme::accent_soft() } else { Color32::from_white_alpha(8) });
        }
        if resp.has_focus() {
            painter.rect_stroke(row, 6.0, egui::Stroke::new(1.5, theme::accent()), egui::StrokeKind::Inside);
        }
        // Casilla (varios) o círculo (uno solo).
        let bx = egui::Rect::from_center_size(pos2(row.left() + indent + 14.0, row.center().y), vec2(16.0, 16.0));
        let r = if single { 8.0 } else { 4.0 };
        if on {
            painter.rect_filled(bx, r, theme::accent());
            painter.text(bx.center(), egui::Align2::CENTER_CENTER, ic::CHECK, theme::icon_font(10.0), theme::col_on_accent());
        } else {
            painter.rect_stroke(bx, r, egui::Stroke::new(1.5, Color32::from_rgb(0x4A, 0x57, 0x78)), egui::StrokeKind::Inside);
        }
        // Icono: el de Discord (servidores con su forma, DMs redondos) o la inicial.
        let ir = egui::Rect::from_center_size(pos2(bx.right() + 20.0, row.center().y), vec2(22.0, 22.0));
        // Solo las filas a la vista piden su icono (la lista puede tener cientos).
        let visible = ui.is_rect_visible(row);
        let frame = p.icon.as_ref().filter(|_| visible).and_then(|u| self.icons.frame(ctx, u));
        let pending = p.icon.is_some() && frame.is_none() && visible;
        match frame {
            Some(f) if p.place.guild => {
                painter.add(egui::Shape::mesh(crate::avatars::squircle(ir, Color32::WHITE, Some((f.tex, f.uv)))));
            }
            Some(f) => {
                painter.add(egui::epaint::RectShape::filled(ir, 11.0, Color32::WHITE).with_texture(f.tex, f.uv));
            }
            None => {
                painter.rect_filled(ir, if p.place.guild { 7.0 } else { 11.0 }, col_card_hi());
                let initial: String = p.place.name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_default();
                painter.text(ir.center(), egui::Align2::CENTER_CENTER, initial, egui::FontId::proportional(11.0), col_muted());
            }
        }
        let name_rect = egui::Rect::from_min_max(pos2(ir.right() + 10.0, row.top()), row.max);
        let galley = painter.layout(p.place.name.clone(), egui::FontId::proportional(13.5), if on { col_text() } else { Color32::from_rgb(0xC6, 0xCE, 0xDE) }, name_rect.width());
        painter.with_clip_rect(name_rect).galley(pos2(name_rect.left(), row.center().y - galley.size().y / 2.0), galley, col_text());
        (resp, pending)
    }

    /// Lista de servidores (en el orden y las carpetas de tu barra lateral) y DMs con su icono;
    /// un clic en una fila la añade o la quita de `chosen`.
    fn places_picker(&mut self, ui: &mut Ui, shared: &SharedRef, chosen: &mut Vec<crate::config::PlaceRef>, scope: crate::config::Scope) {
        use crate::config::Scope;
        let is_in = |chosen: &[crate::config::PlaceRef], p: &crate::config::PlaceRef| chosen.iter().any(|x| x.guild == p.guild && x.id == p.id);
        ui.horizontal(|ui| {
            // Frases enteras: el plural y el orden cambian de un idioma a otro.
            let text = match (scope == Scope::Only, chosen.len()) {
                (true, 0) => tr!("Se registra solo en: ninguno marcado").to_string(),
                (false, 0) => tr!("No se registra en: ninguno marcado").to_string(),
                (true, 1) => tr!("Se registra solo en 1 sitio").to_string(),
                (false, 1) => tr!("No se registra en 1 sitio").to_string(),
                (true, n) => tr!("Se registra solo en {} sitios", n),
                (false, n) => tr!("No se registra en {} sitios", n),
            };
            ui.label(RichText::new(text).color(col_text()));
            if !chosen.is_empty() && theme::secondary(ui, Some(ic::CLOSE), tr!("Desmarcar todos")).clicked() {
                chosen.clear();
            }
        });
        if chosen.is_empty() {
            ui.label(RichText::new(if scope == Scope::Only { tr!("Sin nada marcado no se registra nada: marca algún servidor o DM.") } else { tr!("Sin nada marcado se registra en todas partes.") }).color(col_warn()).size(12.5));
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new(ic::SEARCH).family(theme::icons_family()).color(col_muted()));
            ui.add(egui::TextEdit::singleline(&mut self.place_search).hint_text(tr!("Buscar servidor o DM")).desired_width(320.0));
        });
        let known = shared.rt().places.clone();
        let Some(all) = known else {
            if !self.places_asked {
                self.places_asked = true;
                shared.uia(crate::uia::UiaReq::Places);
            }
            ui.label(muted(tr!("Leyendo tus servidores y DMs de la caché de Discord…")));
            return;
        };
        if all.is_empty() {
            ui.label(RichText::new(tr!("No hay servidores ni DMs en la caché de Discord: abre Discord con tu cuenta y vuelve a esta pestaña.")).color(col_warn()).size(12.5));
            return;
        }
        let q = self.place_search.trim().to_lowercase();
        let shown: Vec<&crate::dcache::PlaceInfo> = all.iter().filter(|p| q.is_empty() || p.place.name.to_lowercase().contains(&q) || p.folder.as_ref().is_some_and(|f| f.to_lowercase().contains(&q))).collect();
        if shown.is_empty() {
            ui.label(muted(tr!("Nada coincide con la búsqueda.")));
            return;
        }
        let ctx = ui.ctx().clone();
        egui::Frame::new().fill(theme::col_bg()).corner_radius(8.0).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("places").min_scrolled_height(320.0).max_height(320.0).auto_shrink([false, false]).show(ui, |ui| {
                let mut header: Option<(bool, Option<&str>)> = None;
                // Iconos aún descargándose: la descarga avisa al overlay, no a esta ventana.
                let mut pending = false;
                for p in shown {
                    // Encabezados: «Servidores» / «Mensajes directos» y el nombre de cada carpeta.
                    let h = (p.place.guild, p.folder.as_deref());
                    if header.map(|x| x.0) != Some(h.0) {
                        ui.add_space(4.0);
                        ui.label(RichText::new(if h.0 { tr!("Servidores") } else { tr!("Mensajes directos") }).color(col_muted()).size(12.0).strong());
                    }
                    if header != Some(h) {
                        if let Some(f) = h.1 {
                            ui.label(RichText::new(format!("{} {f}", ic::FOLDER)).family(theme::icons_family()).color(col_muted()).size(12.0));
                        }
                    }
                    header = Some(h);
                    let on = is_in(chosen, &p.place);
                    let (resp, wait) = self.place_row(ui, &ctx, p, on, false);
                    pending |= wait;
                    if resp.clicked() {
                        if on {
                            chosen.retain(|x| !(x.guild == p.place.guild && x.id == p.place.id));
                        } else {
                            chosen.push(p.place.clone());
                        }
                    }
                }
                if pending {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
                }
            });
        });
        ui.label(muted(tr!("En el orden de tu barra de servidores de Discord, con sus carpetas; los DMs, del más reciente al más antiguo.")));
    }

    // ================================================================ Apariencia
    fn look(&mut self, ui: &mut Ui, shared: &SharedRef) {
        use crate::config::{BorderStyle, ThemePreset};
        Self::header(ui, tr!("Apariencia"), tr!("Los colores de Horizon y los efectos que se pintan encima de Discord. Discord no se toca: todo va en el overlay."));
        let orig = shared.cfg().overlay.look.clone();
        let mut l = orig.clone();

        section(ui, tr!("Fondo del panel"), tr!("El fondo de esta ventana y de las tarjetas que Horizon pinta sobre Discord."));
        card(ui, "", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
                for t in crate::config::PanelTheme::ALL {
                    let on = l.panel == t;
                    let (rect, resp) = ui.allocate_exact_size(vec2(118.0, 78.0), egui::Sense::click());
                    let sf = theme::surface_of(t.index());
                    let p = ui.painter();
                    // Muestra: el fondo del tema con una tarjeta, dos líneas de texto y el acento.
                    p.rect_filled(rect, 8.0, sf.bg);
                    let inner = Rect::from_min_size(rect.min + vec2(10.0, 10.0), vec2(rect.width() - 20.0, 34.0));
                    p.rect_filled(inner, 5.0, sf.card);
                    p.rect_filled(Rect::from_min_size(inner.min + vec2(8.0, 8.0), vec2(52.0, 6.0)), 3.0, sf.text);
                    p.rect_filled(Rect::from_min_size(inner.min + vec2(8.0, 20.0), vec2(36.0, 5.0)), 3.0, sf.muted);
                    p.rect_filled(Rect::from_min_size(pos2(inner.right() - 26.0, inner.top() + 10.0), vec2(18.0, 12.0)), 3.0, theme::readable_on(theme::accent(), sf.card, 3.0));
                    p.text(pos2(rect.center().x, rect.bottom() - 15.0), egui::Align2::CENTER_CENTER, t.label(), egui::FontId::proportional(13.0), sf.text);
                    let ring = if on { theme::accent() } else if resp.hovered() { col_muted() } else { col_border() };
                    p.rect_stroke(rect, 8.0, egui::Stroke::new(if on { 2.0 } else { 1.0 }, ring), egui::StrokeKind::Inside);
                    if resp.has_focus() {
                        p.rect_stroke(rect.expand(2.0), 10.0, egui::Stroke::new(1.5, theme::accent()), egui::StrokeKind::Outside);
                    }
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        l.panel = t;
                    }
                }
            });
            ui.add_space(6.0);
            ui.separator();
            toggle_row(ui, tr!("Cambiar solo según la hora"), tr!("Claro de día y el fondo elegido arriba de noche (si eliges Claro, de noche se usa Azul noche)."), &mut l.auto_panel);
            if l.auto_panel {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr!("El día empieza a las")).color(col_text()));
                    ui.add(egui::DragValue::new(&mut l.day_start).range(0..=23).suffix(":00"));
                    ui.add_space(12.0);
                    ui.label(RichText::new(tr!("y la noche a las")).color(col_text()));
                    ui.add(egui::DragValue::new(&mut l.night_start).range(0..=23).suffix(":00"));
                });
                use chrono::Timelike;
                let now = l.panel_at(chrono::Local::now().hour());
                ui.label(muted(tr!("Ahora toca: {}", now.label())));
            }
        });

        ui.add_space(14.0);
        section(ui, tr!("Tema"), tr!("Colores del panel y de todo lo que Horizon pinta sobre Discord: marcas, transiciones, listas y marco."));
        card(ui, "", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
                for t in ThemePreset::ALL {
                    let [a, b] = t.colors(l.custom).map(|c| Color32::from_rgb(c[0], c[1], c[2]));
                    let (rect, resp) = ui.allocate_exact_size(vec2(92.0, 70.0), egui::Sense::click());
                    let on = l.theme == t;
                    let p = ui.painter();
                    let fill = if resp.hovered() { col_border() } else { col_card_hi() };
                    p.rect_filled(rect, 8.0, fill);
                    if on {
                        p.rect_stroke(rect, 8.0, egui::Stroke::new(1.5, a), egui::StrokeKind::Inside);
                    }
                    if resp.has_focus() {
                        p.rect_stroke(rect.expand(2.0), 10.0, egui::Stroke::new(1.5, theme::accent()), egui::StrokeKind::Outside);
                    }
                    // Muestra: el rombo del logo con los dos colores del tema.
                    let c = pos2(rect.center().x, rect.top() + 26.0);
                    let mut mesh = egui::Mesh::default();
                    for (pt, col) in [(c + vec2(0.0, -14.0), a), (c + vec2(14.0, 0.0), a), (c + vec2(0.0, 14.0), b), (c + vec2(-14.0, 0.0), b)] {
                        mesh.colored_vertex(pt, col);
                    }
                    mesh.add_triangle(0, 1, 2);
                    mesh.add_triangle(0, 2, 3);
                    p.add(egui::Shape::mesh(mesh));
                    p.text(pos2(rect.center().x, rect.bottom() - 13.0), egui::Align2::CENTER_CENTER, t.label(), egui::FontId::proportional(13.0), if on { col_text() } else { col_muted() });
                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if resp.clicked() {
                        l.theme = t;
                    }
                }
            });
            if l.theme == ThemePreset::Custom {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr!("Acento")).color(col_text()));
                    ui.color_edit_button_srgb(&mut l.custom[0]);
                    ui.add_space(12.0);
                    ui.label(RichText::new(tr!("Segundo color")).color(col_text()));
                    ui.color_edit_button_srgb(&mut l.custom[1]);
                });
                ui.label(muted(tr!("El texto de los botones pasa a blanco o negro según cuál se lea mejor sobre tu acento.")).size(12.5));
            }
        });

        ui.add_space(14.0);
        section(ui, tr!("Sobre Discord"), tr!("Efectos que se pintan encima de la ventana de Discord."));
        card(ui, "", |ui| {
            ui.label(RichText::new(tr!("Marco de la ventana")).color(col_text()));
            const BORDERS: [BorderStyle; 4] = [BorderStyle::Off, BorderStyle::Line, BorderStyle::Glow, BorderStyle::Flow];
            let mut i = BORDERS.iter().position(|b| *b == l.border).unwrap_or(0);
            if theme::segmented(ui, &mut i, &[tr!("Sin marco"), tr!("Línea"), tr!("Resplandor"), tr!("En movimiento")]) {
                l.border = BORDERS[i];
            }
            ui.label(muted(match l.border {
                BorderStyle::Off => tr!("Discord sin marco."),
                BorderStyle::Line => tr!("Una línea fina por el borde, del acento al segundo color."),
                BorderStyle::Glow => tr!("La línea con un resplandor suave hacia dentro."),
                BorderStyle::Flow => tr!("Los colores recorren el borde despacio (una vuelta cada 8 s)."),
            }));
            if l.border == BorderStyle::Flow && !theme::motion() {
                ui.label(RichText::new(tr!("Las animaciones de Windows están desactivadas: el marco se queda quieto.")).color(col_warn()).size(12.5));
            }
            if l.border != BorderStyle::Off {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr!("Redondeo")).color(col_text()));
                    ui.add(egui::Slider::new(&mut l.border_radius, 0.0..=40.0).show_value(false));
                    ui.label(muted(if l.border_radius < 0.5 { tr!("esquinas rectas").to_string() } else { tr!("{:.0} px", l.border_radius) }));
                });
                // Qué esquinas: un cuadro con un botón en cada una, como la ventana.
                ui.label(RichText::new(tr!("Esquinas redondeadas")).color(col_text()));
                ui.horizontal(|ui| {
                    // Una ventana en miniatura: su contorno sigue las esquinas elegidas y cada
                    // esquina tiene su propio botón dentro.
                    let (rect, _) = ui.allocate_exact_size(vec2(150.0, 88.0), egui::Sense::hover());
                    let inner = rect.shrink(2.0);
                    let rad = 16.0;
                    let radii = l.border_corners.map(|on| if on { rad } else { 0.0 });
                    let cr = egui::CornerRadius { nw: radii[0] as u8, ne: radii[1] as u8, se: radii[2] as u8, sw: radii[3] as u8 };
                    ui.painter().rect(inner, cr, Color32::from_rgb(0x0E, 0x13, 0x20), egui::Stroke::new(1.5, theme::accent()), egui::StrokeKind::Inside);
                    let names = [tr!("Arriba izquierda"), tr!("Arriba derecha"), tr!("Abajo derecha"), tr!("Abajo izquierda")];
                    let spots = [inner.left_top(), inner.right_top(), inner.right_bottom(), inner.left_bottom()];
                    for k in 0..4 {
                        let b = egui::Rect::from_center_size(spots[k] + (inner.center() - spots[k]).normalized() * 22.0, vec2(20.0, 20.0));
                        let resp = ui.interact(b, ui.id().with(("corner", k)), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(names[k]);
                        let on = l.border_corners[k];
                        if on {
                            ui.painter().rect_filled(b, 5.0, theme::accent());
                        } else {
                            ui.painter().rect(b, 5.0, if resp.hovered() { col_card_hi() } else { Color32::from_rgb(0x1A, 0x22, 0x36) }, egui::Stroke::new(1.5, Color32::from_rgb(0x4A, 0x57, 0x78)), egui::StrokeKind::Inside);
                        }
                        if resp.has_focus() {
                            ui.painter().rect_stroke(b.expand(2.0), 6.0, egui::Stroke::new(1.5, theme::accent()), egui::StrokeKind::Outside);
                        }
                        if on {
                            ui.painter().text(b.center(), egui::Align2::CENTER_CENTER, ic::CHECK, theme::icon_font(10.0), theme::col_on_accent());
                        }
                        if resp.clicked() {
                            l.border_corners[k] = !on;
                        }
                    }
                    ui.vertical(|ui| {
                        if theme::secondary(ui, None, tr!("Todas")).clicked() {
                            l.border_corners = [true; 4];
                        }
                        if theme::secondary(ui, None, tr!("Solo abajo")).clicked() {
                            l.border_corners = [false, false, true, true];
                        }
                    });
                });
                ui.label(muted(tr!("Para que encaje con la ventana de Windows o con una pantalla de esquinas redondeadas.")));
            }
            ui.separator();
            toggle_row(ui, tr!("Onda al hacer clic"), tr!("Un rombo que crece y se apaga donde haces clic dentro de Discord"), &mut l.ripple);
            ui.separator();
            toggle_row(ui, tr!("Nombres de voz en degradado"), tr!("Con «Colores de rol en voz»: el nombre pasa del color del rol a uno más claro"), &mut l.name_gradient);
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr!("Velo de color")).color(col_text()));
                ui.add(egui::Slider::new(&mut l.tint, 0.0..=0.2).show_value(false));
                ui.label(muted(if l.tint <= 0.0 { tr!("apagado").to_string() } else { format!("{:.0} %", l.tint * 100.0) }));
            });
            ui.label(muted(tr!("Tiñe Discord entero con el acento. Por encima del 10 % el texto de Discord pierde contraste.")));
        });

        // ---- Transiciones al cambiar de canal
        ui.add_space(14.0);
        section(ui, tr!("Transiciones de canal"), tr!("Al cambiar de canal o de servidor, una animación corta sobre la zona del chat y una etiqueta con el nombre del canal."));
        {
            use crate::config::TransitionStyle;
            let orig_tr = shared.cfg().overlay.transition.clone();
            let mut tr = orig_tr.clone();
            let mut on = tr.style != TransitionStyle::Off;
            let mut preview = false;
            card(ui, "", |ui| {
                let was = on;
                toggle_row(ui, tr!("Transiciones de canal"), "", &mut on);
                if on != was {
                    tr.style = if on { TransitionStyle::Prism } else { TransitionStyle::Off };
                }
                if on {
                    ui.separator();
                    transition_ui(ui, &mut tr, &mut preview);
                }
            });
            if preview {
                shared.rt().nav = Some(crate::state::NavEvent { at: Instant::now(), channel: tr!("Vista previa").into(), server: APP_NAME.into(), bg: None });
            }
            if tr != orig_tr {
                shared.edit_cfg(|cfg| cfg.overlay.transition = tr);
            }
        }

        // ---- Al escribir y al enviar mensajes
        ui.add_space(14.0);
        section(ui, tr!("Al escribir y enviar"), tr!("Efectos en el cuadro de mensaje de Discord: donde está el cursor cada vez que escribes y al enviar."));
        card(ui, "", |ui| {
            use crate::config::{BrandColors, SendFx, TypingFx};
            let fc = &mut l.composer;
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr!("Al escribir")).color(col_text()));
                const TYPING: [TypingFx; 4] = [TypingFx::Off, TypingFx::Sparks, TypingFx::Diamonds, TypingFx::Trail];
                let mut i = TYPING.iter().position(|s| *s == fc.typing).unwrap_or(0);
                if theme::segmented(ui, &mut i, &[tr!("Nada"), tr!("Chispas"), tr!("Rombos"), tr!("Estela")]) {
                    fc.typing = TYPING[i];
                }
            });
            ui.label(muted(match fc.typing {
                TypingFx::Off => tr!("Sin efecto al escribir."),
                TypingFx::Sparks => tr!("Chispas que saltan desde el cursor con cada tecla."),
                TypingFx::Diamonds => tr!("Un rombo pequeño sube desde el cursor y se apaga."),
                TypingFx::Trail => tr!("Una línea de luz bajo lo último que has escrito."),
            }));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr!("Al enviar")).color(col_text()));
                const SEND: [SendFx; 4] = [SendFx::Off, SendFx::Launch, SendFx::Burst, SendFx::Sweep];
                let mut i = SEND.iter().position(|s| *s == fc.send).unwrap_or(0);
                if theme::segmented(ui, &mut i, &[tr!("Nada"), tr!("Despegue"), tr!("Estallido"), tr!("Barrido")]) {
                    fc.send = SEND[i];
                }
            });
            ui.label(muted(match fc.send {
                SendFx::Off => tr!("Sin efecto al enviar."),
                SendFx::Launch => tr!("Un rombo sale disparado hacia el chat con una estela."),
                SendFx::Burst => tr!("Rombos y chispas estallan desde el final del mensaje."),
                SendFx::Sweep => tr!("Un reflejo de luz cruza el cuadro y su borde se ilumina."),
            }));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr!("Borde mientras escribes")).color(col_text()));
                const STYLES: [BorderStyle; 4] = [BorderStyle::Off, BorderStyle::Line, BorderStyle::Glow, BorderStyle::Flow];
                let mut i = STYLES.iter().position(|s| *s == fc.border).unwrap_or(0);
                if theme::segmented(ui, &mut i, &[tr!("Sin borde"), tr!("Línea"), tr!("Resplandor"), tr!("En movimiento")]) {
                    fc.border = STYLES[i];
                }
            });
            ui.label(muted(tr!("El borde de la caja del mensaje se enciende mientras tiene el foco y se apaga al salir.")));
            if fc.active() {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr!("Color")).color(col_text()));
                    const MODES: [BrandColors; 3] = [BrandColors::Theme, BrandColors::Custom, BrandColors::Solid];
                    let mut i = MODES.iter().position(|m| *m == fc.colors).unwrap_or(0);
                    if theme::segmented(ui, &mut i, &[tr!("Degradado del tema"), tr!("Degradado propio"), tr!("Color liso")]) {
                        fc.colors = MODES[i];
                    }
                });
                match fc.colors {
                    BrandColors::Custom => {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(tr!("De")).color(col_text()));
                            ui.color_edit_button_srgb(&mut fc.custom[0]);
                            ui.label(RichText::new("a").color(col_text()));
                            ui.color_edit_button_srgb(&mut fc.custom[1]);
                            if theme::secondary(ui, Some(ic::SWITCH), tr!("Invertir")).clicked() {
                                fc.custom.swap(0, 1);
                            }
                        });
                    }
                    BrandColors::Solid => {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(tr!("Color")).color(col_text()));
                            ui.color_edit_button_srgb(&mut fc.custom[0]);
                        });
                    }
                    BrandColors::Theme => {}
                }
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr!("Tamaño")).color(col_text()));
                    ui.add(egui::Slider::new(&mut fc.size, 0.6..=1.6).show_value(false));
                    ui.label(muted(format!("{:.0} %", fc.size * 100.0)));
                });
                ui.add_space(6.0);
                let ends = fc.ends(l.theme.colors(l.custom)).map(|c| Color32::from_rgb(c[0], c[1], c[2]));
                // Solo depuración: HZ_FX_PREVIEW repite la vista previa sola (capturas).
                if cfg!(debug_assertions) && self.fx_preview.is_none() && std::env::var_os("HZ_FX_PREVIEW").is_some() {
                    self.fx_preview = Some(Instant::now());
                }
                composer_preview(ui, fc, ends, &mut self.fx_preview);
                if !theme::motion() {
                    ui.label(RichText::new(tr!("Las animaciones de Windows están desactivadas: estos efectos no se ven.")).color(col_warn()).size(12.5));
                }
                ui.label(muted(tr!("Horizon mira cuántas letras tiene el cuadro y dónde está el cursor, con la accesibilidad de Windows, y si pulsas Intro, para saber que has enviado. No lee el resto del teclado ni guarda lo que escribes.")));
            }
        });

        // ---- Ambiente y ratón
        ui.add_space(14.0);
        section(ui, tr!("Ambiente y ratón"), tr!("Partículas sobre Discord y una estela detrás del ratón, con los colores del tema."));
        card(ui, "", |ui| {
            use crate::config::{Ambient, CursorTrail};
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr!("Ambiente")).color(col_text()));
                const AMB: [Ambient; 5] = [Ambient::Off, Ambient::Snow, Ambient::Stars, Ambient::Fireflies, Ambient::Petals];
                let mut i = AMB.iter().position(|s| *s == l.ambient).unwrap_or(0);
                if theme::segmented(ui, &mut i, &[tr!("Nada"), tr!("Nieve"), tr!("Estrellas"), tr!("Luciérnagas"), tr!("Pétalos")]) {
                    l.ambient = AMB[i];
                }
            });
            ui.label(muted(match l.ambient {
                Ambient::Off => tr!("Sin partículas."),
                Ambient::Snow => tr!("Copos que caen despacio y se mecen; los cercanos, más grandes y rápidos."),
                Ambient::Stars => tr!("Rombos diminutos que titilan y suben muy despacio."),
                Ambient::Fireflies => tr!("Puntos de luz que flotan despacio y se encienden y apagan, cada uno a su ritmo."),
                Ambient::Petals => tr!("Pétalos que caen girando y se mecen, con los colores del tema."),
            }));
            if l.ambient != Ambient::Off {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr!("Cantidad")).color(col_text()));
                    ui.add(egui::Slider::new(&mut l.ambient_amount, 0.2..=1.0).show_value(false));
                    ui.label(muted(format!("{:.0} %", l.ambient_amount * 100.0)));
                });
                ui.label(muted(tr!("Se pinta unas 30 veces por segundo mientras Discord está a la vista: usa algo más de procesador.")));
            }
            ui.add_space(4.0);
            toggle_row(ui, tr!("Quién habla, con brillo"), tr!("Dos anillos que laten alrededor del avatar de quien habla en la lista de voz, por fuera del anillo verde de Discord. Necesita la voz conectada."), &mut l.speak_glow);
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr!("Estela del ratón")).color(col_text()));
                const TRAIL: [CursorTrail; 3] = [CursorTrail::Off, CursorTrail::Diamonds, CursorTrail::Comet];
                let mut i = TRAIL.iter().position(|s| *s == l.cursor_trail).unwrap_or(0);
                if theme::segmented(ui, &mut i, &[tr!("Nada"), tr!("Rombos"), tr!("Cometa")]) {
                    l.cursor_trail = TRAIL[i];
                }
            });
            ui.label(muted(match l.cursor_trail {
                CursorTrail::Off => tr!("Sin estela."),
                CursorTrail::Diamonds => tr!("Rombos pequeños que se quedan atrás y se apagan."),
                CursorTrail::Comet => tr!("Una cola de luz que se afina detrás del ratón."),
            }));
            if l.ambient != Ambient::Off || l.cursor_trail != CursorTrail::Off {
                ui.add_space(6.0);
                let ends = l.theme.colors(l.custom).map(|c| Color32::from_rgb(c[0], c[1], c[2]));
                ambient_preview(ui, l.ambient, l.ambient_amount, l.cursor_trail, ends, &mut self.trail_preview);
                if !theme::motion() {
                    ui.label(RichText::new(tr!("Las animaciones de Windows están desactivadas: estos efectos no se ven.")).color(col_warn()).size(12.5));
                }
            }
        });

        // ---- Cursor propio dentro de Discord
        ui.add_space(14.0);
        section(ui, tr!("Cursor en Discord"), tr!("Un cursor descargado (.cur o .ani) que solo se ve con el ratón encima de Discord."));
        if let Some((role, got)) = self.picked_cursor.lock().unwrap().take() {
            match got {
                Ok(p) => {
                    *[&mut l.cursor.normal, &mut l.cursor.link, &mut l.cursor.text][role] = p;
                    l.cursor.enabled = true;
                    self.cursor_err = None;
                }
                Err(e) => self.cursor_err = Some(e),
            }
        }
        let picker = self.picked_cursor.clone();
        let cursor_tex = &mut self.cursor_tex;
        let cursor_err = &self.cursor_err;
        card(ui, "", |ui| {
            let c = &mut l.cursor;
            toggle_row(ui, tr!("Usar cursor propio"), tr!("Al salir de Discord vuelve el tuyo de Windows."), &mut c.enabled);
            ui.add_enabled_ui(c.enabled, |ui| {
                let roles: [(&str, &str, &mut String); 3] = [
                    ("normal", tr!("Flecha normal"), &mut c.normal),
                    ("link", tr!("Mano (enlaces y botones)"), &mut c.link),
                    ("text", tr!("Escribir texto"), &mut c.text),
                ];
                for (k, (key, label, path)) in roles.into_iter().enumerate() {
                    ui.horizontal(|ui| {
                        // Vista previa sobre el fondo de Discord.
                        let (rect, _) = ui.allocate_exact_size(vec2(40.0, 40.0), egui::Sense::hover());
                        ui.painter().rect_filled(rect, 6.0, Color32::from_rgb(0x31, 0x33, 0x38));
                        let tex = (!path.is_empty()).then(|| {
                            cursor_tex
                                .entry(path.clone())
                                .or_insert_with(|| crate::cursor::preview(path).map(|(size, px)| ui.ctx().load_texture(format!("cursor-{path}"), egui::ColorImage::from_rgba_unmultiplied(size, &px), egui::TextureOptions::LINEAR)))
                                .clone()
                        });
                        match tex.flatten() {
                            Some(t) => {
                                let s = t.size_vec2() / ui.ctx().pixels_per_point();
                                let k = (32.0 / s.x.max(s.y)).min(1.0);
                                ui.painter().image(t.id(), Rect::from_min_size(rect.min + vec2(4.0, 4.0), s * k), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                            }
                            None => {
                                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, if path.is_empty() { "-" } else { "?" }, egui::FontId::proportional(14.0), col_muted());
                            }
                        }
                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            ui.label(RichText::new(label).color(col_text()));
                            ui.label(muted(if path.is_empty() { tr!("El de Windows").to_string() } else { tr!("Propio").to_string() }));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if !path.is_empty() && theme::secondary(ui, Some(ic::CLOSE), tr!("Quitar")).clicked() {
                                path.clear();
                            }
                            if theme::secondary(ui, Some(ic::FOLDER), tr!("Elegir archivo")).clicked() {
                                let (ctx, picker) = (ui.ctx().clone(), picker.clone());
                                std::thread::spawn(move || {
                                    if let Some(p) = crate::win::pick_cursor() {
                                        *picker.lock().unwrap() = Some((k, crate::cursor::import(&p, key)));
                                        ctx.request_repaint();
                                    }
                                });
                            }
                        });
                    });
                }
                if let Some(e) = cursor_err {
                    ui.label(RichText::new(e.as_str()).color(col_warn()).size(12.5));
                }
                ui.label(muted(tr!("Sirven los .cur y .ani de las webs de cursores. Se guarda una copia en la carpeta de Horizon.")));
                ui.label(muted(tr!("Windows no deja cambiar el cursor de una sola ventana: se cambia el del sistema al entrar en Discord y se devuelve al salir. Si Horizon se cerrara de golpe, se devuelve al abrirlo otra vez.")));
            });
        });

        // ---- Marca en la barra de título de Discord
        ui.add_space(14.0);
        section(ui, tr!("Marca de Horizon"), tr!("En la barra de título de Discord, junto a las flechas: así siempre ves que Horizon está activo. Un clic en ella abre este panel."));
        let logo = self.logo.as_ref().map(|t| t.id());
        card(ui, "", |ui| {
            use crate::config::BrandColors;
            let b = &mut l.brand;
            toggle_row(ui, tr!("Mostrar la marca"), "", &mut b.enabled);
            ui.add_enabled_ui(b.enabled, |ui| {
                // Vista previa sobre un fondo como el de la barra de título de Discord.
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().min(360.0), 40.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 8.0, Color32::from_rgb(0x1E, 0x1F, 0x2E));
                let (_, moving) = crate::marks::paint_brand(ui.ctx(), ui.painter(), b, l.theme.colors(l.custom), pos2(rect.left() + 10.0, rect.center().y), b.logo.then_some(logo).flatten(), None);
                if moving {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr!("Texto")).color(col_text()));
                    let edit = ui.add(egui::TextEdit::singleline(&mut b.text).char_limit(24).hint_text("Horizon").desired_width(200.0));
                    edit.on_hover_text(tr!("Hasta 24 caracteres. Vacío: «Horizon»."));
                    if b.text != "Horizon" && theme::secondary(ui, Some(ic::REFRESH), tr!("Restablecer")).clicked() {
                        b.text = "Horizon".into();
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr!("Color")).color(col_text()));
                    const MODES: [BrandColors; 3] = [BrandColors::Theme, BrandColors::Custom, BrandColors::Solid];
                    let mut i = MODES.iter().position(|m| *m == b.colors).unwrap_or(0);
                    if theme::segmented(ui, &mut i, &[tr!("Degradado del tema"), tr!("Degradado propio"), tr!("Color liso")]) {
                        b.colors = MODES[i];
                    }
                });
                match b.colors {
                    BrandColors::Custom => {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(tr!("De")).color(col_text()));
                            ui.color_edit_button_srgb(&mut b.custom[0]);
                            ui.label(RichText::new("a").color(col_text()));
                            ui.color_edit_button_srgb(&mut b.custom[1]);
                            if theme::secondary(ui, Some(ic::SWITCH), tr!("Invertir")).clicked() {
                                b.custom.swap(0, 1);
                            }
                        });
                    }
                    BrandColors::Solid => {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(tr!("Color")).color(col_text()));
                            ui.color_edit_button_srgb(&mut b.custom[0]);
                        });
                    }
                    BrandColors::Theme => {
                        ui.label(muted(tr!("Usa los dos colores del tema elegido arriba, con el centro un poco más claro.")));
                    }
                }
                ui.add_enabled_ui(b.colors != BrandColors::Solid, |ui| {
                    toggle_row(ui, tr!("Degradado en movimiento"), tr!("Los colores van y vuelven por el texto despacio (6 s); se queda quieto con las animaciones de Windows desactivadas"), &mut b.animated);
                });
                toggle_row(ui, tr!("Logo delante del texto"), "", &mut b.logo);
                toggle_row(ui, tr!("Negrita"), "", &mut b.bold);
            });
        });

        // ---- Icono del botón de inicio (arriba a la izquierda de Discord)
        ui.add_space(14.0);
        section(ui, tr!("Icono del botón de inicio"), tr!("Cambia el logo de Discord de arriba a la izquierda (el botón de mensajes directos). El botón sigue funcionando igual."));
        if let Some(p) = self.picked_icon.lock().unwrap().take() {
            l.home_icon.path = p;
        }
        let picker = self.picked_icon.clone();
        card(ui, "", |ui| {
            let hi = &mut l.home_icon;
            toggle_row(ui, tr!("Cambiar el icono"), "", &mut hi.enabled);
            ui.add_enabled_ui(hi.enabled, |ui| {
                let name = std::path::Path::new(hi.path.trim()).file_name().map(|n| n.to_string_lossy().into_owned());
                match &name {
                    Some(n) if std::path::Path::new(hi.path.trim()).is_file() => {
                        ui.label(RichText::new(tr!("Imagen: {}", n)).color(col_text()));
                    }
                    Some(n) => {
                        ui.label(RichText::new(tr!("No se encuentra «{}»: se usa el logo de Horizon.", n)).color(col_warn()).size(12.5));
                    }
                    None => {
                        ui.label(RichText::new(tr!("Imagen: logo de Horizon")).color(col_text()));
                    }
                }
                ui.horizontal(|ui| {
                    if theme::secondary(ui, Some(ic::FOLDER), tr!("Elegir imagen")).clicked() {
                        let ctx = ui.ctx().clone();
                        std::thread::spawn(move || {
                            if let Some(p) = crate::win::pick_image() {
                                *picker.lock().unwrap() = Some(p);
                                ctx.request_repaint();
                            }
                        });
                    }
                    if name.is_some() && theme::secondary(ui, Some(ic::REFRESH), tr!("Volver al de Horizon")).clicked() {
                        hi.path.clear();
                    }
                });
                ui.label(muted(tr!("PNG, GIF o APNG; los animados se mueven. Se recorta con la misma forma que el botón de Discord.")));
            });
            ui.separator();
            // ---- Reborde (también con el logo de Discord)
            ui.horizontal(|ui| {
                // Vista previa: el botón sobre el fondo de la barra de servidores de Discord.
                let (rect, _) = ui.allocate_exact_size(vec2(76.0, 76.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 10.0, Color32::from_rgb(0x1E, 0x1F, 0x2E));
                let btn = Rect::from_center_size(rect.center(), vec2(44.0, 44.0));
                ui.painter().add(egui::Shape::mesh(crate::avatars::squircle(btn, Color32::from_rgb(0x10, 0x15, 0x22), None)));
                // Con el icono propio apagado se ve el logo de Discord: aquí el botón queda vacío.
                if let (true, Some(t)) = (hi.enabled, logo) {
                    ui.painter().image(t, btn.shrink(btn.width() * 0.12), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                let ends = hi.ring_ends(l.theme.colors(l.custom)).map(|c| Color32::from_rgb(c[0], c[1], c[2]));
                let time = ui.input(|i| i.time);
                if crate::marks::paint_border(ui.painter(), &crate::avatars::squircle_path(btn, 1.0), hi.ring, ends, hi.ring_width, true, 4.0, time, 1.0 / ui.ctx().pixels_per_point()) {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
                }
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.label(RichText::new(tr!("Reborde del botón")).color(col_text()));
                    const STYLES: [BorderStyle; 4] = [BorderStyle::Off, BorderStyle::Line, BorderStyle::Glow, BorderStyle::Flow];
                    let mut i = STYLES.iter().position(|s| *s == hi.ring).unwrap_or(0);
                    if theme::segmented(ui, &mut i, &[tr!("Sin reborde"), tr!("Línea"), tr!("Resplandor"), tr!("En movimiento")]) {
                        hi.ring = STYLES[i];
                    }
                });
            });
            if hi.ring != BorderStyle::Off {
                use crate::config::BrandColors;
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr!("Color")).color(col_text()));
                    const MODES: [BrandColors; 3] = [BrandColors::Theme, BrandColors::Custom, BrandColors::Solid];
                    let mut i = MODES.iter().position(|m| *m == hi.ring_colors).unwrap_or(0);
                    if theme::segmented(ui, &mut i, &[tr!("Degradado del tema"), tr!("Degradado propio"), tr!("Color liso")]) {
                        hi.ring_colors = MODES[i];
                    }
                });
                match hi.ring_colors {
                    BrandColors::Custom => {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(tr!("De")).color(col_text()));
                            ui.color_edit_button_srgb(&mut hi.ring_custom[0]);
                            ui.label(RichText::new("a").color(col_text()));
                            ui.color_edit_button_srgb(&mut hi.ring_custom[1]);
                            if theme::secondary(ui, Some(ic::SWITCH), tr!("Invertir")).clicked() {
                                hi.ring_custom.swap(0, 1);
                            }
                        });
                    }
                    BrandColors::Solid => {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(tr!("Color")).color(col_text()));
                            ui.color_edit_button_srgb(&mut hi.ring_custom[0]);
                        });
                    }
                    BrandColors::Theme => {}
                }
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr!("Grosor")).color(col_text()));
                    ui.add(egui::Slider::new(&mut hi.ring_width, 1.0..=4.0).show_value(false));
                    ui.label(muted(format!("{:.1} px", hi.ring_width)));
                });
                ui.label(muted(match hi.ring {
                    BorderStyle::Glow => tr!("La línea con un resplandor suave hacia fuera."),
                    BorderStyle::Flow => tr!("Los colores dan la vuelta al botón despacio (una vuelta cada 4 s)."),
                    _ => tr!("Una línea alrededor del botón, de un color al otro."),
                }));
                if hi.ring == BorderStyle::Flow && !theme::motion() {
                    ui.label(RichText::new(tr!("Las animaciones de Windows están desactivadas: el reborde se queda quieto.")).color(col_warn()).size(12.5));
                }
            }
        });

        if l != orig {
            shared.edit_cfg(|cfg| cfg.overlay.look = l);
        }
    }

    fn detect(&mut self, ui: &mut Ui, shared: &SharedRef) {
        Self::header(ui, tr!("Detección"), tr!("De dónde salen los datos y qué quieres que se avise."));
        theme::notice(
            ui,
            ic::INFO,
            accent(),
            tr!("Horizon no intercepta el tráfico de red de Discord ni usa tu token: lee la caché que Discord guarda en tu disco y lo que se ve en pantalla. Por eso no puede bloquear ni alterar nada."),
        );
        ui.add_space(12.0);
        section(ui, tr!("Fuentes"), "");
        let (accounts, dirs, last, ms, status, adorn_ms, discord, voice, voice_err) = {
            let rt = shared.rt();
            (rt.accounts.clone(), rt.cache_dirs.clone(), rt.cache_last_sync, rt.cache_sync_ms, rt.cache_status.clone(), rt.adorn.scan_ms, rt.discord, rt.voice_status, rt.voice_error.clone())
        };
        card(ui, "", |ui| {
            // Caché
            ui.horizontal(|ui| {
                ui.label(theme::icon(ic::FOLDER, 16.0).color(accent()));
                ui.label(semibold(tr!("Caché local de Discord"), 14.5).color(col_text()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    theme::status_pill(ui, if accounts.is_empty() { ServiceStatus::Error } else { ServiceStatus::On });
                });
            });
            ui.label(muted(tr!("Mensajes borrados y editados, amistades, servidores, grupos, cambios de nombre y canales ocultos.")));
            if accounts.is_empty() {
                ui.label(RichText::new(if status.is_empty() { tr!("Buscando…").to_string() } else { status }).color(col_err()).size(13.0));
            } else {
                let names: Vec<String> = accounts.iter().map(|(_, n)| n.clone()).collect();
                ui.label(RichText::new(tr!("Cuentas: {}", names.join(", "))).color(col_text()).size(13.0));
                let ago = last.map(|t| tr!("hace {} s", t.elapsed().as_secs())).unwrap_or_else(|| tr!("todavía no").into());
                ui.label(muted(tr!("Última lectura {} · {} ms. Solo se lee cuando Discord guarda algo nuevo.", ago, ms)));
            }
            for d in &dirs {
                ui.label(RichText::new(d).monospace().size(12.0).color(col_muted()));
            }
            ui.separator();
            // Pantalla
            ui.horizontal(|ui| {
                ui.label(theme::icon(ic::EYE, 16.0).color(accent()));
                ui.label(semibold(tr!("Pantalla (accesibilidad de Windows)"), 14.5).color(col_text()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let s = if !discord.found || discord.minimized { ServiceStatus::Off } else if adorn_ms > 0 { ServiceStatus::On } else { ServiceStatus::Connecting };
                    theme::status_pill(ui, s);
                });
            });
            ui.label(muted(tr!("Dónde está cada cosa para pintar encima, y confirma borrados que la caché sola no distingue de una limpieza.")));
            if adorn_ms > 0 {
                ui.label(muted(tr!("Cada lectura tarda {} ms; más despacio con Discord en segundo plano.", adorn_ms)));
            }
            ui.separator();
            // RPC
            ui.horizontal(|ui| {
                ui.label(theme::icon(ic::VOLUME, 16.0).color(accent()));
                ui.label(semibold(tr!("RPC local de Discord"), 14.5).color(col_text()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| theme::status_pill(ui, voice));
            });
            ui.label(muted(tr!("Quién habla en tu canal de voz. Es la conexión oficial que usan StreamKit y OBS; requiere tu aplicación.")));
            if !voice_err.is_empty() {
                ui.label(muted(voice_err));
            }
        });

        ui.add_space(14.0);
        section(ui, tr!("Mensajes"), "");
        let orig = shared.cfg().logger.clone();
        let mut c = orig.clone();
        card(ui, "", |ui| {
            toggle_row(ui, tr!("Registrar mensajes borrados y editados"), tr!("Se guardan en la pestaña Registro y en un archivo de tu carpeta de datos"), &mut c.enabled);
            ui.separator();
            toggle_row(ui, tr!("Confirmar con la pantalla"), tr!("Si un mensaje desaparece de la caché sin estar claro si se borró, espera unos segundos a ver si desaparece también del chat"), &mut c.ui_confirm);
            ui.separator();
            ui.columns(2, |cols| {
                toggle_row(&mut cols[0], tr!("Avisar de borrados"), "", &mut c.notify_deleted);
                toggle_row(&mut cols[1], tr!("Avisar de ediciones"), "", &mut c.notify_edited);
                toggle_row(&mut cols[0], tr!("Ignorar bots"), "", &mut c.ignore_bots);
                toggle_row(&mut cols[1], tr!("Ignorar mis mensajes"), "", &mut c.ignore_self);
            });
            toggle_row(ui, tr!("Solo mensajes directos"), tr!("DMs y grupos; ignora los servidores"), &mut c.only_dms);
            ui.label(muted(tr!("Igual que el MessageLogger de Vencord, solo ve los canales que tu cliente tiene cargados: los que abres y tus DMs.")));

            // ---- Dónde: todos, solo una lista o todos menos una lista
            ui.separator();
            ui.label(RichText::new(tr!("Dónde se registran")).color(col_text()).strong());
            use crate::config::Scope;
            const SCOPES: [Scope; 3] = [Scope::All, Scope::Only, Scope::Except];
            let mut i = SCOPES.iter().position(|s| *s == c.scope).unwrap_or(0);
            if theme::segmented(ui, &mut i, &[tr!("En todas partes"), tr!("Solo en estos"), tr!("En todos menos estos")]) {
                c.scope = SCOPES[i];
            }
            if c.scope != Scope::All {
                ui.add_space(4.0);
                self.places_picker(ui, shared, &mut c.places, c.scope);
            }
        });
        if c != orig {
            shared.edit_cfg(|cfg| cfg.logger = c);
        }

        ui.add_space(14.0);
        section(ui, tr!("Cambios sociales"), tr!("Siempre se guardan en el historial de Amigos; aquí eliges cuáles te avisan."));
        let orig = shared.cfg().notifier.clone();
        let mut n = orig.clone();
        card(ui, "", |ui| {
            toggle_row(ui, tr!("Avisos de cambios sociales"), "", &mut n.enabled);
            ui.add_enabled_ui(n.enabled, |ui| {
                ui.separator();
                ui.columns(2, |cols| {
                    toggle_row(&mut cols[0], tr!("Amistades"), tr!("Te quitan o aceptan"), &mut n.friends);
                    toggle_row(&mut cols[1], tr!("Solicitudes"), tr!("Recibidas o retiradas"), &mut n.requests);
                    toggle_row(&mut cols[0], tr!("Bloqueos"), "", &mut n.blocks);
                    toggle_row(&mut cols[1], tr!("Cambios de nombre"), tr!("De tus amigos"), &mut n.names);
                    toggle_row(&mut cols[0], tr!("Servidores"), tr!("Sales o te echan"), &mut n.servers);
                    toggle_row(&mut cols[1], tr!("Grupos"), tr!("Sales o te sacan"), &mut n.groups);
                });
            });
            ui.label(muted(tr!("Lo que pase con la app cerrada se detecta al volver a abrirla.")));
        });
        if n != orig {
            shared.edit_cfg(|cfg| cfg.notifier = n);
        }
    }

    // ================================================================ Aplicación (asistente)
    fn app(&mut self, ui: &mut Ui, shared: &SharedRef) {
        Self::header(
            ui,
            tr!("Aplicación de Discord"),
            tr!("Una aplicación tuya del Developer Portal activa tres cosas: Rich Presence, la voz con colores de rol y los comandos en cualquier DM. Se hace una vez; cada dato se comprueba al pegarlo."),
        );
        let cfg = shared.cfg().clone();
        if self.id_input.is_empty() && !cfg.app.client_id.is_empty() {
            self.id_input = cfg.app.client_id.clone();
        }
        let secret_ok = crate::voice::unprotect(&cfg.app.secret_protected).is_some();
        let voice_ok = crate::voice::unprotect(&cfg.voice.token_protected).is_some();
        let token = decrypt_token(&cfg.bot.token_protected);
        let s1 = self.wiz_started || !cfg.app.client_id.is_empty();
        let s2 = !cfg.app.client_id.is_empty() && !cfg.app.name.is_empty();
        let s3 = secret_ok && cfg.app.redirect_done;
        let s4 = voice_ok;
        let s5 = token.is_some();
        let done = [s1, s2, s3, s4, s5];
        let current = done.iter().position(|d| !d).unwrap_or(5) as u8;
        let (voice_status, voice_err, bot_status) = {
            let rt = shared.rt();
            (rt.voice_status, rt.voice_error.clone(), rt.bot)
        };

        // Resumen: qué activa cada parte.
        card(ui, "", |ui| {
            ui.columns(3, |cols| {
                let items = [
                    (ic::GAME, "Rich Presence", s2, tr!("Pasos 1 y 2")),
                    (ic::VOLUME, tr!("Voz con colores"), s2 && s3 && s4, tr!("Pasos 1 a 4")),
                    (ic::COMMAND, tr!("Comandos"), s5, tr!("Paso 5")),
                ];
                for (i, (g, name, ok, need)) in items.iter().enumerate() {
                    let ui = &mut cols[i];
                    ui.horizontal(|ui| {
                        ui.label(theme::icon(g, 15.0).color(if *ok { col_ok() } else { col_muted() }));
                        ui.label(RichText::new(*name).color(col_text()));
                    });
                    ui.label(if *ok { RichText::new(tr!("Listo")).color(col_ok()).size(13.0) } else { muted(*need) });
                }
            });
        });
        ui.add_space(16.0);

        let wiz = self.wiz.clone();
        let mut w = wiz.lock().unwrap();

        // ---- Paso 1
        if self.step(ui, 1, tr!("Crea la aplicación"), s1, current, cfg.app.name.as_str()) {
            step_body(ui, |ui| {
            steps_text(
                ui,
                &[
                    tr!("Abre el Developer Portal e inicia sesión con tu cuenta de Discord."),
                    tr!("Pulsa «New Application»."),
                    tr!("Ponle de nombre lo que quieras que salga en tu perfil tras «Jugando a» (por ejemplo, Horizon) y pulsa «Create»."),
                ],
            );
            ui.horizontal(|ui| {
                if theme::primary(ui, Some(ic::OPEN), tr!("Abrir el Developer Portal")).clicked() {
                    win::open_url("https://discord.com/developers/applications");
                    self.wiz_started = true;
                }
                if theme::secondary(ui, None, tr!("Ya tengo una")).clicked() {
                    self.wiz_started = true;
                    self.wiz_open = None;
                }
            });
            });
        }

        // ---- Paso 2
        let summary2 = if s2 { format!("{} · {}", cfg.app.name, cfg.app.client_id) } else { String::new() };
        if self.step(ui, 2, tr!("Pega el Application ID"), s2, current, &summary2) {
            step_body(ui, |ui| {
            ui.label(RichText::new(tr!("En tu aplicación, «General Information» → «Application ID» → «Copy».")).color(col_text()));
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.id_input).hint_text(tr!("Application ID (solo cifras)")).desired_width(260.0));
                let running = w.app == Check::Running;
                if theme::primary_enabled(ui, !running && !self.id_input.trim().is_empty(), Some(ic::CHECK), tr!("Comprobar")).clicked() {
                    w.app = Check::Running;
                    let id = self.id_input.trim().to_string();
                    let (wz, sh) = (wiz.clone(), shared.clone());
                    self.rt.spawn(async move {
                        let r = devapp::check_app_id(&id).await;
                        if let Ok(info) = &r {
                            let info = info.clone();
                            sh.edit_cfg(|c| {
                                if c.app.client_id != info.id {
                                    // Otra aplicación: lo anterior ya no vale.
                                    c.app.secret_protected.clear();
                                    c.app.redirect_done = false;
                                    c.voice.token_protected.clear();
                                }
                                c.app.client_id = info.id.clone();
                                c.app.name = info.name.clone();
                            });
                        }
                        wz.lock().unwrap().app = match r {
                            Ok(i) => Check::Ok(i),
                            Err(e) => Check::Err(e),
                        };
                        sh.repaint();
                    });
                }
            });
            check_line(ui, &w.app, |i| tr!("Aplicación «{}» encontrada.", i.name));
            });
        }

        // ---- Paso 3
        let summary3 = if s3 { tr!("Client Secret guardado (cifrado) y redirect añadido").to_string() } else { String::new() };
        if self.step(ui, 3, tr!("Client Secret y redirect"), s3, current, &summary3) {
            step_body(ui, |ui| {
            ui.label(RichText::new(tr!("En «OAuth2»:")).color(col_text()));
            steps_text(
                ui,
                &[
                    tr!("En «Client Secret» pulsa «Reset Secret», confirma y copia el valor."),
                    tr!("Más abajo, en «Redirects», pulsa «Add Redirect», pega http://localhost y guarda los cambios."),
                ],
            );
            if secret_ok {
                ui.horizontal(|ui| {
                    ui.label(theme::icon(ic::CHECK, 13.0).color(col_ok()));
                    ui.label(RichText::new(tr!("Client Secret guardado y comprobado, cifrado con tu usuario de Windows.")).color(col_ok()).size(13.5));
                    if ui.small_button(tr!("Cambiar")).clicked() {
                        shared.edit_cfg(|c| c.app.secret_protected.clear());
                        w.secret = Check::Idle;
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.secret_input).password(true).hint_text(tr!("Client Secret")).desired_width(260.0));
                    let running = w.secret == Check::Running;
                    if theme::primary_enabled(ui, !running && !self.secret_input.trim().is_empty() && s2, Some(ic::CHECK), tr!("Comprobar y guardar")).clicked() {
                        w.secret = Check::Running;
                        let (id, secret) = (cfg.app.client_id.clone(), self.secret_input.trim().to_string());
                        let (wz, sh) = (wiz.clone(), shared.clone());
                        self.secret_input.clear();
                        self.rt.spawn(async move {
                            let r = devapp::check_secret(&id, &secret).await;
                            if r.is_ok() {
                                if let Some(enc) = win::dpapi_protect(secret.as_bytes()) {
                                    let b64 = base64::engine::general_purpose::STANDARD.encode(enc);
                                    sh.edit_cfg(|c| c.app.secret_protected = b64);
                                }
                            }
                            wz.lock().unwrap().secret = match r {
                                Ok(()) => Check::Ok(()),
                                Err(e) => Check::Err(e),
                            };
                            sh.repaint();
                        });
                    }
                });
                check_line(ui, &w.secret, |_| tr!("Correcto.").into());
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("http://localhost").monospace().color(col_text()));
                self.copy_btn(ui, "redirect", "http://localhost");
            });
            let mut redirect = cfg.app.redirect_done;
            if toggle_row(ui, tr!("Ya he añadido el redirect y guardado los cambios"), tr!("Discord no deja comprobarlo desde fuera; si falta, el paso 4 lo dirá"), &mut redirect) {
                shared.edit_cfg(|c| c.app.redirect_done = redirect);
            }
            });
        }

        // ---- Paso 4
        let summary4 = if s4 { tr!("Autorizado").to_string() } else { String::new() };
        if self.step(ui, 4, tr!("Autoriza la voz"), s4, current, &summary4) {
            step_body(ui, |ui| {
            ui.label(RichText::new(tr!("Discord te mostrará una ventana pidiendo permiso para que tu aplicación lea el estado de voz. Acepta. Como la aplicación es tuya, no hace falta que Discord la apruebe.")).color(col_text()));
            ui.horizontal(|ui| {
                let ready = s2 && s3;
                if theme::primary_enabled(ui, ready, Some(ic::VOLUME), tr!("Autorizar en Discord")).clicked() {
                    shared.edit_cfg(|c| c.voice.enabled = true);
                    shared.voice_auth_requested.store(true, Ordering::Relaxed);
                }
                theme::status_pill(ui, voice_status);
            });
            if !voice_err.is_empty() {
                ui.label(muted(&voice_err));
            }
            });
        }
        if s4 {
            let mut on = cfg.voice.enabled;
            ui.indent("voice-on", |ui| {
                if toggle_row(ui, tr!("Voz activada"), tr!("Desactívala si no la usas; la autorización se conserva"), &mut on) {
                    shared.edit_cfg(|c| c.voice.enabled = on);
                }
                if ui.small_button(tr!("Olvidar la autorización")).clicked() {
                    shared.edit_cfg(|c| c.voice.token_protected.clear());
                }
            });
        }

        // ---- Paso 5 (opcional)
        let summary5 = match (&token, &w.bot) {
            (Some(_), Check::Ok(b)) => tr!("Bot «{}» de «{}»", b.bot_name, b.app_name),
            (Some(_), _) => tr!("Token guardado (cifrado)").into(),
            _ => String::new(),
        };
        if self.step(ui, 5, tr!("Comandos en cualquier DM (opcional)"), s5, current.max(if s1 && s2 { 5 } else { current }), &summary5) {
            step_body(ui, |ui| {
            ui.label(RichText::new(tr!("Para usar /timestamp, /calc, Traducir con clic derecho… en cualquier DM. En tu aplicación, «Bot» → «Reset Token» → copia el token.")).color(col_text()));
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.token_input).password(true).hint_text(tr!("Token del bot")).desired_width(260.0));
                let running = w.bot == Check::Running;
                if theme::primary_enabled(ui, !running && !self.token_input.trim().is_empty(), Some(ic::CHECK), tr!("Comprobar y guardar")).clicked() {
                    w.bot = Check::Running;
                    w.install = Check::Idle;
                    let tok = self.token_input.trim().to_string();
                    self.token_input.clear();
                    let (wz, sh) = (wiz.clone(), shared.clone());
                    let expected = cfg.app.client_id.clone();
                    self.rt.spawn(async move {
                        let r = devapp::check_bot(&tok).await;
                        if let Ok(info) = &r {
                            if let Some(enc) = win::dpapi_protect(tok.as_bytes()) {
                                let b64 = base64::engine::general_purpose::STANDARD.encode(enc);
                                sh.edit_cfg(|c| c.bot.token_protected = b64);
                            }
                            // «User Install» se activa solo: es lo que permite usarlos en cualquier DM.
                            if !info.user_install {
                                wz.lock().unwrap().install = Check::Running;
                                let res = devapp::enable_user_install(&tok).await;
                                wz.lock().unwrap().install = match res {
                                    Ok(()) => Check::Ok(()),
                                    Err(e) => Check::Err(e),
                                };
                            } else {
                                wz.lock().unwrap().install = Check::Ok(());
                            }
                            if !expected.is_empty() && info.app_id != expected {
                                sh.log(format!("El token es de la aplicación «{}», no de la del paso 2", info.app_name));
                            }
                        }
                        wz.lock().unwrap().bot = match r {
                            Ok(i) => Check::Ok(i),
                            Err(e) => Check::Err(e),
                        };
                        sh.repaint();
                    });
                }
            });
            check_line(ui, &w.bot, |b| tr!("Bot «{}» de la aplicación «{}».", b.bot_name, b.app_name));
            if let Check::Ok(b) = &w.bot {
                if !cfg.app.client_id.is_empty() && b.app_id != cfg.app.client_id {
                    theme::notice(ui, ic::WARNING, col_warn(), tr!("Este token es de otra aplicación distinta a la del paso 2. Funcionará, pero lo normal es usar la misma."));
                }
            }
            check_line(ui, &w.install, |_| tr!("«User Install» activado en tu aplicación.").into());
            });
        }
        if s5 {
            ui.indent("bot-actions", |ui| {
                ui.horizontal_wrapped(|ui| {
                    let running = shared.bot_running.load(Ordering::Relaxed);
                    if running {
                        if theme::secondary(ui, Some(ic::STOP), tr!("Detener comandos")).clicked() {
                            bot::stop();
                        }
                    } else if theme::primary(ui, Some(ic::PLAY), tr!("Iniciar comandos")).clicked() {
                        start_bot(shared, &self.rt);
                    }
                    theme::status_pill(ui, bot_status);
                    if let Some(id) = token.as_deref().and_then(app_id_from_token) {
                        if theme::secondary(ui, Some(ic::ADD), tr!("Instalar en mi cuenta")).clicked() {
                            win::open_url(&bot::invite_url(id));
                        }
                    }
                    if ui.small_button(tr!("Borrar token")).clicked() {
                        bot::stop();
                        shared.edit_cfg(|c| c.bot.token_protected.clear());
                        w.bot = Check::Idle;
                    }
                });
                ui.label(muted(tr!("«Instalar en mi cuenta» abre Discord para añadir la aplicación a tu cuenta (una vez). Después escribe / en cualquier DM.")));
            });
        }
    }

    /// Cabecera de un paso del asistente. Devuelve true si su contenido debe mostrarse.
    fn step(&mut self, ui: &mut Ui, n: u8, title: &str, done: bool, current: u8, summary: &str) -> bool {
        let is_current = n == current + 1 || (n == 5 && current >= 4);
        let open = self.wiz_open == Some(n) || (is_current && !done);
        let resp = ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), egui::Sense::hover());
            let c = r.center();
            if done {
                theme::diamond(ui.painter(), c, 11.0, 1.0);
                ui.painter().text(c, egui::Align2::CENTER_CENTER, ic::CHECK, theme::icon_font(10.0), theme::col_on_accent());
            } else {
                let col = if is_current { accent() } else { col_muted().gamma_multiply(0.6) };
                theme::diamond_outline(ui.painter(), c, 11.0, Stroke::new(1.5, col));
                ui.painter().text(c, egui::Align2::CENTER_CENTER, n.to_string(), egui::FontId::new(11.5, egui::FontFamily::Name("semibold".into())), col);
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let col = if done || is_current { col_text() } else { col_muted() };
                ui.label(semibold(title, 15.5).color(col));
                if done && !summary.is_empty() && !open {
                    ui.label(muted(summary));
                }
            });
            if done {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = if open { tr!("Cerrar") } else { tr!("Cambiar") };
                    ui.small_button(label).clicked()
                })
                .inner
            } else {
                false
            }
        });
        if resp.inner {
            self.wiz_open = if open { None } else { Some(n) };
        }
        ui.add_space(4.0);
        open
    }

    // ================================================================ Rich Presence
    fn presence(&mut self, ui: &mut Ui, shared: &SharedRef) {
        Self::header(ui, "Rich Presence", tr!("La actividad que se ve en tu perfil, con el nombre de tu aplicación."));
        let app = shared.cfg().app.clone();
        if app.client_id.is_empty() {
            theme::notice(ui, ic::KEY, col_warn(), tr!("Necesitas tu aplicación de Discord (pasos 1 y 2 del asistente)."));
            ui.add_space(6.0);
            if theme::primary(ui, Some(ic::KEY), tr!("Abrir el asistente")).clicked() {
                self.go(Tab::App);
            }
            return;
        }
        let orig = shared.cfg().rpc.clone();
        let mut c = orig.clone();
        let (status, err) = {
            let rt = shared.rt();
            (rt.rpc, rt.rpc_error.clone())
        };
        card(ui, "", |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr!("Mostrar en mi perfil")).color(col_text()));
                theme::status_pill(ui, status);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    theme::toggle(ui, &mut c.enabled);
                });
            });
            if !err.is_empty() {
                ui.label(RichText::new(err).color(col_err()).size(13.0));
            }
        });
        ui.add_space(12.0);
        ui.columns(2, |cols| {
            card(&mut cols[0], tr!("Contenido"), |ui| {
                let field = |ui: &mut Ui, label: &str, hint: &str, v: &mut String| {
                    ui.label(muted(label));
                    ui.add(egui::TextEdit::singleline(v).hint_text(hint).desired_width(f32::INFINITY));
                };
                field(ui, tr!("Primera línea"), tr!("Detalles"), &mut c.details);
                field(ui, tr!("Segunda línea"), tr!("Estado"), &mut c.state);
                field(ui, tr!("Imagen grande"), tr!("Clave de Art Asset o URL https://"), &mut c.large_image);
                field(ui, tr!("Texto de la imagen grande"), "", &mut c.large_text);
                field(ui, tr!("Imagen pequeña"), tr!("Clave o URL"), &mut c.small_image);
                field(ui, tr!("Texto de la imagen pequeña"), "", &mut c.small_text);
                ui.label(muted(tr!("Botones (texto y URL)")));
                for (i, b) in [&mut c.button1, &mut c.button2].into_iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut b.0).hint_text(tr!("Texto {}", i + 1)).desired_width(110.0));
                        ui.add(egui::TextEdit::singleline(&mut b.1).hint_text("https://").desired_width(f32::INFINITY));
                    });
                }
                toggle_row(ui, tr!("Mostrar el tiempo transcurrido"), "", &mut c.show_elapsed);
            });
            card(&mut cols[1], tr!("Vista previa"), |ui| {
                egui::Frame::new().fill(theme::col_bg()).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(12)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(muted(tr!("Jugando a")).size(12.0));
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(64.0, 64.0), egui::Sense::hover());
                        ui.painter().rect_filled(r, 8.0, col_card_hi());
                        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, ic::GAME, theme::icon_font(24.0), col_muted());
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(semibold(if app.name.is_empty() { tr!("Tu aplicación") } else { &app.name }, 14.0).color(col_text()));
                            if !c.details.is_empty() {
                                ui.label(RichText::new(&c.details).size(13.0).color(col_text()));
                            }
                            if !c.state.is_empty() {
                                ui.label(RichText::new(&c.state).size(13.0).color(col_text()));
                            }
                            if c.show_elapsed {
                                ui.label(muted(tr!("00:12 transcurrido")).size(12.5));
                            }
                        });
                    });
                    for b in [&c.button1, &c.button2] {
                        if !b.0.is_empty() {
                            ui.add_enabled(false, egui::Button::new(&b.0).min_size(vec2(ui.available_width(), 28.0)));
                        }
                    }
                });
                ui.add_space(8.0);
                ui.label(muted(tr!("El nombre que aparece tras «Jugando a» es el de tu aplicación. Las imágenes se suben en «Rich Presence → Art Assets» del Developer Portal; aquí se usa su clave.")));
            });
        });
        if c != orig {
            shared.edit_cfg(|cfg| cfg.rpc = c);
        }
    }

    // ================================================================ Comandos
    fn commands(&mut self, ui: &mut Ui, shared: &SharedRef) {
        Self::header(ui, tr!("Comandos"), tr!("Comandos propios que puedes usar en cualquier DM, grupo o servidor."));
        let (status, user) = {
            let rt = shared.rt();
            (rt.bot, rt.bot_user.clone())
        };
        let orig = shared.cfg().bot.clone();
        let mut c = orig.clone();
        let token = decrypt_token(&c.token_protected);
        if token.is_none() {
            theme::notice(ui, ic::KEY, col_warn(), tr!("Falta el token del bot (paso 5 del asistente)."));
            ui.add_space(6.0);
            if theme::primary(ui, Some(ic::KEY), tr!("Abrir el asistente")).clicked() {
                self.wiz_open = Some(5);
                self.go(Tab::App);
            }
            ui.add_space(12.0);
        } else {
            card(ui, "", |ui| {
                ui.horizontal(|ui| {
                    ui.label(semibold(tr!("Estado"), 15.0).color(col_text()));
                    theme::status_pill(ui, status);
                    if !user.is_empty() {
                        ui.label(muted(tr!("como {}", user)));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if shared.bot_running.load(Ordering::Relaxed) {
                            if theme::secondary(ui, Some(ic::STOP), tr!("Detener")).clicked() {
                                bot::stop();
                            }
                        } else if theme::primary(ui, Some(ic::PLAY), tr!("Iniciar")).clicked() {
                            start_bot(shared, &self.rt);
                        }
                    });
                });
                ui.separator();
                toggle_row(ui, tr!("Iniciar con la app"), tr!("Conecta los comandos al abrir Horizon dsOverlay"), &mut c.autostart);
                ui.separator();
                toggle_row(ui, tr!("Solo para mí"), tr!("Ignora a cualquiera que no seas tú"), &mut c.owner_only);
                if c.owner_only {
                    ui.add(egui::TextEdit::singleline(&mut c.owner_id).hint_text(tr!("Tu ID de usuario")).desired_width(f32::INFINITY));
                    ui.label(muted(tr!("Ajustes de Discord → Avanzado → Modo desarrollador; luego clic derecho en tu perfil → Copiar ID.")));
                }
            });
            ui.add_space(12.0);
        }
        card(ui, tr!("Lo que incluye"), |ui| {
            egui::Grid::new("cmds").num_columns(2).spacing(vec2(18.0, 7.0)).show(ui, |ui| {
                for (n, d) in bot::HELP.iter().copied() {
                    ui.label(RichText::new(crate::i18n::tr(n)).monospace().color(accent()));
                    ui.label(muted(crate::i18n::tr(d)));
                    ui.end_row();
                }
            });
        });
        if c != orig {
            shared.edit_cfg(|cfg| cfg.bot = c);
        }
    }

    /// Ventana que pide confirmación antes de borrar del registro (Esc o fuera: cancelar).
    fn confirm_delete_ui(&mut self, ctx: &egui::Context, shared: &SharedRef) {
        let Some(pending) = &self.log_confirm else { return };
        let question = match pending {
            PendingDelete::All => tr!("¿Vaciar todo el registro de mensajes? No se puede deshacer.").to_string(),
            PendingDelete::Some(k) if k.len() == 1 => tr!("¿Borrar esta entrada del registro? No se puede deshacer.").to_string(),
            PendingDelete::Some(k) => tr!("¿Borrar {} entradas del registro? No se puede deshacer.", k.len()),
        };
        let mut done: Option<bool> = None;
        let modal = egui::Modal::new(egui::Id::new("confirm-delete")).frame(
            egui::Frame::new().fill(theme::col_card()).stroke(Stroke::new(1.0, col_border())).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(20)),
        );
        let resp = modal.show(ctx, |ui| {
            ui.set_width(380.0);
            ui.horizontal(|ui| {
                ui.label(theme::icon(ic::DELETE, 16.0).color(col_err()));
                ui.label(semibold(tr!("Borrar del registro"), 16.0).color(col_text()));
            });
            ui.add_space(6.0);
            ui.label(RichText::new(&question).color(col_text()).size(14.0));
            ui.label(muted(tr!("Solo se borra de Horizon: en Discord no cambia nada.")).size(12.5));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if theme::danger(ui, Some(ic::DELETE), tr!("Borrar")).clicked() {
                    done = Some(true);
                }
                if theme::secondary(ui, None, tr!("Cancelar")).clicked() {
                    done = Some(false);
                }
            });
        });
        if resp.should_close() && done.is_none() {
            done = Some(false);
        }
        if done == Some(true) {
            match self.log_confirm.take() {
                Some(PendingDelete::All) => {
                    shared.rt().msg_log.clear();
                    let _ = std::fs::remove_file(crate::dcache::log_path());
                    self.log_sel.clear();
                    shared.toast(ToastKind::Info, tr!("Registro de mensajes vaciado"));
                }
                Some(PendingDelete::Some(keys)) => {
                    let n = crate::dcache::forget_logs(shared, &keys);
                    keys.iter().for_each(|k| {
                        self.log_sel.remove(k);
                    });
                    shared.toast(ToastKind::Info, tr!("{} borradas del registro", n));
                }
                None => {}
            }
        } else if done == Some(false) {
            self.log_confirm = None;
        }
    }

    // ================================================================ Registro
    fn log(&mut self, ui: &mut Ui, shared: &SharedRef) {
        Self::header(ui, tr!("Registro"), tr!("Mensajes borrados y editados en los canales que tu cliente tiene cargados."));
        ui.horizontal(|ui| {
            theme::segmented(ui, &mut self.log_filter, &[tr!("Todo"), tr!("Borrados"), tr!("Editados")]);
            ui.add(egui::TextEdit::singleline(&mut self.log_search).hint_text(tr!("Buscar autor, canal o texto")).desired_width(240.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::icon_button(ui, ic::SETTINGS, tr!("Ajustes de detección")).clicked() {
                    self.go(Tab::Detect);
                }
            });
        });
        ui.add_space(8.0);
        let accounts_empty = shared.rt().accounts.is_empty();
        if std::mem::take(&mut self.debug_confirm) {
            self.log_confirm = shared.rt().msg_log.front().map(|e| PendingDelete::Some(vec![e.key()]));
        }
        let q = self.log_search.to_lowercase();
        let entries: Vec<crate::dcache::LogEntry> = shared
            .rt()
            .msg_log
            .iter()
            .filter(|e| match self.log_filter {
                1 => e.kind == LogKind::Deleted,
                2 => e.kind == LogKind::Edited,
                _ => true,
            })
            .filter(|e| {
                q.is_empty()
                    || e.author.to_lowercase().contains(&q)
                    || e.channel.to_lowercase().contains(&q)
                    || e.content.to_lowercase().contains(&q)
                    || e.new_content.as_deref().is_some_and(|n| n.to_lowercase().contains(&q))
            })
            .take(200)
            .cloned()
            .collect();
        // Lo marcado que ya no existe (borrado desde el overlay, o recortado) deja de contar.
        {
            let rt = shared.rt();
            let alive: std::collections::HashSet<crate::dcache::LogKey> = rt.msg_log.iter().map(|e| e.key()).collect();
            self.log_sel.retain(|k| alive.contains(k));
        }
        if !entries.is_empty() {
            ui.horizontal(|ui| {
                let shown: Vec<crate::dcache::LogKey> = entries.iter().map(|e| e.key()).collect();
                let all = shown.iter().all(|k| self.log_sel.contains(k));
                let mut all_box = all;
                if ui.checkbox(&mut all_box, muted(if all { tr!("Quitar la selección") } else { tr!("Seleccionar lo que se ve") })).changed() {
                    if all {
                        shown.iter().for_each(|k| {
                            self.log_sel.remove(k);
                        });
                    } else {
                        self.log_sel.extend(shown.iter().copied());
                    }
                }
                if !self.log_sel.is_empty() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::danger(ui, Some(ic::DELETE), &tr!("Borrar {} seleccionadas", self.log_sel.len())).clicked() {
                            self.log_confirm = Some(PendingDelete::Some(self.log_sel.iter().copied().collect()));
                        }
                    });
                }
            });
            ui.add_space(6.0);
        }
        if entries.is_empty() {
            if accounts_empty {
                theme::notice(ui, ic::WARNING, col_err(), tr!("No se encuentra la caché de Discord, así que no se puede registrar nada. Mira la pestaña Detección."));
            } else if !q.is_empty() || self.log_filter != 0 {
                card(ui, "", |ui| {
                    ui.label(muted(tr!("Nada coincide con el filtro.")));
                });
            } else {
                card(ui, "", |ui| {
                    ui.label(muted(tr!("Todavía no hay nada. Cuando alguien borre o edite un mensaje en un canal que tengas abierto o en tus DMs, aparecerá aquí y marcado en el chat.")));
                });
            }
        }
        for (i, e) in entries.iter().enumerate() {
            let key = e.key();
            let picked = self.log_sel.contains(&key);
            egui::Frame::new()
                .fill(if picked { theme::accent_soft() } else { theme::col_card() })
                .stroke(Stroke::new(1.0, if picked { accent().gamma_multiply(0.6) } else { col_border() }))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let mut on = picked;
                    if ui.checkbox(&mut on, "").on_hover_text(tr!("Seleccionar")).changed() {
                        if on {
                            self.log_sel.insert(key);
                        } else {
                            self.log_sel.remove(&key);
                        }
                    }
                    let (g, col, label) = match e.kind {
                        LogKind::Deleted => (ic::DELETE, col_err(), tr!("Borrado")),
                        LogKind::Edited => (ic::EDIT, col_warn(), tr!("Editado")),
                    };
                    ui.label(theme::icon(g, 13.0).color(col));
                    ui.label(RichText::new(label).color(col).size(13.0));
                    emoji_text::line(ui, &e.author, egui::FontId::new(14.5, egui::FontFamily::Name("semibold".into())), col_text(), 220.0);
                    emoji_text::line(ui, &e.channel, egui::FontId::proportional(14.0), col_muted(), (ui.available_width() - 110.0).max(60.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(d) = chrono::DateTime::from_timestamp(e.at, 0) {
                            ui.label(muted(util::relative(d.with_timezone(&chrono::Local))));
                        }
                    });
                });
                match (&e.kind, &e.new_content) {
                    (LogKind::Edited, Some(new)) => {
                        ui.label(muted(tr!("Antes")));
                        emoji_text::text(ui, &e.content, 14.0, col_text().gamma_multiply(0.75));
                        ui.label(muted(tr!("Ahora")));
                        emoji_text::text(ui, new, 14.0, col_text());
                    }
                    _ => {
                        if !e.content.is_empty() {
                            emoji_text::text(ui, &e.content, 14.0, col_text());
                        }
                    }
                }
                // La vista previa de los enlaces, debajo del texto, como en Discord.
                for em in &e.embeds {
                    let ctx = ui.ctx().clone();
                    let w = ui.available_width().min(460.0);
                    crate::embed::ui(ui, em, w, &mut |u| self.embed_imgs.frame(&ctx, u));
                }
                for a in &e.attachments {
                    if a.starts_with("http") {
                        ui.hyperlink_to(RichText::new(tr!("Adjunto: {}", a.rsplit('/').next().unwrap_or(a).split('?').next().unwrap_or(""))).size(13.0), a);
                    } else {
                        ui.label(muted(a));
                    }
                }
                ui.horizontal(|ui| {
                    let text = e.new_content.clone().map(|n| format!("{}\n→ {}", e.content, n)).unwrap_or_else(|| e.content.clone());
                    self.copy_btn(ui, &format!("log{}", i), &text);
                    if ui.add(egui::Button::new(theme::icon_text(ic::OPEN, tr!("Ir al canal"), 13.0, col_text())).small()).clicked() {
                        win::open_url(&e.channel_link());
                    }
                    if e.seen_on_screen {
                        ui.label(muted(tr!("Confirmado en pantalla")).size(12.0));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::icon_button(ui, ic::DELETE, tr!("Borrar del registro")).clicked() {
                            self.log_confirm = Some(PendingDelete::Some(vec![key]));
                        }
                    });
                });
            });
            ui.add_space(6.0);
        }
    }

    // ================================================================ Amigos
    fn friends(&mut self, ui: &mut Ui, shared: &SharedRef) {
        Self::header(ui, tr!("Amigos"), tr!("Quién te quita de amigos, cambia de nombre o te saca de un servidor, y desde cuándo sois amigos."));
        let (events, mut friends, accounts) = {
            let rt = shared.rt();
            (rt.events.iter().take(150).cloned().collect::<Vec<_>>(), rt.friends.clone(), rt.accounts.clone())
        };
        let multi = accounts.len() > 1;
        let acc_name = |id: u64| accounts.iter().find(|(a, _)| *a == id).map(|(_, n)| n.clone()).unwrap_or_default();
        ui.horizontal(|ui| {
            theme::segmented(ui, &mut self.friends_view, &[tr!("Historial de cambios"), tr!("Lista de amigos")]);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::icon_button(ui, ic::SETTINGS, tr!("Qué se avisa")).clicked() {
                    self.go(Tab::Detect);
                }
            });
        });
        ui.add_space(10.0);
        if self.friends_view == 0 {
            card(ui, "", |ui| {
                if events.is_empty() {
                    ui.label(muted(tr!("Sin cambios desde que Horizon empezó a vigilar. Lo que pase con la app cerrada se detecta al abrirla.")));
                }
                for e in &events {
                    ui.horizontal(|ui| {
                        let (g, col) = event_glyph(&e.kind);
                        ui.label(theme::icon(g, 13.0).color(col));
                        emoji_text::text(ui, &e.describe(), 14.0, col_text());
                        if e.offline {
                            ui.label(muted(tr!("(con la app cerrada)")));
                        }
                        if multi {
                            ui.label(muted(format!("· {}", acc_name(e.account))));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if let Some(d) = chrono::DateTime::from_timestamp(e.at, 0) {
                                ui.label(muted(d.with_timezone(&chrono::Local).format("%d/%m %H:%M").to_string()).size(12.5));
                            }
                        });
                    });
                }
            });
            return;
        }
        let total = friends.iter().filter(|f| f.kind == 1).count();
        let blocked = friends.iter().filter(|f| f.kind == 2).count();
        let incoming = friends.iter().filter(|f| f.kind == 3).count();
        ui.label(muted(tr!("{} amigos · {} bloqueados · {} solicitudes recibidas", total, blocked, incoming)));
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.friend_search).hint_text(tr!("Buscar")).desired_width(220.0));
            theme::segmented(ui, &mut self.friend_sort, &[tr!("Más antiguos"), tr!("Más recientes"), tr!("Nombre")]);
        });
        ui.add_space(6.0);
        let q = self.friend_search.to_lowercase();
        friends.retain(|f| f.kind == 1 && (q.is_empty() || f.name.to_lowercase().contains(&q) || f.username.to_lowercase().contains(&q)));
        match self.friend_sort {
            0 => friends.sort_by_key(|f| f.since),
            1 => friends.sort_by_key(|f| std::cmp::Reverse(f.since)),
            _ => friends.sort_by_key(|f| f.name.to_lowercase()),
        }
        card(ui, "", |ui| {
            if friends.is_empty() {
                ui.label(muted(if total == 0 { tr!("No hay amigos en la caché todavía.") } else { tr!("Nadie coincide con la búsqueda.") }));
            }
            egui::Grid::new("friends").num_columns(3).striped(true).spacing(vec2(16.0, 6.0)).show(ui, |ui| {
                for f in friends.iter().take(400) {
                    emoji_text::line(ui, &f.name, egui::FontId::proportional(14.0), col_text(), 260.0);
                    ui.label(muted(format!("@{}", f.username)));
                    match f.since {
                        Some(d) => ui.label(muted(tr!("desde {} ({})", d.format("%d/%m/%Y"), util::relative(d)))),
                        None => ui.label(muted(tr!("fecha desconocida"))),
                    };
                    ui.end_row();
                }
            });
        });
    }

    // ================================================================ Canales ocultos
    fn hidden(&mut self, ui: &mut Ui, shared: &SharedRef) {
        Self::header(ui, tr!("Canales ocultos"), tr!("Canales cuyos datos recibe tu cliente pero que tus roles no te dejan ver. También aparecen junto al nombre del servidor en Discord."));
        if !self.hidden_asked {
            self.hidden_asked = true;
            shared.hidden_generation.fetch_add(1, Ordering::Relaxed);
        }
        let (lists, accounts) = {
            let rt = shared.rt();
            (rt.hidden.clone(), rt.accounts.clone())
        };
        ui.horizontal(|ui| {
            theme::segmented(ui, &mut self.hidden_view, &[tr!("Ocultos ahora"), tr!("Registro de canales")]);
            ui.add_space(8.0);
            ui.add(egui::TextEdit::singleline(&mut self.hidden_search).hint_text(tr!("Filtrar servidor o canal")).desired_width(260.0));
            if theme::icon_button(ui, ic::REFRESH, tr!("Recalcular")).clicked() {
                shared.hidden_generation.fetch_add(1, Ordering::Relaxed);
            }
        });
        ui.add_space(8.0);
        if self.hidden_view == 1 {
            let q = self.hidden_search.to_lowercase();
            self.channel_register(ui, &q);
            return;
        }
        if accounts.is_empty() {
            theme::notice(ui, ic::WARNING, col_err(), tr!("No se encuentra la caché de Discord. Mira la pestaña Detección."));
            return;
        }
        if lists.is_empty() {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().color(accent()));
                ui.label(muted(tr!("Calculando permisos de cada canal")));
            });
            return;
        }
        let q = self.hidden_search.to_lowercase();
        for (acc, guilds) in &lists {
            if accounts.len() > 1 {
                let n = accounts.iter().find(|(a, _)| a == acc).map(|(_, n)| n.as_str()).unwrap_or("");
                section(ui, &tr!("Cuenta {}", n), "");
            }
            let total: usize = guilds.iter().map(|g| g.channels.len()).sum();
            ui.label(muted(tr!("{} canales ocultos en {} servidores", total, guilds.len())));
            card(ui, "", |ui| {
                if guilds.is_empty() {
                    ui.label(muted(tr!("Puedes ver todos los canales de tus servidores.")));
                }
                for g in guilds {
                    let gm = g.name.to_lowercase().contains(&q);
                    let chans: Vec<&crate::dcache::HiddenChannel> = g.channels.iter().filter(|c| q.is_empty() || gm || c.name.to_lowercase().contains(&q)).collect();
                    if chans.is_empty() {
                        continue;
                    }
                    egui::CollapsingHeader::new(RichText::new(format!("{}  ·  {}", g.name, chans.len())).color(col_text())).id_salt((acc, g.id)).show(ui, |ui| {
                        for c in chans {
                            ui.horizontal(|ui| {
                                if matches!(c.kind, 2 | 13) {
                                    ui.label(theme::icon(ic::VOLUME, 12.0).color(col_muted()));
                                } else {
                                    ui.label(RichText::new("#").color(col_muted()));
                                }
                                // Sin nombre real (Discord no lo manda): en cursiva y apagado.
                                ui.label(if c.redacted { RichText::new(&c.name).italics().color(col_muted()) } else { RichText::new(&c.name).color(col_text()) });
                                if !c.category.is_empty() {
                                    ui.label(muted(tr!("en {}", c.category)));
                                }
                                if c.remembered {
                                    ui.label(RichText::new(tr!("nombre recordado")).color(accent()).size(11.5))
                                        .on_hover_text(tr!("Discord ya no manda su nombre: es el que tenía la última vez que llegó a tu cliente."));
                                }
                                if c.had_access {
                                    ui.label(RichText::new(tr!("tuviste acceso")).color(col_warn()).size(11.5));
                                }
                            });
                            if !c.topic.is_empty() {
                                ui.indent(c.id, |ui| ui.label(muted(&c.topic)));
                            }
                        }
                    });
                }
            });
        }
    }

    /// Canales que ya no están en la caché de Discord o que cambiaron de nombre, del registro
    /// que se va guardando con todo lo que llega a tu cliente.
    fn channel_register(&mut self, ui: &mut Ui, q: &str) {
        let (total, mut list) = {
            let mem = crate::dcache::channel_memory().lock().unwrap();
            let list: Vec<(u64, crate::dcache::KnownChannel)> = mem.channels.iter().filter(|(_, k)| k.gone || !k.old_names.is_empty()).map(|(id, k)| (*id, k.clone())).collect();
            (mem.channels.len(), list)
        };
        section(
            ui,
            tr!("Registro de canales"),
            &tr!("Horizon guarda el nombre, la categoría y el tema de cada canal que llega a tu cliente, también de los ocultos, por si Discord deja de mandarlos. Llevas {} canales registrados; aquí salen los que ya no están y los renombrados.", total),
        );
        list.retain(|(_, k)| q.is_empty() || k.name.to_lowercase().contains(q) || k.guild_name.to_lowercase().contains(q) || k.old_names.iter().any(|n| n.to_lowercase().contains(q)));
        list.sort_by(|a, b| a.1.guild_name.to_lowercase().cmp(&b.1.guild_name.to_lowercase()).then(b.1.changed.cmp(&a.1.changed)));
        let when = |t: i64| chrono::DateTime::from_timestamp(t, 0).map(|d| d.with_timezone(&chrono::Local).format("%d/%m/%Y %H:%M").to_string()).unwrap_or_default();
        card(ui, "", |ui| {
            if total == 0 {
                ui.label(muted(tr!("Aún no hay nada registrado: se hace al leer la caché de Discord, unos segundos después de abrir Horizon.")));
                return;
            }
            if list.is_empty() {
                ui.label(muted(if q.is_empty() { tr!("Ningún canal ha desaparecido ni cambiado de nombre desde que se registran.") } else { tr!("Nada del registro coincide con el filtro.") }));
                return;
            }
            let mut i = 0;
            while i < list.len() {
                let gid = list[i].1.guild;
                let j = list[i..].iter().position(|x| x.1.guild != gid).map_or(list.len(), |n| i + n);
                let group = &list[i..j];
                egui::CollapsingHeader::new(RichText::new(format!("{}  ·  {}", group[0].1.guild_name, group.len())).color(col_text())).id_salt(("register", gid)).show(ui, |ui| {
                    for (id, k) in group {
                        ui.horizontal(|ui| {
                            if matches!(k.kind, 2 | 13) {
                                ui.label(theme::icon(ic::VOLUME, 12.0).color(col_muted()));
                            } else if k.kind == 4 {
                                ui.label(theme::icon(ic::FOLDER, 12.0).color(col_muted()));
                            } else {
                                ui.label(RichText::new("#").color(col_muted()));
                            }
                            ui.label(RichText::new(&k.name).color(col_text()));
                            if !k.category.is_empty() {
                                ui.label(muted(tr!("en {}", k.category)));
                            }
                            if k.gone {
                                ui.label(RichText::new(tr!("ya no está")).color(col_err()).size(11.5))
                                    .on_hover_text(tr!("Ya no llega a tu cliente aunque el servidor sí: lo borraron o dejaste de recibirlo."));
                            }
                            if k.had_access {
                                ui.label(RichText::new(tr!("tuviste acceso")).color(col_warn()).size(11.5));
                            }
                        });
                        ui.indent(("reg", *id), |ui| {
                            if !k.old_names.is_empty() {
                                ui.label(muted(tr!("Antes: {}", k.old_names.join(" → "))));
                            }
                            if !k.topic.is_empty() {
                                ui.label(muted(&k.topic));
                            }
                            ui.label(muted(tr!("Registrado el {} · último cambio el {}", when(k.first_seen), when(k.changed))).size(11.5));
                        });
                    }
                });
                i = j;
            }
        });
    }

    // ================================================================ Utilidades
    // ================================================================ Emojis y stickers
    fn emojis(&mut self, ui: &mut Ui, shared: &SharedRef) {
        Self::header(ui, tr!("Emojis y stickers"), tr!("Descarga los emojis y stickers de un servidor, o copia sus emojis a otro servidor con tu bot."));
        let ctx = ui.ctx().clone();

        // ---- 1. Servidor de origen (lista en el orden de tu barra, con icono)
        section(ui, tr!("Servidor de origen"), tr!("Los que tu Discord tiene guardados. Se leen de la caché: no hace falta entrar en el servidor."));
        let places = shared.rt().places.clone();
        let Some(all) = places else {
            if !self.places_asked {
                self.places_asked = true;
                shared.uia(crate::uia::UiaReq::Places);
            }
            card(ui, "", |ui| ui.label(muted(tr!("Leyendo tus servidores de la caché de Discord…"))));
            return;
        };
        let guilds: Vec<&crate::dcache::PlaceInfo> = all.iter().filter(|p| p.place.guild).collect();
        if guilds.is_empty() {
            card(ui, "", |ui| ui.label(RichText::new(tr!("No hay servidores en la caché de Discord: abre Discord con tu cuenta y vuelve a esta pestaña.")).color(col_warn())));
            return;
        }
        card(ui, "", |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(ic::SEARCH).family(theme::icons_family()).color(col_muted()));
                ui.add(egui::TextEdit::singleline(&mut self.emoji.source_search).hint_text(tr!("Buscar servidor")).desired_width(320.0));
            });
            let q = self.emoji.source_search.trim().to_lowercase();
            let mut pending = false;
            egui::ScrollArea::vertical().id_salt("emoji-src").min_scrolled_height(220.0).max_height(220.0).auto_shrink([false, false]).show(ui, |ui| {
                for p in guilds.iter().filter(|p| q.is_empty() || p.place.name.to_lowercase().contains(&q)) {
                    let on = self.emoji.source == Some(p.place.id);
                    let (resp, wait) = self.place_row(ui, &ctx, p, on, true);
                    pending |= wait;
                    if resp.clicked() && !on {
                        self.emoji.source = Some(p.place.id);
                        self.emoji.picked.clear();
                    }
                }
            });
            if pending {
                ctx.request_repaint_after(std::time::Duration::from_millis(120));
            }
        });
        // Solo en depuración: HZ_EMOJI_SRC=n elige el servidor n de la lista (para capturas).
        if cfg!(debug_assertions) && self.emoji.source.is_none() {
            if let Some(i) = std::env::var("HZ_EMOJI_SRC").ok().and_then(|v| v.parse::<usize>().ok()) {
                self.emoji.source = guilds.get(i).map(|p| p.place.id);
            }
        }
        let Some(src) = self.emoji.source else { return };
        let src_name = guilds.iter().find(|p| p.place.id == src).map(|p| p.place.name.clone()).unwrap_or_default();

        // ---- 2. Emojis y stickers del servidor elegido
        let expr = shared.rt().expressions.clone().filter(|e| e.0 == src);
        let Some((_, emojis, stickers)) = expr else {
            if self.emoji.asked != Some(src) {
                self.emoji.asked = Some(src);
                shared.uia(crate::uia::UiaReq::Expressions(src));
            }
            ui.add_space(14.0);
            card(ui, "", |ui| ui.label(muted(tr!("Leyendo sus emojis de la caché…"))));
            return;
        };
        ui.add_space(14.0);
        let anim = emojis.iter().filter(|e| e.animated).count();
        section(ui, &tr!("En {}", src_name), &tr!("{} emojis ({} animados) y {} stickers. Un clic marca o desmarca.", emojis.len(), anim, stickers.len()));
        if emojis.is_empty() && stickers.is_empty() {
            card(ui, "", |ui| ui.label(muted(tr!("Discord no tiene guardado ningún emoji ni sticker de este servidor. Si los tiene, abre el servidor en Discord una vez y vuelve a elegirlo."))));
            return;
        }
        card(ui, "", |ui| {
            if emojis.is_empty() {
                ui.label(muted(tr!("Discord no tiene guardada la lista de emojis de este servidor (solo la guarda de algunos). Si tiene emojis, abre el servidor en Discord y vuelve a elegirlo.")));
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new(ic::SEARCH).family(theme::icons_family()).color(col_muted()));
                ui.add(egui::TextEdit::singleline(&mut self.emoji.filter).hint_text(tr!("Filtrar por nombre")).desired_width(220.0));
                if theme::secondary(ui, None, tr!("Marcar todos")).clicked() {
                    self.emoji.picked.extend(emojis.iter().map(|e| e.id).chain(stickers.iter().map(|s| s.id)));
                }
                if theme::secondary(ui, None, tr!("Ninguno")).clicked() {
                    self.emoji.picked.clear();
                }
            });
            let q = self.emoji.filter.trim().to_lowercase();
            let mut pending = false;
            egui::ScrollArea::vertical().id_salt("emoji-grid").min_scrolled_height(260.0).max_height(260.0).auto_shrink([false, false]).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    let items = emojis.iter().map(|e| (e.id, e.name.as_str(), e.thumb(), e.animated, false)).chain(stickers.iter().map(|s| (s.id, s.name.as_str(), if s.format == 3 { String::new() } else { s.file().0 }, false, true)));
                    for (id, name, thumb, animated, sticker) in items.filter(|x| q.is_empty() || x.1.to_lowercase().contains(&q)) {
                        let (rect, resp) = ui.allocate_exact_size(vec2(58.0, 58.0), egui::Sense::click());
                        let on = self.emoji.picked.contains(&id);
                        let p = ui.painter().clone();
                        p.rect_filled(rect, 8.0, if on { theme::accent_soft() } else if resp.hovered() { col_card_hi() } else { theme::col_bg() });
                        if on {
                            p.rect_stroke(rect, 8.0, egui::Stroke::new(1.5, theme::accent()), egui::StrokeKind::Inside);
                        }
                        if resp.has_focus() {
                            p.rect_stroke(rect.expand(2.0), 10.0, egui::Stroke::new(1.5, theme::accent()), egui::StrokeKind::Outside);
                        }
                        let img = rect.shrink(11.0);
                        let visible = ui.is_rect_visible(rect);
                        match (!thumb.is_empty() && visible).then(|| self.icons.frame(&ctx, &thumb)).flatten() {
                            Some(f) => {
                                p.image(f.tex, img, f.uv, Color32::WHITE);
                            }
                            None => {
                                pending |= visible && !thumb.is_empty();
                                // Sticker Lottie (vectorial): no se puede previsualizar aquí.
                                p.text(img.center(), egui::Align2::CENTER_CENTER, if sticker { "Lottie" } else { "" }, egui::FontId::proportional(10.0), col_muted());
                            }
                        }
                        // Marcas pequeñas: animado (GIF) y sticker.
                        let tag = match (animated, sticker) {
                            (true, _) => Some("GIF"),
                            (_, true) => Some("STK"),
                            _ => None,
                        };
                        if let Some(t) = tag {
                            p.text(rect.right_bottom() - vec2(5.0, 4.0), egui::Align2::RIGHT_BOTTOM, t, egui::FontId::proportional(9.0), col_muted());
                        }
                        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(format!(":{}:", name));
                        if resp.clicked() {
                            if on {
                                self.emoji.picked.remove(&id);
                            } else {
                                self.emoji.picked.insert(id);
                            }
                        }
                    }
                });
            });
            if pending {
                ctx.request_repaint_after(std::time::Duration::from_millis(120));
            }
        });

        let sel_e: Vec<crate::dcache::EmojiInfo> = emojis.iter().filter(|e| self.emoji.picked.contains(&e.id)).cloned().collect();
        let sel_s: Vec<crate::dcache::StickerInfo> = stickers.iter().filter(|s| self.emoji.picked.contains(&s.id)).cloned().collect();
        let running = self.emoji.job.lock().unwrap().running;

        // ---- 3. Descargar
        ui.add_space(14.0);
        section(ui, tr!("Descargar"), tr!("Archivos originales del CDN público de Discord: PNG, GIF los animados y JSON los stickers vectoriales."));
        let folder = std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join("Downloads").join("Horizon emojis").join(file_safe(&src_name));
        // Solo en depuración: HZ_EMOJI_DL=<carpeta> lanza una descarga allí, una vez (para pruebas).
        if cfg!(debug_assertions) && !running && self.emoji.job.lock().unwrap().total == 0 {
            if let Ok(dir) = std::env::var("HZ_EMOJI_DL") {
                self.start_download(emojis.clone(), stickers.clone(), std::path::PathBuf::from(dir).join(file_safe(&src_name)), &ctx);
            }
        }
        card(ui, "", |ui| {
            ui.label(muted(tr!("Carpeta: {}", folder.display())));
            ui.horizontal(|ui| {
                let n = sel_e.len() + sel_s.len();
                let label = if n == 0 { tr!("Descargar todos").to_string() } else { tr!("Descargar {} marcados", n) };
                if ui.add_enabled_ui(!running, |ui| theme::primary(ui, Some(ic::DOWNLOAD), &label)).inner.clicked() {
                    let (e, s) = if n == 0 { (emojis.clone(), stickers.clone()) } else { (sel_e.clone(), sel_s.clone()) };
                    self.start_download(e, s, folder.clone(), &ctx);
                }
                if folder.exists() && theme::secondary(ui, Some(ic::FOLDER), tr!("Abrir carpeta")).clicked() {
                    crate::win::open_folder(&folder);
                }
            });
        });

        // ---- 4. Copiar a otro servidor con tu bot
        ui.add_space(14.0);
        section(ui, tr!("Copiar a otro servidor"), tr!("Los sube tu bot (tu aplicación), nunca tu cuenta: el bot tiene que estar en ese servidor con permiso para crear emojis. Los stickers no se copian."));
        let app_id = shared.cfg().app.client_id.trim().parse::<u64>().ok();
        let bot_on = shared.bot_running.load(std::sync::atomic::Ordering::Relaxed);
        card(ui, "", |ui| {
            if !bot_on {
                ui.label(RichText::new(tr!("Tu bot no está conectado. Actívalo en «Aplicación de Discord» y vuelve aquí.")).color(col_warn()));
                if theme::secondary(ui, Some(ic::KEY), tr!("Ir a Aplicación de Discord")).clicked() {
                    self.go(Tab::App);
                }
                return;
            }
            let list = self.emoji.bot_guilds.lock().unwrap().clone();
            match list {
                None => {
                    let slot = self.emoji.bot_guilds.clone();
                    *slot.lock().unwrap() = Some(Err("…".into()));
                    let ctx = ctx.clone();
                    self.rt.spawn(async move {
                        let r = crate::bot::bot_guilds().await;
                        *slot.lock().unwrap() = Some(r);
                        ctx.request_repaint();
                    });
                }
                Some(Err(e)) if e == "…" => {
                    ui.label(muted(tr!("Preguntando a Discord en qué servidores está tu bot…")));
                }
                Some(Err(e)) => {
                    ui.label(RichText::new(tr!("Discord no dio la lista de servidores del bot: {}", e)).color(col_err()));
                    if theme::secondary(ui, Some(ic::REFRESH), tr!("Reintentar")).clicked() {
                        *self.emoji.bot_guilds.lock().unwrap() = None;
                    }
                }
                Some(Ok(gs)) => {
                    let usable: Vec<&(u64, String, bool)> = gs.iter().filter(|g| g.0 != src).collect();
                    if usable.is_empty() {
                        ui.label(RichText::new(tr!("Tu bot no está en ningún otro servidor. Añádelo al servidor de destino con el botón de abajo.")).color(col_warn()));
                    }
                    for (id, name, can) in usable {
                        ui.horizontal(|ui| {
                            let on = self.emoji.dest == Some(*id);
                            let text = RichText::new(name).color(if *can { col_text() } else { col_muted() });
                            let r = ui.add_enabled(*can, egui::SelectableLabel::new(on, text)).on_hover_cursor(egui::CursorIcon::PointingHand);
                            if r.clicked() {
                                self.emoji.dest = Some(*id);
                            }
                            if !*can {
                                ui.label(RichText::new(tr!("sin permiso para crear emojis")).color(col_warn()).size(12.0));
                            }
                        });
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let dest = self.emoji.dest.filter(|d| gs.iter().any(|g| g.0 == *d && g.2));
                        let copy: Vec<crate::dcache::EmojiInfo> = if sel_e.is_empty() { emojis.clone() } else { sel_e.clone() };
                        let label = tr!("Copiar {} emojis", copy.len());
                        let go = ui.add_enabled_ui(dest.is_some() && !running && !copy.is_empty(), |ui| theme::primary(ui, Some(ic::COPY), &label)).inner;
                        if go.clicked() {
                            if let Some(d) = dest {
                                self.start_copy(copy, d, &ctx);
                            }
                        }
                        if theme::secondary(ui, Some(ic::REFRESH), tr!("Actualizar lista")).clicked() {
                            *self.emoji.bot_guilds.lock().unwrap() = None;
                        }
                    });
                    if self.emoji.dest.is_none() {
                        ui.label(muted(tr!("Elige arriba el servidor de destino.")));
                    }
                }
            }
            if let Some(id) = app_id {
                ui.add_space(4.0);
                if theme::secondary(ui, Some(ic::LINK), tr!("Añadir el bot a un servidor")).on_hover_text(tr!("Abre Discord para elegir el servidor; solo pide permiso para gestionar emojis y stickers")).clicked() {
                    crate::win::open_url(&crate::bot::guild_invite_url(id));
                }
            }
        });

        // ---- Progreso y resultado
        let job = self.emoji.job.lock().unwrap();
        if job.total > 0 {
            ui.add_space(10.0);
            card(ui, "", |ui| {
                let state = if job.running { tr!("{}… {} de {}", job.what, job.done, job.total) } else { tr!("{}: {} de {} hechos", if job.what == tr!("Descargando") { tr!("Descarga terminada") } else { tr!("Copia terminada") }, job.ok, job.total) };
                ui.label(RichText::new(state).color(col_text()));
                ui.add(egui::ProgressBar::new(job.done as f32 / job.total.max(1) as f32).desired_height(6.0));
                if let Some(s) = &job.stopped {
                    ui.label(RichText::new(s).color(col_warn()).size(12.5));
                }
                for e in job.errors.iter().take(6) {
                    ui.label(RichText::new(e).color(col_err()).size(12.5));
                }
                if job.errors.len() > 6 {
                    ui.label(muted(tr!("y {} errores más", job.errors.len() - 6)));
                }
                if let (false, Some(f)) = (job.running, &job.folder) {
                    if theme::secondary(ui, Some(ic::FOLDER), tr!("Abrir carpeta")).clicked() {
                        crate::win::open_folder(f);
                    }
                }
            });
            if job.running {
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
            }
        }
    }

    /// Descarga emojis y stickers a `folder`, de seis en seis como mucho.
    fn start_download(&mut self, emojis: Vec<crate::dcache::EmojiInfo>, stickers: Vec<crate::dcache::StickerInfo>, folder: std::path::PathBuf, ctx: &egui::Context) {
        let job = self.emoji.job.clone();
        let mut items: Vec<(String, String)> = emojis.iter().map(|e| (e.url(), format!("{}.{}", file_safe(&e.name), if e.animated { "gif" } else { "png" }))).collect();
        items.extend(stickers.iter().map(|s| {
            let (url, ext) = s.file();
            (url, format!("sticker_{}.{}", file_safe(&s.name), ext))
        }));
        // Nombres repetidos: se añade un número para no pisar archivos.
        let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for it in &mut items {
            let n = seen.entry(it.1.to_lowercase()).or_default();
            *n += 1;
            if *n > 1 {
                let (stem, ext) = it.1.rsplit_once('.').unwrap_or((&it.1, ""));
                it.1 = format!("{}_{}.{}", stem, n, ext);
            }
        }
        *job.lock().unwrap() = EmojiJob { running: true, what: tr!("Descargando"), total: items.len(), folder: Some(folder.clone()), ..Default::default() };
        let ctx = ctx.clone();
        self.rt.spawn(async move {
            if let Err(e) = std::fs::create_dir_all(&folder) {
                let mut j = job.lock().unwrap();
                j.running = false;
                j.stopped = Some(tr!("No se pudo crear la carpeta: {}", e));
                return;
            }
            let slots = Arc::new(tokio::sync::Semaphore::new(6));
            let mut tasks = Vec::new();
            for (url, file) in items {
                let (job, slots, folder, ctx) = (job.clone(), slots.clone(), folder.clone(), ctx.clone());
                tasks.push(tokio::spawn(async move {
                    let _slot = slots.acquire_owned().await;
                    let r = async {
                        let resp = crate::bot::http_client().get(&url).send().await.map_err(|e| e.to_string())?;
                        if !resp.status().is_success() {
                            return Err(tr!("HTTP {}", resp.status()));
                        }
                        let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
                        std::fs::write(folder.join(&file), &bytes).map_err(|e| e.to_string())
                    }
                    .await;
                    let mut j = job.lock().unwrap();
                    j.done += 1;
                    match r {
                        Ok(()) => j.ok += 1,
                        Err(e) => j.errors.push(format!("{}: {}", file, e)),
                    }
                    ctx.request_repaint();
                }));
            }
            for t in tasks {
                let _ = t.await;
            }
            job.lock().unwrap().running = false;
            ctx.request_repaint();
        });
    }

    /// Copia emojis a `dest` con el bot, uno tras otro (Discord limita la creación de emojis).
    fn start_copy(&mut self, emojis: Vec<crate::dcache::EmojiInfo>, dest: u64, ctx: &egui::Context) {
        let job = self.emoji.job.clone();
        *job.lock().unwrap() = EmojiJob { running: true, what: tr!("Copiando"), total: emojis.len(), ..Default::default() };
        let ctx = ctx.clone();
        self.rt.spawn(async move {
            for e in emojis {
                let r = async {
                    let resp = crate::bot::http_client().get(e.url()).send().await.map_err(|x| x.to_string())?;
                    if !resp.status().is_success() {
                        return Err(tr!("no se pudo descargar (HTTP {})", resp.status()));
                    }
                    let bytes = resp.bytes().await.map_err(|x| x.to_string())?;
                    crate::bot::upload_emoji(dest, &e.name, &bytes, e.animated).await
                }
                .await;
                let mut j = job.lock().unwrap();
                j.done += 1;
                match r {
                    Ok(()) => j.ok += 1,
                    Err(msg) => {
                        // Sin huecos libres (código 30008) no tiene sentido seguir.
                        if msg.to_lowercase().contains("maximum number of emojis") {
                            j.stopped = Some(tr!("El servidor de destino no tiene más huecos para emojis de este tipo: se ha parado la copia.").into());
                            j.errors.push(format!(":{}: {}", e.name, msg));
                            break;
                        }
                        j.errors.push(format!(":{}: {}", e.name, msg));
                    }
                }
                drop(j);
                ctx.request_repaint();
            }
            job.lock().unwrap().running = false;
            ctx.request_repaint();
        });
    }

    fn utils(&mut self, ui: &mut Ui, shared: &SharedRef) {
        Self::header(ui, tr!("Utilidades"), tr!("Herramientas para escribir en Discord."));
        theme::segmented(ui, &mut self.utils_tab, &[tr!("Herramientas"), tr!("Enlaces"), tr!("Snippets"), tr!("Guardados"), tr!("Recordatorios")]);
        ui.add_space(12.0);
        match self.utils_tab {
            0 => self.tools(ui, shared),
            1 => self.links(ui, shared),
            2 => self.snippets(ui, shared),
            3 => self.saved(ui, shared),
            _ => self.reminders(ui, shared),
        }
    }

    fn tools(&mut self, ui: &mut Ui, shared: &SharedRef) {
        card(ui, tr!("Marcas de tiempo"), |ui| {
            ui.label(muted(tr!("Discord muestra estas fechas en la zona horaria de cada persona.")));
            ui.add(egui::TextEdit::singleline(&mut self.ts_input).hint_text(tr!("en 2h · 18:30 · mañana 10:00 · 24/12 21:00")).desired_width(f32::INFINITY));
            match util::parse_when(&self.ts_input) {
                Some(dt) => {
                    let ts = dt.timestamp();
                    egui::Grid::new("ts").num_columns(4).spacing(vec2(14.0, 6.0)).show(ui, |ui| {
                        for (f, label) in util::TS_FORMATS {
                            let code = format!("<t:{}:{}>", ts, f);
                            ui.label(muted(crate::i18n::tr(label)));
                            ui.label(RichText::new(util::ts_preview(dt, f)).color(col_text()));
                            ui.label(RichText::new(&code).monospace().size(12.5).color(col_muted()));
                            self.copy_btn(ui, &format!("ts{}", f), &code);
                            ui.end_row();
                        }
                    });
                }
                None if !self.ts_input.trim().is_empty() => {
                    ui.label(RichText::new(tr!("No entiendo esa fecha. Prueba «en 2h», «18:30» o «24/12 21:00».")).color(col_warn()));
                }
                None => {}
            }
        });
        ui.add_space(12.0);
        card(ui, tr!("Formato de texto"), |ui| {
            ui.add(egui::TextEdit::multiline(&mut self.fx_input).hint_text(tr!("Escribe algo")).desired_rows(2).desired_width(f32::INFINITY));
            ui.horizontal_wrapped(|ui| {
                for (fx, label) in util::TEXT_FX {
                    if ui.button(crate::i18n::tr(label)).clicked() {
                        self.fx_out = util::transform(&self.fx_input, fx);
                    }
                }
            });
            if !self.fx_out.is_empty() {
                egui::Frame::new().fill(col_card_hi()).corner_radius(CornerRadius::same(6)).inner_margin(Margin::same(10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(&self.fx_out).color(col_text()));
                });
                let out = self.fx_out.clone();
                self.copy_btn(ui, "fx", &out);
            }
        });
        ui.add_space(12.0);
        ui.columns(2, |cols| {
            card(&mut cols[0], tr!("Calculadora"), |ui| {
                ui.add(egui::TextEdit::singleline(&mut self.calc_input).hint_text("(2+3)^2 / 4").desired_width(f32::INFINITY));
                if !self.calc_input.trim().is_empty() {
                    match util::calc(&self.calc_input) {
                        Ok(v) => {
                            let r = util::fmt_num(v);
                            ui.horizontal(|ui| {
                                ui.label(semibold(format!("= {r}"), 20.0).color(accent()));
                                self.copy_btn(ui, "calc", &r);
                            });
                        }
                        Err(e) => {
                            ui.label(RichText::new(e).color(col_warn()).size(13.0));
                        }
                    }
                }
            });
            card(&mut cols[1], tr!("Traductor"), |ui| {
                let to = shared.cfg().translate_to.clone();
                ui.add(egui::TextEdit::multiline(&mut self.tr_input).hint_text(tr!("Texto a traducir a «{}»", to)).desired_rows(2).desired_width(f32::INFINITY));
                let state = self.tr_output.lock().unwrap().clone();
                if theme::secondary(ui, Some(ic::TRANSLATE), tr!("Traducir")).clicked() && !self.tr_input.trim().is_empty() && state != Check::Running {
                    let out = self.tr_output.clone();
                    let text = self.tr_input.clone();
                    let shared = shared.clone();
                    *out.lock().unwrap() = Check::Running;
                    self.rt.spawn(async move {
                        let r = match bot::translate(&text, &to).await {
                            Ok((t, from)) => Check::Ok(format!("[{}] {}", from, t)),
                            Err(e) => Check::Err(tr!("No se pudo traducir: {}", e)),
                        };
                        *out.lock().unwrap() = r;
                        shared.repaint();
                    });
                }
                match state {
                    Check::Running => {
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new().color(accent()));
                            ui.label(muted(tr!("Traduciendo")));
                        });
                    }
                    Check::Ok(t) => {
                        ui.label(RichText::new(&t).color(col_text()));
                        self.copy_btn(ui, "tr", &t);
                    }
                    Check::Err(e) => {
                        ui.label(RichText::new(e).color(col_err()).size(13.0));
                    }
                    Check::Idle => {}
                }
            });
        });
    }

    fn links(&mut self, ui: &mut Ui, shared: &SharedRef) {
        let orig = shared.cfg().clipboard.clone();
        let mut c = orig.clone();
        card(ui, "", |ui| {
            toggle_row(ui, tr!("Arreglar enlaces al copiarlos"), tr!("Al copiar un enlace suelto, se cambia por uno que Discord incrusta bien"), &mut c.enabled);
            ui.separator();
            toggle_row(ui, tr!("Quitar rastreadores"), tr!("utm_*, si=, fbclid, igsh (como ClearURLs)"), &mut c.strip_trackers);
            ui.separator();
            toggle_row(ui, tr!("Avisar en el overlay"), "", &mut c.notify);
        });
        ui.add_space(12.0);
        card(ui, tr!("Sitios"), |ui| {
            toggle_row(ui, tr!("X / Twitter"), tr!("x.com → fixupx.com (vídeos e imágenes en el chat)"), &mut c.twitter);
            ui.separator();
            toggle_row(ui, "Instagram", tr!("instagram.com → ddinstagram.com"), &mut c.instagram);
            ui.separator();
            toggle_row(ui, "TikTok", tr!("tiktok.com → tnktok.com"), &mut c.tiktok);
            ui.separator();
            toggle_row(ui, "Reddit", tr!("reddit.com → rxddit.com"), &mut c.reddit);
            ui.separator();
            toggle_row(ui, "Bluesky", tr!("bsky.app → bskx.app"), &mut c.bluesky);
        });
        ui.add_space(12.0);
        card(ui, tr!("Probar"), |ui| {
            ui.add(egui::TextEdit::singleline(&mut self.link_test).hint_text(tr!("Pega aquí un enlace")).desired_width(f32::INFINITY));
            if !self.link_test.trim().is_empty() {
                match fix_url(&self.link_test, &c) {
                    Some(f) => {
                        ui.horizontal(|ui| {
                            ui.add(egui::Label::new(RichText::new(&f).color(accent())).truncate());
                            self.copy_btn(ui, "linktest", &f);
                        });
                    }
                    None => {
                        ui.label(muted(tr!("Este enlace se queda igual.")));
                    }
                }
            }
        });
        let recent: Vec<(String, String)> = shared.rt().fixed_links.iter().cloned().collect();
        if !recent.is_empty() {
            ui.add_space(12.0);
            card(ui, tr!("Últimos arreglados"), |ui| {
                for (from, to) in recent.iter().take(10) {
                    ui.add(egui::Label::new(muted(from.as_str())).truncate());
                    ui.add(egui::Label::new(RichText::new(format!("→ {}", to)).color(accent())).truncate());
                    ui.add_space(4.0);
                }
            });
        }
        if c != orig {
            shared.edit_cfg(|cfg| cfg.clipboard = c);
        }
    }

    fn snippets(&mut self, ui: &mut Ui, shared: &SharedRef) {
        ui.label(muted(tr!("Textos guardados: pégalos desde el widget del overlay o envíalos con /snippet.")));
        ui.add_space(6.0);
        let orig = shared.cfg().snippets.clone();
        let mut list = orig.clone();
        let mut remove = None;
        for (i, s) in list.iter_mut().enumerate() {
            card(ui, "", |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut s.name).hint_text(tr!("nombre")).desired_width(200.0).font(egui::TextStyle::Monospace));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::icon_button(ui, ic::DELETE, tr!("Eliminar snippet")).clicked() {
                            remove = Some(i);
                        }
                        let text = s.text.clone();
                        self.copy_btn(ui, &format!("snip{}", i), &text);
                    });
                });
                ui.add(egui::TextEdit::multiline(&mut s.text).desired_rows(2).desired_width(f32::INFINITY));
            });
            ui.add_space(8.0);
        }
        if let Some(i) = remove {
            list.remove(i);
        }
        if theme::primary(ui, Some(ic::ADD), tr!("Nuevo snippet")).clicked() {
            list.push(Snippet { name: format!("snippet{}", list.len() + 1), text: String::new() });
        }
        if list != orig {
            shared.edit_cfg(|c| c.snippets = list);
        }
    }

    fn saved(&mut self, ui: &mut Ui, shared: &SharedRef) {
        let saved = shared.cfg().saved.clone();
        if saved.is_empty() {
            card(ui, "", |ui| {
                ui.label(muted(tr!("Todavía no has guardado nada. Con los comandos activos, haz clic derecho en un mensaje → Apps → Guardar mensaje.")));
            });
        }
        let mut remove = None;
        for (i, m) in saved.iter().enumerate() {
            card(ui, "", |ui| {
                ui.horizontal(|ui| {
                    ui.label(semibold(&m.author, 14.5).color(col_text()));
                    let when = chrono::DateTime::from_timestamp(m.saved_at, 0).map(|d| d.with_timezone(&chrono::Local).format("%d/%m %H:%M").to_string()).unwrap_or_default();
                    ui.label(muted(when));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::icon_button(ui, ic::DELETE, tr!("Quitar de guardados")).clicked() {
                            remove = Some(i);
                        }
                        if theme::icon_button(ui, ic::OPEN, tr!("Abrir en Discord")).clicked() {
                            win::open_url(&m.link.replacen("https://discord.com", "discord://-", 1));
                        }
                        self.copy_btn(ui, &format!("saved{}", i), &m.content);
                    });
                });
                ui.label(RichText::new(&m.content).color(col_text()));
            });
            ui.add_space(8.0);
        }
        if let Some(i) = remove {
            shared.edit_cfg(|c| {
                c.saved.remove(i);
            });
        }
    }

    fn reminders(&mut self, ui: &mut Ui, shared: &SharedRef) {
        card(ui, tr!("Nuevo recordatorio"), |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.rem_when).hint_text("20m · 1h30m · 18:00").desired_width(150.0));
                ui.add(egui::TextEdit::singleline(&mut self.rem_text).hint_text(tr!("¿Qué te recuerdo?")).desired_width(ui.available_width() - 100.0));
                let parsed = util::parse_when(&self.rem_when).filter(|d| *d > chrono::Local::now());
                if theme::primary_enabled(ui, parsed.is_some() && !self.rem_text.trim().is_empty(), Some(ic::ADD), tr!("Añadir")).clicked() {
                    if let Some(due) = parsed {
                        let id = shared.next_id();
                        let text = std::mem::take(&mut self.rem_text);
                        shared.edit_cfg(|c| c.reminders.push(Reminder { id, due: due.timestamp(), text, user_id: None }));
                        self.rem_when.clear();
                    }
                }
            });
            match util::parse_when(&self.rem_when) {
                Some(d) => {
                    ui.label(muted(format!("{} ({})", d.format("%d/%m %H:%M"), util::relative(d))));
                }
                None if !self.rem_when.trim().is_empty() => {
                    ui.label(RichText::new(tr!("No entiendo ese momento. Prueba «20m», «1h30m» o «18:00».")).color(col_warn()).size(13.0));
                }
                None => {}
            }
            ui.label(muted(tr!("Suena y aparece en el overlay. Los creados con /remind también llegan por DM.")));
        });
        ui.add_space(12.0);
        let mut list = shared.cfg().reminders.clone();
        list.sort_by_key(|r| r.due);
        if list.is_empty() {
            ui.label(muted(tr!("No tienes recordatorios pendientes.")));
        }
        let mut remove = None;
        for r in &list {
            card(ui, "", |ui| {
                ui.horizontal(|ui| {
                    if let Some(d) = chrono::DateTime::from_timestamp(r.due, 0) {
                        let d = d.with_timezone(&chrono::Local);
                        ui.label(semibold(d.format("%d/%m %H:%M").to_string(), 14.0).color(accent()));
                        ui.label(muted(util::relative(d)));
                    }
                    if r.user_id.is_some() {
                        ui.label(muted(tr!("· por DM")));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::icon_button(ui, ic::DELETE, tr!("Eliminar recordatorio")).clicked() {
                            remove = Some(r.id);
                        }
                    });
                });
                ui.label(RichText::new(&r.text).color(col_text()));
            });
            ui.add_space(8.0);
        }
        if let Some(id) = remove {
            shared.edit_cfg(|c| c.reminders.retain(|r| r.id != id));
        }
        if !list.is_empty() {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(30));
        }
    }

    // ================================================================ Ajustes
    fn settings(&mut self, ui: &mut Ui, shared: &SharedRef) {
        Self::header(ui, tr!("Ajustes"), "");
        about_card(ui, shared);
        ui.add_space(12.0);
        let orig = shared.cfg().clone();
        let mut auto = orig.autostart;
        let mut hidden = orig.start_hidden;
        let mut lang = orig.translate_to.clone();
        card(ui, tr!("Idioma"), |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr!("Idioma del programa")).color(col_text()));
                let auto = crate::i18n::system();
                let auto_text = tr!("Automático ({})", auto.native());
                let mut ui_lang = orig.lang.clone();
                let shown = crate::i18n::Lang::from_code(&ui_lang).map_or(auto_text.clone(), |l| l.native().to_string());
                egui::ComboBox::from_id_salt("ui_lang").selected_text(shown).show_ui(ui, |ui| {
                    ui.selectable_value(&mut ui_lang, "auto".to_string(), auto_text);
                    for l in crate::i18n::Lang::ALL {
                        ui.selectable_value(&mut ui_lang, l.code().to_string(), l.native());
                    }
                });
                if ui_lang != orig.lang {
                    crate::i18n::set(&ui_lang);
                    // El chino necesita otra fuente (y el orden de las de Asia cambia).
                    theme::set_fonts(ui.ctx());
                    shared.edit_cfg(|c| {
                        c.lang = ui_lang;
                        c.narrator.localize_defaults();
                    });
                }
            });
            ui.label(muted(tr!("El panel, lo que se pinta sobre Discord, los avisos y las respuestas del bot. Los comandos del bot salen en el idioma del Discord de cada persona.")));
        });
        ui.add_space(12.0);
        card(ui, tr!("Al iniciar"), |ui| {
            if toggle_row(ui, tr!("Iniciar con Windows"), tr!("Se abre en segundo plano al iniciar sesión"), &mut auto) {
                if let Err(e) = win::set_autostart(auto) {
                    shared.log(format!("Autoarranque: {e}"));
                    auto = !auto;
                }
            }
            ui.separator();
            toggle_row(ui, tr!("Arrancar en la bandeja"), tr!("Sin abrir este panel; ábrelo con Ctrl+Shift+P"), &mut hidden);
        });
        ui.add_space(12.0);
        card(ui, tr!("Traducción"), |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr!("Traducir a")).color(col_text()));
                egui::ComboBox::from_id_salt("lang").selected_text(lang.clone()).show_ui(ui, |ui| {
                    for (code, name) in [("es", "Español"), ("en", "English"), ("fr", "Français"), ("de", "Deutsch"), ("it", "Italiano"), ("pt", "Português"), ("ca", "Català"), ("ja", "日本語"), ("ko", "한국어"), ("zh-CN", "中文"), ("ru", "Русский")] {
                        ui.selectable_value(&mut lang, code.to_string(), format!("{} ({})", name, code));
                    }
                });
            });
            ui.label(muted(tr!("Las traducciones se piden a Google Translate solo cuando tú las usas.")));
        });
        ui.add_space(12.0);
        card(ui, tr!("Atajos de teclado"), |ui| {
            egui::Grid::new("keys").num_columns(2).spacing(vec2(18.0, 6.0)).show(ui, |ui| {
                for (k, d) in [
                    ("Ctrl+Shift+P", tr!("Abrir este panel")),
                    ("Ctrl+Shift+O", tr!("Colocar widgets del overlay (y salir)")),
                    ("Ctrl+Shift+H", tr!("Ocultar o mostrar el overlay")),
                    (tr!("Alt sobre un nombre"), tr!("Tarjeta de usuario")),
                    (tr!("Alt sobre un mensaje"), tr!("Traducir, copiar y ver datos")),
                    ("Esc", tr!("Cerrar un popup del overlay")),
                ] {
                    ui.label(RichText::new(k).monospace().color(accent()));
                    ui.label(muted(d));
                    ui.end_row();
                }
            });
        });
        ui.add_space(12.0);
        card(ui, tr!("Datos"), |ui| {
            ui.label(muted(tr!("Configuración, registro e historial en {}", data_dir().display())));
            ui.horizontal_wrapped(|ui| {
                if theme::secondary(ui, Some(ic::FOLDER), tr!("Abrir la carpeta")).clicked() {
                    win::open_folder(&data_dir());
                }
                if theme::danger(ui, Some(ic::DELETE), tr!("Vaciar el registro de mensajes")).clicked() {
                    self.log_confirm = Some(PendingDelete::All);
                }
                if theme::danger(ui, Some(ic::CLOSE), &tr!("Salir de {}", APP_NAME)).clicked() {
                    shared.quit_requested.store(true, Ordering::Relaxed);
                    shared.repaint();
                }
            });
        });
        if auto != orig.autostart || hidden != orig.start_hidden || lang != orig.translate_to {
            shared.edit_cfg(|c| {
                c.autostart = auto;
                c.start_hidden = hidden;
                c.translate_to = lang;
            });
        }
    }
}

fn event_glyph(k: &EventKind) -> (&'static str, Color32) {
    match k {
        EventKind::FriendRemoved => (ic::PERSON, col_err()),
        EventKind::FriendAdded => (ic::PERSON, col_ok()),
        EventKind::RequestIncoming => (ic::BELL, accent()),
        EventKind::RequestGone => (ic::CLOSE, col_muted()),
        EventKind::Blocked => (ic::HIDE, col_err()),
        EventKind::GuildRemoved => (ic::CLOSE, col_err()),
        EventKind::GroupRemoved => (ic::PEOPLE, col_err()),
        EventKind::NameChanged => (ic::EDIT, accent()),
    }
}

/// Cuerpo de un paso del asistente, alineado con su título.
fn step_body(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new().inner_margin(Margin { left: 38, right: 0, top: 0, bottom: 10 }).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}

fn steps_text(ui: &mut Ui, steps: &[&str]) {
    for (i, s) in steps.iter().enumerate() {
        ui.horizontal_wrapped(|ui| {
            ui.label(semibold(format!("{}.", i + 1), 14.0).color(accent()));
            ui.label(RichText::new(*s).color(col_text()));
        });
    }
}

/// Resultado de una comprobación del asistente: cargando, correcto o error con su causa.
fn check_line<T>(ui: &mut Ui, c: &Check<T>, ok: impl Fn(&T) -> String) {
    match c {
        Check::Idle => {}
        Check::Running => {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.0).color(accent()));
                ui.label(muted(tr!("Comprobando con Discord")));
            });
        }
        Check::Ok(v) => {
            ui.horizontal(|ui| {
                ui.label(theme::icon(ic::CHECK, 13.0).color(col_ok()));
                ui.label(RichText::new(ok(v)).color(col_ok()).size(13.5));
            });
        }
        Check::Err(e) => {
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::icon(ic::WARNING, 13.0).color(col_err()));
                ui.label(RichText::new(e).color(col_err()).size(13.5));
            });
        }
    }
}

pub fn decrypt_token(protected: &str) -> Option<String> {
    if protected.is_empty() {
        return None;
    }
    let raw = base64::engine::general_purpose::STANDARD.decode(protected).ok()?;
    String::from_utf8(win::dpapi_unprotect(&raw)?).ok()
}

/// La primera parte del token es el ID de la aplicación en base64.
fn app_id_from_token(token: &str) -> Option<u64> {
    let first = token.split('.').next()?;
    let bytes = base64::engine::general_purpose::STANDARD_NO_PAD
        .decode(first.trim_end_matches('='))
        .or_else(|_| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(first.trim_end_matches('=')))
        .ok()?;
    String::from_utf8(bytes).ok()?.parse().ok()
}

pub fn start_bot(shared: &SharedRef, rt: &tokio::runtime::Handle) {
    match decrypt_token(&shared.cfg().bot.token_protected) {
        Some(t) => bot::start(shared.clone(), rt, t),
        None => shared.log("No hay token guardado (o no se pudo descifrar)"),
    }
}

#[cfg(test)]
mod tests {
    use super::file_safe;

    #[test]
    fn file_names_are_safe_on_windows() {
        assert_eq!(file_safe("pepe:sad?"), "pepe_sad_");
        assert_eq!(file_safe("a/b\\c"), "a_b_c");
        assert_eq!(file_safe("  ..  "), "sin nombre");
        assert_eq!(file_safe("Oni RP"), "Oni RP");
    }
}

/// Cuándo empezó la pasada del efecto de perfil. `armed`: empieza en cuanto estén cargadas
/// sus imágenes (al entrar en Inicio).
#[derive(Default)]
struct EffectPlay {
    start: Option<Instant>,
    armed: bool,
    /// Último pase de dibujo en el que se vio la tarjeta.
    seen: u64,
}

/// Una imagen (un fotograma) pintada en `img` y recortada con una forma convexa cerrada: lo
/// que cae fuera de la imagen toma su borde (transparente en los efectos de perfil).
fn image_in_shape(painter: &egui::Painter, shape: &[egui::Pos2], img: Rect, f: &crate::avatars::Frame) {
    let mut mesh = egui::epaint::Mesh::with_texture(f.tex);
    let uv = f.uv;
    let to_uv = |p: egui::Pos2| {
        // Medio téxel hacia dentro: con el filtro lineal no se cuela el fotograma vecino.
        let (u, v) = (((p.x - img.left()) / img.width()).clamp(0.002, 0.998), ((p.y - img.top()) / img.height()).clamp(0.002, 0.998));
        pos2(uv.left() + u * uv.width(), uv.top() + v * uv.height())
    };
    let n = shape.len().saturating_sub(1);
    if n < 3 {
        return;
    }
    let c = shape[..n].iter().fold(vec2(0.0, 0.0), |a, p| a + p.to_vec2()) / n as f32;
    let c = c.to_pos2();
    mesh.vertices.push(egui::epaint::Vertex { pos: c, uv: to_uv(c), color: Color32::WHITE });
    for p in &shape[..n] {
        mesh.vertices.push(egui::epaint::Vertex { pos: *p, uv: to_uv(*p), color: Color32::WHITE });
    }
    for i in 0..n as u32 {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n as u32);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Vista previa de los efectos del cuadro de mensaje: un chat en miniatura donde se escribe y
/// se envía una frase al pulsar «Probar».
fn composer_preview(ui: &mut Ui, fc: &crate::config::ComposerFxCfg, ends: [Color32; 2], started: &mut Option<Instant>) {
    use crate::composer::{paint, FxKind, SENT_LIFE, TYPED_LIFE};
    const STEP: f32 = 0.075;
    let text = tr!("Así se ve al escribir");
    let n = text.chars().count();
    let t0 = 0.2;
    let sent_at = t0 + STEP * n as f32 + 0.5;
    let age = started.map(|s| s.elapsed().as_secs_f32());
    if age.is_some_and(|a| a > sent_at + SENT_LIFE + 0.6) {
        *started = None;
    }
    let age = started.map(|s| s.elapsed().as_secs_f32());
    let width = ui.available_width().min(460.0);
    let (area, _) = ui.allocate_exact_size(vec2(width, 150.0), egui::Sense::hover());
    let p = ui.painter_at(area);
    // Colores de Discord en oscuro: fondo del chat y cuadro de mensaje.
    p.rect_filled(area, 10.0, Color32::from_rgb(0x31, 0x33, 0x38));
    let bx = Rect::from_min_max(pos2(area.left() + 10.0, area.bottom() - 54.0), pos2(area.right() - 10.0, area.bottom() - 10.0));
    p.rect_filled(bx, 8.0, Color32::from_rgb(0x38, 0x3A, 0x40));
    if crate::marks::paint_border(&p, &crate::marks::rounded_path(bx.shrink(0.5), [8.0; 4]), fc.border, ends, 1.5, false, 6.0, ui.input(|i| i.time), 1.0 / ui.ctx().pixels_per_point()) {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }
    let font = egui::FontId::proportional(14.0);
    let text_rect = Rect::from_min_max(pos2(bx.left() + 14.0, bx.top() + 11.0), pos2(bx.right() - 14.0, bx.bottom() - 11.0));
    let typed = age.map_or(0, |a| (((a - t0) / STEP).floor() as i64 + 1).clamp(0, n as i64) as usize);
    let prefix = |k: usize| -> String { text.chars().take(k).collect() };
    let width_of = |k: usize| p.layout_no_wrap(prefix(k), font.clone(), col_text()).size().x;
    let sent = age.is_some_and(|a| a >= sent_at);
    if sent {
        // El mensaje ya está en el chat, encima del cuadro.
        let a = ((age.unwrap_or(0.0) - sent_at) / 0.2).clamp(0.0, 1.0);
        p.text(pos2(bx.left() + 4.0, bx.top() - 14.0), egui::Align2::LEFT_CENTER, text, font.clone(), col_text().gamma_multiply(a));
        p.text(text_rect.left_center(), egui::Align2::LEFT_CENTER, tr!("Enviar mensaje"), font.clone(), col_muted());
    } else if typed > 0 {
        p.text(text_rect.left_center(), egui::Align2::LEFT_CENTER, prefix(typed), font.clone(), col_text());
        let x = text_rect.left() + width_of(typed) + 1.0;
        p.line_segment([pos2(x, text_rect.center().y - 8.0), pos2(x, text_rect.center().y + 8.0)], egui::Stroke::new(1.0, col_text()));
    } else {
        p.text(text_rect.left_center(), egui::Align2::LEFT_CENTER, tr!("Enviar mensaje"), font.clone(), col_muted());
    }
    if let Some(a) = age {
        let fx = p.with_clip_rect(area);
        for i in 1..=typed {
            let at = t0 + STEP * (i - 1) as f32;
            if a - at < TYPED_LIFE {
                let caret = pos2(text_rect.left() + width_of(i) + 1.0, text_rect.center().y);
                paint(&fx, fc, ends, FxKind::Typed, caret, 18.0, bx, a - at, 7919 * i as u32);
            }
        }
        if sent {
            let caret = pos2(text_rect.left() + width_of(n) + 1.0, text_rect.center().y);
            paint(&fx, fc, ends, FxKind::Sent, caret, 18.0, bx, a - sent_at, 104_729);
        }
        ui.ctx().request_repaint();
    }
    let label = if started.is_some() { tr!("Repetir") } else { tr!("Probar") };
    if theme::secondary(ui, Some(ic::PLAY), label).clicked() && theme::motion() {
        *started = Some(Instant::now());
    }
}

/// Vista previa del ambiente y de la estela: un trozo de Discord en miniatura; la estela sale
/// al pasar el ratón por encima.
fn ambient_preview(ui: &mut Ui, kind: crate::config::Ambient, amount: f32, trail: crate::config::CursorTrail, ends: [Color32; 2], pts: &mut std::collections::VecDeque<(egui::Pos2, Instant)>) {
    let width = ui.available_width().min(460.0);
    let (area, resp) = ui.allocate_exact_size(vec2(width, 130.0), egui::Sense::hover());
    let p = ui.painter_at(area);
    p.rect_filled(area, 10.0, Color32::from_rgb(0x31, 0x33, 0x38));
    if theme::motion() {
        crate::ambient::ambient(&p, kind, amount, area, ui.input(|i| i.time), ends);
        let now = Instant::now();
        // Solo depuración: HZ_TRAIL_DEMO dibuja la estela de un ratón de mentira en ocho, con
        // todo su recorrido calculado del reloj (capturas, aunque se pinte a pocas imágenes).
        if cfg!(debug_assertions) && std::env::var_os("HZ_TRAIL_DEMO").is_some() {
            let t0 = ui.input(|i| i.time) as f32;
            let at = |t: f32| area.center() + vec2((t * 1.6).sin() * area.width() * 0.38, (t * 3.2).sin() * area.height() * 0.3);
            pts.clear();
            for k in (0..24).rev() {
                pts.push_back((at(t0 - k as f32 * 0.014), now - std::time::Duration::from_millis(k * 14)));
            }
        } else if let Some(h) = resp.hover_pos() {
            if pts.back().is_none_or(|(q, _)| q.distance(h) > 0.5) {
                pts.push_back((h, now));
            }
        }
        while pts.front().is_some_and(|(_, t)| now.duration_since(*t).as_secs_f32() > crate::ambient::TRAIL_LIFE) {
            pts.pop_front();
        }
        let v: Vec<(egui::Pos2, f32)> = pts.iter().map(|(q, t)| (*q, now.duration_since(*t).as_secs_f32())).collect();
        crate::ambient::trail(&p, trail, &v, ends);
        if kind != crate::config::Ambient::Off || !pts.is_empty() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));
        }
    }
    if trail != crate::config::CursorTrail::Off && pts.is_empty() {
        p.text(area.center(), egui::Align2::CENTER_CENTER, tr!("Pasa el ratón por aquí"), egui::FontId::proportional(13.0), col_muted());
    }
}

/// Ajustes de las transiciones de canal (estilo, duración, intensidad, color y etiqueta).
fn transition_ui(ui: &mut Ui, tr: &mut crate::config::TransitionCfg, preview: &mut bool) {
    use crate::config::TransitionStyle;
    const STYLES: [TransitionStyle; 5] = [TransitionStyle::Prism, TransitionStyle::Blinds, TransitionStyle::Curtain, TransitionStyle::Sweep, TransitionStyle::Fade];
    let mut i = STYLES.iter().position(|s| *s == tr.style).unwrap_or(0);
    let picked = ui
        .horizontal(|ui| {
            ui.label(RichText::new(tr!("Estilo")).color(col_text()));
            theme::segmented(ui, &mut i, &[tr!("Prisma"), tr!("Persianas"), tr!("Telón"), tr!("Destello"), tr!("Fundido")])
        })
        .inner;
    // Con la transición apagada, abrir sus ajustes no la enciende; elegir un estilo sí.
    if picked || tr.style != TransitionStyle::Off {
        tr.style = STYLES[i];
    }
    ui.label(muted(match tr.style {
        TransitionStyle::Prism => tr!("El chat se abre por un rombo que crece desde el centro, con el borde y una estela del color elegido."),
        TransitionStyle::Blinds => tr!("Lamas horizontales que se abren en cascada de arriba abajo."),
        TransitionStyle::Curtain => tr!("Un telón con el borde en diagonal se retira hacia la derecha."),
        TransitionStyle::Sweep => tr!("Una franja de luz en diagonal cruza el chat mientras se aclara."),
        _ => tr!("Un velo del color de fondo que se desvanece y una línea que se abre desde el centro."),
    }));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr!("Duración")).color(col_text()));
        ui.add(egui::Slider::new(&mut tr.ms, 150..=1200).suffix(tr!(" ms")));
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr!("Intensidad")).color(col_text()));
        ui.add(egui::Slider::new(&mut tr.strength, 0.2..=1.0).show_value(false));
        ui.label(muted(format!("{:.0} %", tr.strength * 100.0)));
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr!("Color")).color(col_text()));
        ui.color_edit_button_srgb(&mut tr.color);
        for (label, col) in [("Horizon", [0x1F, 0xC8, 0xFF]), (tr!("Índigo"), [0x5D, 0x6B, 0xFF]), (tr!("Blanco"), [0xF2, 0xF4, 0xF8])] {
            if ui.add(egui::Button::new(RichText::new(label).size(12.5)).small()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                tr.color = col;
            }
        }
    });
    toggle_row(ui, tr!("Etiqueta con el nombre del canal"), tr!("Aparece arriba del chat durante un segundo"), &mut tr.chip);
    ui.add_space(2.0);
    if theme::secondary(ui, Some(ic::PLAY), tr!("Ver una vista previa sobre Discord")).clicked() {
        *preview = true;
    }
    if !theme::motion() {
        ui.label(RichText::new(tr!("Las animaciones de Windows están desactivadas: solo se mostrará la etiqueta, sin movimiento.")).color(col_warn()).size(12.5));
    }
}

/// Borrado del registro a la espera de confirmación.
enum PendingDelete {
    All,
    Some(Vec<crate::dcache::LogKey>),
}

/// Tu perfil leído de la caché (inicio del panel).
#[derive(Default)]
struct ProfileSlot {
    at: Option<Instant>,
    loading: bool,
    /// Cuenta pedida (para releer si cambias de cuenta en Discord o en el selector).
    asked: Option<u64>,
    data: Option<crate::profile::MyProfile>,
}

/// Trozos de un texto de Discord: texto normal y emojis de servidor (`<:nombre:id>`,
/// `<a:nombre:id>` si es animado).
#[derive(Debug, PartialEq)]
enum Piece<'a> {
    Text(&'a str),
    Emoji { id: u64, animated: bool },
    Newline,
}

fn pieces(s: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    for (n, line) in s.split('\n').enumerate() {
        if n > 0 {
            out.push(Piece::Newline);
        }
        let mut rest = line;
        while let Some(start) = rest.find('<') {
            let tail = &rest[start..];
            let emoji = tail.find('>').and_then(|end| {
                let inner = &tail[1..end];
                let (animated, inner) = match inner.strip_prefix("a:") {
                    Some(i) => (true, i),
                    None => (false, inner.strip_prefix(':')?),
                };
                let (_, id) = inner.rsplit_once(':')?;
                Some((Piece::Emoji { id: id.parse().ok()?, animated }, end))
            });
            match emoji {
                Some((piece, end)) => {
                    if start > 0 {
                        out.push(Piece::Text(&rest[..start]));
                    }
                    out.push(piece);
                    rest = &tail[end + 1..];
                }
                None => {
                    out.push(Piece::Text(&rest[..start + 1]));
                    rest = &rest[start + 1..];
                }
            }
        }
        if !rest.is_empty() {
            out.push(Piece::Text(rest));
        }
    }
    out
}

use theme::drawable;

/// Texto con los emojis de servidor como imágenes, como lo pinta Discord.
fn rich_text(ui: &mut Ui, s: &str, size: f32, frame: &mut dyn FnMut(&str) -> Option<crate::avatars::Frame>) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
        for piece in pieces(s) {
            match piece {
                Piece::Text(t) => {
                    for seg in crate::emoji::split(t) {
                        match seg {
                            crate::emoji::Seg::Text(t) => {
                                ui.label(RichText::new(drawable(ui, t, size)).color(col_text()).size(size));
                            }
                            crate::emoji::Seg::Emoji(g) => emoji_image(ui, g, size, col_text(), frame),
                        }
                    }
                }
                Piece::Newline => ui.end_row(),
                Piece::Emoji { id, animated } => {
                    let url = format!("https://cdn.discordapp.com/emojis/{id}.{}?size=48", if animated { "gif" } else { "png" });
                    let (r, _) = ui.allocate_exact_size(vec2(size + 5.0, size + 5.0), egui::Sense::hover());
                    if let Some(f) = frame(&url) {
                        ui.painter().image(f.tex, r, f.uv, Color32::WHITE);
                    }
                }
            }
        }
    });
}

/// Un emoji Unicode con su dibujo de Twemoji, como en Discord; si no hay dibujo, el texto.
fn emoji_image(ui: &mut Ui, g: &str, size: f32, color: Color32, frame: &mut dyn FnMut(&str) -> Option<crate::avatars::Frame>) {
    match frame(&crate::emoji::twemoji_url(g)) {
        Some(f) => {
            let side = (size * 1.15).round();
            let (r, _) = ui.allocate_exact_size(vec2(side + 2.0, side), egui::Sense::hover());
            ui.painter().image(f.tex, Rect::from_center_size(r.center(), vec2(side, side)), f.uv, Color32::WHITE);
        }
        None => {
            ui.label(RichText::new(drawable(ui, g, size)).color(color).size(size));
        }
    }
}

/// Nombre con el estilo de Discord: su fuente, un color por letra según el efecto, el halo,
/// contorno o sombra del efecto, y los emojis como imágenes.
fn styled_name(ui: &mut Ui, name: &str, size: f32, family: Option<egui::FontFamily>, effect: u8, colors: &[u32], frame: &mut dyn FnMut(&str) -> Option<crate::avatars::Frame>) {
    use crate::emoji::Seg;
    use crate::namefont::Extra;
    let family = family.unwrap_or_else(|| egui::FontFamily::Name("semibold".into()));
    let segs = crate::emoji::split(name);
    let letters: usize = segs.iter().map(|s| if let Seg::Text(t) = s { t.chars().filter(|c| !c.is_whitespace()).count() } else { 0 }).sum();
    let stops: Vec<Color32> = colors.iter().map(|c| theme::rgb(*c)).collect();
    let cols = crate::namefont::letter_colors(effect, &stops, letters);
    let extra = if stops.is_empty() { Extra::None } else { crate::namefont::extra(effect) };
    let mut k = 0;
    for seg in segs {
        match seg {
            Seg::Text(t) => {
                let t = drawable(ui, t, size);
                let mut job = egui::text::LayoutJob::default();
                for ch in t.chars() {
                    let c = if ch.is_whitespace() { cols[0] } else { cols[k.min(cols.len() - 1)] };
                    if !ch.is_whitespace() {
                        k += 1;
                    }
                    job.append(&ch.to_string(), 0.0, egui::TextFormat::simple(egui::FontId::new(size, family.clone()), c));
                }
                let galley = ui.fonts(|f| f.layout_job(job));
                let (r, _) = ui.allocate_exact_size(galley.size(), egui::Sense::hover());
                let p = ui.painter();
                let ring = |radius: f32| (0..12).map(move |i| {
                    let a = i as f32 / 12.0 * std::f32::consts::TAU;
                    vec2(a.cos(), a.sin()) * radius
                });
                match extra {
                    Extra::Halo => {
                        for radius in [3.0, 1.5] {
                            for d in ring(radius) {
                                p.galley_with_override_text_color(r.min + d, galley.clone(), cols[0].gamma_multiply(0.07));
                            }
                        }
                    }
                    Extra::Outline => {
                        for d in ring(1.5) {
                            p.galley_with_override_text_color(r.min + d, galley.clone(), Color32::from_black_alpha(230));
                        }
                    }
                    Extra::Shadow => p.galley_with_override_text_color(r.min + vec2(1.5, 2.0), galley.clone(), Color32::from_black_alpha(170)),
                    Extra::None => {}
                }
                p.galley(r.min, galley, col_text());
            }
            Seg::Emoji(g) => emoji_image(ui, g, size, cols[0], frame),
        }
    }
}

#[cfg(test)]
mod text_tests {
    use super::*;
    use crate::theme::visible;

    #[test]
    fn discord_text_splits_into_text_and_emojis() {
        assert_eq!(
            pieces("hola <a:baile:12> y <:ok:7>\n<nope> <:x:no>"),
            vec![
                Piece::Text("hola "),
                Piece::Emoji { id: 12, animated: true },
                Piece::Text(" y "),
                Piece::Emoji { id: 7, animated: false },
                Piece::Newline,
                Piece::Text("<"),
                Piece::Text("nope> <"),
                Piece::Text(":x:no>"),
            ]
        );
        assert_eq!(visible("a\u{FE0F}b\u{200D}c"), "abc");
    }
}

/// Versión, autor, actualizaciones y Ko-fi (arriba en Ajustes).
fn about_card(ui: &mut Ui, shared: &SharedRef) {
    use crate::update::{UpdateReq, UpdateState};
    card(ui, tr!("Acerca de"), |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(semibold(format!("{} {}", APP_NAME, crate::update::VERSION), 14.0).color(col_text()));
            ui.label(muted(tr!("· desarrollado por {}", crate::config::AUTHOR)));
        });
        ui.add_space(6.0);
        let state = shared.rt().update.clone();
        let one_click = crate::update::can_self_update(&state);
        let ask = |r: UpdateReq| {
            shared.rt().update_req = Some(r);
        };
        ui.horizontal_wrapped(|ui| match &state {
            UpdateState::Idle => {
                if theme::secondary(ui, Some(ic::REFRESH), tr!("Buscar actualizaciones")).clicked() {
                    ask(UpdateReq::Check);
                }
            }
            UpdateState::Checking => {
                ui.add(egui::Spinner::new().size(14.0).color(accent()));
                ui.label(muted(tr!("Buscando actualizaciones…")));
            }
            UpdateState::UpToDate => {
                ui.label(theme::icon_text(ic::CHECK, &tr!("Tienes la última versión"), 14.5, col_ok()));
                if theme::secondary(ui, Some(ic::REFRESH), tr!("Buscar ahora")).clicked() {
                    ask(UpdateReq::Check);
                }
            }
            UpdateState::Available { version, .. } => {
                ui.label(semibold(tr!("Hay una versión nueva: {}", version), 14.0).color(accent()));
                if one_click {
                    let b = theme::primary(ui, Some(ic::DOWNLOAD), tr!("Actualizar ahora")).on_hover_text(tr!("Descarga la versión nueva, la pone en su sitio y vuelve a abrir Horizon"));
                    if b.clicked() {
                        ask(UpdateReq::Install);
                    }
                } else if theme::primary(ui, Some(ic::OPEN), tr!("Abrir la página de descargas")).clicked() {
                    win::open_url(crate::update::RELEASES_URL);
                }
            }
            UpdateState::Downloading(p) => {
                ui.vertical(|ui| {
                    ui.label(muted(tr!("Descargando la actualización… {}%", (p * 100.0).round() as u32)));
                    ui.add(egui::ProgressBar::new(*p).desired_height(6.0).desired_width(320.0).fill(accent()));
                });
            }
            UpdateState::Failed(e) => {
                ui.vertical(|ui| {
                    ui.label(RichText::new(tr!("No se pudo completar: {}", e)).color(col_warn()));
                    ui.horizontal_wrapped(|ui| {
                        if theme::secondary(ui, Some(ic::REFRESH), tr!("Reintentar")).clicked() {
                            ask(UpdateReq::Check);
                        }
                        if theme::secondary(ui, Some(ic::OPEN), tr!("Abrir la página de descargas")).clicked() {
                            win::open_url(crate::update::RELEASES_URL);
                        }
                    });
                });
            }
        });
        if matches!(state, UpdateState::Available { .. }) && !one_click {
            ui.label(muted(tr!("Esta versión no trae la huella del ejecutable portable: descárgala desde la página de descargas.")));
        }
        ui.add_space(6.0);
        let mut check = shared.cfg().check_updates;
        if theme::toggle_row(ui, tr!("Buscar actualizaciones al abrir Horizon"), tr!("Lee el archivo version.txt del repositorio de GitHub al abrir y cada 6 horas. No envía nada tuyo."), &mut check) {
            shared.edit_cfg(|c| c.check_updates = check);
        }
        ui.add_space(8.0);
        ui.label(muted(tr!("Gratis y de código abierto. Si te resulta útil, puedes apoyar el proyecto en Ko-fi.")));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if theme::primary(ui, Some(ic::HEART), tr!("Apoyar en Ko-fi")).clicked() {
                win::open_url(crate::config::KOFI_URL);
            }
            if theme::secondary(ui, Some(ic::CODE), tr!("Código en GitHub")).clicked() {
                win::open_url(crate::config::REPO_URL);
            }
        });
    });
}
