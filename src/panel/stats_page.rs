//! Página «Estadísticas»: tu actividad a partir de los mensajes que Discord guarda en su caché.
//!
//! Gráficas (una sola serie cada una, sin leyenda): barras finas con 2 px de hueco y punta
//! redondeada, eje y rejilla discretos, el valor de cada barra al pasar el ratón. Los rankings
//! van como filas con su número escrito (sirven de tabla).

use super::calls_page::{bar_row, stat_tile};
use super::Panel;
use crate::state::SharedRef;
use crate::theme::{self, card, muted, section, semibold, toggle_row, col_muted, col_text};
use eframe::egui::{self, pos2, vec2, Rect, Ui};

/// Gráfica de barras de una serie: `bars` = (etiqueta del tooltip, valor); `ticks` = (índice,
/// texto) que se escriben debajo.
fn bar_chart(ui: &mut Ui, id: &str, bars: &[(String, u32)], ticks: &[(usize, String)], height: f32) {
    let max = bars.iter().map(|b| b.1).max().unwrap_or(0).max(1) as f32;
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, height + 22.0), egui::Sense::hover());
    let plot = Rect::from_min_max(pos2(rect.left() + 34.0, rect.top() + 6.0), pos2(rect.right(), rect.top() + height));
    let p = ui.painter();
    // Rejilla discreta: base y la mitad, con su valor a la izquierda.
    for (k, v) in [(0.0, 0.0), (0.5, max / 2.0), (1.0, max)] {
        let y = plot.bottom() - plot.height() * k;
        p.line_segment([pos2(plot.left(), y), pos2(plot.right(), y)], egui::Stroke::new(1.0, theme::col_border().gamma_multiply(if k == 0.0 { 1.0 } else { 0.5 })));
        p.text(pos2(plot.left() - 6.0, y), egui::Align2::RIGHT_CENTER, format!("{:.0}", v), egui::FontId::proportional(11.0), col_muted());
    }
    let n = bars.len().max(1) as f32;
    let slot = plot.width() / n;
    let bw = (slot - 2.0).clamp(2.0, 22.0);
    let hover = ui.input(|i| i.pointer.hover_pos());
    for (i, (label, v)) in bars.iter().enumerate() {
        let x = plot.left() + slot * i as f32 + (slot - bw) / 2.0;
        let h = plot.height() * (*v as f32 / max);
        let col_rect = Rect::from_min_max(pos2(plot.left() + slot * i as f32, plot.top()), pos2(plot.left() + slot * (i as f32 + 1.0), plot.bottom()));
        let hot = hover.is_some_and(|h| col_rect.contains(h));
        if *v > 0 {
            let r = Rect::from_min_max(pos2(x, plot.bottom() - h.max(2.0)), pos2(x + bw, plot.bottom()));
            let round = egui::CornerRadius { nw: 4.min((bw / 2.0) as u8), ne: 4.min((bw / 2.0) as u8), sw: 0, se: 0 };
            p.rect_filled(r, round, if hot { theme::lerp(theme::accent(), theme::col_text(), 0.25) } else { theme::accent() });
        }
        if hot {
            // Zona de hover = toda la columna (más grande que la barra).
            egui::show_tooltip_at_pointer(ui.ctx(), ui.layer_id(), egui::Id::new((id, i)), |ui| {
                ui.label(egui::RichText::new(format!("{label}: {v}")).color(col_text()));
            });
        }
    }
    for (i, t) in ticks {
        let x = plot.left() + slot * (*i as f32 + 0.5);
        p.text(pos2(x, plot.bottom() + 12.0), egui::Align2::CENTER_CENTER, t, egui::FontId::proportional(11.0), col_muted());
    }
}

impl Panel {
    pub(super) fn stats_page(&mut self, ui: &mut Ui, shared: &SharedRef) {
        Self::header(ui, tr!("Estadísticas"), tr!("Tu actividad a partir de los mensajes que Discord guarda en tu PC. No se pide nada a Discord ni se envía nada."));
        let mut on = shared.cfg().stats.enabled;
        card(ui, "", |ui| {
            if toggle_row(ui, tr!("Contar mensajes"), tr!("Cuenta los mensajes nuevos de los canales que Discord carga (los que abres y los que te llegan). Los antiguos que aparecen al subir en un chat no cuentan."), &mut on) {
                shared.edit_cfg(|c| c.stats.enabled = on);
            }
        });
        let st = crate::activity::snapshot();
        let total_days: u32 = st.days.values().map(|d| d[0] + d[1]).sum();
        if total_days == 0 {
            ui.add_space(14.0);
            card(ui, "", |ui| {
                ui.label(semibold(tr!("Todavía no hay datos"), 15.0).color(col_text()));
                ui.label(muted(if on { tr!("Usa Discord con Horizon abierto: los mensajes que lleguen se irán contando aquí.") } else { tr!("Enciende «Contar mensajes» para empezar.") }));
            });
            return;
        }

        let today = chrono::Local::now().date_naive();
        let day_val = |d: chrono::NaiveDate| st.days.get(&d.format("%Y-%m-%d").to_string()).copied().unwrap_or([0, 0]);
        let last = |n: i64| (0..n).map(|k| day_val(today - chrono::Duration::days(k))).fold([0u32, 0u32], |a, d| [a[0] + d[0], a[1] + d[1]]);
        let (t, w) = (day_val(today), last(7));
        ui.add_space(14.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
            stat_tile(ui, tr!("Mensajes hoy"), &(t[0] + t[1]).to_string());
            stat_tile(ui, tr!("Mensajes, 7 días"), &(w[0] + w[1]).to_string());
            stat_tile(ui, tr!("Tuyos, 7 días"), &w[0].to_string());
        });

        ui.add_space(14.0);
        section(ui, tr!("Mensajes por día, últimos 30 días"), tr!("Tuyos y de los demás, en los canales que Discord cargó."));
        card(ui, "", |ui| {
            let bars: Vec<(String, u32)> = (0..30)
                .rev()
                .map(|k| {
                    let d = today - chrono::Duration::days(k);
                    let v = day_val(d);
                    (d.format("%d/%m").to_string(), v[0] + v[1])
                })
                .collect();
            let ticks: Vec<(usize, String)> = [0usize, 10, 20, 29].iter().map(|&i| (i, bars[i].0.clone())).collect();
            bar_chart(ui, "days", &bars, &ticks, 150.0);
        });

        if st.hours.iter().any(|h| *h > 0) {
            ui.add_space(14.0);
            section(ui, tr!("¿A qué hora escribes?"), tr!("Tus mensajes por hora del día, desde que se cuentan."));
            card(ui, "", |ui| {
                let bars: Vec<(String, u32)> = st.hours.iter().enumerate().map(|(h, v)| (format!("{h:02}:00"), *v)).collect();
                let ticks: Vec<(usize, String)> = [0usize, 6, 12, 18, 23].iter().map(|&h| (h, format!("{h:02}h"))).collect();
                bar_chart(ui, "hours", &bars, &ticks, 110.0);
            });
        }

        let mut guilds: Vec<(String, u32)> = st.guilds.values().filter(|g| !g.0.is_empty()).cloned().collect();
        guilds.sort_by(|a, b| b.1.cmp(&a.1));
        guilds.truncate(6);
        if !guilds.is_empty() {
            ui.add_space(14.0);
            section(ui, tr!("Servidores con más mensajes"), "");
            card(ui, "", |ui| {
                let max = guilds[0].1.max(1) as f32;
                for (name, n) in &guilds {
                    bar_row(ui, name, *n as f32 / max, &tr!("{} mensajes", n));
                }
            });
        }

        let mut people: Vec<(String, u32)> = st.people.values().cloned().collect();
        people.sort_by(|a, b| b.1.cmp(&a.1));
        people.truncate(6);
        if !people.is_empty() {
            ui.add_space(14.0);
            section(ui, tr!("Quién escribe más"), tr!("Personas con más mensajes en los canales que ves (sin bots ni tú)."));
            card(ui, "", |ui| {
                let max = people[0].1.max(1) as f32;
                for (name, n) in &people {
                    bar_row(ui, name, *n as f32 / max, &tr!("{} mensajes", n));
                }
            });
        }

        ui.add_space(10.0);
        if self.confirm_button(ui, "stats", tr!("Borrar las estadísticas")) {
            crate::activity::clear();
        }
    }
}
