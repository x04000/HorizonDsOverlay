//! Buscador de mensajes y bandeja de menciones, a partir de los mensajes que Discord guarda en
//! su caché local (los mismos que lee el registro). No se pide nada a Discord.
//!
//! - Buscador: un índice en memoria de los mensajes que hay ahora en la caché. Si Discord borra
//!   uno de su caché, sale también del índice.
//! - Menciones: cuando un mensaje te menciona o responde a uno tuyo (y, si quieres, @everyone o
//!   @here), se guarda en `mentions.json` (los 300 más nuevos). Los nuevos de verdad (no los de
//!   la primera lectura ni los de hace más de 10 minutos) avisan encima de Discord.

use crate::activity::fold;
use crate::config::data_dir;
use crate::state::{SharedRef, ToastKind};
use crate::tr;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Un mensaje de la caché, para buscar y para la bandeja.
pub struct Seen<'a> {
    pub me: u64,
    pub channel_id: u64,
    pub message_id: u64,
    pub guild_id: Option<u64>,
    pub guild_name: Option<&'a str>,
    pub channel: &'a str,
    pub dm: bool,
    pub author_id: u64,
    pub author: &'a str,
    pub content: &'a str,
    pub sent_at: &'a str,
    /// Personas mencionadas (id, nombre).
    pub mentions: &'a [(u64, String)],
    pub reply_to: Option<u64>,
    pub everyone: bool,
    /// Aparece por primera vez (no es una edición).
    pub is_new: bool,
    /// Primera lectura de la caché al arrancar: se apunta, pero no avisa.
    pub first_pass: bool,
}

#[derive(Clone, Debug)]
pub struct Msg {
    pub guild_id: Option<u64>,
    pub channel_id: u64,
    pub message_id: u64,
    /// «#general · Servidor» o el nombre del DM.
    pub place: String,
    pub author: String,
    pub content: String,
    pub sent_at: String,
    folded: String,
    folded_author: String,
    folded_place: String,
}

impl Msg {
    pub fn link(&self) -> String {
        link(self.guild_id, self.channel_id, self.message_id)
    }
}

/// Enlace que abre el mensaje en la aplicación de Discord.
pub fn link(guild: Option<u64>, channel: u64, message: u64) -> String {
    let g = guild.map_or("@me".to_string(), |g| g.to_string());
    format!("discord://-/channels/{g}/{channel}/{message}")
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
pub enum MentionKind {
    Mention,
    Reply,
    Everyone,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Mention {
    pub guild_id: Option<u64>,
    pub channel_id: u64,
    pub message_id: u64,
    pub place: String,
    pub author: String,
    pub content: String,
    pub sent_at: String,
    pub kind: MentionKind,
    pub read: bool,
}

impl Mention {
    pub fn link(&self) -> String {
        link(self.guild_id, self.channel_id, self.message_id)
    }
}

const KEEP: usize = 300;

struct Store {
    index: HashMap<(u64, u64), Msg>,
    mentions: Vec<Mention>,
    loaded: bool,
    dirty: bool,
    saved: Instant,
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);

fn path() -> std::path::PathBuf {
    data_dir().join("mentions.json")
}

fn with_store<R>(f: impl FnOnce(&mut Store) -> R) -> R {
    let mut g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    let s = g.get_or_insert_with(|| Store { index: HashMap::new(), mentions: Vec::new(), loaded: false, dirty: false, saved: Instant::now() });
    if !s.loaded {
        s.loaded = true;
        s.mentions = std::fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    }
    f(s)
}

fn save(s: &mut Store) {
    if let Ok(t) = serde_json::to_string(&s.mentions) {
        let p = path();
        let tmp = p.with_extension("json.tmp");
        if std::fs::write(&tmp, t).is_ok() && std::fs::rename(&tmp, &p).is_ok() {
            s.dirty = false;
            s.saved = Instant::now();
        }
    }
}

/// Qué tipo de mención es para ti, si lo es.
pub fn mention_kind(m: &Seen, everyone_too: bool) -> Option<MentionKind> {
    if m.author_id == m.me || m.me == 0 {
        None
    } else if m.mentions.iter().any(|(id, _)| *id == m.me) {
        Some(MentionKind::Mention)
    } else if m.reply_to == Some(m.me) {
        Some(MentionKind::Reply)
    } else if everyone_too && m.everyone {
        Some(MentionKind::Everyone)
    } else {
        None
    }
}

/// El texto como se lee en Discord: `<@id>` → `@nombre`, `<#id>` → `#canal`, `<@&id>` → `@rol`
/// y `<:nombre:id>` → `:nombre:`.
pub fn readable(content: &str, names: &[(u64, String)]) -> String {
    let mut out = String::with_capacity(content.len());
    let mut rest = content;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(j) = tail.find('>') else {
            out.push_str(tail);
            return out;
        };
        let inner = &tail[1..j];
        let id_after = |p: &str| inner.strip_prefix(p).filter(|x| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit()));
        let emoji = inner.strip_prefix("a:").or_else(|| inner.strip_prefix(':')).and_then(|x| x.rsplit_once(':')).filter(|(n, id)| !n.is_empty() && id.bytes().all(|b| b.is_ascii_digit()));
        if let Some(id) = id_after("@!").or_else(|| id_after("@")) {
            let id: u64 = id.parse().unwrap_or(0);
            let name = names.iter().find(|(x, _)| *x == id).map_or(tr!("usuario"), |(_, n)| n.as_str());
            out.push('@');
            out.push_str(name);
        } else if id_after("@&").is_some() {
            out.push_str(&format!("@{}", tr!("rol")));
        } else if id_after("#").is_some() {
            out.push_str(&format!("#{}", tr!("canal")));
        } else if let Some((name, _)) = emoji {
            out.push_str(&format!(":{name}:"));
        } else {
            out.push_str(&tail[..=j]);
        }
        rest = &tail[j + 1..];
    }
    out.push_str(rest);
    out
}

/// ¿Sale `word` en `hay` al principio de una palabra? (los dos ya plegados)
pub fn has_word_start(hay: &str, word: &str) -> bool {
    hay.match_indices(word).any(|(i, _)| !hay[..i].chars().next_back().is_some_and(char::is_alphanumeric))
}

pub fn on_message(shared: &SharedRef, m: &Seen) {
    let content = readable(m.content, m.mentions);
    let place = if m.dm || m.guild_name.is_none() { m.channel.to_string() } else { format!("{} · {}", m.channel, m.guild_name.unwrap_or("")) };
    let msg = Msg {
        guild_id: m.guild_id,
        channel_id: m.channel_id,
        message_id: m.message_id,
        folded: fold(&content),
        folded_author: fold(m.author),
        folded_place: fold(&place),
        place: place.clone(),
        author: m.author.to_string(),
        content: content.clone(),
        sent_at: m.sent_at.to_string(),
    };
    let cfg = shared.cfg().mentions.clone();
    // Solo lo reciente es nuevo: al abrir un chat antiguo, sus menciones entran ya leídas.
    let recent = chrono::DateTime::parse_from_rfc3339(m.sent_at).is_ok_and(|t| (chrono::Utc::now() - t.with_timezone(&chrono::Utc)).num_minutes() < 10);
    let kind = if cfg.enabled && m.is_new { mention_kind(m, cfg.everyone) } else { None };
    let added = with_store(|s| {
        s.index.insert((m.channel_id, m.message_id), msg);
        let Some(kind) = kind else { return false };
        if s.mentions.iter().any(|x| x.channel_id == m.channel_id && x.message_id == m.message_id) {
            return false;
        }
        let preview: String = content.chars().take(300).collect();
        s.mentions.push(Mention {
            guild_id: m.guild_id,
            channel_id: m.channel_id,
            message_id: m.message_id,
            place: place.clone(),
            author: m.author.to_string(),
            content: preview,
            sent_at: m.sent_at.to_string(),
            kind,
            // Lo que ya estaba en la caché al abrir Horizon, o es antiguo, cuenta como leído.
            read: m.first_pass || !recent,
        });
        s.mentions.sort_by(|a, b| b.message_id.cmp(&a.message_id));
        s.mentions.truncate(KEEP);
        s.dirty = true;
        if s.saved.elapsed() > Duration::from_secs(10) {
            save(s);
        }
        true
    });
    if !added || m.first_pass || !cfg.notify || !recent {
        return;
    }
    let preview: String = content.chars().take(90).collect();
    let text = match kind {
        Some(MentionKind::Reply) => tr!("{} te ha respondido en {}: {}", m.author, place, preview),
        _ => tr!("{} te ha mencionado en {}: {}", m.author, place, preview),
    };
    shared.toast(ToastKind::Mention, text);
    shared.repaint();
}

/// Discord ha quitado el mensaje de su caché.
pub fn forget(channel: u64, message: u64) {
    with_store(|s| {
        s.index.remove(&(channel, message));
    });
}

/// Busca en los mensajes de la caché. Todas las palabras de `text` tienen que salir en el
/// mensaje; `from` filtra por autor y `place` por canal o servidor. Más nuevos primero.
/// Devuelve (resultados, coincidencias en total, mensajes en el índice).
pub fn search(text: &str, from: &str, place: &str, limit: usize) -> (Vec<Msg>, usize, usize) {
    let words: Vec<String> = fold(text).split_whitespace().map(str::to_owned).collect();
    let (from, place) = (fold(from.trim()), fold(place.trim()));
    with_store(|s| {
        let total = s.index.len();
        if words.is_empty() && from.is_empty() && place.is_empty() {
            return (Vec::new(), 0, total);
        }
        let mut hits: Vec<&Msg> = s
            .index
            .values()
            .filter(|m| words.iter().all(|w| has_word_start(&m.folded, w)))
            .filter(|m| from.is_empty() || m.folded_author.contains(&from))
            .filter(|m| place.is_empty() || m.folded_place.contains(&place))
            .collect();
        let n = hits.len();
        hits.sort_unstable_by(|a, b| b.message_id.cmp(&a.message_id));
        (hits.into_iter().take(limit).cloned().collect(), n, total)
    })
}

/// Las menciones guardadas, más nuevas primero.
pub fn mentions() -> Vec<Mention> {
    with_store(|s| s.mentions.clone())
}

pub fn unread() -> usize {
    with_store(|s| s.mentions.iter().filter(|m| !m.read).count())
}

pub fn mark_all_read() {
    with_store(|s| {
        if s.mentions.iter().any(|m| !m.read) {
            s.mentions.iter_mut().for_each(|m| m.read = true);
            save(s);
        }
    });
}

pub fn clear_mentions() {
    with_store(|s| {
        s.mentions.clear();
        save(s);
    });
}

/// Guarda lo pendiente (al cerrar Horizon).
pub fn flush() {
    with_store(|s| {
        if s.dirty {
            save(s);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen<'a>(content: &'a str, mentions: &'a [(u64, String)], reply_to: Option<u64>, everyone: bool, author_id: u64) -> Seen<'a> {
        Seen {
            me: 7,
            channel_id: 1,
            message_id: 2,
            guild_id: Some(3),
            guild_name: Some("Servidor"),
            channel: "#general",
            dm: false,
            author_id,
            author: "Persona",
            content,
            sent_at: "",
            mentions,
            reply_to,
            everyone,
            is_new: true,
            first_pass: false,
        }
    }

    #[test]
    fn knows_mentions_replies_and_everyone() {
        let me = [(7, "Yo".to_string())];
        assert_eq!(mention_kind(&seen("hola <@7>", &me, None, false, 9), false), Some(MentionKind::Mention));
        assert_eq!(mention_kind(&seen("vale", &[], Some(7), false, 9), false), Some(MentionKind::Reply));
        assert_eq!(mention_kind(&seen("@everyone", &[], None, true, 9), false), None);
        assert_eq!(mention_kind(&seen("@everyone", &[], None, true, 9), true), Some(MentionKind::Everyone));
        // Tus propios mensajes no cuentan.
        assert_eq!(mention_kind(&seen("yo <@7>", &me, None, false, 7), true), None);
    }

    #[test]
    fn mentions_read_like_in_discord() {
        let names = [(5, "Ana".to_string())];
        assert_eq!(readable("hola <@5> y <@!9>", &names), "hola @Ana y @usuario");
        assert_eq!(readable("mira <#12> <@&3> <:pog:44> <a:x:1>", &names), "mira #canal @rol :pog: :x:");
        assert_eq!(readable("a < b y c > d", &names), "a < b y c > d");
    }

    #[test]
    fn search_matches_word_starts() {
        assert!(has_word_start("hola, que tal", "hola"));
        assert!(has_word_start("dije: holaaa", "hola"));
        assert!(!has_word_start("you are a scholar", "hola"));
    }

    #[test]
    fn links_open_the_message() {
        assert_eq!(link(Some(3), 1, 2), "discord://-/channels/3/1/2");
        assert_eq!(link(None, 1, 2), "discord://-/channels/@me/1/2");
    }
}
