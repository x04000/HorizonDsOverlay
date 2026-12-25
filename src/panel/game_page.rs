//! Página «Juego simulado»: elegir un juego por su ID o su nombre y enseñarlo en el perfil.

use super::Panel;
use crate::config::{GameInfo, GameMode};
use crate::game::{self, Entry};
use crate::state::{ServiceStatus, SharedRef};
use crate::theme::{self, card, ic, muted, semibold, toggle_row, col_card_hi, col_err, col_muted, col_text};
use eframe::egui::{self, vec2, Color32, RichText, Ui};
use std::sync::{Arc, Mutex};

type Slot<T> = Arc<Mutex<Option<Result<T, String>>>>;

/// Lo que la página recuerda entre fotogramas.
#[derive(Default)]
pub(super) struct GameUi {
    id_input: String,
    query: String,
    /// Respuesta de «Buscar ID» (y si está en camino).
    lookup: Slot<GameInfo>,
    looking: bool,
    /// La lista de juegos de Discord (se pide la primera vez que se busca por nombre).
    catalog: Slot<Arc<Vec<Entry>>>,
    catalog_asked: bool,
    /// El icono de un juego elegido de la lista (que a menudo no lo trae).
    fill: Slot<GameInfo>,
}

const ICON: f32 = 32.0;

impl Panel {
    /// Icono del juego (o el mando mientras carga o si no tiene).
    fn game_icon(&mut self, ui: &mut Ui, g: &GameInfo, side: f32) {
        let (r, _) = ui.allocate_exact_size(vec2(side, side), egui::Sense::hover());
        let ctx = ui.ctx().clone();
        let frame = g.icon_url().filter(|_| ui.is_rect_visible(r)).and_then(|u| self.icons.frame(&ctx, &u));
        let radius = side * 0.22;
        match frame {
            Some(f) => {
                ui.painter().add(egui::epaint::RectShape::filled(r, radius, Color32::WHITE).with_texture(f.tex, f.uv));
            }
            None => {
                ui.painter().rect_filled(r, radius, col_card_hi());
                ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, ic::CONSOLE, theme::icon_font(side * 0.45), col_muted());
            }
        }
    }

    /// Una fila de juego con su botón de elegir. Devuelve si se pulsó.
    fn game_row(&mut self, ui: &mut Ui, g: &GameInfo, current: bool) -> bool {
        let mut picked = false;
        ui.horizontal(|ui| {
            self.game_icon(ui, g, ICON);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(semibold(&g.name, 13.5).color(col_text()));
                ui.label(muted(&g.id).size(11.5));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if current {
                    ui.label(muted(tr!("Elegido")));
                } else if theme::secondary(ui, Some(ic::PLAY), tr!("Usar")).clicked() {
                    picked = true;
                }
            });
        });
        picked
    }

    pub(super) fn game_page(&mut self, ui: &mut Ui, shared: &SharedRef) {
        Self::header(
            ui,
            tr!("Juego simulado"),
            tr!("Discord enseña en tu perfil «Jugando a …» con el juego que elijas, con su nombre y su icono, como si lo tuvieras abierto. No hace falta tu aplicación."),
        );
        let orig = shared.cfg().game.clone();
        let mut c = orig.clone();
        if let Some(Ok(g)) = self.game.fill.lock().unwrap().take() {
            for x in c.game.iter_mut().chain(c.recent.iter_mut()).filter(|x| x.id == g.id) {
                x.icon = g.icon.clone();
            }
        }
        let (status, err, exe) = {
            let rt = shared.rt();
            (rt.game, rt.game_error.clone(), rt.game_exe.clone())
        };

        // Estado y juego actual.
        card(ui, "", |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr!("Mostrar en mi perfil")).color(col_text()));
                theme::status_pill(ui, status);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_enabled_ui(c.game.is_some(), |ui| theme::toggle(ui, &mut c.enabled));
                });
            });
            ui.add_space(6.0);
            match c.game.clone() {
                Some(g) => {
                    ui.horizontal(|ui| {
                        self.game_icon(ui, &g, 48.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(muted(tr!("Jugando a")).size(12.0));
                            ui.label(semibold(&g.name, 16.0).color(col_text()));
                            ui.label(muted(tr!("ID {}", g.id)).size(11.5));
                        });
                    });
                }
                None => {
                    ui.label(muted(tr!("Todavía no has elegido ningún juego: búscalo abajo por su ID o por su nombre.")));
                }
            }
            ui.add_space(8.0);
            ui.label(RichText::new(tr!("Cómo llega a Discord")).color(col_text()));
            let mut i = match c.mode {
                GameMode::Presence => 0,
                GameMode::Detected => 1,
            };
            if theme::segmented(ui, &mut i, &[tr!("Solo en el perfil"), tr!("Detectado de verdad")]) {
                c.mode = if i == 0 { GameMode::Presence } else { GameMode::Detected };
            }
            match c.mode {
                GameMode::Presence => {
                    ui.label(muted(tr!("Por Rich Presence: sale «Jugando a …», pero Discord no lo cuenta como jugado (ni racha ni tiempo).")));
                }
                GameMode::Detected => {
                    ui.label(muted(tr!("Horizon abre un programa vacío, sin nada a la vista, con el nombre del ejecutable del juego. Discord lo detecta como el juego de verdad: cuenta para la racha y el tiempo jugado. Se cierra al apagarlo o al cerrar Horizon.")));
                    ui.label(RichText::new(tr!("Es engañar a la detección de Discord: para las misiones va contra sus normas, y el riesgo con tu cuenta es tuyo.")).color(theme::col_warn()).size(12.5));
                }
            }
            ui.add_space(4.0);
            if !err.is_empty() {
                ui.label(RichText::new(err).color(col_err()).size(13.0));
            } else if status == ServiceStatus::On && !exe.is_empty() {
                ui.label(muted(tr!("Abierto «{}»: Discord lo detecta en unos segundos.", exe)));
            } else if status == ServiceStatus::On {
                ui.label(muted(tr!("Tus amigos ya lo ven. Desaparece al apagarlo o al cerrar Horizon.")));
            }
            if c.mode == GameMode::Presence {
                toggle_row(ui, tr!("Mostrar el tiempo jugando"), tr!("Cuenta desde que lo activas o cambias de juego"), &mut c.show_elapsed);
            }
        });
        ui.add_space(12.0);

        ui.columns(2, |cols| {
            // Por ID.
            card(&mut cols[0], tr!("Por su ID"), |ui| {
                ui.label(muted(tr!("El ID de la aplicación del juego. Con el modo desarrollador de Discord: clic derecho en el juego de un perfil, «Copiar ID».")));
                ui.add_space(4.0);
                let mut go = false;
                ui.horizontal(|ui| {
                    let r = ui.add(egui::TextEdit::singleline(&mut self.game.id_input).hint_text(tr!("17 a 20 cifras")).desired_width(ui.available_width() - 110.0));
                    go |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let ok = game::looks_like_id(&self.game.id_input) && !self.game.looking;
                    go |= theme::primary_enabled(ui, ok, Some(ic::SEARCH), tr!("Buscar")).clicked();
                    go &= ok;
                });
                if go {
                    self.game.looking = true;
                    *self.game.lookup.lock().unwrap() = None;
                    let slot = self.game.lookup.clone();
                    let id = self.game.id_input.trim().to_string();
                    let ctx = ui.ctx().clone();
                    self.rt.spawn(async move {
                        let r = game::lookup(&id).await;
                        *slot.lock().unwrap() = Some(r);
                        ctx.request_repaint();
                    });
                }
                let result = self.game.lookup.lock().unwrap().clone();
                if result.is_some() {
                    self.game.looking = false;
                }
                ui.add_space(6.0);
                match result {
                    _ if self.game.looking => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(muted(tr!("Preguntando a Discord…")));
                        });
                    }
                    Some(Ok(g)) => {
                        let current = c.game.as_ref().is_some_and(|x| x.id == g.id);
                        if self.game_row(ui, &g, current) {
                            c.pick(g);
                            c.enabled = true;
                        }
                    }
                    Some(Err(e)) => {
                        ui.label(RichText::new(e).color(col_err()).size(13.0));
                    }
                    None if !self.game.id_input.trim().is_empty() && !game::looks_like_id(&self.game.id_input) => {
                        ui.label(muted(tr!("Un ID son 17 a 20 cifras, sin espacios.")));
                    }
                    None => {}
                }
            });

            // Por nombre.
            card(&mut cols[1], tr!("Por su nombre"), |ui| {
                ui.label(muted(tr!("Busca entre los juegos que Discord sabe detectar.")));
                ui.add_space(4.0);
                ui.add(egui::TextEdit::singleline(&mut self.game.query).hint_text(tr!("Nombre del juego")).desired_width(f32::INFINITY));
                let typed = self.game.query.trim().chars().count() >= 2;
                if typed && !self.game.catalog_asked {
                    self.game.catalog_asked = true;
                    let slot = self.game.catalog.clone();
                    let ctx = ui.ctx().clone();
                    self.rt.spawn(async move {
                        let r = game::catalog().await.map(Arc::new);
                        *slot.lock().unwrap() = Some(r);
                        ctx.request_repaint();
                    });
                }
                ui.add_space(6.0);
                let catalog = self.game.catalog.lock().unwrap().clone();
                match catalog {
                    _ if !typed => {
                        ui.label(muted(tr!("Escribe al menos dos letras.")));
                    }
                    None => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(muted(tr!("Bajando la lista de juegos de Discord (solo la primera vez)…")));
                        });
                    }
                    Some(Err(e)) => {
                        ui.label(RichText::new(e).color(col_err()).size(13.0));
                        if theme::secondary(ui, Some(ic::REFRESH), tr!("Reintentar")).clicked() {
                            *self.game.catalog.lock().unwrap() = None;
                            self.game.catalog_asked = false;
                        }
                    }
                    Some(Ok(list)) => {
                        let hits: Vec<GameInfo> = game::search(&list, &self.game.query, 6).into_iter().map(Entry::info).collect();
                        if hits.is_empty() {
                            ui.label(muted(tr!("Ningún juego con ese nombre. Prueba con otra palabra o con su ID.")));
                        }
                        for g in hits {
                            let current = c.game.as_ref().is_some_and(|x| x.id == g.id);
                            if self.game_row(ui, &g, current) {
                                if g.icon.is_empty() {
                                    let slot = self.game.fill.clone();
                                    let (id, ctx) = (g.id.clone(), ui.ctx().clone());
                                    self.rt.spawn(async move {
                                        *slot.lock().unwrap() = Some(game::lookup(&id).await);
                                        ctx.request_repaint();
                                    });
                                }
                                c.pick(g);
                                c.enabled = true;
                            }
                        }
                    }
                }
            });
        });

        // Recientes.
        if !c.recent.is_empty() {
            ui.add_space(12.0);
            card(ui, tr!("Recientes"), |ui| {
                let mut remove = None;
                let mut pick = None;
                for (i, g) in c.recent.clone().into_iter().enumerate() {
                    let current = c.game.as_ref().is_some_and(|x| x.id == g.id);
                    ui.horizontal(|ui| {
                        self.game_icon(ui, &g, ICON);
                        ui.label(semibold(&g.name, 13.5).color(col_text()));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if theme::icon_button(ui, ic::CLOSE, tr!("Quitar de recientes")).clicked() {
                                remove = Some(i);
                            }
                            if current {
                                ui.label(muted(tr!("Elegido")));
                            } else if theme::secondary(ui, Some(ic::PLAY), tr!("Usar")).clicked() {
                                pick = Some(g.clone());
                            }
                        });
                    });
                }
                if let Some(g) = pick {
                    c.pick(g);
                    c.enabled = true;
                }
                if let Some(i) = remove {
                    let gone = c.recent.remove(i);
                    if c.game.as_ref().is_some_and(|g| g.id == gone.id) {
                        c.game = None;
                        c.enabled = false;
                    }
                }
            });
        }
        ui.add_space(10.0);
        ui.label(muted(tr!("Ninguno de los dos modos toca Discord ni usa tu cuenta.")));

        if c != orig {
            shared.edit_cfg(|cfg| cfg.game = c);
        }
    }
}
