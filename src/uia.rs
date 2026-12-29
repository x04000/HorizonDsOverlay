//! Lee la interfaz de Discord con UI Automation (la API de accesibilidad de Windows que
//! usan los lectores de pantalla). El cliente nativo expone su árbol con AccessKit: nombre
//! y posición exacta de cada elemento. Es de solo lectura: no toca el cliente.
//!
//! Con eso sabemos dónde están, en pantalla:
//! - los usuarios que aparecen dentro de cada canal de voz de la barra lateral;
//! - cada mensaje del chat (su id viene en `chat-messages-<canal>-<mensaje>`) y su autor;
//! - las personas de la lista de miembros (su @usuario va en el nombre del avatar);
//! - la lista de canales del servidor abierto (para la fila «Canales ocultos»);
//! - los avatares (panel de cuenta, voz, miembros) y los iconos de la barra de servidores
//!   (para «Animar siempre»), y la zona del chat (para las transiciones de canal).
//!
//! Con `UiaReq::Wake` (cambio de título o clic dentro de Discord) lee al momento y sigue en
//! ráfaga un rato; si no, espera según el modo de rapidez (`next_delay`).

use crate::dcache::{find_accounts, pad, CacheDb, HiddenChannel};
use crate::state::SharedRef;
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Accessibility::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UserRef {
    pub account: u64,
    pub guild: Option<u64>,
    pub user: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UserTarget {
    /// Zona sobre la que, con Alt pulsado, se muestra la tarjeta (píxeles de pantalla).
    pub rect: [i32; 4],
    pub user: UserRef,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VoiceName {
    /// Rectángulo del texto en píxeles físicos de pantalla.
    pub rect: [i32; 4],
    pub name: String,
    pub color: Option<u32>,
    pub uid: Option<u64>,
    /// El nombre de Discord recoloreado, de la última captura (None: se deja el de Discord).
    pub art: Option<NameArt>,
    /// La versión del otro estado (hablando / callado) de una captura anterior: Discord cambia
    /// color y grosor al hablar, y así se cambia al momento sin esperar otra captura.
    pub other: Option<NameArt>,
}

impl VoiceName {
    /// La versión que corresponde a lo que Discord pinta ahora. Con `speaking` desconocido
    /// (voz sin conectar), la última captura. None si falta esa versión: mejor el nombre de
    /// Discord tal cual que uno del otro estado, con bordes blancos asomando.
    pub fn art_for(&self, speaking: Option<bool>) -> Option<&NameArt> {
        match speaking {
            None => self.art.as_ref(),
            Some(s) => [self.art.as_ref(), self.other.as_ref()].into_iter().flatten().find(|a| a.lit == s),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MsgRect {
    pub channel: u64,
    pub id: u64,
    pub rect: [i32; 4],
}

/// Canales ocultos del servidor abierto, para la fila «Canales ocultos» de la barra lateral.
#[derive(Clone, Debug, PartialEq)]
pub struct HiddenRow {
    /// Lista de canales de Discord (la fila va pegada a su borde superior).
    pub list: [i32; 4],
    pub guild_name: String,
    pub hidden: Vec<HiddenChannel>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Circle,
    /// Icono de servidor: la superelipse de Discord (ver `avatars::SQUIRCLE_N`).
    Squircle,
}

/// Un avatar o icono animado que se pinta encima del estático de Discord (AlwaysAnimate).
#[derive(Clone, Debug, PartialEq)]
pub struct AvatarSpot {
    pub rect: [i32; 4],
    /// Imagen que se pinta en el avatar; None deja la de Discord (solo se pinta el marco).
    pub url: Option<String>,
    pub shape: Shape,
    /// Hueco del indicador de estado: (centro x, centro y, radio), en proporción al lado.
    pub cutout: Option<(f32, f32, f32)>,
    /// Zona fuera de la cual no se dibuja (listas con desplazamiento).
    pub clip: Option<[i32; 4]>,
    /// Marco de perfil, encima del avatar.
    pub deco: Option<DecoSpot>,
    /// Avatar de la lista de voz: cuando esa persona habla, Discord le pone un anillo verde por
    /// dentro del borde, y el animado se pinta más pequeño para dejarlo a la vista.
    pub speaker: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DecoSpot {
    pub url: String,
    /// Fondo detrás del avatar (color de arriba y de abajo: liso si son iguales, degradado
    /// vertical si no): con él se tapa el marco fijo de Discord antes de pintar el animado (si
    /// no, los trozos que se mueven dejarían ver el fijo). None: no se tapa.
    pub cover: Option<([u8; 3], [u8; 3])>,
}

/// Discord dibuja el marco 1,2 veces más grande que el avatar, centrado en él.
pub const DECO_SCALE: f32 = 1.2;

#[derive(Clone, Debug, Default)]
pub struct Adorn {
    /// Sube con cada lectura que cambia algo; ata `shift` a estas posiciones.
    pub generation: u64,
    pub voice: Vec<VoiceName>,
    pub messages: Vec<MsgRect>,
    pub users: Vec<UserTarget>,
    pub hidden: Option<HiddenRow>,
    pub avatars: Vec<AvatarSpot>,
    pub chat_clip: Option<[i32; 4]>,
    pub side_clip: Option<[i32; 4]>,
    /// Zona de contenido (todo lo que hay a la derecha de la barra lateral), para las transiciones.
    pub main: Option<[i32; 4]>,
    /// Botón de arriba a la izquierda (logo de Discord) con su número de avisos, y barra de
    /// título de la ventana.
    pub home: Option<([i32; 4], u32)>,
    pub title: Option<[i32; 4]>,
    /// Lo que Discord tiene flotando encima de su interfaz: el overlay no pinta ahí.
    pub occluders: Vec<[i32; 4]>,
    pub account: Option<u64>,
    pub scan_ms: u64,
    /// Listas con scroll (chat, barra lateral, miembros, DMs, servidores).
    pub lists: Vec<[i32; 4]>,
    /// Para cada lista, su desplazamiento por imagen (`ListMotion::offset`) en el momento en
    /// que valen estas posiciones; `shift` es lo que se ha movido desde entonces.
    pub refs: Vec<([i32; 4], i32)>,
    /// Filas de la barra de servidores con su servidor (solo con «Voz al pasar el ratón»).
    pub rail: Vec<([i32; 4], u64)>,
    /// Servidor bajo el cursor y sus canales de voz (id, oculto), por los que se pregunta al RPC.
    pub peek: Option<(u64, Vec<(u64, bool)>)>,
}

impl Adorn {
    /// Copia con todo lo que está dentro de cada lista movido `dy` píxeles (lo que el modo
    /// ultrarrápido ha visto desplazarse desde la última lectura completa).
    pub fn shifted(&self, shifts: &[([i32; 4], i32)]) -> Adorn {
        let mut a = self.clone();
        if shifts.is_empty() {
            return a;
        }
        // De la lista en la que cae su centro: lo que asoma a medias por el borde también se mueve.
        let mv = |r: &mut [i32; 4]| {
            if let Some((_, dy)) = shifts.iter().find(|(l, _)| *r != *l && center_in(*r, *l)) {
                r[1] += dy;
            }
        };
        a.messages.iter_mut().for_each(|m| mv(&mut m.rect));
        a.users.iter_mut().for_each(|u| mv(&mut u.rect));
        for v in &mut a.voice {
            let before = v.rect;
            mv(&mut v.rect);
            let dy = v.rect[1] - before[1];
            for art in [&mut v.art, &mut v.other].into_iter().flatten() {
                art.rect[1] += dy;
            }
        }
        a.avatars.iter_mut().for_each(|s| mv(&mut s.rect));
        a.rail.iter_mut().for_each(|(r, _)| mv(r));
        a
    }

    /// Servidor de la barra cuya fila está bajo el punto (píxeles de pantalla).
    pub fn rail_at(&self, p: [i32; 2]) -> Option<([i32; 4], u64)> {
        self.rail.iter().copied().find(|(r, _)| p[0] >= r[0] && p[0] < r[0] + r[2] && p[1] >= r[1] && p[1] < r[1] + r[3])
    }

    /// Deja en `list` lo que tenía `prev` en vez de lo leído ahora: para una lista que se
    /// estaba moviendo durante la lectura (posiciones con retraso, ver `scroll`).
    pub fn keep_from(&mut self, prev: &Adorn, list: [i32; 4]) {
        let mine = |r: [i32; 4]| r != list && center_in(r, list);
        self.messages.retain(|m| !mine(m.rect));
        self.messages.extend(prev.messages.iter().filter(|m| mine(m.rect)).cloned());
        self.users.retain(|u| !mine(u.rect));
        self.users.extend(prev.users.iter().filter(|u| mine(u.rect)).cloned());
        self.voice.retain(|v| !mine(v.rect));
        self.voice.extend(prev.voice.iter().filter(|v| mine(v.rect)).cloned());
        self.avatars.retain(|a| !mine(a.rect));
        self.avatars.extend(prev.avatars.iter().filter(|a| mine(a.rect)).cloned());
        self.rail.retain(|r| !mine(r.0));
        self.rail.extend(prev.rail.iter().filter(|r| mine(r.0)).copied());
        // Los mensajes van en orden de pantalla (los borrados se buscan entre vecinos).
        self.messages.sort_by_key(|m| m.rect[1]);
    }

    fn same_as(&self, o: &Adorn) -> bool {
        self.voice == o.voice
            && self.messages == o.messages
            && self.users == o.users
            && self.hidden == o.hidden
            && self.avatars == o.avatars
            && self.chat_clip == o.chat_clip
            && self.main == o.main
            && self.home == o.home
            && self.title == o.title
            && self.occluders == o.occluders
            && self.rail == o.rail
            && self.peek == o.peek
    }
}

/// Lo que el overlay pide al hilo de accesibilidad (que es quien tiene la caché abierta).
pub enum UiaReq {
    Card(UserRef),
    Message { account: u64, channel: u64, id: u64 },
    /// Emojis y stickers de un servidor (pestaña Emojis).
    Expressions(u64),
    /// Lista de servidores y DMs de todas las cuentas (para los filtros del registro).
    Places,
    /// Algo acaba de cambiar (clic, cambio de canal): leer la interfaz ya.
    Wake,
}

struct Elem {
    ct: UIA_CONTROLTYPE_ID,
    name: String,
    id: String,
    rect: [i32; 4],
    /// Rol ARIA que pone Discord (dialog, menu, tooltip…): no depende del idioma del sistema.
    role: String,
}

fn rect_of(r: RECT) -> Option<[i32; 4]> {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    (w > 1 && h > 1 && w < 20000 && h < 20000 && r.left.abs() < 40000 && r.top.abs() < 40000).then_some([r.left, r.top, w, h])
}

pub fn overlaps(a: [i32; 4], b: [i32; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

/// El centro de `r` cae dentro de `outer`: sirve para saber a qué lista pertenece algo que
/// asoma a medias por su borde (al desplazarla).
pub fn center_in(r: [i32; 4], outer: [i32; 4]) -> bool {
    let (x, y) = (r[0] + r[2] / 2, r[1] + r[3] / 2);
    x >= outer[0] && x < outer[0] + outer[2] && y >= outer[1] && y < outer[1] + outer[3]
}

fn inside(r: [i32; 4], outer: [i32; 4]) -> bool {
    r[0] >= outer[0] && r[1] >= outer[1] && r[0] + r[2] <= outer[0] + outer[2] + 1 && r[1] + r[3] <= outer[1] + outer[3] + 1
}

/// Crear el cliente de accesibilidad desde dos hilos a la vez a veces falla con «error no
/// especificado» (E_FAIL): se crean de uno en uno.
pub static UIA_INIT: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct Uia {
    uia: IUIAutomation,
    cache: IUIAutomationCacheRequest,
    cond: IUIAutomationCondition,
}

impl Uia {
    fn new() -> windows::core::Result<Self> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let _one = UIA_INIT.lock().unwrap_or_else(|e| e.into_inner());
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let cache = uia.CreateCacheRequest()?;
            for p in [UIA_NamePropertyId, UIA_BoundingRectanglePropertyId, UIA_AutomationIdPropertyId, UIA_ControlTypePropertyId, UIA_AriaRolePropertyId] {
                cache.AddProperty(p)?;
            }
            let cond = uia.CreateTrueCondition()?;
            Ok(Self { uia, cache, cond })
        }
    }

    /// Todos los elementos en orden de documento, en una sola llamada entre procesos.
    fn scan(&self, hwnd: isize) -> windows::core::Result<(Vec<Elem>, IUIAutomationElementArray)> {
        unsafe {
            let root = self.uia.ElementFromHandle(HWND(hwnd as *mut _))?;
            let arr = root.FindAllBuildCache(TreeScope_Descendants, &self.cond, &self.cache)?;
            let n = arr.Length()?;
            let mut out = Vec::with_capacity(n as usize);
            for i in 0..n {
                let e = arr.GetElement(i)?;
                let rect = e.CachedBoundingRectangle().ok().and_then(rect_of).unwrap_or([0, 0, 0, 0]);
                out.push(Elem {
                    ct: e.CachedControlType().unwrap_or_default(),
                    name: e.CachedName().map(|b| b.to_string()).unwrap_or_default(),
                    id: e.CachedAutomationId().map(|b| b.to_string()).unwrap_or_default(),
                    role: e.CachedAriaRole().map(|b| b.to_string()).unwrap_or_default(),
                    rect,
                });
            }
            Ok((out, arr))
        }
    }
}

#[derive(Default)]
struct Parsed {
    /// (nombre, rectángulo del texto, rectángulo del botón del usuario)
    voice: Vec<(String, [i32; 4], [i32; 4])>,
    /// Imágenes cuadradas con nombre (posibles avatares): (rect, nombre, lista con indicador de
    /// estado en la que están: la de miembros o la de mensajes directos)
    images: Vec<([i32; 4], String, Option<[i32; 4]>)>,
    /// Servidores de la barra izquierda: (rect de la fila, nombres candidatos)
    rail: Vec<([i32; 4], Vec<String>)>,
    rail_clip: Option<[i32; 4]>,
    /// Botón de tu perfil abajo a la izquierda (contiene tu avatar).
    me_panel: Option<[i32; 4]>,
    /// Textos dentro de ese botón: tu nombre y tu estado (para saber con qué cuenta has entrado).
    me_names: Vec<String>,
    /// Panel de abajo de la barra lateral (tu cuenta y la voz): flota encima de la lista de
    /// canales o de MDs, que sigue por debajo.
    user_panels: Option<[i32; 4]>,
    /// Separador entre la barra lateral y el contenido.
    sidebar_edge: Option<[i32; 4]>,
    messages: Vec<MsgRect>,
    /// (rect del nombre del autor, canal, mensaje)
    authors: Vec<([i32; 4], u64, u64)>,
    /// (rect de la fila, @usuario)
    members: Vec<([i32; 4], String)>,
    channels: Vec<u64>,
    chat_clip: Option<[i32; 4]>,
    side_clip: Option<[i32; 4]>,
    members_clip: Option<[i32; 4]>,
    /// Lista de mensajes directos (barra lateral en la portada).
    dms_clip: Option<[i32; 4]>,
    /// Llamadas: cada recuadro de un participante, con el @usuario que lleva al final de su
    /// nombre, y la fila de avatares de una llamada de MD (sus avatares también se animan).
    call_tiles: Vec<([i32; 4], String)>,
    dm_call: Option<[i32; 4]>,
    /// Rectángulos de lo que flota encima de la interfaz (menús, perfiles, tooltips…).
    occluders: Vec<[i32; 4]>,
    /// Botón de arriba a la izquierda (el logo de Discord, «Direct Messages»).
    home: Option<([i32; 4], u32)>,
    /// Nombre del servidor y rectángulo del botón de cabecera que lo contiene.
    server_name: Option<(String, [i32; 4])>,
}

fn parse(elems: &[Elem]) -> Parsed {
    let mut p = Parsed::default();
    let mut in_voice = false;
    let mut pending_voice: Option<(String, [i32; 4])> = None;
    let mut cur_msg: Option<(u64, u64, &str)> = None;
    let mut pending_member: Option<[i32; 4]> = None;
    let mut server_btn: Option<[i32; 4]> = None;
    // Zonas por su rol ARIA y marcas internas, que no cambian con el idioma de Discord (los
    // nombres en inglés quedan como respaldo).
    let mut last_nav: Option<[i32; 4]> = None;
    let mut side_nav: Option<[i32; 4]> = None;
    let mut main_zone: Option<[i32; 4]> = None;
    let mut side_zone: Option<[i32; 4]> = None;
    let mut header_done = false;
    let mut channel_icon = false;
    for e in elems {
        match e.role.as_str() {
            "navigation" if e.rect[2] > 0 => {
                if p.rail_clip.is_some() && side_nav.is_none() {
                    side_nav = Some(e.rect);
                }
                last_nav = Some(e.rect);
            }
            "main" if e.rect[2] > 0 && main_zone.is_none() => main_zone = Some(e.rect),
            "complementary" if e.rect[2] > 0 && side_zone.is_none() => side_zone = Some(e.rect),
            _ => {}
        }
        // ---- lo que Discord pone flotando encima (perfiles, menús, tooltips, autocompletado,
        // ventanas): ahí no se pinta nada del overlay.
        if e.rect[2] > 0 && (matches!(e.role.as_str(), "dialog" | "alertdialog" | "menu" | "tooltip" | "listbox") || e.ct == UIA_MenuControlTypeId || e.ct == UIA_ToolTipControlTypeId) {
            p.occluders.push(e.rect);
        }
        // ---- barra de servidores: cada fila y los textos que la siguen (nombre limpio)
        if e.ct == UIA_GroupControlTypeId && e.name == "Servers sidebar" {
            p.rail_clip = Some(e.rect);
        }
        if e.ct == UIA_TreeItemControlTypeId && (e.id == "rail-home" || e.id == "rail-guild") && p.rail_clip.is_none() {
            p.rail_clip = last_nav.filter(|n| center_in(e.rect, *n));
        }
        if e.ct == UIA_TreeItemControlTypeId && e.id == "rail-guild" && e.rect[2] > 0 {
            p.rail.push((e.rect, vec![e.name.clone()]));
        } else if e.ct == UIA_TextControlTypeId {
            if let Some(last) = p.rail.last_mut().filter(|l| e.rect[1] >= l.0[1] && e.rect[1] <= l.0[1] + l.0[3] && e.rect[0] < l.0[0] + l.0[2]) {
                last.1.push(e.name.clone());
            }
        }
        if e.ct == UIA_TreeItemControlTypeId && e.id == "rail-home" && e.rect[2] > 0 {
            // Con avisos pendientes (solicitudes de amistad) el nombre lleva el número.
            let badge = e.name.split(|c: char| !c.is_ascii_digit()).find(|s| !s.is_empty()).and_then(|s| s.parse().ok()).unwrap_or(0);
            p.home = Some((e.rect, badge));
        }
        if e.id == "user-panel-account" {
            p.me_panel = Some(e.rect);
        }
        // El borde de la barra lateral: un separador alto y estrecho.
        if e.ct == UIA_SeparatorControlTypeId && (e.name == "Resize Sidebar" || (p.sidebar_edge.is_none() && e.rect[3] > 200 && e.rect[2] <= 8)) {
            p.sidebar_edge = Some(e.rect);
        }
        // ---- imágenes cuadradas con nombre: avatares (se resuelven luego con la caché)
        if e.ct == UIA_ImageControlTypeId && (e.rect[2] - e.rect[3]).abs() <= 1 && (20..=128).contains(&e.rect[2]) && !e.name.is_empty() && !e.name.ends_with(" icon") && !e.id.starts_with("icons/") {
            let list = [p.members_clip, p.dms_clip].into_iter().flatten().find(|c| center_in(e.rect, *c));
            p.images.push((e.rect, e.name.clone(), list));
        }
        // Recuadro de una llamada: un botón grande del contenido con un avatar justo en el centro
        // (el avatar llega antes que su botón). Así no depende del idioma de Discord; el nombre
        // en inglés queda para los recuadros con el avatar en otro sitio.
        let centered = || p.sidebar_edge.is_some_and(|s| e.rect[0] >= s[0]) && p.images.iter().any(|(img, ..)| is_call_tile(e.rect, *img));
        if e.ct == UIA_ButtonControlTypeId && e.rect[2] > 0 && (e.name.to_lowercase().starts_with("call tile") || centered()) {
            let user = e.name.rsplit(", ").next().unwrap_or("").trim().to_string();
            p.call_tiles.push((e.rect, user));
        }
        if e.id == "dm-call-avatars" && e.rect[2] > 0 {
            p.dm_call = Some(e.rect);
        }
        if e.ct == UIA_ListControlTypeId {
            if e.name == "Channels" {
                p.side_clip = Some(e.rect);
            } else if e.name.starts_with("Messages in") {
                p.chat_clip = Some(e.rect);
            } else if e.name == "Members" {
                p.members_clip = Some(e.rect);
            } else if e.name == "Direct Messages" {
                p.dms_clip = Some(e.rect);
            } else if main_zone.is_some_and(|z| center_in(e.rect, z)) {
                p.chat_clip.get_or_insert(e.rect);
            } else if side_zone.is_some_and(|z| center_in(e.rect, z)) {
                p.members_clip.get_or_insert(e.rect);
            } else if side_nav.is_some_and(|z| center_in(e.rect, z)) && p.side_clip.is_none() && p.dms_clip.is_none() {
                // Con un servidor abierto, la lista de la barra lateral es la de canales.
                if header_done {
                    p.side_clip = Some(e.rect);
                } else {
                    p.dms_clip = Some(e.rect);
                }
            }
        }
        // ---- cabecera del servidor: «<nombre>, server actions» (o el primer botón sin marca
        // arriba de la barra lateral) y su título
        let top_of_side = side_nav.is_some_and(|n| center_in(e.rect, n) && e.rect[1] < n[1] + 48);
        if e.ct == UIA_ButtonControlTypeId && !header_done && (e.name.ends_with(", server actions") || (e.id.is_empty() && e.rect[2] > 60 && top_of_side)) {
            server_btn = Some(e.rect);
            header_done = true;
            continue;
        }
        if let (Some(btn), true) = (server_btn, e.ct == UIA_TextControlTypeId) {
            // El texto ya no trae posición propia en Discord 2.0: se usa la del botón.
            p.server_name = Some((e.name.clone(), btn));
            server_btn = None;
        }
        // ---- mensajes y su autor
        if let Some(rest) = e.id.strip_prefix("chat-messages-") {
            if let Some((ch, id)) = rest.split_once('-') {
                if let (Ok(ch), Ok(id)) = (ch.parse(), id.parse()) {
                    if e.rect[2] > 0 {
                        p.messages.push(MsgRect { channel: ch, id, rect: e.rect });
                    }
                    if !p.channels.contains(&ch) {
                        p.channels.push(ch);
                    }
                    cur_msg = Some((ch, id, e.name.as_str()));
                }
            }
            continue;
        }
        if let Some((ch, id, group)) = cur_msg {
            if e.ct == UIA_ButtonControlTypeId && e.id.is_empty() && !e.name.is_empty() && e.rect[3] <= 30 && group.starts_with(e.name.as_str()) {
                p.authors.push((e.rect, ch, id));
                cur_msg = None;
            } else if e.id.starts_with("message-content-") {
                // Mensaje agrupado (sin cabecera): no hay nombre visible.
                cur_msg = None;
            }
        }
        if let Some(Ok(ch)) = e.id.strip_prefix("channel-actions-").map(str::parse::<u64>) {
            if !p.channels.contains(&ch) {
                p.channels.push(ch);
            }
        }
        // ---- lista de miembros: fila + avatar cuyo nombre es el @usuario
        if let Some(clip) = p.members_clip {
            if e.ct == UIA_ListItemControlTypeId && inside(e.rect, clip) {
                pending_member = Some(e.rect);
            } else if e.ct == UIA_ImageControlTypeId {
                if let Some(row) = pending_member.take() {
                    let username = e.name.split(", ").next().unwrap_or("").trim();
                    if !username.is_empty() {
                        p.members.push((row, username.to_string()));
                    }
                }
            }
        }
        // ---- usuarios dentro de canales de voz (barra lateral)
        if e.id == "sidebar-channel" {
            in_voice = e.name.contains("(voice channel)") || e.name.contains("(stage channel)");
            channel_icon = true;
            pending_voice = None;
            continue;
        }
        // El icono del canal dice si es de voz o escenario (`icons/VoiceNormal.svg`…).
        if channel_icon && e.ct == UIA_ImageControlTypeId {
            channel_icon = false;
            if e.id.starts_with("icons/Voice") || e.id.starts_with("icons/Stage") {
                in_voice = true;
            }
            continue;
        }
        if e.id == "user-panels" {
            p.user_panels = Some(e.rect);
        }
        // Las categorías van pegadas al borde de la lista; la gente de voz, con sangría.
        let category = e.ct == UIA_ButtonControlTypeId && (e.name.ends_with("(category)") || (e.id.is_empty() && p.side_clip.is_some_and(|c| e.rect[0] <= c[0] + 2)));
        if e.id == "user-panels" || category {
            in_voice = false;
            continue;
        }
        if !in_voice {
            continue;
        }
        if e.ct == UIA_ButtonControlTypeId && e.id.is_empty() {
            pending_voice = Some((e.name.clone(), e.rect));
        } else if e.ct == UIA_TextControlTypeId {
            if let Some((b, btn)) = &pending_voice {
                if !e.name.is_empty() && (*b == e.name || b.starts_with(&format!("{},", e.name))) && e.rect[2] > 2 {
                    p.voice.push((e.name.clone(), e.rect, *btn));
                    pending_voice = None;
                }
            }
        }
    }
    if let Some(btn) = p.me_panel {
        p.me_names = elems.iter().filter(|e| e.ct == UIA_TextControlTypeId && !e.name.is_empty() && center_in(e.rect, btn)).map(|e| e.name.clone()).collect();
    }
    // Las listas de la barra lateral siguen por debajo del panel de tu cuenta: lo que se pinte
    // en ellas se corta donde empieza el panel, como hace Discord.
    if let Some(panel) = p.user_panels {
        for clip in [&mut p.side_clip, &mut p.dms_clip, &mut p.members_clip].into_iter().flatten() {
            *clip = cut_above(*clip, panel);
        }
        for img in &mut p.images {
            if let Some(c) = &mut img.2 {
                *c = cut_above(*c, panel);
            }
        }
    }
    p
}

/// ¿Es `btn` el recuadro de una llamada que tiene el avatar `img` en el centro?
fn is_call_tile(btn: [i32; 4], img: [i32; 4]) -> bool {
    let off = |i: usize| ((btn[i] * 2 + btn[i + 2]) - (img[i] * 2 + img[i + 2])).abs();
    img[2] >= 32 && btn[2] * 2 >= img[2] * 3 && btn[3] * 5 >= img[3] * 6 && off(0) <= 6 && off(1) <= 6
}

/// El @usuario del recuadro que tiene `img` en el centro. Otras imágenes del recuadro (el aviso
/// de tu directo en pausa, por ejemplo) no son su avatar.
fn tile_user(tiles: &[([i32; 4], String)], img: [i32; 4]) -> Option<&str> {
    tiles.iter().find(|(btn, _)| is_call_tile(*btn, img)).map(|(_, user)| user.as_str())
}

/// `list` sin la parte que queda tapada por `panel` cuando el panel ocupa su borde de abajo.
fn cut_above(list: [i32; 4], panel: [i32; 4]) -> [i32; 4] {
    let bottom = list[1] + list[3];
    if overlaps(list, panel) && panel[1] > list[1] && panel[1] < bottom {
        [list[0], list[1], list[2], panel[1] - list[1]]
    } else {
        list
    }
}

/// Copia una zona de la pantalla para leer el color de fondo real.
pub fn grab(rect: [i32; 4]) -> Option<(Vec<u8>, [i32; 4])> {
    let [x, y, w, h] = rect;
    if w <= 0 || h <= 0 {
        return None;
    }
    unsafe {
        let screen = GetDC(None);
        let buf = read_dc(screen, screen, x, y, w, h);
        ReleaseDC(None, screen);
        buf.map(|b| (b, rect))
    }
}

/// Copia una zona de la ventana de Discord tal como la pinta Discord, sin nada de lo que
/// tenga encima (el overlay incluido). Renderiza la ventana entera: ~10 ms, no para cada vuelta.
pub fn grab_window(hwnd: isize, rect: [i32; 4]) -> Option<(Vec<u8>, [i32; 4])> {
    use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, PW_RENDERFULLCONTENT};
    let [x, y, w, h] = rect;
    if w <= 0 || h <= 0 {
        return None;
    }
    unsafe {
        let hwnd = HWND(hwnd as *mut _);
        let mut wr = RECT::default();
        GetWindowRect(hwnd, &mut wr).ok()?;
        let (ww, wh) = (wr.right - wr.left, wr.bottom - wr.top);
        if ww <= 0 || wh <= 0 {
            return None;
        }
        let screen = GetDC(None);
        let full = CreateCompatibleDC(Some(screen));
        let fbmp = CreateCompatibleBitmap(screen, ww, wh);
        let old = SelectObject(full, fbmp.into());
        let ok = PrintWindow(hwnd, full, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT)).as_bool();
        let buf = if ok { read_dc(screen, full, x - wr.left, y - wr.top, w, h) } else { None };
        SelectObject(full, old);
        let _ = DeleteObject(fbmp.into());
        let _ = DeleteDC(full);
        ReleaseDC(None, screen);
        buf.map(|b| (b, rect))
    }
}

/// Lee w×h píxeles (BGRA) de `src` a partir de (x, y).
unsafe fn read_dc(screen: HDC, src: HDC, x: i32, y: i32, w: i32, h: i32) -> Option<Vec<u8>> {
    unsafe {
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp.into());
        let ok = BitBlt(mem, 0, 0, w, h, Some(src), x, y, SRCCOPY).is_ok();
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let lines = if ok { GetDIBits(mem, bmp, 0, h as u32, Some(buf.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS) } else { 0 };
        SelectObject(mem, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        (lines > 0).then_some(buf)
    }
}

/// Un nombre de voz recoloreado a partir de los píxeles de Discord.
#[derive(Clone, Debug)]
pub struct NameArt {
    /// Zona de pantalla que cubre (el texto con un margen para tildes y rabos).
    pub rect: [i32; 4],
    /// Esquina de `rect` respecto a la del nombre que da la accesibilidad (para volver a
    /// colocar una copia guardada cuando la fila se ha movido).
    pub off: [i32; 2],
    pub bg: [u8; 3],
    /// Capturado mientras esa persona hablaba (Discord lo pinta en blanco y en negrita).
    pub lit: bool,
    /// RGBA, `rect[2]` × `rect[3]`.
    pub rgba: std::sync::Arc<Vec<u8>>,
    pub hash: u64,
}

impl PartialEq for NameArt {
    fn eq(&self, o: &Self) -> bool {
        self.rect == o.rect && self.hash == o.hash
    }
}

/// Recolorea un nombre tal como lo pinta Discord, con su fuente, sus letras especiales y sus
/// emojis. `px` es RGBA de `w`×`h`; devuelve RGBA opaco (se pinta sobre su mismo fondo).
///
/// - Texto: cada canal es una mezcla del color del texto con el fondo (ClearType da a cada
///   canal su propia cobertura); se rehace la mezcla con el color del rol, canal a canal.
/// - Emojis, insignias y estilos de nombre con color: manchas de color anchas y densas; se
///   quedan como están. Las franjas de color de ClearType también salen «de color», pero son
///   líneas de 1 o 2 px junto a los trazos, y se tratan como texto.
///
/// None si no hay texto gris que recolorear (p. ej. un nombre que ya trae su propio color).
/// `end`: color del extremo derecho (degradado de izquierda a derecha); igual a `color` para
/// un color liso.
/// El bool dice si el texto estaba resaltado (ver [`LIT_TEXT`]).
pub fn recolor(px: &[u8], w: usize, h: usize, bg: [u8; 3], color: [u8; 3], end: [u8; 3]) -> Option<(Vec<u8>, bool)> {
    let n = w * h;
    if px.len() < n * 4 || n == 0 {
        return None;
    }
    let rgb = |i: usize| [px[i * 4] as f32, px[i * 4 + 1] as f32, px[i * 4 + 2] as f32];
    let bgf = bg.map(|c| c as f32);
    let sub = |a: [f32; 3], b: [f32; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    // Color del texto: entre los grises lejos del fondo, el más repetido (el cuerpo de las
    // letras). El más extremo podría ser un icono más claro que el texto.
    let grey = |p: [f32; 3]| p.iter().cloned().fold(f32::MIN, f32::max) - p.iter().cloned().fold(f32::MAX, f32::min) <= 28.0;
    let far = (0..n).map(rgb).filter(|p| grey(*p)).map(|p| dot(sub(p, bgf), sub(p, bgf))).fold(0.0, f32::max);
    if far < 40.0 * 40.0 {
        return None;
    }
    let mut count: HashMap<[u8; 3], usize> = HashMap::new();
    for i in 0..n {
        let p = rgb(i);
        if grey(p) && dot(sub(p, bgf), sub(p, bgf)) >= far * 0.5 {
            *count.entry(p.map(|c| c as u8)).or_default() += 1;
        }
    }
    let t = count.into_iter().max_by_key(|(_, k)| *k)?.0.map(|c| c as f32);
    let tv = sub(t, bgf);
    let tt = dot(tv, tv);

    // Píxeles que no son una mezcla gris texto/fondo.
    let colored: Vec<bool> = (0..n)
        .map(|i| {
            let v = sub(rgb(i), bgf);
            let a = (dot(v, tv) / tt).clamp(0.0, 1.0);
            let r = sub(v, tv.map(|c| c * a));
            dot(r, r) > 30.0 * 30.0
        })
        .collect();
    // Manchas de color (4-vecinos): emoji si ocupan al menos 5×5, están medio llenas y tienen
    // interior: quitándoles dos veces el borde de un píxel les quedan al menos 9. Un emoji del
    // tamaño del texto mide unos 16 px y es macizo. En el nombre de quien habla (blanco y en
    // negrita), ClearType tiñe casi todos los píxeles de las letras, no solo los bordes, así que
    // los trazos enteros (2-3 px) cuentan como color y antes se quedaban sin recolorear (blancos).
    // Fuera del recorte cuenta como de color: un emoji cortado por el borde sigue siéndolo.
    let erode = |m: &[bool]| -> Vec<bool> {
        let on = |x: isize, y: isize| x < 0 || y < 0 || x >= w as isize || y >= h as isize || m[y as usize * w + x as usize];
        (0..n)
            .map(|i| {
                let (x, y) = ((i % w) as isize, (i / w) as isize);
                m[i] && on(x - 1, y) && on(x + 1, y) && on(x, y - 1) && on(x, y + 1)
            })
            .collect()
    };
    let core = erode(&erode(&colored));
    let mut emoji = vec![false; n];
    let mut seen = vec![false; n];
    for start in 0..n {
        if !colored[start] || seen[start] {
            continue;
        }
        let mut stack = vec![start];
        let mut members = Vec::new();
        seen[start] = true;
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            members.push(i);
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            let mut push = |j: usize| {
                if colored[j] && !seen[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 {
                push(i - 1);
            }
            if x + 1 < w {
                push(i + 1);
            }
            if y > 0 {
                push(i - w);
            }
            if y + 1 < h {
                push(i + w);
            }
        }
        let (bw, bh) = (x1 - x0 + 1, y1 - y0 + 1);
        let inner = members.iter().filter(|&&i| core[i]).count();
        if bw >= 5 && bh >= 5 && members.len() * 2 >= bw * bh && inner >= 9 {
            for i in members {
                emoji[i] = true;
            }
        }
    }

    let mut out = Vec::with_capacity(n * 4);
    for i in 0..n {
        let p = rgb(i);
        if emoji[i] {
            out.extend_from_slice(&[p[0] as u8, p[1] as u8, p[2] as u8, 255]);
            continue;
        }
        // Cobertura por canal; si texto y fondo casi coinciden en un canal, la media.
        let mean = (dot(sub(p, bgf), tv) / tt).clamp(0.0, 1.0);
        let k = (i % w) as f32 / (w.max(2) - 1) as f32;
        let color: [u8; 3] = std::array::from_fn(|c| (color[c] as f32 + (end[c] as f32 - color[c] as f32) * k).round() as u8);
        let mut o = [0u8; 4];
        for c in 0..3 {
            let a = if tv[c].abs() < 12.0 { mean } else { ((p[c] - bgf[c]) / tv[c]).clamp(0.0, 1.0) };
            // Lo que apenas se separa del fondo es el propio fondo (un tema en degradado varía
            // unos pocos niveles dentro del recorte), no texto: se deja intacto.
            let a = if a < 0.06 { 0.0 } else { a };
            // Se parte del píxel de Discord y solo se cambia la parte que es texto: con un tema
            // en degradado el fondo varía dentro del recorte, y así queda el suyo, no uno liso.
            o[c] = (p[c] + a * (color[c] as f32 - t[c])).round().clamp(0.0, 255.0) as u8;
        }
        o[3] = 255;
        out.extend_from_slice(&o);
    }
    let lit = tv.iter().fold(0.0f32, |m, c| m.max(c.abs())) >= LIT_TEXT;
    Some((out, lit))
}

/// Discord pinta el nombre de quien está hablando con el máximo contraste (blanco en el tema
/// oscuro, negro en el claro) y en negrita; el de los demás, en gris. Si algún canal del texto
/// se aleja del fondo al menos esto, el texto capturado es el de alguien hablando (gris sobre
/// fondo oscuro: ~130; blanco: ~215).
const LIT_TEXT: f32 = 190.0;

pub fn pixel(img: &(Vec<u8>, [i32; 4]), sx: i32, sy: i32) -> Option<[u8; 3]> {
    let [x, y, w, h] = img.1;
    let (lx, ly) = (sx - x, sy - y);
    if lx < 0 || ly < 0 || lx >= w || ly >= h {
        return None;
    }
    let i = ((ly * w + lx) * 4) as usize;
    Some([img.0[i + 2], img.0[i + 1], img.0[i]])
}

/// Captura de la barra lateral de Discord para recolorear los nombres de voz. Renderizar la
/// ventana cuesta ~10 ms, así que solo se repite si cambian los nombres o la fila bajo el
/// cursor (Discord cambia su fondo), otra vez poco después por si aún estaba en transición,
/// y una vez por segundo por lo demás.
#[derive(Default)]
struct NameCapture {
    key: (Vec<(String, [i32; 4])>, Vec<u64>),
    hover: Option<usize>,
    at: Option<Instant>,
    again: Option<Instant>,
    img: Option<(Vec<u8>, [i32; 4])>,
}

impl NameCapture {
    fn get(&mut self, hwnd: isize, voice: &[(String, [i32; 4], [i32; 4])], clip: Option<[i32; 4]>, speaking: &[u64]) -> Option<&(Vec<u8>, [i32; 4])> {
        let key = (voice.iter().map(|(n, r, _)| (n.clone(), *r)).collect::<Vec<_>>(), speaking.to_vec());
        let mut cur = POINT::default();
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut cur);
        }
        let hover = voice.iter().position(|(_, _, b)| cur.x >= b[0] && cur.x < b[0] + b[2] && cur.y >= b[1] && cur.y < b[1] + b[3]);
        let now = Instant::now();
        let changed = key != self.key || hover != self.hover;
        let due = self.at.is_none_or(|t| now - t > Duration::from_secs(1)) || self.again.is_some_and(|t| now >= t);
        if changed || due {
            self.img = clip.and_then(|c| grab_window(hwnd, c));
            self.at = Some(now);
            self.again = changed.then(|| now + Duration::from_millis(250));
            self.key = key;
            self.hover = hover;
        }
        self.img.as_ref()
    }
}

/// Recorta un nombre de la captura y lo recolorea con el color del rol.
fn name_art(img: &(Vec<u8>, [i32; 4]), rect: [i32; 4], color: u32, gradient: bool) -> Option<NameArt> {
    let [ix, iy, iw, ih] = img.1;
    // Un poco de margen arriba y abajo para tildes y rabos (g, p, y).
    let x0 = (rect[0] - 1).max(ix);
    let y0 = (rect[1] - 2).max(iy);
    let x1 = (rect[0] + rect[2] + 1).min(ix + iw);
    let y1 = (rect[1] + rect[3] + 2).min(iy + ih);
    let (w, h) = (x1 - x0, y1 - y0);
    if w <= 2 || h <= 2 {
        return None;
    }
    // Recorte en RGBA (la captura viene en BGRA).
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in y0..y1 {
        let s = (((y - iy) * iw + (x0 - ix)) * 4) as usize;
        for p in img.0[s..s + (w * 4) as usize].chunks(4) {
            px.extend_from_slice(&[p[2], p[1], p[0], 255]);
        }
    }
    let bg = edge_color(&px, w as usize, h as usize)?;
    // Lo que va tras un hueco más ancho que un espacio (iconos junto al nombre) se queda
    // como lo pinta Discord; se corta antes de recolorear para que no cuente como texto.
    let cw = ink_width(&px, w as usize, h as usize, bg, 6);
    if cw <= 2 {
        return None;
    }
    let px: Vec<u8> = px.chunks(w as usize * 4).flat_map(|row| row[..cw * 4].iter().copied()).collect();
    let w = cw as i32;
    let rgb = [(color >> 16) as u8, (color >> 8) as u8, color as u8];
    // Degradado: del color del rol a ese mismo color mezclado con blanco a medias.
    let end = if gradient { rgb.map(|c| c + ((255 - c as u16) * 55 / 100) as u8) } else { rgb };
    let (rgba, lit) = recolor(&px, w as usize, h as usize, bg, rgb, end)?;
    let hash = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        rgba.hash(&mut h);
        h.finish()
    };
    Some(NameArt { rect: [x0, y0, w, h], off: [x0 - rect[0], y0 - rect[1]], bg, lit, rgba: std::sync::Arc::new(rgba), hash })
}

/// Color más repetido en el borde de un recorte RGBA (arriba y abajo): el fondo de la fila.
fn edge_color(px: &[u8], w: usize, h: usize) -> Option<[u8; 3]> {
    let mut count: HashMap<[u8; 3], usize> = HashMap::new();
    for y in [0, h - 1] {
        for x in 0..w {
            let i = (y * w + x) * 4;
            *count.entry([px[i], px[i + 1], px[i + 2]]).or_default() += 1;
        }
    }
    count.into_iter().max_by_key(|(_, n)| *n).filter(|(_, n)| *n * 3 >= w).map(|(c, _)| c)
}

/// Ancho hasta el primer hueco de al menos `gap` columnas vacías después de algo de tinta.
fn ink_width(rgba: &[u8], w: usize, h: usize, bg: [u8; 3], gap: usize) -> usize {
    let inked = |x: usize| {
        (0..h).any(|y| {
            let i = (y * w + x) * 4;
            (0..3).any(|c| rgba[i + c].abs_diff(bg[c]) > 24)
        })
    };
    let mut last_ink = None;
    for x in 0..w {
        if inked(x) {
            last_ink = Some(x);
        } else if let Some(l) = last_ink {
            if x - l >= gap {
                return l + 2;
            }
        }
    }
    w
}

/// Rectángulo del marco de perfil de un avatar.
pub fn deco_rect(avatar: [i32; 4]) -> [i32; 4] {
    let side = (avatar[2] as f32 * DECO_SCALE).round() as i32;
    let off = (side - avatar[2]) / 2;
    [avatar[0] - off, avatar[1] - off, side, side]
}

/// Color del fondo junto al marco de un avatar, si es liso: se mira una columna a su
/// izquierda (arriba, medio y abajo). Con una placa de nombre o un degradado detrás no lo es.
/// El fondo a la izquierda del marco, si es liso o un degradado vertical (como el de los
/// recuadros de las llamadas): (color de arriba, color de abajo) del cuadro del marco.
fn flat_bg(avatar: [i32; 4]) -> Option<([u8; 3], [u8; 3])> {
    let d = deco_rect(avatar);
    let col = grab([d[0] - 3, d[1], 1, d[3]])?;
    let at = |y: i32| pixel(&col, d[0] - 3, d[1] + y);
    let h = d[3] - 1;
    let pts: Vec<[u8; 3]> = (0..=4).map(|i| at(i * h / 4)).collect::<Option<_>>()?;
    // Cada punto, donde le toca en la recta entre el de arriba y el de abajo.
    let line = |i: usize, c: usize| pts[0][c] as f32 + (pts[4][c] as f32 - pts[0][c] as f32) * i as f32 / 4.0;
    let fits = (1..4).all(|i| (0..3).all(|c| (pts[i][c] as f32 - line(i, c)).abs() <= 6.0));
    fits.then_some((pts[0], pts[4]))
}

struct AccountDb {
    id: u64,
    path: std::path::PathBuf,
    db: CacheDb,
    /// canal → servidor
    channels: HashMap<u64, u64>,
    loaded: Instant,
}

/// Traduce lo que se ve en pantalla a usuarios y colores, con la caché de la cuenta correcta.
struct Resolver {
    dbs: Vec<AccountDb>,
    built: Instant,
    /// Última vez que se miró si Discord ha cambiado la caché de carpeta.
    checked: Instant,
    names: HashMap<u64, (Instant, HashMap<String, u64>)>,
    usernames: HashMap<(u64, String), Option<u64>>,
    authors: HashMap<u64, u64>,
    /// (cuenta, servidor, usuario) → avatar y marco de perfil.
    anim: HashMap<(u64, Option<u64>, u64), (Instant, Option<crate::dcache::AvatarLook>)>,
    /// cuenta → servidores con icono animado (por nombre).
    icons: HashMap<u64, (Instant, HashMap<String, (u64, String)>)>,
    me: HashMap<u64, u64>,
    /// cuenta → servidores por nombre.
    guilds: HashMap<u64, (Instant, HashMap<String, u64>)>,
    /// (cuenta, servidor) → canales de voz (id, oculto).
    voice_chans: HashMap<(u64, u64), (Instant, Vec<(u64, bool)>)>,
    /// Último panel de cuenta visto y la cuenta que le corresponde.
    signed: (Vec<String>, Option<u64>),
}

/// Canales de voz por los que se pregunta al pasar el ratón por un servidor, como mucho.
const PEEK_MAX: usize = 30;

/// Los datos de avatares cambian poco: se releen como mucho cada 2 minutos.
const ANIM_TTL: Duration = Duration::from_secs(120);

impl Resolver {
    fn new() -> Self {
        Self {
            dbs: Vec::new(),
            built: Instant::now(),
            checked: Instant::now(),
            names: HashMap::new(),
            usernames: HashMap::new(),
            authors: HashMap::new(),
            anim: HashMap::new(),
            icons: HashMap::new(),
            me: HashMap::new(),
            guilds: HashMap::new(),
            voice_chans: HashMap::new(),
            signed: (Vec::new(), None),
        }
    }

    /// La cuenta con la que has entrado en Discord: la que tiene tu nombre visible o tu
    /// @usuario en el panel de abajo a la izquierda. Con varias cuentas, la caché más reciente
    /// no tiene por qué ser la abierta.
    fn signed_in(&mut self, names: &[String]) -> Option<u64> {
        if names.is_empty() {
            return None;
        }
        if self.signed.0 == names {
            return self.signed.1;
        }
        self.ensure();
        let mut found = None;
        for d in self.dbs.iter_mut() {
            let Some((id, shown)) = d.db.me() else { continue };
            let (_, user) = d.db.user(id);
            if names.iter().any(|n| (!shown.is_empty() && *n == shown) || (!user.is_empty() && *n == user)) {
                found = Some(d.id);
                break;
            }
        }
        self.signed = (names.to_vec(), found);
        found
    }

    fn guild_ids(&mut self, account: u64) -> HashMap<String, u64> {
        if let Some((_, m)) = self.guilds.get(&account).filter(|(t, _)| t.elapsed() < ANIM_TTL) {
            return m.clone();
        }
        let m = self.db(account).map(|d| d.guild_ids()).unwrap_or_default();
        self.guilds.insert(account, (Instant::now(), m.clone()));
        m
    }

    fn voice_channels(&mut self, account: u64, guild: u64) -> Vec<(u64, bool)> {
        if let Some((_, v)) = self.voice_chans.get(&(account, guild)).filter(|(t, _)| t.elapsed() < Duration::from_secs(60)) {
            return v.clone();
        }
        let me = self.me(account).unwrap_or(0);
        let v = self.db(account).map(|d| d.voice_channels(guild, me)).unwrap_or_default();
        self.voice_chans.insert((account, guild), (Instant::now(), v.clone()));
        v
    }

    fn me(&mut self, account: u64) -> Option<u64> {
        if let Some(m) = self.me.get(&account) {
            return Some(*m);
        }
        let m = self.db(account)?.me()?.0;
        self.me.insert(account, m);
        Some(m)
    }

    fn look(&mut self, account: u64, guild: Option<u64>, user: u64) -> Option<crate::dcache::AvatarLook> {
        let key = (account, guild, user);
        if let Some((t, v)) = self.anim.get(&key) {
            if t.elapsed() < ANIM_TTL {
                return v.clone();
            }
        }
        let v = Some(self.db(account)?.avatar_look(guild, user));
        if self.anim.len() > 4000 {
            self.anim.clear();
        }
        self.anim.insert(key, (Instant::now(), v.clone()));
        v
    }

    fn animated_icons(&mut self, account: u64) -> HashMap<String, (u64, String)> {
        if let Some((t, m)) = self.icons.get(&account) {
            if t.elapsed() < ANIM_TTL {
                return m.clone();
            }
        }
        let m = self.db(account).map(|d| d.animated_icons()).unwrap_or_default();
        self.icons.insert(account, (Instant::now(), m.clone()));
        m
    }

    /// Nombre de un avatar en pantalla → usuario (apodo, nombre visible o @usuario).
    fn user_by_label(&mut self, account: u64, guild: Option<u64>, label: &str) -> Option<u64> {
        let first = label.split(", ").next().unwrap_or(label).trim();
        if first.is_empty() {
            return None;
        }
        guild.and_then(|g| self.user_by_name(account, g, first)).or_else(|| self.user_by_username(account, first))
    }

    /// Quien está en tu llamada (o tú) por su nombre visible. Hace falta en servidores que
    /// Discord aún no ha guardado en su caché: ahí no hay lista de miembros donde buscar.
    /// Si dos personas se llaman igual no se elige a ninguna.
    fn user_in_call(&mut self, account: u64, people: &[(u64, String)], name: &str) -> Option<u64> {
        let mut found: Vec<u64> = people.iter().filter(|(_, n)| n == name).map(|(id, _)| *id).collect();
        found.dedup();
        match found[..] {
            [one] => Some(one),
            [] => {
                let me = self.me(account)?;
                let (shown, user) = self.db(account)?.user(me);
                (name == shown || name == user).then_some(me)
            }
            _ => None,
        }
    }

    fn channel_map(db: &CacheDb) -> HashMap<u64, u64> {
        db.keys("channels")
            .iter()
            .filter_map(|k| {
                let (g, c) = k.split_once(':')?;
                Some((c.parse().ok()?, g.parse().ok()?))
            })
            .collect()
    }

    fn ensure(&mut self) {
        // Si Discord se muda, su caché vieja sigue ahí y se abre bien, pero ya no cambia.
        if self.checked.elapsed() > Duration::from_secs(30) {
            self.checked = Instant::now();
            let now = find_accounts();
            if self.dbs.iter().any(|d| now.iter().any(|a| a.id == d.id && a.db != d.path)) {
                *self = Self::new();
            }
        }
        if self.dbs.is_empty() {
            self.built = Instant::now();
            for a in find_accounts() {
                if let Ok(db) = CacheDb::open(&a.db) {
                    let channels = Self::channel_map(&db);
                    self.dbs.push(AccountDb { id: a.id, path: a.db, db, channels, loaded: Instant::now() });
                }
            }
        }
    }

    fn default_account(&mut self) -> Option<u64> {
        self.ensure();
        self.dbs.first().map(|d| d.id)
    }

    fn accounts(&mut self) -> Vec<u64> {
        self.ensure();
        self.dbs.iter().map(|d| d.id).collect()
    }

    fn db(&mut self, account: u64) -> Option<&mut CacheDb> {
        self.ensure();
        self.dbs.iter_mut().find(|d| d.id == account).map(|d| &mut d.db)
    }

    /// (cuenta, servidor o None si es un DM) del canal visible.
    fn locate(&mut self, channels: &[u64]) -> Option<(u64, Option<u64>)> {
        self.ensure();
        for attempt in 0..2 {
            for d in &self.dbs {
                if let Some(g) = channels.iter().find_map(|c| d.channels.get(c)) {
                    return Some((d.id, (*g != 0).then_some(*g)));
                }
            }
            if attempt == 1 || channels.is_empty() {
                break;
            }
            // Canal nuevo que aún no teníamos: recargar el mapa (como mucho cada 30 s).
            let mut reloaded = false;
            for d in self.dbs.iter_mut() {
                if d.loaded.elapsed() > Duration::from_secs(30) {
                    d.channels = Self::channel_map(&d.db);
                    d.loaded = Instant::now();
                    reloaded = true;
                }
            }
            if !reloaded {
                break;
            }
        }
        // Si Discord ha movido la caché, los ficheros abiertos ya no sirven.
        if !channels.is_empty() && self.built.elapsed() > Duration::from_secs(60) {
            self.dbs.clear();
        }
        None
    }

    fn user_by_name(&mut self, account: u64, guild: u64, name: &str) -> Option<u64> {
        let fresh = self.names.get(&guild).is_some_and(|(t, _)| t.elapsed() < Duration::from_secs(45));
        if !fresh {
            let db = self.db(account)?;
            let mut map = HashMap::new();
            for (k, m) in db.with_prefix("members", &pad(guild)) {
                let Some(uid) = k.split_once(':').and_then(|(_, u)| u.parse::<u64>().ok()) else { continue };
                let (display, username) = db.user(uid);
                if let Some(n) = m["nick"].as_str().filter(|s| !s.is_empty()) {
                    map.insert(n.to_string(), uid);
                }
                map.entry(display).or_insert(uid);
                if !username.is_empty() {
                    map.entry(username).or_insert(uid);
                }
            }
            self.names.insert(guild, (Instant::now(), map));
        }
        self.names.get(&guild)?.1.get(name).copied()
    }

    fn user_by_username(&mut self, account: u64, username: &str) -> Option<u64> {
        let key = (account, username.to_string());
        if let Some(v) = self.usernames.get(&key) {
            return *v;
        }
        let v = self.db(account)?.user_by_username(username);
        if self.usernames.len() > 5000 {
            self.usernames.clear();
        }
        self.usernames.insert(key, v);
        v
    }

    fn author_of(&mut self, account: u64, channel: u64, msg: u64) -> Option<u64> {
        if let Some(a) = self.authors.get(&msg) {
            return Some(*a);
        }
        let v = self.db(account)?.message(channel, msg)?;
        let a = v["author"]["id"].as_str()?.parse().ok()?;
        if self.authors.len() > 5000 {
            self.authors.clear();
        }
        self.authors.insert(msg, a);
        Some(a)
    }
}

/// Milisegundos desde la última pulsación o movimiento de ratón en todo el sistema.
fn ms_since_input() -> u64 {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut li = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe {
        if !GetLastInputInfo(&mut li).as_bool() {
            return u64::MAX;
        }
        GetTickCount().wrapping_sub(li.dwTime) as u64
    }
}

/// Espera hasta la siguiente lectura. Se lee seguido justo cuando algo cambia o estás
/// usando Discord, y se descansa el resto del tiempo. Nunca se lee más tiempo del que se
/// descansa (como mucho la mitad del tiempo ocupado).
fn next_delay(speed: crate::config::ScanSpeed, spent_ms: u64, focused: bool, burst: bool, idle_ms: u64) -> u64 {
    use crate::config::ScanSpeed::*;
    // (ráfaga, usando Discord, Discord delante sin tocarlo, Discord detrás)
    let (b, active, idle, back) = match speed {
        Fast => (16, 40, 200, 500),
        Balanced => (60, 110, 350, 800),
        Saver => (180, 300, 700, 1300),
    };
    let base = if burst {
        b
    } else if focused && idle_ms < 1500 {
        active
    } else if focused {
        idle
    } else {
        back
    };
    base.max(spent_ms)
}

/// Mensajes que han desaparecido de la lista visible «en su sitio»: el anterior y el
/// siguiente siguen ahí y ahora están pegados. Un desplazamiento nunca produce eso.
fn vanished_in_place(prev: &[(u64, u64)], now: &[(u64, u64)]) -> Vec<(u64, u64)> {
    let pos: HashMap<(u64, u64), usize> = now.iter().enumerate().map(|(i, k)| (*k, i)).collect();
    let mut out = Vec::new();
    for w in prev.windows(3) {
        let (a, m, b) = (w[0], w[1], w[2]);
        if pos.contains_key(&m) {
            continue;
        }
        if let (Some(pa), Some(pb)) = (pos.get(&a), pos.get(&b)) {
            if *pb == *pa + 1 {
                out.push(m);
            }
        }
    }
    out
}

/// Elemento de UIA que se puede usar desde otro hilo. Los objetos del cliente de UIA viven en
/// el apartamento multihilo (`COINIT_MULTITHREADED`, en los dos hilos que los usan), donde
/// las llamadas desde cualquier hilo son válidas.
struct Agile(IUIAutomationElement);
unsafe impl Send for Agile {}

/// Elementos de referencia de una lista con scroll y dónde estaban en la última lectura
/// completa. Hay varios porque Discord quita del árbol las filas que salen de la vista: si
/// desaparece el primero se mira el siguiente, sin perder la cuenta del desplazamiento.
struct Anchor {
    list: [i32; 4],
    els: Vec<(Agile, [i32; 4])>,
}

type FastShared = std::sync::Arc<std::sync::Mutex<(u64, Vec<Anchor>)>>;

/// Cuánto se ha desplazado cada lista desde la última lectura completa. Las listas en las que
/// no queda ningún elemento de referencia van aparte (`lost`).
fn measure(anchors: &[Anchor]) -> (Vec<([i32; 4], i32)>, Vec<[i32; 4]>) {
    let mut shifts = Vec::new();
    let mut lost = Vec::new();
    for a in anchors {
        // Mismo tamaño: se ha desplazado. Otro tamaño o error: ya no está; se prueba el siguiente.
        let dy = a.els.iter().find_map(|(el, base)| {
            let r = unsafe { el.0.CurrentBoundingRectangle() }.ok().and_then(rect_of)?;
            (r[2] == base[2] && r[3] == base[3]).then(|| r[1] - base[1])
        });
        match dy {
            Some(0) => {}
            Some(dy) => shifts.push((a.list, dy)),
            None => lost.push(a.list),
        }
    }
    (shifts, lost)
}

/// Modo ultrarrápido: con Discord delante, cada ~2 ms se pregunta dónde está un elemento
/// conocido de cada lista (una sola llamada a Discord por lista, ~0,3 ms frente a los
/// 40-100 ms de releer el árbol entero). Si se ha movido, las marcas de esa lista se mueven
/// lo mismo al momento y se pide una lectura completa para confirmar.
fn spawn_fast(shared: SharedRef, fast: FastShared) {
    std::thread::Builder::new()
        .name("uia-fast".into())
        .spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let mut last_wake = Instant::now();
            // Solo depuración: HZ_ULTRA_ANY=1 lo activa aunque Discord no esté delante (medir).
            let any_focus = cfg!(debug_assertions) && std::env::var_os("HZ_ULTRA_ANY").is_some();
            let mut published: (u64, Vec<([i32; 4], i32)>) = (0, Vec::new());
            // Último cambio de desplazamiento: mientras algo se mueve se mira cada 1 ms.
            let mut moved = Instant::now() - Duration::from_secs(1);
            let mut stats = (0u32, Duration::ZERO, Instant::now());
            loop {
                if shared.quit_requested.load(Ordering::Relaxed) {
                    return;
                }
                let d = shared.rt().discord;
                let on = {
                    let c = shared.cfg();
                    c.overlay.enabled && c.overlay.ultra_focused
                };
                // Con el seguimiento por imagen en marcha, este sondeo sobra (ver `scroll`).
                let pixel = shared.rt().pixel_scroll;
                if !(on && d.found && (d.focused || any_focus) && !d.minimized) || pixel {
                    std::thread::sleep(Duration::from_millis(60));
                    continue;
                }
                let t = Instant::now();
                let (generation, mut shifts, lost) = {
                    let g = fast.lock().unwrap();
                    let (s, l) = measure(&g.1);
                    (g.0, s, l)
                };
                // Lista sin referencias (todas fuera de la vista): se mantiene lo último medido
                // hasta la próxima lectura completa, en vez de devolver sus marcas atrás de golpe.
                if published.0 == generation {
                    for l in &lost {
                        if let Some(prev) = published.1.iter().find(|s| s.0 == *l) {
                            shifts.push(*prev);
                        }
                    }
                }
                let spent = t.elapsed();
                stats = (stats.0 + 1, stats.1 + spent, stats.2);
                if (generation, &shifts) != (published.0, &published.1) {
                    {
                        let mut rt = shared.rt();
                        if rt.adorn.generation == generation {
                            rt.shift = (generation, shifts.clone());
                        }
                    }
                    shared.repaint();
                    if shifts != published.1 {
                        moved = Instant::now();
                    }
                    published = (generation, shifts.clone());
                }
                let lost = !lost.is_empty();
                // Algo se mueve o ha desaparecido: lectura completa enseguida (sin saturar).
                if (!shifts.is_empty() || lost) && last_wake.elapsed() > Duration::from_millis(30) {
                    last_wake = Instant::now();
                    shared.uia(UiaReq::Wake);
                }
                if cfg!(debug_assertions) && stats.2.elapsed() > Duration::from_secs(5) && stats.0 > 0 {
                    shared.log(format!("[fast] {} consultas · {:.2} ms de media", stats.0, stats.1.as_secs_f64() * 1000.0 / stats.0 as f64));
                    stats = (0, Duration::ZERO, Instant::now());
                }
                let period = if moved.elapsed() < Duration::from_millis(250) { Duration::from_millis(1) } else { Duration::from_millis(2) };
                std::thread::sleep(period.saturating_sub(spent).max(Duration::from_micros(250)));
            }
        })
        .expect("uia-fast thread");
}

pub fn spawn(shared: SharedRef, _rt: tokio::runtime::Handle) {
    let (tx, rx) = mpsc::channel::<UiaReq>();
    let _ = shared.uia_tx.set(tx);
    let fast: FastShared = Default::default();
    spawn_fast(shared.clone(), fast.clone());
    std::thread::Builder::new()
        .name("uia".into())
        .spawn(move || {
            // Si falla al arrancar, se reintenta: sin este hilo no se lee nada de la pantalla
            // (ni las marcas ni la lista de servidores de Emojis y stickers).
            let mut tries = 0;
            let uia = loop {
                match Uia::new() {
                    Ok(u) => break u,
                    Err(e) => {
                        tries += 1;
                        if tries == 10 {
                            shared.log(format!("Accesibilidad no disponible: {e}"));
                        }
                        std::thread::sleep(Duration::from_secs(if tries < 10 { 1 } else { 30 }));
                    }
                }
            };
            if tries > 0 {
                shared.log(format!("Accesibilidad lista tras {tries} reintentos"));
            }
            let mut resolver = Resolver::new();
            let mut fake_done = !(cfg!(debug_assertions) && std::env::var_os("HZ_FAKE_MARKS").is_some());
            let mut last_report = Instant::now();
            let mut prev_order: Vec<(u64, u64)> = Vec::new();
            let mut asked_hidden = false;
            let mut delay = Duration::from_millis(300);
            // Hasta cuándo seguir leyendo seguido (tras un clic o un cambio en pantalla).
            let mut burst_until = Instant::now();
            let mut names_cap = NameCapture::default();
            // Última versión recoloreada de cada nombre en cada estado (hablando o no).
            let mut name_arts: HashMap<(String, bool), (NameArt, u32, bool)> = HashMap::new();
            // Desde cuándo se mantienen las posiciones de antes en cada lista (ver abajo).
            let mut kept_since: HashMap<[i32; 4], Instant> = HashMap::new();
            loop {
                // Espera hasta la siguiente lectura, atendiendo peticiones del overlay mientras.
                let deadline = Instant::now() + delay;
                loop {
                    let left = deadline.saturating_duration_since(Instant::now());
                    match rx.recv_timeout(left) {
                        Ok(UiaReq::Card(r)) => {
                            if let Some(db) = resolver.db(r.account) {
                                let card = db.user_card(r.guild, r.user);
                                shared.rt().card = Some((r, card));
                                shared.repaint();
                            }
                        }
                        Ok(UiaReq::Message { account, channel, id }) => {
                            let v = resolver.db(account).and_then(|db| db.message(channel, id)).unwrap_or(serde_json::Value::Null);
                            shared.rt().msg_detail = Some((id, v));
                            shared.repaint();
                        }
                        Ok(UiaReq::Expressions(guild)) => {
                            // El servidor puede ser de cualquiera de tus cuentas: la primera que
                            // tenga algo guardado de él.
                            let mut found = (Vec::new(), Vec::new());
                            for a in resolver.accounts() {
                                if let Some(db) = resolver.db(a) {
                                    let x = db.expressions(guild);
                                    if !x.0.is_empty() || !x.1.is_empty() {
                                        found = x;
                                        break;
                                    }
                                }
                            }
                            shared.rt().expressions = Some((guild, found.0, found.1));
                            shared.repaint();
                        }
                        Ok(UiaReq::Places) => {
                            // La cuenta abierta en Discord primero (su orden es el que ves); de las
                            // demás, lo que no esté ya. Luego servidores antes que DMs, sin
                            // deshacer el orden dentro de cada grupo.
                            let current = shared.rt().adorn.account;
                            let mut accounts = resolver.accounts();
                            accounts.sort_by_key(|a| Some(*a) != current);
                            let mut all: Vec<crate::dcache::PlaceInfo> = Vec::new();
                            for a in accounts {
                                if let Some(db) = resolver.db(a) {
                                    for p in db.places() {
                                        if !all.iter().any(|x| x.place.guild == p.place.guild && x.place.id == p.place.id) {
                                            all.push(p);
                                        }
                                    }
                                }
                            }
                            all.sort_by_key(|p| !p.place.guild);
                            shared.rt().places = Some(all);
                            shared.repaint();
                        }
                        Ok(UiaReq::Wake) => {
                            // Dejar a Discord un instante para que actualice su árbol.
                            std::thread::sleep(Duration::from_millis(12));
                            burst_until = Instant::now() + Duration::from_millis(900);
                            break;
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => break,
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                }
                if shared.quit_requested.load(Ordering::Relaxed) {
                    return;
                }
                let d = shared.rt().discord;
                let cfg = shared.cfg().overlay.clone();
                let logger_confirm = shared.cfg().logger.ui_confirm && shared.cfg().logger.enabled;
                let animate = cfg.animate.mine || cfg.animate.others || cfg.animate.servers;
                let wanted = cfg.enabled
                    && (cfg.voice_colors
                        || cfg.deleted_markers
                        || cfg.edited_markers
                        || cfg.user_cards
                        || cfg.message_tools
                        || cfg.hidden_badge
                        || cfg.guild_peek
                        || animate
                        || cfg.transition.style != crate::config::TransitionStyle::Off
                        || cfg.look.home_icon.enabled
                        || cfg.look.home_icon.ring != crate::config::BorderStyle::Off
                        || cfg.look.brand.enabled
                        || logger_confirm);
                if !wanted || !d.found || d.minimized || shared.overlay_hidden.load(Ordering::Relaxed) {
                    let had = { !shared.rt().adorn.messages.is_empty() || !shared.rt().adorn.voice.is_empty() || !shared.rt().adorn.avatars.is_empty() };
                    if had {
                        shared.rt().adorn = Adorn::default();
                        shared.repaint();
                    }
                    shared.rt().hidden_voice_want.clear();
                    prev_order.clear();
                    delay = Duration::from_millis(400);
                    continue;
                }
                let t = Instant::now();
                let (elems, live) = match uia.scan(d.hwnd) {
                    Ok(e) => e,
                    Err(_) => {
                        delay = Duration::from_millis(600);
                        continue;
                    }
                };
                let p = parse(&elems);
                // Solo depuración: HZ_ROLES=1 cuenta los roles ARIA que expone Discord.
                if cfg!(debug_assertions) && std::env::var_os("HZ_ROLES").is_some() && last_report.elapsed() > Duration::from_secs(3) {
                    let mut n: HashMap<(&str, i32), usize> = HashMap::new();
                    for e in &elems {
                        *n.entry((e.role.as_str(), e.ct.0)).or_default() += 1;
                    }
                    let mut v: Vec<_> = n.into_iter().collect();
                    v.sort_by(|a, b| b.1.cmp(&a.1));
                    shared.log(format!("[roles] {v:?}"));
                }
                if !fake_done && p.messages.len() >= 3 {
                    fake_done = true;
                    fake_marks(&shared, &p.messages);
                }

                // ---- borrados vistos en pantalla
                let order: Vec<(u64, u64)> = p.messages.iter().map(|m| (m.channel, m.id)).collect();
                if !prev_order.is_empty() && prev_order.first().map(|x| x.0) == order.first().map(|x| x.0) {
                    let gone = vanished_in_place(&prev_order, &order);
                    if !gone.is_empty() {
                        let mut rt = shared.rt();
                        for (c, m) in gone {
                            rt.ui_vanished.push_back((c, m, Instant::now()));
                        }
                    }
                }
                {
                    let mut rt = shared.rt();
                    while rt.ui_vanished.front().is_some_and(|x| x.2.elapsed() > Duration::from_secs(30)) {
                        rt.ui_vanished.pop_front();
                    }
                }
                prev_order = order;

                let located = resolver.locate(&p.channels);
                // Sin canal reconocible (p. ej. la portada de los MD) se usa la cuenta más reciente.
                // La cuenta del panel de abajo a la izquierda manda: un canal puede estar en la
                // caché de las dos cuentas.
                let signed = resolver.signed_in(&p.me_names);
                // Solo depuración: HZ_ACCOUNT_LOG dice si la cuenta abierta es la de la caché más
                // reciente (sin nombres).
                if cfg!(debug_assertions) && std::env::var_os("HZ_ACCOUNT_LOG").is_some() {
                    let first = resolver.default_account();
                    shared.log(format!("[cuenta] {} textos en el panel, {} cuentas; abierta encontrada: {}; es la más reciente: {}", p.me_names.len(), resolver.accounts().len(), signed.is_some(), signed.is_some() && signed == first));
                }
                if let Some(a) = signed {
                    shared.rt().signed_in = Some(a);
                }
                let account = signed.or(located.map(|l| l.0)).or_else(|| resolver.default_account());
                let guild = located.and_then(|l| l.1);

                // ---- nombres de voz con color de rol
                let mut voice = Vec::new();
                let mut users = Vec::new();
                if (cfg.voice_colors || cfg.user_cards) && !p.voice.is_empty() {
                    // Quién habla (si la voz está conectada): al cambiar, se vuelve a capturar.
                    let speaking: Vec<u64> =
                        shared.rt().voice.as_ref().map(|v| v.members.iter().filter(|m| m.speaking).map(|m| m.id).collect()).unwrap_or_default();
                    let img = if cfg.voice_colors { names_cap.get(d.hwnd, &p.voice, p.side_clip, &speaking) } else { None };
                    for (name, rect, _) in &p.voice {
                        let uid = match (account, guild) {
                            (Some(a), Some(g)) => resolver.user_by_name(a, g, name),
                            _ => None,
                        };
                        if let (Some(a), Some(u)) = (account, uid) {
                            users.push(UserTarget { rect: *rect, user: UserRef { account: a, guild, user: u } });
                        }
                        if cfg.voice_colors {
                            let color = match (account, guild, uid) {
                                (Some(a), Some(g), Some(u)) => resolver.db(a).and_then(|db| db.role_color(g, u)),
                                _ => None,
                            };
                            let art = match (color, img) {
                                (Some(c), Some(img)) => name_art(img, *rect, c, cfg.look.name_gradient),
                                _ => None,
                            };
                            let other = match (&art, color) {
                                (Some(a), Some(c)) => {
                                    name_arts.insert((name.clone(), a.lit), (a.clone(), c, cfg.look.name_gradient));
                                    // La del otro estado solo vale si es del mismo color, degradado
                                    // y fondo (si cambias de tema, se descarta).
                                    name_arts
                                        .get(&(name.clone(), !a.lit))
                                        .filter(|(o, oc, og)| *oc == c && *og == cfg.look.name_gradient && o.bg == a.bg)
                                        .map(|(o, _, _)| {
                                            let mut o = o.clone();
                                            o.rect[0] = rect[0] + o.off[0];
                                            o.rect[1] = rect[1] + o.off[1];
                                            o
                                        })
                                }
                                _ => None,
                            };
                            voice.push(VoiceName { rect: *rect, name: name.clone(), color, uid, art, other });
                        }
                    }
                    if name_arts.len() > 200 {
                        name_arts.retain(|(n, _), _| p.voice.iter().any(|v| v.0 == *n));
                    }
                }
                // ---- autores de mensajes y lista de miembros (para la tarjeta con Alt)
                if cfg.user_cards {
                    if let Some(a) = account {
                        for (rect, ch, id) in &p.authors {
                            if let Some(u) = resolver.author_of(a, *ch, *id) {
                                users.push(UserTarget { rect: *rect, user: UserRef { account: a, guild, user: u } });
                            }
                        }
                        for (rect, username) in &p.members {
                            if let Some(u) = resolver.user_by_username(a, username) {
                                users.push(UserTarget { rect: *rect, user: UserRef { account: a, guild, user: u } });
                            }
                        }
                    }
                }
                // ---- canales ocultos del servidor abierto
                let mut hidden = None;
                let mut want_voice = Vec::new();
                if cfg.hidden_badge {
                    if let (Some(a), Some(g), Some((name, _)), Some(list)) = (account, guild, &p.server_name, p.side_clip) {
                        let hidden_list = {
                            let rt = shared.rt();
                            rt.hidden.iter().find(|(acc, _)| *acc == a).and_then(|(_, gs)| gs.iter().find(|x| x.id == g).map(|x| x.channels.clone()))
                        };
                        if hidden_list.is_none() && !asked_hidden {
                            asked_hidden = true;
                            shared.hidden_generation.fetch_add(1, Ordering::Relaxed);
                        }
                        if let Some(channels) = hidden_list.filter(|h| !h.is_empty()) {
                            if cfg.hidden_voice {
                                want_voice = channels.iter().filter(|c| matches!(c.kind, 2 | 13)).map(|c| c.id).collect();
                            }
                            hidden = Some(HiddenRow { list, guild_name: name.clone(), hidden: channels });
                        }
                    }
                }
                // Solo depuración: HZ_FAKE_HIDDEN inventa dos canales ocultos (uno de voz con
                // gente) en el servidor abierto, para ver la fila sin un servidor que los tenga.
                if cfg!(debug_assertions) && std::env::var_os("HZ_FAKE_HIDDEN").is_some() && (hidden.is_none() || std::env::var("HZ_FAKE_HIDDEN").is_ok_and(|v| v.parse::<u64>().is_ok())) {
                    if let (Some((name, _)), Some(list)) = (&p.server_name, p.side_clip) {
                        let ch = |id, kind, redacted| HiddenChannel {
                            id,
                            name: if redacted { crate::dcache::hidden_label(kind).into() } else { "Voz de prueba".into() },
                            redacted,
                            kind,
                            category: "Prueba (HZ_FAKE_HIDDEN)".into(),
                            topic: String::new(),
                            remembered: false,
                            had_access: false,
                        };
                        // HZ_FAKE_HIDDEN=n: n canales (para ver la lista con scroll).
                        let n = std::env::var("HZ_FAKE_HIDDEN").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(2).max(2);
                        let mut chans = vec![ch(1, 0, true), ch(2, 2, false)];
                        chans.extend((3..=n).map(|i| ch(i, 0, true)));
                        hidden = Some(HiddenRow { list, guild_name: name.clone(), hidden: chans });
                        // Avatares por defecto de Discord (públicos): nadie real.
                        let fake = |id: u64, name: &str, color, muted, deaf| crate::voice::HiddenMember {
                            id,
                            name: name.into(),
                            color,
                            avatar: format!("https://cdn.discordapp.com/embed/avatars/{}.png", id % 6),
                            muted,
                            deaf,
                        };
                        let members = vec![fake(1, "Usuario de prueba", Some(0x1FC8FF), false, false), fake(2, "Otra persona con un nombre largo", None, true, true)];
                        shared.rt().hidden_voice.insert(2, crate::voice::HiddenVoice { members, at: Instant::now(), error: None });
                    }
                }
                // ---- servidor bajo el cursor en la barra: quién está en voz (también oculta)
                let mut rail = Vec::new();
                let mut peek = None;
                if let (true, Some(a)) = (cfg.guild_peek, account) {
                    let ids = resolver.guild_ids(a);
                    rail = p.rail.iter().filter_map(|(r, names)| Some((*r, *names.iter().find_map(|n| ids.get(n))?))).collect();
                    let mut cur = POINT::default();
                    unsafe {
                        let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut cur);
                    }
                    let inside = |r: [i32; 4]| cur.x >= r[0] && cur.x < r[0] + r[2] && cur.y >= r[1] && cur.y < r[1] + r[3];
                    let shown = p.rail_clip.is_none_or(inside);
                    // Solo depuración: HZ_PEEK_ROW=n hace como si el cursor estuviera en la fila n.
                    let forced = if cfg!(debug_assertions) { std::env::var("HZ_PEEK_ROW").ok().and_then(|v| v.parse::<usize>().ok()) } else { None };
                    let under = match forced {
                        Some(n) => rail.get(n),
                        None => rail.iter().find(|(r, _)| shown && inside(*r)),
                    };
                    if let Some((_, g)) = under {
                        let chans = resolver.voice_channels(a, *g);
                        // Un límite para no inundar el RPC con servidores enormes.
                        for (id, _) in chans.iter().take(PEEK_MAX) {
                            if !want_voice.contains(id) {
                                want_voice.push(*id);
                            }
                        }
                        // Solo depuración: HZ_FAKE_PEEK pone gente de prueba (avatares por defecto
                        // de Discord, nadie real) en el primer canal visible y en el primer oculto.
                        if cfg!(debug_assertions) && std::env::var_os("HZ_FAKE_PEEK").is_some() {
                            let fake = |id: u64| crate::voice::HiddenMember { id, name: format!("Prueba {id}"), color: None, avatar: format!("https://cdn.discordapp.com/embed/avatars/{}.png", id % 6), muted: false, deaf: false };
                            let mut rt = shared.rt();
                            for (hidden, n) in [(false, 9), (true, 2)] {
                                if let Some((id, _)) = chans.iter().find(|c| c.1 == hidden) {
                                    rt.hidden_voice.insert(*id, crate::voice::HiddenVoice { members: (0..n).map(|i| fake(i + 1)).collect(), at: Instant::now(), error: None });
                                }
                            }
                        }
                        peek = Some((*g, chans.into_iter().take(PEEK_MAX).collect()));
                    }
                }

                // Solo depuración: HZ_PROBE_ALL consulta los canales de voz ocultos de todos los
                // servidores, para comprobar qué responde el RPC sin tener que abrirlos.
                if cfg!(debug_assertions) && std::env::var_os("HZ_PROBE_ALL").is_some() {
                    let rt = shared.rt();
                    want_voice = rt.hidden.iter().flat_map(|(_, gs)| gs.iter()).flat_map(|g| g.channels.iter()).filter(|c| matches!(c.kind, 2 | 13)).map(|c| c.id).take(12).collect();
                    if let Ok(extra) = std::env::var("HZ_PROBE_IDS") {
                        want_voice.extend(extra.split(',').filter_map(|s| s.trim().parse::<u64>().ok()));
                    }
                }
                {
                    let mut rt = shared.rt();
                    if rt.hidden_voice_want != want_voice {
                        rt.hidden_voice_want = want_voice;
                    }
                }

                // ---- avatares e iconos animados (AlwaysAnimate)
                let mut avatars = Vec::new();
                if let (true, Some(a)) = (animate, account) {
                    let me = resolver.me(a);
                    let mut add = |spot: AvatarSpot| {
                        if !avatars.iter().any(|s: &AvatarSpot| s.rect == spot.rect) {
                            avatars.push(spot);
                        }
                    };
                    // Indicador de estado del avatar de 32 px: centro (27, 27), radio ~8.5.
                    let status_hole = Some((0.84, 0.84, 0.29));
                    // Avatar con marco (lista de miembros y panel de tu cuenta, donde Discord lo
                    // enseña). El marco va siempre encima: si no, el avatar animado lo taparía.
                    let framed = |rect: [i32; 4], look: crate::dcache::AvatarLook, clip: Option<[i32; 4]>, cutout: Option<(f32, f32, f32)>| -> Option<AvatarSpot> {
                        let base = AvatarSpot { rect, url: None, shape: Shape::Circle, cutout, clip, deco: None, speaker: None };
                        let Some(d) = look.deco else {
                            return look.animated.then(|| AvatarSpot { url: Some(look.avatar), ..base });
                        };
                        let cover = if d.animated { flat_bg(rect) } else { None };
                        match cover {
                            // Fondo liso: se tapa todo y se pinta avatar y marco, los dos animados.
                            Some(bg) => Some(AvatarSpot { url: Some(look.avatar), deco: Some(DecoSpot { url: d.moving, cover: Some(bg) }), ..base }),
                            // Fondo con dibujo (placa de nombre): el marco animado dejaría ver el
                            // fijo por debajo, así que se pone el fijo encima del avatar animado.
                            None if look.animated => Some(AvatarSpot { url: Some(look.avatar), deco: Some(DecoSpot { url: d.still, cover: None }), ..base }),
                            None => None,
                        }
                    };
                    if cfg.animate.mine {
                        if let (Some(btn), Some(me)) = (p.me_panel, me) {
                            if let Some(spot) = resolver.look(a, None, me).and_then(|l| framed([btn[0] + 4, btn[1] + 6, 32, 32], l, None, status_hole)) {
                                add(spot);
                            }
                        }
                    }
                    let people: Vec<(u64, String)> = shared.rt().voice.as_ref().map(|v| v.members.iter().map(|m| (m.id, m.name.clone())).collect()).unwrap_or_default();
                    let wants = |u: u64| if Some(u) == me { cfg.animate.mine } else { cfg.animate.others };
                    // Discord enseña el marco en la lista de miembros, en la de mensajes directos
                    // y en el chat; en las dos listas además el indicador de estado.
                    for (rect, label, list) in &p.images {
                        // Solo avatares de esas listas o del chat. Fuera de ellas (panel de tu
                        // cuenta, estados, tarjetas) hay imágenes cuadradas con nombre que no son
                        // avatares: un emoji con el mismo nombre que alguien pintaba su foto encima.
                        let chat = p.chat_clip.filter(|c| center_in(*rect, *c));
                        // En llamada: el recuadro de cada participante o la fila de avatares del MD.
                        let call = p.call_tiles.iter().map(|t| t.0).find(|c| center_in(*rect, *c)).or(p.dm_call.filter(|c| center_in(*rect, *c)));
                        if list.is_none() && chat.is_none() && call.is_none() {
                            continue;
                        }
                        if p.user_panels.is_some_and(|panel| center_in(*rect, panel)) {
                            continue;
                        }
                        // En un recuadro manda su @usuario, que es único; los nombres visibles no.
                        let user = tile_user(&p.call_tiles, *rect)
                            .and_then(|name| resolver.user_by_username(a, name))
                            .or_else(|| resolver.user_by_label(a, guild, label))
                            .or_else(|| call.and_then(|_| resolver.user_in_call(a, &people, label)));
                        let Some(u) = user else { continue };
                        if !wants(u) {
                            continue;
                        }
                        let Some(look) = resolver.look(a, guild, u) else { continue };
                        let spot = match list {
                            Some(l) => framed(*rect, look, Some(*l), status_hole),
                            None => framed(*rect, look, chat.or(call), None),
                        };
                        if let Some(spot) = spot {
                            add(spot);
                        }
                    }
                    // Usuarios de los canales de voz: el avatar (24 px) va 8 px dentro de su fila.
                    for (name, _, btn) in &p.voice {
                        let Some(u) = guild.and_then(|g| resolver.user_by_name(a, g, name)).or_else(|| resolver.user_in_call(a, &people, name)) else { continue };
                        if !wants(u) {
                            continue;
                        }
                        if let Some(look) = resolver.look(a, guild, u).filter(|l| l.animated) {
                            add(AvatarSpot { rect: [btn[0] + 8, btn[1] + 4, 24, 24], url: Some(look.avatar), shape: Shape::Circle, cutout: None, clip: p.side_clip, deco: None, speaker: Some(u) });
                        }
                    }
                    if cfg.animate.servers {
                        let icons = resolver.animated_icons(a);
                        for (row, names) in &p.rail {
                            if let Some((_, url)) = names.iter().find_map(|n| icons.get(n)) {
                                // El icono (40 px) está centrado en la fila de 72 px.
                                add(AvatarSpot { rect: [row[0] + 16, row[1], 40, 40], url: Some(url.clone()), shape: Shape::Squircle, cutout: None, clip: p.rail_clip, deco: None, speaker: None });
                            }
                        }
                    }
                }

                // Un avatar (con su marco) que se cruza con algo flotante de Discord se deja al
                // estático de Discord: el menú o el perfil va encima y lo tapa como debe.
                avatars.retain(|s| {
                    let r = if s.deco.is_some() { deco_rect(s.rect) } else { s.rect };
                    !p.occluders.iter().any(|o| overlaps(r, *o))
                });

                // ---- zona de contenido (para las transiciones de canal)
                // Desde el separador de la barra lateral hasta el borde derecho de la ventana,
                // debajo de la barra de título (32 px).
                let r = d.rect;
                let main = p.sidebar_edge.map(|s| s[0] + s[2]).filter(|x| *x > r[0] && *x < r[0] + r[2] && r[3] > 100).map(|x| [x, r[1] + 32, r[0] + r[2] - x, r[3] - 32]);

                let adorn = Adorn {
                    generation: 0,
                    voice,
                    messages: p.messages,
                    users,
                    hidden,
                    avatars,
                    chat_clip: p.chat_clip,
                    side_clip: p.side_clip,
                    main,
                    home: p.home,
                    // La barra de título de Discord ocupa los 32 px de arriba de la ventana.
                    title: (r[2] > 200 && r[3] > 100).then_some([r[0], r[1], r[2], 32]),
                    occluders: p.occluders.clone(),
                    account,
                    scan_ms: t.elapsed().as_millis() as u64,
                    lists: Vec::new(),
                    refs: Vec::new(),
                    rail,
                    peek,
                };
                // Listas con scroll y, en cada una, el elemento que se vigila en el modo
                // ultrarrápido: el más cercano al centro (el que menos riesgo tiene de salir).
                let mut lists: Vec<[i32; 4]> = [p.chat_clip, p.side_clip, p.members_clip, p.dms_clip, p.rail_clip].into_iter().flatten().collect();
                lists.dedup();
                let mut adorn = Adorn { lists: lists.clone(), ..adorn };
                let panel_found = p.user_panels.is_some();
                let anchors: Vec<Anchor> = lists
                    .iter()
                    .filter_map(|clip| {
                        // Los más cercanos al centro, en filas distintas: si uno sale de la vista
                        // quedan otros.
                        let cy = clip[1] + clip[3] / 2;
                        let mut cands: Vec<(usize, &Elem)> = elems
                            .iter()
                            .enumerate()
                            .filter(|(_, e)| e.rect != *clip && e.rect[2] > 16 && e.rect[3] > 8 && e.rect[3] < clip[3] / 2 && inside(e.rect, *clip))
                            .collect();
                        cands.sort_by_key(|(_, e)| (e.rect[1] + e.rect[3] / 2 - cy).abs());
                        let mut els: Vec<(Agile, [i32; 4])> = Vec::new();
                        for (i, e) in cands {
                            if els.len() == 4 {
                                break;
                            }
                            if els.iter().any(|(_, r)| (r[1] - e.rect[1]).abs() < 8) {
                                continue;
                            }
                            if let Ok(el) = unsafe { live.GetElement(i as i32) } {
                                els.push((Agile(el), e.rect));
                            }
                        }
                        (!els.is_empty()).then_some(Anchor { list: *clip, els })
                    })
                    .collect();
                // La lectura completa tarda 40-100 ms: si mientras tanto la lista se ha seguido
                // moviendo, sus posiciones ya son viejas. Se mide ya cuánto (por imagen o, sin
                // ella, con los elementos de referencia), para publicarlas corregidas.
                let changed = {
                    let mut rt = shared.rt();
                    let generation = rt.adorn.generation + 1;
                    let shift = if rt.pixel_scroll {
                        // Con seguimiento por imagen: una lista que se ha movido desde poco antes
                        // de empezar a leer trae posiciones con retraso; se queda con las de la
                        // lectura anterior (que se siguen moviendo con la imagen) hasta que pare.
                        let mut refs = Vec::new();
                        for l in &lists {
                            let Some(m) = rt.motion.iter().find(|m| m.list == *l).copied() else { continue };
                            let dirty = m.moved + crate::scroll::SETTLE > t;
                            // Como mucho 1,5 s seguidos: si algo que no es desplazamiento se tomara
                            // por uno, la lista no se queda para siempre con lo de antes.
                            let fresh = dirty && kept_since.entry(*l).or_insert(t).elapsed() < Duration::from_millis(1500);
                            match rt.adorn.refs.iter().find(|r| r.0 == *l).filter(|_| fresh) {
                                Some(prev) => {
                                    adorn.keep_from(&rt.adorn, *l);
                                    refs.push(*prev);
                                }
                                None => {
                                    kept_since.remove(l);
                                    refs.push((*l, m.offset));
                                }
                            }
                        }
                        let shift = crate::scroll::shifts_for(&refs, &rt.motion);
                        adorn.refs = refs;
                        shift
                    } else {
                        measure(&anchors).0
                    };
                    let changed = !rt.adorn.same_as(&adorn);
                    rt.adorn = Adorn { generation, ..adorn };
                    rt.shift = (generation, shift);
                    *fast.lock().unwrap() = (generation, anchors);
                    changed
                };
                if changed {
                    shared.repaint();
                    // Si algo se ha movido, probablemente siga moviéndose (desplazamiento,
                    // carga del canal): unas cuantas lecturas seguidas.
                    burst_until = burst_until.max(Instant::now() + Duration::from_millis(600));
                }
                if cfg!(debug_assertions) && last_report.elapsed() > Duration::from_secs(5) {
                    last_report = Instant::now();
                    let a = shared.rt().adorn.clone();
                    shared.log(format!(
                        "[uia] {} elementos en {} ms · voz {} · mensajes {} · usuarios {} · ocultos {} · avatares {} · panel de cuenta {}",
                        elems.len(),
                        a.scan_ms,
                        a.voice.len(),
                        a.messages.len(),
                        a.users.len(),
                        a.hidden.as_ref().map_or(0, |b| b.hidden.len()),
                        a.avatars.len(),
                        if panel_found { "sí" } else { "no" }
                    ));
                }
                let spent = t.elapsed().as_millis() as u64;
                delay = Duration::from_millis(next_delay(cfg.speed, spent, d.focused, Instant::now() < burst_until, ms_since_input()));
            }
        })
        .expect("uia thread");
}

/// Solo depuración (HZ_FAKE_MARKS=1): añade en memoria un borrado y una edición falsos
/// entre mensajes visibles para poder ver las marcas sin esperar a un borrado real.
fn fake_marks(shared: &SharedRef, msgs: &[MsgRect]) {
    use crate::dcache::{LogEntry, LogKind};
    let (a, b) = (&msgs[0], &msgs[1]);
    let base = LogEntry {
        kind: LogKind::Deleted,
        at: chrono::Utc::now().timestamp() - 90,
        account: 0,
        guild_id: None,
        channel_id: a.channel,
        message_id: a.id + 1,
        channel: "#prueba".into(),
        dm: false,
        author_id: 1,
        author: "Usuario de prueba".into(),
        bot: false,
        content: "Mensaje borrado de prueba (HZ_FAKE_MARKS) https://example.com/prueba".into(),
        new_content: None,
        attachments: vec![],
        embeds: vec![crate::embed::Embed {
            kind: "article".into(),
            url: "https://example.com/prueba".into(),
            provider: "example.com".into(),
            title: "Vista previa de prueba".into(),
            description: "Así se ve la vista previa de un enlace en un mensaje borrado.".into(),
            color: Some(0x1FC8FF),
            ..Default::default()
        }],
        sent_at: chrono::Utc::now().to_rfc3339(),
        prev_id: Some(a.id),
        next_id: Some(b.id),
        seen_on_screen: true,
    };
    let mut edit = base.clone();
    edit.kind = LogKind::Edited;
    edit.message_id = msgs[2].id;
    edit.content = "Texto original antes de editar".into();
    edit.new_content = Some("Texto editado".into());
    let mut rt = shared.rt();
    rt.msg_log.push_front(base);
    rt.msg_log.push_front(edit);
}

#[cfg(test)]
mod tests {
    use super::{edge_color, ink_width, next_delay, overlaps, parse, recolor, vanished_in_place, Adorn, Elem, MsgRect, NameArt, VoiceName};
    use windows::Win32::UI::Accessibility::{UIA_GroupControlTypeId, UIA_ImageControlTypeId, UIA_ListControlTypeId};

    /// RGBA opaco a partir de colores RGB.
    fn rgba(px: &[[u8; 3]]) -> Vec<u8> {
        px.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect()
    }

    #[test]
    fn recolor_tells_speaking_names_and_keeps_a_gradient_background() {
        // Fondo que cambia de una columna a otra (tema en degradado), texto en dos columnas.
        let bg = [34, 22, 66];
        let (grey, white) = ([149, 155, 164], [242, 243, 245]);
        let row = |t: [u8; 3]| vec![bg, [37, 24, 69], t, t, [31, 20, 63], bg];
        let img: Vec<[u8; 3]> = (0..3).flat_map(|_| row(grey)).collect();
        let (out, lit) = recolor(&rgba(&img), 6, 3, bg, [255, 0, 0], [255, 0, 0]).unwrap();
        assert!(!lit, "texto gris: no está hablando");
        // El fondo de cada columna sigue siendo el suyo, no uno liso.
        assert_eq!(&out[4..8], &[37, 24, 69, 255]);
        assert_eq!(&out[16..20], &[31, 20, 63, 255]);
        assert_eq!(&out[8..12], &[255, 0, 0, 255]);
        let img: Vec<[u8; 3]> = (0..3).flat_map(|_| row(white)).collect();
        assert!(recolor(&rgba(&img), 6, 3, bg, [255, 0, 0], [255, 0, 0]).unwrap().1, "texto blanco: está hablando");
    }

    #[test]
    fn a_name_is_drawn_only_in_the_state_discord_shows() {
        let art = |lit| NameArt { rect: [0; 4], off: [0; 2], bg: [0; 3], lit, rgba: Default::default(), hash: lit as u64 };
        let mut v = VoiceName { rect: [0; 4], name: "a".into(), color: None, uid: Some(1), art: Some(art(false)), other: None };
        assert!(v.art_for(None).is_some_and(|a| !a.lit));
        assert!(v.art_for(Some(false)).is_some());
        assert!(v.art_for(Some(true)).is_none(), "sin la versión hablando, se deja el nombre de Discord");
        v.other = Some(art(true));
        assert!(v.art_for(Some(true)).is_some_and(|a| a.lit));
    }

    #[test]
    fn recolor_gradient_runs_left_to_right() {
        let (bg, text) = ([30, 30, 30], [220, 220, 220]);
        let out = recolor(&rgba(&[text, text, text]), 3, 1, bg, [200, 0, 0], [200, 200, 200]).unwrap().0;
        assert_eq!(&out[0..3], &[200, 0, 0]);
        assert_eq!(&out[4..7], &[200, 100, 100]);
        assert_eq!(&out[8..11], &[200, 200, 200]);
    }

    #[test]
    fn sidebar_lists_stop_where_the_account_panel_starts() {
        let el = |ct, name: &str, id: &str, rect| Elem { ct, name: name.into(), id: id.into(), rect, role: String::new() };
        let elems = vec![
            el(UIA_ListControlTypeId, "Direct Messages", "", [0, 100, 300, 900]),
            // Un avatar visible y otro que ha quedado debajo del panel de la cuenta.
            el(UIA_ImageControlTypeId, "Ana", "", [10, 200, 32, 32]),
            el(UIA_ImageControlTypeId, "Luis", "", [10, 950, 32, 32]),
            // Uno que asoma a medias por arriba: sigue siendo de la lista.
            el(UIA_ImageControlTypeId, "Eva", "", [10, 90, 32, 32]),
            el(UIA_GroupControlTypeId, "", "user-panels", [0, 900, 300, 100]),
        ];
        let p = parse(&elems);
        assert_eq!(p.dms_clip, Some([0, 100, 300, 800]));
        let clip_of = |n: &str| p.images.iter().find(|i| i.1 == n).and_then(|i| i.2);
        assert_eq!(clip_of("Ana"), Some([0, 100, 300, 800]));
        // Con el recorte, del que está bajo el panel no se pinta nada.
        let luis = clip_of("Luis").unwrap();
        assert!(!overlaps([10, 950, 32, 32], luis));
        assert_eq!(clip_of("Eva"), Some([0, 100, 300, 800]));
    }

    #[test]
    fn shift_moves_only_what_is_inside_the_list() {
        let list = [0, 100, 300, 500];
        let mut a = Adorn::default();
        a.messages.push(MsgRect { channel: 1, id: 1, rect: [10, 200, 100, 40] });
        a.messages.push(MsgRect { channel: 1, id: 2, rect: [400, 200, 100, 40] });
        let s = a.shifted(&[(list, -25)]);
        assert_eq!(s.messages[0].rect[1], 175);
        assert_eq!(s.messages[1].rect[1], 200);
    }

    #[test]
    fn logger_scope() {
        use crate::config::{LoggerCfg, PlaceRef, Scope};
        let mut c = LoggerCfg { places: vec![PlaceRef { id: 7, guild: true, name: "g".into() }, PlaceRef { id: 9, guild: false, name: "dm".into() }], ..Default::default() };
        assert!(c.covers(Some(1), 2));
        c.scope = Scope::Only;
        assert!(c.covers(Some(7), 2) && c.covers(None, 9));
        assert!(!c.covers(Some(1), 9) && !c.covers(None, 7));
        c.scope = Scope::Except;
        assert!(!c.covers(Some(7), 2) && c.covers(Some(1), 9));
    }

    #[test]
    fn recolor_text_keeps_emoji() {
        let bg = [34, 22, 66];
        let text = [181, 186, 193];
        // Mitad del camino entre fondo y texto (borde suavizado).
        let half = [107, 104, 129];
        // Franja de ClearType: un píxel suelto «de color» junto a un trazo.
        let fringe = [200, 150, 80];
        // Un icono gris más claro que el texto (no debe pasar por color del texto).
        let light = [240, 240, 240];
        let emoji = [230, 40, 40];
        // 10×5: fondo, texto, borde (franja en la fila 1, icono claro en la 4), fondo y un emoji de 5×5.
        let mut img = Vec::new();
        for y in 0..5 {
            let edge = match y {
                1 => fringe,
                4 => light,
                _ => half,
            };
            img.extend_from_slice(&[bg, text, edge, bg, bg, emoji, emoji, emoji, emoji, emoji]);
        }
        let out = recolor(&rgba(&img), 10, 5, bg, [255, 0, 0], [255, 0, 0]).unwrap().0;
        let px = |x: usize, y: usize| &out[(y * 10 + x) * 4..(y * 10 + x) * 4 + 4];
        assert_eq!(px(0, 0), &[34, 22, 66, 255]);
        // El cuerpo del texto queda exactamente en el color del rol.
        assert_eq!(px(1, 0), &[255, 0, 0, 255]);
        assert!((140..=150).contains(&px(2, 0)[0]), "{:?}", px(2, 0));
        // La franja se recolorea canal a canal: no se queda naranja.
        assert_eq!(px(2, 1), &[255, 5, 59, 255]);
        assert_eq!(px(7, 2), &[230, 40, 40, 255]);
        // Sin texto gris (un nombre que ya trae color): no se toca.
        assert!(recolor(&rgba(&[bg, emoji]), 2, 1, bg, [255, 0, 0], [255, 0, 0]).is_none());
    }

    #[test]
    fn bold_cleartype_fringes_are_text_not_emoji() {
        // Nombre en negrita de quien habla: blanco con franjas de ClearType de 2 px que se
        // juntan en una «U» de 6×8 (más de la mitad llena, pero hueca). Antes se tomaba por
        // emoji y se quedaba blanca.
        let bg = [30, 28, 60];
        let white = [235, 235, 240];
        let fringe = [250, 190, 120];
        let (w, h) = (10, 10);
        let mut img = vec![bg; w * h];
        for y in 0..h {
            img[y * w] = white;
        }
        for y in 1..9 {
            for x in 2..8 {
                let wall = x < 4 || x >= 6 || y >= 7;
                if wall {
                    img[y * w + x] = fringe;
                }
            }
        }
        // Y un trazo entero teñido de 3 px de ancho y 8 de alto (una «l» en negrita).
        for y in 1..9 {
            img[y * w + 9] = fringe;
        }
        let out = recolor(&rgba(&img), w, h, bg, [40, 80, 220], [40, 80, 220]).unwrap().0;
        let stroke = (4 * w + 9) * 4;
        assert_ne!(&out[stroke..stroke + 3], &fringe[..]);
        // La franja se recolorea canal a canal (su rojo, casi todo texto, baja al del rol): no
        // se queda como estaba.
        let i = (4 * w + 2) * 4;
        assert_eq!(&out[i..i + 4], &[55, 69, 113, 255]);
    }

    #[test]
    fn name_crop() {
        // Fila de 20 px: tinta, hueco de 3 (espacio), tinta, hueco de 8, icono.
        let ink = |x: usize| matches!(x, 0..=2 | 6..=8 | 17..=19);
        let row: Vec<u8> = (0..20).flat_map(|x| if ink(x) { [200, 200, 200, 255] } else { [1, 2, 3, 255] }).collect();
        assert_eq!(ink_width(&row, 20, 1, [1, 2, 3], 6), 10);
        // Bordes con fondo mayoritario.
        let px = rgba(&[[1, 2, 3], [1, 2, 3], [9, 9, 9], [1, 2, 3]]);
        assert_eq!(edge_color(&px, 2, 2), Some([1, 2, 3]));
    }
    use crate::config::ScanSpeed;

    #[test]
    fn delay_tiers() {
        // Ráfaga tras un clic o un cambio de canal: lo más rápido de cada modo.
        assert_eq!(next_delay(ScanSpeed::Fast, 5, true, true, 0), 16);
        // Usando Discord, sin tocarlo un rato, y con Discord detrás.
        assert_eq!(next_delay(ScanSpeed::Fast, 5, true, false, 100), 40);
        assert_eq!(next_delay(ScanSpeed::Fast, 5, true, false, 5000), 200);
        assert_eq!(next_delay(ScanSpeed::Fast, 5, false, false, 0), 500);
        // Ahorro siempre espera más que Rápido.
        assert!(next_delay(ScanSpeed::Saver, 5, true, true, 0) > next_delay(ScanSpeed::Fast, 5, true, true, 0));
        // Si la lectura tardó más que la pausa, nunca se encadena sin descanso.
        assert_eq!(next_delay(ScanSpeed::Fast, 90, true, true, 0), 90);
    }

    #[test]
    fn vanish() {
        let prev = [(1, 10), (1, 11), (1, 12), (1, 13)];
        // 11 desaparece y 10/12 quedan pegados: borrado.
        assert_eq!(vanished_in_place(&prev, &[(1, 10), (1, 12), (1, 13)]), vec![(1, 11)]);
        // Desplazamiento: se van los de arriba, nada en medio.
        assert!(vanished_in_place(&prev, &[(1, 12), (1, 13), (1, 14)]).is_empty());
        // Sin cambios.
        assert!(vanished_in_place(&prev, &prev).is_empty());
    }

    #[test]
    fn finds_the_layout_in_any_language() {
        use windows::Win32::UI::Accessibility::*;
        let el = |ct, role: &str, name: &str, id: &str, rect| Elem { ct, name: name.into(), id: id.into(), rect, role: role.into() };
        let elems = vec![
            el(UIA_GroupControlTypeId, "navigation", "Barra lateral de servidores", "", [0, 30, 72, 900]),
            el(UIA_TreeItemControlTypeId, "treeitem", "Mensajes directos", "rail-home", [0, 30, 72, 40]),
            el(UIA_GroupControlTypeId, "navigation", "Prueba (servidor)", "", [73, 30, 300, 1000]),
            el(UIA_ButtonControlTypeId, "button", "Prueba, acciones de servidor", "", [81, 38, 150, 32]),
            el(UIA_ButtonControlTypeId, "button", "Sin nivel", "", [90, 45, 18, 18]),
            el(UIA_TextControlTypeId, "heading", "Prueba", "", [110, 44, 80, 20]),
            el(UIA_ListControlTypeId, "list", "Canales", "", [73, 80, 300, 800]),
            el(UIA_ButtonControlTypeId, "button", "Voz (categoría)", "", [73, 100, 290, 24]),
            el(UIA_ButtonControlTypeId, "button", "Sala (canal de voz), Ana", "sidebar-channel", [81, 130, 280, 32]),
            el(UIA_ImageControlTypeId, "img", "Icono de Voz", "icons/VoiceNormal.svg", [89, 136, 20, 20]),
            el(UIA_ButtonControlTypeId, "button", "Ana", "", [110, 165, 250, 32]),
            el(UIA_TextControlTypeId, "", "Ana", "", [150, 170, 40, 18]),
            el(UIA_ButtonControlTypeId, "button", "Texto (categoría)", "", [73, 210, 290, 24]),
            el(UIA_ButtonControlTypeId, "button", "Luis", "", [110, 240, 250, 32]),
            el(UIA_TextControlTypeId, "", "Luis", "", [150, 245, 40, 18]),
            el(UIA_SeparatorControlTypeId, "separator", "Cambiar tamaño de la barra lateral", "", [374, 30, 4, 1000]),
            el(UIA_GroupControlTypeId, "main", "general (canal)", "", [378, 80, 900, 950]),
            el(UIA_ListControlTypeId, "list", "Mensajes en general", "", [378, 80, 880, 900]),
            el(UIA_GroupControlTypeId, "complementary", "Lista de miembros", "", [1280, 80, 260, 950]),
            el(UIA_ListControlTypeId, "list", "Miembros", "", [1280, 80, 260, 950]),
        ];
        let p = parse(&elems);
        assert_eq!(p.rail_clip, Some([0, 30, 72, 900]));
        assert_eq!(p.server_name.as_ref().map(|s| s.0.as_str()), Some("Prueba"));
        assert_eq!(p.side_clip, Some([73, 80, 300, 800]));
        assert_eq!(p.dms_clip, None);
        assert_eq!(p.sidebar_edge, Some([374, 30, 4, 1000]));
        assert_eq!(p.chat_clip, Some([378, 80, 880, 900]));
        assert_eq!(p.members_clip, Some([1280, 80, 260, 950]));
        // Ana está en el canal de voz; Luis va después de otra categoría.
        assert_eq!(p.voice.iter().map(|v| v.0.as_str()).collect::<Vec<_>>(), vec!["Ana"]);
        // El icono del canal no es un avatar.
        assert!(p.images.is_empty());
    }

    #[test]
    fn finds_call_tiles_in_any_language() {
        use windows::Win32::UI::Accessibility::*;
        let el = |ct, role: &str, name: &str, rect| Elem { ct, name: name.into(), id: String::new(), rect, role: role.into() };
        // Medidas reales de una llamada con alguien compartiendo pantalla.
        let elems = vec![
            el(UIA_SeparatorControlTypeId, "separator", "Cambiar tamaño", [395, 32, 4, 1024]),
            el(UIA_ImageControlTypeId, "img", "ana", [1438, 37, 24, 24]),
            el(UIA_ButtonControlTypeId, "button", "Recuadro de llamada, transmisión, luis", [656, 863, 195, 112]),
            el(UIA_ImageControlTypeId, "img", "Ana ✨", [1525, 879, 80, 80]),
            el(UIA_ButtonControlTypeId, "button", "Recuadro de llamada, ana", [1468, 863, 195, 112]),
            el(UIA_ButtonControlTypeId, "button", "Ocultar miembros", [1129, 871, 60, 32]),
        ];
        let tiles = parse(&elems).call_tiles;
        assert_eq!(tiles, vec![([1468, 863, 195, 112], "ana".to_string())]);
        assert_eq!(super::tile_user(&tiles, [1525, 879, 80, 80]), Some("ana"));
        // El icono de aviso de arriba del recuadro no es el avatar de nadie.
        assert_eq!(super::tile_user(&tiles, [1586, 869, 24, 24]), None);
    }

    #[test]
    fn a_dm_sidebar_is_not_a_server() {
        use windows::Win32::UI::Accessibility::*;
        let el = |ct, role: &str, name: &str, id: &str, rect| Elem { ct, name: name.into(), id: id.into(), rect, role: role.into() };
        let elems = vec![
            el(UIA_GroupControlTypeId, "navigation", "", "", [0, 30, 72, 900]),
            el(UIA_TreeItemControlTypeId, "treeitem", "", "rail-home", [0, 30, 72, 40]),
            el(UIA_GroupControlTypeId, "navigation", "Canales privados", "", [73, 30, 300, 1000]),
            el(UIA_ButtonControlTypeId, "button", "Busca o inicia una conversación", "find-conversation", [81, 38, 290, 32]),
            el(UIA_ListControlTypeId, "list", "Mensajes directos", "", [73, 80, 300, 800]),
        ];
        let p = parse(&elems);
        assert_eq!(p.server_name, None);
        assert_eq!(p.side_clip, None);
        assert_eq!(p.dms_clip, Some([73, 80, 300, 800]));
    }

    /// Qué partes encuentra en el Discord abierto (solo sí/no y números). No pinta nada.
    #[test]
    #[ignore]
    fn live_layout_report() {
        let hwnd = crate::win::find_discord_hwnd().expect("Discord abierto");
        let uia = super::Uia::new().unwrap();
        let (elems, _) = uia.scan(hwnd.0 as isize).unwrap();
        let p = parse(&elems);
        println!(
            "rail={} servidor={} canales={} dms={} borde={} chat={} miembros={} voz={} miembros_vistos={} canales_ids={}",
            p.rail_clip.is_some(), p.server_name.is_some(), p.side_clip.is_some(), p.dms_clip.is_some(), p.sidebar_edge.is_some(),
            p.chat_clip.is_some(), p.members_clip.is_some(), p.voice.len(), p.members.len(), p.channels.len()
        );
    }
}
