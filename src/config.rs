use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    pub overlay: OverlayCfg,
    pub clipboard: ClipboardCfg,
    pub rpc: RpcCfg,
    /// «Juego simulado»: la actividad de un juego elegido por su ID.
    pub game: GameCfg,
    pub bot: BotCfg,
    pub logger: LoggerCfg,
    pub notifier: NotifierCfg,
    pub voice: VoiceCfg,
    pub narrator: NarratorCfg,
    pub boost: BoostCfg,
    /// Estadísticas de actividad (a partir de la caché local de Discord).
    pub stats: StatsCfg,
    /// Avisos cuando un mensaje dice una de tus palabras.
    pub words: WordsCfg,
    /// Historial de llamadas.
    pub calls: CallsCfg,
    /// Bandeja de menciones y respuestas.
    pub mentions: MentionsCfg,
    /// No molestar: silencia los avisos de Horizon por horario o con pantalla completa.
    pub dnd: DndCfg,
    /// Temporizador de concentración (Pomodoro).
    pub focus: FocusCfg,
    /// Ya vio la guía de la primera vez.
    pub onboarded: bool,
    /// Cuenta que se enseña en Inicio; `None` = la abierta en Discord (o la más reciente).
    pub home_account: Option<u64>,
    /// La aplicación del Developer Portal que usan Rich Presence, la voz y los comandos.
    pub app: AppCfg,
    pub snippets: Vec<Snippet>,
    pub saved: Vec<SavedMessage>,
    pub reminders: Vec<Reminder>,
    pub notes: String,
    pub autostart: bool,
    pub start_hidden: bool,
    pub translate_to: String,
    /// Idioma del programa: un código de `i18n::Lang` o «auto» (el de Windows).
    pub lang: String,
    /// Mirar en GitHub si hay una versión nueva (al abrir y cada 6 horas).
    pub check_updates: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            overlay: OverlayCfg::default(),
            clipboard: ClipboardCfg::default(),
            rpc: RpcCfg::default(),
            game: GameCfg::default(),
            bot: BotCfg::default(),
            logger: LoggerCfg::default(),
            notifier: NotifierCfg::default(),
            voice: VoiceCfg::default(),
            narrator: NarratorCfg::default(),
            boost: BoostCfg::default(),
            stats: StatsCfg::default(),
            words: WordsCfg::default(),
            calls: CallsCfg::default(),
            mentions: MentionsCfg::default(),
            dnd: DndCfg::default(),
            focus: FocusCfg::default(),
            onboarded: false,
            home_account: None,
            app: AppCfg::default(),
            snippets: vec![
                Snippet { name: "shrug".into(), text: "¯\\_(ツ)_/¯".into() },
                Snippet { name: "tableflip".into(), text: "(╯°□°)╯︵ ┻━┻".into() },
                Snippet { name: "lenny".into(), text: "( ͡° ͜ʖ ͡°)".into() },
            ],
            saved: Vec::new(),
            reminders: Vec::new(),
            notes: String::new(),
            autostart: false,
            start_hidden: false,
            translate_to: "es".into(),
            lang: "auto".into(),
            check_updates: true,
        }
    }
}

/// Temas de color de Horizon: acento y segundo color, usados en el panel y en todo lo que
/// Horizon pinta encima de Discord.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, Debug)]
pub enum ThemePreset {
    /// Cian e índigo del logo.
    #[default]
    Horizon,
    Aurora,
    Sakura,
    Ambar,
    Violeta,
    Custom,
}

impl ThemePreset {
    pub const ALL: [ThemePreset; 6] = [Self::Horizon, Self::Aurora, Self::Sakura, Self::Ambar, Self::Violeta, Self::Custom];

    pub fn label(self) -> &'static str {
        match self {
            Self::Horizon => "Horizon",
            Self::Aurora => "Aurora",
            Self::Sakura => "Sakura",
            Self::Ambar => tr!("Ámbar"),
            Self::Violeta => tr!("Violeta"),
            Self::Custom => tr!("Propio"),
        }
    }

    /// (acento, segundo color). Todos los acentos son claros: el texto encima es oscuro.
    pub fn colors(self, custom: [[u8; 3]; 2]) -> [[u8; 3]; 2] {
        match self {
            Self::Horizon => [[0x1F, 0xC8, 0xFF], [0x5D, 0x6B, 0xFF]],
            Self::Aurora => [[0x3D, 0xDC, 0x97], [0x1F, 0xA3, 0xFF]],
            Self::Sakura => [[0xFF, 0x7A, 0xB6], [0xB4, 0x6B, 0xFF]],
            Self::Ambar => [[0xFF, 0xB5, 0x47], [0xFF, 0x6B, 0x5D]],
            Self::Violeta => [[0xB3, 0x9C, 0xFF], [0x6B, 0x5D, 0xFF]],
            Self::Custom => custom,
        }
    }
}

/// Fondo del panel de Horizon (y de las tarjetas que pinta encima de Discord).
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, Debug)]
pub enum PanelTheme {
    /// Azul noche (el de siempre).
    #[default]
    Horizon,
    /// Negro, para pantallas OLED.
    Midnight,
    /// Gris neutro.
    Graphite,
    Light,
}

impl PanelTheme {
    pub const ALL: [PanelTheme; 4] = [Self::Horizon, Self::Midnight, Self::Graphite, Self::Light];

    pub fn label(self) -> &'static str {
        match self {
            Self::Horizon => tr!("Azul noche"),
            Self::Midnight => tr!("Medianoche"),
            Self::Graphite => tr!("Grafito"),
            Self::Light => tr!("Claro"),
        }
    }

    /// Posición en `theme::SURFACES`.
    pub fn index(self) -> u8 {
        self as u8
    }
}

/// Marco alrededor de la ventana de Discord.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, Debug)]
pub enum BorderStyle {
    #[default]
    Off,
    /// Línea fina con los dos colores del tema.
    Line,
    /// Línea con resplandor hacia dentro.
    Glow,
    /// Los colores recorren el borde despacio.
    Flow,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LookCfg {
    pub theme: ThemePreset,
    /// Fondo del panel: azul noche, medianoche, grafito o claro.
    pub panel: PanelTheme,
    pub custom: [[u8; 3]; 2],
    pub border: BorderStyle,
    /// Radio de las esquinas del marco, en píxeles de pantalla (0: rectas).
    pub border_radius: f32,
    /// Qué esquinas se redondean: arriba izquierda, arriba derecha, abajo derecha, abajo izquierda.
    pub border_corners: [bool; 4],
    /// Onda en forma de rombo donde haces clic dentro de Discord.
    pub ripple: bool,
    /// Nombres de voz coloreados con un degradado del color del rol a uno más claro.
    pub name_gradient: bool,
    /// Velo del color del tema sobre Discord, 0 (nada) a 0,2.
    pub tint: f32,
    /// Marca en la barra de título de Discord.
    pub brand: BrandCfg,
    /// Icono propio en el botón de arriba a la izquierda (el logo de Discord).
    pub home_icon: HomeIconCfg,
    /// Efectos en el cuadro de mensaje de Discord al escribir y al enviar.
    pub composer: ComposerFxCfg,
    /// Estela detrás del ratón dentro de Discord.
    pub cursor_trail: CursorTrail,
    /// Partículas que caen o brillan sobre Discord.
    pub ambient: Ambient,
    /// Cantidad de partículas (0,2 a 1).
    pub ambient_amount: f32,
    /// Cursor propio mientras el ratón está encima de Discord.
    pub cursor: CustomCursor,
    /// Brillo que late alrededor del avatar de quien habla en la lista de voz.
    pub speak_glow: bool,
    /// Fondo claro de día y `panel` de noche.
    pub auto_panel: bool,
    /// Hora (0-23) a la que empieza el día y a la que empieza la noche.
    pub day_start: u8,
    pub night_start: u8,
}

impl LookCfg {
    /// El fondo del panel que toca a esta hora (con el cambio automático, claro de día).
    pub fn panel_at(&self, hour: u32) -> PanelTheme {
        if !self.auto_panel {
            return self.panel;
        }
        let (a, b, h) = (u32::from(self.day_start.min(23)), u32::from(self.night_start.min(23)), hour % 24);
        let day = if a <= b { h >= a && h < b } else { h >= a || h < b };
        if day {
            PanelTheme::Light
        } else if self.panel == PanelTheme::Light {
            PanelTheme::Horizon
        } else {
            self.panel
        }
    }
}

impl Default for LookCfg {
    fn default() -> Self {
        Self {
            theme: ThemePreset::Horizon,
            panel: PanelTheme::Horizon,
            custom: [[0x1F, 0xC8, 0xFF], [0x5D, 0x6B, 0xFF]],
            border: BorderStyle::Off,
            border_radius: 10.0,
            border_corners: [true; 4],
            ripple: false,
            name_gradient: false,
            tint: 0.0,
            brand: BrandCfg::default(),
            home_icon: HomeIconCfg::default(),
            composer: ComposerFxCfg::default(),
            cursor_trail: CursorTrail::Off,
            ambient: Ambient::Off,
            ambient_amount: 0.5,
            cursor: CustomCursor::default(),
            speak_glow: false,
            auto_panel: false,
            day_start: 8,
            night_start: 20,
        }
    }
}

/// De dónde salen los colores del texto de la marca.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, Debug)]
pub enum BrandColors {
    /// Degradado con los dos colores del tema.
    #[default]
    Theme,
    /// Degradado con dos colores elegidos.
    Custom,
    /// Un solo color (el primero de los propios).
    Solid,
}

/// Marca en la barra de título de Discord: se ve que Horizon está activo y un clic abre el
/// panel.
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct BrandCfg {
    pub enabled: bool,
    /// Texto que se muestra (hasta 24 caracteres).
    pub text: String,
    /// El rombo del logo delante del texto.
    pub logo: bool,
    pub colors: BrandColors,
    pub custom: [[u8; 3]; 2],
    /// El degradado recorre el texto despacio.
    pub animated: bool,
    /// Texto en negrita (semibold) o normal.
    pub bold: bool,
}

impl Default for BrandCfg {
    fn default() -> Self {
        Self { enabled: true, text: "Horizon".into(), logo: true, colors: BrandColors::Theme, custom: [[0xFF, 0x7A, 0xB6], [0x1F, 0xC8, 0xFF]], animated: false, bold: true }
    }
}

impl BrandCfg {
    /// Los dos extremos del degradado (iguales si es un color liso).
    pub fn ends(&self, theme: [[u8; 3]; 2]) -> [[u8; 3]; 2] {
        match self.colors {
            BrandColors::Theme => theme,
            BrandColors::Custom => self.custom,
            BrandColors::Solid => [self.custom[0]; 2],
        }
    }

    pub fn label(&self) -> &str {
        let t = self.text.trim();
        if t.is_empty() {
            "Horizon"
        } else {
            t
        }
    }
}

impl LookCfg {
    pub fn palette(&self) -> [[u8; 3]; 2] {
        self.theme.colors(self.custom)
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct HomeIconCfg {
    pub enabled: bool,
    /// Imagen propia (PNG, GIF animado o APNG). Vacío: el logo de Horizon.
    pub path: String,
    /// Reborde alrededor del botón (con el icono propio o con el de Discord), con los mismos
    /// estilos que el marco de la ventana.
    pub ring: BorderStyle,
    pub ring_colors: BrandColors,
    pub ring_custom: [[u8; 3]; 2],
    /// Grosor de la línea, en puntos.
    pub ring_width: f32,
}

impl Default for HomeIconCfg {
    fn default() -> Self {
        Self { enabled: true, path: String::new(), ring: BorderStyle::Off, ring_colors: BrandColors::Theme, ring_custom: [[0xFF, 0x7A, 0xB6], [0x1F, 0xC8, 0xFF]], ring_width: 2.0 }
    }
}

impl HomeIconCfg {
    /// Los dos extremos del degradado del reborde (iguales si es un color liso).
    pub fn ring_ends(&self, theme: [[u8; 3]; 2]) -> [[u8; 3]; 2] {
        match self.ring_colors {
            BrandColors::Theme => theme,
            BrandColors::Custom => self.ring_custom,
            BrandColors::Solid => [self.ring_custom[0]; 2],
        }
    }
}

/// Efecto donde está el cursor de texto cada vez que escribes en Discord.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, Debug)]
pub enum TypingFx {
    #[default]
    Off,
    /// Chispas que saltan hacia arriba desde el cursor.
    Sparks,
    /// Un rombo pequeño que sube y se apaga.
    Diamonds,
    /// Una línea de luz bajo lo último que has escrito.
    Trail,
}

/// Efecto en el cuadro de mensaje al enviar.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, Debug)]
pub enum SendFx {
    #[default]
    Off,
    /// Un rombo sale disparado hacia el chat, con estela.
    Launch,
    /// Rombos y chispas que estallan desde el final del texto.
    Burst,
    /// Un barrido de luz recorre el cuadro y su borde se ilumina.
    Sweep,
}

/// Cursores propios (archivos `.cur` o `.ani` copiados a la carpeta de Horizon). Vacío: el de
/// Windows para ese caso.
#[derive(Clone, Serialize, Deserialize, PartialEq, Default, Debug)]
#[serde(default)]
pub struct CustomCursor {
    pub enabled: bool,
    /// Flecha normal.
    pub normal: String,
    /// Mano de los enlaces y botones.
    pub link: String,
    /// Barra de escribir texto.
    pub text: String,
}

/// Estela detrás del ratón.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, Debug)]
pub enum CursorTrail {
    #[default]
    Off,
    /// Rombos pequeños que se quedan atrás y se apagan.
    Diamonds,
    /// Una cola de luz continua.
    Comet,
}

/// Ambiente sobre Discord.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, Debug)]
pub enum Ambient {
    #[default]
    Off,
    /// Copos que caen despacio y se mecen.
    Snow,
    /// Rombos diminutos que titilan en su sitio y suben muy despacio.
    Stars,
    /// Puntos de luz que flotan, se encienden y se apagan.
    Fireflies,
    /// Pétalos que caen girando, con los colores del tema.
    Petals,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ComposerFxCfg {
    pub typing: TypingFx,
    pub send: SendFx,
    /// Borde de la caja del mensaje mientras tiene el foco.
    pub border: BorderStyle,
    pub colors: BrandColors,
    pub custom: [[u8; 3]; 2],
    /// Tamaño de los efectos (0,6 a 1,6).
    pub size: f32,
}

impl Default for ComposerFxCfg {
    fn default() -> Self {
        Self { typing: TypingFx::Off, send: SendFx::Off, border: BorderStyle::Off, colors: BrandColors::Theme, custom: [[0xFF, 0x7A, 0xB6], [0x1F, 0xC8, 0xFF]], size: 1.0 }
    }
}

impl ComposerFxCfg {
    pub fn active(&self) -> bool {
        self.typing != TypingFx::Off || self.send != SendFx::Off || self.border != BorderStyle::Off
    }

    /// Los dos extremos del degradado (iguales si es un color liso).
    pub fn ends(&self, theme: [[u8; 3]; 2]) -> [[u8; 3]; 2] {
        match self.colors {
            BrandColors::Theme => theme,
            BrandColors::Custom => self.custom,
            BrandColors::Solid => [self.custom[0]; 2],
        }
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct OverlayCfg {
    pub enabled: bool,
    pub opacity: f32,
    pub clock: bool,
    pub seconds: bool,
    pub system: bool,
    pub timer: bool,
    pub notes: bool,
    pub snippets: bool,
    pub status: bool,
    pub toasts: bool,
    pub voice: bool,
    pub log_feed: bool,
    /// Pinta el color de rol encima de los nombres de los canales de voz de la barra lateral.
    pub voice_colors: bool,
    /// Marca «Mensaje borrado» en el hueco donde estaba el mensaje.
    pub deleted_markers: bool,
    /// Marca «ver original» en los mensajes editados.
    pub edited_markers: bool,
    /// Tarjeta de usuario al mantener Alt sobre un nombre.
    pub user_cards: bool,
    /// Barra «Traducir · Copiar · Datos» al mantener Alt sobre un mensaje.
    pub message_tools: bool,
    /// Fila «Canales ocultos» encima de la lista de canales del servidor abierto.
    pub hidden_badge: bool,
    /// Quién está en los canales de voz ocultos (por el RPC local; necesita la voz autorizada).
    pub hidden_voice: bool,
    /// Al pasar el ratón por un servidor de la barra: quién está en voz, también en los
    /// canales ocultos (por el RPC local).
    pub guild_peek: bool,
    pub animate: AnimateCfg,
    pub transition: TransitionCfg,
    /// Ritmo de lectura de la interfaz de Discord.
    pub speed: ScanSpeed,
    /// Ultrarrápido con Discord delante: las marcas siguen al scroll en milisegundos.
    pub ultra_focused: bool,
    /// Tema de Horizon y efectos de estética sobre Discord.
    pub look: LookCfg,
    /// Posición de cada widget; valores negativos = distancia al borde derecho/inferior.
    pub positions: HashMap<String, [f32; 2]>,
    /// Isla arriba en el centro de Discord (como el notch de un Mac).
    pub notch: NotchCfg,
    /// Widget «Hora en el mundo».
    pub world: bool,
    /// Zonas horarias del widget: (nombre de zona de Windows, etiqueta).
    pub world_zones: Vec<(String, String)>,
    /// Widget «Lo que suena».
    pub now_playing: bool,
    /// Widget «Concentración».
    pub focus: bool,
}

impl Default for OverlayCfg {
    fn default() -> Self {
        Self {
            enabled: true,
            opacity: 0.92,
            clock: false,
            seconds: false,
            system: false,
            timer: false,
            notes: false,
            snippets: false,
            status: false,
            toasts: true,
            voice: true,
            log_feed: true,
            voice_colors: true,
            deleted_markers: true,
            edited_markers: true,
            user_cards: true,
            message_tools: true,
            hidden_badge: true,
            hidden_voice: true,
            guild_peek: true,
            animate: AnimateCfg::default(),
            transition: TransitionCfg::default(),
            speed: ScanSpeed::Fast,
            ultra_focused: true,
            look: LookCfg::default(),
            positions: HashMap::new(),
            notch: NotchCfg::default(),
            world: false,
            world_zones: Vec::new(),
            now_playing: false,
            focus: false,
        }
    }
}

/// AlwaysAnimate: avatares e iconos animados pintados encima de los estáticos.
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AnimateCfg {
    pub mine: bool,
    pub others: bool,
    pub servers: bool,
}

impl Default for AnimateCfg {
    fn default() -> Self {
        Self { mine: true, others: false, servers: false }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
pub enum TransitionStyle {
    Off,
    /// Velo del color de fondo que se desvanece.
    Fade,
    /// Velo que se retira hacia la derecha con el borde en diagonal.
    Curtain,
    /// Franja de luz en diagonal que cruza la zona del chat.
    Sweep,
    /// El velo se abre por una ventana en forma de rombo (el del logo) que crece desde el centro.
    Prism,
    /// Lamas horizontales que se abren en cascada de arriba abajo.
    Blinds,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TransitionCfg {
    pub style: TransitionStyle,
    pub ms: u32,
    /// Opacidad inicial del velo (Fundido y Cortina) o brillo de la franja.
    pub strength: f32,
    pub color: [u8; 3],
    /// Etiqueta con el nombre del canal al entrar.
    pub chip: bool,
}

impl Default for TransitionCfg {
    fn default() -> Self {
        Self { style: TransitionStyle::Prism, ms: 480, strength: 0.85, color: [0x1F, 0xC8, 0xFF], chip: true }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
pub enum ScanSpeed {
    /// Menos lecturas: menos CPU para Discord y para el overlay.
    Saver,
    Balanced,
    /// Lecturas seguidas mientras usas Discord.
    Fast,
}

/// Estadísticas de actividad.
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct StatsCfg {
    pub enabled: bool,
}

impl Default for StatsCfg {
    fn default() -> Self {
        Self { enabled: true }
    }
}

/// Avisos por palabras.
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct WordsCfg {
    pub enabled: bool,
    /// Palabras o frases (sin distinguir mayúsculas ni tildes).
    pub words: Vec<String>,
    pub ignore_bots: bool,
}

impl Default for WordsCfg {
    fn default() -> Self {
        Self { enabled: false, words: Vec::new(), ignore_bots: true }
    }
}

/// Historial de llamadas.
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CallsCfg {
    pub enabled: bool,
}

impl Default for CallsCfg {
    fn default() -> Self {
        Self { enabled: true }
    }
}

/// Bandeja de menciones.
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct MentionsCfg {
    pub enabled: bool,
    /// Aviso encima de Discord cuando llega una mención nueva.
    pub notify: bool,
    /// Contar también @everyone y @here.
    pub everyone: bool,
}

impl Default for MentionsCfg {
    fn default() -> Self {
        Self { enabled: true, notify: true, everyone: false }
    }
}

/// No molestar programado.
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct DndCfg {
    /// Por horario.
    pub scheduled: bool,
    /// Minutos desde medianoche.
    pub from: u16,
    pub to: u16,
    /// Mientras un juego o vídeo está a pantalla completa, o Windows está en modo presentación.
    pub fullscreen: bool,
    /// Al terminar, un aviso con cuántos se callaron.
    pub summary: bool,
}

impl Default for DndCfg {
    fn default() -> Self {
        Self { scheduled: false, from: 23 * 60, to: 8 * 60, fullscreen: false, summary: true }
    }
}

impl DndCfg {
    /// ¿Esa hora del día (minutos desde medianoche) cae dentro del horario?
    pub fn in_schedule(&self, minute: u16) -> bool {
        let (a, b, m) = (self.from % 1440, self.to % 1440, minute % 1440);
        if a == b {
            return false;
        }
        if a < b { m >= a && m < b } else { m >= a || m < b }
    }
}

/// Temporizador de concentración.
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct FocusCfg {
    pub work_min: u16,
    pub break_min: u16,
    /// Silenciar los avisos mientras te concentras.
    pub mute: bool,
}

impl Default for FocusCfg {
    fn default() -> Self {
        Self { work_min: 25, break_min: 5, mute: true }
    }
}

/// Volumen hasta 1000 % por persona (como VolumeBooster de Vencord, sin tocar Discord).
#[derive(Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct BoostCfg {
    pub enabled: bool,
    /// Volumen elegido para cada persona (id de usuario → %, de 0 a 1000). Quien no está aquí
    /// suena como lo tengas en Discord.
    pub levels: std::collections::BTreeMap<String, u32>,
    /// Volumen que tenía cada persona en Discord antes de que Horizon lo cambiara. Se le
    /// devuelve al apagar el plugin, al salir del canal o al abrir Horizon tras un cierre.
    pub saved: std::collections::BTreeMap<String, f32>,
}

/// VcNarrator: anuncia por voz quién entra y sale de tu canal.
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct NarratorCfg {
    pub enabled: bool,
    pub joins: bool,
    pub leaves: bool,
    pub mutes: bool,
    /// 0..=100
    pub volume: u8,
    /// -10..=10
    pub rate: i8,
    pub join_text: String,
    pub leave_text: String,
}

/// Frases de serie del narrador (se guardan en el idioma que hubiera al crearlas).
const JOIN_TEXT: &str = trk!("{nombre} ha entrado");
const LEAVE_TEXT: &str = trk!("{nombre} se ha ido");

impl NarratorCfg {
    /// Si las frases son las de serie en algún idioma, las pasa al idioma activo; las que haya
    /// escrito el usuario no se tocan.
    pub fn localize_defaults(&mut self) {
        for (text, key) in [(&mut self.join_text, JOIN_TEXT), (&mut self.leave_text, LEAVE_TEXT)] {
            if crate::i18n::Lang::ALL.iter().any(|l| crate::i18n::text_in(*l, key) == text.as_str()) {
                *text = crate::i18n::tr(key).to_string();
            }
        }
    }
}

impl Default for NarratorCfg {
    fn default() -> Self {
        Self {
            enabled: false,
            joins: true,
            leaves: true,
            mutes: false,
            volume: 70,
            rate: 1,
            join_text: crate::i18n::tr(JOIN_TEXT).into(),
            leave_text: crate::i18n::tr(LEAVE_TEXT).into(),
        }
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ClipboardCfg {
    pub enabled: bool,
    pub strip_trackers: bool,
    pub twitter: bool,
    pub instagram: bool,
    pub tiktok: bool,
    pub reddit: bool,
    pub bluesky: bool,
    pub notify: bool,
}

impl Default for ClipboardCfg {
    fn default() -> Self {
        Self {
            enabled: true,
            strip_trackers: true,
            twitter: true,
            instagram: true,
            tiktok: false,
            reddit: false,
            bluesky: false,
            notify: true,
        }
    }
}

/// Un juego (una aplicación de Discord) tal como lo devuelve la API pública.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct GameInfo {
    pub id: String,
    pub name: String,
    /// Hash del icono de la aplicación (vacío si no tiene).
    pub icon: String,
}

impl GameInfo {
    pub fn icon_url(&self) -> Option<String> {
        (!self.icon.is_empty()).then(|| format!("https://cdn.discordapp.com/app-icons/{}/{}.png?size=64", self.id, self.icon))
    }
}

/// Cómo llega el juego a Discord.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum GameMode {
    /// Rich Presence con el ID del juego: sale en el perfil, pero no cuenta como jugado.
    #[default]
    Presence,
    /// Un programa vacío con el nombre del ejecutable del juego: Discord lo detecta como el
    /// juego de verdad (cuenta para la racha y el tiempo jugado).
    Detected,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct GameCfg {
    pub enabled: bool,
    pub mode: GameMode,
    pub game: Option<GameInfo>,
    /// Los últimos elegidos, el más reciente primero.
    pub recent: Vec<GameInfo>,
    pub show_elapsed: bool,
}

impl Default for GameCfg {
    fn default() -> Self {
        Self { enabled: false, mode: GameMode::Presence, game: None, recent: Vec::new(), show_elapsed: true }
    }
}

impl GameCfg {
    pub const RECENT: usize = 8;

    /// Lo pone como juego actual y lo sube a recientes.
    pub fn pick(&mut self, g: GameInfo) {
        self.recent.retain(|r| r.id != g.id);
        self.recent.insert(0, g.clone());
        self.recent.truncate(Self::RECENT);
        self.game = Some(g);
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct RpcCfg {
    pub enabled: bool,
    /// Obsoleto: se migra a `app.client_id` al cargar.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub client_id: String,
    pub details: String,
    pub state: String,
    pub large_image: String,
    pub large_text: String,
    pub small_image: String,
    pub small_text: String,
    pub button1: (String, String),
    pub button2: (String, String),
    pub show_elapsed: bool,
}

impl Default for RpcCfg {
    fn default() -> Self {
        Self {
            enabled: false,
            client_id: String::new(),
            details: "Usando Horizon dsOverlay".into(),
            state: String::new(),
            large_image: String::new(),
            large_text: String::new(),
            small_image: String::new(),
            small_text: String::new(),
            button1: Default::default(),
            button2: Default::default(),
            show_elapsed: true,
        }
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct BotCfg {
    /// Token cifrado con DPAPI (solo descifrable por tu usuario de Windows), en base64.
    pub token_protected: String,
    pub autostart: bool,
    pub owner_only: bool,
    pub owner_id: String,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LoggerCfg {
    pub enabled: bool,
    pub notify_deleted: bool,
    pub notify_edited: bool,
    pub ignore_bots: bool,
    pub ignore_self: bool,
    pub only_dms: bool,
    /// Confirmar borrados dudosos viendo cómo desaparecen de la pantalla.
    pub ui_confirm: bool,
    /// En qué sitios se registran (y avisan) los mensajes borrados y editados.
    pub scope: Scope,
    pub places: Vec<PlaceRef>,
}

impl Default for LoggerCfg {
    fn default() -> Self {
        Self { enabled: true, notify_deleted: true, notify_edited: false, ignore_bots: true, ignore_self: true, only_dms: false, ui_confirm: true, scope: Scope::All, places: Vec::new() }
    }
}

impl LoggerCfg {
    /// ¿Entra un mensaje de este sitio según la lista? (servidor, o canal si es un DM)
    pub fn covers(&self, guild: Option<u64>, channel: u64) -> bool {
        let listed = self.places.iter().any(|p| if p.guild { Some(p.id) == guild } else { guild.is_none() && p.id == channel });
        match self.scope {
            Scope::All => true,
            Scope::Only => listed,
            Scope::Except => !listed,
        }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, Debug)]
pub enum Scope {
    #[default]
    All,
    /// Solo los sitios de la lista.
    Only,
    /// Todos menos los de la lista.
    Except,
}

/// Un servidor o una conversación directa. Se guarda el nombre para enseñarlo aunque la
/// caché ya no lo tenga.
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct PlaceRef {
    pub id: u64,
    /// true: servidor; false: DM o grupo (el id es el del canal).
    pub guild: bool,
    pub name: String,
}

/// Qué cambios sociales se avisan. `enabled` es el interruptor general de los avisos;
/// todo se sigue guardando en el historial aunque no se avise.
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct NotifierCfg {
    pub enabled: bool,
    pub friends: bool,
    pub requests: bool,
    pub blocks: bool,
    pub servers: bool,
    pub groups: bool,
    pub names: bool,
}

impl Default for NotifierCfg {
    fn default() -> Self {
        Self { enabled: true, friends: true, requests: true, blocks: true, servers: true, groups: true, names: true }
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct AppCfg {
    pub client_id: String,
    /// Client Secret cifrado con DPAPI.
    pub secret_protected: String,
    /// Nombre e icono de la app tal y como los devuelve Discord (solo para mostrarlos).
    pub name: String,
    /// Se ha comprobado que http://localhost está en los redirects (lo confirma el usuario).
    pub redirect_done: bool,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct VoiceCfg {
    pub enabled: bool,
    /// Obsoletos: se migran a `app` al cargar.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub client_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub secret_protected: String,
    /// Tokens OAuth2 (JSON) cifrados con DPAPI.
    pub token_protected: String,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Snippet {
    pub name: String,
    pub text: String,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct SavedMessage {
    pub author: String,
    pub content: String,
    pub link: String,
    pub saved_at: i64,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Reminder {
    pub id: u64,
    pub due: i64,
    pub text: String,
    /// Usuario de Discord al que avisar por DM (si se creó con /remind).
    pub user_id: Option<u64>,
}

pub const APP_NAME: &str = "Horizon dsOverlay";
pub const AUTHOR: &str = "x04000";
pub const KOFI_URL: &str = "https://ko-fi.com/x04000";
pub const REPO_URL: &str = "https://github.com/x04000/HorizonDsOverlay";

pub fn data_dir() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        // Solo depuración: HZ_DATA_DIR usa otra carpeta (para probar sin tocar tu configuración).
        if let Some(d) = std::env::var_os("HZ_DATA_DIR").filter(|_| cfg!(debug_assertions)) {
            let d = PathBuf::from(d);
            let _ = std::fs::create_dir_all(&d);
            return d;
        }
        let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
        let dir = base.join(APP_NAME);
        // La versión anterior se llamaba DiscordOverlay: se trae su carpeta tal cual.
        let old = base.join("DiscordOverlay");
        if !dir.exists() && old.is_dir() {
            let _ = std::fs::rename(&old, &dir);
        }
        let _ = std::fs::create_dir_all(&dir);
        dir
    })
    .clone()
}

fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

impl Config {
    pub fn load() -> Self {
        let mut c: Self = std::fs::read_to_string(config_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        c.migrate();
        c
    }

    /// Antes cada función tenía su propio Application ID; ahora hay una sola aplicación.
    fn migrate(&mut self) {
        if self.app.client_id.trim().is_empty() {
            let from = [&self.voice.client_id, &self.rpc.client_id].into_iter().find(|s| !s.trim().is_empty()).cloned();
            if let Some(id) = from {
                self.app.client_id = id.trim().to_string();
            }
        }
        if self.app.secret_protected.is_empty() && !self.voice.secret_protected.is_empty() {
            self.app.secret_protected = std::mem::take(&mut self.voice.secret_protected);
        }
        self.voice.client_id.clear();
        self.voice.secret_protected.clear();
        self.rpc.client_id.clear();
        if self.rpc.details == "Usando DiscordOverlay" {
            self.rpc.details = "Usando Horizon dsOverlay".into();
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        let tmp = config_path().with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, config_path())
    }
}

/// Forma de la isla.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, Debug)]
pub enum NotchShape {
    /// Pegada al borde, con las esquinas de fuera curvadas hacia dentro (como el notch de un Mac).
    Mac,
    /// Pastilla flotante con los extremos redondos.
    #[default]
    Pill,
    /// Rectángulo con las esquinas poco redondeadas.
    Card,
    /// El icono en una burbuja aparte y el resto en la pastilla (al abrirse se juntan).
    Split,
}

/// Relleno de la isla.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, Debug)]
pub enum NotchFill {
    #[default]
    Black,
    /// Degradado oscuro con los colores del tema.
    Theme,
    /// Un color elegido.
    Color,
    /// Degradado entre dos colores elegidos.
    Gradient,
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, Debug)]
pub enum NotchEdge {
    #[default]
    Top,
    Bottom,
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, Debug)]
pub enum NotchAlign {
    Left,
    #[default]
    Center,
    Right,
}

/// Icono del extremo de la isla.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, Debug)]
pub enum NotchIcon {
    #[default]
    Horizon,
    Diamond,
    /// Imagen elegida (PNG, GIF o APNG).
    Custom,
    Off,
}

/// Qué enseña cada hueco de la isla recogida.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, Debug)]
pub enum NotchInfo {
    Off,
    /// Servidor o conversación abierta (del título de Discord).
    #[default]
    Place,
    Clock,
    Date,
    /// La canción que suena en Windows.
    Music,
    /// Uso de CPU y RAM.
    System,
    Timer,
    /// Avisos sin leer que Discord pone en su título.
    Unread,
}

/// Qué enseña la isla abierta.
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
pub struct NotchOpen {
    pub clock: bool,
    pub place: bool,
    pub unread: bool,
    pub call: bool,
    pub music: bool,
    pub system: bool,
    pub timer: bool,
}

impl Default for NotchOpen {
    fn default() -> Self {
        Self { clock: true, place: true, unread: true, call: true, music: true, system: false, timer: true }
    }
}

/// Isla: una pieza negra (o del color que elijas) arriba o abajo de Discord, como el notch de
/// un Mac, que crece con avisos, llamadas y al pasar el ratón.
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
pub struct NotchCfg {
    pub enabled: bool,
    /// Los avisos salen dentro de la isla en vez de en la pila de arriba.
    pub toasts: bool,
    /// Se abre con detalles al pasar el ratón por encima.
    pub hover: bool,
    pub shape: NotchShape,
    pub fill: NotchFill,
    pub fill_colors: [[u8; 3]; 2],
    /// Opacidad del relleno (0,35 a 1).
    pub opacity: f32,
    pub border: BorderStyle,
    pub border_colors: BrandColors,
    pub border_custom: [[u8; 3]; 2],
    /// Tamaño (0,8 a 1,4).
    pub scale: f32,
    pub edge: NotchEdge,
    pub align: NotchAlign,
    /// Desplazamiento horizontal desde la alineación, en puntos.
    pub offset: f32,
    /// Separación con el borde (no con la forma Mac, que va pegada).
    pub gap: f32,
    /// Icono a la derecha y el resto hacia la izquierda.
    pub mirror: bool,
    pub icon: NotchIcon,
    pub icon_path: String,
    /// Hueco del centro y hueco del lado de la isla recogida.
    pub main: NotchInfo,
    pub side: NotchInfo,
    /// En llamada: barras de quién habla y tiempo de llamada.
    pub auto_call: bool,
    /// Con música sonando: la canción en el centro y la portada en el icono.
    pub auto_music: bool,
    pub open: NotchOpen,
}

impl Default for NotchCfg {
    fn default() -> Self {
        Self {
            enabled: false,
            toasts: true,
            hover: true,
            shape: NotchShape::Pill,
            fill: NotchFill::Black,
            fill_colors: [[0x24, 0x14, 0x4A], [0x0A, 0x2C, 0x4C]],
            opacity: 1.0,
            border: BorderStyle::Off,
            border_colors: BrandColors::Theme,
            border_custom: [[0xFF, 0x7A, 0xB6], [0x1F, 0xC8, 0xFF]],
            scale: 1.0,
            edge: NotchEdge::Top,
            align: NotchAlign::Center,
            offset: 0.0,
            gap: 3.0,
            mirror: false,
            icon: NotchIcon::Horizon,
            icon_path: String::new(),
            main: NotchInfo::Place,
            side: NotchInfo::Clock,
            auto_call: true,
            auto_music: true,
            open: NotchOpen::default(),
        }
    }
}

impl NotchCfg {
    /// Extremos del degradado del borde (iguales si es un color liso).
    pub fn border_ends(&self, theme: [[u8; 3]; 2]) -> [[u8; 3]; 2] {
        match self.border_colors {
            BrandColors::Theme => theme,
            BrandColors::Custom => self.border_custom,
            BrandColors::Solid => [self.border_custom[0]; 2],
        }
    }

    /// ¿Algún hueco o parte de la isla enseña esto?
    pub fn uses(&self, info: NotchInfo) -> bool {
        self.main == info || self.side == info
    }
}
