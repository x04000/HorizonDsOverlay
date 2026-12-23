//! AlwaysAnimate: descarga avatares, marcos de perfil e iconos de servidor del CDN público
//! de Discord y los pinta encima de la versión estática, en el mismo sitio y con la misma
//! forma. No toca el cliente: solo se dibuja por encima.
//!
//! Cada imagen (GIF, PNG o APNG) se sube a la GPU como una sola textura con todos los
//! fotogramas en rejilla; al pintar se elige el fotograma por tiempo.

use crate::gif::Anim;
use crate::uia::{deco_rect, AvatarSpot, Shape};
use eframe::egui::{self, epaint, pos2, vec2, Color32, Pos2, Rect};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Sheet {
    tex: egui::TextureHandle,
    cols: usize,
    n: usize,
    /// Tamaño de un fotograma dentro de la textura (en UV).
    cell: egui::Vec2,
    /// Fin acumulado de cada fotograma (ms).
    ends: Vec<u32>,
    used: Instant,
}

enum Entry {
    Loading,
    Failed(Instant),
    Ready(Sheet),
}

pub struct Avatars {
    rt: tokio::runtime::Handle,
    entries: HashMap<String, Entry>,
    inbox: Arc<Mutex<Vec<(String, Option<Anim>)>>>,
    clock: Instant,
    /// Descargas a la vez: el CDN corta la conexión si se le piden cientos de golpe.
    slots: Arc<tokio::sync::Semaphore>,
    /// Lado máximo de un fotograma (ver `MAX_FRAME_SIDE`).
    side: usize,
}

/// Imágenes en memoria como mucho; se descartan las que llevan más tiempo sin verse.
const MAX_SHEETS: usize = 96;
/// Lado máximo de un fotograma en la GPU. Los marcos llegan a 288 px y se pintan a ~40.
const MAX_FRAME_SIDE: usize = 128;

/// Un fotograma listo para pintar.
pub struct Frame {
    pub tex: egui::TextureId,
    pub uv: Rect,
    /// Cuánto falta para el siguiente fotograma (None si la imagen es fija).
    pub next_ms: Option<u64>,
}

impl Avatars {
    pub fn new(rt: tokio::runtime::Handle) -> Self {
        Self::with_side(rt, MAX_FRAME_SIDE)
    }

    /// Con otro lado máximo por fotograma: banners y efectos de perfil se pintan grandes.
    pub fn with_side(rt: tokio::runtime::Handle, side: usize) -> Self {
        Self { rt, entries: HashMap::new(), inbox: Arc::default(), clock: Instant::now(), slots: Arc::new(tokio::sync::Semaphore::new(6)), side }
    }

    fn fetch(&mut self, ctx: &egui::Context, url: String) {
        self.entries.insert(url.clone(), Entry::Loading);
        let inbox = self.inbox.clone();
        let slots = self.slots.clone();
        let ctx = ctx.clone();
        let side = self.side;
        self.rt.spawn(async move {
            let _slot = slots.acquire_owned().await;
            // `file:<ruta>`: una imagen del disco (el icono propio del botón de inicio).
            let bytes = match url.strip_prefix("file:") {
                Some(path) => std::fs::read(path).ok(),
                None => match crate::bot::http_client().get(&url).send().await {
                    Ok(r) if r.status().is_success() => r.bytes().await.ok().map(|b| b.to_vec()),
                    Ok(r) => {
                        if cfg!(debug_assertions) {
                            eprintln!("[avatars] HTTP {}", r.status());
                        }
                        None
                    }
                    Err(e) => {
                        if cfg!(debug_assertions) {
                            eprintln!("[avatars] error: {e}");
                        }
                        None
                    }
                },
            };
            let got = bytes.as_ref().map(|b| b.len());
            let anim = match bytes {
                Some(b) => tokio::task::spawn_blocking(move || crate::apng::decode_any(&b).map(|a| shrink(a, side))).await.ok().flatten(),
                None => None,
            };
            if cfg!(debug_assertions) && anim.is_none() {
                eprintln!("[avatars] sin imagen: {} bytes descargados", got.map_or("0".into(), |n| n.to_string()));
            }
            inbox.lock().unwrap().push((url, anim));
            ctx.request_repaint();
        });
    }

    /// Sube las imágenes ya decodificadas a la GPU y descarta las más viejas.
    fn collect(&mut self, ctx: &egui::Context) {
        let done: Vec<(String, Option<Anim>)> = std::mem::take(&mut *self.inbox.lock().unwrap());
        let max_side = ctx.input(|i| i.max_texture_side).min(8192);
        for (url, anim) in done {
            let entry = match anim.and_then(|a| sheet(ctx, &url, a, max_side)) {
                Some(s) => Entry::Ready(s),
                None => Entry::Failed(Instant::now()),
            };
            self.entries.insert(url, entry);
        }
        let ready = self.entries.values().filter(|e| matches!(e, Entry::Ready(_))).count();
        if ready > MAX_SHEETS {
            let mut by_age: Vec<(String, Instant)> =
                self.entries.iter().filter_map(|(k, e)| if let Entry::Ready(s) = e { Some((k.clone(), s.used)) } else { None }).collect();
            by_age.sort_by_key(|x| x.1);
            for (k, _) in by_age.into_iter().take(ready - MAX_SHEETS) {
                self.entries.remove(&k);
            }
        }
    }

    /// Fotograma actual de una imagen; si aún no está, la pide y devuelve None.
    pub fn frame(&mut self, ctx: &egui::Context, url: &str) -> Option<Frame> {
        // Solo en debug, para capturas: HZ_STILL=1 deja quietos los animados en su primer fotograma.
        static STILL: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let still = *STILL.get_or_init(|| cfg!(debug_assertions) && std::env::var_os("HZ_STILL").is_some());
        self.frame_at(ctx, url, still.then_some(0))
    }

    /// Fotograma de una imagen a `at_ms` milisegundos de su comienzo, sin repetirla (pasado el
    /// final se queda en el último); con None, en bucle con el reloj común.
    pub fn frame_at(&mut self, ctx: &egui::Context, url: &str, at_ms: Option<u64>) -> Option<Frame> {
        self.collect(ctx);
        let retry = match self.entries.get(url) {
            None => true,
            Some(Entry::Failed(t)) => t.elapsed() > Duration::from_secs(300),
            _ => false,
        };
        if retry {
            self.fetch(ctx, url.to_string());
            return None;
        }
        let Some(Entry::Ready(sheet)) = self.entries.get_mut(url) else { return None };
        sheet.used = Instant::now();
        let total = (*sheet.ends.last().unwrap_or(&1) as u64).max(1);
        let t = match at_ms {
            Some(ms) => ms.min(total - 1) as u32,
            None => (self.clock.elapsed().as_millis() as u64 % total) as u32,
        };
        let i = sheet.ends.iter().position(|&e| t < e).unwrap_or(0).min(sheet.n - 1);
        let (cx, cy) = ((i % sheet.cols) as f32, (i / sheet.cols) as f32);
        Some(Frame {
            tex: sheet.tex.id(),
            uv: Rect::from_min_size(pos2(cx * sheet.cell.x, cy * sheet.cell.y), sheet.cell),
            next_ms: (sheet.n > 1).then(|| (sheet.ends[i] - t) as u64),
        })
    }

    /// Pinta avatares y marcos. `to_rect` pasa de píxeles de pantalla a puntos del overlay.
    /// Devuelve cuándo hay que volver a pintar (siguiente cambio de fotograma).
    pub fn draw(&mut self, ctx: &egui::Context, spots: &[AvatarSpot], to_rect: &dyn Fn([i32; 4]) -> Rect, cursor: Pos2, speaking: &dyn Fn(u64) -> bool) -> Option<Duration> {
        self.collect(ctx);
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("avatars")));
        let mut next: Option<u64> = None;
        let mut soonest = |f: &Frame| {
            if let Some(ms) = f.next_ms {
                next = Some(next.map_or(ms, |n| n.min(ms)));
            }
        };
        for s in spots {
            let mut r = to_rect(s.rect);
            // Con el cursor encima Discord ya anima por su cuenta (y cambia el fondo de la
            // fila, o la forma del icono): se le deja hacer. Con marco, toda la fila cuenta.
            let busy = match &s.deco {
                Some(_) => {
                    let d = to_rect(deco_rect(s.rect));
                    Rect::from_min_max(d.min, pos2(d.left() + 240.0, d.bottom())).contains(cursor)
                }
                None => r.contains(cursor),
            };
            if busy {
                continue;
            }
            // Avatares pequeños: basta la versión de 64 px.
            let avatar = s.url.as_ref().map(|u| if r.width() <= 48.0 { u.replace("size=128", "size=64") } else { u.clone() });
            let a = avatar.as_deref().map(|u| self.frame(ctx, u));
            let d = s.deco.as_ref().map(|d| self.frame(ctx, &d.url));
            // Hasta que no esté todo no se pinta nada: mejor que medio avatar sin marco.
            if matches!(a, Some(None)) || matches!(d, Some(None)) {
                continue;
            }
            let (a, d) = (a.flatten(), d.flatten());
            let clip = s.clip.map(to_rect).unwrap_or(Rect::EVERYTHING);
            let p = painter.with_clip_rect(clip);
            // Quien habla en la lista de voz: Discord dibuja un anillo verde de 2 px y un hueco de
            // 1 px por dentro del avatar de 24 px. El animado se pinta en los 18 px de dentro y el
            // anillo que se ve es el de Discord.
            if s.speaker.is_some_and(|u| speaking(u)) {
                r = r.shrink(r.width() * 3.0 / 24.0);
            }
            let hole = s.cutout.map(|h| (pos2(r.left() + h.0 * r.width(), r.top() + h.1 * r.height()), h.2 * r.width() + 1.0));

            // Tapa el marco fijo de Discord (y su avatar) con el fondo, salvo el hueco del estado.
            if let Some((top, bottom)) = s.deco.as_ref().and_then(|d| d.cover) {
                let dr = to_rect(deco_rect(s.rect));
                let mut mesh = square_with_hole(dr, hole, Color32::WHITE, None);
                // Liso o degradado vertical: cada vértice con el color de su altura.
                for v in &mut mesh.vertices {
                    let t = ((v.pos.y - dr.top()) / dr.height()).clamp(0.0, 1.0);
                    let c = |i: usize| (top[i] as f32 + (bottom[i] as f32 - top[i] as f32) * t).round() as u8;
                    v.color = Color32::from_rgb(c(0), c(1), c(2));
                }
                p.add(egui::Shape::mesh(mesh));
            }
            if let Some(f) = &a {
                soonest(f);
                match (s.shape, hole) {
                    (Shape::Circle, Some((hc, hr))) => p.add(egui::Shape::mesh(circle_with_hole(r, f.uv, f.tex, hc, hr))),
                    (Shape::Circle, None) => p.add(epaint::RectShape::filled(r, r.width() / 2.0, Color32::WHITE).with_texture(f.tex, f.uv)),
                    (Shape::Squircle, _) => p.add(egui::Shape::mesh(squircle(r.expand(1.0), Color32::WHITE, Some((f.tex, f.uv))))),
                };
            }
            if let Some(f) = &d {
                soonest(f);
                let dr = to_rect(deco_rect(s.rect));
                p.add(egui::Shape::mesh(square_with_hole(dr, hole, Color32::WHITE, Some((f.tex, f.uv)))));
            }
        }
        next.map(|ms| Duration::from_millis(ms.clamp(10, 1000)))
    }
}

/// Reduce los fotogramas a `max` px de lado como mucho, a cualquier escala (no solo a la
/// mitad o a un tercio): cada píxel nuevo es la media, con alfa, de los que cubre.
fn shrink(a: Anim, max: usize) -> Anim {
    let side = a.w.max(a.h);
    if side <= max || max == 0 {
        return a;
    }
    let k = max as f32 / side as f32;
    let (w, h) = (((a.w as f32 * k).round() as usize).max(1), ((a.h as f32 * k).round() as usize).max(1));
    // Columnas y filas de origen que cubre cada píxel de destino.
    let span = |i: usize, out: usize, src: usize| {
        let lo = i * src / out;
        let hi = ((i + 1) * src).div_ceil(out).clamp(lo + 1, src);
        lo..hi
    };
    let cols: Vec<_> = (0..w).map(|x| span(x, w, a.w)).collect();
    let rows: Vec<_> = (0..h).map(|y| span(y, h, a.h)).collect();
    let frames = a
        .frames
        .iter()
        .map(|f| {
            let mut out = vec![0u8; w * h * 4];
            for (y, ry) in rows.iter().enumerate() {
                for (x, rx) in cols.iter().enumerate() {
                    let mut acc = [0u32; 4];
                    let mut n = 0u32;
                    for sy in ry.clone() {
                        for sx in rx.clone() {
                            let i = (sy * a.w + sx) * 4;
                            let al = f[i + 3] as u32;
                            for c in 0..3 {
                                acc[c] += f[i + c] as u32 * al;
                            }
                            acc[3] += al;
                            n += 1;
                        }
                    }
                    let o = (y * w + x) * 4;
                    if acc[3] > 0 {
                        for c in 0..3 {
                            out[o + c] = (acc[c] / acc[3]) as u8;
                        }
                    }
                    out[o + 3] = (acc[3] / n.max(1)) as u8;
                }
            }
            out
        })
        .collect();
    Anim { w, h, frames, delays: a.delays }
}

/// Coloca todos los fotogramas en una rejilla dentro de una sola textura.
fn sheet(ctx: &egui::Context, url: &str, mut a: Anim, max_side: usize) -> Option<Sheet> {
    // Si no caben, se descartan fotogramas alternos (sumando su duración al anterior).
    loop {
        let cols = (a.frames.len() as f32).sqrt().ceil() as usize;
        let rows = a.frames.len().div_ceil(cols);
        if cols * a.w <= max_side && rows * a.h <= max_side {
            break;
        }
        if a.frames.len() < 2 {
            return None;
        }
        let mut frames = Vec::new();
        let mut delays = Vec::new();
        for (i, f) in a.frames.into_iter().enumerate() {
            if i % 2 == 0 {
                frames.push(f);
                delays.push(a.delays[i]);
            } else if let Some(d) = delays.last_mut() {
                *d += a.delays[i];
            }
        }
        a.frames = frames;
        a.delays = delays;
    }
    let n = a.frames.len();
    let cols = (n as f32).sqrt().ceil() as usize;
    let rows = n.div_ceil(cols);
    let (w, h) = (cols * a.w, rows * a.h);
    let mut rgba = vec![0u8; w * h * 4];
    for (i, f) in a.frames.iter().enumerate() {
        let (ox, oy) = ((i % cols) * a.w, (i / cols) * a.h);
        for y in 0..a.h {
            let dst = ((oy + y) * w + ox) * 4;
            rgba[dst..dst + a.w * 4].copy_from_slice(&f[y * a.w * 4..(y + 1) * a.w * 4]);
        }
    }
    let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
    let tex = ctx.load_texture(format!("anim:{url}"), img, egui::TextureOptions::LINEAR);
    let mut acc = 0u32;
    let ends = a.delays.iter().map(|d| {
        acc += d;
        acc
    });
    Some(Sheet { tex, cols, n, cell: vec2(1.0 / cols as f32, 1.0 / rows as f32), ends: ends.collect(), used: Instant::now() })
}

/// Círculo texturizado con un hueco redondo (donde Discord dibuja el indicador de estado).
/// La malla es polar: el borde exterior queda liso y el hueco se recorta por celdas; lo
/// que asoma por sus bordes es el mismo avatar estático de debajo.
/// Exponente de la superelipse de los iconos de Discord (botón de inicio y servidores),
/// ajustado a sus píxeles: con un cuadrado de esquinas redondas asomaban sus esquinas.
pub const SQUIRCLE_N: f32 = 5.0;

/// Contorno de la superelipse de `r` agrandada `grow` puntos, cerrado (el último punto es el
/// primero) y en el sentido de las agujas del reloj en pantalla.
pub fn squircle_path(r: Rect, grow: f32) -> Vec<Pos2> {
    const STEPS: usize = 96;
    let (c, h) = (r.center(), r.width() / 2.0 + grow);
    let e = 2.0 / SQUIRCLE_N;
    let mut out: Vec<Pos2> = (0..=STEPS)
        .map(|i| {
            let a = i as f32 / STEPS as f32 * std::f32::consts::TAU;
            let (s, co) = a.sin_cos();
            c + vec2(co.signum() * co.abs().powf(e), s.signum() * s.abs().powf(e)) * h
        })
        .collect();
    out.dedup_by(|a, b| a.distance(*b) < 0.01);
    out
}

/// Superelipse |x|^n + |y|^n = 1 ocupando `r`, lisa o con textura, con medio píxel de borde
/// suave (las mallas de egui no se suavizan solas).
pub fn squircle(r: Rect, color: Color32, tex: Option<(egui::TextureId, Rect)>) -> epaint::Mesh {
    const STEPS: usize = 96;
    let mut mesh = match tex {
        Some((t, _)) => epaint::Mesh::with_texture(t),
        None => epaint::Mesh::default(),
    };
    let uv = tex.map(|t| t.1).unwrap_or(Rect::from_min_max(epaint::WHITE_UV, epaint::WHITE_UV));
    let to_uv = |p: Pos2| pos2(uv.left() + ((p.x - r.left()) / r.width()).clamp(0.0, 1.0) * uv.width(), uv.top() + ((p.y - r.top()) / r.height()).clamp(0.0, 1.0) * uv.height());
    let (c, h) = (r.center(), r.width() / 2.0);
    let e = 2.0 / SQUIRCLE_N;
    let edge = |i: usize, grow: f32| {
        let a = i as f32 / STEPS as f32 * std::f32::consts::TAU;
        let (s, co) = a.sin_cos();
        let d = vec2(co.signum() * co.abs().powf(e), s.signum() * s.abs().powf(e));
        c + d * (h + grow)
    };
    let clear = Color32::TRANSPARENT;
    mesh.vertices.push(epaint::Vertex { pos: c, uv: to_uv(c), color });
    for i in 0..STEPS {
        let (inner, outer) = (edge(i, -0.5), edge(i, 0.5));
        mesh.vertices.push(epaint::Vertex { pos: inner, uv: to_uv(inner), color });
        mesh.vertices.push(epaint::Vertex { pos: outer, uv: to_uv(outer), color: clear });
    }
    for i in 0..STEPS as u32 {
        let (a, b) = (1 + 2 * i, 1 + 2 * ((i + 1) % STEPS as u32));
        mesh.add_triangle(0, a, b);
        mesh.add_triangle(a, a + 1, b + 1);
        mesh.add_triangle(a, b + 1, b);
    }
    mesh
}

fn circle_with_hole(r: Rect, uv: Rect, tex: egui::TextureId, hc: Pos2, hr: f32) -> epaint::Mesh {
    const SECTORS: usize = 64;
    const RINGS: usize = 12;
    let c = r.center();
    let rad = r.width() / 2.0;
    let mut mesh = epaint::Mesh::with_texture(tex);
    let to_uv = |p: Pos2| pos2(uv.left() + (p.x - r.left()) / r.width() * uv.width(), uv.top() + (p.y - r.top()) / r.height() * uv.height());
    let point = |ring: usize, sector: usize| {
        let a = sector as f32 / SECTORS as f32 * std::f32::consts::TAU;
        let d = rad * ring as f32 / RINGS as f32;
        c + vec2(a.cos(), a.sin()) * d
    };
    for ring in 0..RINGS {
        for sector in 0..SECTORS {
            let quad = [point(ring, sector), point(ring + 1, sector), point(ring + 1, sector + 1), point(ring, sector + 1)];
            let mid = pos2(quad.iter().map(|p| p.x).sum::<f32>() / 4.0, quad.iter().map(|p| p.y).sum::<f32>() / 4.0);
            if mid.distance(hc) < hr {
                continue;
            }
            let base = mesh.vertices.len() as u32;
            for q in quad {
                mesh.vertices.push(epaint::Vertex { pos: q, uv: to_uv(q), color: Color32::WHITE });
            }
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base, base + 2, base + 3);
        }
    }
    mesh
}

/// Cuadrado (liso o con textura) con un hueco redondo de borde suave. La malla son rayos
/// desde el centro del hueco hasta el borde del cuadrado, incluidas sus cuatro esquinas, así
/// que ni el hueco ni las esquinas quedan dentados. Sin hueco, es un cuadrado normal.
fn square_with_hole(sq: Rect, hole: Option<(Pos2, f32)>, color: Color32, tex: Option<(egui::TextureId, Rect)>) -> epaint::Mesh {
    let mut mesh = match tex {
        Some((t, _)) => epaint::Mesh::with_texture(t),
        None => epaint::Mesh::default(),
    };
    let to_uv = |p: Pos2| match tex {
        Some((_, uv)) => pos2(uv.left() + (p.x - sq.left()) / sq.width() * uv.width(), uv.top() + (p.y - sq.top()) / sq.height() * uv.height()),
        None => epaint::WHITE_UV,
    };
    let Some((hc, hr)) = hole.filter(|(hc, _)| sq.contains(*hc)) else {
        let base = 0;
        for p in [sq.left_top(), sq.right_top(), sq.right_bottom(), sq.left_bottom()] {
            mesh.vertices.push(epaint::Vertex { pos: p, uv: to_uv(p), color });
        }
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base, base + 2, base + 3);
        return mesh;
    };
    use std::f32::consts::TAU;
    let mut angles: Vec<f32> = (0..72).map(|i| i as f32 / 72.0 * TAU).collect();
    for corner in [sq.left_top(), sq.right_top(), sq.right_bottom(), sq.left_bottom()] {
        let v = corner - hc;
        angles.push(v.y.atan2(v.x).rem_euclid(TAU));
    }
    angles.sort_by(|a, b| a.total_cmp(b));
    // Distancia desde el centro del hueco hasta el borde del cuadrado en una dirección.
    let reach = |d: egui::Vec2| {
        let tx = if d.x > 1e-6 { (sq.right() - hc.x) / d.x } else if d.x < -1e-6 { (sq.left() - hc.x) / d.x } else { f32::INFINITY };
        let ty = if d.y > 1e-6 { (sq.bottom() - hc.y) / d.y } else if d.y < -1e-6 { (sq.top() - hc.y) / d.y } else { f32::INFINITY };
        tx.min(ty)
    };
    let ring = |a: f32| {
        let d = vec2(a.cos(), a.sin());
        let out = reach(d);
        (hc + d * hr.min(out), hc + d * out)
    };
    for i in 0..angles.len() {
        let (a0, a1) = (angles[i], angles[(i + 1) % angles.len()]);
        let ((i0, o0), (i1, o1)) = (ring(a0), ring(a1));
        let base = mesh.vertices.len() as u32;
        for p in [i0, o0, o1, i1] {
            mesh.vertices.push(epaint::Vertex { pos: p, uv: to_uv(p), color });
        }
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base, base + 2, base + 3);
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrink_keeps_transparent_edges() {
        // 4x4: mitad izquierda roja opaca, mitad derecha transparente → 2x2.
        let mut f = vec![0u8; 4 * 4 * 4];
        for y in 0..4 {
            for x in 0..2 {
                let i = (y * 4 + x) * 4;
                f[i..i + 4].copy_from_slice(&[255, 0, 0, 255]);
            }
        }
        let a = shrink(Anim { w: 4, h: 4, frames: vec![f], delays: vec![100] }, 2);
        assert_eq!((a.w, a.h), (2, 2));
        assert_eq!(&a.frames[0][..4], &[255, 0, 0, 255]);
        assert_eq!(a.frames[0][7], 0);
    }

    #[test]
    fn hole_mesh_covers_square() {
        // Sin hueco: el área de la malla es la del cuadrado.
        let sq = Rect::from_min_size(pos2(0.0, 0.0), vec2(10.0, 10.0));
        let area = |m: &epaint::Mesh| {
            m.indices.chunks(3).map(|t| {
                let (a, b, c) = (m.vertices[t[0] as usize].pos, m.vertices[t[1] as usize].pos, m.vertices[t[2] as usize].pos);
                ((b - a).x * (c - a).y - (b - a).y * (c - a).x).abs() / 2.0
            }).sum::<f32>()
        };
        assert!((area(&square_with_hole(sq, None, Color32::WHITE, None)) - 100.0).abs() < 0.01);
        // Con hueco de radio 2 en el centro: 100 - pi·4 (el círculo es un polígono de 76 lados).
        let with = area(&square_with_hole(sq, Some((pos2(5.0, 5.0), 2.0)), Color32::WHITE, None));
        assert!((with - (100.0 - std::f32::consts::PI * 4.0)).abs() < 0.1, "{with}");
    }
}
