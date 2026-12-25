//! Estela del ratón y ambiente (nieve, estrellas, luciérnagas o pétalos) sobre Discord. Todo se calcula a partir del
//! tiempo y del número de cada partícula: no se guarda estado entre imágenes.

use crate::config::{Ambient, CursorTrail};
use crate::marks::lerp_color;
use eframe::egui::{self, pos2, vec2, Color32, Pos2, Rect, Stroke};

/// Cuánto dura cada punto de la estela, en segundos.
pub const TRAIL_LIFE: f32 = 0.35;

/// Número pseudoaleatorio estable en [0, 1) para la partícula `i`.
fn rnd(i: u32, salt: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ salt.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

fn diamond(c: Pos2, r: f32) -> Vec<Pos2> {
    vec![c + vec2(0.0, -r), c + vec2(r, 0.0), c + vec2(0.0, r), c + vec2(-r, 0.0)]
}

/// Estela: `pts` son las últimas posiciones del ratón con su edad (la más reciente al final).
/// Devuelve si queda algo que pintar.
pub fn trail(painter: &egui::Painter, style: CursorTrail, pts: &[(Pos2, f32)], ends: [Color32; 2]) -> bool {
    let live: Vec<(Pos2, f32)> = pts.iter().copied().filter(|(_, a)| *a < TRAIL_LIFE).collect();
    if live.len() < 2 || style == CursorTrail::Off {
        return !live.is_empty();
    }
    match style {
        CursorTrail::Off => {}
        CursorTrail::Diamonds => {
            // Un rombo cada ~9 puntos de recorrido, para que no dependa de la velocidad.
            let mut since = 0.0;
            for w in live.windows(2) {
                let (a, b) = (w[0], w[1]);
                since += a.0.distance(b.0);
                if since < 9.0 {
                    continue;
                }
                since = 0.0;
                let k = 1.0 - b.1 / TRAIL_LIFE;
                let col = lerp_color(ends[0], ends[1], k).gamma_multiply(k * 0.9);
                painter.add(egui::Shape::convex_polygon(diamond(b.0, 1.2 + 2.8 * k), col, Stroke::NONE));
            }
        }
        CursorTrail::Comet => {
            // Tramos cada vez más gruesos y brillantes hacia el ratón.
            for w in live.windows(2) {
                let (a, b) = (w[0], w[1]);
                let k = 1.0 - b.1 / TRAIL_LIFE;
                let col = lerp_color(ends[1], ends[0], k).gamma_multiply(k * k);
                painter.line_segment([a.0, b.0], Stroke::new(0.5 + 3.5 * k, col));
            }
        }
    }
    true
}

/// Ambiente sobre `area` en el instante `time` (segundos). `amount` de 0,2 a 1.
pub fn ambient(painter: &egui::Painter, kind: Ambient, amount: f32, area: Rect, time: f64, ends: [Color32; 2]) {
    let n = (70.0 * amount.clamp(0.2, 1.0)) as u32;
    let (w, h) = (area.width().max(1.0), area.height().max(1.0));
    match kind {
        Ambient::Off => {}
        Ambient::Snow => {
            for i in 0..n {
                let depth = rnd(i, 1); // 0 lejos, 1 cerca: más grande, más rápido, más visible
                let speed = 14.0 + 34.0 * depth;
                let y = ((rnd(i, 2) * h) as f64 + time * speed as f64).rem_euclid(h as f64 + 10.0) as f32 - 5.0;
                let sway = (time as f32 * (0.4 + rnd(i, 3) * 0.6) + rnd(i, 4) * 6.28).sin() * (6.0 + 10.0 * depth);
                let x = (rnd(i, 5) * w + sway).rem_euclid(w);
                let r = 0.8 + 1.6 * depth;
                painter.circle_filled(pos2(area.left() + x, area.top() + y), r, Color32::from_white_alpha((40.0 + 90.0 * depth) as u8));
            }
        }
        Ambient::Stars => {
            for i in 0..n {
                // Suben muy despacio y titilan, cada una con su ritmo.
                let rise = 4.0 + 6.0 * rnd(i, 6);
                let y = ((rnd(i, 2) * h) as f64 - time * rise as f64).rem_euclid(h as f64) as f32;
                let x = rnd(i, 5) * w;
                let tw = 0.5 + 0.5 * (time as f32 * (0.8 + 1.4 * rnd(i, 7)) + rnd(i, 8) * 6.28).sin();
                let col = lerp_color(ends[0], ends[1], rnd(i, 9)).gamma_multiply(0.15 + 0.55 * tw * tw);
                let c = pos2(area.left() + x, area.top() + y);
                painter.add(egui::Shape::convex_polygon(diamond(c, 1.0 + 1.8 * tw * rnd(i, 10).max(0.4)), col, Stroke::NONE));
            }
        }
        Ambient::Fireflies => {
            // Menos y más grandes que las estrellas: cada una recorre una órbita lenta propia
            // y se enciende y apaga con su ritmo (un halo suave y un núcleo brillante).
            for i in 0..(n / 2).max(6) {
                let t = time as f32 * (0.05 + 0.08 * rnd(i, 11));
                let x = (rnd(i, 5) + 0.06 * (t * 6.28 + rnd(i, 12) * 6.28).sin()).rem_euclid(1.0) * w;
                let y = (rnd(i, 2) + 0.05 * (t * 4.4 + rnd(i, 13) * 6.28).cos()).rem_euclid(1.0) * h;
                let glow = (0.5 + 0.5 * (time as f32 * (0.5 + rnd(i, 14)) + rnd(i, 15) * 6.28).sin()).powf(2.0);
                let col = lerp_color(ends[0], ends[1], rnd(i, 9));
                let c = pos2(area.left() + x, area.top() + y);
                painter.circle_filled(c, 7.0, col.gamma_multiply(0.10 * glow));
                painter.circle_filled(c, 3.5, col.gamma_multiply(0.22 * glow));
                painter.circle_filled(c, 1.4, Color32::from_white_alpha((200.0 * glow) as u8));
            }
        }
        Ambient::Petals => {
            for i in 0..(n * 2 / 3).max(8) {
                let depth = rnd(i, 1);
                let speed = 18.0 + 30.0 * depth;
                let y = ((rnd(i, 2) * h) as f64 + time * speed as f64).rem_euclid(h as f64 + 16.0) as f32 - 8.0;
                let drift = (time as f32 * (0.3 + rnd(i, 3) * 0.5) + rnd(i, 4) * 6.28).sin() * (14.0 + 18.0 * depth);
                let x = (rnd(i, 5) * w + drift + time as f32 * 6.0).rem_euclid(w);
                // Un rombo alargado que gira: el ancho cambia con el giro, como un pétalo que da vueltas.
                let spin = time as f32 * (0.8 + 1.6 * rnd(i, 6)) + rnd(i, 7) * 6.28;
                let (len, wid) = (3.5 + 3.0 * depth, (1.2 + 1.8 * depth) * spin.cos().abs().max(0.25));
                let (s, c) = (spin * 0.5).sin_cos();
                let ctr = pos2(area.left() + x, area.top() + y);
                let along = vec2(c, s) * len;
                let across = vec2(-s, c) * wid;
                let col = lerp_color(ends[0], ends[1], rnd(i, 9)).gamma_multiply(0.35 + 0.45 * depth);
                painter.add(egui::Shape::convex_polygon(vec![ctr - along, ctr + across, ctr + along, ctr - across], col, Stroke::NONE));
            }
        }
    }
}

/// Brillo alrededor del avatar de quien habla: dos anillos que laten despacio con los colores
/// del tema, por fuera del anillo verde de Discord (que queda a la vista).
pub fn speak_glow(painter: &egui::Painter, center: Pos2, radius: f32, time: f64, ends: [Color32; 2]) {
    let beat = 0.5 + 0.5 * (time as f32 * 5.0).sin();
    for (k, alpha) in [(1.0f32, 0.55f32), (1.35, 0.22), (1.7, 0.10)] {
        let r = radius * (1.0 + 0.12 * k) + 2.0 * beat * k;
        let col = lerp_color(ends[0], ends[1], (k - 1.0) / 0.7).gamma_multiply(alpha * (0.6 + 0.4 * beat));
        painter.circle_stroke(center, r, Stroke::new(2.0, col));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn particles_stay_inside_their_area() {
        let ctx = egui::Context::default();
        let mut inside = true;
        let _ = ctx.run(Default::default(), |ctx| {
            let area = Rect::from_min_size(pos2(100.0, 50.0), vec2(300.0, 200.0));
            let layer = egui::LayerId::new(egui::Order::Background, egui::Id::new("t"));
            let painter = egui::Painter::new(ctx.clone(), layer, area);
            for t in [0.0, 3.7, 1000.0] {
                for kind in [Ambient::Snow, Ambient::Stars, Ambient::Fireflies, Ambient::Petals] {
                    ambient(&painter, kind, 1.0, area, t, [Color32::WHITE, Color32::WHITE]);
                }
            }
            for i in 0..70 {
                let y = ((rnd(i, 2) * 200.0) as f64 + 1000.0 * 40.0).rem_euclid(210.0) as f32 - 5.0;
                inside &= (-5.0..205.0).contains(&y);
            }
        });
        assert!(inside);
    }
}
