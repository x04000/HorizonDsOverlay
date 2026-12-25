//! Estadísticas de actividad y avisos por palabras, a partir de los mensajes que Discord guarda
//! en su caché local (los mismos que lee el registro de mensajes). No se pide nada a Discord ni
//! a ningún servidor: solo llegan los mensajes de los canales que Discord ha cargado.
//!
//! - Estadísticas: cuenta cada mensaje una sola vez (por canal se recuerda el id más alto ya
//!   contado; los mensajes antiguos que aparecen al subir en un chat no se cuentan). Se guardan
//!   en `stats.json`: mensajes por día (tuyos y de los demás), por hora del día (tuyos), por
//!   servidor y por persona.
//! - Avisos por palabras: un aviso cuando llega un mensaje nuevo de otra persona que contiene
//!   una de tus palabras (sin distinguir mayúsculas ni tildes, palabra completa).

use crate::config::data_dir;
use crate::state::{SharedRef, ToastKind};
use crate::tr;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Un mensaje que acaba de aparecer en la caché de Discord.
pub struct Seen<'a> {
    pub channel_id: u64,
    pub message_id: u64,
    pub guild_id: Option<u64>,
    pub guild_name: Option<&'a str>,
    pub channel: &'a str,
    pub dm: bool,
    pub author_id: u64,
    pub author: &'a str,
    pub bot: bool,
    pub content: &'a str,
    /// Hora de envío (RFC 3339, como la da Discord).
    pub sent_at: &'a str,
    pub mine: bool,
    /// Primera lectura de la caché al arrancar: no avisa de nada, solo cuenta.
    pub first_pass: bool,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Stats {
    /// «2026-12-25» → (tuyos, de los demás).
    pub days: BTreeMap<String, [u32; 2]>,
    /// Tus mensajes por hora del día (hora local).
    pub hours: [u32; 24],
    /// Servidor → (nombre, mensajes). Los mensajes directos van en la clave 0.
    pub guilds: HashMap<u64, (String, u32)>,
    /// Persona → (nombre, mensajes suyos que has visto).
    pub people: HashMap<u64, (String, u32)>,
    /// Canal → id del mensaje más alto ya contado.
    pub counted: HashMap<u64, u64>,
    /// Semana («2026-W52») del último aviso con el resumen semanal.
    pub summary_week: String,
}

/// Resumen de los últimos 7 días (hoy incluido).
#[derive(Default, Debug, PartialEq)]
pub struct Week {
    pub msgs: u32,
    pub mine: u32,
    /// El día con más mensajes: (fecha, mensajes).
    pub busiest: Option<(chrono::NaiveDate, u32)>,
    /// La hora a la que más escribes (desde que se cuentan).
    pub fav_hour: Option<usize>,
    pub call_secs: i64,
    pub calls: usize,
    /// Con quién pasaste más tiempo en llamada: (nombre, segundos).
    pub top_call: Option<(String, i64)>,
}

pub fn week(stats: &Stats, calls: &[crate::calls::CallRecord], today: chrono::NaiveDate) -> Week {
    let mut w = Week::default();
    for back in 0..7 {
        let day = today - chrono::Duration::days(back);
        if let Some([mine, others]) = stats.days.get(&day.format("%Y-%m-%d").to_string()) {
            w.msgs += mine + others;
            w.mine += mine;
            if mine + others > 0 && w.busiest.is_none_or(|(_, n)| mine + others > n) {
                w.busiest = Some((day, mine + others));
            }
        }
    }
    w.fav_hour = stats.hours.iter().enumerate().filter(|(_, n)| **n > 0).max_by_key(|(h, n)| (**n, std::cmp::Reverse(*h))).map(|(h, _)| h);
    let from = today - chrono::Duration::days(6);
    let recent: Vec<crate::calls::CallRecord> = calls
        .iter()
        .filter(|r| local_time_ts(r.start).is_some_and(|t| t.date_naive() >= from && t.date_naive() <= today))
        .cloned()
        .collect();
    w.calls = recent.len();
    w.call_secs = recent.iter().map(|r| r.secs()).sum();
    w.top_call = crate::calls::top_people(&recent, 1).into_iter().next().map(|(n, s, _)| (n, s));
    w
}

fn local_time_ts(ts: i64) -> Option<chrono::DateTime<chrono::Local>> {
    chrono::DateTime::from_timestamp(ts, 0).map(|t| t.with_timezone(&chrono::Local))
}

/// Una vez por semana, al poco de abrir Horizon: un aviso con el resumen.
pub fn weekly_toast(shared: &SharedRef) {
    if !shared.cfg().stats.enabled {
        return;
    }
    let today = chrono::Local::now().date_naive();
    let key = today.format("%G-W%V").to_string();
    let stats = snapshot();
    if stats.summary_week == key || stats.days.is_empty() {
        return;
    }
    let w = week(&stats, &crate::calls::load(500), today);
    with_store(|s| {
        s.stats.summary_week = key;
        save(s);
    });
    if w.msgs == 0 && w.calls == 0 {
        return;
    }
    shared.toast(
        ToastKind::Info,
        tr!("Tu semana: {} mensajes y {} en llamada. El resumen está en Estadísticas.", w.msgs, crate::calls::duration_text(w.call_secs)),
    );
}

/// Un aviso por palabra (los últimos se enseñan en el plugin).
#[derive(Clone, Debug)]
pub struct WordHit {
    pub word: String,
    pub author: String,
    pub channel: String,
    pub preview: String,
    pub at: chrono::DateTime<chrono::Local>,
}

struct Store {
    stats: Stats,
    loaded: bool,
    dirty: bool,
    saved: Instant,
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);

fn stats_path() -> std::path::PathBuf {
    data_dir().join("stats.json")
}

fn with_store<R>(f: impl FnOnce(&mut Store) -> R) -> R {
    let mut g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    let store = g.get_or_insert_with(|| Store { stats: Stats::default(), loaded: false, dirty: false, saved: Instant::now() });
    if !store.loaded {
        store.loaded = true;
        store.stats = std::fs::read_to_string(stats_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    }
    f(store)
}

fn save(store: &mut Store) {
    if let Ok(s) = serde_json::to_string(&store.stats) {
        let path = stats_path();
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, s).is_ok() && std::fs::rename(&tmp, &path).is_ok() {
            store.dirty = false;
            store.saved = Instant::now();
        }
    }
}

/// Copia de las estadísticas para pintarlas.
pub fn snapshot() -> Stats {
    with_store(|s| s.stats.clone())
}

/// Borra todas las estadísticas (también del disco).
pub fn clear() {
    with_store(|s| {
        s.stats = Stats::default();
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

/// Minúsculas y sin tildes, para comparar palabras.
pub fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            other => other,
        })
        .collect()
}

/// La primera palabra de `words` que sale en `text` como palabra completa (o frase completa).
pub fn find_word<'w>(text: &str, words: &'w [String]) -> Option<&'w str> {
    let hay = fold(text);
    words.iter().map(|w| w.trim()).filter(|w| !w.is_empty()).find(|w| {
        let needle = fold(w);
        hay.match_indices(&needle).any(|(i, m)| {
            let before = hay[..i].chars().next_back();
            let after = hay[i + m.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        })
    })
}

fn local_time(sent_at: &str) -> Option<chrono::DateTime<chrono::Local>> {
    chrono::DateTime::parse_from_rfc3339(sent_at).ok().map(|t| t.with_timezone(&chrono::Local))
}

pub fn on_message(shared: &SharedRef, m: &Seen) {
    let (stats_on, words) = {
        let cfg = shared.cfg();
        (cfg.stats.enabled, cfg.words.clone())
    };
    let when = local_time(m.sent_at);
    // ¿Es nuevo de verdad? (por canal, el id más alto ya visto)
    let fresh = with_store(|s| {
        let last = s.stats.counted.get(&m.channel_id).copied().unwrap_or(0);
        if m.message_id <= last {
            return false;
        }
        s.stats.counted.insert(m.channel_id, m.message_id);
        if stats_on {
            if let Some(t) = when {
                let day = s.stats.days.entry(t.format("%Y-%m-%d").to_string()).or_default();
                day[usize::from(!m.mine)] += 1;
                if m.mine {
                    use chrono::Timelike;
                    s.stats.hours[t.hour() as usize % 24] += 1;
                }
            }
            let gid = m.guild_id.unwrap_or(0);
            let gname = if m.dm { tr!("Mensajes directos").to_string() } else { m.guild_name.unwrap_or("").to_string() };
            let g = s.stats.guilds.entry(gid).or_insert_with(|| (gname.clone(), 0));
            if !gname.is_empty() {
                g.0 = gname;
            }
            g.1 += 1;
            if !m.mine && !m.bot && m.author_id != 0 {
                let p = s.stats.people.entry(m.author_id).or_insert_with(|| (m.author.to_string(), 0));
                p.0 = m.author.to_string();
                p.1 += 1;
            }
        }
        s.dirty = true;
        if s.saved.elapsed() > Duration::from_secs(20) {
            save(s);
        }
        true
    });
    if !fresh || m.first_pass || m.mine || !words.enabled || (words.ignore_bots && m.bot) {
        return;
    }
    // Solo mensajes recientes: lo que Discord carga al abrir un chat antiguo no avisa.
    let recent = when.is_some_and(|t| (chrono::Local::now() - t).num_minutes() < 10);
    if !recent {
        return;
    }
    let Some(word) = find_word(m.content, &words.words) else { return };
    let preview: String = m.content.chars().take(90).collect();
    let place = if m.dm { m.author.to_string() } else { m.channel.to_string() };
    shared.toast(ToastKind::Keyword, tr!("«{}» en {}: {}: {}", word, place, m.author, preview));
    let hit = WordHit { word: word.to_string(), author: m.author.to_string(), channel: place, preview, at: chrono::Local::now() };
    let mut rt = shared.rt();
    rt.word_hits.insert(0, hit);
    rt.word_hits.truncate(20);
    drop(rt);
    shared.repaint();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_whole_words_without_accents() {
        let words = vec!["adrián".to_string(), "rust".to_string(), "  ".to_string()];
        assert_eq!(find_word("Oye ADRIAN, mira esto", &words), Some("adrián"));
        assert_eq!(find_word("me encanta Rust!", &words), Some("rust"));
        assert_eq!(find_word("trusted", &words), None);
        assert_eq!(find_word("", &words), None);
        let phrase = vec!["buenos días".to_string()];
        assert_eq!(find_word("hola, buenos dias a todos", &phrase), Some("buenos días"));
    }
}
