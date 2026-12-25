//! Isla: una pieza negra (o del color que elijas) arriba o abajo de Discord, como el notch de
//! un Mac. Recogida enseña lo que elijas (servidor, hora, música, CPU...) con el icono de
//! Horizon o uno propio; crece con cada aviso y, al pasar el ratón, se abre con el canal, la
//! llamada, la música (con botones) y lo demás. Solo recibe clics mientras está abierta con
//! botones; el resto del tiempo, lo de debajo en Discord se sigue usando.

use crate::config::{BorderStyle, NotchAlign, NotchCfg, NotchEdge, NotchFill, NotchIcon, NotchInfo, NotchShape};
use crate::state::{SharedRef, SysStats, ToastKind};
use crate::theme::{self, accent, ic, col_muted, col_text};
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontFamily, FontId, Id, Pos2, Rect, Stroke, Vec2};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Negro casi puro: la isla se lee como un hueco de la pantalla, no como otro panel.
const FILL: Color32 = Color32::from_rgb(0x05, 0x06, 0x09);
const COMPACT_H: f32 = 26.0;
const OPEN_W: f32 = 360.0;
/// Lo que hay que dejar el ratón encima antes de que se abra (pasar de largo no la abre).
const HOVER_DELAY: f32 = 0.18;

/// Lo que la isla puede enseñar, todo sacado de datos reales.
pub struct Data<'a> {
    pub voice: Option<&'a crate::voice::VoiceView>,
    /// (texto, tipo, segundos desde que llegó).
    pub toasts: &'a [(String, ToastKind, f32)],
    pub toast_secs: f32,
    /// (queda, total, en pausa).
    pub timer: Option<(Duration, Duration, bool)>,
    pub place: Option<(String, String)>,
    pub unread: u32,
    pub stats: SysStats,
    pub media: Option<crate::media::Media>,
}

impl<'a> Data<'a> {
    pub fn new(
        shared: &SharedRef,
        voice: Option<&'a crate::voice::VoiceView>,
        toasts: &'a [(String, ToastKind, f32)],
        toast_secs: f32,
        timer: Option<(Duration, Duration, bool)>,
    ) -> Self {
        let rt = shared.rt();
        Self { voice, toasts, toast_secs, timer, place: rt.place.clone(), unread: rt.unread, stats: rt.stats, media: rt.media.clone() }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Compact,
    Toast,
    Open,
}

/// Colores y medidas ya resueltos de la configuración.
struct Look {
    /// Escala de todas las medidas.
    u: f32,
    shape: NotchShape,
    fill: [Color32; 2],
    /// Color del texto y del texto secundario, según lo claro que sea el relleno.
    ink: Color32,
    dim: Color32,
    border: BorderStyle,
    border_ends: [Color32; 2],
    bottom: bool,
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn look(cfg: &NotchCfg, theme_cols: [[u8; 3]; 2]) -> Look {
    let fill = match cfg.fill {
        NotchFill::Black => [FILL; 2],
        NotchFill::Theme => theme_cols.map(|c| theme::lerp(rgb(c), FILL, 0.72)),
        NotchFill::Color => [rgb(cfg.fill_colors[0]); 2],
        NotchFill::Gradient => cfg.fill_colors.map(rgb),
    };
    let opacity = cfg.opacity.clamp(0.35, 1.0);
    let lum = |c: Color32| (0.2126 * c.r() as f32 + 0.7152 * c.g() as f32 + 0.0722 * c.b() as f32) / 255.0;
    // Con poca opacidad se ve el fondo oscuro de Discord: el texto claro sigue leyéndose.
    let light = (lum(fill[0]) + lum(fill[1])) / 2.0 * opacity + 0.12 * (1.0 - opacity) > 0.55;
    let (ink, dim) = if light { (Color32::from_rgb(0x10, 0x14, 0x1C), Color32::from_rgb(0x3A, 0x42, 0x52)) } else { (col_text(), col_muted()) };
    Look {
        u: cfg.scale.clamp(0.8, 1.4),
        shape: cfg.shape,
        fill: fill.map(|c| c.gamma_multiply(opacity)),
        ink,
        dim,
        border: cfg.border,
        border_ends: cfg.border_ends(theme_cols).map(rgb),
        bottom: cfg.edge == NotchEdge::Bottom,
    }
}

fn sb(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

/// Texto de una línea, cortado con «…» si no cabe en `max_w`.
fn line(ctx: &egui::Context, text: &str, font: FontId, color: Color32, max_w: f32) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = egui::text::TextWrapping { max_width: max_w.max(10.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    ctx.fonts(|f| f.layout_job(job))
}

fn fmt_dur(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

fn fmt_secs(s: f64) -> String {
    fmt_dur(Duration::from_secs(s.max(0.0) as u64))
}

fn toast_look(kind: ToastKind) -> (&'static str, Color32) {
    match kind {
        ToastKind::Info => (ic::INFO, accent()),
        ToastKind::Success => (ic::CHECK, theme::col_ok()),
        ToastKind::Alert => (ic::BELL, theme::col_warn()),
        ToastKind::Keyword => (ic::TAG, accent()),
        ToastKind::Mention => (ic::MESSAGE, accent()),
        ToastKind::Focus => (ic::TIMER, accent()),
        ToastKind::Deleted => (ic::DELETE, theme::col_err()),
        ToastKind::Edited => (ic::EDIT, theme::col_warn()),
        ToastKind::Social => (ic::PEOPLE, accent()),
    }
}

/// Un hueco de la isla recogida: icono opcional y texto.
struct Piece {
    glyph: Option<&'static str>,
    text: String,
    mono: bool,
}

fn piece(info: NotchInfo, d: &Data, wide: bool) -> Option<Piece> {
    let p = |glyph, text: String| Some(Piece { glyph, text, mono: false });
    match info {
        NotchInfo::Off => None,
        NotchInfo::Place => d.place.as_ref().map(|(ch, sv)| if sv.is_empty() { ch.clone() } else { sv.clone() }).and_then(|t| p(None, t)),
        NotchInfo::Clock => p(None, chrono::Local::now().format("%H:%M").to_string()),
        NotchInfo::Date => p(None, crate::overlay::date_text(chrono::Local::now())),
        NotchInfo::Music => d.media.as_ref().and_then(|m| {
            let t = if wide && !m.artist.is_empty() { format!("{} · {}", m.title, m.artist) } else { m.title.clone() };
            p(Some(if m.playing { ic::MUSIC } else { ic::PAUSE }), t)
        }),
        NotchInfo::System => {
            let ram = if d.stats.ram_total > 0 { d.stats.ram_used as f32 / d.stats.ram_total as f32 * 100.0 } else { 0.0 };
            Some(Piece { glyph: None, text: format!("CPU {:.0}% · RAM {:.0}%", d.stats.cpu, ram), mono: false })
        }
        NotchInfo::Timer => d.timer.map(|(left, _, paused)| Piece { glyph: Some(if paused { ic::PAUSE } else { ic::CLOCK }), text: fmt_dur(left), mono: true }),
        NotchInfo::Unread => (d.unread > 0).then(|| Piece { glyph: Some(ic::BELL), text: d.unread.to_string(), mono: false }),
    }
}

/// Qué va en el sitio del icono.
#[derive(Clone)]
enum IconKind {
    None,
    Logo(egui::TextureId),
    Diamond,
    Image(egui::TextureId, Rect),
    /// Portada de la canción que suena.
    Art(egui::TextureId),
    /// Barras de quién habla en tu llamada.
    Bars,
}

fn paint_icon(p: &egui::Painter, kind: &IconKind, c: Pos2, side: f32, speaking: usize, t: f32, alpha: f32) {
    let r = Rect::from_center_size(c, vec2(side, side));
    let white = Color32::WHITE.gamma_multiply(alpha);
    match kind {
        IconKind::None => {}
        IconKind::Logo(tex) => {
            p.image(*tex, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), white);
        }
        IconKind::Diamond => theme::diamond(p, c, side * 0.3, alpha),
        IconKind::Image(tex, uv) => {
            p.add(egui::epaint::RectShape::filled(r, side * 0.28, white).with_texture(*tex, *uv));
        }
        IconKind::Art(tex) => {
            p.add(egui::epaint::RectShape::filled(r, side * 0.22, white).with_texture(*tex, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))));
        }
        IconKind::Bars => {
            let col = if speaking > 0 { accent() } else { col_muted().gamma_multiply(0.7) };
            let k = side / 18.0;
            for i in 0..4 {
                let h = if speaking == 0 {
                    3.0
                } else if theme::motion() {
                    let w = (t * (7.0 + i as f32 * 1.7) + i as f32 * 1.3).sin() * 0.5 + 0.5;
                    4.0 + w * 9.0
                } else {
                    [7.0, 12.0, 9.0, 5.0][i]
                } * k;
                let x = c.x - 7.5 * k + i as f32 * 5.0 * k;
                p.rect_filled(Rect::from_center_size(pos2(x, c.y), vec2(3.0 * k, h)), 1.5 * k, col.gamma_multiply(alpha));
            }
        }
    }
}

/// Relleno de un contorno convexo cerrado con un color por posición, con el borde suavizado.
fn fill_convex(p: &egui::Painter, path: &[Pos2], color_at: &dyn Fn(Pos2) -> Color32, feather: f32) {
    let pts: Vec<Pos2> = if path.len() > 1 && path.first() == path.last() { path[..path.len() - 1].to_vec() } else { path.to_vec() };
    let n = pts.len();
    if n < 3 {
        return;
    }
    let c = pts.iter().fold(Vec2::ZERO, |a, q| a + q.to_vec2()) / n as f32;
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(c.to_pos2(), color_at(c.to_pos2()));
    for i in 0..n {
        let (prev, next) = (pts[(i + n - 1) % n], pts[(i + 1) % n]);
        let t = (next - prev).normalized();
        let out = vec2(t.y, -t.x);
        mesh.colored_vertex(pts[i], color_at(pts[i]));
        mesh.colored_vertex(pts[i] + out * feather, Color32::TRANSPARENT);
    }
    for i in 0..n as u32 {
        let j = (i + 1) % n as u32;
        let (a, ao, b, bo) = (1 + 2 * i, 2 + 2 * i, 1 + 2 * j, 2 + 2 * j);
        mesh.add_triangle(0, a, b);
        mesh.add_triangle(a, ao, b);
        mesh.add_triangle(ao, bo, b);
    }
    p.add(mesh);
}

/// Curvas con las que la forma Mac se une al borde (por fuera de cada lado del cuerpo).
fn paint_ears(p: &egui::Painter, r: Rect, ear: f32, bottom: bool, color_at: &dyn Fn(Pos2) -> Color32) {
    let edge_y = if bottom { r.bottom() } else { r.top() };
    let dy = if bottom { -1.0 } else { 1.0 };
    for side in [-1.0f32, 1.0] {
        let edge_x = if side < 0.0 { r.left() } else { r.right() };
        let c = pos2(edge_x + side * ear, edge_y + dy * ear);
        let arc: Vec<Pos2> = (0..=10)
            .map(|i| {
                let a = std::f32::consts::FRAC_PI_2 * i as f32 / 10.0;
                pos2(c.x - side * ear * a.cos(), c.y - dy * ear * a.sin())
            })
            .collect();
        let mut mesh = egui::Mesh::default();
        let corner = pos2(edge_x, edge_y);
        mesh.colored_vertex(corner, color_at(corner));
        for q in &arc {
            mesh.colored_vertex(*q, color_at(*q));
        }
        for i in 1..arc.len() as u32 {
            mesh.add_triangle(0, i, i + 1);
        }
        p.add(mesh);
    }
}

/// Lo que dibuja `render` y necesita quien la llama.
pub struct Drawn {
    /// Zona de la isla (incluida la burbuja aparte).
    pub rect: Rect,
    /// Se está moviendo algo (cambio de tamaño o borde animado).
    pub animating: bool,
    /// Tiene botones (música): debe recibir clics.
    pub buttons: bool,
}

pub struct Notch {
    size: Option<Vec2>,
    last: Instant,
    hover_since: Option<Instant>,
    logo: Option<egui::TextureHandle>,
    art: Option<(u64, egui::TextureHandle)>,
    imgs: crate::avatars::Avatars,
    buttons: bool,
}

/// La isla está activada (o, solo en depuración, se está probando con HZ_NOTCH_DEMO).
pub fn wanted(cfg: &NotchCfg) -> bool {
    cfg.enabled || (cfg!(debug_assertions) && std::env::var_os("HZ_NOTCH_DEMO").is_some())
}

impl Notch {
    pub fn new(rt: tokio::runtime::Handle) -> Self {
        Self { size: None, last: Instant::now(), hover_since: None, logo: None, art: None, imgs: crate::avatars::Avatars::new(rt), buttons: false }
    }

    /// Pinta la isla sobre Discord. `origin` es la esquina de Discord en píxeles de pantalla.
    /// Devuelve la zona que debe recibir clics (píxeles de pantalla), si tiene botones.
    pub fn draw(&mut self, ctx: &egui::Context, shared: &SharedRef, origin: [i32; 2], ppp: f32, show: bool, d: &Data) -> Option<[i32; 4]> {
        if !show {
            self.size = None;
            self.hover_since = None;
            self.buttons = false;
            let mut rt = shared.rt();
            if rt.notch_rect.is_some() {
                rt.notch_rect = None;
            }
            return None;
        }
        let (cfg, theme_cols) = {
            let c = shared.cfg();
            (c.overlay.notch.clone(), c.overlay.look.palette())
        };
        let demo = cfg!(debug_assertions).then(|| std::env::var("HZ_NOTCH_DEMO").ok()).flatten();
        let (cursor, zone) = {
            let rt = shared.rt();
            (rt.cursor, rt.notch_rect)
        };
        let now = Instant::now();

        let hovering = demo.as_deref() == Some("open") || cfg.hover && zone.is_some_and(|r| cursor[0] >= r[0] && cursor[1] >= r[1] && cursor[0] < r[0] + r[2] && cursor[1] < r[1] + r[3]);
        if hovering {
            self.hover_since.get_or_insert(now);
        } else {
            self.hover_since = None;
        }
        if demo.as_deref() == Some("toast") && d.toasts.is_empty() {
            shared.toast(ToastKind::Deleted, "Vista previa de la isla: así se ve un aviso");
        }
        let held = self.hover_since.map_or(0.0, |s| s.elapsed().as_secs_f32());
        if hovering && held < HOVER_DELAY {
            ctx.request_repaint_after(Duration::from_secs_f32(HOVER_DELAY - held + 0.01));
        }
        let toast_live = cfg.toasts && d.toasts.iter().any(|t| t.2 < d.toast_secs - 0.5);
        let mode = if hovering && held >= HOVER_DELAY {
            Mode::Open
        } else if toast_live {
            Mode::Toast
        } else {
            Mode::Compact
        };

        let area = ctx.screen_rect();
        let lk = look(&cfg, theme_cols);
        let interact = self.buttons && mode == Mode::Open;
        let layer = egui::Area::new(Id::new("notch")).fixed_pos(pos2(0.0, 0.0)).interactable(interact).order(egui::Order::Foreground);
        let drawn = layer
            .show(ctx, |ui| {
                let p = ui.painter().clone();
                self.render(ctx, &p, Some(ui), area, &cfg, &lk, d, mode, true)
            })
            .inner;
        self.buttons = drawn.buttons;

        // Zona para abrirla con el ratón: la forma, hasta el borde y algo más holgada.
        let u = lk.u;
        let r = drawn.rect;
        let hit = if lk.bottom {
            Rect::from_min_max(pos2(r.left() - 8.0 * u, r.top() - 8.0 * u), pos2(r.right() + 8.0 * u, area.bottom()))
        } else {
            Rect::from_min_max(pos2(r.left() - 8.0 * u, area.top()), pos2(r.right() + 8.0 * u, r.bottom() + 8.0 * u))
        };
        let to_phys = |x: Rect| [origin[0] + (x.left() * ppp) as i32, origin[1] + (x.top() * ppp) as i32, (x.width() * ppp) as i32, (x.height() * ppp) as i32];
        {
            let phys = to_phys(hit);
            let mut rt = shared.rt();
            if rt.notch_rect != Some(phys) {
                rt.notch_rect = Some(phys);
            }
        }
        if drawn.animating {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        // Repintado mínimo: llamada, temporizador y música cada poco; hora, al cambiar el minuto.
        let speaking = d.voice.is_some_and(|v| v.members.iter().any(|m| m.speaking));
        if mode == Mode::Toast || (speaking && theme::motion()) {
            ctx.request_repaint_after(Duration::from_millis(33));
        } else if d.voice.is_some_and(|v| v.since.is_some()) || d.timer.is_some_and(|t| !t.2) || d.media.as_ref().is_some_and(|m| m.playing) || mode == Mode::Open {
            ctx.request_repaint_after(Duration::from_millis(250));
        } else {
            use chrono::Timelike;
            let n = chrono::Local::now();
            ctx.request_repaint_after(Duration::from_millis(((60 - n.second() as u64) * 1000).max(200)));
        }
        (drawn.buttons && mode == Mode::Open).then(|| to_phys(r))
    }

    /// Vista previa en el panel: la isla en `mode`, dentro de `area`, sin animar el tamaño.
    pub fn preview(&mut self, ui: &mut egui::Ui, area: Rect, cfg: &NotchCfg, theme_cols: [[u8; 3]; 2], d: &Data, mode: Mode) {
        let lk = look(cfg, theme_cols);
        let ctx = ui.ctx().clone();
        let p = ui.painter().with_clip_rect(area);
        self.size = None;
        let drawn = self.render(&ctx, &p, Some(ui), area, cfg, &lk, d, mode, false);
        if drawn.animating || d.media.as_ref().is_some_and(|m| m.playing) {
            ctx.request_repaint_after(Duration::from_millis(33));
        } else {
            ctx.request_repaint_after(Duration::from_millis(1000));
        }
    }

    fn logo_id(&mut self, ctx: &egui::Context) -> egui::TextureId {
        self.logo
            .get_or_insert_with(|| {
                let img = egui::ColorImage::from_rgba_unmultiplied([128, 128], theme::ICON_128);
                ctx.load_texture("notch-logo", img, egui::TextureOptions::LINEAR)
            })
            .id()
    }

    /// Portada de la canción como textura (se vuelve a subir solo cuando cambia).
    fn art_id(&mut self, ctx: &egui::Context, d: &Data) -> Option<egui::TextureId> {
        let m = d.media.as_ref()?;
        let art = m.art.as_ref()?;
        if self.art.as_ref().is_none_or(|a| a.0 != m.art_id) {
            let img = egui::ColorImage::from_rgba_unmultiplied([crate::media::ART, crate::media::ART], art);
            self.art = Some((m.art_id, ctx.load_texture(format!("notch-art-{}", m.art_id), img, egui::TextureOptions::LINEAR)));
        }
        self.art.as_ref().map(|a| a.1.id())
    }

    /// El icono elegido (sin lo que lo sustituye en llamada o con música).
    fn chosen_icon(&mut self, ctx: &egui::Context, cfg: &NotchCfg) -> IconKind {
        match cfg.icon {
            NotchIcon::Horizon => IconKind::Logo(self.logo_id(ctx)),
            NotchIcon::Diamond => IconKind::Diamond,
            NotchIcon::Off => IconKind::None,
            NotchIcon::Custom => {
                let path = cfg.icon_path.trim();
                match (!path.is_empty()).then(|| self.imgs.frame(ctx, &format!("file:{path}"))).flatten() {
                    Some(f) => {
                        if let Some(ms) = f.next_ms {
                            ctx.request_repaint_after(Duration::from_millis(ms.clamp(10, 1000)));
                        }
                        IconKind::Image(f.tex, f.uv)
                    }
                    None => IconKind::Logo(self.logo_id(ctx)),
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render(&mut self, ctx: &egui::Context, p: &egui::Painter, mut ui: Option<&mut egui::Ui>, area: Rect, cfg: &NotchCfg, lk: &Look, d: &Data, mode: Mode, animate: bool) -> Drawn {
        let u = lk.u;
        let t = ctx.input(|i| i.time) as f32;
        let now = Instant::now();
        let dt = now.duration_since(self.last).as_secs_f32().min(0.05);
        self.last = now;
        let max_w = (area.width() - 24.0 * u).max(160.0);
        let in_call = d.voice.is_some_and(|v| !v.members.is_empty());
        let speaking = d.voice.map_or(0, |v| v.members.iter().filter(|m| m.speaking).count());
        let music_auto = cfg.auto_music && !in_call && d.media.as_ref().is_some_and(|m| m.playing);
        let icon = if in_call && cfg.auto_call {
            IconKind::Bars
        } else if let Some(tex) = music_auto.then(|| self.art_id(ctx, d)).flatten() {
            IconKind::Art(tex)
        } else {
            self.chosen_icon(ctx, cfg)
        };
        let has_icon = !matches!(icon, IconKind::None);

        // ---- Recogida: icono, hueco del centro y hueco del lado.
        let main = if music_auto { piece(NotchInfo::Music, d, true) } else { piece(cfg.main, d, true) };
        let side = if in_call && cfg.auto_call {
            d.voice.and_then(|v| v.since).map(|s| Piece { glyph: None, text: fmt_dur(s.elapsed()), mono: true })
        } else {
            piece(cfg.side, d, false)
        };
        let badge = (d.unread > 0 && !cfg.uses(NotchInfo::Unread)).then(|| line(ctx, &d.unread.min(99).to_string(), sb(11.0 * u), Color32::WHITE, 40.0 * u));
        let text_g = |pc: &Piece, size: f32, color: Color32, w: f32| {
            let font = if pc.mono { FontId::monospace(size * u) } else { FontId::proportional(size * u) };
            (pc.glyph.map(|g| line(ctx, g, theme::icon_font(size * 0.9 * u), color, 30.0 * u)), line(ctx, &pc.text, font, color, w))
        };
        let main_g = main.as_ref().map(|pc| text_g(pc, 13.0, lk.ink, 260.0 * u));
        let side_g = side.as_ref().map(|pc| text_g(pc, 13.0, lk.dim, 150.0 * u));
        let piece_w = |g: &(Option<Arc<egui::Galley>>, Arc<egui::Galley>)| g.0.as_ref().map_or(0.0, |x| x.size().x + 5.0 * u) + g.1.size().x;
        let h = COMPACT_H * u;
        let icon_side = 18.0 * u;
        let split = lk.shape == NotchShape::Split && has_icon;
        // Anchos de lo que va dentro: icono, centro, lado, globo.
        let mut items: Vec<f32> = Vec::new();
        if has_icon && !split {
            items.push(icon_side);
        }
        if let Some(g) = &main_g {
            items.push(piece_w(g));
        }
        if let Some(g) = &side_g {
            items.push(piece_w(g));
        }
        if let Some(b) = &badge {
            items.push((b.size().x + 10.0 * u).max(16.0 * u));
        }
        let gaps = items.len().saturating_sub(1) as f32 * 12.0 * u;
        let pad = if items.len() == 1 && has_icon && !split { (h - icon_side) / 2.0 } else { 12.0 * u };
        let body_w = if items.is_empty() { 0.0 } else { (items.iter().sum::<f32>() + gaps + 2.0 * pad).max(h) };
        let compact_w = if split { h + if body_w > 0.0 { 5.0 * u + body_w } else { 0.0 } } else { body_w.max(h) };

        let live: Vec<&(String, ToastKind, f32)> = d.toasts.iter().filter(|x| x.2 < d.toast_secs - 0.5).collect();
        let toast = live.iter().min_by(|a, b| a.2.total_cmp(&b.2)).copied();
        let toast_g = toast.map(|x| line(ctx, &x.0, FontId::proportional(13.5 * u), lk.ink, (max_w - 90.0 * u).min(460.0 * u)));
        let more = live.len().saturating_sub(1);

        let open_w = (OPEN_W * u).min(max_w);
        let target = match mode {
            Mode::Compact => vec2(compact_w, h),
            Mode::Toast => vec2(
                (toast_g.as_ref().map_or(0.0, |g| g.size().x) + 56.0 * u + if more > 0 { 34.0 * u } else { 0.0 } + 18.0 * u).clamp(220.0 * u, max_w),
                44.0 * u,
            ),
            Mode::Open => {
                // Se mide pintando con un pintor que no deja nada a la vista.
                let probe = Rect::from_min_size(pos2(0.0, 0.0), vec2(open_w, 10.0));
                let hidden = p.with_clip_rect(Rect::NOTHING);
                vec2(open_w, self.open_body(ctx, &hidden, None, probe, 0.0, lk, cfg, d, toast, t))
            }
        };

        // Muelle hacia el tamaño nuevo (sin animaciones de Windows, salto directo).
        let mut size = self.size.unwrap_or(target);
        if animate && theme::motion() {
            let k = 1.0 - (-dt * 16.0).exp();
            size += (target - size) * k;
            if (target - size).length() < 0.4 {
                size = target;
            }
        } else {
            size = target;
        }
        self.size = Some(size);
        let settling = size != target;
        let alpha = (1.0 - (target - size).length() / (36.0 * u)).clamp(0.0, 1.0);

        // ---- Sitio.
        let gap = if lk.shape == NotchShape::Mac { 0.0 } else { cfg.gap.clamp(0.0, 60.0) * u };
        let margin = 12.0 * u;
        let x = match cfg.align {
            NotchAlign::Left => area.left() + margin + cfg.offset,
            NotchAlign::Center => area.center().x - size.x / 2.0 + cfg.offset,
            NotchAlign::Right => area.right() - margin - size.x + cfg.offset,
        }
        .clamp(area.left(), (area.right() - size.x).max(area.left()));
        let y = if lk.bottom { area.bottom() - gap - size.y } else { area.top() + gap };
        let whole = Rect::from_min_size(pos2(x, y), size);
        let lift = ((size.y - h) / (18.0 * u)).clamp(0.0, 1.0);

        // ---- Forma.
        let split_now = split && mode == Mode::Compact && !settling;
        let (bubble, body) = if split_now {
            let b = if cfg.mirror { Rect::from_min_size(pos2(whole.right() - h, whole.top()), vec2(h, h)) } else { Rect::from_min_size(whole.min, vec2(h, h)) };
            let rest = (body_w > 0.0).then(|| {
                if cfg.mirror {
                    Rect::from_min_max(whole.min, pos2(b.left() - 5.0 * u, whole.bottom()))
                } else {
                    Rect::from_min_max(pos2(b.right() + 5.0 * u, whole.top()), whole.max)
                }
            });
            (Some(b), rest)
        } else {
            (None, Some(whole))
        };
        let fill = lk.fill;
        let color_at = move |q: Pos2| theme::lerp(fill[0], fill[1], ((q.x - whole.left()) / whole.width().max(1.0)).clamp(0.0, 1.0));
        let feather = 1.0 / ctx.pixels_per_point();
        let mut animating = settling;
        let mut pieces: Vec<(Rect, [f32; 4])> = Vec::new();
        for r in body.iter().chain(bubble.iter()) {
            let radii = match lk.shape {
                NotchShape::Mac => {
                    let rad = (r.height() * 0.45).min(18.0 * u);
                    if lk.bottom {
                        [rad, rad, 0.0, 0.0]
                    } else {
                        [0.0, 0.0, rad, rad]
                    }
                }
                NotchShape::Card => [8.0 * u; 4],
                NotchShape::Pill | NotchShape::Split => [(r.height() / 2.0).min(22.0 * u); 4],
            };
            pieces.push((*r, radii));
        }
        if mode != Mode::Compact && lift > 0.01 {
            // Por encima del contenido de Discord: sombra solo mientras está crecida.
            let s = egui::epaint::Shadow { offset: [0, if lk.bottom { -6 } else { 6 }], blur: 22, spread: 0, color: Color32::from_black_alpha((130.0 * lift) as u8) };
            let rad = pieces.first().map_or(0.0, |x| x.1[2].max(x.1[0]));
            p.add(s.as_shape(whole, rad as u8));
        }
        for (r, radii) in &pieces {
            fill_convex(p, &crate::marks::rounded_path(*r, *radii), &color_at, feather);
            if lk.shape == NotchShape::Mac {
                paint_ears(p, *r, 7.0 * u, lk.bottom, &color_at);
            }
            if lk.border != BorderStyle::Off {
                // Con la forma Mac, el lado pegado al borde se saca de la vista.
                let br = if lk.shape == NotchShape::Mac {
                    if lk.bottom {
                        Rect::from_min_max(r.min, pos2(r.right(), r.bottom() + 6.0 * u))
                    } else {
                        Rect::from_min_max(pos2(r.left(), r.top() - 6.0 * u), r.max)
                    }
                } else {
                    *r
                };
                animating |= crate::marks::paint_border(p, &crate::marks::rounded_path(br, *radii), lk.border, lk.border_ends, 1.5 * u, true, 4.0, t as f64, feather);
            }
        }
        let p = p.with_clip_rect(p.clip_rect().intersect(whole.expand(2.0)));
        let mut buttons = false;

        match mode {
            Mode::Compact => {
                let cy = whole.center().y;
                if let Some(b) = bubble {
                    paint_icon(&p, &icon, b.center(), icon_side, speaking, t, alpha);
                }
                if matches!(icon, IconKind::Bars) && speaking > 0 && theme::motion() {
                    animating = true;
                }
                let Some(body) = body else {
                    return Drawn { rect: whole, animating, buttons };
                };
                enum It<'g> {
                    Icon,
                    Text(&'g (Option<Arc<egui::Galley>>, Arc<egui::Galley>), Color32),
                    Badge(&'g Arc<egui::Galley>),
                }
                let mut seq: Vec<It> = Vec::new();
                if has_icon && !split {
                    seq.push(It::Icon);
                }
                if let Some(g) = &main_g {
                    seq.push(It::Text(g, lk.ink));
                }
                if let Some(g) = &side_g {
                    seq.push(It::Text(g, lk.dim));
                }
                if let Some(b) = &badge {
                    seq.push(It::Badge(b));
                }
                if cfg.mirror {
                    seq.reverse();
                }
                let mut xx = body.left() + pad;
                for it in seq {
                    match it {
                        It::Icon => {
                            paint_icon(&p, &icon, pos2(xx + icon_side / 2.0, cy), icon_side, speaking, t, alpha);
                            xx += icon_side;
                        }
                        It::Text(g, color) => {
                            if let Some(gl) = &g.0 {
                                p.galley(pos2(xx, cy - gl.size().y / 2.0), gl.clone(), color.gamma_multiply(alpha));
                                xx += gl.size().x + 5.0 * u;
                            }
                            p.galley(pos2(xx, cy - g.1.size().y / 2.0), g.1.clone(), color.gamma_multiply(alpha));
                            xx += g.1.size().x;
                        }
                        It::Badge(b) => {
                            // Avisos sin leer que Discord pone en su título.
                            let w = (b.size().x + 10.0 * u).max(16.0 * u);
                            let br = Rect::from_min_size(pos2(xx, cy - 8.0 * u), vec2(w, 16.0 * u));
                            p.rect_filled(br, 8.0 * u, theme::col_err().gamma_multiply(alpha));
                            p.galley(br.center() - b.size() / 2.0, b.clone(), Color32::WHITE.gamma_multiply(alpha));
                            xx += w;
                        }
                    }
                    xx += 12.0 * u;
                }
            }
            Mode::Toast => {
                if let (Some(tst), Some(g)) = (toast, &toast_g) {
                    let (glyph, color) = toast_look(tst.1);
                    let cy = whole.center().y;
                    let ic_c = pos2(whole.left() + 29.0 * u, cy);
                    p.circle_filled(ic_c, 15.0 * u, color.gamma_multiply(0.18 * alpha));
                    p.text(ic_c, Align2::CENTER_CENTER, glyph, theme::icon_font(14.0 * u), color.gamma_multiply(alpha));
                    p.galley(pos2(ic_c.x + 27.0 * u, cy - g.size().y / 2.0), g.clone(), lk.ink.gamma_multiply(alpha));
                    if more > 0 {
                        p.text(pos2(whole.right() - 16.0 * u, cy), Align2::RIGHT_CENTER, format!("+{more}"), sb(12.0 * u), lk.dim.gamma_multiply(alpha));
                    }
                    // Lo que le queda al aviso, como una línea que se consume.
                    let left = (1.0 - tst.2 / (d.toast_secs - 0.5)).clamp(0.0, 1.0);
                    let lw = (whole.width() - 44.0 * u) * left;
                    let ly = if lk.bottom { whole.top() + 2.0 } else { whole.bottom() - 2.0 };
                    p.line_segment([pos2(whole.center().x - lw / 2.0, ly), pos2(whole.center().x + lw / 2.0, ly)], Stroke::new(2.0 * u, color.gamma_multiply(0.55 * alpha)));
                }
            }
            Mode::Open => {
                self.open_body(ctx, &p, ui.as_deref_mut(), whole, alpha, lk, cfg, d, toast, t);
                buttons = cfg.open.music && d.media.is_some();
            }
        }
        Drawn { rect: whole, animating, buttons }
    }

    /// Isla abierta: las partes elegidas, una debajo de otra. Devuelve el alto que ocupan.
    /// Se llama también con un pintor que no pinta nada para medir el alto.
    #[allow(clippy::too_many_arguments)]
    fn open_body(
        &mut self,
        ctx: &egui::Context,
        p: &egui::Painter,
        mut ui: Option<&mut egui::Ui>,
        r: Rect,
        alpha: f32,
        lk: &Look,
        cfg: &NotchCfg,
        d: &Data,
        toast: Option<&(String, ToastKind, f32)>,
        t: f32,
    ) -> f32 {
        let u = lk.u;
        let a = |c: Color32| c.gamma_multiply(alpha);
        let (ink, dim) = (lk.ink, lk.dim);
        let sep = if ink == col_text() { Color32::from_white_alpha(16) } else { Color32::from_black_alpha(34) };
        let left = r.left() + 18.0 * u;
        let right = r.right() - 18.0 * u;
        let w = right - left;
        let top = r.top() + 12.0 * u;
        let mut y = top;
        let o = &cfg.open;
        let in_call = d.voice.is_some_and(|v| !v.members.is_empty());
        let mut first = true;
        // Entre una parte y la siguiente, una línea fina.
        let mut start = |y: &mut f32| {
            if !first {
                *y += 10.0 * u;
                p.line_segment([pos2(left, *y - 5.0 * u), pos2(right, *y - 5.0 * u)], Stroke::new(1.0, a(sep)));
            }
            first = false;
        };
        let any = o.place && d.place.is_some()
            || o.unread && d.unread > 0
            || o.call && in_call
            || o.music && d.media.is_some()
            || o.system
            || o.timer && d.timer.is_some()
            || toast.is_some();

        // Hora grande, fecha y el icono elegido.
        if o.clock || !any {
            start(&mut y);
            let now = chrono::Local::now();
            let clock = line(ctx, &now.format("%H:%M").to_string(), sb(26.0 * u), ink, 120.0 * u);
            p.galley(pos2(left, y + 20.0 * u - clock.size().y / 2.0), clock.clone(), a(ink));
            let date = line(ctx, &crate::overlay::date_text(now), FontId::proportional(12.5 * u), dim, w - clock.size().x - 50.0 * u);
            p.galley(pos2(left + clock.size().x + 12.0 * u, y + 24.0 * u - date.size().y / 2.0), date, a(dim));
            let icon = self.chosen_icon(ctx, cfg);
            paint_icon(p, &icon, pos2(right - 10.0 * u, y + 20.0 * u), 20.0 * u, 0, t, alpha);
            y += 40.0 * u;
        }

        if let Some((channel, server)) = d.place.as_ref().filter(|_| o.place) {
            start(&mut y);
            let ch = line(ctx, channel, sb(13.5 * u), ink, w * 0.6);
            p.galley(pos2(left, y + 13.0 * u - ch.size().y / 2.0), ch.clone(), a(ink));
            if !server.is_empty() {
                let sv = line(ctx, server, FontId::proportional(12.5 * u), dim, w - ch.size().x - 10.0 * u);
                p.galley(pos2(left + ch.size().x + 8.0 * u, y + 13.0 * u - sv.size().y / 2.0), sv, a(dim));
            }
            y += 26.0 * u;
        }

        if o.unread && d.unread > 0 {
            start(&mut y);
            p.text(pos2(left, y + 11.0 * u), Align2::LEFT_CENTER, ic::BELL, theme::icon_font(12.0 * u), a(theme::col_err()));
            let g = line(ctx, &tr!("{} avisos sin leer en Discord", d.unread), FontId::proportional(12.5 * u), ink, w - 22.0 * u);
            p.galley(pos2(left + 20.0 * u, y + 11.0 * u - g.size().y / 2.0), g, a(ink));
            y += 22.0 * u;
        }

        if let Some(v) = d.voice.filter(|_| in_call && o.call) {
            start(&mut y);
            p.text(pos2(left, y + 12.0 * u), Align2::LEFT_CENTER, ic::VOLUME, theme::icon_font(12.0 * u), a(dim));
            let timer = v.since.map(|s| fmt_dur(s.elapsed())).unwrap_or_default();
            let tg = line(ctx, &timer, FontId::monospace(12.0 * u), ink, 90.0 * u);
            p.galley(pos2(right - tg.size().x, y + 12.0 * u - tg.size().y / 2.0), tg.clone(), a(ink));
            let title = if v.guild.is_empty() { v.channel.clone() } else { format!("{} · {}", v.channel, v.guild) };
            let cg = line(ctx, &title, FontId::proportional(12.5 * u), dim, w - 30.0 * u - tg.size().x);
            p.galley(pos2(left + 20.0 * u, y + 12.0 * u - cg.size().y / 2.0), cg, a(dim));
            y += 24.0 * u;
            // Quién está: su foto de perfil (la inicial con el color de su rol mientras carga);
            // anillo del acento si habla.
            let mut members: Vec<&crate::voice::VoiceMember> = v.members.iter().collect();
            members.sort_by_key(|m| (!m.speaking, m.name.to_lowercase()));
            let step = 34.0 * u;
            let fit = ((w + 6.0 * u) / step).floor().max(1.0) as usize;
            let extra = members.len().saturating_sub(fit);
            let shown = if extra > 0 { fit - 1 } else { fit };
            for (i, m) in members.iter().take(shown).enumerate() {
                let c = pos2(left + 14.0 * u + i as f32 * step, y + 17.0 * u);
                let role = m.color.map(|c| Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8));
                let base = role.unwrap_or(Color32::from_rgb(0x5A, 0x5C, 0x70));
                match self.imgs.frame(ctx, &m.avatar) {
                    Some(f) => {
                        let ar = Rect::from_center_size(c, vec2(26.0 * u, 26.0 * u));
                        p.add(egui::epaint::RectShape::filled(ar, 13.0 * u, a(Color32::WHITE)).with_texture(f.tex, f.uv));
                    }
                    None => {
                        p.circle_filled(c, 13.0 * u, a(base.gamma_multiply(0.38)));
                        let initial: String = m.name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_default();
                        p.text(c, Align2::CENTER_CENTER, initial, sb(12.5 * u), a(Color32::WHITE));
                    }
                }
                if m.speaking {
                    let pulse = if theme::motion() { (t * 6.0).sin() * 0.5 + 0.5 } else { 1.0 };
                    p.circle_stroke(c, 15.0 * u, Stroke::new(2.0 * u, a(accent())));
                    p.circle_stroke(c, 17.5 * u, Stroke::new(1.0 * u, a(accent().gamma_multiply(0.2 + 0.3 * pulse))));
                } else if m.deaf || m.muted {
                    let b = c + vec2(9.0, 9.0) * u;
                    p.circle_filled(b, 6.0 * u, a(lk.fill[0].to_opaque()));
                    p.text(b, Align2::CENTER_CENTER, if m.deaf { ic::DEAF } else { ic::MIC_OFF }, theme::icon_font(8.0 * u), a(theme::col_err()));
                }
            }
            if extra > 0 {
                let c = pos2(left + 14.0 * u + shown as f32 * step, y + 17.0 * u);
                p.circle_filled(c, 13.0 * u, a(sep));
                p.text(c, Align2::CENTER_CENTER, format!("+{}", extra + 1), sb(11.0 * u), a(ink));
            }
            y += 36.0 * u;
            let names: Vec<&str> = members.iter().filter(|m| m.speaking).map(|m| m.name.as_str()).collect();
            let who = if names.is_empty() { tr!("Nadie habla ahora").to_string() } else { tr!("Hablando: {}", names.join(", ")) };
            let g = line(ctx, &who, FontId::proportional(12.0 * u), dim, w);
            p.galley(pos2(left, y + 9.0 * u - g.size().y / 2.0), g, a(dim));
            y += 18.0 * u;
        }

        if let Some(m) = d.media.as_ref().filter(|_| o.music) {
            start(&mut y);
            // Portada (o una nota si la aplicación no da portada), título, artista y aplicación.
            let art = Rect::from_min_size(pos2(left, y), vec2(56.0 * u, 56.0 * u));
            match self.art_id(ctx, d) {
                Some(tex) => {
                    p.add(egui::epaint::RectShape::filled(art, 8.0 * u, a(Color32::WHITE)).with_texture(tex, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))));
                }
                None => {
                    p.rect_filled(art, 8.0 * u, a(sep));
                    p.text(art.center(), Align2::CENTER_CENTER, ic::MUSIC, theme::icon_font(20.0 * u), a(dim));
                }
            }
            let tx = art.right() + 12.0 * u;
            let tw = right - tx;
            let tg = line(ctx, &m.title, sb(14.0 * u), ink, tw);
            p.galley(pos2(tx, y + 4.0 * u), tg, a(ink));
            if !m.artist.is_empty() {
                let ag = line(ctx, &m.artist, FontId::proportional(12.5 * u), dim, tw);
                p.galley(pos2(tx, y + 24.0 * u), ag, a(dim));
            }
            let app = m.app_name();
            if !app.is_empty() {
                let pg = line(ctx, &app, FontId::proportional(11.0 * u), dim, tw);
                p.galley(pos2(tx, y + 41.0 * u), pg, a(dim.gamma_multiply(0.85)));
            }
            y += 64.0 * u;
            if let Some((pos, dur)) = m.position() {
                let tf = FontId::monospace(10.5 * u);
                let pg = line(ctx, &fmt_secs(pos), tf.clone(), dim, 60.0 * u);
                let dg = line(ctx, &fmt_secs(dur), tf, dim, 60.0 * u);
                let bar = Rect::from_min_max(pos2(left + pg.size().x + 8.0 * u, y + 7.0 * u), pos2(right - dg.size().x - 8.0 * u, y + 11.0 * u));
                p.galley(pos2(left, y + 9.0 * u - pg.size().y / 2.0), pg, a(dim));
                p.galley(pos2(right - dg.size().x, y + 9.0 * u - dg.size().y / 2.0), dg, a(dim));
                p.rect_filled(bar, 2.0 * u, a(sep));
                let frac = (pos / dur.max(1.0)) as f32;
                p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * frac.clamp(0.0, 1.0), bar.height())), 2.0 * u, a(accent()));
                y += 18.0 * u;
            }
            // Anterior, pausar o seguir, siguiente: los únicos botones de la isla.
            let cy = y + 16.0 * u;
            let toggle_glyph = if m.playing { ic::PAUSE } else { ic::PLAY };
            for (glyph, cmd, dx) in [(ic::PREV, crate::media::Cmd::Prev, -44.0), (toggle_glyph, crate::media::Cmd::Toggle, 0.0), (ic::NEXT, crate::media::Cmd::Next, 44.0)] {
                let c = pos2(r.center().x + dx * u, cy);
                let br = Rect::from_center_size(c, vec2(32.0 * u, 32.0 * u));
                let (hovered, clicked) = match ui.as_deref_mut() {
                    Some(ui) if alpha > 0.5 => {
                        let resp = ui.interact(br, Id::new(("notch-media", dx as i32)), egui::Sense::click());
                        (resp.hovered(), resp.clicked())
                    }
                    _ => (false, false),
                };
                if clicked {
                    crate::media::command(cmd);
                }
                if matches!(cmd, crate::media::Cmd::Toggle) {
                    p.circle_filled(c, 15.0 * u, a(if hovered { ink } else { ink.gamma_multiply(0.88) }));
                    p.text(c, Align2::CENTER_CENTER, glyph, theme::icon_font(13.0 * u), a(lk.fill[0].to_opaque()));
                } else {
                    if hovered {
                        p.circle_filled(c, 15.0 * u, a(sep));
                    }
                    p.text(c, Align2::CENTER_CENTER, glyph, theme::icon_font(13.0 * u), a(ink));
                }
            }
            y += 34.0 * u;
        }

        if o.system {
            start(&mut y);
            let ram = if d.stats.ram_total > 0 { d.stats.ram_used as f32 / d.stats.ram_total as f32 } else { 0.0 };
            for (label, value, frac) in [
                ("CPU", format!("{:.0}%", d.stats.cpu), d.stats.cpu / 100.0),
                ("RAM", format!("{:.1} / {:.1} GB", d.stats.ram_used as f64 / 1e9, d.stats.ram_total as f64 / 1e9), ram),
            ] {
                let lg = line(ctx, label, sb(12.0 * u), dim, 50.0 * u);
                let vg = line(ctx, &value, FontId::proportional(12.0 * u), ink, 140.0 * u);
                p.galley(pos2(left, y + 8.0 * u - lg.size().y / 2.0), lg, a(dim));
                p.galley(pos2(right - vg.size().x, y + 8.0 * u - vg.size().y / 2.0), vg, a(ink));
                let bar = Rect::from_min_max(pos2(left + 44.0 * u, y + 6.0 * u), pos2(right - 130.0 * u, y + 10.0 * u));
                p.rect_filled(bar, 2.0 * u, a(sep));
                let col = if frac > 0.88 { theme::col_err() } else { accent() };
                p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * frac.clamp(0.0, 1.0), bar.height())), 2.0 * u, a(col));
                y += 22.0 * u;
            }
        }

        if let Some((rem, total, paused)) = d.timer.filter(|_| o.timer) {
            start(&mut y);
            p.text(pos2(left, y + 11.0 * u), Align2::LEFT_CENTER, ic::CLOCK, theme::icon_font(12.0 * u), a(accent()));
            let txt = if paused { format!("{} · {}", fmt_dur(rem), tr!("en pausa")) } else { fmt_dur(rem) };
            let g = line(ctx, &txt, sb(13.0 * u), ink, w - 22.0 * u);
            p.galley(pos2(left + 20.0 * u, y + 11.0 * u - g.size().y / 2.0), g, a(ink));
            y += 22.0 * u;
            let bar = Rect::from_min_size(pos2(left, y + 2.0 * u), vec2(w, 4.0 * u));
            p.rect_filled(bar, 2.0 * u, a(sep));
            let frac = 1.0 - rem.as_secs_f32() / total.as_secs_f32().max(1.0);
            p.rect_filled(Rect::from_min_size(bar.min, vec2(w * frac.clamp(0.0, 1.0), 4.0 * u)), 2.0 * u, a(accent()));
            y += 10.0 * u;
        }

        if let Some(tst) = toast {
            start(&mut y);
            let (glyph, color) = toast_look(tst.1);
            p.text(pos2(left, y + 11.0 * u), Align2::LEFT_CENTER, glyph, theme::icon_font(12.0 * u), a(color));
            let g = line(ctx, &tst.0, FontId::proportional(12.5 * u), ink, w - 22.0 * u);
            p.galley(pos2(left + 20.0 * u, y + 11.0 * u - g.size().y / 2.0), g, a(ink));
            y += 22.0 * u;
        }
        y - top + 24.0 * u
    }
}
