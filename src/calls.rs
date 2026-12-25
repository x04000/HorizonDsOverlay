//! Historial de llamadas: con quién estuviste en cada canal de voz, cuándo y cuánto tiempo.
//! Sale de lo mismo que el widget de voz (el RPC local de Discord) y se guarda solo en tu PC,
//! en `calls.jsonl`. Una llamada de menos de 15 segundos no se guarda.

use crate::config::data_dir;
use crate::state::SharedRef;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::time::Duration;

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct CallRecord {
    /// Inicio y fin (segundos Unix).
    pub start: i64,
    pub end: i64,
    pub channel_id: u64,
    pub channel: String,
    pub guild: String,
    /// Quién coincidió contigo (id → nombre), sin contarte a ti.
    pub people: BTreeMap<u64, String>,
}

impl CallRecord {
    pub fn secs(&self) -> i64 {
        (self.end - self.start).max(0)
    }
}

const MIN_SECS: i64 = 15;

/// Llamada en curso (aún sin guardar).
static CURRENT: Mutex<Option<CallRecord>> = Mutex::new(None);

pub fn path() -> std::path::PathBuf {
    data_dir().join("calls.jsonl")
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn append(rec: &CallRecord) {
    use std::io::Write;
    if rec.secs() < MIN_SECS {
        return;
    }
    if let (Ok(mut f), Ok(line)) = (std::fs::OpenOptions::new().create(true).append(true).open(path()), serde_json::to_string(rec)) {
        let _ = writeln!(f, "{line}");
    }
}

/// Las últimas `n` llamadas guardadas, la más reciente primero.
pub fn load(n: usize) -> Vec<CallRecord> {
    crate::dcache::load_tail(&path(), n)
}

/// La llamada en curso, si la hay.
pub fn current() -> Option<CallRecord> {
    CURRENT.lock().unwrap_or_else(|e| e.into_inner()).clone().map(|mut c| {
        c.end = now();
        c
    })
}

/// Borra todo el historial.
pub fn clear() {
    let _ = std::fs::remove_file(path());
}

/// Guarda la llamada en curso (al cerrar Horizon).
pub fn flush(_shared: &SharedRef) {
    if let Some(mut c) = CURRENT.lock().unwrap_or_else(|e| e.into_inner()).take() {
        c.end = now();
        append(&c);
    }
}

/// Une lo que se ve ahora a la llamada en curso. Devuelve la llamada que acaba de terminar.
fn step(cur: &mut Option<CallRecord>, view: Option<&crate::voice::VoiceView>, t: i64) -> Option<CallRecord> {
    let same = matches!((cur.as_ref(), view), (Some(c), Some(v)) if c.channel_id == v.channel_id);
    let mut ended = None;
    if !same {
        if let Some(mut c) = cur.take() {
            c.end = t;
            ended = Some(c);
        }
        if let Some(v) = view {
            *cur = Some(CallRecord { start: t, end: t, channel_id: v.channel_id, channel: v.channel.clone(), guild: v.guild.clone(), people: BTreeMap::new() });
        }
    }
    if let (Some(c), Some(v)) = (cur.as_mut(), view) {
        c.end = t;
        for m in v.members.iter().filter(|m| m.id != v.me) {
            c.people.insert(m.id, m.name.clone());
        }
    }
    ended
}

pub fn spawn(shared: SharedRef) {
    std::thread::Builder::new()
        .name("calls".into())
        .spawn(move || loop {
            if shared.quit_requested.load(Ordering::Relaxed) {
                return;
            }
            let on = shared.cfg().calls.enabled;
            let view = if on { shared.rt().voice.clone() } else { None };
            let ended = step(&mut CURRENT.lock().unwrap_or_else(|e| e.into_inner()), view.as_ref(), now());
            if let Some(c) = ended {
                append(&c);
                shared.repaint();
            }
            std::thread::sleep(Duration::from_secs(1));
        })
        .expect("hilo del historial de llamadas");
}

/// «1 h 05 min», «12 min», «40 s».
pub fn duration_text(secs: i64) -> String {
    let (h, m, s) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    if h > 0 {
        format!("{h} h {m:02} min")
    } else if m > 0 {
        format!("{m} min")
    } else {
        format!("{s} s")
    }
}

/// Personas con más tiempo en llamada contigo: (nombre, segundos, llamadas).
pub fn top_people(records: &[CallRecord], n: usize) -> Vec<(String, i64, usize)> {
    let mut by: HashMap<u64, (String, i64, usize)> = HashMap::new();
    for r in records {
        for (id, name) in &r.people {
            let e = by.entry(*id).or_insert_with(|| (name.clone(), 0, 0));
            e.1 += r.secs();
            e.2 += 1;
        }
    }
    let mut v: Vec<_> = by.into_values().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v.truncate(n);
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::{VoiceMember, VoiceView};

    fn member(id: u64, name: &str) -> VoiceMember {
        VoiceMember { id, name: name.into(), color: None, speaking: false, muted: false, deaf: false, last_spoke: None, avatar: String::new(), volume: 100.0 }
    }

    #[test]
    fn records_people_and_ends_on_channel_change() {
        let mut cur = None;
        let a = VoiceView { channel_id: 1, channel: "General".into(), guild: "Server".into(), members: vec![member(9, "yo"), member(2, "Ana")], since: None, me: 9 };
        assert!(step(&mut cur, Some(&a), 100).is_none());
        let mut a2 = a.clone();
        a2.members.push(member(3, "Luis"));
        assert!(step(&mut cur, Some(&a2), 160).is_none());
        let b = VoiceView { channel_id: 2, ..a.clone() };
        let ended = step(&mut cur, Some(&b), 200).expect("la primera llamada termina");
        assert_eq!((ended.start, ended.end, ended.channel_id), (100, 200, 1));
        assert_eq!(ended.people.values().cloned().collect::<Vec<_>>(), vec!["Ana".to_string(), "Luis".to_string()]);
        let last = step(&mut cur, None, 230).expect("salir termina la segunda");
        assert_eq!((last.channel_id, last.secs()), (2, 30));
        assert!(cur.is_none());
    }
}
