//! Página «Mensajes»: la bandeja de menciones y el buscador de mensajes de la caché de Discord.

use super::Panel;
use crate::inbox::{self, MentionKind};
use crate::state::SharedRef;
use crate::theme::{self, card, ic, muted, semibold, toggle_row, col_muted, col_text};
use crate::win;
use eframe::egui::{self, RichText, Ui};
use std::time::{Duration, Instant};

/// «hoy, 14:32», «ayer, 09:10» o «21/12/2026».
fn when_text(sent_at: &str) -> String {
    let Ok(t) = chrono::DateTime::parse_from_rfc3339(sent_at) else { return String::new() };
    let t = t.with_timezone(&chrono::Local);
    let today = chrono::Local::now().date_naive();
    let hm = t.format("%H:%M").to_string();
    if t.date_naive() == today {
        tr!("hoy, {}", hm).to_string()
    } else if t.date_naive() == today - chrono::Duration::days(1) {
        tr!("ayer, {}", hm).to_string()
    } else {
        t.format("%d/%m/%Y").to_string()
    }
}

/// Partes del texto que coinciden con las palabras buscadas (rangos de caracteres), sin
/// distinguir mayúsculas ni tildes.
pub fn matches(text: &str, words: &[String]) -> Vec<(usize, usize)> {
    // Cada carácter plegado recuerda de qué carácter del original sale.
    let mut folded: Vec<char> = Vec::new();
    let mut origin: Vec<usize> = Vec::new();
    for (i, c) in text.chars().enumerate() {
        for f in crate::activity::fold(&c.to_string()).chars() {
            folded.push(f);
            origin.push(i);
        }
    }
    let mut out: Vec<(usize, usize)> = Vec::new();
    for w in words {
        let w: Vec<char> = w.chars().collect();
        if w.is_empty() || w.len() > folded.len() {
            continue;
        }
        for start in 0..=folded.len() - w.len() {
            // Igual que el buscador: solo al principio de una palabra.
            let word_start = start == 0 || !folded[start - 1].is_alphanumeric();
            if word_start && folded[start..start + w.len()] == w[..] {
                out.push((origin[start], origin[start + w.len() - 1] + 1));
            }
        }
    }
    out.sort_unstable();
    // Junta los que se pisan.
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (a, b) in out {
        match merged.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => merged.push((a, b)),
        }
    }
    merged
}

/// El texto con las coincidencias resaltadas.
fn highlighted(text: &str, words: &[String], width: f32) -> egui::text::LayoutJob {
    let base = egui::TextFormat::simple(egui::FontId::proportional(13.5), col_text());
    let hot = egui::TextFormat { background: theme::accent().gamma_multiply(0.35), ..base.clone() };
    let chars: Vec<char> = text.chars().collect();
    let mut job = egui::text::LayoutJob::default();
    let mut at = 0;
    for (a, b) in matches(text, words) {
        if a > at {
            job.append(&chars[at..a].iter().collect::<String>(), 0.0, base.clone());
        }
        job.append(&chars[a..b].iter().collect::<String>(), 0.0, hot.clone());
        at = b;
    }
    if at < chars.len() {
        job.append(&chars[at..].iter().collect::<String>(), 0.0, base);
    }
    job.wrap = egui::text::TextWrapping { max_width: width, max_rows: 4, break_anywhere: false, overflow_character: Some('…') };
    job
}

/// Una fila de mensaje: quién, dónde, cuándo, el texto y «Abrir en Discord».
fn message_row(ui: &mut Ui, glyph: &str, author: &str, place: &str, sent_at: &str, text: egui::text::LayoutJob, link: &str, unread: bool) {
    ui.horizontal_top(|ui| {
        ui.label(theme::icon(glyph, 15.0).color(if unread { theme::accent() } else { col_muted() }));
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.horizontal(|ui| {
                ui.label(semibold(author, 14.0).color(col_text()));
                let mut job = egui::text::LayoutJob::single_section(place.to_string(), egui::TextFormat::simple(egui::FontId::proportional(12.5), col_muted()));
                job.wrap = egui::text::TextWrapping::truncate_at_width((ui.available_width() - 190.0).max(60.0));
                ui.label(job);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(egui::Button::new(theme::icon_text(ic::OPEN, tr!("Abrir en Discord"), 12.5, col_text())).small())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        win::open_url(link);
                    }
                    ui.label(muted(when_text(sent_at)).size(12.0));
                    if unread {
                        ui.label(RichText::new(tr!("Nueva")).color(theme::accent()).size(12.0));
                    }
                });
            });
            ui.label(text);
        });
    });
}

impl Panel {
    pub(super) fn messages_page(&mut self, ui: &mut Ui, shared: &SharedRef) {
        // Solo depuración: HZ_MSG_SEARCH=<texto> abre el buscador con ese texto (capturas).
        static DEBUG_SEARCH: std::sync::Once = std::sync::Once::new();
        if cfg!(debug_assertions) {
            DEBUG_SEARCH.call_once(|| {
                if let Ok(q) = std::env::var("HZ_MSG_SEARCH") {
                    self.msg_view = 1;
                    self.msg_query[0] = q;
                }
            });
        }
        Self::header(ui, tr!("Mensajes"), tr!("Tus menciones y un buscador para lo que Discord tiene guardado en tu PC. No se pide nada a Discord."));
        // Al entrar, lo nuevo se marca como leído, pero se sigue viendo como «Nueva» hasta salir.
        if self.msg_unread.is_none() {
            self.msg_unread = Some(inbox::mentions().iter().filter(|m| !m.read).map(|m| (m.channel_id, m.message_id)).collect());
            inbox::mark_all_read();
        }
        let fresh = self.msg_unread.as_ref().map_or(0, |s| s.len());
        let first = if fresh > 0 { tr!("Menciones ({} nuevas)", fresh).to_string() } else { tr!("Menciones").to_string() };
        theme::segmented(ui, &mut self.msg_view, &[&first, tr!("Buscar")]);
        ui.add_space(12.0);
        if self.msg_view == 0 {
            self.mentions_view(ui, shared);
        } else {
            self.search_view(ui);
        }
    }

    fn mentions_view(&mut self, ui: &mut Ui, shared: &SharedRef) {
        let mut c = shared.cfg().mentions.clone();
        let before = c.clone();
        card(ui, "", |ui| {
            toggle_row(ui, tr!("Guardar menciones"), tr!("Cuando alguien te menciona o responde a un mensaje tuyo en un canal que Discord carga."), &mut c.enabled);
            if c.enabled {
                ui.separator();
                toggle_row(ui, tr!("Avisar encima de Discord"), tr!("Un aviso con quién y dónde, solo si el mensaje es de hace menos de 10 minutos."), &mut c.notify);
                ui.separator();
                toggle_row(ui, tr!("Contar @everyone y @here"), tr!("Los avisos a todo el servidor también entran en la bandeja."), &mut c.everyone);
            }
        });
        if c != before {
            shared.edit_cfg(|cfg| cfg.mentions = c.clone());
        }
        ui.add_space(14.0);
        let list = inbox::mentions();
        if list.is_empty() {
            card(ui, "", |ui| {
                ui.label(semibold(tr!("Todavía no hay menciones"), 15.0).color(col_text()));
                ui.label(muted(if c.enabled {
                    tr!("Cuando alguien te mencione o responda a un mensaje tuyo en un canal que Discord cargue, saldrá aquí.")
                } else {
                    tr!("Enciende «Guardar menciones» para empezar.")
                }));
            });
            return;
        }
        let unread = self.msg_unread.clone().unwrap_or_default();
        let w = ui.available_width() - 60.0;
        card(ui, "", |ui| {
            for (i, m) in list.iter().take(100).enumerate() {
                if i > 0 {
                    ui.separator();
                }
                let glyph = match m.kind {
                    MentionKind::Reply => ic::HISTORY,
                    MentionKind::Everyone => ic::PEOPLE,
                    MentionKind::Mention => ic::MESSAGE,
                };
                let text = if m.content.trim().is_empty() { tr!("(sin texto)").to_string() } else { m.content.clone() };
                message_row(ui, glyph, &m.author, &m.place, &m.sent_at, highlighted(&text, &[], w), &m.link(), unread.contains(&(m.channel_id, m.message_id)));
            }
        });
        ui.add_space(10.0);
        if self.confirm_button(ui, "mentions", tr!("Vaciar la bandeja")) {
            inbox::clear_mentions();
            self.msg_unread = Some(Default::default());
        }
    }

    fn search_view(&mut self, ui: &mut Ui) {
        card(ui, "", |ui| {
            ui.horizontal(|ui| {
                ui.label(theme::icon(ic::SEARCH, 16.0).color(col_muted()));
                ui.add(egui::TextEdit::singleline(&mut self.msg_query[0]).hint_text(tr!("Palabras que salen en el mensaje")).desired_width(ui.available_width()));
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let half = (ui.available_width() - 12.0) / 2.0;
                ui.add(egui::TextEdit::singleline(&mut self.msg_query[1]).hint_text(tr!("De (persona)")).desired_width(half));
                ui.add(egui::TextEdit::singleline(&mut self.msg_query[2]).hint_text(tr!("En (canal o servidor)")).desired_width(half));
            });
        });
        // Se busca al escribir, y se repite cada pocos segundos por si llegan mensajes.
        let stale = self.msg_cache.as_ref().is_none_or(|(q, at, ..)| *q != self.msg_query || at.elapsed() > Duration::from_secs(4));
        if stale {
            let (hits, n, total) = inbox::search(&self.msg_query[0], &self.msg_query[1], &self.msg_query[2], 60);
            self.msg_cache = Some((self.msg_query.clone(), Instant::now(), hits, n, total));
        }
        ui.ctx().request_repaint_after(Duration::from_secs(4));
        let Some((_, _, hits, n, total)) = &self.msg_cache else { return };
        ui.add_space(10.0);
        let empty_query = self.msg_query.iter().all(|q| q.trim().is_empty());
        if empty_query {
            card(ui, "", |ui| {
                ui.label(semibold(tr!("Hay {} mensajes para buscar", total), 15.0).color(col_text()));
                ui.label(muted(tr!("Solo están los que Discord guarda en tu PC: sobre todo los canales y DMs que has abierto hace poco. Escribe arriba para buscar.")));
            });
            return;
        }
        ui.label(muted(if *n > hits.len() { tr!("{} resultados (se enseñan los {} más nuevos)", n, hits.len()).to_string() } else { tr!("{} resultados", n).to_string() }));
        ui.add_space(6.0);
        if hits.is_empty() {
            card(ui, "", |ui| {
                ui.label(semibold(tr!("Ningún mensaje coincide"), 15.0).color(col_text()));
                ui.label(muted(tr!("Prueba con menos palabras, o quita el filtro de persona o de canal.")));
            });
            return;
        }
        let words: Vec<String> = crate::activity::fold(&self.msg_query[0]).split_whitespace().map(str::to_owned).collect();
        let w = ui.available_width() - 60.0;
        card(ui, "", |ui| {
            for (i, m) in hits.iter().enumerate() {
                if i > 0 {
                    ui.separator();
                }
                let text = if m.content.trim().is_empty() { tr!("(sin texto)").to_string() } else { m.content.clone() };
                message_row(ui, ic::MESSAGE, &m.author, &m.place, &m.sent_at, highlighted(&text, &words, w), &m.link(), false);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn highlights_without_accents_or_case() {
        assert_eq!(matches("Mañana CANCIÓN y canción", &["cancion".into()]), vec![(7, 14), (17, 24)]);
        assert_eq!(matches("hola", &["xyz".into()]), vec![]);
        assert_eq!(matches("abc abcd", &["abc".into(), "c a".into()]), vec![(0, 3), (4, 7)]);
        assert_eq!(matches("scholar hola", &["hola".into()]), vec![(8, 12)]);
    }
}
