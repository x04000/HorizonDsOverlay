//! Textos del panel con los emojis a color, como en Discord.
//!
//! egui pinta los emojis de la fuente de Windows de un solo color. Aquí el texto se coloca como
//! siempre (con su corte, su resaltado y su «…»), el emoji de la fuente se deja transparente y
//! encima se pinta su dibujo de Twemoji en el mismo sitio.

use crate::avatars::{Avatars, Frame};
use eframe::egui::{self, text::LayoutJob, vec2, Color32, Rect, Response, Sense, Ui};
use std::sync::Mutex;

static IMAGES: Mutex<Option<Avatars>> = Mutex::new(None);

/// Se llama una vez al crear el panel.
pub fn init(rt: tokio::runtime::Handle) {
    *IMAGES.lock().unwrap_or_else(|e| e.into_inner()) = Some(Avatars::new(rt));
}

fn frame(ctx: &egui::Context, g: &str) -> Option<Frame> {
    IMAGES.lock().unwrap_or_else(|e| e.into_inner()).as_mut()?.frame(ctx, &crate::emoji::twemoji_url(g))
}

/// ¿Lleva algún emoji que pintar a color?
pub fn has_emoji(s: &str) -> bool {
    s.chars().any(|c| !c.is_ascii()) && crate::emoji::split(s).iter().any(|s| matches!(s, crate::emoji::Seg::Emoji(_)))
}

/// La misma maquetación con transparentes los emojis cuyo dibujo ya está (`ready`), y dónde
/// está cada uno (índice de carácter, cuántos caracteres ocupa, tamaño de letra). Los que no
/// tienen dibujo (♡, o mientras se descarga) se quedan con la letra de siempre.
fn transparent_emojis(job: &LayoutJob, ready: &mut dyn FnMut(&str) -> bool) -> (LayoutJob, Vec<(usize, usize, f32, String)>) {
    let mut out = LayoutJob { wrap: job.wrap.clone(), halign: job.halign, justify: job.justify, break_on_newline: job.break_on_newline, first_row_min_height: job.first_row_min_height, round_output_to_gui: job.round_output_to_gui, ..Default::default() };
    let mut spots = Vec::new();
    let mut chars_before = 0;
    for section in &job.sections {
        let text = &job.text[section.byte_range.clone()];
        for seg in crate::emoji::split(text) {
            match seg {
                crate::emoji::Seg::Text(t) => {
                    out.append(t, 0.0, section.format.clone());
                    chars_before += t.chars().count();
                }
                crate::emoji::Seg::Emoji(g) => {
                    let n = g.chars().count();
                    if ready(g) {
                        spots.push((chars_before, n, section.format.font_id.size, g.to_string()));
                        out.append(g, 0.0, egui::TextFormat { color: Color32::TRANSPARENT, ..section.format.clone() });
                    } else {
                        out.append(g, 0.0, section.format.clone());
                    }
                    chars_before += n;
                }
            }
        }
    }
    (out, spots)
}

/// Pinta una maquetación con los emojis a color. Sin emojis es un `label` normal.
pub fn job_label(ui: &mut Ui, job: LayoutJob) -> Response {
    if !has_emoji(&job.text) {
        return ui.label(job);
    }
    let ctx = ui.ctx().clone();
    let (job, spots) = transparent_emojis(&job, &mut |g| frame(&ctx, g).is_some());
    let galley = ui.fonts(|f| f.layout_job(job));
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::hover());
    paint_galley(ui, rect.min, galley, &spots);
    response
}

/// Pinta una maquetación en `pos` (esquina de arriba a la izquierda) y devuelve su tamaño.
pub fn paint_at(ui: &Ui, pos: egui::Pos2, job: LayoutJob) -> egui::Vec2 {
    let ctx = ui.ctx().clone();
    let (job, spots) = transparent_emojis(&job, &mut |g| frame(&ctx, g).is_some());
    let galley = ui.fonts(|f| f.layout_job(job));
    let size = galley.size();
    paint_galley(ui, pos, galley, &spots);
    size
}

/// Tamaño que ocupará la maquetación.
pub fn measure(ui: &Ui, job: LayoutJob) -> egui::Vec2 {
    ui.fonts(|f| f.layout_job(job)).size()
}

fn paint_galley(ui: &Ui, origin: egui::Pos2, galley: std::sync::Arc<egui::Galley>, spots: &[(usize, usize, f32, String)]) {
    // Si el texto se ha cortado con «…», los emojis de después no se pintan.
    let shown: usize = galley.rows.iter().map(|r| r.char_count_including_newline()).sum();
    ui.painter().galley(origin, galley.clone(), Color32::WHITE);
    let ctx = ui.ctx().clone();
    for (at, n, size, g) in spots {
        if at + n > shown {
            continue;
        }
        let a = galley.pos_from_ccursor(egui::text::CCursor::new(*at));
        let b = galley.pos_from_ccursor(egui::text::CCursor::new(at + n));
        let side = (size * 1.15).round();
        // En la misma fila se centra en el hueco; si el emoji abre fila nueva, al principio.
        let cx = if (a.center().y - b.center().y).abs() < 1.0 { (a.left() + b.left()) / 2.0 } else { a.left() + side / 2.0 };
        let center = origin + vec2(cx, a.center().y);
        if let Some(f) = frame(&ctx, g) {
            ui.painter().image(f.tex, Rect::from_center_size(center, vec2(side, side)), f.uv, Color32::WHITE);
        }
    }
}

/// Texto que puede ocupar varias filas, con los emojis a color.
pub fn text(ui: &mut Ui, text: &str, size: f32, color: Color32) -> Response {
    let mut job = LayoutJob::single_section(text.to_string(), egui::TextFormat::simple(egui::FontId::proportional(size), color));
    job.wrap.max_width = ui.available_width();
    job_label(ui, job)
}

/// Una línea de texto con los emojis a color, cortada con «…» si no cabe en `max_width`.
pub fn line(ui: &mut Ui, text: &str, font: egui::FontId, color: Color32, max_width: f32) -> Response {
    let mut job = LayoutJob::single_section(crate::theme::drawable(ui, text, font.size), egui::TextFormat::simple(font, color));
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_width);
    // `drawable` quita lo que la fuente no tiene; los emojis se dejan siempre.
    if has_emoji(text) {
        job = LayoutJob::single_section(text.to_string(), job.sections[0].format.clone());
        job.wrap = egui::text::TextWrapping::truncate_at_width(max_width);
    }
    job_label(ui, job)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emojis_become_transparent_in_place() {
        let job = LayoutJob::single_section("a 🪽 b".into(), egui::TextFormat::simple(egui::FontId::proportional(14.0), Color32::WHITE));
        let (out, spots) = transparent_emojis(&job, &mut |_| true);
        assert_eq!(out.text, "a 🪽 b");
        assert_eq!(spots.len(), 1);
        assert_eq!((spots[0].0, spots[0].1, spots[0].3.as_str()), (2, 1, "🪽"));
        assert_eq!(out.sections.iter().filter(|s| s.format.color == Color32::TRANSPARENT).count(), 1);
        assert!(!has_emoji("hola ñandú"));
        // Sin dibujo, el emoji se queda visible con la letra de siempre.
        let (out, spots) = transparent_emojis(&job, &mut |_| false);
        assert!(spots.is_empty());
        assert!(out.sections.iter().all(|s| s.format.color == Color32::WHITE));
        assert!(has_emoji("x04000 🪽"));
    }
}
