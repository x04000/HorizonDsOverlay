//! Para moverse por el panel: el buscador de ajustes (Ctrl+K), la guía de la primera vez y los
//! accesos rápidos de Inicio.

use super::{tab_info, Panel, Tab};
use crate::state::SharedRef;
use crate::theme::{self, ic, muted, semibold, col_muted, col_text};
use eframe::egui::{self, vec2, Key, RichText, Ui};

/// Estado del buscador.
#[derive(Default)]
pub struct Palette {
    pub open: bool,
    query: String,
    sel: usize,
    focus: bool,
    debug_done: bool,
}

/// A dónde lleva un resultado.
#[derive(Clone, Copy)]
enum Target {
    Tab(Tab),
    /// Pestaña Plugins con ese plugin abierto (id, nombre para el buscador de plugins).
    Plugin(&'static str, &'static str),
    /// Pestaña Mensajes: 0 menciones, 1 buscar.
    Messages(usize),
}

/// (nombre, palabras extra para encontrarlo, destino). Las palabras extra van en español e
/// inglés porque se buscan tal cual; el nombre se busca traducido.
fn index() -> Vec<(&'static str, &'static str, Target)> {
    use Target::{Messages, Plugin, Tab as T};
    let mut v: Vec<(&'static str, &'static str, Target)> = super::NAV.iter().flat_map(|(_, t)| t.iter()).map(|(tab, _, name, help)| (*name, *help, T(*tab))).collect();
    v.extend([
        (trk!("Canales ocultos"), "hidden channels showhiddenchannels", Plugin("hidden", trk!("Canales ocultos"))),
        (trk!("Voz al pasar por un servidor"), "voice peek hover server quien habla", Plugin("peek", trk!("Voz al pasar por un servidor"))),
        (trk!("Colores de rol en voz"), "role colors rolecoloreverywhere", Plugin("rolecolor", trk!("Colores de rol en voz"))),
        (trk!("Mensajes borrados y editados en el chat"), "messagelogger deleted edited borrado editado", Plugin("logger", trk!("Mensajes borrados y editados en el chat"))),
        (trk!("Animar siempre"), "alwaysanimate gif avatar animado", Plugin("animate", trk!("Animar siempre"))),
        (trk!("Tarjeta de usuario con Alt"), "user card alt perfil profile", Plugin("card", trk!("Tarjeta de usuario con Alt"))),
        (trk!("Herramientas de mensaje con Alt"), "translate copy raw traducir copiar", Plugin("tools", trk!("Herramientas de mensaje con Alt"))),
        (trk!("Narrador de voz"), "vcnarrator tts narrator voz", Plugin("narrator", trk!("Narrador de voz"))),
        (trk!("Volumen hasta 1000 %"), "volume booster volumen audio", Plugin("boost", trk!("Volumen hasta 1000 %"))),
        (trk!("Arreglo de enlaces"), "links fix twitter x embed enlaces", Plugin("links", trk!("Arreglo de enlaces"))),
        (trk!("Avisos por palabras"), "keywords mention notify palabras avisos notificacion", Plugin("words", trk!("Avisos por palabras"))),
        (trk!("Menciones"), "mentions inbox bandeja menciones respuestas replies ping arroba", Messages(0)),
        (trk!("Buscar mensajes"), "search messages find buscar mensaje encontrar historial", Messages(1)),
        (trk!("Concentración"), "focus pomodoro concentracion estudiar study trabajo", T(Tab::Overlay)),
        (trk!("No molestar"), "dnd do not disturb silencio silenciar quiet hours pantalla completa fullscreen", T(Tab::Overlay)),
        (trk!("Tu semana"), "weekly summary resumen semanal wrapped semana", T(Tab::Stats)),
        (trk!("Tu año en mensajes"), "heatmap heat map mapa de calor year ano", T(Tab::Stats)),
        (trk!("Cambiar solo según la hora"), "auto theme automatic night day noche dia automatico", T(Tab::Look)),
        (trk!("Fondo del panel"), "theme dark light claro oscuro oled negro tema", T(Tab::Look)),
        (trk!("Tema"), "accent color colores acento", T(Tab::Look)),
        (trk!("Marco"), "border borde glow marco", T(Tab::Look)),
        (trk!("Cursor en Discord"), "cursor raton mouse estela trail", T(Tab::Look)),
        (trk!("Partículas"), "snow nieve stars estrellas ambient particulas", T(Tab::Look)),
        (trk!("Quién habla, con brillo"), "speaking glow brillo habla voz", T(Tab::Look)),
        (trk!("Marca de Horizon"), "brand logo marca titulo", T(Tab::Look)),
        (trk!("Al escribir y enviar"), "typing send composer escribir enviar efectos", T(Tab::Look)),
        (trk!("Transiciones de canal"), "transition animacion canal", T(Tab::Look)),
        (trk!("Reloj"), "clock hora widget", T(Tab::Overlay)),
        (trk!("Hora en el mundo"), "world clock timezone zona horaria", T(Tab::Overlay)),
        (trk!("Lo que suena"), "music spotify now playing musica cancion", T(Tab::Overlay)),
        (trk!("CPU y RAM"), "system cpu ram memoria", T(Tab::Overlay)),
        (trk!("Temporizador"), "timer pomodoro", T(Tab::Overlay)),
        (trk!("Idioma del programa"), "language idioma english", T(Tab::Settings)),
        (trk!("Iniciar con Windows"), "startup autostart arranque", T(Tab::Settings)),
        (trk!("Buscar actualizaciones al abrir Horizon"), "update actualizar version", T(Tab::Settings)),
        (trk!("Recordatorios"), "remind reminder recordar", T(Tab::Utils)),
        (trk!("Traducción"), "translate traducir", T(Tab::Utils)),
        (trk!("Snippets"), "snippet texto rapido", T(Tab::Utils)),
    ]);
    v
}

/// Minúsculas y sin tildes.
fn fold(s: &str) -> String {
    crate::activity::fold(s)
}

/// Resultados para `query` (todas sus palabras tienen que salir), mejor puntuados primero.
fn search(query: &str) -> Vec<(&'static str, &'static str, Target)> {
    let words: Vec<String> = fold(query).split_whitespace().map(str::to_string).collect();
    let mut scored: Vec<(u8, (&'static str, &'static str, Target))> = index()
        .into_iter()
        .filter_map(|item| {
            let name = fold(&crate::i18n::tr(item.0));
            let hay = format!("{name} {} {} {}", fold(&crate::i18n::tr(item.1)), fold(item.1), fold(item.0));
            if !words.iter().all(|w| hay.contains(w.as_str())) {
                return None;
            }
            let first = words.first().map(String::as_str).unwrap_or("");
            let score = if name.starts_with(first) { 0 } else if name.contains(first) { 1 } else { 2 };
            Some((score, item))
        })
        .collect();
    scored.sort_by_key(|(s, _)| *s);
    let mut seen = std::collections::HashSet::new();
    scored.into_iter().map(|(_, i)| i).filter(|i| seen.insert(i.0)).take(8).collect()
}

impl Panel {
    /// Botón «Buscar» arriba de la barra lateral.
    pub(super) fn search_button(&mut self, ui: &mut Ui) {
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), egui::Sense::click());
        let p = ui.painter();
        p.rect(rect, 7.0, if resp.hovered() { theme::col_card_hi() } else { theme::col_card() }, egui::Stroke::new(1.0, theme::col_border()), egui::StrokeKind::Inside);
        p.text(rect.left_center() + vec2(12.0, 0.0), egui::Align2::LEFT_CENTER, ic::SEARCH, theme::icon_font(13.0), col_muted());
        p.text(rect.left_center() + vec2(34.0, 0.0), egui::Align2::LEFT_CENTER, tr!("Buscar ajustes"), egui::FontId::proportional(13.5), col_muted());
        p.text(rect.right_center() - vec2(10.0, 0.0), egui::Align2::RIGHT_CENTER, "Ctrl+K", egui::FontId::proportional(11.5), col_muted());
        if resp.has_focus() {
            theme::focus_ring(ui, rect, 7.0);
        }
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tr!("Buscar ajustes")));
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.open_palette();
        }
    }

    fn open_palette(&mut self) {
        self.palette.open = true;
        self.palette.query.clear();
        self.palette.sel = 0;
        self.palette.focus = true;
    }

    fn jump(&mut self, t: Target) {
        match t {
            Target::Tab(tab) => self.go(tab),
            Target::Messages(view) => {
                self.go(Tab::Messages);
                self.msg_view = view;
            }
            Target::Plugin(id, name) => {
                self.go(Tab::Plugins);
                self.plugin_search = crate::i18n::tr(name).to_string();
                self.plugin_filter = 0;
                self.plugin_open = Some(id);
            }
        }
        self.palette.open = false;
    }

    /// Ctrl+K y la ventana del buscador.
    pub(super) fn palette_ui(&mut self, ctx: &egui::Context) {
        // Solo depuración: HZ_PALETTE=<texto> abre el buscador con ese texto (capturas).
        if cfg!(debug_assertions) && !self.palette.debug_done {
            self.palette.debug_done = true;
            if let Ok(q) = std::env::var("HZ_PALETTE") {
                self.open_palette();
                self.palette.query = q;
            }
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, Key::K)) {
            if self.palette.open {
                self.palette.open = false;
            } else {
                self.open_palette();
            }
        }
        if !self.palette.open {
            return;
        }
        let results = search(&self.palette.query);
        let (up, down, enter, esc) = ctx.input_mut(|i| {
            (i.consume_key(egui::Modifiers::NONE, Key::ArrowUp), i.consume_key(egui::Modifiers::NONE, Key::ArrowDown), i.consume_key(egui::Modifiers::NONE, Key::Enter), i.consume_key(egui::Modifiers::NONE, Key::Escape))
        });
        if esc {
            self.palette.open = false;
            return;
        }
        if !results.is_empty() {
            if down {
                self.palette.sel = (self.palette.sel + 1) % results.len();
            }
            if up {
                self.palette.sel = (self.palette.sel + results.len() - 1) % results.len();
            }
            self.palette.sel = self.palette.sel.min(results.len() - 1);
            if enter {
                self.jump(results[self.palette.sel].2);
                return;
            }
        }
        // Velo detrás: un clic fuera cierra.
        let screen = ctx.screen_rect();
        let veil = egui::Area::new(egui::Id::new("palette-veil")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            let r = ui.allocate_rect(screen, egui::Sense::click());
            ui.painter().rect_filled(screen, 0.0, egui::Color32::from_black_alpha(120));
            r
        });
        let mut picked = None;
        let win = egui::Area::new(egui::Id::new("palette"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_TOP, vec2(0.0, 90.0))
            .show(ctx, |ui| {
                egui::Frame::new().fill(theme::col_card()).stroke(egui::Stroke::new(1.0, theme::col_border())).corner_radius(12).inner_margin(12).shadow(egui::epaint::Shadow { offset: [0, 8], blur: 24, spread: 0, color: egui::Color32::from_black_alpha(90) }).show(ui, |ui| {
                    ui.set_width(520.0);
                    let edit = ui.add(egui::TextEdit::singleline(&mut self.palette.query).hint_text(tr!("¿Qué buscas? Volumen, tema, isla, idioma…")).desired_width(f32::INFINITY).font(egui::FontId::proportional(16.0)));
                    if self.palette.focus {
                        edit.request_focus();
                        self.palette.focus = false;
                    }
                    if edit.changed() {
                        self.palette.sel = 0;
                    }
                    ui.add_space(6.0);
                    if results.is_empty() {
                        ui.label(muted(tr!("Nada coincide. Prueba con otra palabra, en español o en inglés.")));
                    }
                    for (i, (name, help, target)) in results.iter().enumerate() {
                        let tab = match target {
                            Target::Tab(t) => *t,
                            Target::Plugin(..) => Tab::Plugins,
                            Target::Messages(_) => Tab::Messages,
                        };
                        let (glyph, tab_name, _) = tab_info(tab);
                        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), egui::Sense::click());
                        let sel = i == self.palette.sel;
                        if sel || resp.hovered() {
                            ui.painter().rect_filled(rect, 7.0, if sel { theme::accent_soft() } else { theme::col_card_hi() });
                        }
                        let p = ui.painter();
                        p.text(rect.left_center() + vec2(14.0, 0.0), egui::Align2::LEFT_CENTER, glyph, theme::icon_font(15.0), if sel { theme::accent() } else { col_muted() });
                        p.text(rect.left_top() + vec2(42.0, 13.0), egui::Align2::LEFT_CENTER, crate::i18n::tr(name), egui::FontId::proportional(14.5), col_text());
                        let sub = if matches!(target, Target::Tab(t) if tab_info(*t).1 == *name) { crate::i18n::tr(help).to_string() } else { crate::i18n::tr(tab_name).to_string() };
                        p.text(rect.left_top() + vec2(42.0, 31.0), egui::Align2::LEFT_CENTER, sub, egui::FontId::proportional(12.0), col_muted());
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            picked = Some(*target);
                        }
                    }
                    ui.add_space(4.0);
                    ui.label(muted(tr!("↑ ↓ para moverte · Intro para ir · Esc para cerrar")).size(11.5));
                });
            });
        if let Some(t) = picked {
            self.jump(t);
        } else if veil.inner.clicked() && !win.response.rect.contains(ctx.input(|i| i.pointer.interact_pos()).unwrap_or_default()) {
            self.palette.open = false;
        }
    }

    /// Guía de la primera vez: cuatro pasos cortos, se puede saltar.
    pub(super) fn guide_ui(&mut self, ctx: &egui::Context, shared: &SharedRef) {
        if self.guide_step.is_none() && !shared.cfg().onboarded && !(cfg!(debug_assertions) && std::env::var_os("HZ_NO_GUIDE").is_some()) {
            self.guide_step = Some(0);
        }
        let Some(step) = self.guide_step else { return };
        const STEPS: usize = 4;
        let finish = |panel: &mut Panel| {
            panel.guide_step = None;
            shared.edit_cfg(|c| c.onboarded = true);
        };
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            finish(self);
            return;
        }
        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("guide-veil")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            ui.allocate_rect(screen, egui::Sense::click());
            ui.painter().rect_filled(screen, 0.0, egui::Color32::from_black_alpha(150));
        });
        let mut next: Option<Option<usize>> = None;
        egui::Area::new(egui::Id::new("guide")).order(egui::Order::Foreground).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
            egui::Frame::new().fill(theme::col_card()).stroke(egui::Stroke::new(1.0, theme::col_border())).corner_radius(14).inner_margin(24).show(ui, |ui| {
                ui.set_width(500.0);
                ui.horizontal(|ui| {
                    for i in 0..STEPS {
                        let (r, _) = ui.allocate_exact_size(vec2(if i == step { 22.0 } else { 8.0 }, 8.0), egui::Sense::hover());
                        ui.painter().rect_filled(r, 4.0, if i <= step { theme::accent() } else { theme::col_border() });
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(egui::Button::new(RichText::new(tr!("Saltar la guía")).color(col_muted()).size(13.0)).frame(false)).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            next = Some(None);
                        }
                    });
                });
                ui.add_space(14.0);
                let (title, body): (&str, &str) = match step {
                    0 => (tr!("Bienvenido a Horizon"), tr!("Horizon dibuja funciones extra encima de Discord sin tocar Discord: no cambia sus archivos, no lee su memoria ni usa tu cuenta. Este panel es donde se enciende y se ajusta todo.")),
                    1 => (tr!("El menú de la izquierda"), tr!("Actividad: lo que Horizon ha visto (mensajes borrados, amigos, llamadas, estadísticas). Personalizar: plugins, apariencia, widgets e isla. Herramientas: comandos, emojis y utilidades. Avanzado: tu aplicación de Discord y la detección. Pasa el ratón por una pestaña para ver qué hay dentro.")),
                    2 => (tr!("Atajos que conviene saber"), tr!("Ctrl+K busca cualquier ajuste. Ctrl+Shift+P abre o cierra este panel. Ctrl+Shift+O deja mover los widgets que hay encima de Discord. Horizon sigue en la bandeja, junto al reloj, aunque cierres esta ventana.")),
                    _ => (tr!("Elige cómo se ve el panel"), tr!("Puedes cambiarlo cuando quieras en Apariencia.")),
                };
                ui.label(semibold(title, 21.0).color(col_text()));
                ui.add_space(6.0);
                ui.label(RichText::new(body).color(col_text()).size(14.0));
                if step == STEPS - 1 {
                    ui.add_space(12.0);
                    let mut look = shared.cfg().overlay.look.panel;
                    ui.horizontal_wrapped(|ui| {
                        for t in crate::config::PanelTheme::ALL {
                            if ui.selectable_label(look == t, t.label()).clicked() {
                                look = t;
                            }
                        }
                    });
                    if look != shared.cfg().overlay.look.panel {
                        shared.edit_cfg(|c| c.overlay.look.panel = look);
                    }
                }
                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    if step > 0 && theme::secondary(ui, None, tr!("Atrás")).clicked() {
                        next = Some(Some(step - 1));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = if step + 1 == STEPS { tr!("Empezar") } else { tr!("Siguiente") };
                        if theme::primary(ui, None, label).clicked() {
                            next = Some(if step + 1 == STEPS { None } else { Some(step + 1) });
                        }
                    });
                });
            });
        });
        match next {
            Some(None) => finish(self),
            Some(Some(s)) => self.guide_step = Some(s),
            None => {}
        }
    }

    /// Tarjeta de Inicio con los interruptores de lo que más se usa.
    pub(super) fn quick_toggles(&mut self, ui: &mut Ui, shared: &SharedRef) {
        let cfg = shared.cfg().clone();
        type Flag = (&'static str, &'static str, bool, fn(&mut crate::config::Config, bool));
        let flags: [Flag; 10] = [
            (ic::MONITOR, trk!("Overlay sobre Discord"), cfg.overlay.enabled, |c, v| c.overlay.enabled = v),
            (ic::DELETE, trk!("Mensajes borrados en el chat"), cfg.overlay.deleted_markers, |c, v| c.overlay.deleted_markers = v),
            (ic::PERSON, trk!("Tarjeta de usuario con Alt"), cfg.overlay.user_cards, |c, v| c.overlay.user_cards = v),
            (ic::LOCK, trk!("Canales ocultos"), cfg.overlay.hidden_badge, |c, v| c.overlay.hidden_badge = v),
            (ic::VOLUME, trk!("Volumen hasta 1000 %"), cfg.boost.enabled, |c, v| c.boost.enabled = v),
            (ic::TAG, trk!("Avisos por palabras"), cfg.words.enabled, |c, v| c.words.enabled = v),
            (ic::PHONE, trk!("Historial de llamadas"), cfg.calls.enabled, |c, v| c.calls.enabled = v),
            (ic::CHART, trk!("Estadísticas"), cfg.stats.enabled, |c, v| c.stats.enabled = v),
            (ic::MESSAGE, trk!("Guardar menciones"), cfg.mentions.enabled, |c, v| c.mentions.enabled = v),
            (ic::MOON, trk!("No molestar por horario"), cfg.dnd.scheduled, |c, v| c.dnd.scheduled = v),
        ];
        let on_count = flags.iter().filter(|f| f.2).count();
        theme::card(ui, "", |ui| {
            ui.horizontal(|ui| {
                ui.label(semibold(tr!("Accesos rápidos"), 15.5).color(col_text()));
                ui.label(muted(tr!("{} de {} encendidos", on_count, flags.len())).size(12.5));
            });
            ui.add_space(6.0);
            let w = (ui.available_width() - 10.0) / 2.0;
            egui::Grid::new("quick").num_columns(2).spacing(vec2(10.0, 8.0)).show(ui, |ui| {
                for (i, (glyph, name, on, set)) in flags.iter().enumerate() {
                    ui.allocate_ui_with_layout(vec2(w, 34.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_width(w);
                        let mut v = *on;
                        ui.label(theme::icon(glyph, 15.0).color(if v { theme::accent() } else { col_muted() }));
                        ui.label(RichText::new(crate::i18n::tr(name)).color(col_text()).size(13.5));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if theme::toggle(ui, &mut v).changed() {
                                let set = *set;
                                shared.edit_cfg(move |c| set(c, v));
                            }
                        });
                    });
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_settings_by_spanish_or_english_words() {
        let names = |q: &str| search(q).into_iter().map(|r| r.0).collect::<Vec<_>>();
        assert_eq!(names("volumen").first(), Some(&"Volumen hasta 1000 %"));
        assert!(names("dark").contains(&"Fondo del panel"));
        assert!(names("spotify").contains(&"Lo que suena"));
        assert!(names("llamadas").contains(&"Llamadas"));
        assert!(names("zzzz").is_empty());
    }
}
