//! Identidad visual de Horizon dsOverlay.
//!
//! Decisiones (una línea cada una):
//! - Paleta: el cian → índigo del logo de Horizon Network; el degradado solo aparece en el
//!   logo y en el rombo de la pestaña activa, nunca detrás de texto.
//! - Acento: cian sólido para la acción principal de cada pantalla y el estado activo.
//! - Fondo azul noche: es una herramienta que vive encima de Discord (oscuro), y el azul
//!   en vez de gris neutro lo ata a la marca.
//! - Tipografía: Segoe UI, la del sistema; es una app nativa de Windows y se lee bien en
//!   tamaños pequeños. Semibold para títulos, sin mayúsculas espaciadas.
//! - Iconos: Segoe Fluent Icons, la fuente de iconos de Windows, por coherencia con el SO.
//! - Motivo: el rombo del logo marca la pestaña activa, los pasos del asistente y las
//!   marcas que se pintan sobre Discord.
//! - Movimiento: transiciones cortas (≤ 0,3 s) para orientar al cambiar de pestaña; se
//!   apagan si Windows tiene desactivadas las animaciones.

use crate::state::ServiceStatus;
use eframe::egui::{self, pos2, vec2, Color32, CornerRadius, FontData, FontFamily, FontId, Margin, Pos2, Rect, Response, Sense, Stroke, TextStyle, Ui};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(0x0A, 0x0E, 0x18);
pub const SIDEBAR: Color32 = Color32::from_rgb(0x0D, 0x12, 0x1E);
pub const CARD: Color32 = Color32::from_rgb(0x12, 0x18, 0x27);
pub const CARD_HI: Color32 = Color32::from_rgb(0x1A, 0x22, 0x36);
pub const BORDER: Color32 = Color32::from_rgb(0x22, 0x2C, 0x45);
/// Colores de acento del tema elegido (por defecto el cian e índigo del logo), guardados
/// como RGB para leerlos sin bloqueo desde cualquier hilo.
static ACCENT_RGB: AtomicU32 = AtomicU32::new(0x1FC8FF);
static SECOND_RGB: AtomicU32 = AtomicU32::new(0x5D6BFF);

/// Fija los dos colores del tema (se llama cada fotograma con la configuración) y, si han
/// cambiado, actualiza lo que egui pinta con el acento (selección, foco, enlaces, cursor).
pub fn apply_palette(ctx: &egui::Context, [accent, second]: [[u8; 3]; 2]) {
    let pack = |c: [u8; 3]| (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32;
    let (a, s) = (pack(accent), pack(second));
    let (old_a, old_s) = (ACCENT_RGB.swap(a, Ordering::Relaxed), SECOND_RGB.swap(s, Ordering::Relaxed));
    if old_a == a && old_s == s {
        return;
    }
    ctx.style_mut_of(egui::Theme::Dark, |style| accent_visuals(&mut style.visuals));
    ctx.request_repaint();
}

fn accent_visuals(v: &mut egui::Visuals) {
    v.selection.bg_fill = accent().gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.5, accent());
    v.hyperlink_color = accent();
    v.text_cursor.stroke = Stroke::new(2.0, accent());
    v.widgets.active.bg_stroke = Stroke::new(1.5, accent());
}

/// Acento: acción principal y estado activo (cian del logo con el tema Horizon).
pub fn accent() -> Color32 {
    rgb(ACCENT_RGB.load(Ordering::Relaxed))
}

/// Segundo color del tema: degradados y detalles (índigo del logo con el tema Horizon).
pub fn indigo() -> Color32 {
    rgb(SECOND_RGB.load(Ordering::Relaxed))
}

/// Fondo de lo activo: el acento muy oscurecido sobre el fondo del panel.
pub fn accent_soft() -> Color32 {
    let a = accent();
    let mix = |c: u8, b: u8| (b as f32 + (c as f32 - b as f32) * 0.16) as u8;
    Color32::from_rgb(mix(a.r(), 0x0A), mix(a.g(), 0x0E), mix(a.b(), 0x18))
}
/// Color del degradado de la marca en `k` (0..1): del primer color a un punto medio
/// aclarado y de ahí al segundo, para que el centro brille un poco.
pub fn brand_color(ends: [Color32; 2], k: f32) -> Color32 {
    let [a, b] = ends;
    let mid = lerp(lerp(a, b, 0.5), Color32::WHITE, 0.35);
    if a == b {
        a
    } else if k < 0.5 {
        lerp(a, mid, k * 2.0)
    } else {
        lerp(mid, b, (k - 0.5) * 2.0)
    }
}

/// Texto de la marca con un color por letra a lo largo del degradado. `phase` (0..1) lo
/// desplaza: con la marca animada va y vuelve por el texto.
pub fn brand_galley(ctx: &egui::Context, text: &str, size: f32, bold: bool, ends: [Color32; 2], phase: f32) -> Arc<egui::Galley> {
    let font = FontId::new(size, if bold { FontFamily::Name("semibold".into()) } else { FontFamily::Proportional });
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len().max(2) - 1;
    let mut job = egui::text::LayoutJob::default();
    for (i, ch) in chars.iter().enumerate() {
        let k = i as f32 / n as f32;
        // Ida y vuelta: 0 → 1 → 0 a medida que avanza la fase.
        let k = if phase > 0.0 { 1.0 - ((k * 0.8 + phase * 2.0) % 2.0 - 1.0).abs() } else { k };
        job.append(&ch.to_string(), 0.0, egui::TextFormat::simple(font.clone(), brand_color(ends, k)));
    }
    ctx.fonts(|f| f.layout_job(job))
}

/// Texto sobre el cian (el blanco no llega a 4,5:1 encima).
pub const ON_ACCENT: Color32 = Color32::from_rgb(0x04, 0x12, 0x1E);
pub const TEXT: Color32 = Color32::from_rgb(0xE6, 0xEB, 0xF5);
pub const MUTED: Color32 = Color32::from_rgb(0x95, 0xA2, 0xBC);
pub const OK: Color32 = Color32::from_rgb(0x3D, 0xD6, 0x8C);
pub const WARN: Color32 = Color32::from_rgb(0xF2, 0xB5, 0x44);
pub const ERR: Color32 = Color32::from_rgb(0xF2, 0x5C, 0x70);

pub static ICON_32: &[u8] = include_bytes!("../assets/icon-32.rgba");
pub static ICON_64: &[u8] = include_bytes!("../assets/icon-64.rgba");
pub static ICON_128: &[u8] = include_bytes!("../assets/icon-128.rgba");

/// Glifos de Segoe Fluent Icons.
pub mod ic {
    pub const HOME: &str = "\u{E80F}";
    pub const HISTORY: &str = "\u{E81C}";
    pub const PEOPLE: &str = "\u{E716}";
    pub const LOCK: &str = "\u{E72E}";
    pub const MONITOR: &str = "\u{E7F4}";
    pub const PULSE: &str = "\u{E9D9}";
    pub const KEY: &str = "\u{E8D7}";
    pub const GAME: &str = "\u{E7FC}";
    pub const CONSOLE: &str = "\u{E990}";
    pub const COMMAND: &str = "\u{E756}";
    pub const WRENCH: &str = "\u{E90F}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const DELETE: &str = "\u{E74D}";
    pub const EDIT: &str = "\u{E70F}";
    pub const COPY: &str = "\u{E8C8}";
    pub const TRANSLATE: &str = "\u{F2B7}";
    pub const INFO: &str = "\u{E946}";
    pub const CHECK: &str = "\u{E73E}";
    pub const CLOSE: &str = "\u{E711}";
    pub const OPEN: &str = "\u{E8A7}";
    pub const LINK: &str = "\u{E71B}";
    pub const VOLUME: &str = "\u{E767}";
    pub const WARNING: &str = "\u{E7BA}";
    pub const REFRESH: &str = "\u{E72C}";
    /// Botones de la ventana (los mismos glifos que usa Windows en sus barras de título).
    pub const WIN_MIN: &str = "\u{E921}";
    pub const WIN_MAX: &str = "\u{E922}";
    pub const WIN_RESTORE: &str = "\u{E923}";
    pub const WIN_CLOSE: &str = "\u{E8BB}";
    pub const FOLDER: &str = "\u{E8B7}";
    pub const CLOCK: &str = "\u{E823}";
    pub const PLAY: &str = "\u{E768}";
    pub const STOP: &str = "\u{E71A}";
    pub const ADD: &str = "\u{E710}";
    pub const EYE: &str = "\u{E890}";
    pub const HIDE: &str = "\u{ED1A}";
    pub const PERSON: &str = "\u{E77B}";
    pub const BELL: &str = "\u{EA8F}";
    pub const CODE: &str = "\u{E943}";
    pub const CHEVRON: &str = "\u{E76C}";
    pub const PAUSE: &str = "\u{E769}";
    pub const MIC_OFF: &str = "\u{EC54}";
    pub const DEAF: &str = "\u{E74F}";
    pub const CHEVRON_DOWN: &str = "\u{E70D}";
    pub const CHEVRON_UP: &str = "\u{E70E}";
    pub const PUZZLE: &str = "\u{EA86}";
    pub const PALETTE: &str = "\u{E790}";
    pub const VIDEO: &str = "\u{E714}";
    pub const SWITCH: &str = "\u{E8AB}";
    pub const SEARCH: &str = "\u{E721}";
    pub const EMOJI: &str = "\u{E76E}";
    pub const DOWNLOAD: &str = "\u{E896}";
    pub const MUSIC: &str = "\u{E8D6}";
    /// Portátil con notch (DeviceLaptopNoPic).
    pub const NOTCH: &str = "\u{E7F8}";
    pub const PREV: &str = "\u{E892}";
    pub const NEXT: &str = "\u{E893}";
    pub const HEART: &str = "\u{EB51}";
}

static MOTION: AtomicBool = AtomicBool::new(true);

/// Duración de una animación, o 0 si Windows tiene las animaciones desactivadas.
pub fn anim(secs: f32) -> f32 {
    if MOTION.load(Ordering::Relaxed) {
        secs
    } else {
        0.0
    }
}

pub fn motion() -> bool {
    MOTION.load(Ordering::Relaxed)
}

fn load_font(name: &str) -> Option<Vec<u8>> {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    std::fs::read(format!("{windir}\\Fonts\\{name}")).ok()
}

pub fn icons_family() -> FontFamily {
    FontFamily::Name("icons".into())
}

pub fn setup(ctx: &egui::Context) {
    MOTION.store(crate::win::animations_enabled(), Ordering::Relaxed);
    set_fonts(ctx);
    setup_style(ctx);
}

/// Fuentes según el idioma del programa: las de chino, japonés y coreano comparten muchos
/// caracteres con formas distintas, así que va primero la del idioma activo. Se vuelve a llamar
/// al cambiar de idioma.
pub fn set_fonts(ctx: &egui::Context) {
    use crate::i18n::Lang;
    let lang = crate::i18n::current();
    let mut fonts = egui::FontDefinitions::default();
    let have = |fonts: &mut egui::FontDefinitions, key: &str, file: &str| -> bool {
        match load_font(file) {
            Some(bytes) => {
                fonts.font_data.insert(key.into(), Arc::new(FontData::from_owned(bytes)));
                true
            }
            None => false,
        }
    };
    let segoe = have(&mut fonts, "segoe", "segoeui.ttf");
    let semibold = have(&mut fonts, "segoe-semibold", "seguisb.ttf");
    // Símbolos y emoji como respaldo: los nombres de Discord los usan mucho.
    let sym = have(&mut fonts, "segoe-sym", "seguisym.ttf");
    let emoji = have(&mut fonts, "segoe-emoji", "seguiemj.ttf");
    // Japonés/chino: muchos nombres de servidor y de usuario los llevan.
    let cjk = have(&mut fonts, "cjk", "msgothic.ttc");
    // Coreano: MS Gothic no tiene hangul.
    let korean = have(&mut fonts, "korean", "malgun.ttf");
    // Chino simplificado: MS Gothic no tiene muchos caracteres simplificados. Solo se carga con
    // el programa en chino (pesa unos 19 MB).
    let chinese = lang == Lang::Zh && have(&mut fonts, "chinese", "msyh.ttc");
    let icons = have(&mut fonts, "fluent", "SegoeIcons.ttf") || have(&mut fonts, "fluent", "segmdl2.ttf");

    let east: &[(bool, &str)] = match lang {
        Lang::Zh => &[(chinese, "chinese"), (cjk, "cjk"), (korean, "korean")],
        Lang::Ko => &[(korean, "korean"), (cjk, "cjk")],
        _ => &[(cjk, "cjk"), (korean, "korean")],
    };
    let fallbacks: Vec<String> = [(sym, "segoe-sym"), (emoji, "segoe-emoji")].iter().chain(east.iter()).filter(|(ok, _)| *ok).map(|(_, k)| k.to_string()).collect();
    let prop = fonts.families.entry(FontFamily::Proportional).or_default();
    if segoe {
        prop.insert(0, "segoe".into());
    }
    prop.extend(fallbacks.iter().cloned());
    let mut sb = Vec::new();
    if semibold {
        sb.push("segoe-semibold".to_string());
    }
    sb.extend(fonts.families[&FontFamily::Proportional].iter().cloned());
    fonts.families.insert(FontFamily::Name("semibold".into()), sb);
    let mut ic = Vec::new();
    if icons {
        ic.push("fluent".to_string());
    }
    ic.extend(fonts.families[&FontFamily::Proportional].iter().cloned());
    fonts.families.insert(icons_family(), ic);
    fonts.families.entry(FontFamily::Monospace).or_default().extend(fallbacks);
    ctx.set_fonts(fonts);
}

fn setup_style(ctx: &egui::Context) {

    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        style.text_styles = [
            (TextStyle::Heading, FontId::new(22.0, FontFamily::Name("semibold".into()))),
            (TextStyle::Body, FontId::proportional(14.5)),
            (TextStyle::Button, FontId::proportional(14.0)),
            (TextStyle::Small, FontId::proportional(12.5)),
            (TextStyle::Monospace, FontId::monospace(13.5)),
        ]
        .into();
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.button_padding = vec2(12.0, 6.0);
        style.spacing.interact_size.y = 28.0;
        style.spacing.slider_width = 180.0;
        style.animation_time = anim(0.12);

        let v = &mut style.visuals;
        v.dark_mode = true;
        v.panel_fill = BG;
        v.window_fill = CARD;
        v.extreme_bg_color = Color32::from_rgb(0x07, 0x0A, 0x12);
        v.faint_bg_color = CARD_HI;
        v.window_stroke = Stroke::new(1.0, BORDER);
        v.window_corner_radius = CornerRadius::same(10);
        v.menu_corner_radius = CornerRadius::same(8);
        v.selection.bg_fill = accent().gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.5, accent());
        v.hyperlink_color = accent();
        v.text_cursor.stroke = Stroke::new(2.0, accent());
        v.override_text_color = None;

        let r = CornerRadius::same(6);
        v.widgets.noninteractive.bg_fill = CARD;
        v.widgets.noninteractive.weak_bg_fill = CARD;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        v.widgets.noninteractive.corner_radius = r;

        v.widgets.inactive.bg_fill = CARD_HI;
        v.widgets.inactive.weak_bg_fill = CARD_HI;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x28, 0x33, 0x4F));
        v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        v.widgets.inactive.corner_radius = r;

        v.widgets.hovered.bg_fill = Color32::from_rgb(0x22, 0x2C, 0x45);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x22, 0x2C, 0x45);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x3A, 0x48, 0x6C));
        v.widgets.hovered.fg_stroke = Stroke::new(1.5, Color32::WHITE);
        v.widgets.hovered.corner_radius = r;

        // «active» también es el aspecto con foco de teclado: borde cian bien visible.
        v.widgets.active.bg_fill = Color32::from_rgb(0x1A, 0x2E, 0x48);
        v.widgets.active.weak_bg_fill = Color32::from_rgb(0x1A, 0x2E, 0x48);
        v.widgets.active.bg_stroke = Stroke::new(1.5, accent());
        v.widgets.active.fg_stroke = Stroke::new(1.5, Color32::WHITE);
        v.widgets.active.corner_radius = r;

        v.widgets.open = v.widgets.hovered;
    });
}

// ---------------------------------------------------------------- marca

/// Rombo con el degradado de la marca (el motivo del logo).
pub fn diamond(painter: &egui::Painter, center: Pos2, half: f32, alpha: f32) {
    let a = |c: Color32| c.gamma_multiply(alpha);
    let mut mesh = egui::Mesh::default();
    let pts = [
        (pos2(center.x, center.y - half), a(accent())),
        (pos2(center.x + half, center.y), a(lerp(accent(), indigo(), 0.5))),
        (pos2(center.x, center.y + half), a(indigo())),
        (pos2(center.x - half, center.y), a(lerp(accent(), indigo(), 0.5))),
    ];
    for (p, c) in pts {
        mesh.colored_vertex(p, c);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(mesh);
}

/// Rombo hueco (contorno) de un color.
pub fn diamond_outline(painter: &egui::Painter, center: Pos2, half: f32, stroke: Stroke) {
    let pts = vec![
        pos2(center.x, center.y - half),
        pos2(center.x + half, center.y),
        pos2(center.x, center.y + half),
        pos2(center.x - half, center.y),
    ];
    painter.add(egui::Shape::closed_line(pts, stroke));
}

pub fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

pub fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

// ---------------------------------------------------------------- texto

pub fn muted(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text.into()).color(MUTED).size(13.0)
}

pub fn semibold(text: impl Into<String>, size: f32) -> egui::RichText {
    egui::RichText::new(text.into()).family(FontFamily::Name("semibold".into())).size(size)
}

pub fn icon(glyph: &str, size: f32) -> egui::RichText {
    egui::RichText::new(glyph).family(icons_family()).size(size)
}

pub fn icon_font(size: f32) -> FontId {
    FontId::new(size, icons_family())
}

/// Icono + texto en un solo RichText no es posible con dos fuentes: se usa un LayoutJob.
pub fn icon_text(glyph: &str, text: &str, size: f32, color: Color32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.append(glyph, 0.0, egui::TextFormat { font_id: icon_font(size), color, valign: egui::Align::Center, ..Default::default() });
    job.append(text, 7.0, egui::TextFormat { font_id: FontId::proportional(size), color, valign: egui::Align::Center, ..Default::default() });
    job
}

// ---------------------------------------------------------------- bloques

/// Tarjeta: superficie plana con borde fino. Sin sombra: la jerarquía la dan el título y
/// el espacio, no la elevación.
pub fn card<R>(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !title.is_empty() {
                ui.label(semibold(title, 15.5).color(TEXT));
                ui.add_space(2.0);
            }
            add(ui)
        })
        .inner
}

/// Título de sección dentro de una página (sin tarjeta), con el rombo de la marca.
pub fn section(ui: &mut Ui, title: &str, hint: &str) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(12.0, 18.0), Sense::hover());
        diamond(ui.painter(), r.center(), 4.5, 1.0);
        ui.label(semibold(title, 16.5).color(TEXT));
    });
    if !hint.is_empty() {
        ui.label(muted(hint));
    }
    ui.add_space(2.0);
}

pub fn focus_ring(ui: &Ui, rect: Rect, radius: f32) {
    ui.painter().rect_stroke(rect.expand(2.0), radius + 2.0, Stroke::new(1.5, accent()), egui::StrokeKind::Outside);
}

pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let size = vec2(40.0, 22.0);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *on, ""));
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_with_time(response.id, *on, anim(0.14));
        let off_col = if response.hovered() { Color32::from_rgb(0x34, 0x40, 0x5E) } else { Color32::from_rgb(0x28, 0x33, 0x4F) };
        let bg = lerp(off_col, accent(), t);
        let radius = rect.height() / 2.0;
        ui.painter().rect_filled(rect, radius, bg);
        let x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), t);
        let knob = lerp(Color32::from_rgb(0xC8, 0xD0, 0xE0), ON_ACCENT, t);
        ui.painter().circle_filled(pos2(x, rect.center().y), radius - 4.0, knob);
        if response.has_focus() {
            focus_ring(ui, rect, radius);
        }
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Fila «título + descripción» con un interruptor a la derecha. Devuelve true si cambió.
pub fn toggle_row(ui: &mut Ui, title: &str, hint: &str, on: &mut bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        let w = ui.available_width() - 56.0;
        ui.vertical(|ui| {
            ui.set_max_width(w);
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(egui::RichText::new(title).color(TEXT));
            if !hint.is_empty() {
                ui.label(muted(hint));
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            changed = toggle(ui, on).changed();
        });
    });
    changed
}

pub fn status_color(s: ServiceStatus) -> Color32 {
    match s {
        ServiceStatus::Off => MUTED,
        ServiceStatus::Connecting => WARN,
        ServiceStatus::On => OK,
        ServiceStatus::Error => ERR,
    }
}

pub fn status_text(s: ServiceStatus) -> &'static str {
    match s {
        ServiceStatus::Off => tr!("Apagado"),
        ServiceStatus::Connecting => tr!("Conectando"),
        ServiceStatus::On => tr!("Activo"),
        ServiceStatus::Error => tr!("Error"),
    }
}

/// Estado real de un servicio: punto de color + texto (nunca solo color).
pub fn status_pill(ui: &mut Ui, s: ServiceStatus) {
    let color = status_color(s);
    egui::Frame::new()
        .fill(color.gamma_multiply(0.14))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 3.5, color);
                ui.label(egui::RichText::new(status_text(s)).color(color).size(12.5));
            });
        });
}

fn button_with(ui: &mut Ui, glyph: Option<&str>, text: &str, fill: Color32, fg: Color32, enabled: bool) -> Response {
    let job = match glyph {
        Some(g) => icon_text(g, text, 14.0, fg),
        None => {
            let mut j = egui::text::LayoutJob::default();
            j.append(text, 0.0, egui::TextFormat { font_id: FontId::proportional(14.0), color: fg, ..Default::default() });
            j
        }
    };
    let b = egui::Button::new(job).fill(fill).stroke(Stroke::NONE).min_size(vec2(0.0, 30.0));
    ui.add_enabled(enabled, b).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Acción principal de la pantalla (una por pantalla).
pub fn primary(ui: &mut Ui, glyph: Option<&str>, text: &str) -> Response {
    button_with(ui, glyph, text, accent(), ON_ACCENT, true)
}

pub fn primary_enabled(ui: &mut Ui, enabled: bool, glyph: Option<&str>, text: &str) -> Response {
    let fill = if enabled { accent() } else { Color32::from_rgb(0x24, 0x2E, 0x46) };
    let fg = if enabled { ON_ACCENT } else { MUTED };
    button_with(ui, glyph, text, fill, fg, enabled)
}

pub fn secondary(ui: &mut Ui, glyph: Option<&str>, text: &str) -> Response {
    button_with(ui, glyph, text, CARD_HI, TEXT, true)
}

pub fn danger(ui: &mut Ui, glyph: Option<&str>, text: &str) -> Response {
    button_with(ui, glyph, text, ERR.gamma_multiply(0.22), ERR, true)
}

/// Botón cuadrado con solo un icono; el texto va en el tooltip y en la accesibilidad.
pub fn icon_button(ui: &mut Ui, glyph: &str, label: &str) -> Response {
    let b = egui::Button::new(icon(glyph, 14.0).color(TEXT)).min_size(vec2(30.0, 28.0)).fill(CARD_HI);
    let r = ui.add(b).on_hover_text(label).on_hover_cursor(egui::CursorIcon::PointingHand);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    r
}

/// Control segmentado (pestañas internas de una página).
pub fn segmented(ui: &mut Ui, selected: &mut usize, labels: &[&str]) -> bool {
    let mut changed = false;
    egui::Frame::new().fill(Color32::from_rgb(0x0E, 0x14, 0x22)).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(3)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (i, l) in labels.iter().enumerate() {
                let on = *selected == i;
                let text = egui::RichText::new(*l).size(13.5).color(if on { ON_ACCENT } else { MUTED });
                let b = egui::Button::new(text).fill(if on { accent() } else { Color32::TRANSPARENT }).stroke(Stroke::NONE).min_size(vec2(0.0, 26.0));
                if ui.add(b).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !on {
                    *selected = i;
                    changed = true;
                }
            }
        });
    });
    changed
}

/// Aviso en línea con icono (información, advertencia o error).
pub fn notice(ui: &mut Ui, glyph: &str, color: Color32, text: &str) {
    egui::Frame::new().fill(color.gamma_multiply(0.10)).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(icon(glyph, 14.0).color(color));
            ui.label(egui::RichText::new(text).color(TEXT).size(13.5));
        });
    });
}

/// Caracteres invisibles que ninguna fuente dibuja (selectores de variante, uniones de ancho
/// cero, etiquetas): egui los pintaría como un cuadrado.
pub fn visible(s: &str) -> String {
    s.chars().filter(|c| !matches!(*c as u32, 0xFE00..=0xFE0F | 0x200B..=0x200F | 0x2060..=0x206F | 0xE0000..=0xE007F)).collect()
}

/// Lo que se puede dibujar con las fuentes cargadas: lo que no tiene ninguna se quita en vez
/// de salir como un cuadrado (nombres y biografías de Discord usan símbolos muy raros).
pub fn drawable(ui: &Ui, s: &str, size: f32) -> String {
    let font = FontId::proportional(size);
    ui.fonts(|f| visible(s).chars().filter(|c| c.is_whitespace() || f.has_glyph(&font, *c)).collect())
}
