//! Lector de la caché local del cliente nativo de Discord (Discord 2.0 «phoenix»).
//!
//! El cliente guarda en `%LOCALAPPDATA%\Discord-PhoenixData\store\<cuenta>\cache.sqlite`
//! (versiones anteriores: `Discord\phoenix\store`; otras, en `%ProgramData%\<usuario>`) un
//! almacén clave-valor (JSON) con mensajes recientes, amistades, servidores, miembros y
//! roles. Lo abrimos en SOLO LECTURA y con consultas cortas: no tocamos la red de Discord,
//! no enviamos nada y no modificamos nada. Con eso replicamos plugins tipo:
//! - MessageLogger: mensajes borrados y editados.
//! - RelationshipNotifier: quién te quita de amigos, servidores y grupos de los que sales.
//! - RoleColorEverywhere: color de rol de cualquier usuario (lo usa el overlay de voz).
//! - ShowHiddenChannels: canales cuyo nombre recibe tu cliente pero no puedes ver.
//! - FriendsSince: desde cuándo eres amigo de cada persona.

use crate::config::data_dir;
use crate::state::{SharedRef, ToastKind};
use rusqlite::{types::ValueRef, Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

const VIEW_CHANNEL: u64 = 1 << 10;
const ADMINISTRATOR: u64 = 1 << 3;
const DM_PREFIX: &str = "00000000000000000000";

pub fn pad(id: u64) -> String {
    format!("{id:020}")
}

fn split_key(k: &str) -> Option<(u64, u64)> {
    let (a, b) = k.split_once(':')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

fn id_of(v: &Value) -> Option<u64> {
    match v {
        Value::String(s) => s.parse().ok(),
        Value::Number(n) => n.as_u64(),
        _ => None,
    }
}

fn perms_of(v: &Value) -> u64 {
    match v {
        Value::String(s) => s.parse::<u128>().map(|p| p as u64).unwrap_or(0),
        Value::Number(n) => n.as_u64().unwrap_or(0),
        _ => 0,
    }
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

// ---------------------------------------------------------------- tipos públicos

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, Debug)]
pub enum LogKind {
    Deleted,
    Edited,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct LogEntry {
    pub kind: LogKind,
    pub at: i64,
    pub account: u64,
    pub guild_id: Option<u64>,
    pub channel_id: u64,
    pub message_id: u64,
    pub channel: String,
    pub dm: bool,
    pub author_id: u64,
    pub author: String,
    pub bot: bool,
    pub content: String,
    #[serde(default)]
    pub new_content: Option<String>,
    #[serde(default)]
    pub attachments: Vec<String>,
    /// Vistas previas de los enlaces (y GIF, vídeos...) del mensaje.
    #[serde(default)]
    pub embeds: Vec<crate::embed::Embed>,
    pub sent_at: String,
    /// Mensajes vecinos en el momento del borrado: sirven para dibujar la marca en su hueco.
    #[serde(default)]
    pub prev_id: Option<u64>,
    #[serde(default)]
    pub next_id: Option<u64>,
    /// La caché sola no bastaba: se confirmó al verlo desaparecer de la pantalla.
    #[serde(default)]
    pub seen_on_screen: bool,
}

/// Identifica una entrada del registro: tipo, mensaje y cuándo se detectó (un mismo mensaje
/// puede tener varias ediciones).
pub type LogKey = (LogKind, u64, i64);

impl LogEntry {
    pub fn key(&self) -> LogKey {
        (self.kind, self.message_id, self.at)
    }

    pub fn channel_link(&self) -> String {
        let g = self.guild_id.map_or("@me".to_string(), |g| g.to_string());
        format!("discord://-/channels/{g}/{}", self.channel_id)
    }
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq)]
pub enum EventKind {
    FriendRemoved,
    FriendAdded,
    RequestIncoming,
    RequestGone,
    Blocked,
    GuildRemoved,
    GroupRemoved,
    NameChanged,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct EventEntry {
    pub kind: EventKind,
    pub at: i64,
    pub account: u64,
    pub id: u64,
    pub name: String,
    /// Detectado al arrancar: ocurrió mientras la app estaba cerrada.
    pub offline: bool,
    /// Dato extra (en un cambio de nombre, el nombre anterior).
    #[serde(default)]
    pub detail: String,
}

impl EventEntry {
    pub fn describe(&self) -> String {
        let n = &self.name;
        match self.kind {
            EventKind::FriendRemoved => tr!("{} ya no está en tu lista de amigos", n),
            EventKind::FriendAdded => tr!("Ahora eres amigo de {}", n),
            EventKind::RequestIncoming => tr!("{} te ha enviado una solicitud de amistad", n),
            EventKind::RequestGone => tr!("La solicitud de amistad con {} ya no existe", n),
            EventKind::Blocked => tr!("{} está ahora bloqueado", n),
            EventKind::GuildRemoved => tr!("Ya no estás en el servidor {}", n),
            EventKind::GroupRemoved => tr!("Ya no estás en el grupo {}", n),
            EventKind::NameChanged => tr!("{} ahora se llama {}", self.detail, n),
        }
    }

    /// ¿Lo quiere avisar el usuario según sus ajustes de detección?
    pub fn wanted(&self, n: &crate::config::NotifierCfg) -> bool {
        match self.kind {
            EventKind::FriendRemoved | EventKind::FriendAdded => n.friends,
            EventKind::RequestIncoming | EventKind::RequestGone => n.requests,
            EventKind::Blocked => n.blocks,
            EventKind::GuildRemoved => n.servers,
            EventKind::GroupRemoved => n.groups,
            EventKind::NameChanged => n.names,
        }
    }
}

#[derive(Clone, Debug)]
pub struct FriendRow {
    pub account: u64,
    pub name: String,
    pub username: String,
    pub kind: u8,
    pub since: Option<chrono::DateTime<chrono::Local>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HiddenChannel {
    pub id: u64,
    /// Nombre real, o una etiqueta por tipo («Canal de voz oculto») si Discord no lo manda.
    pub name: String,
    /// Discord ya no envía el nombre de los canales que no puedes ver: llega «__hidden__».
    pub redacted: bool,
    pub kind: u8,
    pub category: String,
    pub topic: String,
    /// El nombre viene del registro de canales (Discord ya no lo manda).
    pub remembered: bool,
    /// Llegaste a poder verlo (según el registro).
    pub had_access: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub struct EmojiInfo {
    pub id: u64,
    pub name: String,
    pub animated: bool,
}

impl EmojiInfo {
    /// Imagen original en el CDN público (GIF si es animado).
    pub fn url(&self) -> String {
        format!("https://cdn.discordapp.com/emojis/{}.{}?quality=lossless", self.id, if self.animated { "gif" } else { "png" })
    }

    pub fn thumb(&self) -> String {
        format!("https://cdn.discordapp.com/emojis/{}.png?size=48", self.id)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct StickerInfo {
    pub id: u64,
    pub name: String,
    /// 1 PNG, 2 APNG, 3 Lottie (vectorial, JSON), 4 GIF.
    pub format: u8,
}

impl StickerInfo {
    /// (URL, extensión) en el CDN público.
    pub fn file(&self) -> (String, &'static str) {
        match self.format {
            3 => (format!("https://discord.com/stickers/{}.json", self.id), "json"),
            4 => (format!("https://media.discordapp.net/stickers/{}.gif", self.id), "gif"),
            _ => (format!("https://media.discordapp.net/stickers/{}.png", self.id), "png"),
        }
    }
}

/// Un servidor o una conversación directa para la lista de sitios del registro.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaceInfo {
    pub place: crate::config::PlaceRef,
    /// Icono del servidor, del grupo o avatar de la otra persona (PNG del CDN).
    pub icon: Option<String>,
    /// Carpeta de la barra lateral en la que está (si es de varios servidores).
    pub folder: Option<String>,
}


/// Cómo se ve el avatar de alguien: imagen y marco de perfil (decoración).
#[derive(Clone, Debug, PartialEq)]
pub struct AvatarLook {
    pub avatar: String,
    pub animated: bool,
    pub deco: Option<Deco>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Deco {
    pub animated: bool,
    /// Versión fija (la que Discord enseña sin pasar el ratón).
    pub still: String,
    /// Versión animada (APNG); igual que `still` si el marco no se mueve.
    pub moving: String,
}

/// Si es el nombre con el que Discord sustituye el de los canales que no puedes ver. Ha
/// cambiado entre versiones («__hidden__», «___hidden___»): se acepta «hidden» rodeado de
/// guiones bajos.
pub fn is_redacted(name: &str) -> bool {
    let inner = name.trim().trim_matches('_');
    name.trim().starts_with('_') && name.trim().ends_with('_') && inner.eq_ignore_ascii_case("hidden")
}

/// Etiqueta para un canal cuyo nombre no llega, según su tipo.
pub fn hidden_label(kind: u8) -> &'static str {
    match kind {
        2 => tr!("Canal de voz oculto"),
        13 => tr!("Escenario oculto"),
        5 => tr!("Canal de anuncios oculto"),
        15 => tr!("Foro oculto"),
        16 => tr!("Canal multimedia oculto"),
        _ => tr!("Canal de texto oculto"),
    }
}

#[derive(Clone, Debug)]
pub struct HiddenGuild {
    pub id: u64,
    pub name: String,
    pub channels: Vec<HiddenChannel>,
}

pub struct AccountPath {
    pub id: u64,
    pub db: PathBuf,
}

/// Carpetas `store` del cliente nativo. Discord la ha movido entre versiones
/// (`Discord\phoenix\store` → `Discord-PhoenixData\store`) y a veces se instala en
/// `%ProgramData%\<usuario>` en vez de en %LOCALAPPDATA%, así que se buscan en los dos sitios
/// todas las carpetas que empiecen por «Discord».
pub fn store_dirs() -> Vec<PathBuf> {
    let var = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let mut roots: Vec<PathBuf> = var("LOCALAPPDATA").into_iter().collect();
    if let Some(shared) = var("ProgramData") {
        // Solo la carpeta de este usuario de Windows: las de otros no son suyas.
        let profile = var("USERPROFILE").and_then(|p| p.file_name().map(PathBuf::from));
        for user in [var("USERNAME"), profile].into_iter().flatten() {
            let root = shared.join(user);
            if !roots.contains(&root) {
                roots.push(root);
            }
        }
    }
    stores_in(&roots)
}

fn stores_in(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in roots.iter().filter_map(|r| std::fs::read_dir(r).ok()).flat_map(|rd| rd.flatten()) {
        let name = e.file_name().to_string_lossy().to_ascii_lowercase();
        if !name.starts_with("discord") {
            continue;
        }
        for sub in [e.path().join("store"), e.path().join("phoenix").join("store")] {
            if sub.is_dir() {
                out.push(sub);
            }
        }
    }
    out
}

/// Cuentas con caché, de la más usada recientemente a la menos.
pub fn find_accounts() -> Vec<AccountPath> {
    accounts_in(&store_dirs())
}

/// Al mudarse, Discord deja atrás la caché vieja: de cada cuenta solo vale la más reciente.
fn accounts_in(stores: &[PathBuf]) -> Vec<AccountPath> {
    let mut out: Vec<(std::time::SystemTime, AccountPath)> = Vec::new();
    for rd in stores.iter().filter_map(|s| std::fs::read_dir(s).ok()) {
        for e in rd.flatten() {
            let Some(id) = e.file_name().to_str().and_then(|s| s.parse::<u64>().ok()) else { continue };
            let db = e.path().join("cache.sqlite");
            if db.is_file() {
                out.push((last_written(&db), AccountPath { id, db }));
            }
        }
    }
    out.sort_by(|a, b| b.0.cmp(&a.0));
    let mut seen = HashSet::new();
    out.into_iter().map(|(_, a)| a).filter(|a| seen.insert(a.id)).collect()
}

/// Última escritura de Discord en una caché: la del archivo o la de su diario (-wal).
fn last_written(db: &Path) -> std::time::SystemTime {
    let wal = db.with_extension("sqlite-wal");
    [db, wal.as_path()].iter().filter_map(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok()).max().unwrap_or(std::time::UNIX_EPOCH)
}

// ---------------------------------------------------------------- acceso a la BD

#[derive(Clone)]
pub struct GuildInfo {
    pub name: String,
    pub owner: u64,
    /// rol → (posición, color, permisos)
    pub roles: HashMap<u64, (i64, u32, u64)>,
    pub role_names: HashMap<u64, String>,
}

pub struct CacheDb {
    conn: Connection,
    guilds: HashMap<u64, (Instant, GuildInfo)>,
    names: HashMap<u64, (String, String)>,
}

fn json_of(v: ValueRef) -> Option<Value> {
    match v {
        ValueRef::Blob(b) | ValueRef::Text(b) => serde_json::from_slice(b).ok(),
        _ => None,
    }
}

impl CacheDb {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        conn.busy_timeout(Duration::from_millis(250))?;
        Ok(Self { conn, guilds: HashMap::new(), names: HashMap::new() })
    }

    /// Cambia cada vez que Discord confirma una escritura: así solo leemos cuando hay algo nuevo.
    pub fn data_version(&self) -> Option<i64> {
        self.conn.query_row("PRAGMA data_version", [], |r| r.get(0)).ok()
    }

    pub fn get(&self, table: &str, key: &str) -> Option<Value> {
        let mut st = self.conn.prepare_cached(&format!("SELECT v FROM {table} WHERE k = ?1")).ok()?;
        st.query_row([key], |r| Ok(json_of(r.get_ref(0)?))).ok().flatten()
    }

    /// Filas cuya clave empieza por `prefix:` (usa el índice de la clave primaria).
    /// Valor en bruto (los ajustes de Discord van en protobuf, no en JSON).
    pub fn get_blob(&self, table: &str, key: &str) -> Option<Vec<u8>> {
        self.conn.query_row(&format!("SELECT v FROM {table} WHERE k = ?1"), [key], |r| r.get::<_, Vec<u8>>(0)).ok()
    }

    /// Carpetas de servidores en el orden de tu barra lateral: (nombre si lo tiene, servidores).
    /// Salen de los ajustes de Discord (`settings.preloaded`, campo 14 `guild_folders`).
    pub fn guild_folders(&self) -> Vec<(Option<String>, Vec<u64>)> {
        let Some(b) = self.get_blob("user_settings_proto", "settings.preloaded") else { return vec![] };
        let Some(gf) = pb_fields(&b).into_iter().find_map(|(f, v)| (f == 14).then_some(v).and_then(Pb::bytes)) else { return vec![] };
        pb_fields(gf)
            .into_iter()
            .filter_map(|(f, v)| (f == 1).then_some(v).and_then(Pb::bytes))
            .map(|folder| {
                let mut ids = Vec::new();
                let mut name = None;
                for (f, v) in pb_fields(folder) {
                    match (f, v) {
                        // guild_ids: fixed64 empaquetados (o uno suelto).
                        (1, Pb::Bytes(p)) => ids.extend(p.chunks_exact(8).map(|c| u64::from_le_bytes(c.try_into().unwrap()))),
                        (1, Pb::Fixed64(x)) => ids.push(x),
                        // name: StringValue { value = 1 }
                        (3, Pb::Bytes(s)) => name = pb_fields(s).into_iter().find_map(|(f, v)| (f == 1).then_some(v).and_then(Pb::bytes)).map(|s| String::from_utf8_lossy(s).into_owned()),
                        _ => {}
                    }
                }
                (name.filter(|n| !n.is_empty()), ids)
            })
            .collect()
    }

    pub fn with_prefix(&self, table: &str, prefix: &str) -> Vec<(String, Value)> {
        let Ok(mut st) = self.conn.prepare_cached(&format!("SELECT k, v FROM {table} WHERE k >= ?1 AND k < ?2")) else {
            return vec![];
        };
        let lo = format!("{prefix}:");
        let hi = format!("{prefix};");
        st.query_map([lo, hi], |r| Ok((r.get::<_, String>(0)?, json_of(r.get_ref(1)?))))
            .map(|rows| rows.flatten().filter_map(|(k, v)| v.map(|v| (k, v))).collect())
            .unwrap_or_default()
    }

    pub fn all(&self, table: &str) -> Vec<(String, Value)> {
        let Ok(mut st) = self.conn.prepare(&format!("SELECT k, v FROM {table}")) else { return vec![] };
        st.query_map([], |r| Ok((r.get::<_, String>(0)?, json_of(r.get_ref(1)?))))
            .map(|rows| rows.flatten().filter_map(|(k, v)| v.map(|v| (k, v))).collect())
            .unwrap_or_default()
    }

    pub fn keys(&self, table: &str) -> Vec<String> {
        let Ok(mut st) = self.conn.prepare(&format!("SELECT k FROM {table}")) else { return vec![] };
        st.query_map([], |r| r.get::<_, String>(0)).map(|r| r.flatten().collect()).unwrap_or_default()
    }

    fn message_rows(&self) -> Option<Vec<(String, i64, i64)>> {
        let mut st = self.conn.prepare_cached("SELECT k, rowid, length(v) FROM messages").ok()?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).ok()?;
        Some(rows.flatten().collect())
    }

    pub fn me(&self) -> Option<(u64, String)> {
        let v = self.get("meta", "me")?;
        Some((id_of(&v["id"])?, display_name(&v)))
    }

    /// (nombre visible, @usuario)
    pub fn user(&mut self, id: u64) -> (String, String) {
        if let Some(n) = self.names.get(&id) {
            return n.clone();
        }
        let n = self
            .get("users", &pad(id))
            .map(|u| (display_name(&u), u["username"].as_str().unwrap_or("").to_string()))
            .unwrap_or_else(|| (tr!("Usuario {}", id), String::new()));
        self.names.insert(id, n.clone());
        n
    }

    pub fn guild(&mut self, id: u64) -> Option<GuildInfo> {
        if let Some((at, g)) = self.guilds.get(&id) {
            if at.elapsed() < Duration::from_secs(120) {
                return Some(g.clone());
            }
        }
        let v = self.get("guilds", &pad(id))?;
        let info = parse_guild(&v);
        self.guilds.insert(id, (Instant::now(), info.clone()));
        Some(info)
    }

    /// Color del rol más alto con color (como en la lista de miembros).
    pub fn role_color(&mut self, guild: u64, user: u64) -> Option<u32> {
        let g = self.guild(guild)?;
        let m = self.get("members", &format!("{}:{}", pad(guild), pad(user)))?;
        m["roles"]
            .as_array()?
            .iter()
            .filter_map(id_of)
            .filter_map(|r| g.roles.get(&r))
            .filter(|(_, color, _)| *color != 0)
            .max_by_key(|(pos, _, _)| *pos)
            .map(|(_, c, _)| *c)
    }

    pub fn channel_label(&mut self, guild: Option<u64>, channel: u64) -> (String, bool) {
        let key = format!("{}:{}", guild.map_or(DM_PREFIX.to_string(), pad), pad(channel));
        let Some(ch) = self.get("channels", &key) else {
            return (tr!("canal {}", channel), guild.is_none());
        };
        let name = ch["name"].as_str().unwrap_or("").to_string();
        let name = if is_redacted(&name) { hidden_label(ch["type"].as_u64().unwrap_or(0) as u8).to_string() } else { name };
        match guild {
            Some(g) => {
                let gname = self.guild(g).map(|g| g.name).unwrap_or_default();
                (format!("#{name} · {gname}"), false)
            }
            None => {
                let recips: Vec<String> = ch["recipient_ids"]
                    .as_array()
                    .map(|a| a.iter().filter_map(id_of).map(|id| self.user(id).0).collect())
                    .unwrap_or_default();
                if !name.is_empty() {
                    (tr!("Grupo {}", name), true)
                } else if recips.len() > 1 {
                    (tr!("Grupo con {}", recips.join(", ")), true)
                } else {
                    (tr!("DM con {}", recips.first().cloned().unwrap_or_default()), true)
                }
            }
        }
    }
}

fn display_name(u: &Value) -> String {
    u["global_name"].as_str().filter(|s| !s.is_empty()).or_else(|| u["username"].as_str()).unwrap_or("?").to_string()
}

/// Un valor de protobuf de primer nivel (lo justo para leer las carpetas de servidores).
#[derive(Debug, PartialEq)]
enum Pb<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
    Fixed64(u64),
    Fixed32(u32),
}

impl<'a> Pb<'a> {
    fn bytes(self) -> Option<&'a [u8]> {
        match self {
            Pb::Bytes(b) => Some(b),
            _ => None,
        }
    }
}

fn pb_varint(b: &[u8], i: &mut usize) -> Option<u64> {
    let mut v = 0u64;
    for shift in (0..64).step_by(7) {
        let x = *b.get(*i)?;
        *i += 1;
        v |= ((x & 0x7f) as u64) << shift;
        if x < 0x80 {
            return Some(v);
        }
    }
    None
}

/// Campos (número, valor) de un mensaje protobuf. Se para al primer dato mal formado.
fn pb_fields(b: &[u8]) -> Vec<(u32, Pb<'_>)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let Some(key) = pb_varint(b, &mut i) else { break };
        let (f, t) = ((key >> 3) as u32, key & 7);
        let v = match t {
            0 => match pb_varint(b, &mut i) {
                Some(x) => Pb::Varint(x),
                None => break,
            },
            1 => match b.get(i..i + 8) {
                Some(s) => {
                    i += 8;
                    Pb::Fixed64(u64::from_le_bytes(s.try_into().unwrap()))
                }
                None => break,
            },
            2 => {
                let Some(n) = pb_varint(b, &mut i) else { break };
                let Some(s) = b.get(i..i + n as usize) else { break };
                i += n as usize;
                Pb::Bytes(s)
            }
            5 => match b.get(i..i + 4) {
                Some(s) => {
                    i += 4;
                    Pb::Fixed32(u32::from_le_bytes(s.try_into().unwrap()))
                }
                None => break,
            },
            _ => break,
        };
        out.push((f, v));
    }
    out
}

fn parse_guild(v: &Value) -> GuildInfo {
    let p = &v["properties"];
    let roles = v["roles"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|r| {
                    let color = r["colors"]["primary_color"].as_u64().or_else(|| r["color"].as_u64()).unwrap_or(0) as u32;
                    Some((id_of(&r["id"])?, (r["position"].as_i64().unwrap_or(0), color, perms_of(&r["permissions"]))))
                })
                .collect()
        })
        .unwrap_or_default();
    let role_names = v["roles"]
        .as_array()
        .map(|a| a.iter().filter_map(|r| Some((id_of(&r["id"])?, r["name"].as_str()?.to_string()))).collect())
        .unwrap_or_default();
    GuildInfo {
        name: p["name"].as_str().unwrap_or("?").to_string(),
        owner: id_of(&p["owner_id"]).unwrap_or(0),
        roles,
        role_names,
    }
}

// ---------------------------------------------------------------- tarjeta de usuario

#[derive(Clone, Debug, Default)]
pub struct UserCard {
    pub id: u64,
    pub name: String,
    pub username: String,
    pub nick: Option<String>,
    pub bot: bool,
    pub created: Option<chrono::DateTime<chrono::Local>>,
    pub joined: Option<chrono::DateTime<chrono::Local>>,
    /// Tipo de relación (1 amigo, 2 bloqueado, 3/4 solicitud) y desde cuándo.
    pub relation: Option<(u8, Option<chrono::DateTime<chrono::Local>>)>,
    /// (nombre, color) de los roles con color, del más alto al más bajo.
    pub roles: Vec<(String, u32)>,
    pub mutual_guilds: Vec<String>,
}

/// La fecha de creación va dentro del propio ID (snowflake).
pub fn snowflake_time(id: u64) -> Option<chrono::DateTime<chrono::Local>> {
    let ms = (id >> 22) as i64 + 1_420_070_400_000;
    chrono::DateTime::from_timestamp_millis(ms).map(|d| d.with_timezone(&chrono::Local))
}

fn parse_time(v: &Value) -> Option<chrono::DateTime<chrono::Local>> {
    v.as_str().and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok()).map(|d| d.with_timezone(&chrono::Local))
}

impl CacheDb {
    /// id de usuario a partir de su @usuario (lo que la lista de miembros expone).
    pub fn user_by_username(&self, username: &str) -> Option<u64> {
        let mut st = self.conn.prepare_cached("SELECT k FROM users WHERE json_extract(v, '$.username') = ?1 LIMIT 1").ok()?;
        st.query_row([username], |r| r.get::<_, String>(0)).ok()?.parse().ok()
    }

    pub fn user_card(&mut self, guild: Option<u64>, user: u64) -> UserCard {
        let u = self.get("users", &pad(user)).unwrap_or(Value::Null);
        let mut card = UserCard {
            id: user,
            name: if u.is_null() { tr!("Usuario {}", user) } else { display_name(&u) },
            username: u["username"].as_str().unwrap_or("").to_string(),
            bot: u["bot"].as_bool().unwrap_or(false),
            created: snowflake_time(user),
            ..Default::default()
        };
        if let Some(r) = self.get("relationships", &pad(user)) {
            card.relation = Some((r["type"].as_u64().unwrap_or(0) as u8, parse_time(&r["since"])));
        }
        if let Some(g) = guild {
            if let (Some(info), Some(m)) = (self.guild(g), self.get("members", &format!("{}:{}", pad(g), pad(user)))) {
                card.nick = m["nick"].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
                card.joined = parse_time(&m["joined_at"]);
                let mut roles: Vec<(i64, String, u32)> = m["roles"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(id_of)
                            .filter_map(|r| {
                                let (pos, color, _) = info.roles.get(&r)?;
                                Some((*pos, info.role_names.get(&r)?.clone(), *color))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                roles.sort_by_key(|r| std::cmp::Reverse(r.0));
                card.roles = roles.into_iter().map(|(_, n, c)| (n, c)).collect();
            }
        }
        let suffix = format!("%:{}", pad(user));
        let gids: Vec<u64> = self
            .conn
            .prepare_cached("SELECT k FROM members WHERE k LIKE ?1")
            .ok()
            .map(|mut st| {
                st.query_map([suffix], |r| r.get::<_, String>(0))
                    .map(|rows| rows.flatten().filter_map(|k| split_key(&k).map(|(g, _)| g)).collect())
                    .unwrap_or_default()
            })
            .unwrap_or_default();
        card.mutual_guilds = gids.into_iter().filter_map(|g| self.guild(g).map(|i| i.name)).collect();
        card.mutual_guilds.sort_by_key(|n| n.to_lowercase());
        card
    }

    /// Avatar (GIF si es animado, PNG si no) y marco de perfil de un usuario. Lo del servidor
    /// (avatar y marco propios del servidor) tiene prioridad sobre lo global.
    pub fn avatar_look(&self, guild: Option<u64>, user: u64) -> AvatarLook {
        let member = guild.and_then(|g| self.get("members", &format!("{}:{}", pad(g), pad(user))));
        let global = self.get("users", &pad(user)).or_else(|| self.get("meta", "me").filter(|m| id_of(&m["id"]) == Some(user)));
        let hash = |v: &Option<Value>| v.as_ref().and_then(|v| v["avatar"].as_str().map(str::to_owned));
        let (avatar, animated) = match (hash(&member), hash(&global)) {
            (Some(h), _) => {
                let g = guild.unwrap_or(0);
                let ext = if h.starts_with("a_") { "gif" } else { "png" };
                (format!("https://cdn.discordapp.com/guilds/{g}/users/{user}/avatars/{h}.{ext}?size=128"), h.starts_with("a_"))
            }
            (None, Some(h)) => {
                let ext = if h.starts_with("a_") { "gif" } else { "png" };
                (format!("https://cdn.discordapp.com/avatars/{user}/{h}.{ext}?size=128"), h.starts_with("a_"))
            }
            // Sin avatar: uno de los seis por defecto, según el id.
            (None, None) => (format!("https://cdn.discordapp.com/embed/avatars/{}.png", (user >> 22) % 6), false),
        };
        let asset = |v: &Option<Value>| v.as_ref().and_then(|v| v["avatar_decoration_data"]["asset"].as_str().map(str::to_owned));
        let deco = asset(&member).or_else(|| asset(&global)).map(|a| Deco {
            animated: a.starts_with("a_"),
            still: format!("https://cdn.discordapp.com/avatar-decoration-presets/{a}.png?size=96&passthrough=false"),
            moving: format!("https://cdn.discordapp.com/avatar-decoration-presets/{a}.png?size=96&passthrough=true"),
        });
        AvatarLook { avatar, animated, deco }
    }

    /// Servidores y conversaciones directas (DMs y grupos) de la cuenta, para elegir en qué
    /// sitios se registran los mensajes. Los servidores van en el orden de tu barra lateral
    /// (con su carpeta) y los que no salgan en ella, detrás por nombre; los DMs, del más
    /// reciente al más antiguo.
    pub fn places(&mut self) -> Vec<PlaceInfo> {
        use crate::config::PlaceRef;
        let guilds: HashMap<u64, Value> = self.all("guilds").into_iter().filter_map(|(k, v)| Some((k.parse().ok()?, v))).collect();
        let guild_info = |id: u64, folder: Option<String>| -> Option<PlaceInfo> {
            let p = &guilds.get(&id)?["properties"];
            let icon = p["icon"].as_str().map(|h| format!("https://cdn.discordapp.com/icons/{id}/{h}.png?size=64"));
            Some(PlaceInfo { place: PlaceRef { id, guild: true, name: p["name"].as_str()?.to_string() }, icon, folder })
        };
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (name, ids) in self.guild_folders() {
            // Una carpeta de un solo servidor es un servidor suelto; las de varios sin nombre
            // se ven en Discord como una carpeta sin título.
            let folder = if ids.len() > 1 { Some(name.unwrap_or_else(|| tr!("Carpeta sin nombre").into())) } else { None };
            for id in ids {
                if seen.insert(id) {
                    out.extend(guild_info(id, folder.clone()));
                }
            }
        }
        let mut rest: Vec<PlaceInfo> = guilds.keys().filter(|id| !seen.contains(*id)).filter_map(|id| guild_info(*id, None)).collect();
        rest.sort_by_key(|p| p.place.name.to_lowercase());
        out.extend(rest);

        let mut dms: Vec<(u64, u64, Value)> = self
            .with_prefix("channels", DM_PREFIX)
            .into_iter()
            .filter_map(|(k, v)| {
                let id: u64 = k.rsplit(':').next()?.parse().ok()?;
                Some((id_of(&v["last_message_id"]).unwrap_or(id), id, v))
            })
            .collect();
        dms.sort_by(|a, b| b.0.cmp(&a.0));
        for (_, id, ch) in dms {
            let (name, _) = self.channel_label(None, id);
            let recips: Vec<u64> = ch["recipient_ids"].as_array().map(|a| a.iter().filter_map(id_of).collect()).unwrap_or_default();
            let icon = match (ch["icon"].as_str(), recips.as_slice()) {
                (Some(h), _) => Some(format!("https://cdn.discordapp.com/channel-icons/{id}/{h}.png?size=64")),
                (None, [u]) => Some(self.avatar_look(None, *u).avatar.replace(".gif?", ".png?").replace("size=128", "size=64")),
                _ => None,
            };
            out.push(PlaceInfo { place: PlaceRef { id, guild: false, name }, icon, folder: None });
        }
        out
    }

    /// Emojis y stickers de un servidor, tal como los guarda Discord en la caché.
    pub fn expressions(&self, guild: u64) -> (Vec<EmojiInfo>, Vec<StickerInfo>) {
        let list = |table: &str| self.get(table, &pad(guild)).and_then(|v| v.as_array().cloned()).unwrap_or_default();
        let emojis = list("guild_emojis")
            .iter()
            .filter_map(|e| Some(EmojiInfo { id: id_of(&e["id"])?, name: e["name"].as_str()?.to_string(), animated: e["animated"].as_bool().unwrap_or(false) }))
            .collect();
        let stickers = list("guild_stickers")
            .iter()
            .filter_map(|s| Some(StickerInfo { id: id_of(&s["id"])?, name: s["name"].as_str()?.to_string(), format: s["format_type"].as_u64().unwrap_or(1) as u8 }))
            .collect();
        (emojis, stickers)
    }

    /// Servidores con icono animado: nombre → (id, URL del GIF).
    pub fn animated_icons(&self) -> HashMap<String, (u64, String)> {
        let mut out = HashMap::new();
        for (k, v) in self.all("guilds") {
            let Ok(id) = k.parse::<u64>() else { continue };
            let p = &v["properties"];
            if let (Some(name), Some(h)) = (p["name"].as_str(), p["icon"].as_str().filter(|h| h.starts_with("a_"))) {
                out.insert(name.to_string(), (id, format!("https://cdn.discordapp.com/icons/{id}/{h}.gif?size=128")));
            }
        }
        out
    }

    /// Servidores por nombre (para la barra de servidores, que solo da el nombre).
    pub fn guild_ids(&self) -> HashMap<String, u64> {
        self.all("guilds")
            .into_iter()
            .filter_map(|(k, v)| Some((v["properties"]["name"].as_str()?.to_string(), k.parse().ok()?)))
            .collect()
    }

    /// Canales de voz y escenarios de un servidor, en el orden de Discord, con si los ves
    /// (false) o están ocultos para ti (true).
    pub fn voice_channels(&self, gid: u64, me: u64) -> Vec<(u64, bool)> {
        let Some(gv) = self.get("guilds", &pad(gid)) else { return vec![] };
        let g = parse_guild(&gv);
        let base = my_base(self, gid, &g, me);
        let mut out: Vec<(i64, u64, bool)> = self
            .with_prefix("channels", &pad(gid))
            .iter()
            .filter(|(_, c)| matches!(c["type"].as_u64(), Some(2 | 13)))
            .filter_map(|(_, c)| {
                let hidden = base.as_ref().is_some_and(|(b, r)| !can_view(*b, r, gid, me, c));
                Some((c["position"].as_i64().unwrap_or(0), id_of(&c["id"])?, hidden))
            })
            .collect();
        out.sort();
        out.into_iter().map(|(_, id, h)| (id, h)).collect()
    }

    /// Mensaje en bruto de la caché.
    pub fn message(&self, channel: u64, id: u64) -> Option<Value> {
        self.get("messages", &format!("{}:{}", pad(channel), pad(id)))
    }
}

// ---------------------------------------------------------------- canales ocultos

/// Tus permisos base en un servidor (los de @everyone y tus roles) y tus roles. None si eres
/// el dueño o administrador: lo ves todo.
fn my_base(db: &CacheDb, gid: u64, g: &GuildInfo, me: u64) -> Option<(u64, Vec<u64>)> {
    if g.owner == me {
        return None;
    }
    let my_roles: Vec<u64> = db
        .get("members", &format!("{}:{}", pad(gid), pad(me)))
        .and_then(|m| m["roles"].as_array().map(|a| a.iter().filter_map(id_of).collect()))
        .unwrap_or_default();
    let mut base = g.roles.get(&gid).map_or(0, |r| r.2);
    for r in &my_roles {
        base |= g.roles.get(r).map_or(0, |r| r.2);
    }
    (base & ADMINISTRATOR == 0).then_some((base, my_roles))
}

/// Si puedes ver el canal `c`, aplicando sus permisos sobre los de base (como Discord:
/// @everyone, luego tus roles juntos, luego tú).
fn can_view(base: u64, my_roles: &[u64], gid: u64, me: u64, c: &Value) -> bool {
    let mut p = base;
    let ows = c["permission_overwrites"].as_array().cloned().unwrap_or_default();
    let ow = |id: u64| ows.iter().find(|o| id_of(&o["id"]) == Some(id)).map(|o| (perms_of(&o["allow"]), perms_of(&o["deny"])));
    if let Some((a, d)) = ow(gid) {
        p = (p & !d) | a;
    }
    let (mut allow, mut deny) = (0u64, 0u64);
    for r in my_roles {
        if let Some((a, d)) = ow(*r) {
            allow |= a;
            deny |= d;
        }
    }
    p = (p & !deny) | allow;
    if let Some((a, d)) = ow(me) {
        p = (p & !d) | a;
    }
    p & VIEW_CHANNEL != 0
}

pub fn hidden_channels(db: &mut CacheDb, me: u64) -> Vec<HiddenGuild> {
    let known = channel_memory().lock().unwrap().channels.clone();
    let mut out = Vec::new();
    for (gk, gv) in db.all("guilds") {
        let Ok(gid) = gk.parse::<u64>() else { continue };
        let g = parse_guild(&gv);
        let Some((base, my_roles)) = my_base(db, gid, &g, me) else { continue };
        let channels = db.with_prefix("channels", &pad(gid));
        // Categorías: nombre (o el recordado, o «Categoría oculta») y posición, para ordenar como Discord.
        let cats: HashMap<u64, (i64, String)> = channels
            .iter()
            .filter(|(_, c)| c["type"].as_u64() == Some(4))
            .filter_map(|(_, c)| {
                let id = id_of(&c["id"])?;
                let name = c["name"].as_str()?;
                let name = if !is_redacted(name) {
                    name.to_string()
                } else {
                    known.get(&id).map(|k| k.name.clone()).filter(|n| !is_redacted(n)).unwrap_or_else(|| tr!("Categoría oculta").into())
                };
                Some((id, (c["position"].as_i64().unwrap_or(0), name)))
            })
            .collect();
        let mut hidden = Vec::new();
        let mut order: HashMap<u64, (i64, i64)> = HashMap::new();
        for (key, c) in &channels {
            let kind = c["type"].as_u64().unwrap_or(0) as u8;
            if matches!(kind, 4 | 10 | 11 | 12) || can_view(base, &my_roles, gid, me, c) {
                continue;
            }
            let id = id_of(&c["id"]).unwrap_or(0);
            let mem = known.get(&id);
            let mut topic = db.get("channel_topics", key).and_then(|t| t.as_str().map(str::to_owned)).unwrap_or_default();
            if topic.is_empty() {
                topic = mem.map(|k| k.topic.clone()).unwrap_or_default();
            }
            let raw = c["name"].as_str().unwrap_or("");
            let (name, redacted, remembered) = match (raw.is_empty() || is_redacted(raw), mem.filter(|k| !is_redacted(&k.name))) {
                (false, _) => (raw.to_string(), false, false),
                (true, Some(k)) => (k.name.clone(), false, true),
                (true, None) => (hidden_label(kind).to_string(), true, false),
            };
            let cat = id_of(&c["parent_id"]).and_then(|p| cats.get(&p));
            // Sin categoría van arriba, como en Discord; los de voz detrás de los de texto.
            let voiceish = matches!(kind, 2 | 13) as i64;
            order.insert(id, (cat.map_or(-1, |c| c.0), voiceish * 10_000 + c["position"].as_i64().unwrap_or(0)));
            hidden.push(HiddenChannel {
                id,
                name,
                redacted,
                kind,
                category: cat.map(|c| c.1.clone()).unwrap_or_default(),
                topic,
                remembered,
                had_access: mem.is_some_and(|k| k.had_access),
            });
        }
        if !hidden.is_empty() {
            hidden.sort_by_key(|c| (order.get(&c.id).copied().unwrap_or_default(), c.id));
            out.push(HiddenGuild { id: gid, name: g.name, channels: hidden });
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

// ---------------------------------------------------------------- registro de canales

/// Lo que se sabe de un canal desde la primera vez que llegó con su nombre a tu cliente.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KnownChannel {
    pub guild: u64,
    pub guild_name: String,
    pub name: String,
    pub kind: u8,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub category: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub topic: String,
    /// Nombres anteriores, del más antiguo al más reciente.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub old_names: Vec<String>,
    /// Primera vez que se registró y último cambio (segundos Unix).
    pub first_seen: i64,
    pub changed: i64,
    /// Alguna vez tuviste permiso para verlo.
    pub had_access: bool,
    /// Ya no está en la caché de Discord aunque el servidor sí (borrado, o ya no te llega).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ChannelMemory {
    pub channels: HashMap<u64, KnownChannel>,
}

impl ChannelMemory {
    /// Quita lo que se registró con el nombre de relleno de Discord (versiones que no lo
    /// reconocían): el nombre vuelve al último real que se vio y, si nunca se vio ninguno, el
    /// canal sale del registro. Devuelve si cambió algo.
    fn sanitize(&mut self) -> bool {
        let before = self.channels.len();
        let mut changed = false;
        self.channels.retain(|_, k| {
            let n = k.old_names.len();
            k.old_names.retain(|o| !is_redacted(o));
            changed |= k.old_names.len() != n;
            if is_redacted(&k.category) {
                k.category.clear();
                changed = true;
            }
            if is_redacted(&k.name) {
                changed = true;
                match k.old_names.pop() {
                    Some(real) => k.name = real,
                    None => return false,
                }
            }
            true
        });
        changed || self.channels.len() != before
    }
}

/// Si la caché `db` es la que Discord ha escrito más recientemente de todas las cuentas (la
/// de la que usas).
fn freshest_cache(db: &Path) -> bool {
    let mine = last_written(db);
    find_accounts().iter().all(|a| a.db == db || last_written(&a.db) <= mine)
}

fn memory_path() -> PathBuf {
    data_dir().join("known_channels.json")
}

/// El registro, compartido por las cuentas (se carga del disco la primera vez).
pub fn channel_memory() -> &'static std::sync::Mutex<ChannelMemory> {
    static MEM: std::sync::OnceLock<std::sync::Mutex<ChannelMemory>> = std::sync::OnceLock::new();
    MEM.get_or_init(|| {
        let mut m: ChannelMemory = std::fs::read(memory_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        if m.sanitize() {
            if let Ok(b) = serde_json::to_vec(&m) {
                let _ = std::fs::write(memory_path(), b);
            }
        }
        std::sync::Mutex::new(m)
    })
}

/// Lo que de un canal se guarda en el registro, leído de la caché (None si no hay nombre).
struct Seen {
    id: u64,
    name: Option<String>,
    kind: u8,
    category: Option<String>,
    topic: String,
    visible: bool,
}

/// Mezcla en el registro lo visto ahora en un servidor. Devuelve si cambió algo.
///
/// Con varias cuentas, la caché de la que no usas se queda con nombres antiguos de los mismos
/// canales: solo la escrita más recientemente (`primary`) cambia lo ya registrado o lo da por
/// desaparecido; las demás solo añaden canales nuevos.
fn merge_seen(mem: &mut ChannelMemory, guild: u64, guild_name: &str, seen: &[Seen], at: i64, primary: bool) -> bool {
    let mut changed = false;
    for s in seen {
        match (mem.channels.get_mut(&s.id), &s.name) {
            (None, None) => {}
            (None, Some(name)) => {
                mem.channels.insert(
                    s.id,
                    KnownChannel {
                        guild,
                        guild_name: guild_name.to_string(),
                        name: name.clone(),
                        kind: s.kind,
                        category: s.category.clone().unwrap_or_default(),
                        topic: s.topic.clone(),
                        old_names: Vec::new(),
                        first_seen: at,
                        changed: at,
                        had_access: s.visible,
                        gone: false,
                    },
                );
                changed = true;
            }
            (Some(k), _) if !primary => {
                if s.visible && !k.had_access {
                    k.had_access = true;
                    k.changed = at;
                    changed = true;
                }
            }
            (Some(k), name) => {
                let before = k.clone();
                if let Some(n) = name.as_ref().filter(|n| **n != k.name) {
                    let old = std::mem::replace(&mut k.name, n.clone());
                    k.old_names.retain(|o| o != n);
                    k.old_names.push(old);
                }
                // Lo que Discord deja de mandar (oculto, sin tema) no borra lo recordado.
                if let Some(c) = s.category.as_ref().filter(|c| !c.is_empty()) {
                    k.category = c.clone();
                }
                if !s.topic.is_empty() {
                    k.topic = s.topic.clone();
                }
                if !guild_name.is_empty() && guild_name != "?" {
                    k.guild_name = guild_name.to_string();
                }
                k.had_access |= s.visible;
                k.gone = false;
                if *k != before {
                    k.changed = at;
                    changed = true;
                }
            }
        }
    }
    // Los que ya no están en el servidor (que sí sigue en la caché).
    if !primary {
        return changed;
    }
    for (id, k) in mem.channels.iter_mut() {
        if k.guild == guild && !k.gone && !seen.iter().any(|s| s.id == *id) {
            k.gone = true;
            k.changed = at;
            changed = true;
        }
    }
    changed
}

/// Recorre todos los canales de la caché de una cuenta y actualiza el registro en disco.
/// Devuelve cuántos canales hay registrados.
pub fn remember_channels(db: &mut CacheDb, me: u64, primary: bool) -> usize {
    let at = now();
    let mut found: Vec<(u64, String, Vec<Seen>)> = Vec::new();
    for (gk, gv) in db.all("guilds") {
        let Ok(gid) = gk.parse::<u64>() else { continue };
        let g = parse_guild(&gv);
        let perms = my_base(db, gid, &g, me);
        let channels = db.with_prefix("channels", &pad(gid));
        // Servidor sin canales en la caché (aún no cargado): no dice nada de lo que falta.
        if channels.is_empty() {
            continue;
        }
        let named = |c: &Value| c["name"].as_str().filter(|n| !is_redacted(n) && !n.is_empty()).map(str::to_owned);
        let cats: HashMap<u64, String> = channels.iter().filter(|(_, c)| c["type"].as_u64() == Some(4)).filter_map(|(_, c)| Some((id_of(&c["id"])?, named(c)?))).collect();
        let seen = channels
            .iter()
            .filter_map(|(key, c)| {
                let kind = c["type"].as_u64().unwrap_or(0) as u8;
                if matches!(kind, 10 | 11 | 12) {
                    return None;
                }
                Some(Seen {
                    id: id_of(&c["id"])?,
                    name: named(c),
                    kind,
                    category: id_of(&c["parent_id"]).and_then(|p| cats.get(&p).cloned()),
                    topic: db.get("channel_topics", key).and_then(|t| t.as_str().map(str::to_owned)).unwrap_or_default(),
                    visible: perms.as_ref().is_none_or(|(b, r)| can_view(*b, r, gid, me, c)),
                })
            })
            .collect();
        found.push((gid, g.name, seen));
    }
    let mut mem = channel_memory().lock().unwrap();
    let mut changed = false;
    for (gid, name, seen) in &found {
        changed |= merge_seen(&mut mem, *gid, name, seen, at, primary);
    }
    if changed {
        if let Ok(b) = serde_json::to_vec(&*mem) {
            let tmp = memory_path().with_extension("tmp");
            if std::fs::write(&tmp, b).is_ok() {
                let _ = std::fs::rename(&tmp, memory_path());
            }
        }
    }
    mem.channels.len()
}

// ---------------------------------------------------------------- vigilancia

#[derive(Clone)]
struct Snap {
    guild: Option<u64>,
    author_id: u64,
    author: String,
    bot: bool,
    content: String,
    attachments: Vec<String>,
    embeds: Vec<crate::embed::Embed>,
    sent_at: String,
    /// Personas mencionadas, a quién responde y si lleva @everyone o @here.
    mentions: Vec<(u64, String)>,
    reply_to: Option<u64>,
    everyone: bool,
}

fn snap_of(v: &Value) -> Snap {
    let a = &v["author"];
    let mut attachments: Vec<String> =
        v["attachments"].as_array().map(|x| x.iter().filter_map(|a| a["url"].as_str().map(str::to_owned)).collect()).unwrap_or_default();
    if let Some(st) = v["sticker_items"].as_array() {
        attachments.extend(st.iter().filter_map(|s| s["name"].as_str().map(|n| format!("[sticker] {n}"))));
    }
    let author = v["member"]["nick"].as_str().map(str::to_owned).unwrap_or_else(|| display_name(a));
    Snap {
        guild: id_of(&v["guild_id"]),
        author_id: id_of(&a["id"]).unwrap_or(0),
        author,
        bot: a["bot"].as_bool().unwrap_or(false) || v["webhook_id"].is_string(),
        content: v["content"].as_str().unwrap_or("").to_string(),
        attachments,
        embeds: crate::embed::of_message(v),
        sent_at: v["timestamp"].as_str().unwrap_or("").to_string(),
        mentions: v["mentions"].as_array().map(|a| a.iter().filter_map(|u| Some((id_of(&u["id"])?, display_name(u)))).collect()).unwrap_or_default(),
        reply_to: id_of(&v["referenced_message"]["author"]["id"]),
        everyone: v["mention_everyone"].as_bool().unwrap_or(false),
    }
}

#[derive(Serialize, Deserialize, Default)]
struct Persisted {
    friends: HashMap<u64, (u8, String)>,
    #[serde(default)]
    usernames: HashMap<u64, String>,
    guilds: HashMap<u64, String>,
    groups: HashMap<u64, String>,
}

struct Watcher {
    account: u64,
    me: u64,
    rows: HashMap<String, (i64, i64)>,
    msgs: HashMap<String, Snap>,
    first: bool,
    persisted: Persisted,
    have_social: bool,
    last_slow: Option<Instant>,
    /// Desapariciones que la caché sola no permite distinguir de una limpieza: se
    /// esperan unos segundos por si la pantalla confirma que eran borrados.
    pending: Vec<(Instant, LogEntry)>,
}

fn persisted_path(account: u64) -> PathBuf {
    let dir = data_dir().join("accounts");
    let _ = std::fs::create_dir_all(&dir);
    dir.join(format!("{account}.json"))
}

pub fn log_path() -> PathBuf {
    data_dir().join("message_log.jsonl")
}

pub fn events_path() -> PathBuf {
    data_dir().join("events.jsonl")
}

fn append_jsonl<T: Serialize>(path: &Path, item: &T) {
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        if let Ok(line) = serde_json::to_string(item) {
            let _ = writeln!(f, "{line}");
        }
    }
}

/// Borra entradas del registro de mensajes, en memoria y en el archivo. Devuelve cuántas
/// había en memoria.
/// El archivo del registro lo escriben el hilo de la caché (al añadir) y el panel (al borrar).
fn log_file_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn forget_logs(shared: &SharedRef, keys: &[LogKey]) -> usize {
    let removed = {
        let mut rt = shared.rt();
        let before = rt.msg_log.len();
        rt.msg_log.retain(|e| !keys.contains(&e.key()));
        before - rt.msg_log.len()
    };
    let path = log_path();
    let _file = log_file_lock();
    if let Ok(text) = std::fs::read_to_string(&path) {
        let kept = without_logs(&text, keys);
        // Primero a un archivo aparte y luego se cambia: si algo falla, el registro sigue entero.
        let tmp = path.with_extension("jsonl.tmp");
        if std::fs::write(&tmp, kept).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
    shared.repaint();
    removed
}

/// El archivo del registro sin esas entradas. Las líneas que no se entienden se quedan.
fn without_logs(text: &str, keys: &[LogKey]) -> String {
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .filter(|l| serde_json::from_str::<LogEntry>(l).map_or(true, |e| !keys.contains(&e.key())))
        .flat_map(|l| [l, "\n"])
        .collect()
}

/// Carga las últimas `n` entradas de un .jsonl (más recientes primero).
pub fn load_tail<T: for<'de> Deserialize<'de>>(path: &Path, n: usize) -> Vec<T> {
    let Ok(text) = std::fs::read_to_string(path) else { return vec![] };
    text.lines().rev().take(n).filter_map(|l| serde_json::from_str(l).ok()).collect()
}

impl Watcher {
    fn new(account: u64, me: u64) -> Self {
        let persisted = std::fs::read_to_string(persisted_path(account))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self {
            account,
            me,
            rows: HashMap::new(),
            msgs: HashMap::new(),
            first: true,
            persisted,
            have_social: false,
            last_slow: None,
            pending: Vec::new(),
        }
    }

    fn save_persisted(&self) {
        if let Ok(s) = serde_json::to_string(&self.persisted) {
            let _ = std::fs::write(persisted_path(self.account), s);
        }
    }

    fn emit_log(&self, shared: &SharedRef, e: LogEntry) {
        let cfg = shared.cfg().logger.clone();
        if !cfg.enabled || (cfg.ignore_bots && e.bot) || (cfg.ignore_self && e.author_id == self.me) || (cfg.only_dms && !e.dm) || !cfg.covers(e.guild_id, e.channel_id) {
            return;
        }
        {
            let _file = log_file_lock();
            append_jsonl(&log_path(), &e);
        }
        let notify = match e.kind {
            LogKind::Deleted => cfg.notify_deleted,
            LogKind::Edited => cfg.notify_edited,
        };
        if notify {
            let preview: String = e.content.chars().take(90).collect();
            let txt = match e.kind {
                LogKind::Deleted => tr!("{} borró en {}: {}", e.author, e.channel, if preview.is_empty() { tr!("[adjunto]").into() } else { preview }),
                LogKind::Edited => tr!("{} editó en {}: {}", e.author, e.channel, preview),
            };
            shared.toast(if e.kind == LogKind::Deleted { ToastKind::Deleted } else { ToastKind::Edited }, txt);
        }
        let mut rt = shared.rt();
        rt.msg_log.push_front(e);
        rt.msg_log.truncate(1000);
        drop(rt);
        shared.repaint();
    }

    fn emit_event(&self, shared: &SharedRef, e: EventEntry) {
        append_jsonl(&events_path(), &e);
        let n = shared.cfg().notifier.clone();
        let notify = n.enabled && e.wanted(&n);
        let txt = if e.offline { tr!("{} (mientras estabas fuera)", e.describe()) } else { e.describe() };
        if notify {
            shared.toast(ToastKind::Social, txt);
        } else {
            shared.log(txt);
        }
        shared.rt().events.push_front(e);
    }

    fn sync_messages(&mut self, db: &mut CacheDb, shared: &SharedRef) {
        let Some(rows) = db.message_rows() else { return };
        let mut new_rows: HashMap<String, (i64, i64)> = HashMap::with_capacity(rows.len());
        let mut bounds: HashMap<u64, (u64, u64)> = HashMap::new();
        for (k, rowid, len) in rows {
            if let Some((ch, id)) = split_key(&k) {
                let b = bounds.entry(ch).or_insert((id, id));
                b.0 = b.0.min(id);
                b.1 = b.1.max(id);
            }
            new_rows.insert(k, (rowid, len));
        }

        // Nuevos o modificados
        let mut changed: Vec<String> = new_rows.iter().filter(|(k, m)| self.rows.get(*k) != Some(m)).map(|(k, _)| k.clone()).collect();
        // Del más antiguo al más nuevo: las estadísticas cuentan cada canal por su id más alto visto.
        changed.sort_by_key(|k| split_key(k).map(|(_, id)| id).unwrap_or(0));
        for k in changed {
            let Some(v) = db.get("messages", &k) else { continue };
            let snap = snap_of(&v);
            let is_new = !self.msgs.contains_key(&k);
            if let Some((ch, mid)) = split_key(&k) {
                let (label, dm) = db.channel_label(snap.guild, ch);
                let guild_name = snap.guild.and_then(|g| self.persisted.guilds.get(&g)).map(String::as_str);
                // Buscador y menciones: los nuevos y los editados.
                crate::inbox::on_message(
                    shared,
                    &crate::inbox::Seen {
                        me: self.me,
                        channel_id: ch,
                        message_id: mid,
                        guild_id: snap.guild,
                        guild_name,
                        channel: &label,
                        dm,
                        author_id: snap.author_id,
                        author: &snap.author,
                        content: &snap.content,
                        sent_at: &snap.sent_at,
                        mentions: &snap.mentions,
                        reply_to: snap.reply_to,
                        everyone: snap.everyone,
                        is_new,
                        first_pass: self.first,
                    },
                );
                // Mensaje que aparece por primera vez: estadísticas y avisos por palabras.
                if is_new {
                    crate::activity::on_message(
                        shared,
                        &crate::activity::Seen {
                            channel_id: ch,
                            message_id: mid,
                            guild_id: snap.guild,
                            guild_name,
                            channel: &label,
                            dm,
                            author_id: snap.author_id,
                            author: &snap.author,
                            bot: snap.bot,
                            content: &snap.content,
                            sent_at: &snap.sent_at,
                            mine: snap.author_id == self.me,
                            first_pass: self.first,
                        },
                    );
                }
            }
            if !self.first {
                if let Some(old) = self.msgs.get(&k) {
                    if old.content != snap.content && !v["edited_timestamp"].is_null() && !old.content.is_empty() {
                        let (ch, mid) = split_key(&k).unwrap_or((0, 0));
                        let (label, dm) = db.channel_label(snap.guild, ch);
                        self.emit_log(
                            shared,
                            LogEntry {
                                kind: LogKind::Edited,
                                at: now(),
                                account: self.account,
                                guild_id: snap.guild,
                                channel_id: ch,
                                message_id: mid,
                                channel: label,
                                dm,
                                author_id: snap.author_id,
                                author: snap.author.clone(),
                                bot: snap.bot,
                                content: old.content.clone(),
                                new_content: Some(snap.content.clone()),
                                attachments: vec![],
                                embeds: old.embeds.clone(),
                                sent_at: snap.sent_at.clone(),
                                prev_id: None,
                                next_id: None,
                                seen_on_screen: false,
                            },
                        );
                    }
                }
            }
            self.msgs.insert(k, snap);
        }

        // Desaparecidos: ¿borrado o simple limpieza de caché?
        let removed: Vec<String> = self.rows.keys().filter(|k| !new_rows.contains_key(*k)).cloned().collect();
        let mut per_channel: HashMap<u64, usize> = HashMap::new();
        for k in &removed {
            if let Some((ch, _)) = split_key(k) {
                *per_channel.entry(ch).or_default() += 1;
            }
        }
        if cfg!(debug_assertions) && !removed.is_empty() && !self.first {
            let detail: Vec<String> = per_channel
                .iter()
                .map(|(ch, n)| {
                    let b = bounds.get(ch).copied();
                    let del = removed.iter().filter_map(|k| split_key(k)).filter(|(c, m)| c == ch && is_deletion(b, *m, *n)).count();
                    format!("canal {ch}: {n} salieron, {del} borrados, quedan {:?}", b.map(|(a, z)| (a, z)))
                })
                .collect();
            shared.log(format!("[diag] {}", detail.join(" | ")));
        }
        // Ids que quedan en los canales afectados, ordenados, para encontrar vecinos.
        let mut remaining: HashMap<u64, Vec<u64>> = HashMap::new();
        if !removed.is_empty() && !self.first {
            for k in new_rows.keys() {
                if let Some((ch, id)) = split_key(k) {
                    if per_channel.contains_key(&ch) {
                        remaining.entry(ch).or_default().push(id);
                    }
                }
            }
            for v in remaining.values_mut() {
                v.sort_unstable();
            }
        }
        for k in removed {
            let snap = self.msgs.remove(&k);
            if let Some((ch, mid)) = split_key(&k) {
                crate::inbox::forget(ch, mid);
            }
            if self.first {
                continue;
            }
            let (Some((ch, mid)), Some(snap)) = (split_key(&k), snap) else { continue };
            if snap.content.is_empty() && snap.attachments.is_empty() {
                continue;
            }
            let sure = is_deletion(bounds.get(&ch).copied(), mid, per_channel.get(&ch).copied().unwrap_or(0));
            {
                let (label, dm) = db.channel_label(snap.guild, ch);
                let ids = remaining.get(&ch).map(Vec::as_slice).unwrap_or(&[]);
                let pos = ids.partition_point(|&x| x < mid);
                let prev_id = pos.checked_sub(1).map(|i| ids[i]);
                let next_id = ids.get(pos).copied();
                let entry = LogEntry {
                        kind: LogKind::Deleted,
                        at: now(),
                        account: self.account,
                        guild_id: snap.guild,
                        channel_id: ch,
                        message_id: mid,
                        channel: label,
                        dm,
                        author_id: snap.author_id,
                        author: snap.author,
                        bot: snap.bot,
                        content: snap.content,
                        new_content: None,
                        attachments: snap.attachments,
                        embeds: snap.embeds,
                        sent_at: snap.sent_at,
                        prev_id,
                        next_id,
                        seen_on_screen: false,
                };
                if sure {
                    self.emit_log(shared, entry);
                } else if shared.cfg().logger.ui_confirm && self.pending.len() < 200 {
                    self.pending.push((Instant::now(), entry));
                }
            }
        }
        self.rows = new_rows;
        self.first = false;
    }

    /// Borrados dudosos que la lectura de la pantalla ha visto desaparecer en su sitio.
    fn check_pending(&mut self, shared: &SharedRef) {
        if self.pending.is_empty() {
            return;
        }
        let seen: Vec<(u64, u64)> = shared.rt().ui_vanished.iter().map(|(c, m, _)| (*c, *m)).collect();
        let pending = std::mem::take(&mut self.pending);
        for (at, mut e) in pending {
            if seen.contains(&(e.channel_id, e.message_id)) {
                e.seen_on_screen = true;
                self.emit_log(shared, e);
            } else if at.elapsed() < Duration::from_secs(6) {
                self.pending.push((at, e));
            }
        }
    }

    fn sync_social(&mut self, db: &mut CacheDb, shared: &SharedRef) {
        // ---- Amistades
        let rels = db.all("relationships");
        let mut now_friends: HashMap<u64, (u8, String)> = HashMap::new();
        let mut rows = Vec::new();
        for (_, r) in &rels {
            let Some(uid) = id_of(&r["user_id"]).or_else(|| id_of(&r["id"])) else { continue };
            let kind = r["type"].as_u64().unwrap_or(0) as u8;
            let (name, username) = db.user(uid);
            let since = r["since"]
                .as_str()
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                .map(|d| d.with_timezone(&chrono::Local));
            rows.push(FriendRow { account: self.account, name: name.clone(), username, kind, since });
            now_friends.insert(uid, (kind, name));
        }
        {
            let mut rt = shared.rt();
            rt.friends.retain(|f| f.account != self.account);
            rt.friends.extend(rows);
        }
        let offline = !self.have_social;
        // ---- Cambios de nombre de tus amigos (nombre visible o @usuario)
        let mut usernames: HashMap<u64, String> = HashMap::new();
        for (id, (kind, name)) in &now_friends {
            if *kind != 1 {
                continue;
            }
            let username = db.user(*id).1;
            if let (Some((_, old_name)), Some(old_user)) = (self.persisted.friends.get(id), self.persisted.usernames.get(id)) {
                // «Usuario 123…» (sin nombre en la caché) no es un nombre real, en ningún idioma.
                let placeholder = format!(" {id}");
                let real = |s: &str| !s.is_empty() && !s.ends_with(&placeholder);
                let changed_display = real(old_name) && real(name) && old_name != name;
                let changed_user = !old_user.is_empty() && !username.is_empty() && *old_user != username;
                if changed_display || changed_user {
                    let (old, new) = if changed_display { (old_name.clone(), name.clone()) } else { (format!("@{old_user}"), format!("@{username}")) };
                    let e = EventEntry { kind: EventKind::NameChanged, at: now(), account: self.account, id: *id, name: new, offline, detail: old };
                    self.emit_event(shared, e);
                }
            }
            usernames.insert(*id, username);
        }
        if !usernames.is_empty() {
            self.persisted.usernames = usernames;
        }
        let prev = std::mem::take(&mut self.persisted.friends);
        // Si desaparece de golpe mucha gente, es que la caché se está reconstruyendo.
        let gone = prev.keys().filter(|k| !now_friends.contains_key(k)).count();
        let sane = !now_friends.is_empty() && gone <= (prev.len() / 5).max(5);
        if sane && !prev.is_empty() {
            for (id, (old, name)) in &prev {
                let new = now_friends.get(id).map(|n| n.0);
                let kind = match (*old, new) {
                    (1, None) => Some(EventKind::FriendRemoved),
                    (1, Some(2)) | (3 | 4, Some(2)) => Some(EventKind::Blocked),
                    (3 | 4, Some(1)) => Some(EventKind::FriendAdded),
                    (3 | 4, None) => Some(EventKind::RequestGone),
                    _ => None,
                };
                if let Some(kind) = kind {
                    let e = EventEntry { kind, at: now(), account: self.account, id: *id, name: name.clone(), offline, detail: String::new() };
                    self.emit_event(shared, e);
                }
            }
            for (id, (kind, name)) in &now_friends {
                if !prev.contains_key(id) && *kind == 3 {
                    let e = EventEntry { kind: EventKind::RequestIncoming, at: now(), account: self.account, id: *id, name: name.clone(), offline, detail: String::new() };
                    self.emit_event(shared, e);
                }
            }
        }
        self.persisted.friends = if sane || prev.is_empty() { now_friends } else { prev };

        // ---- Servidores y grupos (más caro: como mucho cada 20 s)
        if self.last_slow.is_none_or(|t| t.elapsed() > Duration::from_secs(20)) {
            self.last_slow = Some(Instant::now());
            let ids: HashSet<u64> = db.keys("guilds").iter().filter_map(|k| k.parse().ok()).collect();
            let mut guilds = HashMap::new();
            for id in &ids {
                let name = self.persisted.guilds.get(id).cloned().or_else(|| db.guild(*id).map(|g| g.name)).unwrap_or_default();
                guilds.insert(*id, name);
            }
            let groups: HashMap<u64, String> = db
                .with_prefix("channels", DM_PREFIX)
                .into_iter()
                .filter(|(_, c)| c["type"].as_u64() == Some(3))
                .filter_map(|(_, c)| {
                    let id = id_of(&c["id"])?;
                    let name = c["name"].as_str().filter(|s| !s.is_empty()).map(str::to_owned).unwrap_or_else(|| {
                        let names: Vec<String> =
                            c["recipient_ids"].as_array().map(|a| a.iter().filter_map(id_of).map(|u| db.user(u).0).collect()).unwrap_or_default();
                        names.join(", ")
                    });
                    Some((id, name))
                })
                .collect();
            for (map, cur, kind) in [
                (&self.persisted.guilds, &guilds, EventKind::GuildRemoved),
                (&self.persisted.groups, &groups, EventKind::GroupRemoved),
            ] {
                let gone: Vec<(u64, String)> = map.iter().filter(|(k, _)| !cur.contains_key(k)).map(|(k, v)| (*k, v.clone())).collect();
                if !map.is_empty() && !cur.is_empty() && gone.len() <= 3 {
                    for (id, name) in gone {
                        let e = EventEntry { kind: kind.clone(), at: now(), account: self.account, id, name, offline, detail: String::new() };
                        self.emit_event(shared, e);
                    }
                }
            }
            if !guilds.is_empty() {
                self.persisted.guilds = guilds;
            }
            self.persisted.groups = groups;
        }
        self.have_social = true;
        self.save_persisted();
    }
}

/// Discord recorta la caché por el extremo antiguo. Si falta un mensaje que tiene otros más
/// antiguos todavía guardados, lo han borrado. Si de golpe faltan muchos por el extremo
/// nuevo, es que el cliente ha cambiado de «ventana» de historial: no lo contamos.
fn is_deletion(bounds: Option<(u64, u64)>, id: u64, removed_in_channel: usize) -> bool {
    let Some((min, max)) = bounds else { return false };
    let has_older = min < id;
    let has_newer = max > id;
    has_older && (has_newer || removed_in_channel <= 2)
}

pub fn spawn(shared: SharedRef) {
    {
        let mut rt = shared.rt();
        rt.msg_log = load_tail::<LogEntry>(&log_path(), 1000).into();
        rt.events = load_tail::<EventEntry>(&events_path(), 300).into();
    }
    std::thread::Builder::new()
        .name("dcache".into())
        .spawn(move || {
            let watching: std::sync::Arc<std::sync::Mutex<HashSet<PathBuf>>> = Default::default();
            loop {
                if shared.quit_requested.load(Ordering::Relaxed) {
                    return;
                }
                let dirs = store_dirs();
                shared.rt().cache_dirs = dirs.iter().map(|d| d.display().to_string()).collect();
                for acc in find_accounts() {
                    if watching.lock().unwrap().insert(acc.db.clone()) {
                        let s = shared.clone();
                        let w = watching.clone();
                        std::thread::Builder::new()
                            .name(format!("dcache-{}", acc.id))
                            .spawn(move || {
                                let path = acc.db.clone();
                                watch_account(s, acc);
                                // La caché ha desaparecido (Discord la ha movido): se vuelve a buscar.
                                w.lock().unwrap().remove(&path);
                            })
                            .ok();
                    }
                }
                if watching.lock().unwrap().is_empty() {
                    shared.rt().cache_status = tr!("No encuentro la caché de Discord. ¿Está instalado el cliente nativo (Discord 2.0)?").into();
                }
                // Rápido mientras no hay nada que vigilar; luego, una revisión cada 20 s.
                let idle = watching.lock().unwrap().is_empty();
                std::thread::sleep(Duration::from_secs(if idle { 5 } else { 20 }));
            }
        })
        .expect("dcache thread");
}

fn watch_account(shared: SharedRef, acc: AccountPath) {
    let mut hidden_gen = 0u32;
    // Discord se ha mudado y ahora escribe la caché de esta cuenta en otra carpeta.
    let moved = || find_accounts().iter().any(|a| a.id == acc.id && a.db != acc.db);
    let mut checked = Instant::now();
    loop {
        if shared.quit_requested.load(Ordering::Relaxed) {
            return;
        }
        if !acc.db.exists() || moved() {
            shared.rt().accounts.retain(|(id, _)| *id != acc.id);
            return;
        }
        let mut db = match CacheDb::open(&acc.db) {
            Ok(d) => d,
            Err(e) => {
                shared.log(format!("Caché {}: {e}", acc.id));
                std::thread::sleep(Duration::from_secs(15));
                continue;
            }
        };
        let (me, me_name) = db.me().unwrap_or((acc.id, acc.id.to_string()));
        {
            let mut rt = shared.rt();
            if !rt.accounts.iter().any(|(id, _)| *id == acc.id) {
                rt.accounts.push((acc.id, me_name.clone()));
            }
            rt.cache_status = tr!("Vigilando {} cuenta(s)", rt.accounts.len());
        }
        shared.log(format!("Leyendo la caché local de la cuenta {me_name}"));
        let mut w = Watcher::new(acc.id, me);
        let mut last_ver: Option<i64> = None;
        let mut remembered: Option<Instant> = None;
        loop {
            if shared.quit_requested.load(Ordering::Relaxed) {
                return;
            }
            let Some(ver) = db.data_version() else { break };
            if last_ver != Some(ver) {
                last_ver = Some(ver);
                let t = Instant::now();
                w.sync_messages(&mut db, &shared);
                w.sync_social(&mut db, &shared);
                // Registro de canales: al empezar y, si la caché cambia, cada 2 minutos.
                if remembered.is_none_or(|r| r.elapsed() > Duration::from_secs(120)) {
                    let first = remembered.is_none();
                    remembered = Some(Instant::now());
                    let t = Instant::now();
                    let n = remember_channels(&mut db, me, freshest_cache(&acc.db));
                    if first {
                        shared.log(format!("Registro de canales: {n} canales ({} ms)", t.elapsed().as_millis()));
                    }
                }
                let ms = t.elapsed().as_millis() as u64;
                let mut rt = shared.rt();
                rt.cache_sync_ms = ms;
                rt.cache_last_sync = Some(Instant::now());
            }
            w.check_pending(&shared);
            if !acc.db.exists() {
                break;
            }
            if checked.elapsed() > Duration::from_secs(20) {
                checked = Instant::now();
                if moved() {
                    break;
                }
            }
            let gen = shared.hidden_generation.load(Ordering::Relaxed);
            if gen != hidden_gen {
                hidden_gen = gen;
                remember_channels(&mut db, me, freshest_cache(&acc.db));
                remembered = Some(Instant::now());
                let list = hidden_channels(&mut db, me);
                let mut rt = shared.rt();
                rt.hidden.retain(|(a, _)| *a != acc.id);
                rt.hidden.push((acc.id, list));
                drop(rt);
                shared.repaint();
            }
            std::thread::sleep(Duration::from_millis(600));
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_cache_discord_is_writing_after_moving() {
        let base = std::env::temp_dir().join(format!("horizon-stores-{}", std::process::id()));
        let (local, shared) = (base.join("local"), base.join("shared"));
        let day = |n: u64| std::time::UNIX_EPOCH + Duration::from_secs(n * 86_400);
        let put = |store: PathBuf, id: u64, file: &str, at: u64| {
            let dir = store.join(id.to_string());
            std::fs::create_dir_all(&dir).unwrap();
            let f = std::fs::File::create(dir.join(file)).unwrap();
            f.set_modified(day(at)).unwrap();
            dir.join("cache.sqlite")
        };
        let old = local.join("Discord").join("phoenix").join("store");
        let new = shared.join("Discord").join("phoenix").join("store");
        put(old.clone(), 1, "cache.sqlite", 10);
        let only_old = put(old, 2, "cache.sqlite", 11);
        // El archivo principal va atrasado: lo reciente está en su diario.
        let current = put(new.clone(), 1, "cache.sqlite", 9);
        put(new, 1, "cache.sqlite-wal", 20);
        put(shared.join("Otra").join("store"), 3, "cache.sqlite", 30);
        let found: Vec<_> = accounts_in(&stores_in(&[local, shared])).into_iter().map(|a| (a.id, a.db)).collect();
        std::fs::remove_dir_all(&base).unwrap();
        assert_eq!(found, [(1, current), (2, only_old)]);
    }

    #[test]
    fn the_channel_register_keeps_what_discord_stops_sending() {
        let seen = |name: Option<&str>, topic: &str, visible: bool| Seen { id: 7, name: name.map(str::to_owned), kind: 0, category: Some("Staff".into()), topic: topic.into(), visible };
        let mut m = ChannelMemory::default();
        // Visto con nombre y acceso.
        assert!(merge_seen(&mut m, 1, "Server", &[seen(Some("mods"), "solo mods", true)], 10, true));
        // Renombrado y oculto: se guarda el nombre viejo y se recuerda que hubo acceso.
        assert!(merge_seen(&mut m, 1, "Server", &[seen(Some("mods-chat"), "", false)], 20, true));
        let k = &m.channels[&7];
        assert_eq!((k.name.as_str(), k.old_names.clone(), k.topic.as_str(), k.had_access), ("mods-chat", vec!["mods".to_string()], "solo mods", true));
        // Discord deja de mandar el nombre: no se pierde nada, y no hay nada que guardar.
        assert!(!merge_seen(&mut m, 1, "Server", &[seen(None, "", false)], 30, true));
        assert_eq!(m.channels[&7].name, "mods-chat");
        // Desaparece del servidor: queda marcado, y vuelve si reaparece.
        assert!(merge_seen(&mut m, 1, "Server", &[], 40, true));
        assert!(m.channels[&7].gone);
        merge_seen(&mut m, 1, "Server", &[seen(None, "", false)], 50, true);
        assert!(!m.channels[&7].gone);
        // Lo de otro servidor no lo toca.
        assert!(!merge_seen(&mut m, 2, "Otro", &[], 60, true));
        // Otra cuenta con la caché atrasada (nombre viejo, sin el canal): no cambia nada.
        assert!(!merge_seen(&mut m, 1, "Server", &[seen(Some("mods"), "", false)], 70, false));
        assert!(!merge_seen(&mut m, 1, "Server", &[], 80, false));
        assert_eq!((m.channels[&7].name.as_str(), m.channels[&7].gone), ("mods-chat", false));
    }

    #[test]
    fn deleting_log_entries_keeps_the_rest() {
        let entry = |kind: LogKind, id: u64, at: i64| LogEntry {
            kind,
            at,
            account: 1,
            guild_id: None,
            channel_id: 2,
            message_id: id,
            channel: String::new(),
            dm: true,
            author_id: 3,
            author: String::new(),
            bot: false,
            content: format!("m{id}"),
            new_content: None,
            attachments: vec![],
            embeds: vec![],
            sent_at: String::new(),
            prev_id: None,
            next_id: None,
            seen_on_screen: false,
        };
        let all = [entry(LogKind::Deleted, 10, 100), entry(LogKind::Edited, 11, 200), entry(LogKind::Edited, 11, 300)];
        let mut text: String = all.iter().map(|e| serde_json::to_string(e).unwrap() + "\n").collect();
        text.push_str("no es json\n");
        // Se borra una de las dos ediciones del mismo mensaje: la otra sigue.
        let out = without_logs(&text, &[all[1].key()]);
        let left: Vec<LogKey> = out.lines().filter_map(|l| serde_json::from_str::<LogEntry>(l).ok()).map(|e| e.key()).collect();
        assert_eq!(left, vec![all[0].key(), all[2].key()]);
        assert!(out.contains("no es json"));
        assert_eq!(without_logs(&text, &[]), text);
    }

    #[test]
    fn hidden_placeholder_names_are_never_kept() {
        for n in ["__hidden__", "___hidden___", "_HIDDEN_"] {
            assert!(is_redacted(n), "{n}");
        }
        for n in ["hidden", "hidden-voice", "__hidden-chat__", "_", ""] {
            assert!(!is_redacted(n), "{n}");
        }
        let k = |name: &str, old: &[&str], cat: &str| KnownChannel { name: name.into(), old_names: old.iter().map(|s| s.to_string()).collect(), category: cat.into(), ..Default::default() };
        let mut m = ChannelMemory::default();
        m.channels.insert(1, k("___hidden___", &[], "___hidden___"));
        m.channels.insert(2, k("___hidden___", &["general", "___hidden___"], ""));
        m.channels.insert(3, k("voz", &["___hidden___"], "Staff"));
        m.channels.insert(4, k("chat", &[], "Staff"));
        assert!(m.sanitize());
        assert!(!m.channels.contains_key(&1));
        assert_eq!((m.channels[&2].name.as_str(), m.channels[&2].old_names.len()), ("general", 0));
        assert_eq!((m.channels[&3].name.as_str(), m.channels[&3].old_names.len()), ("voz", 0));
        assert!(!m.sanitize());
    }

    #[test]
    fn deletion_rule() {
        // borrado del último mensaje
        assert!(is_deletion(Some((10, 50)), 60, 1));
        // borrado en medio
        assert!(is_deletion(Some((10, 50)), 30, 5));
        // recorte de los más antiguos
        assert!(!is_deletion(Some((10, 50)), 5, 20));
        // cambio de ventana: desaparecen muchos recientes de golpe
        assert!(!is_deletion(Some((10, 50)), 70, 25));
        // canal vaciado entero
        assert!(!is_deletion(None, 70, 1));
    }

    #[test]
    fn keys() {
        assert_eq!(pad(5), "00000000000000000005");
        assert_eq!(split_key("00000000000000000001:00000000000000000002"), Some((1, 2)));
    }
}
