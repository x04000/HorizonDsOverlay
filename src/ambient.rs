//! Estela del ratón y ambiente (nieve o estrellas) sobre Discord. Todo se calcula a partir del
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
                for kind in [Ambient::Snow, Ambient::Stars] {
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
