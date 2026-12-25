use crate::config::Config;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum ToastKind {
    #[default]
    Info,
    Success,
    /// Recordatorios y temporizador.
    Alert,
    Deleted,
    Edited,
    /// Amistades, servidores, nombres.
    Social,
    /// Un mensaje dice una de tus palabras.
    Keyword,
    /// Te mencionan o te responden.
    Mention,
    /// Temporizador de concentración: sale aunque esté activo «no molestar».
    Focus,
}

pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub at: Instant,
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum ServiceStatus {
    #[default]
    Off,
    Connecting,
    On,
    Error,
}

#[derive(Clone, Copy, Default, PartialEq)]
pub struct DiscordWin {
    pub found: bool,
    pub minimized: bool,
    pub focused: bool,
    /// La ventana activa (otra aplicación) tapa al menos la mitad de Discord: lo que se pinte
    /// encima de Discord no se vería.
    pub covered: bool,
    /// Rectángulo de cliente en píxeles físicos de pantalla.
    pub rect: [i32; 4],
    pub hwnd: isize,
}

#[derive(Default, Clone, Copy)]
pub struct SysStats {
    pub cpu: f32,
    pub ram_used: u64,
    pub ram_total: u64,
}

#[derive(Default)]
pub struct Runtime {
    pub logs: VecDeque<(chrono::DateTime<chrono::Local>, String)>,
    pub toasts: Vec<Toast>,
    pub bot: ServiceStatus,
    pub bot_user: String,
    pub bot_app_id: u64,
    pub rpc: ServiceStatus,
    pub rpc_error: String,
    /// «Juego simulado».
    pub game: ServiceStatus,
    pub game_error: String,
    /// En «Detectado de verdad»: el ejecutable que se está haciendo pasar por el juego.
    pub game_exe: String,
    /// Actualizaciones: lo último que se sabe y lo que pide el panel.
    pub update: crate::update::UpdateState,
    pub update_req: Option<crate::update::UpdateReq>,
    pub discord: DiscordWin,
    pub stats: SysStats,
    pub fixed_links: VecDeque<(String, String)>,
    pub msg_log: VecDeque<crate::dcache::LogEntry>,
    pub events: VecDeque<crate::dcache::EventEntry>,
    pub friends: Vec<crate::dcache::FriendRow>,
    pub hidden: Vec<(u64, Vec<crate::dcache::HiddenGuild>)>,
    pub accounts: Vec<(u64, String)>,
    pub cache_status: String,
    pub cache_sync_ms: u64,
    pub voice: Option<crate::voice::VoiceView>,
    pub voice_status: ServiceStatus,
    pub voice_error: String,
    pub voice_user: String,
    /// La autorización de la voz incluye `rpc.voice.write` (cambiar el volumen de cada persona).
    pub voice_write: bool,
    /// Volumen hasta 1000 %: amplificador sonando, último error y error del RPC al cambiar volúmenes.
    pub boost_active: bool,
    pub boost_error: String,
    pub boost_rpc_error: String,
    /// Último clic derecho dentro de Discord (píxeles de pantalla), para la tarjeta de volumen.
    pub right_click: Option<[i32; 2]>,
    /// Últimos avisos por palabras (el más reciente primero).
    pub word_hits: Vec<crate::activity::WordHit>,
    /// Temporizador de concentración.
    pub focus: crate::focus::Focus,
    /// «No molestar» activo ahora mismo, y por qué.
    pub dnd: Option<crate::focus::DndReason>,
    /// Avisos que se han callado durante el «no molestar» actual.
    pub muted: u32,
    pub adorn: crate::uia::Adorn,
    /// Desplazamiento medido desde la última lectura completa en cada lista con scroll
    /// (modo ultrarrápido): (generación de `adorn` a la que se aplica, [(lista, dy)]).
    pub shift: (u64, Vec<([i32; 4], i32)>),
    /// Desplazamiento de cada lista medido en la imagen de Discord (ver `scroll`).
    pub motion: Vec<crate::scroll::ListMotion>,
    /// El seguimiento por imagen funciona: manda él y no el sondeo por accesibilidad.
    pub pixel_scroll: bool,
    /// Servidores y DMs conocidos (se piden con `UiaReq::Places`); None hasta la respuesta.
    pub places: Option<Vec<crate::dcache::PlaceInfo>>,
    /// Clics recientes dentro de Discord (efecto de onda): posición en píxeles y momento.
    pub ripples: Vec<([i32; 2], std::time::Instant)>,
    /// Emojis y stickers del servidor pedido con `UiaReq::Expressions`.
    pub expressions: Option<(u64, Vec<crate::dcache::EmojiInfo>, Vec<crate::dcache::StickerInfo>)>,
    /// Zonas del overlay que deben recibir clics (píxeles físicos de pantalla).
    pub hot_rects: Vec<[i32; 4]>,
    /// Carpetas `store` encontradas (para la pestaña Detección).
    pub cache_dirs: Vec<String>,
    pub cache_last_sync: Option<Instant>,
    /// Mensajes que se han visto desaparecer de la pantalla en su sitio: (canal, mensaje, cuándo).
    pub ui_vanished: VecDeque<(u64, u64, Instant)>,
    /// Posición del cursor en píxeles físicos de pantalla.
    pub cursor: [i32; 2],
    /// Respuestas del hilo de accesibilidad a lo que pide el overlay.
    pub card: Option<(crate::uia::UserRef, crate::dcache::UserCard)>,
    pub msg_detail: Option<(u64, serde_json::Value)>,
    /// Canales de voz ocultos del servidor abierto que el RPC debe consultar.
    pub hidden_voice_want: Vec<u64>,
    pub hidden_voice: std::collections::HashMap<u64, crate::voice::HiddenVoice>,
    /// Último cambio de canal o servidor (lo detecta el título de la ventana de Discord).
    pub nav: Option<NavEvent>,
    /// Efectos del cuadro de mensaje pendientes de pintar (al escribir y al enviar).
    pub composer_fx: Vec<crate::composer::Fx>,
    /// Caja del mensaje de Discord mientras tiene el foco (para su borde).
    pub composer_box: Option<[i32; 4]>,
    /// Cuenta con la que has entrado en Discord (por el nombre de su panel de abajo).
    pub signed_in: Option<u64>,
    /// Canal y servidor abiertos, y el número de avisos sin leer que Discord pone en su título.
    pub place: Option<(String, String)>,
    pub unread: u32,
    /// Zona de la isla en píxeles de pantalla (para abrirla al pasar el ratón).
    pub notch_rect: Option<[i32; 4]>,
    /// Lo que suena en Windows (solo mientras la isla lo enseña).
    pub media: Option<crate::media::Media>,
}

#[derive(Clone, Debug)]
pub struct NavEvent {
    pub at: Instant,
    pub channel: String,
    pub server: String,
    /// Color de fondo de Discord en la zona de contenido, para el velo de la transición.
    pub bg: Option<[u8; 3]>,
}

impl NavEvent {
    /// «#general | Servidor - Discord» → («#general», «Servidor»). Quita el contador «(3) ».
    /// «(3) #general | Servidor - Discord» → 3.
    pub fn unread(title: &str) -> u32 {
        title.trim().strip_prefix('(').and_then(|r| r.split_once(')')).and_then(|(n, _)| n.parse().ok()).unwrap_or(0)
    }

    pub fn parse_title(title: &str) -> Option<(String, String)> {
        let t = title.trim();
        let t = t.strip_suffix(" - Discord").or_else(|| t.strip_suffix("- Discord"))?;
        let t = match t.strip_prefix('(').and_then(|r| r.split_once(") ")) {
            Some((n, rest)) if n.chars().all(|c| c.is_ascii_digit()) => rest,
            _ => t,
        };
        let (ch, srv) = t.split_once(" | ").unwrap_or((t, ""));
        (!ch.trim().is_empty()).then(|| (ch.trim().to_string(), srv.trim().to_string()))
    }
}

pub struct Shared {
    config: Mutex<Config>,
    runtime: Mutex<Runtime>,
    pub config_dirty: AtomicBool,
    pub ctx: OnceLock<eframe::egui::Context>,
    pub interactive: AtomicBool,
    pub overlay_hidden: AtomicBool,
    pub panel_requested: AtomicBool,
    pub quit_requested: AtomicBool,
    pub stats_wanted: AtomicBool,
    /// La isla enseña la música: el hilo de medios la consulta.
    pub media_wanted: AtomicBool,
    pub bot_running: AtomicBool,
    pub voice_auth_requested: AtomicBool,
    pub hidden_generation: AtomicU32,
    /// El cursor está encima de algo clicable del overlay.
    pub hot_hover: AtomicBool,
    /// Se hizo clic fuera de las zonas del overlay (cierra popups).
    pub outside_click: AtomicBool,
    /// Alt pulsado (muestra tarjetas de usuario y herramientas de mensaje).
    pub alt_down: AtomicBool,
    /// El overlay está en la franja de avisos (Discord no visible o aviso con Discord detrás).
    pub strip_mode: AtomicBool,
    pub uia_tx: OnceLock<std::sync::mpsc::Sender<crate::uia::UiaReq>>,
    next_id: AtomicU64,
}

pub type SharedRef = Arc<Shared>;

impl Shared {
    pub fn new(config: Config) -> SharedRef {
        let next = config.reminders.iter().map(|r| r.id).max().unwrap_or(0) + 1;
        Arc::new(Self {
            config: Mutex::new(config),
            runtime: Mutex::new(Runtime::default()),
            config_dirty: AtomicBool::new(false),
            ctx: OnceLock::new(),
            interactive: AtomicBool::new(false),
            overlay_hidden: AtomicBool::new(false),
            panel_requested: AtomicBool::new(false),
            quit_requested: AtomicBool::new(false),
            stats_wanted: AtomicBool::new(true),
            media_wanted: AtomicBool::new(false),
            bot_running: AtomicBool::new(false),
            voice_auth_requested: AtomicBool::new(false),
            hidden_generation: AtomicU32::new(0),
            hot_hover: AtomicBool::new(false),
            outside_click: AtomicBool::new(false),
            alt_down: AtomicBool::new(false),
            strip_mode: AtomicBool::new(false),
            uia_tx: OnceLock::new(),
            next_id: AtomicU64::new(next),
        })
    }

    pub fn cfg(&self) -> MutexGuard<'_, Config> {
        self.config.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Modifica la configuración y marca que hay que guardarla.
    pub fn edit_cfg<R>(&self, f: impl FnOnce(&mut Config) -> R) -> R {
        let r = f(&mut self.cfg());
        self.mark_dirty();
        r
    }

    pub fn mark_dirty(&self) {
        self.config_dirty.store(true, Ordering::Relaxed);
        self.repaint();
    }

    pub fn rt(&self) -> MutexGuard<'_, Runtime> {
        self.runtime.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn repaint(&self) {
        if let Some(ctx) = self.ctx.get() {
            ctx.request_repaint();
        }
    }

    pub fn log(&self, msg: impl Into<String>) {
        let msg = msg.into();
        if cfg!(debug_assertions) {
            eprintln!("{} {msg}", chrono::Local::now().format("%H:%M:%S"));
        }
        let mut rt = self.rt();
        rt.logs.push_back((chrono::Local::now(), msg));
        while rt.logs.len() > 300 {
            rt.logs.pop_front();
        }
        drop(rt);
        self.repaint();
    }

    pub fn toast(&self, kind: ToastKind, text: impl Into<String>) {
        let text = text.into();
        let mut rt = self.rt();
        if rt.dnd.is_some() && kind != ToastKind::Focus {
            // No molestar: no sale encima de Discord, pero queda en el registro.
            rt.muted += 1;
            drop(rt);
            self.log(text);
            return;
        }
        rt.toasts.push(Toast { text: text.clone(), kind, at: Instant::now() });
        if rt.toasts.len() > 5 {
            rt.toasts.remove(0);
        }
        drop(rt);
        self.log(text);
    }

    pub fn uia(&self, req: crate::uia::UiaReq) {
        if let Some(tx) = self.uia_tx.get() {
            let _ = tx.send(req);
        }
    }

    pub fn next_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::NavEvent;

    #[test]
    fn title() {
        let p = |t: &str| NavEvent::parse_title(t);
        assert_eq!(p("general | Mi server - Discord"), Some(("general".into(), "Mi server".into())));
        // Contador de no leídos delante.
        assert_eq!(p("(3) general | Mi server - Discord"), Some(("general".into(), "Mi server".into())));
        // Un paréntesis que no es contador se queda.
        assert_eq!(p("(beta) chat | S - Discord"), Some(("(beta) chat".into(), "S".into())));
        // Mensajes directos y la portada: sin servidor.
        assert_eq!(p("@amigo - Discord"), Some(("@amigo".into(), String::new())));
        // Otra ventana, o el título vacío de Discord al arrancar.
        assert_eq!(p("YouTube - Vivaldi"), None);
        assert_eq!(p("Discord"), None);
    }
}
