//! Capa transparente por encima de la ventana de Discord. Normalmente deja pasar
//! los clics (no estorba); con Ctrl+Shift+O pasa a modo edición para mover
//! widgets, escribir notas o pegar snippets.

use crate::state::{ServiceStatus, SharedRef, ToastKind};
use crate::theme::{self, ic, accent, col_text};
use crate::win;
use eframe::egui::{self, pos2, vec2, Color32, CornerRadius, Id, Margin, Pos2, Stroke, Vec2, ViewportCommand};
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

const TOAST_SECS: f32 = 6.0;

pub struct Overlay {
    applied: Option<([i32; 4], f32)>,
    passthrough: Option<bool>,
    was_interactive: bool,
    sizes: HashMap<&'static str, Vec2>,
    timer_end: Option<Instant>,
    timer_total: Duration,
    timer_paused: Option<Duration>,
    last_discord: isize,
    fix_frames: u8,
    marks: crate::marks::Marks,
    notch: crate::notch::Notch,
}

impl Overlay {
    pub fn new(rt: tokio::runtime::Handle) -> Self {
        Self {
            applied: None,
            passthrough: None,
            was_interactive: false,
            sizes: HashMap::new(),
            timer_end: None,
            timer_total: Duration::from_secs(25 * 60),
            timer_paused: None,
            last_discord: 0,
            fix_frames: 0,
            marks: crate::marks::Marks::new(rt.clone()),
            notch: crate::notch::Notch::new(rt),
        }
    }
}

const WIDGET_W: f32 = 210.0;
/// Columna por defecto: pegada a la derecha del chat, a la izquierda de la lista de miembros.
const COLUMN_X: f32 = -264.0;
const COLUMN_Y: f32 = 96.0;
/// Columna izquierda (voz): justo a la derecha de la lista de canales.
const LEFT_X: f32 = 330.0;
const LEFT_KEYS: [&str; 1] = ["voice"];

/// Offset guardado (negativo = desde el borde derecho/inferior) → posición absoluta.
fn to_abs(off: [f32; 2], size: Vec2, screen: Vec2) -> Pos2 {
    let x = if off[0] >= 0.0 { off[0] } else { screen.x + off[0] - size.x };
    let y = if off[1] >= 0.0 { off[1] } else { screen.y + off[1] - size.y };
    pos2(x.clamp(0.0, (screen.x - size.x).max(0.0)), y.clamp(0.0, (screen.y - size.y).max(0.0)))
}

/// Posición absoluta → offset anclado a la esquina más cercana.
fn to_off(pos: Pos2, size: Vec2, screen: Vec2) -> [f32; 2] {
    let cx = pos.x + size.x / 2.0;
    let cy = pos.y + size.y / 2.0;
    let x = if cx < screen.x / 2.0 { pos.x.max(0.0) } else { -(screen.x - pos.x - size.x).max(0.0) - 0.001 };
    let y = if cy < screen.y / 2.0 { pos.y.max(0.0) } else { -(screen.y - pos.y - size.y).max(0.0) - 0.001 };
    [x, y]
}

fn widget_frame(opacity: f32) -> egui::Frame {
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(0x10, 0x15, 0x22, (235.0 * opacity) as u8))
        .stroke(Stroke::new(1.0, Color32::from_rgba_unmultiplied(0x22, 0x2C, 0x45, (255.0 * opacity) as u8)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 10))
}

fn bar(ui: &mut egui::Ui, frac: f32, color: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 5.0), egui::Sense::hover());
    ui.painter().rect_filled(r, 3.0, Color32::from_white_alpha(18));
    let mut fill = r;
    fill.set_width(r.width() * frac.clamp(0.0, 1.0));
    ui.painter().rect_filled(fill, 3.0, color);
}

fn fmt_dur(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

impl Overlay {
    pub fn update(&mut self, ctx: &egui::Context, shared: &SharedRef) {
        let (voice_view, feed) = {
            let rt = shared.rt();
            let cutoff = chrono::Utc::now().timestamp() - 30 * 60;
            let feed: Vec<crate::dcache::LogEntry> = rt.msg_log.iter().take_while(|e| e.at >= cutoff).take(4).cloned().collect();
            (rt.voice.clone(), feed)
        };
        let (discord, stats, rpc, bot, toasts) = {
            let mut rt = shared.rt();
            rt.toasts.retain(|t| t.at.elapsed().as_secs_f32() < TOAST_SECS);
            let toasts: Vec<(String, ToastKind, f32)> =
                rt.toasts.iter().map(|t| (t.text.clone(), t.kind, t.at.elapsed().as_secs_f32())).collect();
            (rt.discord, rt.stats, rt.rpc, rt.bot, toasts)
        };
        let cfg = shared.cfg().overlay.clone();
        let clip_on = shared.cfg().clipboard.enabled;
        let interactive = shared.interactive.load(Ordering::Relaxed);
        let hidden = shared.overlay_hidden.load(Ordering::Relaxed);
        if discord.found {
            self.last_discord = discord.hwnd;
        }

        // 1) Colocar la ventana encima de Discord. Si Discord no está a la vista (minimizado, o
        //    tapado por la ventana que usas cuando llega un aviso), el overlay se convierte en
        //    una franja arriba de la pantalla principal solo con los avisos. Con Discord a la
        //    vista aunque sin foco (p. ej. en la otra pantalla) se queda donde está: antes se
        //    iba en cuanto llegaba un aviso y todo lo pintado sobre Discord desaparecía.
        let on_discord = discord.found && !discord.minimized;
        let toast_now = cfg.toasts && cfg.enabled && !hidden && !toasts.is_empty();
        let strip = !on_discord || (toast_now && discord.covered && !interactive);
        shared.strip_mode.store(strip, Ordering::Relaxed);
        let rect = if strip { win::toast_strip() } else { discord.rect };
        let ppp = ctx.input(|i| i.viewport().native_pixels_per_point).unwrap_or(1.0);
        if self.applied != Some((rect, ppp)) {
            self.applied = Some((rect, ppp));
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(rect[0] as f32 / ppp, rect[1] as f32 / ppp)));
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(rect[2] as f32 / ppp, rect[3] as f32 / ppp)));
        }

        // 2) Click-through salvo en modo edición o con el cursor encima de algo clicable.
        let hot_hover = shared.hot_hover.load(Ordering::Relaxed);
        let passthrough = !(interactive || hot_hover);
        if self.passthrough != Some(passthrough) {
            self.passthrough = Some(passthrough);
            self.fix_frames = 5;
            ctx.send_viewport_cmd(ViewportCommand::MousePassthrough(passthrough));
            if interactive {
                ctx.send_viewport_cmd(ViewportCommand::Focus);
            }
        }
        // El comando se aplica tras este frame: revisamos la ventana en los siguientes.
        if self.fix_frames > 0 {
            self.fix_frames -= 1;
            win::ensure_layered_visible(win::HUD_TITLE);
            ctx.request_repaint_after(Duration::from_millis(30));
        }
        // Que un clic en el overlay no le quite el foco a Discord (salvo en modo edición).
        win::set_noactivate(win::HUD_TITLE, !interactive);
        if self.was_interactive && !interactive && self.last_discord != 0 {
            win::focus_window(self.last_discord);
        }
        self.was_interactive = interactive;

        let screen = ctx.screen_rect().size();
        // El overlay está justo encima de Discord en el orden de ventanas: si otra ventana tapa
        // Discord, también lo tapa a él. Por eso se puede mostrar aunque Discord no tenga el foco.
        let show_widgets = cfg.enabled && !hidden && !strip;
        // CPU y RAM: para su widget o para la isla, si los enseña.
        let notch_stats = crate::notch::wanted(&cfg.notch) && cfg.enabled && !hidden && !strip && (cfg.notch.open.system || cfg.notch.uses(crate::config::NotchInfo::System));
        shared.stats_wanted.store(show_widgets && cfg.system || notch_stats, Ordering::Relaxed);
        let show_voice = cfg.voice && show_widgets && voice_view.as_ref().is_some_and(|v| !v.members.is_empty());
        let show_feed = cfg.log_feed && show_widgets && (!feed.is_empty() || interactive);

        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
            if interactive {
                ui.painter().rect_filled(ui.max_rect(), 0.0, Color32::from_black_alpha(110));
            }
        });

        if interactive {
            egui::Area::new(Id::new("edit-banner"))
                .anchor(egui::Align2::CENTER_BOTTOM, vec2(0.0, -24.0))
                .interactable(false)
                .show(ctx, |ui| {
                    widget_frame(1.0).fill(accent()).show(ui, |ui| {
                        ui.label(theme::icon_text(ic::EDIT, tr!("Modo edición: arrastra los widgets. Ctrl+Shift+O para terminar."), 14.0, theme::col_on_accent()));
                    });
                });
        }

        if show_widgets || show_voice {
            let mut moved: Vec<(&'static str, [f32; 2])> = Vec::new();
            let positions = cfg.positions.clone();
            // Los widgets sin posición guardada se apilan solos en una columna.
            let mut stack_y = COLUMN_Y;
            let mut stack_left = COLUMN_Y;
            let mut widget = |key: &'static str, ctx: &egui::Context, add: &mut dyn FnMut(&mut egui::Ui)| {
                let off = match positions.get(key) {
                    Some(p) => *p,
                    None => {
                        let h = self.sizes.get(key).map_or(80.0, |s| s.y);
                        if LEFT_KEYS.contains(&key) {
                            let p = [LEFT_X, stack_left];
                            stack_left += h + 10.0;
                            p
                        } else {
                            let p = [COLUMN_X, stack_y];
                            stack_y += h + 10.0;
                            p
                        }
                    }
                };
                let size = self.sizes.get(key).copied().unwrap_or(vec2(200.0, 80.0));
                let pos = to_abs(off, size, screen);
                let resp = egui::Area::new(Id::new(("w", key)))
                    .fixed_pos(pos)
                    .movable(interactive)
                    .interactable(interactive)
                    .order(egui::Order::Middle)
                    .show(ctx, |ui| {
                        ui.set_opacity(cfg.opacity);
                        widget_frame(cfg.opacity).show(ui, |ui| {
                            ui.set_width(WIDGET_W);
                            add(ui)
                        });
                    });
                let r = resp.response.rect;
                self.sizes.insert(key, r.size());
                if interactive {
                    ctx.debug_painter().rect_stroke(
                        r.expand(2.0),
                        CornerRadius::same(13),
                        Stroke::new(1.5, accent()),
                        egui::StrokeKind::Outside,
                    );
                    let delta = resp.response.drag_delta();
                    if delta != Vec2::ZERO {
                        moved.push((key, to_off(pos + delta, r.size(), screen)));
                    }
                }
            };

            if show_voice {
                if let Some(v) = &voice_view {
                    widget("voice", ctx, &mut |ui| voice_ui(ui, v));
                    if v.since.is_some() {
                        ctx.request_repaint_after(Duration::from_millis(1000 - (v.since.map_or(0, |s| s.elapsed().subsec_millis()) as u64).min(999)));
                    }
                }
            }
            if !show_widgets {
                // Solo la voz está visible (Discord en segundo plano).
            } else {
            if show_feed {
                widget("feed", ctx, &mut |ui| feed_ui(ui, &feed));
            }
            if cfg.clock {
                widget("clock", ctx, &mut |ui| clock_ui(ui, cfg.seconds));
            }
            if cfg.world {
                widget("world", ctx, &mut |ui| world_ui(ui, &cfg.world_zones, interactive));
                ctx.request_repaint_after(Duration::from_secs(20));
            }
            if cfg.focus {
                let (focus, dnd) = {
                    let rt = shared.rt();
                    (rt.focus.clone(), rt.dnd)
                };
                let work_min = shared.cfg().focus.work_min;
                widget("focus", ctx, &mut |ui| focus_ui(ui, &focus, dnd, work_min, interactive, shared));
                if focus.phase != crate::focus::Phase::Idle && !focus.paused() {
                    ctx.request_repaint_after(Duration::from_millis(1000 - (focus.left().subsec_millis() as u64).min(999)));
                }
            }
            if cfg.now_playing {
                let media = shared.rt().media.clone();
                widget("music", ctx, &mut |ui| music_ui(ui, media.as_ref(), interactive));
                if media.as_ref().is_some_and(|m| m.playing) {
                    ctx.request_repaint_after(Duration::from_millis(500));
                }
            }
            if cfg.system {
                widget("system", ctx, &mut |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    let ram = if stats.ram_total > 0 { stats.ram_used as f32 / stats.ram_total as f32 } else { 0.0 };
                    ui.horizontal(|ui| {
                        ui.label(theme::muted("CPU"));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(egui::RichText::new(format!("{:.0}%", stats.cpu)).color(col_text()));
                        });
                    });
                    bar(ui, stats.cpu / 100.0, if stats.cpu > 85.0 { theme::col_err() } else { accent() });
                    ui.horizontal(|ui| {
                        ui.label(theme::muted("RAM"));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "{:.1} / {:.1} GB",
                                    stats.ram_used as f64 / 1e9,
                                    stats.ram_total as f64 / 1e9
                                ))
                                .color(col_text()),
                            );
                        });
                    });
                    bar(ui, ram, if ram > 0.9 { theme::col_err() } else { theme::indigo() });
                });
            }
            if cfg.status {
                widget("status", ctx, &mut |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    for (name, s) in [
                        ("Rich Presence", rpc),
                        ("User App", bot),
                        (tr!("Arreglo de enlaces"), if clip_on { ServiceStatus::On } else { ServiceStatus::Off }),
                    ] {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), egui::Sense::hover());
                            ui.painter().circle_filled(r.center(), 4.0, theme::status_color(s));
                            ui.label(egui::RichText::new(name).color(col_text()).size(13.0));
                        });
                    }
                    if !interactive {
                        ui.label(theme::muted(tr!("Ctrl+Shift+O para interactuar")).size(11.5));
                    }
                });
            }
            if cfg.snippets {
                let snippets: Vec<(String, String)> =
                    shared.cfg().snippets.iter().take(8).map(|s| (s.name.clone(), s.text.clone())).collect();
                let hwnd = self.last_discord;
                let shared2 = shared.clone();
                widget("snippets", ctx, &mut |ui| {
                    ui.label(theme::semibold(tr!("Snippets"), 13.5).color(col_text()));
                    if snippets.is_empty() {
                        ui.label(theme::muted(tr!("Añádelos en el panel")));
                    }
                    ui.horizontal_wrapped(|ui| {
                        for (name, text) in &snippets {
                            let b = ui.add(egui::Button::new(egui::RichText::new(name).size(13.0)).small());
                            if b.on_hover_text(text).clicked() && hwnd != 0 {
                                shared2.interactive.store(false, Ordering::Relaxed);
                                win::paste_into_discord(hwnd, text.clone());
                            }
                        }
                    });
                });
            }
            if cfg.timer {
                let mut timer_action: Option<Option<u64>> = None;
                let mut toggle_pause = false;
                let remaining = match (self.timer_end, self.timer_paused) {
                    (_, Some(p)) => Some(p),
                    (Some(end), None) => Some(end.saturating_duration_since(Instant::now())),
                    _ => None,
                };
                let total = self.timer_total;
                let paused = self.timer_paused.is_some();
                widget("timer", ctx, &mut |ui| {
                    ui.horizontal(|ui| {
                        ui.label(theme::icon(ic::CLOCK, 18.0).color(accent()));
                        let txt = remaining.map(fmt_dur).unwrap_or_else(|| "--:--".into());
                        ui.label(theme::semibold(txt, 24.0).color(col_text()));
                    });
                    if let Some(r) = remaining {
                        bar(ui, 1.0 - r.as_secs_f32() / total.as_secs_f32().max(1.0), accent());
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.spacing_mut().button_padding = vec2(7.0, 2.0);
                        for m in [5u64, 15, 25, 50] {
                            if ui.add(egui::Button::new(format!("{m}m")).small()).clicked() {
                                timer_action = Some(Some(m));
                            }
                        }
                        if remaining.is_some() {
                            let pause_glyph = if paused { ic::PLAY } else { ic::PAUSE };
                            if ui.add(egui::Button::new(theme::icon(pause_glyph, 11.0)).small()).on_hover_text(if paused { tr!("Seguir") } else { tr!("Pausar") }).clicked() {
                                toggle_pause = true;
                            }
                            if ui.add(egui::Button::new(theme::icon(ic::CLOSE, 11.0)).small()).on_hover_text(tr!("Parar")).clicked() {
                                timer_action = Some(None);
                            }
                        }
                    });
                });
                match timer_action {
                    Some(Some(m)) => {
                        self.timer_total = Duration::from_secs(m * 60);
                        self.timer_end = Some(Instant::now() + self.timer_total);
                        self.timer_paused = None;
                    }
                    Some(None) => {
                        self.timer_end = None;
                        self.timer_paused = None;
                    }
                    None => {}
                }
                if toggle_pause {
                    match self.timer_paused.take() {
                        Some(left) => self.timer_end = Some(Instant::now() + left),
                        None => {
                            self.timer_paused = self.timer_end.map(|e| e.saturating_duration_since(Instant::now()))
                        }
                    }
                }
            }
            if cfg.notes {
                let mut notes = shared.cfg().notes.clone();
                let mut changed = false;
                widget("notes", ctx, &mut |ui| {
                    ui.label(theme::semibold(tr!("Notas"), 13.5).color(col_text()));
                    if interactive {
                        changed = ui
                            .add(egui::TextEdit::multiline(&mut notes).desired_rows(5).desired_width(WIDGET_W).frame(false))
                            .changed();
                    } else if notes.trim().is_empty() {
                        ui.label(theme::muted(tr!("Ctrl+Shift+O para escribir")));
                    } else {
                        ui.label(egui::RichText::new(&notes).color(col_text()).size(13.5));
                    }
                });
                if changed {
                    shared.edit_cfg(|c| c.notes = notes);
                }
            }

            }
            if !moved.is_empty() {
                shared.edit_cfg(|c| {
                    for (k, off) in moved {
                        c.overlay.positions.insert(k.to_string(), off);
                    }
                });
            }
        }

        // Adornos pegados a la interfaz de Discord (colores de voz, marcas de mensajes).
        let adorn_active = cfg.enabled && !hidden && !strip && !interactive;
        let mut hot = self.marks.draw(ctx, shared, [rect[0], rect[1]], ppp, adorn_active);

        // Isla (encima de las marcas, debajo de los avisos sueltos). Abierta con los botones de
        // la música, su zona recibe clics como las marcas.
        let notch_on = crate::notch::wanted(&cfg.notch) && cfg.enabled && !hidden && !strip;
        {
            let n = &cfg.notch;
            use crate::config::NotchInfo;
            let widget_music = cfg.now_playing && cfg.enabled && !hidden && !strip;
            shared.media_wanted.store(widget_music || notch_on && (n.auto_music || n.open.music || n.uses(NotchInfo::Music)), Ordering::Relaxed);
            let timer = match (self.timer_end, self.timer_paused) {
                (_, Some(p)) => Some((p, self.timer_total, true)),
                (Some(end), None) => Some((end.saturating_duration_since(Instant::now()), self.timer_total, false)),
                _ => None,
            };
            let toast_in = if cfg.toasts { &toasts[..] } else { &[] };
            // La llamada llega a la isla aunque el widget «Voz» esté apagado.
            let data = crate::notch::Data::new(shared, voice_view.as_ref(), toast_in, TOAST_SECS, timer);
            if let Some(r) = self.notch.draw(ctx, shared, [rect[0], rect[1]], ppp, notch_on, &data) {
                hot.push(r);
            }
        }
        {
            let mut rt = shared.rt();
            if rt.hot_rects != hot {
                rt.hot_rects = hot;
            }
        }

        // Fin del temporizador (aunque el widget esté oculto).
        if self.timer_paused.is_none() {
            if let Some(end) = self.timer_end {
                let now = Instant::now();
                if now >= end {
                    self.timer_end = None;
                    win::beep();
                    shared.toast(ToastKind::Alert, tr!("Se acabó el temporizador"));
                } else {
                    ctx.request_repaint_after((end - now).min(Duration::from_secs(1)));
                }
            }
        }

        // Con la isla, los avisos salen dentro de ella.
        let in_notch = notch_on && cfg.notch.toasts;
        if cfg.toasts && cfg.enabled && !hidden && !toasts.is_empty() && !in_notch {
            draw_toasts(ctx, &toasts, screen);
            ctx.request_repaint_after(Duration::from_millis(40));
        }

        // Repintado mínimo: el reloj solo necesita refrescarse al cambiar el minuto/segundo.
        if show_widgets && cfg.clock {
            let now = chrono::Local::now();
            let wait = if cfg.seconds {
                1000 - now.timestamp_subsec_millis() as u64
            } else {
                (60 - now.format("%S").to_string().parse::<u64>().unwrap_or(0)) * 1000
            };
            ctx.request_repaint_after(Duration::from_millis(wait.max(50)));
        }
    }
}

fn voice_ui(ui: &mut egui::Ui, v: &crate::voice::VoiceView) {
    ui.spacing_mut().item_spacing.y = 6.0;
    let title = if v.guild.is_empty() { v.channel.clone() } else { format!("{} · {}", v.channel, v.guild) };
    ui.horizontal(|ui| {
        ui.label(theme::icon(ic::VOLUME, 12.0).color(theme::col_muted()));
        // Tiempo que llevas en el canal (CallTimer).
        if let Some(since) = v.since {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new(fmt_dur(since.elapsed())).color(col_text()).size(12.0).monospace());
                ui.add(egui::Label::new(theme::muted(title).size(12.0)).truncate());
            });
        } else {
            ui.add(egui::Label::new(theme::muted(title).size(12.0)).truncate());
        }
    });
    let mut members: Vec<&crate::voice::VoiceMember> = v.members.iter().collect();
    members.sort_by_key(|m| m.name.to_lowercase());
    for m in members {
        let role = m.color.map(|c| Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8));
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(24.0, 24.0), egui::Sense::hover());
            let base = role.unwrap_or(Color32::from_rgb(0x5A, 0x5C, 0x70));
            ui.painter().circle_filled(r.center(), 11.0, base.gamma_multiply(0.35));
            let initial: String = m.name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_default();
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, initial, egui::FontId::proportional(12.0), Color32::WHITE);
            if m.speaking {
                ui.painter().circle_stroke(r.center(), 12.0, Stroke::new(2.0, theme::col_ok()));
                ui.painter().circle_stroke(r.center(), 14.5, Stroke::new(1.0, theme::col_ok().gamma_multiply(0.35)));
            }
            let name_color = role.unwrap_or(col_text());
            let name_color = if m.speaking { name_color } else { name_color.gamma_multiply(0.82) };
            let txt = if m.speaking { theme::semibold(&m.name, 14.0) } else { egui::RichText::new(&m.name).size(14.0) };
            ui.add(egui::Label::new(txt.color(name_color)).truncate());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if m.deaf {
                    ui.label(theme::icon(ic::DEAF, 13.0).color(theme::col_err())).on_hover_text(tr!("Ensordecido"));
                } else if m.muted {
                    ui.label(theme::icon(ic::MIC_OFF, 13.0).color(theme::col_err())).on_hover_text(tr!("Silenciado"));
                }
            });
        });
    }
}

fn feed_ui(ui: &mut egui::Ui, feed: &[crate::dcache::LogEntry]) {
    use crate::dcache::LogKind;
    ui.spacing_mut().item_spacing.y = 4.0;
    ui.label(theme::semibold(tr!("Registro"), 13.5).color(col_text()));
    if feed.is_empty() {
        ui.label(theme::muted(tr!("Sin borrados ni ediciones recientes")));
    }
    for e in feed {
        let (icon, color) = match e.kind {
            LogKind::Deleted => (ic::DELETE, theme::col_err()),
            LogKind::Edited => (ic::EDIT, theme::col_warn()),
        };
        ui.horizontal(|ui| {
            ui.label(theme::icon(icon, 12.0).color(color));
            ui.add(egui::Label::new(theme::semibold(&e.author, 13.0).color(col_text())).truncate());
        });
        ui.add(egui::Label::new(theme::muted(&e.channel).size(11.5)).truncate());
        let body = match (&e.kind, &e.new_content) {
            (LogKind::Edited, Some(new)) => format!("{} → {}", e.content, new),
            _ if e.content.is_empty() => e
                .attachments
                .first()
                .map(|a| tr!("Adjunto: {}", a.rsplit('/').next().unwrap_or(a).split('?').next().unwrap_or("")))
                .unwrap_or_default(),
            _ => e.content.clone(),
        };
        let short: String = body.chars().take(140).collect();
        ui.label(egui::RichText::new(short).color(col_text().gamma_multiply(0.9)).size(13.0));
        ui.add_space(2.0);
    }
}

/// «Hora en el mundo»: una fila por zona, con «+1 día» / «−1 día» si la fecha no es la tuya.
fn world_ui(ui: &mut egui::Ui, zones: &[(String, String)], interactive: bool) {
    ui.spacing_mut().item_spacing.y = 3.0;
    if zones.is_empty() {
        ui.label(theme::muted(tr!("Elige zonas en el panel, Overlay y widgets")).size(12.5));
        return;
    }
    for (key, label) in zones.iter().take(6) {
        let Some(zone) = crate::worldclock::find(key) else { continue };
        let Some((h, m, days)) = crate::worldclock::now_in(zone) else { continue };
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(label).color(theme::col_text()).size(13.0));
            if days != 0 {
                ui.label(theme::muted(if days > 0 { tr!("+1 día") } else { tr!("−1 día") }).size(11.5));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new(format!("{h:02}:{m:02}")).color(theme::col_text()).size(15.0).monospace());
            });
        });
    }
    if interactive {
        ui.label(theme::muted(tr!("Arrástralo para moverlo")).size(11.0));
    }
}

/// «Concentración»: fase, tiempo que queda y barra; en modo edición, los botones.
fn focus_ui(ui: &mut egui::Ui, f: &crate::focus::Focus, dnd: Option<crate::focus::DndReason>, work_min: u16, interactive: bool, shared: &SharedRef) {
    use crate::focus::Phase;
    ui.spacing_mut().item_spacing.y = 3.0;
    let (label, color) = match f.phase {
        Phase::Idle => (tr!("Concentración"), theme::col_muted()),
        Phase::Work => (tr!("Concentrándote"), accent()),
        Phase::Break => (tr!("Descanso"), theme::col_ok()),
    };
    ui.horizontal(|ui| {
        ui.label(theme::icon(ic::TIMER, 14.0).color(color));
        ui.label(egui::RichText::new(label).color(theme::col_text()).size(13.0));
        if f.rounds > 0 {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(theme::muted(tr!("{} rondas", f.rounds)).size(11.5));
            });
        }
    });
    let time = if f.phase == Phase::Idle { format!("{work_min:02}:00") } else { fmt_dur(f.left() + Duration::from_millis(999)) };
    ui.label(theme::semibold(time, 28.0).color(if f.phase == Phase::Idle || f.paused() { theme::col_muted() } else { theme::col_text() }));
    if f.phase != Phase::Idle {
        bar(ui, f.done(), color);
    }
    if f.paused() {
        ui.label(theme::muted(tr!("En pausa")).size(11.5));
    } else if f.phase == Phase::Idle && !interactive {
        ui.label(theme::muted(tr!("Empieza desde el panel o el icono de la bandeja")).size(11.5));
    }
    if let Some(r) = dnd {
        ui.label(theme::icon_text(ic::MOON, &tr!("No molestar {}", r.label()), 11.5, theme::col_muted()));
    }
    if interactive {
        ui.horizontal(|ui| {
            let (g, t) = if f.phase == Phase::Idle {
                (ic::PLAY, tr!("Empezar"))
            } else if f.paused() {
                (ic::PLAY, tr!("Seguir"))
            } else {
                (ic::PAUSE, tr!("Pausar"))
            };
            if ui.small_button(theme::icon(g, 12.0)).on_hover_text(t).clicked() {
                crate::focus::start_or_pause(shared);
            }
            if f.phase != Phase::Idle && ui.small_button(theme::icon(ic::STOP, 12.0)).on_hover_text(tr!("Parar")).clicked() {
                crate::focus::stop(shared);
            }
        });
    }
}

/// «Lo que suena»: título, artista y progreso; con el overlay en modo edición, los controles.
fn music_ui(ui: &mut egui::Ui, media: Option<&crate::media::Media>, interactive: bool) {
    ui.spacing_mut().item_spacing.y = 3.0;
    let Some(m) = media else {
        ui.label(theme::icon_text(ic::MUSIC, tr!("No suena nada"), 13.0, theme::col_muted()));
        return;
    };
    ui.horizontal(|ui| {
        ui.label(theme::icon(ic::MUSIC, 14.0).color(if m.playing { accent() } else { theme::col_muted() }));
        let mut job = egui::text::LayoutJob::single_section(m.title.clone(), egui::TextFormat::simple(egui::FontId::proportional(13.5), theme::col_text()));
        job.wrap = egui::text::TextWrapping::truncate_at_width(ui.available_width());
        ui.label(job);
    });
    if !m.artist.is_empty() {
        ui.label(theme::muted(&m.artist).size(12.0));
    }
    if let Some((pos, len)) = m.position() {
        if len > 0.0 {
            bar(ui, (pos / len) as f32, accent());
        }
    }
    if interactive {
        ui.horizontal(|ui| {
            use crate::media::{command, Cmd};
            if ui.small_button(theme::icon(ic::PREV, 12.0)).on_hover_text(tr!("Anterior")).clicked() {
                command(Cmd::Prev);
            }
            let (g, label) = if m.playing { (ic::PAUSE, tr!("Pausar")) } else { (ic::PLAY, tr!("Reproducir")) };
            if ui.small_button(theme::icon(g, 12.0)).on_hover_text(label).clicked() {
                command(Cmd::Toggle);
            }
            if ui.small_button(theme::icon(ic::NEXT, 12.0)).on_hover_text(tr!("Siguiente")).clicked() {
                command(Cmd::Next);
            }
        });
    }
}

fn clock_ui(ui: &mut egui::Ui, seconds: bool) {
    let now = chrono::Local::now();
    ui.spacing_mut().item_spacing.y = 0.0;
    let time = if seconds { now.format("%H:%M:%S") } else { now.format("%H:%M") };
    ui.label(theme::semibold(time.to_string(), 30.0).color(col_text()));
    ui.label(theme::muted(date_text(now)));
}

/// «lunes, 21 dic» en el idioma elegido.
pub(crate) fn date_text(now: chrono::DateTime<chrono::Local>) -> String {
    use chrono::Datelike;
    const DAYS: [&str; 7] = [trk!("lunes"), trk!("martes"), trk!("miércoles"), trk!("jueves"), trk!("viernes"), trk!("sábado"), trk!("domingo")];
    // Abreviaturas de los meses (en las tablas con «mes:» delante, porque «mar» o «may» solos
    // podrían ser otra cosa).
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
    let month = MONTHS[now.month0() as usize];
    // Sin traducir (español) la clave lleva el prefijo: se le quita.
    let month = crate::i18n::tr(month).trim_start_matches("mes:");
    // {0} día de la semana, {1} día del mes, {2} mes.
    tr!("{0}, {1} {2}", crate::i18n::tr(DAYS[now.weekday().num_days_from_monday() as usize]), now.day(), month).to_string()
}

fn draw_toasts(ctx: &egui::Context, toasts: &[(String, ToastKind, f32)], screen: Vec2) {
    // El aviso más reciente entra deslizándose desde arriba.
    let newest = toasts.iter().map(|t| t.2).fold(f32::MAX, f32::min);
    let t = (newest / 0.3).clamp(0.0, 1.0);
    let slide = if theme::motion() { -(1.0 - (1.0 - (1.0 - t).powi(3))) * 18.0 } else { 0.0 };
    egui::Area::new(Id::new("toasts"))
        .fixed_pos(pos2(screen.x / 2.0 - 180.0, 40.0 + slide))
        .interactable(false)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            ui.set_width(360.0);
            for (text, kind, age) in toasts.iter().rev() {
                let alpha = if !theme::motion() { 1.0 } else if *age < 0.2 { age / 0.2 } else { ((TOAST_SECS - age) / 0.6).clamp(0.0, 1.0) };
                // El icono y su color dicen de qué tipo es el aviso.
                let (glyph, color) = match kind {
                    ToastKind::Info => (ic::INFO, accent()),
                    ToastKind::Success => (ic::CHECK, theme::col_ok()),
                    ToastKind::Alert => (ic::BELL, theme::col_warn()),
                    ToastKind::Keyword => (ic::TAG, accent()),
                    ToastKind::Mention => (ic::MESSAGE, accent()),
                    ToastKind::Focus => (ic::TIMER, accent()),
                    ToastKind::Deleted => (ic::DELETE, theme::col_err()),
                    ToastKind::Edited => (ic::EDIT, theme::col_warn()),
                    ToastKind::Social => (ic::PEOPLE, accent()),
                };
                ui.scope(|ui| {
                    ui.set_opacity(alpha);
                    widget_frame(1.0).inner_margin(Margin { left: 14, right: 14, top: 10, bottom: 10 }).show(ui, |ui| {
                        ui.set_width(332.0);
                        ui.horizontal(|ui| {
                            ui.label(theme::icon(glyph, 15.0).color(color));
                            ui.add(egui::Label::new(egui::RichText::new(text).color(col_text()).size(14.0)).wrap());
                        });
                    });
                });
                ui.add_space(2.0);
            }
        });
}
