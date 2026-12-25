//! Secciones «Concentración» y «No molestar» (pestaña Overlay y widgets).

use super::Panel;
use crate::focus::Phase;
use crate::state::SharedRef;
use crate::theme::{self, card, ic, muted, section, semibold, toggle_row, col_muted, col_text};
use eframe::egui::{self, RichText, Ui};
use std::time::Duration;

/// Hora y minuto (minutos desde medianoche) con dos campos.
fn time_picker(ui: &mut Ui, minutes: &mut u16) -> bool {
    let (mut h, mut m) = (*minutes / 60, *minutes % 60);
    let a = ui.add(egui::DragValue::new(&mut h).range(0..=23).custom_formatter(|v, _| format!("{:02}", v as u16)));
    ui.label(RichText::new(":").color(col_text()));
    let b = ui.add(egui::DragValue::new(&mut m).range(0..=59).speed(0.5).custom_formatter(|v, _| format!("{:02}", v as u16)));
    let changed = a.changed() || b.changed();
    if changed {
        *minutes = h * 60 + m;
    }
    changed
}

fn fmt_left(d: Duration) -> String {
    let s = d.as_secs();
    format!("{:02}:{:02}", s / 60, s % 60)
}

impl Panel {
    pub(super) fn focus_settings(&mut self, ui: &mut Ui, shared: &SharedRef) {
        section(ui, tr!("Concentración"), tr!("Trabaja un rato sin interrupciones y luego descansa. Al acabar cada parte sale un aviso."));
        let f = shared.rt().focus.clone();
        let mut c = shared.cfg().focus.clone();
        let before = c.clone();
        card(ui, "", |ui| {
            ui.horizontal(|ui| {
                let (label, color) = match f.phase {
                    Phase::Idle => (tr!("Listo para empezar"), col_muted()),
                    Phase::Work => (tr!("Concentrándote"), theme::accent()),
                    Phase::Break => (tr!("Descanso"), theme::col_ok()),
                };
                ui.label(theme::icon(ic::TIMER, 20.0).color(color));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let time = if f.phase == Phase::Idle { format!("{:02}:00", c.work_min) } else { fmt_left(f.left() + Duration::from_millis(999)) };
                    ui.label(semibold(time, 26.0).color(col_text()));
                    let mut sub = label.to_string();
                    if f.paused() {
                        sub = format!("{sub} · {}", tr!("En pausa"));
                    }
                    if f.rounds > 0 {
                        sub = format!("{sub} · {}", tr!("{} rondas", f.rounds));
                    }
                    ui.label(muted(sub).size(12.5));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if f.phase != Phase::Idle && theme::secondary(ui, Some(ic::STOP), tr!("Parar")).clicked() {
                        crate::focus::stop(shared);
                    }
                    let (g, t) = match (f.phase, f.paused()) {
                        (Phase::Idle, _) => (ic::PLAY, tr!("Empezar")),
                        (_, true) => (ic::PLAY, tr!("Seguir")),
                        _ => (ic::PAUSE, tr!("Pausar")),
                    };
                    if theme::primary(ui, Some(g), t).clicked() {
                        crate::focus::start_or_pause(shared);
                    }
                });
            });
            if f.phase != Phase::Idle {
                ui.add(egui::ProgressBar::new(f.done()).desired_height(6.0).fill(if f.phase == Phase::Break { theme::col_ok() } else { theme::accent() }));
                if !f.paused() {
                    ui.ctx().request_repaint_after(Duration::from_millis(500));
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr!("Concentración")).color(col_text()));
                ui.add(egui::DragValue::new(&mut c.work_min).range(5..=120).suffix(" min"));
                ui.add_space(16.0);
                ui.label(RichText::new(tr!("Descanso")).color(col_text()));
                ui.add(egui::DragValue::new(&mut c.break_min).range(1..=60).suffix(" min"));
            });
            ui.separator();
            toggle_row(ui, tr!("Callar los avisos mientras te concentras"), tr!("Los avisos de Horizon esperan en el registro hasta el descanso."), &mut c.mute);
        });
        if c != before {
            shared.edit_cfg(|cfg| cfg.focus = c.clone());
        }
    }

    pub(super) fn dnd_settings(&mut self, ui: &mut Ui, shared: &SharedRef) {
        section(ui, tr!("No molestar"), tr!("Mientras está activo, los avisos de Horizon no salen encima de Discord. No cambia tu estado de Discord ni sus notificaciones."));
        let mut c = shared.cfg().dnd.clone();
        let before = c.clone();
        let now = shared.rt().dnd;
        card(ui, "", |ui| {
            ui.horizontal(|ui| {
                ui.label(theme::icon(ic::MOON, 16.0).color(if now.is_some() { theme::accent() } else { col_muted() }));
                match now {
                    Some(r) => ui.label(RichText::new(tr!("Activo ahora, {}", r.label())).color(col_text())),
                    None => ui.label(muted(tr!("Ahora mismo los avisos salen con normalidad."))),
                };
            });
            ui.separator();
            toggle_row(ui, tr!("Por horario"), tr!("Todos los días entre estas dos horas (puede pasar de medianoche)."), &mut c.scheduled);
            if c.scheduled {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr!("Desde")).color(col_text()));
                    time_picker(ui, &mut c.from);
                    ui.add_space(12.0);
                    ui.label(RichText::new(tr!("hasta")).color(col_text()));
                    time_picker(ui, &mut c.to);
                });
            }
            ui.separator();
            toggle_row(ui, tr!("Con pantalla completa"), tr!("Mientras un juego o un vídeo ocupa toda la pantalla, o Windows está en modo presentación."), &mut c.fullscreen);
            ui.separator();
            toggle_row(ui, tr!("Decir cuántos se callaron"), tr!("Al terminar, un aviso con el número de avisos que no salieron."), &mut c.summary);
        });
        if c != before {
            shared.edit_cfg(|cfg| cfg.dnd = c.clone());
        }
    }
}
