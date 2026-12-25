//! Lo que se pinta «pegado» a la interfaz de Discord (posiciones obtenidas por accesibilidad):
//! - nombres de los canales de voz recoloreados con el color de su rol (RoleColorEverywhere);
//! - «Mensaje borrado» en el hueco donde estaba el mensaje y «ver original» en los editados
//!   (MessageLogger);
//! - fila «Canales ocultos» encima de la lista de canales, que se despliega con quién está
//!   en los de voz (ShowHiddenChannels);
//! - avatares e iconos de servidor GIF animados encima de los de Discord (AlwaysAnimate);
//! - la transición al cambiar de canal o de servidor, sobre la zona del chat;
//! - con Alt pulsado: tarjeta de usuario sobre cualquier nombre (FriendsSince, MemberSince,
//!   ShowMeYourName, MutualServers) y barra Traducir · Copiar · Datos sobre un mensaje
//!   (Translate, ViewRaw).

use crate::dcache::{snowflake_time, HiddenChannel, LogEntry, LogKind, UserCard};
use crate::state::{SharedRef, ToastKind};
use crate::theme::{self, ic, accent, col_border, col_err, col_muted, col_text, col_warn};
use crate::uia::{MsgRect, UiaReq, UserRef};
use crate::util;
use eframe::egui::{self, pos2, vec2, Color32, CornerRadius, Id, Margin, Pos2, Rect, Stroke};
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone)]
enum Translation {
    WaitingText,
    Loading,
    Done { text: String, from: String },
    Error(String),
}

enum PopupKind {
    Log(Vec<LogEntry>),
    /// `to`: idioma de esta traducción (empieza en el de Ajustes y se cambia en el popup);
    /// `source`: el texto original, para volver a traducirlo a otro idioma.
    Translate { msg: u64, state: Arc<Mutex<Translation>>, to: String, source: Option<String> },
    Raw { msg: u64 },
}

struct Popup {
    kind: PopupKind,
    anchor: Pos2,
    opened: Instant,
}

pub struct Marks {
    popup: Option<Popup>,
    /// Se está pidiendo confirmación para borrar del registro lo del popup abierto (vale para
    /// el popup que se abrió en ese instante).
    confirm_delete: Option<Instant>,
    debug_popup_done: bool,
    first_seen: HashMap<u64, Instant>,
    rt: tokio::runtime::Handle,
    /// Mensaje con la barra de herramientas abierta y cuándo se vio por última vez el cursor.
    tools: Option<(MsgRect, Instant)>,
    card_asked: Option<UserRef>,
    pending_copy: Option<u64>,
    /// Lista desplegada de canales ocultos: (servidor, cuándo se abrió).
    hidden_open: Option<(String, Instant)>,
    /// Últimas posiciones del ratón dentro de Discord (estela).
    trail: std::collections::VecDeque<(Pos2, Instant)>,
    /// Servidor de la barra con la tarjeta de voz abierta y desde cuándo (para el fundido).
    peek_open: Option<(u64, Instant)>,
    avatars: crate::avatars::Avatars,
    /// Imágenes de las vistas previas de los mensajes del registro (más grandes que avatares).
    embed_imgs: crate::avatars::Avatars,
    /// Nombres de voz recoloreados ya subidos a la GPU: (nombre, hablando) → (huella de los píxeles, textura).
    name_tex: HashMap<(String, bool), (u64, egui::TextureHandle)>,
    /// Última vez que se pidió otra lectura por faltar la versión de un nombre, y cuántas van.
    name_wake: Option<(Instant, u32)>,
    /// Logo de Horizon (icono de inicio y marca de la barra de título).
    logo: Option<egui::TextureHandle>,
    /// Tarjeta «Volumen hasta 1000 %» abierta con clic derecho: (persona, nombre, punto del clic en px).
    vol: Option<(u64, String, [i32; 2])>,
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn fade(age: f32, secs: f32) -> f32 {
    if theme::motion() {
        ease(age / secs)
    } else {
        1.0
    }
}

fn fmt_date(d: chrono::DateTime<chrono::Local>) -> String {
    format!("{} ({})", d.format("%d/%m/%Y"), util::relative(d))
}

impl Marks {
    pub fn new(rt: tokio::runtime::Handle) -> Self {
        Self {
            popup: None,
            confirm_delete: None,
            debug_popup_done: false,
            first_seen: HashMap::new(),
            avatars: crate::avatars::Avatars::new(rt.clone()),
            embed_imgs: crate::avatars::Avatars::with_side(rt.clone(), 720),
            rt,
            tools: None,
            card_asked: None,
            pending_copy: None,
            hidden_open: None,
            trail: Default::default(),
            peek_open: None,
            name_tex: HashMap::new(),
            name_wake: None,
            logo: None,
            vol: None,
        }
    }

    fn logo(&mut self, ctx: &egui::Context) -> egui::TextureId {
        self.logo
            .get_or_insert_with(|| {
                let img = egui::ColorImage::from_rgba_unmultiplied([128, 128], theme::ICON_128);
                ctx.load_texture("horizon-logo", img, egui::TextureOptions::LINEAR)
            })
            .id()
    }

    /// Icono del botón de inicio: el logo de Horizon sobre un cuadrado redondeado, o la imagen
    /// elegida (que puede ser animada). Tapa el logo de Discord entero; los clics siguen
    /// llegando a Discord porque el overlay los deja pasar.
    fn home_icon_ui(&mut self, ctx: &egui::Context, r: Rect, path: &str, badge: u32) {
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, Id::new("home-icon")));
        // La superelipse de Discord, un píxel más grande para tapar también su borde suavizado.
        let shape = r.expand(1.0);
        let custom = (!path.trim().is_empty()).then(|| self.avatars.frame(ctx, &format!("file:{}", path.trim()))).flatten();
        match custom {
            Some(f) => {
                if let Some(ms) = f.next_ms {
                    ctx.request_repaint_after(Duration::from_millis(ms.clamp(10, 1000)));
                }
                painter.add(egui::Shape::mesh(crate::avatars::squircle(shape, Color32::WHITE, Some((f.tex, f.uv)))));
            }
            // Sin imagen propia, o mientras carga o si no se puede leer: el logo de Horizon.
            None => {
                let logo = self.logo(ctx);
                painter.add(egui::Shape::mesh(crate::avatars::squircle(shape, Color32::from_rgb(0x10, 0x15, 0x22), None)));
                painter.image(logo, r.shrink(r.width() * 0.12), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
        }
        // El globo de avisos de Discord queda tapado: se repinta encima, rojo y abajo a la
        // derecha como lo pone Discord.
        if badge > 0 {
            let text = painter.layout_no_wrap(if badge > 99 { "99+".into() } else { badge.to_string() }, egui::FontId::new(11.0, egui::FontFamily::Name("semibold".into())), Color32::WHITE);
            let w = (text.size().x + 9.0).max(16.0);
            let b = Rect::from_min_size(pos2(r.right() - w + 4.0, r.bottom() - 12.0), vec2(w, 16.0));
            painter.rect_filled(b, 8.0, Color32::from_rgb(0xDA, 0x37, 0x3C));
            painter.galley(b.center() - text.size() / 2.0, text, Color32::WHITE);
        }
    }

    /// Marca «Horizon» en la barra de título de Discord, a la derecha de las flechas de
    /// navegación. Devuelve su rectángulo (clicable).
    fn brand_ui(&mut self, ctx: &egui::Context, bar: Rect, pointer: Option<Pos2>, look: &crate::config::LookCfg) -> Option<Rect> {
        // La barra mide 32 px físicos: de ahí la escala para colocarla tras las flechas (~84 px).
        let s = bar.height() / 32.0;
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, Id::new("brand")));
        let logo = look.brand.logo.then(|| self.logo(ctx));
        let (r, moving) = paint_brand(ctx, &painter, &look.brand, look.palette(), pos2(bar.left() + 84.0 * s, bar.center().y), logo, pointer);
        if r.right() > bar.center().x - 80.0 {
            return None;
        }
        if moving {
            ctx.request_repaint_after(Duration::from_millis(33));
        }
        if pointer.is_some_and(|p| r.contains(p)) {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        Some(r)
    }

    /// `origin`: esquina del overlay en píxeles de pantalla. Devuelve las zonas clicables (px).
    pub fn draw(&mut self, ctx: &egui::Context, shared: &SharedRef, origin: [i32; 2], ppp: f32, active: bool) -> Vec<[i32; 4]> {
        if !active {
            self.popup = None;
            self.tools = None;
            self.hidden_open = None;
            return vec![];
        }
        let cfg = shared.cfg().overlay.clone();
        let (adorn, log, cursor, card, detail) = {
            let rt = shared.rt();
            let visible: Vec<u64> = rt.adorn.messages.iter().map(|m| m.channel).collect();
            let log: Vec<LogEntry> = rt.msg_log.iter().filter(|e| visible.contains(&e.channel_id)).take(300).cloned().collect();
            // Con el modo ultrarrápido, las posiciones movidas lo que se ha visto desplazarse.
            let adorn = if rt.shift.0 == rt.adorn.generation { rt.adorn.shifted(&rt.shift.1) } else { rt.adorn.clone() };
            (adorn, log, rt.cursor, rt.card.clone(), rt.msg_detail.clone())
        };
        let alt = shared.alt_down.load(Ordering::Relaxed);
        let to_pt = |x: i32, y: i32| pos2((x - origin[0]) as f32 / ppp, (y - origin[1]) as f32 / ppp);
        let to_rect = |r: [i32; 4]| Rect::from_min_max(to_pt(r[0], r[1]), to_pt(r[0] + r[2], r[1] + r[3]));
        let cur = to_pt(cursor[0], cursor[1]);
        let mut hot: Vec<Rect> = Vec::new();
        let now = Instant::now();
        let pointer = Some(cur);

        // ---- Nombres de voz con color de rol
        if cfg.voice_colors {
            let clip = adorn.side_clip.map(to_rect).unwrap_or(Rect::EVERYTHING);
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, Id::new("voice-colors"))).with_clip_rect(clip);
            // Quién habla ahora (con la voz conectada): Discord cambia ese nombre a blanco y
            // negrita, así que se pinta la versión capturada en ese mismo estado.
            let speaking: Option<Vec<(u64, bool)>> = shared.rt().voice.as_ref().map(|v| v.members.iter().map(|m| (m.id, m.speaking)).collect());
            let mut missing = false;
            // El nombre es el de Discord, píxel a píxel (su fuente, letras especiales y emojis),
            // con el texto pasado al color del rol; el recorte es opaco y tapa el original.
            for v in &adorn.voice {
                let state = v.uid.and_then(|u| speaking.as_ref()?.iter().find(|m| m.0 == u).map(|m| m.1));
                let Some(art) = v.art_for(state) else {
                    missing |= v.art.is_some();
                    continue;
                };
                if adorn.occluders.iter().any(|o| crate::uia::overlaps(art.rect, *o)) {
                    continue;
                }
                let r = to_rect(art.rect);
                // Fila bajo el cursor: Discord le cambia el fondo; se deja la suya.
                if cur.y >= r.top() - 6.0 && cur.y <= r.bottom() + 6.0 && clip.x_range().contains(cur.x) {
                    continue;
                }
                let key = (v.name.clone(), art.lit);
                let tex = match self.name_tex.get_mut(&key) {
                    Some((h, t)) if *h == art.hash => t.id(),
                    slot => {
                        let img = egui::ColorImage::from_rgba_unmultiplied([art.rect[2] as usize, art.rect[3] as usize], &art.rgba);
                        // Píxel a píxel con la pantalla: sin suavizado al escalar.
                        let t = ctx.load_texture(format!("vname:{}:{}", v.name, art.lit), img, egui::TextureOptions::NEAREST);
                        let id = t.id();
                        match slot {
                            Some(s) => *s = (art.hash, t),
                            None => {
                                self.name_tex.insert(key, (art.hash, t));
                            }
                        }
                        id
                    }
                };
                painter.image(tex, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            self.name_tex.retain(|k, _| adorn.voice.iter().any(|v| v.name == k.0));
            // Falta la versión del estado de ahora: pedir otra lectura, cada 150 ms las cuatro
            // primeras veces y luego cada 2 s (si no sale, no se insiste sin parar).
            if !missing {
                self.name_wake = None;
            } else {
                let (last, tries) = self.name_wake.unwrap_or((now - Duration::from_secs(10), 0));
                let wait = if tries < 4 { Duration::from_millis(150) } else { Duration::from_secs(2) };
                if last.elapsed() > wait {
                    self.name_wake = Some((now, tries + 1));
                    shared.uia(UiaReq::Wake);
                }
            }
        }

        // ---- Avatares e iconos animados (debajo de todo lo demás)
        if !adorn.avatars.is_empty() {
            // Quién habla ahora (con la voz conectada), para dejar ver el anillo verde de Discord.
            let talking: Vec<u64> = shared.rt().voice.as_ref().map(|v| v.members.iter().filter(|m| m.speaking).map(|m| m.id).collect()).unwrap_or_default();
            if let Some(after) = self.avatars.draw(ctx, &adorn.avatars, &to_rect, cur, &|u| talking.contains(&u)) {
                ctx.request_repaint_after(after);
            }
        }

        // ---- Estética: velo de color, marco de la ventana y ondas al hacer clic
        {
            let (d, ripples) = {
                let rt = shared.rt();
                (rt.discord, rt.ripples.clone())
            };
            if d.found {
                let win = to_rect(d.rect);
                let pts: Vec<(Pos2, f32)> = ripples.iter().map(|(p, at)| (to_pt(p[0], p[1]), now.duration_since(*at).as_secs_f32())).collect();
                if look_ui(ctx, &cfg.look, win, &pts) {
                    ctx.request_repaint_after(Duration::from_millis(16));
                }
            }
        }

        // ---- Ambiente (nieve o estrellas), estela del ratón y borde del cuadro de mensaje
        {
            let (d, mbox) = {
                let rt = shared.rt();
                (rt.discord, rt.composer_box)
            };
            let look = &cfg.look;
            let ends = look.palette().map(|c| Color32::from_rgb(c[0], c[1], c[2]));
            let visible = d.found && !d.minimized && !d.covered && theme::motion();
            if visible {
                let win = to_rect(d.rect);
                if look.ambient != crate::config::Ambient::Off {
                    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, Id::new("ambient"))).with_clip_rect(win);
                    crate::ambient::ambient(&painter, look.ambient, look.ambient_amount, win, ctx.input(|i| i.time), ends);
                    // ~30 imágenes por segundo bastan para algo que cae despacio.
                    ctx.request_repaint_after(Duration::from_millis(33));
                }
                // Brillo de quien habla: en su avatar de la lista de voz si Horizon lo tiene
                // localizado; si no, a la izquierda de su nombre (el avatar mide ~1,33 veces el
                // alto del nombre y está separado de él ~0,44 veces ese alto).
                if look.speak_glow {
                    let talking: Vec<u64> = shared.rt().voice.as_ref().map(|v| v.members.iter().filter(|m| m.speaking).map(|m| m.id).collect()).unwrap_or_default();
                    if !talking.is_empty() {
                        let clip = adorn.side_clip.map(to_rect).unwrap_or(win);
                        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, Id::new("speak-glow"))).with_clip_rect(clip);
                        let t = ctx.input(|i| i.time);
                        for uid in &talking {
                            let spot = adorn.avatars.iter().find(|a| a.speaker == Some(*uid)).map(|a| to_rect(a.rect));
                            let spot = spot.or_else(|| {
                                adorn.voice.iter().find(|v| v.uid == Some(*uid)).map(|v| {
                                    let name = to_rect(v.rect);
                                    let side = name.height() * 1.33;
                                    Rect::from_center_size(pos2(name.left() - name.height() * 0.44 - side / 2.0, name.center().y), vec2(side, side))
                                })
                            });
                            if let Some(r) = spot.filter(|r| clip.contains(r.center())) {
                                crate::ambient::speak_glow(&painter, r.center(), r.width() / 2.0, t, ends);
                            }
                        }
                        ctx.request_repaint_after(Duration::from_millis(33));
                    }
                }
                if look.cursor_trail != crate::config::CursorTrail::Off {
                    if win.contains(cur) && self.trail.back().is_none_or(|(p, _)| p.distance(cur) > 0.5) {
                        self.trail.push_back((cur, now));
                    }
                    while self.trail.front().is_some_and(|(_, t)| now.duration_since(*t).as_secs_f32() > crate::ambient::TRAIL_LIFE) {
                        self.trail.pop_front();
                    }
                    let pts: Vec<(Pos2, f32)> = self.trail.iter().map(|(p, t)| (*p, now.duration_since(*t).as_secs_f32())).collect();
                    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, Id::new("cursor-trail"))).with_clip_rect(win);
                    if crate::ambient::trail(&painter, look.cursor_trail, &pts, ends) {
                        ctx.request_repaint_after(Duration::from_millis(16));
                    }
                } else {
                    self.trail.clear();
                }
            }
            let fc = &look.composer;
            if let (Some(b), true) = (mbox.filter(|_| d.found && !d.minimized), fc.border != crate::config::BorderStyle::Off) {
                let fx_ends = fc.ends(look.palette()).map(|c| Color32::from_rgb(c[0], c[1], c[2]));
                let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, Id::new("composer-border")));
                // Discord redondea la caja 8 px.
                let path = rounded_path(to_rect(b).shrink(0.5), [8.0 / ppp; 4]);
                if paint_border(&painter, &path, fc.border, fx_ends, 1.5, false, 6.0, ctx.input(|i| i.time), 1.0 / ppp) {
                    ctx.request_repaint_after(Duration::from_millis(33));
                }
            }
        }

        // ---- Efectos del cuadro de mensaje (al escribir y al enviar)
        {
            let fx = shared.rt().composer_fx.clone();
            let d = shared.rt().discord;
            if !fx.is_empty() && d.found && theme::motion() {
                let fc = &cfg.look.composer;
                let ends = fc.ends(cfg.look.palette()).map(|c| Color32::from_rgb(c[0], c[1], c[2]));
                let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, Id::new("composer-fx"))).with_clip_rect(to_rect(d.rect));
                let mut alive = false;
                for f in &fx {
                    let h = f.caret_h as f32 / ppp;
                    alive |= crate::composer::paint(&painter, fc, ends, f.kind, to_pt(f.caret[0], f.caret[1]), h, to_rect(f.rect), now.saturating_duration_since(f.at).as_secs_f32(), f.seed);
                }
                if alive {
                    ctx.request_repaint_after(Duration::from_millis(16));
                } else {
                    shared.rt().composer_fx.clear();
                }
            }
        }

        // ---- Icono propio y reborde en el botón de arriba a la izquierda
        if let Some((home, badge)) = adorn.home {
            // El icono (40 px) está centrado en la fila de 72 px, como los de los servidores.
            let r = to_rect([home[0] + 16, home[1], 40, 40]);
            let hi = &cfg.look.home_icon;
            if hi.enabled {
                self.home_icon_ui(ctx, r, &hi.path, badge);
            }
            let ends = hi.ring_ends(cfg.look.palette()).map(|c| Color32::from_rgb(c[0], c[1], c[2]));
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, Id::new("home-ring")));
            // Pegado al borde del botón (que Discord suaviza medio píxel por fuera).
            if paint_border(&painter, &crate::avatars::squircle_path(r, 1.0), hi.ring, ends, hi.ring_width, true, 4.0, ctx.input(|i| i.time), 1.0 / ctx.pixels_per_point()) {
                ctx.request_repaint_after(Duration::from_millis(33));
            }
        }

        // ---- Marca «Horizon» en la barra de título (clic: abre el panel)
        if let (true, Some(title)) = (cfg.look.brand.enabled, adorn.title) {
            let bar = to_rect(title);
            if let Some(r) = self.brand_ui(ctx, bar, pointer, &cfg.look) {
                hot.push(r);
                if self.clicked(ctx, r) {
                    shared.panel_requested.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
        }

        // ---- Fila «Canales ocultos» encima de la lista de canales
        match adorn.hidden.as_ref().filter(|_| cfg.hidden_badge) {
            Some(h) => {
                let (voice, voice_on) = {
                    let rt = shared.rt();
                    let fresh: HashMap<u64, crate::voice::HiddenVoice> =
                        h.hidden.iter().filter_map(|c| rt.hidden_voice.get(&c.id).filter(|v| v.at.elapsed() < Duration::from_secs(30)).map(|v| (c.id, v.clone()))).collect();
                    (fresh, rt.voice_status == crate::state::ServiceStatus::On)
                };
                let in_voice: usize = voice.values().map(|v| v.members.len()).sum();
                let list = to_rect(h.list);
                // En el hueco entre la cabecera y el primer canal (cuyo texto empieza ~19 px
                // por debajo del borde de la lista).
                let row = Rect::from_min_size(pos2(list.left() + 8.0, list.top() - 6.0), vec2(list.width() - 16.0, 20.0));
                // Solo depuración: HZ_HIDDEN_OPEN la abre sola (para capturas sin hacer clic).
                if cfg!(debug_assertions) && self.hidden_open.is_none() && std::env::var_os("HZ_HIDDEN_OPEN").is_some() {
                    self.hidden_open = Some((h.guild_name.clone(), now));
                }
                let open = self.hidden_open.as_ref().is_some_and(|(g, _)| *g == h.guild_name);
                self.hidden_row_ui(ctx, row, h.hidden.len(), in_voice, open, pointer);
                hot.push(row);
                if self.clicked(ctx, row) {
                    self.hidden_open = if open { None } else { Some((h.guild_name.clone(), now)) };
                }
                if let Some((_, opened)) = self.hidden_open.clone().filter(|_| open) {
                    let status = if !cfg.hidden_voice {
                        Some(tr!("Activa «Quién está en los canales de voz ocultos» en Plugins para verlo aquí.").to_string())
                    } else if !voice_on {
                        Some(tr!("Para ver quién está en los canales de voz ocultos, conecta la voz en «Aplicación de Discord».").to_string())
                    } else if voice.values().any(|v| v.error.is_some()) {
                        Some(tr!("«sin datos»: Discord no dice quién está en ese canal.").to_string())
                    } else {
                        None
                    };
                    let below = Rect::from_min_max(pos2(row.left(), row.bottom() + 4.0), pos2(row.right(), list.bottom() - 8.0));
                    let (r, clicked) = hidden_list_ui(ctx, below, opened, &h.hidden, &voice, status.as_deref(), &mut self.avatars);
                    hot.push(r);
                    // Perfil en Discord (enlace de la app; Discord lo abre como su ventana de perfil).
                    if let Some(u) = clicked {
                        crate::win::open_url(&format!("discord://-/users/{u}"));
                        self.hidden_open = None;
                    }
                }
            }
            None => self.hidden_open = None,
        }

        // ---- Quién está en voz en el servidor bajo el cursor (barra de servidores)
        // Solo depuración: HZ_PEEK_ROW=n, como si el cursor estuviera en esa fila.
        let forced = if cfg!(debug_assertions) { std::env::var("HZ_PEEK_ROW").ok().and_then(|v| v.parse::<usize>().ok()).and_then(|n| adorn.rail.get(n).copied()) } else { None };
        let hovered = forced.or_else(|| adorn.rail_at(cursor)).filter(|(_, g)| cfg.guild_peek && adorn.peek.as_ref().is_some_and(|p| p.0 == *g));
        match (hovered, adorn.peek.as_ref()) {
            (Some((row, g)), Some((_, chans))) => {
                let (open, hidden): (Vec<_>, Vec<_>) = {
                    let rt = shared.rt();
                    let people = |want_hidden: bool| -> Vec<crate::voice::HiddenMember> {
                        chans
                            .iter()
                            .filter(|(_, h)| *h == want_hidden)
                            .filter_map(|(id, _)| rt.hidden_voice.get(id).filter(|v| v.error.is_none() && v.at.elapsed() < Duration::from_secs(30)))
                            .flat_map(|v| v.members.iter().cloned())
                            .collect()
                    };
                    (people(false), people(true))
                };
                if open.is_empty() && hidden.is_empty() {
                    self.peek_open = None;
                } else {
                    let since = match self.peek_open {
                        Some((pg, t)) if pg == g => t,
                        _ => {
                            self.peek_open = Some((g, now));
                            now
                        }
                    };
                    let row = to_rect(row);
                    // Debajo del tooltip de Discord con el nombre del servidor, si ya está; si
                    // no, donde va a salir.
                    let tip = adorn.occluders.iter().map(|o| to_rect(*o)).find(|o| o.left() >= row.right() - 8.0 && o.top() < row.bottom() && o.bottom() > row.top());
                    let at = match tip {
                        Some(t) => pos2(t.left(), t.bottom() + 6.0),
                        None => pos2(row.right() + 6.0, row.center().y + 26.0),
                    };
                    peek_ui(ctx, at, since, &open, &hidden, &mut self.avatars);
                }
            }
            _ => self.peek_open = None,
        }

        // ---- Transición al cambiar de canal o de servidor
        let nav = shared.rt().nav.clone();
        if let Some(nav) = nav {
            if transition(ctx, &cfg.transition, &nav, adorn.main.map(to_rect)) {
                ctx.request_repaint();
            }
        }

        // ---- Marcas de mensajes borrados/editados
        // Lo que Discord tiene flotando encima (menús, perfiles, tooltips) tapa las marcas.
        let occ: Vec<Rect> = adorn.occluders.iter().map(|o| to_rect(*o)).collect();
        let occluded = |p: Pos2| occ.iter().any(|o| o.contains(p));
        let msg_rect = |id: u64| adorn.messages.iter().find(|m| m.id == id).map(|m| m.rect);
        let chat_clip = adorn.chat_clip.map(to_rect).unwrap_or(Rect::EVERYTHING);
        let content_dx = 72.0; // la columna del texto empieza 72 px a la derecha del mensaje
        let mut gaps: Vec<(Pos2, f32, Vec<LogEntry>)> = Vec::new();
        if cfg.deleted_markers {
            for e in log.iter().filter(|e| e.kind == LogKind::Deleted) {
                // El hueco: a mitad de camino entre el mensaje anterior y el siguiente.
                let anchor = match (e.prev_id.and_then(msg_rect), e.next_id.and_then(msg_rect)) {
                    (Some(p), Some(n)) => Some((to_pt(n[0], (p[1] + p[3] + n[1]) / 2), n[2] as f32 / ppp)),
                    (None, Some(n)) => Some((to_pt(n[0], n[1] - 6), n[2] as f32 / ppp)),
                    (Some(p), None) => Some((to_pt(p[0], p[1] + p[3] + 6), p[2] as f32 / ppp)),
                    _ => None,
                };
                let Some((p, w)) = anchor else { continue };
                if !chat_clip.contains(p) {
                    continue;
                }
                match gaps.iter_mut().find(|(gp, _, _)| (gp.y - p.y).abs() < 2.0) {
                    Some(g) => g.2.push(e.clone()),
                    None => gaps.push((p, w, vec![e.clone()])),
                }
            }
        }
        let mut animating = false;
        for (p, w, entries) in gaps.into_iter().filter(|g| !occluded(g.0)) {
            let key = entries[0].message_id;
            let age = now.duration_since(*self.first_seen.entry(key).or_insert(now)).as_secs_f32();
            let a = fade(age, 0.35);
            animating |= a < 1.0;
            let label = if entries.len() == 1 { tr!("Mensaje borrado").to_string() } else { tr!("{} mensajes borrados", entries.len()) };
            let x = p.x + content_dx / ppp;
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, Id::new("marks"))).with_clip_rect(chat_clip);
            // Línea discontinua que marca el hueco.
            let line_end = (p.x + w - 8.0).min(chat_clip.right());
            let mut lx = x;
            while lx < line_end {
                painter.line_segment([pos2(lx, p.y), pos2((lx + 6.0).min(line_end), p.y)], Stroke::new(1.0, col_err().gamma_multiply(0.45 * a)));
                lx += 10.0;
            }
            let rect = self.pill(ctx, &painter, pos2(x, p.y - 9.0 + (1.0 - a) * 6.0), Some(ic::DELETE), &label, col_err().gamma_multiply(0.85), Color32::WHITE, a, pointer);
            hot.push(rect);
            // Solo depuración: HZ_LOG_POPUP=1 abre el primer borrado como si se hubiera pulsado y,
            // con HZ_LOG_POPUP=2, también la confirmación de borrarlo (capturas).
            let forced = cfg!(debug_assertions) && self.popup.is_none() && !self.debug_popup_done && std::env::var_os("HZ_LOG_POPUP").is_some();
            if self.clicked(ctx, rect) || forced {
                self.debug_popup_done |= forced;
                self.popup = Some(Popup { kind: PopupKind::Log(entries), anchor: rect.left_bottom() + vec2(0.0, 6.0), opened: now });
                if forced && std::env::var("HZ_LOG_POPUP").as_deref() == Ok("2") {
                    self.confirm_delete = Some(now);
                }
            }
        }
        if cfg.edited_markers {
            for e in log.iter().filter(|e| e.kind == LogKind::Edited) {
                let Some(r) = msg_rect(e.message_id) else { continue };
                let r = to_rect(r);
                let key = e.message_id ^ 0x5EED;
                let age = now.duration_since(*self.first_seen.entry(key).or_insert(now)).as_secs_f32();
                let a = fade(age, 0.35);
                animating |= a < 1.0;
                let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, Id::new("marks"))).with_clip_rect(chat_clip);
                let pos = pos2(r.right() - 118.0, r.bottom() - 22.0);
                if !chat_clip.contains(pos) || occluded(pos) {
                    continue;
                }
                let rect = self.pill(ctx, &painter, pos, Some(ic::EDIT), tr!("ver original"), col_warn().gamma_multiply(0.9), theme::col_on_accent(), a, pointer);
                hot.push(rect);
                if self.clicked(ctx, rect) {
                    let entries: Vec<LogEntry> = log.iter().filter(|x| x.kind == LogKind::Edited && x.message_id == e.message_id).cloned().collect();
                    self.popup = Some(Popup { kind: PopupKind::Log(entries), anchor: pos2(rect.right() - 380.0, rect.bottom() + 6.0), opened: now });
                }
            }
        }

        // ---- Alt: barra de herramientas sobre el mensaje
        if cfg.message_tools {
            let over_msg = adorn.messages.iter().find(|m| chat_clip.contains(cur) && to_rect(m.rect).contains(cur)).cloned();
            match (&self.tools, alt, over_msg) {
                (_, true, Some(m)) => self.tools = Some((m, now)),
                (Some(_), _, _) => {}
                _ => {}
            }
            if let Some((m, seen)) = self.tools.clone() {
                // Sigue en pantalla mientras está vivo el mensaje y el cursor anda cerca.
                let still = adorn.messages.iter().find(|x| x.id == m.id).cloned();
                match still {
                    Some(m) => {
                        let r = to_rect(m.rect);
                        let bar = self.tools_ui(ctx, shared, r, &m, adorn.account, pointer, now);
                        let near = bar.expand(10.0).contains(cur) || (alt && r.contains(cur));
                        if near {
                            self.tools = Some((m, now));
                        } else if seen.elapsed() > Duration::from_millis(500) {
                            self.tools = None;
                        }
                        if self.tools.is_some() {
                            hot.push(bar);
                        }
                    }
                    None => self.tools = None,
                }
            }
        }

        // ---- Alt: tarjeta de usuario
        if cfg.user_cards && alt && self.popup.is_none() {
            if let Some(t) = adorn.users.iter().find(|t| to_rect(t.rect).contains(cur)) {
                if self.card_asked != Some(t.user) {
                    self.card_asked = Some(t.user);
                    shared.uia(UiaReq::Card(t.user));
                }
                if let Some((r, c)) = card.as_ref().filter(|(r, _)| *r == t.user) {
                    let deleted = shared.rt().msg_log.iter().filter(|e| e.kind == LogKind::Deleted && e.author_id == r.user).count();
                    card_ui(ctx, to_rect(t.rect), c, deleted);
                }
            }
        }

        // ---- Copia pendiente (esperaba el texto del mensaje)
        if let (Some(id), Some((did, v))) = (self.pending_copy, detail.as_ref()) {
            if id == *did {
                self.pending_copy = None;
                let text = v["content"].as_str().unwrap_or("").to_string();
                if text.is_empty() {
                    shared.toast(ToastKind::Info, tr!("Ese mensaje no tiene texto (solo adjuntos o embeds)."));
                } else {
                    ctx.copy_text(text);
                    shared.toast(ToastKind::Success, tr!("Texto del mensaje copiado"));
                }
            }
        }

        // ---- Volumen hasta 1000 %: clic derecho en alguien de tu llamada
        if let Some(rect) = self.volume_card(ctx, shared, &adorn, origin, ppp) {
            hot.push(rect);
        }

        // ---- Popup
        if shared.outside_click.swap(false, Ordering::Relaxed) || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.popup = None;
            self.hidden_open = None;
        }
        // Solo depuración: HZ_TRANSLATE_DEMO=texto abre el popup de traducción con ese texto
        // en el centro de Discord (capturas).
        if cfg!(debug_assertions) && self.popup.is_none() && !self.debug_popup_done {
            if let Ok(text) = std::env::var("HZ_TRANSLATE_DEMO") {
                self.debug_popup_done = true;
                let state = Arc::new(Mutex::new(Translation::Loading));
                let to = shared.cfg().translate_to.clone();
                self.start_translation(shared, &state, text.clone(), to.clone());
                let anchor = ctx.screen_rect().center() - vec2(190.0, 120.0);
                self.popup = Some(Popup { kind: PopupKind::Translate { msg: 0, state, to, source: Some(text) }, anchor, opened: now });
            }
        }
        if let Some(rect) = self.popup_ui(ctx, shared, detail.as_ref()) {
            hot.push(rect);
        }
        if self.first_seen.len() > 500 {
            self.first_seen.clear();
        }
        if animating {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        hot.into_iter()
            .map(|r| {
                let x = origin[0] + (r.left() * ppp) as i32;
                let y = origin[1] + (r.top() * ppp) as i32;
                [x, y, (r.width() * ppp).ceil() as i32, (r.height() * ppp).ceil() as i32]
            })
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn pill(&self, ctx: &egui::Context, painter: &egui::Painter, pos: Pos2, glyph: Option<&str>, label: &str, fill: Color32, fg: Color32, a: f32, pointer: Option<Pos2>) -> Rect {
        let galley = painter.layout_no_wrap(label.to_string(), egui::FontId::proportional(11.5), fg);
        let icon_w = if glyph.is_some() { 16.0 } else { 0.0 };
        let rect = Rect::from_min_size(pos, vec2(galley.size().x + 16.0 + icon_w, 20.0));
        let hovered = pointer.is_some_and(|p| rect.contains(p));
        let fill = if hovered { theme::lerp(fill, Color32::WHITE, 0.15) } else { fill };
        painter.rect_filled(rect, 5.0, fill.gamma_multiply(a));
        let mut x = rect.min.x + 8.0;
        if let Some(g) = glyph {
            painter.text(pos2(x, rect.center().y), egui::Align2::LEFT_CENTER, g, theme::icon_font(11.0), fg.gamma_multiply(a));
            x += icon_w;
        }
        painter.galley(pos2(x, rect.center().y - galley.size().y / 2.0), galley, fg.gamma_multiply(a));
        if hovered {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        rect
    }

    fn clicked(&self, ctx: &egui::Context, rect: Rect) -> bool {
        ctx.input(|i| i.pointer.primary_clicked() && i.pointer.interact_pos().is_some_and(|p| rect.contains(p)))
    }

    /// Barra «Traducir · Copiar · Datos» encima del mensaje. Devuelve su rectángulo.
    #[allow(clippy::too_many_arguments)]
    fn tools_ui(&mut self, ctx: &egui::Context, shared: &SharedRef, msg: Rect, m: &MsgRect, account: Option<u64>, pointer: Option<Pos2>, now: Instant) -> Rect {
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::new("tools")));
        let items = [(ic::TRANSLATE, tr!("Traducir")), (ic::COPY, tr!("Copiar texto")), (ic::CODE, tr!("Datos"))];
        // A la izquierda de la barra de acciones de Discord (que ocupa ~260 px a la derecha).
        let mut widths = Vec::new();
        for (_, l) in items {
            widths.push(painter.layout_no_wrap(l.to_string(), egui::FontId::proportional(12.5), col_text()).size().x + 34.0);
        }
        let total: f32 = widths.iter().sum::<f32>() + 8.0;
        let top = (msg.top() - 26.0).max(4.0);
        let bar = Rect::from_min_size(pos2((msg.right() - 280.0 - total).max(msg.left() + 60.0), top), vec2(total, 30.0));
        painter.rect(bar, 7.0, theme::col_card(), Stroke::new(1.0, col_border()), egui::StrokeKind::Inside);
        let mut x = bar.left() + 4.0;
        for (i, (glyph, label)) in items.iter().enumerate() {
            let r = Rect::from_min_size(pos2(x, bar.top() + 3.0), vec2(widths[i], 24.0));
            let hovered = pointer.is_some_and(|p| r.contains(p));
            if hovered {
                painter.rect_filled(r, 5.0, theme::col_card_hi());
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let col = if hovered { Color32::WHITE } else { col_text() };
            painter.text(pos2(r.left() + 10.0, r.center().y), egui::Align2::LEFT_CENTER, *glyph, theme::icon_font(12.5), if hovered { accent() } else { col_muted() });
            painter.text(pos2(r.left() + 28.0, r.center().y), egui::Align2::LEFT_CENTER, *label, egui::FontId::proportional(12.5), col);
            if self.clicked(ctx, r) {
                if let Some(account) = account {
                    shared.rt().msg_detail = None;
                    shared.uia(UiaReq::Message { account, channel: m.channel, id: m.id });
                    let anchor = pos2(bar.left(), bar.bottom() + 6.0);
                    match i {
                        0 => {
                            self.popup = Some(Popup {
                                kind: PopupKind::Translate { msg: m.id, state: Arc::new(Mutex::new(Translation::WaitingText)), to: shared.cfg().translate_to.clone(), source: None },
                                anchor,
                                opened: now,
                            })
                        }
                        1 => self.pending_copy = Some(m.id),
                        _ => self.popup = Some(Popup { kind: PopupKind::Raw { msg: m.id }, anchor, opened: now }),
                    }
                }
            }
            x += widths[i];
        }
        bar
    }

    /// Traduce `text` a `to` en segundo plano y deja el resultado en `state`.
    fn start_translation(&self, shared: &SharedRef, state: &Arc<Mutex<Translation>>, text: String, to: String) {
        *state.lock().unwrap() = Translation::Loading;
        let (st, sh) = (state.clone(), shared.clone());
        self.rt.spawn(async move {
            let r = match crate::bot::translate(&text, &to).await {
                Ok((t, from)) => Translation::Done { text: t, from },
                Err(e) => Translation::Error(tr!("No se pudo traducir: {}", e)),
            };
            *st.lock().unwrap() = r;
            sh.repaint();
        });
    }

    /// Clic derecho en alguien de tu llamada (lista de voz de la barra lateral, miembros o
    /// chat): al lado del menú de Discord, una tarjeta con su volumen de 0 a 1000 %. Discord no
    /// se toca: la tarjeta es del overlay y el volumen lo aplica `voice.rs`.
    fn volume_card(&mut self, ctx: &egui::Context, shared: &SharedRef, adorn: &crate::uia::Adorn, origin: [i32; 2], ppp: f32) -> Option<Rect> {
        let (click, call, write) = {
            let mut rt = shared.rt();
            (rt.right_click.take(), rt.voice.clone(), rt.voice_write)
        };
        let boost = shared.cfg().boost.clone();
        // Solo depuración: HZ_BOOST_DEMO abre la tarjeta con una persona de prueba (capturas).
        let demo = cfg!(debug_assertions) && std::env::var_os("HZ_BOOST_DEMO").is_some();
        let (call, write) = if demo {
            let member = crate::voice::VoiceMember { id: 1, name: "Demo".into(), color: None, speaking: false, muted: false, deaf: false, last_spoke: None, avatar: String::new(), volume: 100.0 };
            if self.vol.is_none() {
                let s = ctx.screen_rect().center();
                self.vol = Some((1, "Demo".into(), [origin[0] + (s.x * ppp) as i32, origin[1] + (s.y * ppp) as i32]));
            }
            (Some(crate::voice::VoiceView { members: vec![member], ..Default::default() }), true)
        } else {
            (call, write)
        };
        if !(boost.enabled || demo) || call.is_none() {
            self.vol = None;
            return None;
        }
        let call = call?;
        if let Some(p) = click {
            // ¿A quién? Fila de la lista de voz (nombre más avatar a su izquierda) o un nombre
            // de la lista de miembros o del chat.
            let side = adorn.side_clip;
            let in_row = |r: [i32; 4]| {
                let (x0, x1) = side.map_or((r[0] - 60, r[0] + r[2] + 200), |s| (s[0], s[0] + s[2]));
                p[1] >= r[1] - 8 && p[1] < r[1] + r[3] + 8 && p[0] >= x0 && p[0] < x1
            };
            let uid = adorn
                .voice
                .iter()
                .filter(|v| in_row(v.rect))
                .find_map(|v| v.uid)
                .or_else(|| adorn.users.iter().find(|u| p[0] >= u.rect[0] && p[1] >= u.rect[1] && p[0] < u.rect[0] + u.rect[2] && p[1] < u.rect[1] + u.rect[3]).map(|u| u.user.user));
            self.vol = uid.filter(|u| *u != call.me).and_then(|u| call.members.iter().find(|m| m.id == u)).map(|m| (m.id, m.name.clone(), p));
        }
        let (uid, name, p) = self.vol.clone()?;
        // Se fue de la llamada, clic fuera o Esc: se cierra.
        if !call.members.iter().any(|m| m.id == uid) || shared.outside_click.load(Ordering::Relaxed) || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.vol = None;
            return None;
        }
        let to_pt = |x: i32, y: i32| pos2((x - origin[0]) as f32 / ppp, (y - origin[1]) as f32 / ppp);
        const W: f32 = 260.0;
        // Al lado del menú de Discord (lo que flota sobre su interfaz junto al clic); hasta que
        // se lee, se supone que se abre a la derecha del clic.
        let menu = adorn.occluders.iter().find(|o| p[0] >= o[0] - 4 && p[0] <= o[0] + o[2] + 4 && p[1] >= o[1] - 4 && p[1] <= o[1] + o[3] + 4).copied();
        let (left, right, top) = match menu {
            Some(m) => (to_pt(m[0], m[1]).x, to_pt(m[0] + m[2], m[1]).x, to_pt(m[0], m[1]).y),
            None => {
                let c = to_pt(p[0], p[1]);
                (c.x, c.x + 230.0, c.y)
            }
        };
        let screen = ctx.screen_rect();
        let x = if left - W - 8.0 >= screen.left() + 4.0 { left - W - 8.0 } else { (right + 8.0).min(screen.right() - W - 4.0) };
        let pos = pos2(x, top.clamp(screen.top() + 4.0, (screen.bottom() - 150.0).max(screen.top() + 4.0)));
        let key = uid.to_string();
        let set = boost.levels.get(&key).copied();
        let mut val = set.unwrap_or(100);
        let mut change: Option<Option<u32>> = None;
        let mut close = false;
        let resp = egui::Area::new(Id::new("boost-card"))
            .fixed_pos(pos)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(Color32::from_rgb(0x10, 0x15, 0x22))
                    .stroke(Stroke::new(1.0, col_border()))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(12))
                    .shadow(egui::epaint::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(140) })
                    .show(ui, |ui| {
                        ui.set_width(W - 24.0);
                        ui.horizontal(|ui| {
                            ui.label(theme::icon(ic::VOLUME, 14.0).color(accent()));
                            ui.add(egui::Label::new(theme::semibold(theme::drawable(ui, &name, 14.0), 14.0).color(col_text())).truncate());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.add(egui::Button::new(theme::icon(ic::CLOSE, 11.0).color(col_muted())).frame(false)).on_hover_text(tr!("Cerrar (Esc)")).clicked() {
                                    close = true;
                                }
                            });
                        });
                        if !write {
                            ui.label(egui::RichText::new(tr!("Falta el permiso para cambiar volúmenes: dalo en Horizon, Plugins, «Volumen hasta 1000 %».")).color(col_warn()).size(12.0));
                            return;
                        }
                        ui.spacing_mut().slider_width = W - 24.0 - 70.0;
                        let r = ui.add(egui::Slider::new(&mut val, 0..=1000).suffix(" %").step_by(5.0));
                        r.widget_info(|| egui::WidgetInfo::slider(true, val as f64, tr!("Volumen de {}", name)));
                        if r.changed() {
                            change = Some(Some(val));
                        }
                        ui.horizontal(|ui| {
                            let hint = if val > 200 { tr!("Por encima del 200 % amplifica Horizon") } else { tr!("Hasta el 200 % lo hace Discord") };
                            ui.label(theme::muted(hint).size(11.5));
                            if set.is_some() {
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if theme::icon_button(ui, ic::REFRESH, tr!("Dejar el volumen de Discord")).clicked() {
                                        change = Some(None);
                                    }
                                });
                            }
                        });
                    });
            });
        if let Some(c) = change {
            shared.edit_cfg(|cfg| match c {
                Some(v) => {
                    cfg.boost.levels.insert(key, v);
                }
                None => {
                    cfg.boost.levels.remove(&key);
                }
            });
        }
        if close {
            self.vol = None;
        }
        Some(resp.response.rect)
    }

    fn popup_ui(&mut self, ctx: &egui::Context, shared: &SharedRef, detail: Option<&(u64, serde_json::Value)>) -> Option<Rect> {
        // Arranca la traducción en cuanto llega el texto del mensaje.
        let mut start: Option<(Arc<Mutex<Translation>>, String, String)> = None;
        if let Some(Popup { kind: PopupKind::Translate { msg, state, to, source }, .. }) = &mut self.popup {
            let waiting = matches!(*state.lock().unwrap(), Translation::WaitingText);
            if let (true, Some((id, v))) = (waiting, detail) {
                if id == msg {
                    let text = v["content"].as_str().unwrap_or("").to_string();
                    if text.trim().is_empty() {
                        *state.lock().unwrap() = Translation::Error(tr!("Este mensaje no tiene texto que traducir.").into());
                    } else {
                        *source = Some(text.clone());
                        start = Some((state.clone(), text, to.clone()));
                    }
                }
            }
        }
        if let Some((state, text, to)) = start {
            self.start_translation(shared, &state, text, to);
        }
        let popup = self.popup.as_ref()?;
        let a = fade(popup.opened.elapsed().as_secs_f32(), 0.18);
        if a < 1.0 {
            ctx.request_repaint();
        }
        let mut relang: Option<String> = None;
        let screen = ctx.screen_rect();
        let anchor = pos2(popup.anchor.x.clamp(8.0, (screen.right() - 410.0).max(8.0)), popup.anchor.y.min(screen.bottom() - 140.0));
        let mut close = false;
        let ctx_img = ctx.clone();
        let embed_imgs = &mut self.embed_imgs;
        let mut frame = |u: &str| embed_imgs.frame(&ctx_img, u);
        let resp = egui::Area::new(Id::new("mark-popup"))
            .fixed_pos(anchor + vec2(0.0, (1.0 - a) * 8.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.set_opacity(a);
                egui::Frame::new()
                    .fill(Color32::from_rgb(0x10, 0x15, 0x22))
                    .stroke(Stroke::new(1.0, col_border()))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(14))
                    // Única sombra del overlay: el popup flota sobre Discord y debe separarse de él.
                    .shadow(egui::epaint::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(140) })
                    .show(ui, |ui| {
                        ui.set_width(380.0);
                        let (glyph, title, col) = match &popup.kind {
                            PopupKind::Log(e) if e.first().is_some_and(|e| e.kind == LogKind::Edited) => (ic::EDIT, tr!("Mensaje editado").to_string(), col_warn()),
                            PopupKind::Log(_) => (ic::DELETE, tr!("Mensaje borrado").to_string(), col_err()),
                            PopupKind::Translate { .. } => (ic::TRANSLATE, tr!("Traducción").to_string(), accent()),
                            PopupKind::Raw { .. } => (ic::CODE, tr!("Datos del mensaje").to_string(), accent()),
                        };
                        ui.horizontal(|ui| {
                            ui.label(theme::icon(glyph, 15.0).color(col));
                            ui.add(egui::Label::new(theme::semibold(title, 15.0).color(col_text())).truncate());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.add(egui::Button::new(theme::icon(ic::CLOSE, 11.0).color(col_muted())).frame(false)).on_hover_text(tr!("Cerrar (Esc)")).clicked() {
                                    close = true;
                                }
                            });
                        });
                        ui.add_space(2.0);
                        match &popup.kind {
                            PopupKind::Log(entries) => {
                                log_body(ui, entries, &mut frame);
                                // Borrar del registro, con confirmación en el mismo popup.
                                ui.add_space(8.0);
                                ui.separator();
                                let asking = self.confirm_delete == Some(popup.opened);
                                if !asking {
                                    ui.horizontal(|ui| {
                                        let label = if entries.len() > 1 { tr!("Borrar estas {} del registro", entries.len()) } else { tr!("Borrar del registro").to_string() };
                                        let b = ui.add(egui::Button::new(theme::icon_text(ic::DELETE, &label, 13.0, col_err())).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0, col_err().gamma_multiply(0.5))));
                                        if b.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                            self.confirm_delete = Some(popup.opened);
                                        }
                                    });
                                } else {
                                    let q = if entries.len() > 1 { tr!("¿Borrar {} entradas del registro? No se puede deshacer.", entries.len()) } else { tr!("¿Borrar esta entrada del registro? No se puede deshacer.").to_string() };
                                    ui.label(egui::RichText::new(q).color(col_text()).size(13.0));
                                    ui.horizontal(|ui| {
                                        let yes = ui.add(egui::Button::new(theme::icon_text(ic::DELETE, tr!("Borrar"), 13.0, Color32::WHITE)).fill(col_err().gamma_multiply(0.85)));
                                        if yes.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                            let keys: Vec<crate::dcache::LogKey> = entries.iter().map(|e| e.key()).collect();
                                            crate::dcache::forget_logs(shared, &keys);
                                            close = true;
                                        }
                                        if ui.button(tr!("Cancelar")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                            self.confirm_delete = None;
                                        }
                                    });
                                }
                            }
                            PopupKind::Translate { state, to, source, .. } => {
                                translate_body(ui, &state.lock().unwrap().clone());
                                // Otro idioma solo para este mensaje (el de Ajustes no cambia).
                                if source.is_some() {
                                    ui.add_space(6.0);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                                        ui.label(theme::muted(tr!("Traducir a")).size(12.0));
                                        for (code, name) in TRANSLATE_LANGS {
                                            let on = to.eq_ignore_ascii_case(code);
                                            let shown = theme::drawable(ui, name, 12.0);
                                            let label = if shown.trim().is_empty() { code.to_string() } else { shown };
                                            let b = egui::Button::new(egui::RichText::new(label).size(12.0).color(if on { theme::col_on_accent() } else { col_text() }))
                                                .fill(if on { accent() } else { Color32::from_white_alpha(8) })
                                                .corner_radius(CornerRadius::same(5))
                                                .small();
                                            let r = ui.add(b).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(code.to_string());
                                            if r.clicked() && !on {
                                                relang = Some(code.to_string());
                                            }
                                        }
                                    });
                                }
                            }
                            PopupKind::Raw { msg } => raw_body(ui, detail.filter(|(id, _)| id == msg).map(|(_, v)| v)),
                        }
                    });
            });
        if close {
            self.popup = None;
            self.confirm_delete = None;
        }
        if let (Some(lang), Some(Popup { kind: PopupKind::Translate { state, to, source: Some(text), .. }, .. })) = (relang, &mut self.popup) {
            *to = lang.clone();
            let (state, text) = (state.clone(), text.clone());
            self.start_translation(shared, &state, text, lang);
        }
        Some(resp.response.rect)
    }
}

fn quote(ui: &mut egui::Ui, text: &str, accent: Color32) {
    let resp = egui::Frame::new()
        .fill(Color32::from_white_alpha(7))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin { left: 12, right: 8, top: 6, bottom: 6 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new(text).color(col_text()).size(14.0));
        });
    // Barra lateral: indica si es el texto original (ámbar) o el borrado (rojo); no es decoración.
    let r = resp.response.rect;
    ui.painter().rect_filled(Rect::from_min_size(r.min + vec2(3.0, 6.0), vec2(2.0, r.height() - 12.0)), 1.0, accent);
}

fn log_body(ui: &mut egui::Ui, entries: &[LogEntry], frame: &mut dyn FnMut(&str) -> Option<crate::avatars::Frame>) {
    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
        for e in entries {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(theme::semibold(&e.author, 14.0).color(col_text()));
                let sent = chrono::DateTime::parse_from_rfc3339(&e.sent_at).map(|d| d.with_timezone(&chrono::Local).format("%d/%m %H:%M").to_string()).unwrap_or_default();
                ui.label(theme::muted(tr!("enviado {}", sent)));
            });
            if let Some(d) = chrono::DateTime::from_timestamp(e.at, 0) {
                let when = util::relative(d.with_timezone(&chrono::Local));
                let extra = if e.seen_on_screen { tr!(" · confirmado en pantalla") } else { "" };
                let text = if e.kind == LogKind::Edited { tr!("editado {}{}", when, extra) } else { tr!("borrado {}{}", when, extra) };
                ui.label(theme::muted(text).size(12.0));
            }
            match &e.new_content {
                Some(new) => {
                    ui.label(theme::muted(tr!("Original")).size(12.0));
                    quote(ui, &e.content, col_warn());
                    ui.label(theme::muted(tr!("Ahora")).size(12.0));
                    quote(ui, new, accent());
                }
                None if !e.content.is_empty() => quote(ui, &e.content, col_err()),
                None => {}
            }
            // Debajo del texto (con su enlace), la vista previa, como en Discord.
            for em in &e.embeds {
                ui.add_space(4.0);
                crate::embed::ui(ui, em, ui.available_width().min(352.0), frame);
            }
            for att in &e.attachments {
                if att.starts_with("http") {
                    let name = att.rsplit('/').next().unwrap_or(att).split('?').next().unwrap_or("").to_string();
                    ui.hyperlink_to(egui::RichText::new(tr!("Adjunto: {}", name)).size(13.0), att);
                } else {
                    ui.label(theme::muted(att));
                }
            }
            if !e.content.is_empty() && ui.add(egui::Button::new(theme::icon_text(ic::COPY, tr!("Copiar texto"), 12.5, col_text())).small()).clicked() {
                ui.ctx().copy_text(e.content.clone());
            }
            ui.separator();
        }
    });
}

impl Marks {
    /// Fila «Canales ocultos» pegada encima de la lista de canales (ShowHiddenChannels).
    #[allow(clippy::too_many_arguments)]
    fn hidden_row_ui(&self, ctx: &egui::Context, row: Rect, n: usize, in_voice: usize, open: bool, pointer: Option<Pos2>) {
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, Id::new("hidden-row")));
        let hovered = pointer.is_some_and(|p| row.contains(p));
        let fill = if hovered || open { theme::col_card_hi() } else { theme::col_card() };
        painter.rect(row, 6.0, fill, Stroke::new(1.0, if open { accent().gamma_multiply(0.6) } else { col_border() }), egui::StrokeKind::Inside);
        let cy = row.center().y;
        painter.text(pos2(row.left() + 9.0, cy), egui::Align2::LEFT_CENTER, ic::LOCK, theme::icon_font(11.0), if open { accent() } else { col_muted() });
        painter.text(pos2(row.left() + 26.0, cy), egui::Align2::LEFT_CENTER, tr!("Canales ocultos"), egui::FontId::proportional(12.5), col_text());
        // De derecha a izquierda: flecha, número de canales y, si hay alguien, gente en voz.
        let mut x = row.right() - 8.0;
        painter.text(pos2(x, cy), egui::Align2::RIGHT_CENTER, if open { ic::CHEVRON_UP } else { ic::CHEVRON_DOWN }, theme::icon_font(10.0), col_muted());
        x -= 18.0;
        let count = painter.layout_no_wrap(n.to_string(), egui::FontId::proportional(11.5), col_text());
        let pill = Rect::from_min_size(pos2(x - count.size().x - 10.0, cy - 8.0), vec2(count.size().x + 10.0, 16.0));
        painter.rect_filled(pill, 4.0, Color32::from_white_alpha(14));
        painter.galley(pos2(pill.left() + 5.0, cy - count.size().y / 2.0), count, col_text());
        x = pill.left() - 8.0;
        if in_voice > 0 {
            // Verde: hay gente conectada ahora mismo en algún canal de voz oculto.
            let g = painter.layout_no_wrap(in_voice.to_string(), egui::FontId::proportional(11.5), theme::col_ok());
            painter.galley(pos2(x - g.size().x, cy - g.size().y / 2.0), g.clone(), theme::col_ok());
            painter.text(pos2(x - g.size().x - 3.0, cy), egui::Align2::RIGHT_CENTER, ic::VOLUME, theme::icon_font(11.0), theme::col_ok());
        }
        if hovered {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }
}

/// Una persona en un canal de voz oculto, como la pinta Discord en su lista de voz: avatar,
/// nombre con el color de su rol e iconos de micro y audio. Devuelve si se ha hecho clic.
fn hidden_member_ui(ui: &mut egui::Ui, m: &crate::voice::HiddenMember, avatars: &mut crate::avatars::Avatars) -> bool {
    let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), egui::Sense::click());
    let resp = resp.on_hover_text(tr!("Abrir su perfil en Discord"));
    if resp.hovered() {
        ui.painter().rect_filled(row, 4.0, Color32::from_white_alpha(10));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let p = ui.painter();
    // Sangría como la de Discord bajo el nombre del canal.
    let av = Rect::from_center_size(pos2(row.left() + 34.0, row.center().y), vec2(24.0, 24.0));
    match avatars.frame(ui.ctx(), &m.avatar) {
        Some(f) => {
            p.add(egui::epaint::RectShape::filled(av, 12.0, Color32::WHITE).with_texture(f.tex, f.uv));
        }
        None => {
            p.circle_filled(av.center(), 12.0, Color32::from_white_alpha(18));
        }
    }
    let col = m.color.map(theme::rgb).unwrap_or(Color32::from_rgb(0xB5, 0xBA, 0xC1));
    // Iconos de estado a la derecha; el nombre se corta antes de llegar a ellos.
    let mut right = row.right() - 6.0;
    for (on, glyph) in [(m.deaf, ic::DEAF), (m.muted, ic::MIC_OFF)] {
        if on {
            p.text(pos2(right, row.center().y), egui::Align2::RIGHT_CENTER, glyph, theme::icon_font(13.0), col_muted());
            right -= 20.0;
        }
    }
    let name_left = av.right() + 8.0;
    let galley = p.layout(m.name.clone(), egui::FontId::new(13.5, egui::FontFamily::Name("semibold".into())), col, f32::INFINITY);
    let clip = Rect::from_min_max(pos2(name_left, row.top()), pos2(right - 4.0, row.bottom()));
    p.with_clip_rect(clip).galley(pos2(name_left, row.center().y - galley.size().y / 2.0), galley, col);
    resp.clicked()
}

/// Tarjeta junto a un servidor de la barra: una fila con las caras de quien está en voz y
/// otra con las de quien está en canales de voz ocultos, como el tooltip de Discord.
fn peek_ui(ctx: &egui::Context, at: Pos2, since: Instant, open: &[crate::voice::HiddenMember], hidden: &[crate::voice::HiddenMember], avatars: &mut crate::avatars::Avatars) {
    const SHOWN: usize = 6;
    const FACE: f32 = 22.0;
    const STEP: f32 = 16.0;
    let a = fade(since.elapsed().as_secs_f32(), 0.14);
    if a < 1.0 {
        ctx.request_repaint();
    }
    let bg = Color32::from_rgb(0x10, 0x15, 0x22);
    egui::Area::new(Id::new("guild-peek"))
        .fixed_pos(at + vec2((1.0 - a) * -6.0, 0.0))
        .order(egui::Order::Foreground)
        .interactable(false)
        .show(ctx, |ui| {
            ui.set_opacity(a);
            egui::Frame::new()
                .fill(bg)
                .stroke(Stroke::new(1.0, col_border()))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(9, 7))
                .shadow(egui::epaint::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(120) })
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;
                    for (glyph, people, col) in [(ic::VOLUME, open, theme::col_ok()), (ic::LOCK, hidden, accent())] {
                        if people.is_empty() {
                            continue;
                        }
                        let extra = people.len().saturating_sub(SHOWN);
                        let faces = people.len().min(SHOWN);
                        let more = (extra > 0).then(|| ui.painter().layout_no_wrap(format!("+{extra}"), egui::FontId::proportional(11.5), col_muted()));
                        let w = 20.0 + FACE + STEP * (faces as f32 - 1.0) + more.as_ref().map_or(0.0, |g| g.size().x + 6.0);
                        let (r, _) = ui.allocate_exact_size(vec2(w, FACE), egui::Sense::hover());
                        let p = ui.painter();
                        p.text(pos2(r.left(), r.center().y), egui::Align2::LEFT_CENTER, glyph, theme::icon_font(12.0), col);
                        // De derecha a izquierda, para que la primera cara quede encima.
                        for (i, m) in people.iter().take(faces).enumerate().rev() {
                            let c = pos2(r.left() + 20.0 + FACE / 2.0 + STEP * i as f32, r.center().y);
                            // Anillo del color de la tarjeta: separa las caras, como Discord.
                            p.circle_filled(c, FACE / 2.0 + 2.0, bg);
                            let av = Rect::from_center_size(c, vec2(FACE, FACE));
                            match avatars.frame(ctx, &m.avatar) {
                                Some(f) => {
                                    p.add(egui::epaint::RectShape::filled(av, FACE / 2.0, Color32::WHITE).with_texture(f.tex, f.uv));
                                }
                                None => {
                                    p.circle_filled(c, FACE / 2.0, Color32::from_white_alpha(18));
                                }
                            }
                        }
                        if let Some(g) = more {
                            let x = r.left() + 20.0 + FACE + STEP * (faces as f32 - 1.0) + 6.0;
                            p.galley(pos2(x, r.center().y - g.size().y / 2.0), g, col_muted());
                        }
                    }
                });
        });
}

/// Lista desplegada de canales ocultos, con quién está en los de voz. Devuelve su rectángulo
/// y la persona en la que se ha hecho clic.
#[allow(clippy::too_many_arguments)]
fn hidden_list_ui(
    ctx: &egui::Context,
    space: Rect,
    opened: Instant,
    channels: &[HiddenChannel],
    voice: &HashMap<u64, crate::voice::HiddenVoice>,
    status: Option<&str>,
    avatars: &mut crate::avatars::Avatars,
) -> (Rect, Option<u64>) {
    let a = fade(opened.elapsed().as_secs_f32(), 0.16);
    if a < 1.0 {
        ctx.request_repaint();
    }
    let mut clicked = None;
    let resp = egui::Area::new(Id::new("hidden-list"))
        .fixed_pos(space.min + vec2(0.0, (1.0 - a) * -6.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            ui.set_opacity(a);
            egui::Frame::new()
                .fill(Color32::from_rgb(0x10, 0x15, 0x22))
                .stroke(Stroke::new(1.0, col_border()))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(10, 8))
                .shadow(egui::epaint::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(140) })
                .show(ui, |ui| {
                    ui.set_width(space.width() - 20.0);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    // Barra fina siempre visible dentro del cuadro: así se ve que hay más canales.
                    ui.spacing_mut().scroll = egui::style::ScrollStyle::thin();
                    // Ancho fijo: si no, el área se encoge al nombre más largo y la barra de scroll queda
                    // pegada a los canales, en mitad del cuadro.
                    egui::ScrollArea::vertical().auto_shrink([false, true]).max_height((space.height() - 60.0).max(120.0)).show(ui, |ui| {
                        let mut last_cat = None;
                        for c in channels {
                            if last_cat != Some(&c.category) {
                                last_cat = Some(&c.category);
                                ui.add_space(6.0);
                                let cat = if c.category.is_empty() { tr!("Sin categoría").to_string() } else { theme::drawable(ui, &c.category, 11.5) };
                                ui.label(theme::semibold(&cat, 11.5).color(col_muted()));
                            }
                            let is_voice = matches!(c.kind, 2 | 13);
                            let probe = voice.get(&c.id);
                            let people = probe.filter(|v| v.error.is_none()).map(|v| &v.members);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                let glyph = if is_voice { theme::icon(ic::VOLUME, 12.0) } else { egui::RichText::new("#").size(14.0) };
                                let col = if people.is_some_and(|p| !p.is_empty()) { theme::col_ok() } else { col_muted() };
                                ui.label(glyph.color(col));
                                // Sin nombre real (Discord no lo manda): en cursiva y apagado.
                                let shown = theme::drawable(ui, &c.name, 13.5);
                                let name = if c.redacted { egui::RichText::new(shown).italics().color(col_muted()) } else { egui::RichText::new(shown).color(col_text()) };
                                ui.add(egui::Label::new(name.size(13.5)).truncate());
                                if let Some(p) = people.filter(|p| !p.is_empty()) {
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.label(egui::RichText::new(tr!("{} en voz", p.len())).color(theme::col_ok()).size(11.5));
                                    });
                                } else if probe.is_some_and(|v| v.error.is_some()) {
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.label(theme::muted(tr!("sin datos")).size(11.5));
                                    });
                                }
                            });
                            if let Some(p) = people {
                                for m in p {
                                    if hidden_member_ui(ui, m, avatars) {
                                        clicked = Some(m.id);
                                    }
                                }
                            }
                            if !c.topic.is_empty() {
                                ui.horizontal(|ui| {
                                    ui.add_space(22.0);
                                    ui.add(egui::Label::new(theme::muted(&c.topic).size(11.5)).wrap());
                                });
                            }
                        }
                    });
                    if let Some(s) = status {
                        ui.add_space(6.0);
                        ui.label(egui::RichText::new(s).color(col_warn()).size(11.5));
                    }
                });
        });
    (resp.response.rect, clicked)
}

/// Transición al cambiar de canal o servidor. `main`: zona de contenido. Devuelve si sigue
/// animándose.
fn transition(ctx: &egui::Context, cfg: &crate::config::TransitionCfg, nav: &crate::state::NavEvent, main: Option<Rect>) -> bool {
    use crate::config::TransitionStyle;
    let age = nav.at.elapsed().as_secs_f32();
    let dur = (cfg.ms as f32 / 1000.0).max(0.05);
    let chip_total = 1.4;
    let mut running = false;
    let layer = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::new("transition")));
    let accent = Color32::from_rgb(cfg.color[0], cfg.color[1], cfg.color[2]);
    let veil = nav.bg.map(|c| Color32::from_rgb(c[0], c[1], c[2])).unwrap_or(theme::col_bg());
    let k = cfg.strength.clamp(0.0, 1.0);
    if let (Some(m), true, true) = (main, theme::motion(), age < dur) {
        running = true;
        let raw = age / dur;
        let t = ease(raw);
        let painter = layer.with_clip_rect(m);
        match cfg.style {
            TransitionStyle::Off => {}
            TransitionStyle::Fade => {
                painter.rect_filled(m, 0.0, veil.gamma_multiply(k * (1.0 - t)));
                // Línea del color elegido que se abre desde el centro: marca el cambio.
                let half = m.width() / 2.0 * t;
                let line = Rect::from_min_max(pos2(m.center().x - half, m.top()), pos2(m.center().x + half, m.top() + 2.0));
                painter.rect_filled(line, 1.0, accent.gamma_multiply(1.0 - t));
            }
            TransitionStyle::Prism => {
                // Rombo que crece desde el centro hasta pasar las esquinas (ease in-out: arranca
                // suave, se abre rápido y frena al final).
                let reach = m.width() / 2.0 + m.height() / 2.0;
                let s = smoothstep(raw);
                let r = reach * s;
                let c = m.center();
                let diamond = |d: egui::Vec2| r / (d.x.abs() + d.y.abs()).max(1e-3);
                painter.add(egui::Shape::mesh(veil_with_hole(m, c, &diamond, veil.gamma_multiply(k))));
                // Estela de luz por dentro del borde y el borde en el color elegido.
                let fade = 1.0 - s;
                painter.add(egui::Shape::mesh(edge_glow(m, c, &diamond, -26.0, accent.gamma_multiply(0.45 * fade))));
                painter.add(egui::Shape::closed_line(diamond_points(c, r), Stroke::new(2.0, accent.gamma_multiply(fade.sqrt()))));
                // Eco: un segundo rombo más pequeño que llega tarde.
                let echo = reach * smoothstep((raw - 0.18) / 0.82);
                if echo > 0.0 {
                    painter.add(egui::Shape::closed_line(diamond_points(c, echo), Stroke::new(1.0, accent.gamma_multiply(0.5 * fade))));
                }
            }
            TransitionStyle::Blinds => {
                // Nueve lamas; cada una empieza un poco después que la de encima.
                const N: usize = 9;
                let slat = m.height() / N as f32;
                for i in 0..N {
                    let delay = i as f32 / N as f32 * 0.45;
                    let ti = ease(((raw - delay) / 0.55).clamp(0.0, 1.0));
                    if ti >= 1.0 {
                        continue;
                    }
                    let cy = m.top() + slat * (i as f32 + 0.5);
                    let h = slat * (1.0 - ti) / 2.0 + 0.5;
                    painter.rect_filled(Rect::from_min_max(pos2(m.left(), cy - h), pos2(m.right(), cy + h)), 0.0, veil.gamma_multiply(k));
                    if ti > 0.0 {
                        // Filo de luz en el centro de la lama mientras se abre.
                        painter.rect_filled(Rect::from_min_max(pos2(m.left(), cy - 0.5), pos2(m.right(), cy + 0.5)), 0.0, accent.gamma_multiply(0.7 * (1.0 - ti)));
                    }
                }
            }
            TransitionStyle::Curtain => {
                // Telón con el borde inclinado que se retira hacia la derecha.
                let skew = m.height() * 0.18;
                let x = m.left() - skew + (m.width() + skew) * t;
                let edge_top = pos2(x + skew, m.top());
                let edge_bot = pos2(x, m.bottom());
                painter.add(egui::Shape::convex_polygon(vec![edge_top, m.right_top(), m.right_bottom(), edge_bot], veil.gamma_multiply(k), Stroke::NONE));
                // Resplandor por fuera del borde y el borde en el color elegido.
                let glow = 36.0;
                let mut mesh = egui::epaint::Mesh::default();
                mesh.colored_vertex(edge_top, accent.gamma_multiply(0.4 * k));
                mesh.colored_vertex(edge_bot, accent.gamma_multiply(0.4 * k));
                mesh.colored_vertex(edge_bot - vec2(glow, 0.0), Color32::TRANSPARENT);
                mesh.colored_vertex(edge_top - vec2(glow, 0.0), Color32::TRANSPARENT);
                mesh.add_triangle(0, 1, 2);
                mesh.add_triangle(0, 2, 3);
                painter.add(egui::Shape::mesh(mesh));
                painter.line_segment([edge_top, edge_bot], Stroke::new(2.0, accent));
            }
            TransitionStyle::Sweep => {
                // El velo se desvanece mientras una banda de luz en diagonal lo cruza.
                painter.rect_filled(m, 0.0, veil.gamma_multiply(0.6 * k * (1.0 - t)));
                let band = m.width() * 0.2;
                let skew = m.height() * 0.35;
                let cx = m.left() - band - skew + (m.width() + 2.0 * band + skew) * t;
                let peak = accent.gamma_multiply(0.28 * k);
                let col = |x: f32, c: Color32| [(pos2(x + skew, m.top()), c), (pos2(x, m.bottom()), c)];
                let stops = [col(cx - band, Color32::TRANSPARENT), col(cx, peak), col(cx + band * 0.35, Color32::TRANSPARENT)];
                let mut mesh = egui::epaint::Mesh::default();
                for (i, pair) in stops.windows(2).enumerate() {
                    let base = (i * 4) as u32;
                    for (p, c) in [pair[0][0], pair[1][0], pair[1][1], pair[0][1]] {
                        mesh.colored_vertex(p, c);
                    }
                    mesh.add_triangle(base, base + 1, base + 2);
                    mesh.add_triangle(base, base + 2, base + 3);
                }
                painter.add(egui::Shape::mesh(mesh));
            }
        }
    }
    if cfg.chip && age < chip_total {
        running = true;
        nav_chip(&layer, main.unwrap_or(ctx.screen_rect()), nav, accent, age, chip_total);
    }
    running
}

/// Tarjeta con el servidor y el canal al cambiar: baja con un pequeño rebote, el rombo entra
/// girando y una línea del color elegido se vacía mientras sigue en pantalla.
fn nav_chip(painter: &egui::Painter, area: Rect, nav: &crate::state::NavEvent, accent: Color32, age: f32, total: f32) {
    let motion = theme::motion();
    let a_in = if motion { (age / 0.32).clamp(0.0, 1.0) } else { 1.0 };
    let a_out = ((total - age) / 0.3).clamp(0.0, 1.0);
    let alpha = ease(a_in).min(a_out);
    let ch = painter.layout_no_wrap(nav.channel.clone(), egui::FontId::new(16.0, egui::FontFamily::Name("semibold".into())), col_text());
    let srv = (!nav.server.is_empty()).then(|| painter.layout_no_wrap(nav.server.clone(), egui::FontId::proportional(12.0), col_muted()));
    let text_w = ch.size().x.max(srv.as_ref().map_or(0.0, |s| s.size().x));
    let h = if srv.is_some() { 50.0 } else { 36.0 };
    let w = 44.0 + text_w + 18.0;
    // Entrada con rebote; salida hacia arriba.
    let drop = if motion { (1.0 - ease_out_back(a_in)) * -18.0 - (1.0 - a_out) * 10.0 } else { 0.0 };
    let r = Rect::from_min_size(pos2(area.center().x - w / 2.0, area.top() + 52.0 + drop), vec2(w, h));
    // Sombra: la tarjeta flota encima del chat.
    let shadow = egui::epaint::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha((110.0 * alpha) as u8) };
    painter.add(shadow.as_shape(r, CornerRadius::same(10)));
    painter.rect(r, 10.0, Color32::from_rgb(0x10, 0x15, 0x22).gamma_multiply(alpha), Stroke::new(1.0, col_border().gamma_multiply(alpha)), egui::StrokeKind::Inside);
    // Rombo que entra girando 90° y se asienta.
    let spin = if motion { (1.0 - ease(a_in)) * std::f32::consts::FRAC_PI_2 } else { 0.0 };
    let dc = pos2(r.left() + 22.0, r.center().y);
    let pts: Vec<Pos2> = (0..4).map(|i| {
        let a = spin + i as f32 * std::f32::consts::FRAC_PI_2;
        dc + vec2(a.cos(), a.sin()) * 7.0
    }).collect();
    painter.add(egui::Shape::convex_polygon(pts, accent.gamma_multiply(alpha), Stroke::NONE));
    let x = r.left() + 40.0;
    match &srv {
        Some(s) => {
            painter.galley(pos2(x, r.top() + 8.0), s.clone(), col_muted().gamma_multiply(alpha));
            painter.galley(pos2(x, r.bottom() - 8.0 - ch.size().y), ch, col_text().gamma_multiply(alpha));
        }
        None => painter.galley(pos2(x, r.center().y - ch.size().y / 2.0), ch, col_text().gamma_multiply(alpha)),
    }
    // Lo que le queda en pantalla, como una línea que se vacía.
    let left = (1.0 - age / total).clamp(0.0, 1.0);
    let line = Rect::from_min_max(pos2(r.left() + 10.0, r.bottom() - 3.0), pos2(r.left() + 10.0 + (w - 20.0) * left, r.bottom() - 1.5));
    painter.rect_filled(line, 1.0, accent.gamma_multiply(0.8 * alpha));
}

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Pasa un poco del final y vuelve (rebote corto).
fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let (c1, c3) = (1.4, 2.4);
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

/// Estética sobre la ventana de Discord: velo del color del tema, marco con los dos colores
/// del tema y ondas en rombo donde haces clic. Devuelve true si algo sigue moviéndose.
/// Pinta la marca (logo opcional y texto en degradado) con su borde izquierdo centrado en
/// `at`. También la usa la vista previa del panel. Devuelve su rectángulo y si se está moviendo.
pub fn paint_brand(ctx: &egui::Context, painter: &egui::Painter, brand: &crate::config::BrandCfg, palette: [[u8; 3]; 2], at: Pos2, logo: Option<egui::TextureId>, pointer: Option<Pos2>) -> (Rect, bool) {
    let ends = brand.ends(palette).map(|c| Color32::from_rgb(c[0], c[1], c[2]));
    let moving = brand.animated && brand.colors != crate::config::BrandColors::Solid && theme::motion();
    // Una ida y vuelta cada 6 s; 0 (sin fase) con la marca quieta.
    let phase = if moving { ((ctx.input(|i| i.time) / 6.0).fract() as f32).max(0.001) } else { 0.0 };
    let label: String = brand.label().chars().take(24).collect();
    let text = theme::brand_galley(ctx, &label, 12.5, brand.bold, ends, phase);
    let h = 22.0;
    let icon_w = if logo.is_some() { 14.0 + 6.0 } else { 0.0 };
    let w = 8.0 + icon_w + text.size().x + 9.0;
    let r = Rect::from_min_size(pos2(at.x, at.y - h / 2.0), vec2(w, h));
    if pointer.is_some_and(|p| r.contains(p)) {
        painter.rect_filled(r, 6.0, Color32::from_white_alpha(14));
    }
    let mut x = r.left() + 8.0;
    if let Some(tex) = logo {
        let icon = Rect::from_center_size(pos2(x + 7.0, r.center().y), vec2(14.0, 14.0));
        painter.image(tex, icon, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        x = icon.right() + 6.0;
    }
    painter.galley(pos2(x, r.center().y - text.size().y / 2.0), text, col_text());
    (r, moving)
}

fn look_ui(ctx: &egui::Context, look: &crate::config::LookCfg, win: Rect, ripples: &[(Pos2, f32)]) -> bool {
    use crate::config::BorderStyle;
    let (a, b) = (theme::accent(), theme::indigo());
    let mut moving = false;
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, Id::new("look"))).with_clip_rect(win);

    // Velo: el color del tema muy diluido encima de todo Discord.
    if look.tint > 0.0 {
        painter.rect_filled(win, 0.0, a.gamma_multiply(look.tint.clamp(0.0, 0.2)));
    }

    // Marco: una tira alrededor del borde, con las esquinas que elijas redondeadas,
    // cuyo color va del acento al segundo color y vuelve.
    if look.border != BorderStyle::Off {
        // Radio elegido en cada esquina (en píxeles de pantalla, pasado a puntos).
        let rad = look.border_radius.max(0.0) / ctx.pixels_per_point();
        let path = rounded_path(win.shrink(0.5), look.border_corners.map(|on| if on { rad } else { 0.0 }));
        moving |= paint_border(&painter, &path, look.border, [a, b], 1.5, false, 8.0, ctx.input(|i| i.time), 1.0 / ctx.pixels_per_point());
    }

    // Ondas: un rombo que crece y se apaga en 0,5 s, con el motivo del logo.
    for (p, age) in ripples {
        let t = age / 0.5;
        if !(0.0..1.0).contains(&t) {
            continue;
        }
        moving = true;
        let e = 1.0 - (1.0 - t).powi(3);
        let r = 6.0 + 26.0 * e;
        let fade = 1.0 - t;
        let mut pts = diamond_points(*p, r);
        pts.push(pts[0]);
        painter.add(egui::Shape::line(pts, Stroke::new(2.0 * fade + 0.5, a.gamma_multiply(fade))));
        let mut inner = diamond_points(*p, r * 0.55);
        inner.push(inner[0]);
        painter.add(egui::Shape::line(inner, Stroke::new(1.0, b.gamma_multiply(fade * 0.7))));
    }
    moving
}

/// Borde a lo largo de un contorno cerrado (en el sentido de las agujas del reloj, con el
/// último punto igual al primero): una línea cuyo color va de `ends[0]` a `ends[1]` y vuelve,
/// con resplandor en el estilo Glow y los colores recorriéndolo en Flow (una vuelta cada
/// `period` segundos). `outward`: la línea y el resplandor van hacia fuera del contorno (un
/// botón) en vez de hacia dentro (la ventana). Devuelve si se mueve (hay que repintar).
#[allow(clippy::too_many_arguments)]
pub fn paint_border(painter: &egui::Painter, path: &[Pos2], style: crate::config::BorderStyle, ends: [Color32; 2], width: f32, outward: bool, period: f32, time: f64, feather: f32) -> bool {
    use crate::config::BorderStyle;
    if style == BorderStyle::Off || path.len() < 3 {
        return false;
    }
    let total: f32 = path.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>().max(1.0);
    let flow = style == BorderStyle::Flow && theme::motion();
    let phase = if flow { (time as f32 / period).fract() } else { 0.0 };
    let color_at = |t: f32| {
        let k = ((t + phase).fract() * 2.0 - 1.0).abs(); // 1 → 0 → 1 a lo largo del borde
        lerp_color(ends[0], ends[1], k)
    };
    // Resplandor según el estilo, en proporción al grosor.
    let s = width / 1.5;
    let glow = [(0.0, 1.0), (2.0 * s, 0.35), (5.0 * s, 0.16), (9.0 * s, 0.07)];
    let layers: &[(f32, f32)] = if style == BorderStyle::Glow { &glow } else { &glow[..1] };
    let side = if outward { -1.0 } else { 1.0 };
    {
        let n = path.len();
        // Suavizado: un píxel que pasa de transparente al color a cada lado de la tira. Sin él,
        // la malla tiene bordes duros y las curvas de las esquinas salen en escalera.
        for (inset, alpha) in layers {
            let solid = *inset == 0.0;
            let w = if solid { width } else { 2.5 * s };
            // Por punto: borde exterior suavizado, banda (2 vértices) y, si es la línea, su
            // borde interior suavizado. Los resplandores ya se apagan hacia dentro.
            let offsets: &[(f32, bool)] =
                if solid { &[(-feather, false), (0.0, true), (w, true), (w + feather, false)] } else { &[(-feather, false), (0.0, true), (w, false)] };
            let k = offsets.len() as u32;
            let mut mesh = egui::Mesh::default();
            let mut run = 0.0;
            for (i, p) in path.iter().enumerate() {
                if i > 0 {
                    run += p.distance(path[i - 1]);
                }
                let col = color_at(run / total).gamma_multiply(*alpha);
                // Hacia dentro: la normal del borde (el contorno va en el sentido de las agujas
                // del reloj, así que es la tangente girada 90°). El primer y el último punto
                // son el mismo: se toman sus vecinos reales.
                let (prev, next) = (if i == 0 { path[n - 2] } else { path[i - 1] }, if i == n - 1 { path[1] } else { path[i + 1] });
                let t = (next - prev).normalized();
                let dir = vec2(-t.y, t.x) * side;
                let base = mesh.vertices.len() as u32;
                for (off, on) in offsets {
                    mesh.colored_vertex(*p + dir * (*inset + *off), if *on { col } else { Color32::TRANSPARENT });
                }
                if i > 0 {
                    for j in 0..k - 1 {
                        let (a0, a1, b0, b1) = (base - k + j, base - k + j + 1, base + j, base + j + 1);
                        mesh.add_triangle(a0, a1, b0);
                        mesh.add_triangle(a1, b1, b0);
                    }
                }
            }
            painter.add(egui::Shape::mesh(mesh));
        }
    }
    flow
}

/// Contorno cerrado de un rectángulo con un radio por esquina ([arriba izquierda, arriba
/// derecha, abajo derecha, abajo izquierda]; 0 = esquina recta), en el sentido de las agujas
/// del reloj empezando arriba a la izquierda.
pub fn rounded_path(r: Rect, radii: [f32; 4]) -> Vec<Pos2> {
    use std::f32::consts::{FRAC_PI_2, PI};
    let max = (r.width() / 2.0).min(r.height() / 2.0);
    let [tl, tr, br, bl] = radii.map(|x| x.clamp(0.0, max));
    // (radio, centro del arco, ángulo inicial, esquina en recto)
    let corners = [
        (tr, pos2(r.right() - tr, r.top() + tr), -FRAC_PI_2, r.right_top()),
        (br, pos2(r.right() - br, r.bottom() - br), 0.0, r.right_bottom()),
        (bl, pos2(r.left() + bl, r.bottom() - bl), FRAC_PI_2, r.left_bottom()),
        (tl, pos2(r.left() + tl, r.top() + tl), PI, r.left_top()),
    ];
    let mut out = vec![pos2(r.left() + tl, r.top())];
    for (rad, c, start, sharp) in corners {
        if rad < 0.5 {
            out.push(sharp);
            continue;
        }
        // Un tramo cada ~2 px de arco: a partir de unos 25 px de radio, 8 tramos se notan.
        let steps = ((rad * FRAC_PI_2 / 2.0).ceil() as usize).clamp(8, 64);
        for k in 0..=steps {
            let ang = start + FRAC_PI_2 * k as f32 / steps as f32;
            out.push(c + vec2(ang.cos(), ang.sin()) * rad);
        }
    }
    out.push(out[0]);
    // Puntos repetidos (esquina recta junto al inicio) romperían la normal del borde.
    out.dedup_by(|a, b| a.distance(*b) < 0.01);
    if out.first() != out.last() {
        out.push(out[0]);
    }
    out
}

pub fn lerp_color(a: Color32, b: Color32, k: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k).round() as u8;
    Color32::from_rgba_unmultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), 255)
}

fn diamond_points(c: Pos2, r: f32) -> Vec<Pos2> {
    vec![c + vec2(0.0, -r), c + vec2(r, 0.0), c + vec2(0.0, r), c + vec2(-r, 0.0)]
}

/// Direcciones para recorrer un contorno alrededor de `c`: una vuelta regular más las
/// esquinas del rectángulo y las puntas del rombo, para que nada quede recortado.
fn ray_angles(m: Rect, c: Pos2) -> Vec<f32> {
    use std::f32::consts::{FRAC_PI_2, TAU};
    let mut a: Vec<f32> = (0..48).map(|i| i as f32 / 48.0 * TAU).collect();
    a.extend((0..4).map(|i| i as f32 * FRAC_PI_2));
    for p in [m.left_top(), m.right_top(), m.right_bottom(), m.left_bottom()] {
        let v = p - c;
        a.push(v.y.atan2(v.x).rem_euclid(TAU));
    }
    a.sort_by(|x, y| x.total_cmp(y));
    a.dedup_by(|x, y| (*x - *y).abs() < 1e-5);
    a
}

/// Distancia desde `c` hasta el borde de `m` en la dirección `d`.
fn to_edge(m: Rect, c: Pos2, d: egui::Vec2) -> f32 {
    let tx = if d.x > 1e-6 { (m.right() - c.x) / d.x } else if d.x < -1e-6 { (m.left() - c.x) / d.x } else { f32::INFINITY };
    let ty = if d.y > 1e-6 { (m.bottom() - c.y) / d.y } else if d.y < -1e-6 { (m.top() - c.y) / d.y } else { f32::INFINITY };
    tx.min(ty)
}

/// Velo que cubre `m` menos un hueco alrededor de `c` cuyo borde está, en cada dirección, a
/// `hole(dirección)` de distancia.
fn veil_with_hole(m: Rect, c: Pos2, hole: &dyn Fn(egui::Vec2) -> f32, color: Color32) -> egui::epaint::Mesh {
    let mut mesh = egui::epaint::Mesh::default();
    let angles = ray_angles(m, c);
    for i in 0..angles.len() {
        let (a0, a1) = (angles[i], angles[(i + 1) % angles.len()]);
        let ring = |a: f32| {
            let d = vec2(a.cos(), a.sin());
            let out = to_edge(m, c, d);
            (c + d * hole(d).min(out), c + d * out)
        };
        let ((i0, o0), (i1, o1)) = (ring(a0), ring(a1));
        if (i0 - o0).length() < 0.01 && (i1 - o1).length() < 0.01 {
            continue;
        }
        let base = mesh.vertices.len() as u32;
        for p in [i0, o0, o1, i1] {
            mesh.colored_vertex(p, color);
        }
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base, base + 2, base + 3);
    }
    mesh
}

/// Banda de luz pegada al borde del hueco: de `color` en el borde a transparente a `width`
/// (negativo: hacia dentro del hueco).
fn edge_glow(m: Rect, c: Pos2, hole: &dyn Fn(egui::Vec2) -> f32, width: f32, color: Color32) -> egui::epaint::Mesh {
    let mut mesh = egui::epaint::Mesh::default();
    let angles = ray_angles(m, c);
    for i in 0..angles.len() {
        let (a0, a1) = (angles[i], angles[(i + 1) % angles.len()]);
        let pts = |a: f32| {
            let d = vec2(a.cos(), a.sin());
            let r = hole(d);
            (c + d * r, c + d * (r + width).max(0.0))
        };
        let ((e0, f0), (e1, f1)) = (pts(a0), pts(a1));
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(e0, color);
        mesh.colored_vertex(f0, Color32::TRANSPARENT);
        mesh.colored_vertex(f1, Color32::TRANSPARENT);
        mesh.colored_vertex(e1, color);
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base, base + 2, base + 3);
    }
    mesh
}

/// Idiomas a los que se puede traducir desde el popup, con su nombre en ese idioma.
const TRANSLATE_LANGS: [(&str, &str); 14] = [
    ("es", "Español"),
    ("en", "English"),
    ("pt", "Português"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("it", "Italiano"),
    ("nl", "Nederlands"),
    ("pl", "Polski"),
    ("tr", "Türkçe"),
    ("ru", "Русский"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("zh-CN", "中文"),
    // Sin nombre: egui no une las letras árabes (de derecha a izquierda) y saldrían rotas.
    ("ar", ""),
];

fn translate_body(ui: &mut egui::Ui, t: &Translation) {
    match t {
        Translation::WaitingText | Translation::Loading => {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.0).color(accent()));
                ui.label(theme::muted(if matches!(t, Translation::WaitingText) { tr!("Leyendo el mensaje") } else { tr!("Traduciendo") }));
            });
        }
        Translation::Done { text, from } => {
            quote(ui, text, accent());
            ui.horizontal(|ui| {
                ui.label(theme::muted(tr!("Idioma original: {}", from)).size(12.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(theme::icon_text(ic::COPY, tr!("Copiar"), 12.5, col_text())).small()).clicked() {
                        ui.ctx().copy_text(text.clone());
                    }
                });
            });
        }
        Translation::Error(e) => {
            ui.label(egui::RichText::new(e).color(col_err()).size(13.5));
        }
    }
}

fn raw_body(ui: &mut egui::Ui, v: Option<&serde_json::Value>) {
    match v {
        None => {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.0).color(accent()));
                ui.label(theme::muted(tr!("Leyendo la caché")));
            });
        }
        Some(serde_json::Value::Null) => {
            ui.label(egui::RichText::new(tr!("Este mensaje ya no está en la caché local.")).color(col_warn()).size(13.5));
        }
        Some(v) => {
            let text = serde_json::to_string_pretty(v).unwrap_or_default();
            egui::ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
                ui.add(egui::Label::new(egui::RichText::new(&text).monospace().size(12.0).color(col_text())).wrap());
            });
            if ui.add(egui::Button::new(theme::icon_text(ic::COPY, tr!("Copiar JSON"), 12.5, col_text())).small()).clicked() {
                ui.ctx().copy_text(text);
            }
        }
    }
}

/// Tarjeta que aparece al mantener Alt sobre un nombre. No es interactiva: se cierra al
/// soltar Alt o al mover el cursor fuera del nombre.
fn card_ui(ctx: &egui::Context, target: Rect, c: &UserCard, deleted: usize) {
    let screen = ctx.screen_rect();
    let w = 340.0;
    let x = if target.right() + 12.0 + w < screen.right() { target.right() + 12.0 } else { (target.left() - 12.0 - w).max(8.0) };
    let y = target.top().min(screen.bottom() - 260.0).max(8.0);
    egui::Area::new(Id::new("user-card")).fixed_pos(pos2(x, y)).order(egui::Order::Tooltip).interactable(false).show(ctx, |ui| {
        egui::Frame::new()
            .fill(Color32::from_rgb(0x10, 0x15, 0x22))
            .stroke(Stroke::new(1.0, col_border()))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(14))
            .shadow(egui::epaint::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(130) })
            .show(ui, |ui| {
                ui.set_width(w - 28.0);
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(12.0, 20.0), egui::Sense::hover());
                    theme::diamond(ui.painter(), r.center(), 5.0, 1.0);
                    let name_col = c.roles.iter().find(|(_, col)| *col != 0).map(|(_, col)| theme::rgb(*col)).unwrap_or(col_text());
                    ui.add(egui::Label::new(theme::semibold(c.nick.as_deref().unwrap_or(&c.name), 16.0).color(name_col)).truncate());
                });
                let mut line = format!("@{}", if c.username.is_empty() { "?" } else { &c.username });
                if c.nick.is_some() {
                    line.push_str(&format!(" · {}", c.name));
                }
                if c.bot {
                    line.push_str(tr!(" · bot"));
                }
                ui.label(theme::muted(line));
                ui.add_space(2.0);
                // Etiqueta encima del valor: con fechas largas no cabe todo en una línea.
                let row = |ui: &mut egui::Ui, k: &str, v: String| {
                    ui.add_space(2.0);
                    ui.label(theme::muted(k).size(12.0));
                    ui.label(egui::RichText::new(v).color(col_text()).size(13.0));
                };
                if let Some(d) = c.created {
                    row(ui, tr!("Cuenta creada"), fmt_date(d));
                }
                if let Some(d) = c.joined {
                    row(ui, tr!("En el servidor desde"), fmt_date(d));
                }
                match c.relation {
                    Some((1, Some(d))) => row(ui, tr!("Amigos desde"), fmt_date(d)),
                    Some((1, None)) => row(ui, tr!("Relación"), tr!("amigos").into()),
                    Some((2, _)) => row(ui, tr!("Relación"), tr!("bloqueado").into()),
                    Some((3, _)) => row(ui, tr!("Relación"), tr!("te ha enviado solicitud").into()),
                    Some((4, _)) => row(ui, tr!("Relación"), tr!("solicitud enviada").into()),
                    _ => {}
                }
                if deleted > 0 {
                    row(ui, tr!("Borrados registrados"), deleted.to_string());
                }
                if !c.roles.is_empty() {
                    ui.add_space(2.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                        for (name, col) in c.roles.iter().take(8) {
                            egui::Frame::new().fill(theme::col_card_hi()).corner_radius(CornerRadius::same(4)).inner_margin(Margin::symmetric(6, 1)).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    let (r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), egui::Sense::hover());
                                    let dot = if *col == 0 { col_muted() } else { theme::rgb(*col) };
                                    ui.painter().circle_filled(r.center(), 3.5, dot);
                                    ui.label(egui::RichText::new(name).size(12.0).color(col_text()));
                                });
                            });
                        }
                        if c.roles.len() > 8 {
                            ui.label(theme::muted(format!("+{}", c.roles.len() - 8)).size(12.0));
                        }
                    });
                }
                if !c.mutual_guilds.is_empty() {
                    ui.add_space(2.0);
                    ui.label(theme::muted(tr!("Servidores en común ({})", c.mutual_guilds.len())).size(12.5));
                    let list: Vec<&str> = c.mutual_guilds.iter().take(4).map(String::as_str).collect();
                    let more = if c.mutual_guilds.len() > 4 { tr!(" y {} más", c.mutual_guilds.len() - 4) } else { String::new() };
                    ui.label(egui::RichText::new(format!("{}{more}", list.join(", "))).color(col_text()).size(12.5));
                }
                ui.add_space(2.0);
                let created = snowflake_time(c.id).map(|_| format!("ID {}", c.id)).unwrap_or_default();
                ui.label(theme::muted(tr!("{} · suelta Alt para cerrar", created)).size(11.5));
            });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounded_path_only_rounds_the_chosen_corners() {
        let r = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 50.0));
        // Solo las de abajo: las esquinas de arriba quedan en el contorno tal cual.
        let p = rounded_path(r, [0.0, 0.0, 10.0, 10.0]);
        assert_eq!(p.first(), p.last());
        assert!(p.contains(&pos2(0.0, 0.0)) && p.contains(&pos2(100.0, 0.0)));
        assert!(!p.contains(&pos2(100.0, 50.0)) && !p.contains(&pos2(0.0, 50.0)));
        // Ningún tramo de longitud cero (romperían la normal del marco).
        assert!(p.windows(2).all(|w| w[0].distance(w[1]) > 0.001));
        // El radio no pasa de la mitad del lado corto.
        let q = rounded_path(r, [500.0; 4]);
        assert!(q.iter().all(|v| r.expand(0.01).contains(*v)));
    }
}
