//! Página «Estadísticas»: tu actividad a partir de los mensajes que Discord guarda en su caché.
//!
//! Gráficas (una sola serie cada una, sin leyenda): barras finas con 2 px de hueco y punta
//! redondeada, eje y rejilla discretos, el valor de cada barra al pasar el ratón. Los rankings
//! van como filas con su número escrito (sirven de tabla).

use super::calls_page::bar_row;
use super::Panel;
use crate::state::SharedRef;
use crate::theme::{self, card, ic, muted, section, semibold, toggle_row, col_muted, col_text};
use eframe::egui::{self, pos2, vec2, Rect, Ui};
use chrono::{Datelike, NaiveDate, TimeZone};

/// «lunes, 21 dic» para una fecha.
fn day_text(d: NaiveDate) -> String {
    chrono::Local
        .from_local_datetime(&d.and_hms_opt(12, 0, 0).unwrap_or_default())
        .single()
        .map(crate::overlay::date_text)
        .unwrap_or_else(|| d.format("%d/%m").to_string())
}

/// Abreviatura del mes en el idioma elegido.
fn month_short(m0: u32) -> &'static str {
    const MONTHS: [&str; 12] = [
        trk!("mes:ene"),
        trk!("mes:feb"),
        trk!("mes:mar"),
        trk!("mes:abr"),
        trk!("mes:may"),
        trk!("mes:jun"),
        trk!("mes:jul"),
        trk!("mes:ago"),
        trk!("mes:sep"),
        trk!("mes:oct"),
        trk!("mes:nov"),
        trk!("mes:dic"),
    ];
    crate::i18n::tr(MONTHS[m0 as usize % 12]).trim_start_matches("mes:")
}

/// Niveles del mapa de calor: 0 sin mensajes, 1 a 4 por cuartiles de los días con mensajes.
pub fn heat_levels(values: &[u32]) -> Vec<u8> {
    let mut nz: Vec<u32> = values.iter().copied().filter(|v| *v > 0).collect();
    nz.sort_unstable();
    if nz.is_empty() {
        return vec![0; values.len()];
    }
    let q = |f: f32| nz[((nz.len() - 1) as f32 * f).round() as usize];
    let (a, b, c) = (q(0.25), q(0.5), q(0.75));
    values
        .iter()
        .map(|&v| match v {
            0 => 0,
            v if v <= a => 1,
            v if v <= b => 2,
            v if v <= c => 3,
            _ => 4,
        })
        .collect()
}

fn heat_color(level: u8) -> egui::Color32 {
    match level {
        0 => theme::col_border().gamma_multiply(0.55),
        l => theme::lerp(theme::col_card(), theme::accent(), [0.3, 0.52, 0.76, 1.0][usize::from(l.min(4)) - 1]),
    }
}

/// Mapa de calor del último año: una columna por semana (de lunes a domingo).
fn heatmap(ui: &mut Ui, days: &std::collections::BTreeMap<String, [u32; 2]>, today: NaiveDate) {
    let weeks = 53usize;
    let first = today - chrono::Duration::days(i64::from(today.weekday().num_days_from_monday())) - chrono::Duration::weeks(weeks as i64 - 1);
    let dates: Vec<NaiveDate> = (0..weeks * 7).map(|i| first + chrono::Duration::days(i as i64)).collect();
    let values: Vec<u32> = dates.iter().map(|d| if *d > today { 0 } else { days.get(&d.format("%Y-%m-%d").to_string()).map_or(0, |v| v[0] + v[1]) }).collect();
    let levels = heat_levels(&values);
    let gap = 3.0;
    let cell = ((ui.available_width() - gap * (weeks as f32 - 1.0)) / weeks as f32).clamp(6.0, 15.0);
    let top = 16.0;
    let (rect, _) = ui.allocate_exact_size(vec2(weeks as f32 * (cell + gap) - gap, top + 7.0 * (cell + gap)), egui::Sense::hover());
    let p = ui.painter();
    let hover = ui.input(|i| i.pointer.hover_pos());
    let mut last_month = None;
    for (i, d) in dates.iter().enumerate() {
        let (col, row) = (i / 7, i % 7);
        let x = rect.left() + col as f32 * (cell + gap);
        if row == 0 && last_month != Some(d.month0()) {
            // El mes se escribe encima de la primera semana que empieza en él.
            if last_month.is_some() || d.day() <= 7 {
                p.text(pos2(x, rect.top()), egui::Align2::LEFT_TOP, month_short(d.month0()), egui::FontId::proportional(11.0), col_muted());
            }
            last_month = Some(d.month0());
        }
        if *d > today {
            continue;
        }
        let r = Rect::from_min_size(pos2(x, rect.top() + top + row as f32 * (cell + gap)), vec2(cell, cell));
        p.rect_filled(r, 2.0, heat_color(levels[i]));
        if hover.is_some_and(|h| r.expand(gap / 2.0).contains(h)) {
            p.rect_stroke(r, 2.0, egui::Stroke::new(1.0, col_text()), egui::StrokeKind::Outside);
            egui::show_tooltip_at_pointer(ui.ctx(), ui.layer_id(), egui::Id::new(("heat", i)), |ui| {
                ui.label(egui::RichText::new(format!("{}: {}", day_text(*d), tr!("{} mensajes", values[i]))).color(col_text()));
            });
        }
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let total: u32 = values.iter().sum();
        ui.label(muted(tr!("{} mensajes en el último año", total)).size(12.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.label(muted(tr!("Más")).size(11.5));
            for l in (0..=4u8).rev() {
                let (r, _) = ui.allocate_exact_size(vec2(11.0, 11.0), egui::Sense::hover());
                ui.painter().rect_filled(r, 2.0, heat_color(l));
            }
            ui.label(muted(tr!("Menos")).size(11.5));
        });
    });
}

/// Tarjeta «Tu semana».
fn week_card(ui: &mut Ui, w: &crate::activity::Week, today: NaiveDate, today_msgs: u32) {
    egui::Frame::new()
        .fill(theme::accent_soft())
        .stroke(egui::Stroke::new(1.0, theme::accent().gamma_multiply(0.45)))
        .corner_radius(egui::CornerRadius::same(12))
        .inner_margin(egui::Margin::same(18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(semibold(tr!("Tu semana"), 19.0).color(col_text()));
                let from = today - chrono::Duration::days(6);
                ui.label(muted(format!("{} – {}", from.format("%d/%m"), today.format("%d/%m"))).size(12.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(muted(tr!("Hoy: {} mensajes", today_msgs)).size(12.5));
                });
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(28.0, 8.0);
                for (label, value) in [
                    (tr!("Mensajes"), w.msgs.to_string()),
                    (tr!("Tuyos"), w.mine.to_string()),
                    (tr!("En llamada"), crate::calls::duration_text(w.call_secs)),
                    (tr!("Llamadas"), w.calls.to_string()),
                ] {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(semibold(value, 26.0).color(col_text()));
                        ui.label(muted(label).size(12.5));
                    });
                }
            });
            let mut facts: Vec<(&str, String)> = Vec::new();
            if let Some((d, n)) = w.busiest {
                facts.push((ic::CALENDAR, tr!("Tu día más activo: {}, con {} mensajes", day_text(d), n).to_string()));
            }
            if let Some(h) = w.fav_hour {
                facts.push((ic::CLOCK, tr!("Tu hora favorita para escribir: las {}:00", format!("{h:02}")).to_string()));
            }
            if let Some((name, secs)) = &w.top_call {
                facts.push((ic::PHONE, tr!("Con quien más tiempo pasaste en llamada: {} ({})", name, crate::calls::duration_text(*secs)).to_string()));
            }
            if !facts.is_empty() {
                ui.add_space(10.0);
                for (glyph, text) in facts {
                    ui.horizontal(|ui| {
                        ui.label(theme::icon(glyph, 14.0).color(theme::accent()));
                        ui.label(egui::RichText::new(text).color(col_text()).size(13.5));
                    });
                }
            }
        });
}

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
        let t = day_val(today);
        ui.add_space(14.0);
        let week = crate::activity::week(&st, &crate::calls::load(500), today);
        week_card(ui, &week, today, t[0] + t[1]);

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

        ui.add_space(14.0);
        section(ui, tr!("Tu año en mensajes"), tr!("Cada cuadro es un día: cuanto más intenso, más mensajes. Pasa el ratón para ver el número."));
        card(ui, "", |ui| heatmap(ui, &st.days, today));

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

#[cfg(test)]
mod tests {
    use super::heat_levels;

    #[test]
    fn heat_levels_by_quartile() {
        assert_eq!(heat_levels(&[0, 0]), vec![0, 0]);
        assert_eq!(heat_levels(&[0, 1, 2, 3, 4, 100]), vec![0, 1, 1, 2, 3, 4]);
    }
}
