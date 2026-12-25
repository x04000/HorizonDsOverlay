//! Página «Llamadas»: historial de canales de voz (con quién, cuándo y cuánto tiempo).

use super::Panel;
use crate::calls::{self, CallRecord};
use crate::state::SharedRef;
use crate::theme::{self, card, ic, muted, section, semibold, toggle_row, col_muted, col_text};
use eframe::egui::{self, vec2, RichText, Ui};
use std::collections::HashMap;
use std::time::Instant;

/// «1 h 05 min», «12 min», «40 s».
pub fn duration_text(secs: i64) -> String {
    let (h, m, s) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    if h > 0 {
        format!("{h} h {m:02} min")
    } else if m > 0 {
        format!("{m} min")
    } else {
        format!("{s} s")
    }
}

fn local(ts: i64) -> chrono::DateTime<chrono::Local> {
    chrono::DateTime::from_timestamp(ts, 0).unwrap_or_default().with_timezone(&chrono::Local)
}

/// Personas con más tiempo en llamada contigo: (nombre, segundos, llamadas).
pub fn top_people(records: &[CallRecord], n: usize) -> Vec<(String, i64, usize)> {
    let mut by: HashMap<u64, (String, i64, usize)> = HashMap::new();
    for r in records {
        for (id, name) in &r.people {
            let e = by.entry(*id).or_insert_with(|| (name.clone(), 0, 0));
            e.1 += r.secs();
            e.2 += 1;
        }
    }
    let mut v: Vec<_> = by.into_values().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v.truncate(n);
    v
}

impl Panel {
    pub(super) fn calls_page(&mut self, ui: &mut Ui, shared: &SharedRef) {
        Self::header(ui, tr!("Llamadas"), tr!("Con quién estuviste en cada canal de voz, cuándo y cuánto tiempo. Se guarda solo en tu PC."));
        let mut on = shared.cfg().calls.enabled;
        card(ui, "", |ui| {
            if toggle_row(ui, tr!("Guardar el historial de llamadas"), tr!("Usa lo mismo que el widget de voz, así que necesita la voz conectada. Las llamadas de menos de 15 segundos no se guardan."), &mut on) {
                shared.edit_cfg(|c| c.calls.enabled = on);
            }
        });
        let voice_on = shared.rt().voice_status == crate::state::ServiceStatus::On;
        if on && !voice_on {
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tr!("La voz no está conectada, así que Horizon no ve tus llamadas. Se conecta con tu aplicación de Discord.")).color(theme::col_warn()).size(13.0));
                if theme::secondary(ui, Some(ic::KEY), tr!("Ir a Aplicación de Discord")).clicked() {
                    self.go(super::Tab::App);
                }
            });
        }

        if let Some(c) = calls::current() {
            ui.add_space(14.0);
            section(ui, tr!("Ahora"), "");
            card(ui, "", |ui| {
                ui.horizontal(|ui| {
                    ui.label(theme::icon_text(ic::PHONE, &format!("{} · {}", c.channel, c.guild), 14.5, theme::col_ok()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(duration_text(c.secs())).color(col_text()));
                    });
                });
                if !c.people.is_empty() {
                    ui.label(muted(c.people.values().cloned().collect::<Vec<_>>().join(", ")).size(13.0));
                }
            });
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
        }

        let records = calls::load(300);
        if records.is_empty() {
            ui.add_space(14.0);
            card(ui, "", |ui| {
                ui.label(semibold(tr!("Todavía no hay llamadas guardadas"), 15.0).color(col_text()));
                ui.label(muted(tr!("Entra en un canal de voz con Discord abierto: al salir, la llamada aparece aquí.")));
            });
            return;
        }

        let week_ago = chrono::Utc::now().timestamp() - 7 * 86400;
        let week: Vec<&CallRecord> = records.iter().filter(|r| r.start >= week_ago).collect();
        let week_secs: i64 = week.iter().map(|r| r.secs()).sum();
        ui.add_space(14.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
            stat_tile(ui, tr!("En llamada, 7 días"), &duration_text(week_secs));
            stat_tile(ui, tr!("Llamadas, 7 días"), &week.len().to_string());
        });

        let top = top_people(&records, 5);
        if !top.is_empty() {
            ui.add_space(14.0);
            section(ui, tr!("Con quién más"), tr!("Tiempo total en el mismo canal que tú (de las llamadas guardadas)."));
            card(ui, "", |ui| {
                let max = top[0].1.max(1) as f32;
                for (name, secs, n) in &top {
                    bar_row(ui, name, *secs as f32 / max, &format!("{} · {}", duration_text(*secs), tr!("{} llamadas", n)));
                }
            });
        }

        ui.add_space(14.0);
        section(ui, tr!("Historial"), "");
        let mut last_day = String::new();
        card(ui, "", |ui| {
            for r in records.iter().take(120) {
                let start = local(r.start);
                let day = start.format("%d/%m/%Y").to_string();
                if day != last_day {
                    if !last_day.is_empty() {
                        ui.add_space(6.0);
                    }
                    ui.label(muted(&day).size(12.5));
                    last_day = day;
                }
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{}–{}", start.format("%H:%M"), local(r.end).format("%H:%M"))).color(col_muted()).size(13.0).monospace());
                    ui.label(RichText::new(format!("{} · {}", r.channel, r.guild)).color(col_text()).size(13.5));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(duration_text(r.secs())).color(col_text()).size(13.0));
                    });
                });
                if !r.people.is_empty() {
                    ui.label(muted(r.people.values().cloned().collect::<Vec<_>>().join(", ")).size(12.5));
                } else {
                    ui.label(muted(tr!("Solo tú")).size(12.5));
                }
            }
        });
        ui.add_space(10.0);
        if self.confirm_button(ui, "calls", tr!("Borrar el historial")) {
            calls::clear();
        }
    }

    /// Botón que pide un segundo clic en 4 s antes de borrar.
    pub(super) fn confirm_button(&mut self, ui: &mut Ui, key: &'static str, label: &str) -> bool {
        let armed = self.confirm_clear.is_some_and(|(k, t)| k == key && t.elapsed().as_secs() < 4);
        let text = if armed { tr!("Pulsa otra vez para borrar") } else { label };
        if theme::danger(ui, Some(ic::DELETE), text).clicked() {
            if armed {
                self.confirm_clear = None;
                return true;
            }
            self.confirm_clear = Some((key, Instant::now()));
        }
        if armed {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
        }
        false
    }
}

/// Número destacado con su etiqueta (para una cifra sola no hace falta gráfica).
pub fn stat_tile(ui: &mut Ui, label: &str, value: &str) {
    egui::Frame::new()
        .fill(theme::col_card())
        .stroke(egui::Stroke::new(1.0, theme::col_border()))
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_min_width(150.0);
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(muted(label).size(12.5));
                ui.label(semibold(value, 22.0).color(col_text()));
            });
        });
}

/// Fila de ranking: nombre, barra proporcional (una sola serie, color de acento) y el valor.
pub fn bar_row(ui: &mut Ui, name: &str, frac: f32, value: &str) {
    ui.horizontal(|ui| {
        let w = ui.available_width();
        let name_w = (w * 0.3).clamp(90.0, 200.0);
        let mut job = egui::text::LayoutJob::single_section(name.to_string(), egui::TextFormat::simple(egui::FontId::proportional(13.5), col_text()));
        job.wrap = egui::text::TextWrapping::truncate_at_width(name_w);
        let (r, _) = ui.allocate_exact_size(vec2(name_w, 20.0), egui::Sense::hover());
        let g = ui.fonts(|f| f.layout_job(job));
        ui.painter().galley(egui::pos2(r.left(), r.center().y - g.size().y / 2.0), g, col_text());
        let value_w = 150.0;
        let bar_w = (ui.available_width() - value_w - 8.0).max(40.0);
        let (bar, resp) = ui.allocate_exact_size(vec2(bar_w, 20.0), egui::Sense::hover());
        let track = egui::Rect::from_min_size(egui::pos2(bar.left(), bar.center().y - 4.0), vec2(bar.width(), 8.0));
        ui.painter().rect_filled(track, 4.0, theme::col_card_hi());
        let fill = egui::Rect::from_min_size(track.min, vec2((track.width() * frac.clamp(0.0, 1.0)).max(4.0), 8.0));
        ui.painter().rect_filled(fill, 4.0, theme::accent());
        resp.on_hover_text(format!("{name}: {value}"));
        ui.label(RichText::new(value).color(col_text()).size(13.0));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_durations() {
        assert_eq!(duration_text(40), "40 s");
        assert_eq!(duration_text(12 * 60 + 5), "12 min");
        assert_eq!(duration_text(3600 + 5 * 60), "1 h 05 min");
    }
}
