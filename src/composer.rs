//! Efectos en el cuadro de mensaje de Discord: al escribir, donde está el cursor de texto, y
//! al enviar.
//!
//! Se lee con la accesibilidad de Windows, igual que el resto de la interfaz: qué elemento
//! tiene el foco y cuántos caracteres tiene. Discord no da por accesibilidad la posición de su
//! texto: el final de lo escrito se busca en la imagen de su ventana (Windows Graphics Capture,
//! solo mientras el cuadro tiene el foco y sin guardar nada). No se lee el teclado (solo
//! si Intro está pulsado, para distinguir «enviado» de «borrado») y el texto no se guarda: de
//! cada lectura solo queda su longitud.

use crate::config::{ComposerFxCfg, SendFx, TypingFx};
use crate::marks::lerp_color;
use crate::state::SharedRef;
use eframe::egui::{self, pos2, vec2, Color32, Pos2, Rect, Stroke};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::{SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetLBound, SafeArrayGetUBound, SafeArrayUnaccessData};
use windows::Win32::UI::Accessibility::*;

/// Duración de cada efecto, en segundos.
pub const TYPED_LIFE: f32 = 0.55;
pub const SENT_LIFE: f32 = 0.8;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FxKind {
    Typed,
    Sent,
}

/// Un efecto que pintar. Posiciones en píxeles físicos de pantalla.
#[derive(Clone, Copy, Debug)]
pub struct Fx {
    pub kind: FxKind,
    /// Cursor de texto: centro de su línea vertical y su altura.
    pub caret: [i32; 2],
    pub caret_h: i32,
    /// Cuadro de texto.
    pub rect: [i32; 4],
    pub at: Instant,
    pub seed: u32,
}

impl Fx {
    pub fn life(&self) -> f32 {
        match self.kind {
            FxKind::Typed => TYPED_LIFE,
            FxKind::Sent => SENT_LIFE,
        }
    }
}

/// Número pseudoaleatorio estable en [0, 1) para la partícula `i` de un efecto: el efecto se
/// pinta igual en cada imagen sin guardar estado.
fn rnd(seed: u32, i: u32) -> f32 {
    let mut x = seed ^ i.wrapping_mul(0x9E37_79B9);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn diamond(c: Pos2, r: f32) -> Vec<Pos2> {
    vec![c + vec2(0.0, -r), c + vec2(r, 0.0), c + vec2(0.0, r), c + vec2(-r, 0.0)]
}

fn diamond_fill(painter: &egui::Painter, c: Pos2, r: f32, col: Color32) {
    painter.add(egui::Shape::convex_polygon(diamond(c, r), col, Stroke::NONE));
}

fn diamond_line(painter: &egui::Painter, c: Pos2, r: f32, stroke: Stroke) {
    let mut pts = diamond(c, r);
    pts.push(pts[0]);
    painter.add(egui::Shape::line(pts, stroke));
}

/// Pinta un efecto ya pasado a puntos: `caret` (centro del cursor), `h` (altura del cursor),
/// `rect` (cuadro de texto), `age` en segundos. `k`: tamaño. Devuelve si sigue vivo.
#[allow(clippy::too_many_arguments)]
pub fn paint(painter: &egui::Painter, cfg: &ComposerFxCfg, ends: [Color32; 2], kind: FxKind, caret: Pos2, h: f32, rect: Rect, age: f32, seed: u32) -> bool {
    let k = cfg.size.clamp(0.6, 1.6);
    match kind {
        FxKind::Typed => {
            let t = age / TYPED_LIFE;
            if !(0.0..1.0).contains(&t) {
                return t < 0.0;
            }
            let fade = (1.0 - t) * (1.0 - t);
            match cfg.typing {
                TypingFx::Off => {}
                TypingFx::Sparks => {
                    // Hacia arriba, abiertas en abanico, y la gravedad las hace caer.
                    for i in 0..5 {
                        let ang = (-90.0 + (rnd(seed, i) - 0.5) * 130.0).to_radians();
                        let speed = (45.0 + 70.0 * rnd(seed, i + 10)) * k;
                        let v = vec2(ang.cos(), ang.sin()) * speed;
                        let p = caret + v * age + vec2(0.0, 150.0 * k * age * age);
                        let col = lerp_color(ends[0], ends[1], rnd(seed, i + 20)).gamma_multiply(fade);
                        let dir = (v + vec2(0.0, 300.0 * k * age)).normalized();
                        painter.line_segment([p - dir * 4.0 * k, p], Stroke::new(1.6 * k, col));
                        painter.circle_filled(p, 1.3 * k, col);
                    }
                }
                TypingFx::Diamonds => {
                    let e = ease_out(t);
                    let c = caret + vec2((rnd(seed, 1) - 0.5) * 6.0 * k, -(4.0 + 18.0 * e) * k);
                    let col = lerp_color(ends[0], ends[1], rnd(seed, 2));
                    diamond_fill(painter, c, (2.0 + 2.2 * (1.0 - t)) * k, col.gamma_multiply(fade));
                    diamond_line(painter, caret, (3.0 + 9.0 * e) * k, Stroke::new(1.0, col.gamma_multiply(0.5 * fade)));
                }
                TypingFx::Trail => {
                    // Línea bajo el texto que acaba en el cursor: cada tecla la enciende y se
                    // apaga hacia la izquierda.
                    let y = (caret.y + h * 0.62).min(rect.bottom() + 2.0);
                    let len = (38.0 * k).min((caret.x - rect.left()).max(8.0));
                    let n = 10;
                    let mut mesh = egui::Mesh::default();
                    for j in 0..=n {
                        let f = j as f32 / n as f32;
                        let x = caret.x - len * (1.0 - f);
                        let col = lerp_color(ends[0], ends[1], f).gamma_multiply(fade * f);
                        let w = 1.2 * k;
                        mesh.colored_vertex(pos2(x, y - w), col);
                        mesh.colored_vertex(pos2(x, y + w), col);
                        if j > 0 {
                            let b = (j as u32) * 2;
                            mesh.add_triangle(b - 2, b - 1, b);
                            mesh.add_triangle(b - 1, b, b + 1);
                        }
                    }
                    painter.add(egui::Shape::mesh(mesh));
                    painter.circle_filled(pos2(caret.x, y), 2.0 * k, ends[1].gamma_multiply(fade));
                }
            }
            true
        }
        FxKind::Sent => {
            let t = age / SENT_LIFE;
            if !(0.0..1.0).contains(&t) {
                return t < 0.0;
            }
            let fade = 1.0 - t;
            match cfg.send {
                SendFx::Off => {}
                SendFx::Launch => {
                    // Sube hacia el chat frenando, con una estela de rombos que se queda atrás.
                    let rise = 110.0 * k;
                    let pos = |tt: f32| caret + vec2(0.0, -rise * ease_out(tt.clamp(0.0, 1.0) / 0.85));
                    for j in (1..6).rev() {
                        let tt = t - 0.035 * j as f32;
                        if tt <= 0.0 {
                            continue;
                        }
                        let col = lerp_color(ends[0], ends[1], j as f32 / 6.0).gamma_multiply(fade * (1.0 - j as f32 / 6.0) * 0.8);
                        diamond_fill(painter, pos(tt), (5.0 - 0.6 * j as f32) * k, col);
                    }
                    diamond_fill(painter, pos(t), 5.5 * k, ends[0].gamma_multiply(fade));
                    diamond_line(painter, pos(t), 8.5 * k, Stroke::new(1.2, ends[1].gamma_multiply(fade * 0.7)));
                    // Destello en el punto de salida.
                    let e = ease_out(t / 0.5);
                    if t < 0.5 {
                        diamond_line(painter, caret, (4.0 + 18.0 * e) * k, Stroke::new(1.5, ends[1].gamma_multiply(1.0 - e)));
                    }
                }
                SendFx::Burst => {
                    let e = ease_out(t);
                    let n = 14;
                    for i in 0..n {
                        let ang = std::f32::consts::TAU * (i as f32 + rnd(seed, i) * 0.6) / n as f32;
                        let dist = (26.0 + 30.0 * rnd(seed, i + 30)) * k * e;
                        let p = caret + vec2(ang.cos(), ang.sin() * 0.75) * dist;
                        let col = lerp_color(ends[0], ends[1], i as f32 / n as f32).gamma_multiply(fade);
                        if i % 2 == 0 {
                            diamond_fill(painter, p, 3.0 * k * (1.0 - 0.5 * t), col);
                        } else {
                            painter.circle_filled(p, 1.6 * k, col);
                        }
                    }
                    diamond_line(painter, caret, (5.0 + 30.0 * e) * k, Stroke::new(1.5 * fade + 0.3, ends[0].gamma_multiply(fade * 0.8)));
                }
                SendFx::Sweep => {
                    // `rect` es la caja de Discord entera (con sus botones).
                    let r = rect;
                    let p = painter.with_clip_rect(r.intersect(painter.clip_rect()));
                    let e = ease_out(t);
                    let band = 70.0 * k;
                    let x = r.left() - band + (r.width() + 2.0 * band) * e;
                    let mut mesh = egui::Mesh::default();
                    for (j, (dx, a)) in [(-band, 0.0), (-band * 0.25, 0.32), (0.0, 0.5), (band * 0.25, 0.32), (band, 0.0)].into_iter().enumerate() {
                        let col = lerp_color(ends[0], ends[1], j as f32 / 4.0).gamma_multiply(a * fade);
                        // Inclinado, como un reflejo.
                        mesh.colored_vertex(pos2(x + dx + 12.0, r.top()), col);
                        mesh.colored_vertex(pos2(x + dx - 12.0, r.bottom()), col);
                        if j > 0 {
                            let b = (j as u32) * 2;
                            mesh.add_triangle(b - 2, b - 1, b);
                            mesh.add_triangle(b - 1, b, b + 1);
                        }
                    }
                    p.add(egui::Shape::mesh(mesh));
                    painter.rect_stroke(r, 8.0, Stroke::new(1.5, lerp_color(ends[0], ends[1], e).gamma_multiply(fade)), egui::StrokeKind::Inside);
                }
            }
            true
        }
    }
}

/// Lo que se ve del cuadro de mensaje en una lectura.
struct Seen {
    el: IUIAutomationElement,
    rect: [i32; 4],
    /// Caracteres escritos (sin los invisibles que mete el editor de Discord).
    len: usize,
}

struct Watch {
    uia: IUIAutomation,
    cache: IUIAutomationCacheRequest,
    /// Cómo se ha podido leer (para el registro, una vez).
    how: Option<&'static str>,
    /// Por qué la última lectura no ha encontrado el cuadro (diagnóstico, sin texto).
    why: String,
    /// Último cuadro de texto visto y la caja de Discord que lo rodea.
    boxed: Option<([i32; 4], [i32; 4])>,
}

/// La caja que pinta Discord alrededor del texto: de la misma altura que la zona de texto y,
/// a lo ancho, con los botones de su fila (adjuntar a la izquierda; regalo, GIF, stickers y
/// emojis a la derecha) y 12 px de margen tras ellos.
fn composer_box(edit: [i32; 4], buttons: &[[i32; 4]]) -> [i32; 4] {
    const GAP: i32 = 24;
    const PAD: i32 = 12;
    let (top, bottom) = (edit[1], edit[1] + edit[3]);
    let row: Vec<[i32; 4]> = buttons.iter().copied().filter(|b| b[3] <= edit[3] + 4 && (top..bottom).contains(&(b[1] + b[3] / 2))).collect();
    let (mut left, mut right) = (edit[0], edit[0] + edit[2]);
    let (mut grew_l, mut grew_r) = (false, false);
    loop {
        let next = row.iter().find(|b| b[0] < left && b[0] + b[2] >= left - GAP && b[0] + b[2] <= left + 2);
        let Some(b) = next else { break };
        left = b[0];
        grew_l = true;
    }
    loop {
        let next = row.iter().find(|b| b[0] + b[2] > right && b[0] <= right + GAP && b[0] >= right - 2);
        let Some(b) = next else { break };
        right = b[0] + b[2];
        grew_r = true;
    }
    let left = left - if grew_l { PAD } else { 16 };
    let right = right + if grew_r { PAD } else { 16 };
    [left, top, right - left, edit[3]]
}

fn rect_of(r: windows::Win32::Foundation::RECT) -> Option<[i32; 4]> {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    (w > 1 && h > 1 && w < 20000 && h < 20000).then_some([r.left, r.top, w, h])
}

/// Caracteres de verdad: el editor de Discord deja espacios de anchura cero y saltos en las
/// líneas vacías.
fn visible_len(s: &str) -> usize {
    s.chars().filter(|c| !c.is_whitespace() && !matches!(c, '\u{FEFF}' | '\u{200B}' | '\u{200C}' | '\u{200D}')).count()
}

/// Rectángulos (x, y, ancho, alto) de un rango de texto.
unsafe fn range_rects(r: &IUIAutomationTextRange) -> Vec<[f64; 4]> {
    let mut out = Vec::new();
    let Ok(sa) = (unsafe { r.GetBoundingRectangles() }) else {
        return out;
    };
    if sa.is_null() {
        return out;
    }
    unsafe {
        let lo = SafeArrayGetLBound(sa, 1).unwrap_or(0);
        let hi = SafeArrayGetUBound(sa, 1).unwrap_or(-1);
        let n = (hi - lo + 1).max(0) as usize;
        let mut data = std::ptr::null_mut();
        if n > 0 && SafeArrayAccessData(sa, &mut data).is_ok() {
            let v = std::slice::from_raw_parts(data as *const f64, n);
            out.extend(v.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]));
            let _ = SafeArrayUnaccessData(sa);
        }
        let _ = SafeArrayDestroy(sa);
    }
    out
}

impl Watch {
    fn new() -> Result<Self, String> {
        unsafe {
            let init = CoInitializeEx(None, COINIT_MULTITHREADED);
            let step = |name: &str, e: windows::core::Error| format!("{name}: {e} (COM {init:?})");
            let _one = crate::uia::UIA_INIT.lock().unwrap_or_else(|e| e.into_inner());
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).map_err(|e| step("crear", e))?;
            let cache = uia.CreateCacheRequest().map_err(|e| step("caché", e))?;
            // Sin patrones en la caché: si el elemento con el foco no tiene uno, la lectura
            // entera falla. El valor se pide aparte, solo del cuadro de Discord.
            for p in [UIA_ControlTypePropertyId, UIA_ProcessIdPropertyId, UIA_BoundingRectanglePropertyId, UIA_NamePropertyId] {
                cache.AddProperty(p).map_err(|e| step(&format!("propiedad {}", p.0), e))?;
            }
            Ok(Self { uia, cache, how: None, why: String::new(), boxed: None })
        }
    }

    /// Caja de Discord alrededor de la zona de texto (se calcula una vez por posición).
    fn box_of(&mut self, hwnd: isize, edit: [i32; 4]) -> [i32; 4] {
        if let Some((e, b)) = self.boxed.filter(|(e, _)| *e == edit) {
            let _ = e;
            return b;
        }
        let b = composer_box(edit, &self.buttons(hwnd));
        self.boxed = Some((edit, b));
        b
    }

    /// Rectángulos de todos los botones de la ventana de Discord.
    fn buttons(&self, hwnd: isize) -> Vec<[i32; 4]> {
        self.all_of(hwnd, UIA_ButtonControlTypeId)
    }

    /// Rectángulos de las zonas de texto de la ventana de Discord (solo para la demostración).
    fn edits(&self, hwnd: isize) -> Vec<[i32; 4]> {
        self.all_of(hwnd, UIA_EditControlTypeId)
    }

    fn all_of(&self, hwnd: isize, ct: UIA_CONTROLTYPE_ID) -> Vec<[i32; 4]> {
        use windows::Win32::System::Variant::{VARIANT, VT_I4};
        unsafe {
            let Ok(root) = self.uia.ElementFromHandle(HWND(hwnd as *mut _)) else {
                return Vec::new();
            };
            let mut v = VARIANT::default();
            (*v.Anonymous.Anonymous).vt = VT_I4;
            (*v.Anonymous.Anonymous).Anonymous.lVal = ct.0;
            let Ok(cond) = self.uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &v) else {
                return Vec::new();
            };
            let Ok(arr) = root.FindAllBuildCache(TreeScope_Descendants, &cond, &self.cache) else {
                return Vec::new();
            };
            let n = arr.Length().unwrap_or(0);
            (0..n).filter_map(|i| arr.GetElement(i).ok()?.CachedBoundingRectangle().ok().and_then(rect_of)).collect()
        }
    }

    /// El cuadro de texto de Discord con el foco, si lo hay.
    fn read(&mut self, pid: u32) -> Option<Seen> {
        unsafe {
            let el = match self.uia.GetFocusedElementBuildCache(&self.cache) {
                Ok(e) => e,
                Err(e) => {
                    self.why = format!("sin foco legible ({e})");
                    return None;
                }
            };
            let ct = el.CachedControlType().unwrap_or_default();
            let epid = el.CachedProcessId().unwrap_or(0) as u32;
            if ct != UIA_EditControlTypeId || epid != pid {
                self.why = format!("foco en tipo {} (proceso {}, Discord {})", ct.0, epid, pid);
                return None;
            }
            let Some(rect) = el.CachedBoundingRectangle().ok().and_then(rect_of) else {
                self.why = "cuadro sin rectángulo".into();
                return None;
            };
            let name = el.CachedName().map(|b| b.to_string()).unwrap_or_default();
            let (text, how) = match el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).ok().and_then(|v| v.CurrentValue().ok()) {
                Some(v) => (v.to_string(), "valor"),
                None => {
                    let tp: IUIAutomationTextPattern = el.GetCurrentPatternAs(UIA_TextPatternId).ok()?;
                    (tp.DocumentRange().ok()?.GetText(8000).ok()?.to_string(), "texto")
                }
            };
            // Con el cuadro vacío, algunos editores devuelven el texto de ayuda («Enviar
            // mensaje a #canal»), que coincide con su nombre: eso es vacío.
            let len = if !name.is_empty() && text.trim() == name.trim() { 0 } else { visible_len(&text) };
            self.how = Some(how);
            self.why = format!("cuadro con {len} letras");
            Some(Seen { el, rect, len })
        }
    }

    /// Centro y altura del cursor de texto, en píxeles de pantalla.
    fn caret(&self, s: &Seen) -> Option<([i32; 2], i32)> {
        unsafe { caret_of(self, &s.el, s.rect) }.map(|(c, _)| c)
    }
}

/// Rectángulo (x, y, ancho, alto) del último trozo de texto visible dentro del cuadro.
unsafe fn last_text_end(w: &Watch, el: &IUIAutomationElement) -> Option<[f64; 4]> {
    unsafe {
        // Una sola llamada entre procesos: tipo y rectángulo van en la caché.
        let all = el.FindAllBuildCache(TreeScope_Descendants, &w.uia.CreateTrueCondition().ok()?, &w.cache).ok()?;
        let mut best: Option<[f64; 4]> = None;
        for i in 0..all.Length().ok()? {
            let Ok(e) = all.GetElement(i) else { continue };
            if e.CachedControlType().unwrap_or_default() != UIA_TextControlTypeId {
                continue;
            }
            let Ok(r) = e.CachedBoundingRectangle() else { continue };
            let q = [r.left as f64, r.top as f64, (r.right - r.left) as f64, (r.bottom - r.top) as f64];
            if q[2] <= 1.0 || q[3] <= 1.0 {
                continue;
            }
            let later = |b: &[f64; 4]| q[1] + q[3] / 2.0 > b[1] + b[3] || (q[1] + q[3] / 2.0 >= b[1] && q[0] + q[2] > b[0] + b[2]);
            if best.as_ref().is_none_or(later) {
                best = Some(q);
            }
        }
        best
    }
}

/// Diagnóstico: qué devuelve cada forma de saber dónde está el cursor (solo posiciones).
unsafe fn explain(w: &Watch, el: &IUIAutomationElement) -> String {
    let mut out = String::new();
    unsafe {
        match el.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) {
            Ok(tp) => {
                match tp.GetSelection() {
                    Ok(sel) => {
                        let n = sel.Length().unwrap_or(0);
                        out += &format!("selecciones {n}");
                        if let Ok(r) = sel.GetElement(0) {
                            out += &format!(" · sel {:?}", range_rects(&r));
                            if let Ok(prev) = r.Clone() {
                                let m = prev.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -1);
                                out += &format!(" · anterior({m:?}) {:?}", range_rects(&prev));
                            }
                        }
                    }
                    Err(e) => out += &format!("sin selección ({e})"),
                }
                if let Ok(doc) = tp.DocumentRange() {
                    out += &format!(" · documento {:?}", range_rects(&doc));
                }
            }
            Err(e) => out += &format!("sin patrón de texto ({e})"),
        }
        out += &format!(" · último trozo {:?}", last_text_end(w, el));
    }
    out
}

/// Dónde acaba el texto en una imagen BGRA de la zona de texto (`w`×`h`, `pitch` bytes por
/// fila): (x justo tras la última letra, centro de su línea, alto de la línea), en píxeles de
/// la imagen. El fondo es el color que más se repite; texto, lo que se aleja claramente de él.
/// La última línea con texto es la de más abajo, y en ella se toma lo más a la derecha.
pub fn text_end(px: &[u8], pitch: usize, w: usize, h: usize) -> Option<(usize, usize, usize)> {
    if w < 4 || h < 4 || px.len() < pitch * (h - 1) + w * 4 {
        return None;
    }
    let at = |x: usize, y: usize| {
        let i = y * pitch + x * 4;
        [px[i + 2] as i32, px[i + 1] as i32, px[i] as i32]
    };
    // Fondo: el color (agrupado de 16 en 16) que más sale, con su primer píxel de ejemplo.
    let mut counts: std::collections::HashMap<(i32, i32, i32), (usize, [i32; 3])> = std::collections::HashMap::new();
    for y in (0..h).step_by(2) {
        for x in (0..w).step_by(2) {
            let c = at(x, y);
            counts.entry((c[0] >> 4, c[1] >> 4, c[2] >> 4)).or_insert((0, c)).0 += 1;
        }
    }
    let bg = counts.values().max_by_key(|v| v.0)?.1;
    let ink = |c: [i32; 3]| (c[0] - bg[0]).abs() + (c[1] - bg[1]).abs() + (c[2] - bg[2]).abs() > 90;
    // Por fila: la x más a la derecha con tinta (o ninguna).
    let rows: Vec<Option<usize>> = (0..h).map(|y| (0..w).rev().find(|&x| ink(at(x, y)))).collect();
    // Líneas: tramos de filas con tinta (se perdonan 2 filas vacías dentro de una letra).
    let mut lines: Vec<(usize, usize)> = Vec::new();
    let mut y = 0;
    while y < h {
        if rows[y].is_none() {
            y += 1;
            continue;
        }
        let start = y;
        let mut end = y;
        let mut gap = 0;
        while y < h && gap <= 2 {
            if rows[y].is_some() {
                end = y;
                gap = 0;
            } else {
                gap += 1;
            }
            y += 1;
        }
        lines.push((start, end));
    }
    // Una línea de texto mide al menos 5 px (más pequeño es un subrayado o ruido).
    let (y0, y1) = *lines.iter().rev().find(|(a, b)| b - a >= 4)?;
    let x = (y0..=y1).filter_map(|y| rows[y]).max()?;
    Some((x + 1, (y0 + y1) / 2, (y1 - y0 + 1).clamp(14, 28)))
}

/// La imagen de la ventana de Discord (Windows Graphics Capture: solo Discord, sin el overlay)
/// para encontrar el final del texto, porque Discord no da la posición de su texto por
/// accesibilidad. Solo existe mientras el cuadro tiene el foco; las imágenes no se guardan.
struct Pixels {
    cap: crate::scroll::wgc::Capture,
    rx: std::sync::mpsc::Receiver<()>,
    last: Option<crate::scroll::wgc::Frame>,
}

impl Pixels {
    fn new(hwnd: isize) -> Option<Self> {
        let (tx, rx) = std::sync::mpsc::channel();
        let cap = crate::scroll::wgc::Capture::new(hwnd, tx).ok()?;
        Some(Self { cap, rx, last: None })
    }

    /// Final del texto en la zona `edit` (píxeles de pantalla), tras esperar a que Discord
    /// pinte la letra nueva.
    fn caret(&mut self, edit: [i32; 4]) -> Option<([i32; 2], i32)> {
        // Lo que ya estaba en cola es de antes de la tecla: se toma, pero se espera uno nuevo.
        if let Some(f) = self.cap.latest() {
            self.last = Some(f);
        }
        while self.rx.try_recv().is_ok() {}
        let until = Instant::now() + Duration::from_millis(80);
        while Instant::now() < until {
            if self.rx.recv_timeout(Duration::from_millis(20)).is_ok() {
                if let Some(f) = self.cap.latest() {
                    self.last = Some(f);
                    break;
                }
            }
        }
        let f = self.last.as_ref()?;
        let (x, y) = (edit[0] - f.origin[0], edit[1] - f.origin[1]);
        let (w, h) = (edit[2], edit[3]);
        if x < 0 || y < 0 || x + w > f.size[0] || y + h > f.size[1] {
            return None;
        }
        // `Frame` no se puede prestar mientras se lee con `cap`: se copia lo necesario.
        let frame = self.last.take()?;
        let got = self.cap.read_bands(&frame, &[(x, w)], y, h, |px, pitch| text_end(px, pitch, w as usize, h as usize));
        self.last = Some(frame);
        let (ex, cy, lh) = got??;
        Some(([edit[0] + ex as i32 + 1, edit[1] + cy as i32], lh as i32))
    }
}

/// Cursor creíble: dentro de la zona de texto y de la altura de una línea.
fn plausible(c: ([i32; 2], i32), edit: [i32; 4]) -> bool {
    let ([x, y], h) = c;
    h > 4 && h <= 48 && x >= edit[0] - 4 && x <= edit[0] + edit[2] + 4 && y >= edit[1] - 4 && y <= edit[1] + edit[3] + 4
}

/// Centro y altura del cursor de texto en píxeles de pantalla, y cómo se ha sabido. Por orden:
/// el cursor que da el patrón de texto, el final del texto escrito (casi siempre se escribe al
/// final) y el cursor del sistema. Cada uno solo vale si cae dentro de la zona de texto.
unsafe fn caret_of(w: &Watch, el: &IUIAutomationElement, edit: [i32; 4]) -> Option<(([i32; 2], i32), &'static str)> {
    let mid = |x: f64, y: f64, h: f64| ([x.round() as i32, (y + h / 2.0).round() as i32], h.round() as i32);
    unsafe {
        if let Ok(tp) = el.GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id) {
            let mut active = windows::core::BOOL(0);
            if let Ok(r) = tp.GetCaretRange(&mut active) {
                // Un rango vacío no siempre tiene rectángulo: se toma el carácter anterior y su
                // borde derecho.
                let direct = range_rects(&r).into_iter().find(|q| q[3] > 0.0).map(|q| mid(q[0], q[1], q[3]));
                let found = direct.filter(|c| plausible(*c, edit)).or_else(|| {
                    let prev = r.Clone().ok()?;
                    prev.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -1).ok()?;
                    range_rects(&prev).into_iter().rfind(|q| q[3] > 0.0).map(|q| mid(q[0] + q[2], q[1], q[3]))
                });
                if let Some(c) = found.filter(|c| plausible(*c, edit)) {
                    return Some((c, "cursor"));
                }
            }
        }
        // Discord no tiene el patrón de texto 2: la selección del patrón de texto es el cursor
        // (un rango vacío) o lo que tengas seleccionado.
        let tp = el.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId).ok();
        if let Some(sel) = tp.as_ref().and_then(|t| t.GetSelection().ok()) {
            if let Ok(r) = sel.GetElement(0) {
                let direct = range_rects(&r).into_iter().rfind(|q| q[2] > 0.0 && q[3] > 0.0).map(|q| mid(q[0] + q[2], q[1], q[3]));
                let found = direct.filter(|c| plausible(*c, edit)).or_else(|| {
                    let prev = r.Clone().ok()?;
                    prev.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -1).ok()?;
                    range_rects(&prev).into_iter().rfind(|q| q[3] > 0.0).map(|q| mid(q[0] + q[2], q[1], q[3]))
                });
                if let Some(c) = found.filter(|c| plausible(*c, edit)) {
                    return Some((c, "selección"));
                }
            }
        }
        // Los trozos de texto dentro del cuadro, con su posición: el final del último (el de más
        // abajo y, en esa línea, el de más a la derecha).
        if let Some(c) = last_text_end(w, el).map(|q| mid(q[0] + q[2], q[1], q[3])).filter(|c| plausible(*c, edit)) {
            return Some((c, "final del último trozo de texto"));
        }
        if let Some(tp) = tp {
            if let Ok(doc) = tp.DocumentRange() {
                // Rectángulos por línea: el borde derecho de la última es el final del texto.
                if let Some(c) = range_rects(&doc).into_iter().rfind(|q| q[2] > 0.0 && q[3] > 0.0).map(|q| mid(q[0] + q[2], q[1], q[3])).filter(|c| plausible(*c, edit)) {
                    return Some((c, "final del texto"));
                }
            }
        }
    }
    system_caret().filter(|c| plausible(*c, edit)).map(|c| (c, "sistema"))
}

/// El cursor del sistema que Chromium mueve con el de texto (para las lupas de Windows).
fn system_caret() -> Option<([i32; 2], i32)> {
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, GUITHREADINFO};
    unsafe {
        let fg = GetForegroundWindow();
        let tid = GetWindowThreadProcessId(fg, None);
        let mut gi = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        GetGUIThreadInfo(tid, &mut gi).ok()?;
        if gi.hwndCaret.0.is_null() || gi.rcCaret.bottom <= gi.rcCaret.top {
            return None;
        }
        let mut p = windows::Win32::Foundation::POINT { x: gi.rcCaret.left, y: gi.rcCaret.top };
        let _ = ClientToScreen(gi.hwndCaret, &mut p);
        let h = gi.rcCaret.bottom - gi.rcCaret.top;
        Some(([p.x, p.y + h / 2], h))
    }
}

fn window_pid(hwnd: isize) -> u32 {
    let mut pid = 0u32;
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(HWND(hwnd as *mut _), Some(&mut pid)) };
    pid
}

fn enter_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_RETURN};
    unsafe { (GetAsyncKeyState(VK_RETURN.0 as i32) as u16 & 0x8000) != 0 }
}

/// Caja del mensaje con el foco (o ninguna), para pintar su borde. Solo repinta si cambia.
fn set_box(shared: &SharedRef, b: Option<[i32; 4]>) {
    let mut rt = shared.rt();
    if rt.composer_box != b {
        rt.composer_box = b;
        drop(rt);
        shared.repaint();
    }
}

fn push(shared: &SharedRef, fx: Fx) {
    let mut rt = shared.rt();
    rt.composer_fx.retain(|f| f.at.elapsed().as_secs_f32() < f.life());
    if rt.composer_fx.len() < 24 {
        rt.composer_fx.push(fx);
    }
    drop(rt);
    shared.repaint();
}

/// Hilo que vigila el cuadro de mensaje mientras Discord está delante y hay algún efecto
/// activo.
pub fn spawn(shared: SharedRef) {
    let _ = std::thread::Builder::new().name("composer".into()).spawn(move || {
        // Solo depuración: HZ_COMPOSER_DEMO escribe y envía un mensaje de mentira en bucle
        // (cada 4 s), en un cuadro inventado abajo de Discord, para ver los efectos sin escribir.
        if cfg!(debug_assertions) && std::env::var_os("HZ_COMPOSER_DEMO").is_some() {
            demo(&shared);
            return;
        }
        // Al arrancar, a la vez que el otro lector de accesibilidad, la primera vez puede
        // fallar: se reintenta.
        let mut tries = 0;
        let mut w = loop {
            match Watch::new() {
                Ok(w) => break w,
                Err(e) => {
                    tries += 1;
                    if tries == 10 {
                        shared.log(format!("Efectos del cuadro de mensaje: la accesibilidad de Windows no responde ({e})"));
                    }
                    std::thread::sleep(Duration::from_secs(if tries < 10 { 1 } else { 30 }));
                }
            }
        };
        if tries > 0 {
            shared.log(format!("[composer] accesibilidad lista tras {tries} reintentos"));
        }
        let mut prev: Option<(usize, [i32; 4], Option<([i32; 2], i32)>)> = None;
        let mut enter_at: Option<Instant> = None;
        let mut seed = std::process::id();
        let mut told = false;
        let mut pixels: Option<Pixels> = None;
        // Solo depuración: HZ_COMPOSER_LOG apunta cada cambio de lo que se ve (sin el texto).
        let diag = cfg!(debug_assertions) && std::env::var_os("HZ_COMPOSER_LOG").is_some();
        let mut last_why = String::new();
        let mut last_gate = "?";
        loop {
            let on = {
                let c = shared.cfg();
                c.overlay.enabled && c.overlay.look.composer.active()
            };
            let d = shared.rt().discord;
            // El foco de verdad se comprueba en `read` (el elemento con el foco es de Discord).
            let gate = if !on {
                "efectos apagados"
            } else if !crate::theme::motion() {
                "animaciones de Windows apagadas"
            } else if !d.found || d.minimized {
                "Discord no está a la vista"
            } else {
                ""
            };
            if diag && gate != last_gate {
                last_gate = gate;
                shared.log(format!("[composer] espera: {gate}"));
            }
            if !gate.is_empty() {
                prev = None;
                pixels = None;
                set_box(&shared, None);
                std::thread::sleep(Duration::from_millis(300));
                continue;
            }
            if enter_down() {
                enter_at = Some(Instant::now());
            }
            let got = w.read(window_pid(d.hwnd));
            if diag && w.why != last_why {
                last_why = w.why.clone();
                shared.log(format!("[composer] {last_why}"));
            }
            match got {
                Some(s) => {
                    if !told {
                        told = true;
                        let caret = unsafe { caret_of(&w, &s.el, s.rect) }.map_or("por la imagen de Discord (la accesibilidad no da su posición)", |c| c.1);
                        shared.log(format!("Cuadro de mensaje: se lee por {}; cursor de texto: {caret}", w.how.unwrap_or("?")));
                    }
                    let same = prev.as_ref().is_some_and(|p| (p.1[0] - s.rect[0]).abs() < 4 && (p.1[1] + p.1[3] - s.rect[1] - s.rect[3]).abs() < 4);
                    let before = prev.as_ref().filter(|_| same);
                    let frame = w.box_of(d.hwnd, s.rect);
                    // Cursor creíble: dentro de la zona de texto y de la altura de una línea.
                    let sane = |c: Option<([i32; 2], i32)>| {
                        c.filter(|(p, h)| *h > 4 && *h <= 48 && p[0] >= s.rect[0] - 4 && p[0] <= s.rect[0] + s.rect[2] + 4 && p[1] >= s.rect[1] - 4 && p[1] <= s.rect[1] + s.rect[3] + 4)
                    };
                    let start = ([s.rect[0] + 2, s.rect[1] + s.rect[3] / 2], 20);
                    let mut caret = before.and_then(|p| p.2);
                    if let Some(&(len0, _, caret0)) = before {
                        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        if s.len > len0 {
                            let mut read = unsafe { caret_of(&w, &s.el, s.rect) };
                            if read.is_none() {
                                if pixels.is_none() {
                                    pixels = Pixels::new(d.hwnd);
                                }
                                read = pixels.as_mut().and_then(|p| p.caret(s.rect)).filter(|c| plausible(*c, s.rect)).map(|c| (c, "imagen"));
                            }
                            caret = read.map(|r| r.0).or(caret0);
                            let (c, h) = caret.unwrap_or(start);
                            if diag {
                                shared.log(format!("[composer] tecla: cursor leído {read:?}, usado {:?}, texto {:?}, caja {frame:?}, letras {}", (c, h), s.rect, s.len));
                                shared.log(format!("[composer]   {}", unsafe { explain(&w, &s.el) }));
                            }
                            push(&shared, Fx { kind: FxKind::Typed, caret: c, caret_h: h, rect: frame, at: Instant::now(), seed });
                        } else if s.len == 0 && len0 > 0 && enter_at.is_some_and(|t| t.elapsed() < Duration::from_millis(400)) {
                            // Vacío de golpe justo después de Intro: enviado. Sale del final de lo
                            // que había escrito.
                            let (c, h) = caret0.unwrap_or(start);
                            push(&shared, Fx { kind: FxKind::Sent, caret: c, caret_h: h, rect: frame, at: Instant::now(), seed });
                            caret = None;
                        } else if s.len != len0 {
                            caret = sane(w.caret(&s));
                        }
                    }
                    prev = Some((s.len, s.rect, caret));
                    set_box(&shared, Some(frame));
                }
                None => {
                    prev = None;
                    pixels = None;
                    set_box(&shared, None);
                }
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    });
}

fn demo(shared: &SharedRef) {
    let mut seed = 7u32;
    let mut watch = Watch::new().ok();
    loop {
        let d = shared.rt().discord;
        if !d.found {
            std::thread::sleep(Duration::from_millis(300));
            continue;
        }
        // El cuadro de mensaje de verdad (sin foco: el primero que haya), con su caja; si no
        // hay, uno inventado abajo de Discord.
        let real = watch.as_mut().and_then(|w| {
            let edit = w.edits(d.hwnd).into_iter().max_by_key(|r| r[1])?;
            Some((edit, w.box_of(d.hwnd, edit)))
        });
        shared.log(format!("[composer] demo: lector {}, zonas de texto {:?}, caja {:?}", watch.is_some(), watch.as_ref().map(|w| w.edits(d.hwnd)), real));
        if watch.is_none() {
            watch = Watch::new().ok();
        }
        let [x, y, wd, ht] = d.rect;
        let (edit, rect) = real.unwrap_or_else(|| {
            let r = [x + (wd as f32 * 0.25) as i32, y + ht - 52, (wd as f32 * 0.55) as i32, 22];
            (r, r)
        });
        let cy = edit[1] + edit[3] / 2;
        let start = Instant::now();
        let mut cx = edit[0];
        for _ in 0..24 {
            cx += 9;
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            push(shared, Fx { kind: FxKind::Typed, caret: [cx, cy], caret_h: 20, rect, at: Instant::now(), seed });
            std::thread::sleep(Duration::from_millis(110));
        }
        std::thread::sleep(Duration::from_millis(400));
        push(shared, Fx { kind: FxKind::Sent, caret: [cx, cy], caret_h: 20, rect, at: Instant::now(), seed });
        std::thread::sleep(Duration::from_millis(4000).saturating_sub(start.elapsed()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_characters_count() {
        assert_eq!(visible_len("\u{FEFF}\n"), 0);
        assert_eq!(visible_len("hola que"), 7);
        assert_eq!(visible_len("🪽 x"), 2);
    }

    #[test]
    fn the_box_takes_the_buttons_of_its_row() {
        // Medido en Discord: zona de texto, botón «+» a la izquierda, cinco botones a la derecha
        // y, más lejos, el del panel de tu cuenta (no es de la caja).
        let edit = [-1449, 1178, 971, 56];
        let mut buttons = vec![[-1574, 1190, 32, 32], [-1501, 1190, 32, 32]];
        buttons.extend([-478, -438, -398, -358, -318].map(|x| [x, 1190, 32, 32]));
        buttons.push([-1574, 1087, 32, 32]);
        // La caja de la captura va de -1513 a -273 (±1 px).
        assert_eq!(composer_box(edit, &buttons), [-1513, 1178, 1239, 56]);
        // Sin botones (p. ej. sin permiso para adjuntar): margen fijo.
        assert_eq!(composer_box(edit, &[]), [-1465, 1178, 1003, 56]);
    }

    #[test]
    fn the_end_of_the_text_is_found_in_the_picture() {
        // Fondo morado como el de Discord; dos líneas de «texto» blanco (un píxel de cada tres):
        // la última tinta de la segunda está en x=35.
        let (w, h) = (120usize, 56usize);
        let pitch = w * 4;
        let mut px = vec![0u8; pitch * h];
        for y in 0..h {
            for x in 0..w {
                let i = y * pitch + x * 4;
                px[i..i + 4].copy_from_slice(&[0x60, 0x2A, 0x3D, 255]);
            }
        }
        let mut ink = |x0: usize, x1: usize, y0: usize, y1: usize| {
            for y in y0..y1 {
                for x in (x0..x1).step_by(3) {
                    let i = y * pitch + x * 4;
                    px[i..i + 4].copy_from_slice(&[0xE1, 0xDE, 0xDB, 255]);
                }
            }
        };
        ink(2, 100, 8, 22);
        ink(2, 38, 30, 44);
        let (x, cy, lh) = text_end(&px, pitch, w, h).unwrap();
        assert_eq!(x, 36);
        assert!((30..44).contains(&cy), "{cy}");
        assert_eq!(lh, 14);
        // Vacío: nada.
        let blank = vec![0x40u8; pitch * h];
        assert_eq!(text_end(&blank, pitch, w, h), None);
    }

    #[test]
    fn particles_are_stable_and_spread() {
        assert_eq!(rnd(5, 3), rnd(5, 3));
        let v: Vec<f32> = (0..200).map(|i| rnd(42, i)).collect();
        assert!(v.iter().all(|x| (0.0..1.0).contains(x)));
        let mean = v.iter().sum::<f32>() / v.len() as f32;
        assert!((mean - 0.5).abs() < 0.08, "{mean}");
    }
}

#[cfg(test)]
mod probe {
    use super::*;

    /// Diagnóstico a mano (`cargo test -- --ignored caret_probe --nocapture`): qué devuelve el
    /// cuadro de mensaje de Discord (posiciones y longitudes, nunca el texto).
    #[test]
    #[ignore]
    fn caret_probe() {
        unsafe {
            let w = Watch::new().unwrap();
            let hwnd = crate::win::find_discord_hwnd().expect("Discord");
            let root = w.uia.ElementFromHandle(hwnd).unwrap();
            let all = root.FindAll(TreeScope_Descendants, &w.uia.CreateTrueCondition().unwrap()).unwrap();
            for i in 0..all.Length().unwrap() {
                let el = all.GetElement(i).unwrap();
                if el.CurrentControlType().unwrap_or_default() != UIA_EditControlTypeId {
                    continue;
                }
                let edit = rect_of(el.CurrentBoundingRectangle().unwrap()).unwrap_or_default();
                let len = el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).ok().and_then(|v| v.CurrentValue().ok()).map(|v| visible_len(&v.to_string()));
                println!("edit {edit:?} letras {len:?} foco {:?}", el.CurrentHasKeyboardFocus());
                if let Ok(tp) = el.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) {
                    let doc = tp.DocumentRange().unwrap();
                    println!("  documento: {:?}", range_rects(&doc));
                    if let Ok(sel) = tp.GetSelection() {
                        for k in 0..sel.Length().unwrap_or(0) {
                            println!("  selección {k}: {:?}", range_rects(&sel.GetElement(k).unwrap()));
                        }
                    }
                } else {
                    println!("  sin patrón de texto");
                }
                match el.GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id) {
                    Ok(tp) => {
                        let mut active = windows::core::BOOL(0);
                        match tp.GetCaretRange(&mut active) {
                            Ok(r) => {
                                println!("  cursor activo {}: {:?}", active.as_bool(), range_rects(&r));
                                let prev = r.Clone().unwrap();
                                let moved = prev.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -1);
                                println!("  carácter anterior ({moved:?}): {:?}", range_rects(&prev));
                            }
                            Err(e) => println!("  sin cursor: {e}"),
                        }
                    }
                    Err(e) => println!("  sin patrón de texto 2: {e}"),
                }
                println!("  caret_of: {:?}", caret_of(&w, &el, edit));
                let mut px = Pixels::new(hwnd.0 as isize).expect("captura");
                std::thread::sleep(Duration::from_millis(300));
                println!("  imagen: {:?}", px.caret(edit));
                println!("  último trozo: {:?}", last_text_end(&w, &el));
            }
        }
    }
}
