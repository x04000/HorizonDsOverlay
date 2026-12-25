//! Overlay de voz a través del RPC local OFICIAL de Discord (el mismo que usa StreamKit).
//! Con tu propia aplicación (eres su dueño, así que puedes autorizar los scopes `rpc` y
//! `rpc.voice.read`) recibimos quién está en tu canal de voz, quién habla y quién está
//! silenciado. El color de cada nombre sale del rol más alto, leído de la caché local.

use crate::bot::http_client;
use crate::dcache::{find_accounts, CacheDb};
use crate::state::{ServiceStatus, SharedRef};
use crate::win;
use base64::Engine;
use serde_json::{json, Value};
use std::fs::File;
use std::io::{Read, Write};
use std::os::windows::io::AsRawHandle;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Pipes::PeekNamedPipe;

#[derive(Clone, Debug)]
pub struct VoiceMember {
    pub id: u64,
    pub name: String,
    pub color: Option<u32>,
    pub speaking: bool,
    pub muted: bool,
    pub deaf: bool,
    pub last_spoke: Option<Instant>,
    /// Avatar fijo (PNG, 64 px): el del servidor si tiene uno, si no el de su cuenta.
    pub avatar: String,
    /// Volumen que le tienes puesto en Discord (0 a 200).
    pub volume: f32,
}

#[derive(Clone, Debug, Default)]
pub struct VoiceView {
    pub channel_id: u64,
    pub channel: String,
    pub guild: String,
    pub members: Vec<VoiceMember>,
    /// Cuándo entraste en este canal (CallTimer).
    pub since: Option<Instant>,
    /// Tu id (para no ofrecerte cambiar tu propio volumen).
    pub me: u64,
}

/// Una persona en un canal de voz oculto.
#[derive(Clone, Debug)]
pub struct HiddenMember {
    pub id: u64,
    pub name: String,
    pub color: Option<u32>,
    /// Avatar fijo (PNG), como lo enseña Discord en la lista de voz.
    pub avatar: String,
    /// Micrófono o audio silenciados (por sí mismo o por el servidor).
    pub muted: bool,
    pub deaf: bool,
}

/// Quién hay en un canal de voz oculto, según el RPC local.
#[derive(Clone, Debug)]
pub struct HiddenVoice {
    pub members: Vec<HiddenMember>,
    pub at: Instant,
    /// Lo que respondió Discord si no dio datos de este canal (entonces `members` está vacío
    /// y no significa «nadie»).
    pub error: Option<String>,
}

/// Prefijo del nonce de las consultas de canales ocultos (para no confundirlas con las
/// del canal en el que estás).
const PROBE: &str = "hv-";
/// Cada cuánto se vuelve a preguntar mientras el servidor está abierto.
const PROBE_EVERY: Duration = Duration::from_secs(8);

fn id_of(v: &Value) -> Option<u64> {
    v.as_str().and_then(|s| s.parse().ok()).or_else(|| v.as_u64())
}

struct Pipe {
    f: File,
    nonce: u64,
}

impl Pipe {
    fn connect() -> Option<Self> {
        (0..10).find_map(|i| {
            std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(format!(r"\\.\pipe\discord-ipc-{i}"))
                .ok()
                .map(|f| Pipe { f, nonce: 0 })
        })
    }

    fn write(&mut self, op: u32, v: &Value) -> std::io::Result<()> {
        let body = serde_json::to_vec(v)?;
        let mut buf = Vec::with_capacity(body.len() + 8);
        buf.extend_from_slice(&op.to_le_bytes());
        buf.extend_from_slice(&(body.len() as u32).to_le_bytes());
        buf.extend_from_slice(&body);
        self.f.write_all(&buf)
    }

    fn cmd(&mut self, cmd: &str, args: Value, evt: Option<&str>) -> std::io::Result<()> {
        self.nonce += 1;
        let nonce = self.nonce.to_string();
        self.cmd_nonce(cmd, args, evt, nonce)
    }

    fn cmd_nonce(&mut self, cmd: &str, args: Value, evt: Option<&str>, nonce: String) -> std::io::Result<()> {
        let mut v = json!({ "cmd": cmd, "args": args, "nonce": nonce });
        if let Some(e) = evt {
            v["evt"] = json!(e);
        }
        self.write(1, &v)
    }

    fn available(&self) -> u32 {
        let mut avail = 0u32;
        let h = HANDLE(self.f.as_raw_handle());
        unsafe {
            if PeekNamedPipe(h, None, 0, None, Some(&mut avail), None).is_err() {
                return u32::MAX;
            }
        }
        avail
    }

    /// Lee un frame si hay datos; no bloquea si no los hay.
    fn poll(&mut self) -> std::io::Result<Option<(u32, Value)>> {
        let avail = self.available();
        if avail == u32::MAX {
            return Err(std::io::Error::new(std::io::ErrorKind::BrokenPipe, tr!("Discord cerró la conexión")));
        }
        if avail < 8 {
            return Ok(None);
        }
        let mut head = [0u8; 8];
        self.f.read_exact(&mut head)?;
        let op = u32::from_le_bytes(head[..4].try_into().unwrap());
        let len = u32::from_le_bytes(head[4..].try_into().unwrap()) as usize;
        let mut body = vec![0u8; len];
        self.f.read_exact(&mut body)?;
        let v = serde_json::from_slice(&body).unwrap_or(Value::Null);
        if op == 3 {
            self.write(4, &v)?;
            return Ok(None);
        }
        if op == 2 {
            return Err(std::io::Error::new(std::io::ErrorKind::ConnectionAborted, v["message"].as_str().unwrap_or(tr!("cerrado")).to_string()));
        }
        Ok(Some((op, v)))
    }
}

fn set_status(shared: &SharedRef, s: ServiceStatus, err: impl Into<String>) {
    let mut rt = shared.rt();
    rt.voice_status = s;
    rt.voice_error = err.into();
    drop(rt);
    shared.repaint();
}

fn protect(s: &str) -> String {
    win::dpapi_protect(s.as_bytes()).map(|b| base64::engine::general_purpose::STANDARD.encode(b)).unwrap_or_default()
}

pub fn unprotect(s: &str) -> Option<String> {
    if s.is_empty() {
        return None;
    }
    let raw = base64::engine::general_purpose::STANDARD.decode(s).ok()?;
    String::from_utf8(win::dpapi_unprotect(&raw)?).ok()
}

fn store_tokens(shared: &SharedRef, v: &Value) {
    let tok = json!({
        "access_token": v["access_token"],
        "refresh_token": v["refresh_token"],
        "expires_at": chrono::Utc::now().timestamp() + v["expires_in"].as_i64().unwrap_or(0),
    });
    let p = protect(&tok.to_string());
    shared.edit_cfg(|c| c.voice.token_protected = p);
}

async fn oauth(form: Vec<(&'static str, String)>) -> Result<Value, String> {
    let res = http_client()
        .post("https://discord.com/api/v10/oauth2/token")
        .form(&form)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = res.status();
    let v: Value = res.json().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("{status}: {}", v["error_description"].as_str().or(v["error"].as_str()).unwrap_or("?")));
    }
    Ok(v)
}

pub fn spawn(shared: SharedRef, rt: tokio::runtime::Handle) {
    std::thread::Builder::new()
        .name("voice-rpc".into())
        .spawn(move || loop {
            if shared.quit_requested.load(Ordering::Relaxed) {
                return;
            }
            let cfg = shared.cfg().voice.clone();
            let client_id = shared.cfg().app.client_id.trim().to_string();
            if !cfg.enabled || client_id.is_empty() || !client_id.chars().all(|c| c.is_ascii_digit()) {
                set_status(&shared, ServiceStatus::Off, if cfg.enabled { tr!("Configura tu aplicación en «Aplicación de Discord»") } else { "" });
                shared.rt().voice = None;
                std::thread::sleep(Duration::from_millis(800));
                continue;
            }
            let has_token = unprotect(&cfg.token_protected).is_some();
            if !has_token && !shared.voice_auth_requested.load(Ordering::Relaxed) {
                set_status(&shared, ServiceStatus::Off, tr!("Pulsa «Conectar» para autorizar el acceso a la voz"));
                std::thread::sleep(Duration::from_millis(800));
                continue;
            }
            match session(&shared, &rt, &client_id) {
                Ok(()) => {}
                Err(e) => {
                    crate::boost::set_gain(1.0);
                    shared.rt().voice = None;
                    set_status(&shared, ServiceStatus::Error, e);
                    std::thread::sleep(Duration::from_secs(5));
                }
            }
        })
        .expect("voice thread");
}

struct Session<'a> {
    shared: &'a SharedRef,
    pipe: Pipe,
    db: Option<CacheDb>,
    view: Option<VoiceView>,
    guild_id: Option<u64>,
    me: u64,
    /// Última consulta de canales ocultos: (canales pedidos, cuándo).
    probed: (Vec<u64>, Option<Instant>),
    /// Volumen que Horizon acaba de poner a cada persona (hasta que Discord confirme otro).
    sent: std::collections::HashMap<u64, f32>,
    boost_at: Instant,
}

fn narrate(shared: &SharedRef, kind: u8, name: &str) {
    let n = shared.cfg().narrator.clone();
    let text = match kind {
        0 if n.joins => crate::tts::fill(&n.join_text, name),
        1 if n.leaves => crate::tts::fill(&n.leave_text, name),
        2 if n.mutes => tr!("{} se ha silenciado", name),
        3 if n.mutes => tr!("{} ya no está silenciado", name),
        _ => return,
    };
    if n.enabled {
        crate::tts::say(text, n.volume, n.rate);
    }
}

impl Session<'_> {
    /// Pregunta al RPC quién está en los canales de voz ocultos del servidor abierto.
    fn probe_hidden(&mut self) -> std::io::Result<()> {
        let want = self.shared.rt().hidden_voice_want.clone();
        let stale = self.probed.1.is_none_or(|t| t.elapsed() > PROBE_EVERY);
        if want.is_empty() || (want == self.probed.0 && !stale) {
            return Ok(());
        }
        for c in &want {
            self.pipe.cmd_nonce("GET_CHANNEL", json!({ "channel_id": c.to_string() }), None, format!("{PROBE}{c}"))?;
        }
        self.probed = (want, Some(Instant::now()));
        Ok(())
    }

    fn on_probe(&mut self, nonce: &str, data: &Value, error: Option<String>) {
        let Some(cid) = nonce.strip_prefix(PROBE).and_then(|s| s.parse::<u64>().ok()) else { return };
        let mut rt = self.shared.rt();
        match error {
            Some(e) => {
                rt.hidden_voice.insert(cid, HiddenVoice { members: Vec::new(), at: Instant::now(), error: Some(e) });
            }
            None => {
                let guild = id_of(&data["guild_id"]);
                let mut members = Vec::new();
                for s in data["voice_states"].as_array().into_iter().flatten() {
                    let u = &s["user"];
                    let Some(id) = id_of(&u["id"]) else { continue };
                    let name = s["nick"].as_str().filter(|x| !x.is_empty()).or(u["global_name"].as_str()).or(u["username"].as_str()).unwrap_or("?").to_string();
                    let (color, look) = match self.db.as_mut() {
                        Some(db) => (guild.and_then(|g| db.role_color(g, id)), Some(db.avatar_look(guild, id))),
                        None => (None, None),
                    };
                    // El avatar de la caché (tiene en cuenta el del servidor); si no, el del RPC.
                    let avatar = match (look, u["avatar"].as_str()) {
                        (Some(l), _) => l.avatar.replace(".gif?", ".png?").replace("size=128", "size=64"),
                        (None, Some(h)) => format!("https://cdn.discordapp.com/avatars/{id}/{h}.png?size=64"),
                        (None, None) => format!("https://cdn.discordapp.com/embed/avatars/{}.png", (id >> 22) % 6),
                    };
                    let vs = &s["voice_state"];
                    let flag = |k: &str| vs[k].as_bool().unwrap_or(false);
                    members.push(HiddenMember {
                        id,
                        name,
                        color,
                        avatar,
                        muted: flag("mute") || flag("self_mute") || flag("suppress"),
                        deaf: flag("deaf") || flag("self_deaf"),
                    });
                }
                rt.hidden_voice.insert(cid, HiddenVoice { members, at: Instant::now(), error: None });
            }
        }
        drop(rt);
        self.shared.repaint();
    }

    /// Volumen hasta 1000 %: reparte lo pedido entre el amplificador y el volumen de cada
    /// persona en Discord, y devuelve su volumen a quien ya no hace falta tocar.
    fn apply_boost(&mut self) -> std::io::Result<()> {
        if self.boost_at.elapsed() < Duration::from_millis(300) {
            return Ok(());
        }
        self.boost_at = Instant::now();
        let cfg = self.shared.cfg().boost.clone();
        if !self.shared.rt().voice_write {
            crate::boost::set_gain(1.0);
            return Ok(());
        }
        let present: Vec<(u64, f32)> = self
            .view
            .iter()
            .flat_map(|v| v.members.iter())
            .filter(|m| m.id != self.me)
            .map(|m| (m.id, self.sent.get(&m.id).copied().unwrap_or(m.volume)))
            .collect();
        let mut saved = cfg.saved.clone();
        let mut wanted = Vec::new();
        let mut any = false;
        if cfg.enabled {
            for &(id, cur) in &present {
                let key = id.to_string();
                let orig = saved.get(&key).copied().unwrap_or(cur);
                match cfg.levels.get(&key) {
                    Some(l) => {
                        any = true;
                        wanted.push((id, *l as f32));
                    }
                    None => wanted.push((id, orig)),
                }
            }
        }
        let (gain, targets) = if any { crate::boost::plan(&wanted) } else { (1.0, Vec::new()) };
        crate::boost::set_gain(gain);
        for &(id, t) in &targets {
            let key = id.to_string();
            let cur = present.iter().find(|p| p.0 == id).map_or(t, |p| p.1);
            let orig = saved.get(&key).copied().unwrap_or(cur);
            if (t - cur).abs() >= 0.5 {
                self.set_volume(id, t)?;
            }
            if (t - orig).abs() < 0.5 {
                saved.remove(&key);
            } else {
                saved.entry(key).or_insert(orig);
            }
        }
        // A quien ya no hace falta tocar (plugin apagado, se fue, le quitaste el volumen): el suyo.
        for (key, orig) in saved.clone() {
            let Ok(id) = key.parse::<u64>() else { continue };
            if !targets.iter().any(|t| t.0 == id) {
                self.set_volume(id, orig)?;
                saved.remove(&key);
            }
        }
        if saved != cfg.saved {
            self.shared.edit_cfg(|c| c.boost.saved = saved);
        }
        Ok(())
    }

    fn set_volume(&mut self, id: u64, volume: f32) -> std::io::Result<()> {
        // El RPC pide un entero de 0 a 200.
        let v = volume.clamp(0.0, 200.0).round();
        self.sent.insert(id, v);
        self.pipe.cmd("SET_USER_VOICE_SETTINGS", json!({ "user_id": id.to_string(), "volume": v as i64 }), None)
    }

    fn publish(&self) {
        self.shared.rt().voice = self.view.clone();
        self.shared.repaint();
    }

    fn member_from(&mut self, v: &Value) -> Option<VoiceMember> {
        let u = &v["user"];
        let id = id_of(&u["id"])?;
        let vs = &v["voice_state"];
        let name = v["nick"]
            .as_str()
            .filter(|s| !s.is_empty())
            .or_else(|| u["global_name"].as_str())
            .or_else(|| u["username"].as_str())
            .unwrap_or("?")
            .to_string();
        let color = match (self.guild_id, self.db.as_mut()) {
            (Some(g), Some(db)) => db.role_color(g, id),
            _ => None,
        };
        // El de la caché (tiene en cuenta el del servidor); si la caché solo sabe el de por
        // defecto y el RPC trae uno propio, ese.
        let guild = self.guild_id;
        let cached = self.db.as_mut().map(|db| db.avatar_look(guild, id).avatar.replace(".gif?", ".png?").replace("size=128", "size=64"));
        let avatar = match (cached, u["avatar"].as_str().filter(|h| !h.is_empty())) {
            (Some(c), Some(h)) if c.contains("/embed/avatars/") => format!("https://cdn.discordapp.com/avatars/{id}/{h}.png?size=64"),
            (Some(c), _) => c,
            (None, Some(h)) => format!("https://cdn.discordapp.com/avatars/{id}/{h}.png?size=64"),
            (None, None) => format!("https://cdn.discordapp.com/embed/avatars/{}.png", (id >> 22) % 6),
        };
        Some(VoiceMember {
            id,
            name,
            color,
            speaking: false,
            muted: vs["self_mute"].as_bool().unwrap_or(false) || vs["mute"].as_bool().unwrap_or(false) || vs["suppress"].as_bool().unwrap_or(false),
            deaf: vs["self_deaf"].as_bool().unwrap_or(false) || vs["deaf"].as_bool().unwrap_or(false),
            last_spoke: None,
            avatar,
            volume: v["volume"].as_f64().unwrap_or(100.0) as f32,
        })
    }

    fn set_channel(&mut self, data: &Value) -> std::io::Result<()> {
        if let Some(old) = self.view.as_ref().map(|v| v.channel_id) {
            for e in ["VOICE_STATE_CREATE", "VOICE_STATE_UPDATE", "VOICE_STATE_DELETE", "SPEAKING_START", "SPEAKING_STOP"] {
                self.pipe.cmd("UNSUBSCRIBE", json!({ "channel_id": old.to_string() }), Some(e))?;
            }
        }
        let Some(cid) = id_of(&data["id"]) else {
            self.view = None;
            self.publish();
            return Ok(());
        };
        self.guild_id = id_of(&data["guild_id"]);
        let guild = match (self.guild_id, self.db.as_mut()) {
            (Some(g), Some(db)) => db.guild(g).map(|g| g.name).unwrap_or_default(),
            _ => String::new(),
        };
        let states = data["voice_states"].as_array().cloned().unwrap_or_default();
        let members = states.iter().filter_map(|s| self.member_from(s)).collect();
        let since = self.view.as_ref().filter(|v| v.channel_id == cid).and_then(|v| v.since).or(Some(Instant::now()));
        self.view = Some(VoiceView {
            channel_id: cid,
            channel: data["name"].as_str().unwrap_or(tr!("Llamada")).to_string(),
            guild,
            members,
            since,
            me: self.me,
        });
        for e in ["VOICE_STATE_CREATE", "VOICE_STATE_UPDATE", "VOICE_STATE_DELETE", "SPEAKING_START", "SPEAKING_STOP"] {
            self.pipe.cmd("SUBSCRIBE", json!({ "channel_id": cid.to_string() }), Some(e))?;
        }
        self.publish();
        Ok(())
    }

    fn on_dispatch(&mut self, evt: &str, data: &Value) -> std::io::Result<()> {
        match evt {
            "VOICE_CHANNEL_SELECT" => match id_of(&data["channel_id"]) {
                Some(cid) => self.pipe.cmd("GET_CHANNEL", json!({ "channel_id": cid.to_string() }), None)?,
                None => self.set_channel(&Value::Null)?,
            },
            "VOICE_STATE_CREATE" | "VOICE_STATE_UPDATE" => {
                if let Some(m) = self.member_from(data) {
                    let me = self.me;
                    let mut said: Option<(u8, String)> = None;
                    if let Some(v) = self.view.as_mut() {
                        match v.members.iter_mut().find(|x| x.id == m.id) {
                            Some(x) => {
                                if x.muted != m.muted {
                                    said = Some((if m.muted { 2 } else { 3 }, m.name.clone()));
                                }
                                x.name = m.name;
                                x.muted = m.muted;
                                x.deaf = m.deaf;
                                x.volume = m.volume;
                                self.sent.remove(&m.id);
                            }
                            None => {
                                said = Some((0, m.name.clone()));
                                v.members.push(m.clone());
                            }
                        }
                    }
                    if let Some((kind, name)) = said.filter(|_| m.id != me) {
                        narrate(self.shared, kind, &name);
                    }
                    self.publish();
                }
            }
            "VOICE_STATE_DELETE" => {
                if let (Some(id), Some(v)) = (id_of(&data["user"]["id"]), self.view.as_mut()) {
                    let gone = v.members.iter().find(|m| m.id == id).map(|m| m.name.clone());
                    v.members.retain(|m| m.id != id);
                    if let Some(name) = gone.filter(|_| id != self.me) {
                        narrate(self.shared, 1, &name);
                    }
                    self.publish();
                }
            }
            "SPEAKING_START" | "SPEAKING_STOP" => {
                let start = evt == "SPEAKING_START";
                if let (Some(id), Some(v)) = (id_of(&data["user_id"]), self.view.as_mut()) {
                    if let Some(m) = v.members.iter_mut().find(|m| m.id == id) {
                        m.speaking = start;
                        if start {
                            m.last_spoke = Some(Instant::now());
                        }
                    }
                    self.publish();
                }
            }
            _ => {}
        }
        Ok(())
    }
}

fn session(shared: &SharedRef, rt: &tokio::runtime::Handle, client_id: &str) -> Result<(), String> {
    set_status(shared, ServiceStatus::Connecting, "");
    let mut pipe = Pipe::connect().ok_or(tr!("Discord no está abierto (no hay conexión RPC local)"))?;
    pipe.write(0, &json!({ "v": 1, "client_id": client_id })).map_err(|e| e.to_string())?;

    let mut s = Session { shared, pipe, db: None, view: None, guild_id: None, me: 0, probed: (Vec::new(), None), sent: Default::default(), boost_at: Instant::now() };
    let started = Instant::now();
    let mut authed = false;
    let mut tried_refresh = false;
    let mut waiting_authorize = false;
    loop {
        // Al salir de la voz, devolver a cada persona su volumen y parar el amplificador.
        let leaving = shared.quit_requested.load(Ordering::Relaxed) || !shared.cfg().voice.enabled;
        // «Dar permiso» con la sesión abierta: empezar otra para pedir la autorización nueva.
        let reauth = authed && shared.voice_auth_requested.load(Ordering::Relaxed) && shared.cfg().voice.token_protected.is_empty();
        if leaving || reauth {
            if authed {
                s.view = None;
                s.boost_at = Instant::now() - Duration::from_secs(1);
                let _ = s.apply_boost();
            }
            crate::boost::set_gain(1.0);
            shared.rt().voice = None;
            return Ok(());
        }
        let frame = s.pipe.poll().map_err(|e| e.to_string())?;
        let Some((_, msg)) = frame else {
            if !authed && !waiting_authorize && started.elapsed() > Duration::from_secs(15) {
                return Err(tr!("Discord no respondió al RPC").into());
            }
            if authed && (shared.cfg().overlay.hidden_voice || shared.cfg().overlay.guild_peek) {
                s.probe_hidden().map_err(|e| e.to_string())?;
            }
            if authed {
                s.apply_boost().map_err(|e| e.to_string())?;
            }
            std::thread::sleep(Duration::from_millis(40));
            continue;
        };
        let cmd = msg["cmd"].as_str().unwrap_or("");
        let evt = msg["evt"].as_str().unwrap_or("");
        let data = &msg["data"];
        let nonce = msg["nonce"].as_str().unwrap_or("");

        if nonce.starts_with(PROBE) {
            let err = (evt == "ERROR").then(|| data["message"].as_str().unwrap_or("error").to_string());
            if cfg!(debug_assertions) {
                let n = data["voice_states"].as_array().map_or(0, |a| a.len());
                shared.log(format!("[rpc] {nonce}: {}", err.clone().unwrap_or_else(|| format!("{n} en voz"))));
            }
            s.on_probe(nonce, data, err);
            continue;
        }

        if evt == "ERROR" {
            let code = data["code"].as_i64().unwrap_or(0);
            let text = data["message"].as_str().unwrap_or("error").to_string();
            match cmd {
                "AUTHENTICATE" => {
                    // Token caducado o revocado: intentar refrescarlo una vez, si no, pedir autorización.
                    if !tried_refresh {
                        tried_refresh = true;
                        if let Some(tok) = refresh(shared, rt, client_id) {
                            s.pipe.cmd("AUTHENTICATE", json!({ "access_token": tok }), None).map_err(|e| e.to_string())?;
                            continue;
                        }
                    }
                    shared.edit_cfg(|c| c.voice.token_protected.clear());
                    return Err(tr!("La autorización ya no es válida ({}). Pulsa «Conectar» otra vez.", text));
                }
                "AUTHORIZE" => {
                    shared.voice_auth_requested.store(false, Ordering::Relaxed);
                    return Err(tr!("Autorización cancelada o rechazada: {}", text));
                }
                "SET_USER_VOICE_SETTINGS" => {
                    shared.rt().boost_rpc_error = text;
                    shared.repaint();
                    continue;
                }
                _ => {
                    shared.log(format!("RPC voz: {cmd} → {code} {text}"));
                    continue;
                }
            }
        }

        match (cmd, evt) {
            ("DISPATCH", "READY") => {
                let token = crate::voice::unprotect(&shared.cfg().voice.token_protected)
                    .and_then(|t| serde_json::from_str::<Value>(&t).ok())
                    .and_then(|v| v["access_token"].as_str().map(str::to_owned));
                match token {
                    Some(t) => s.pipe.cmd("AUTHENTICATE", json!({ "access_token": t }), None).map_err(|e| e.to_string())?,
                    None => {
                        shared.voice_auth_requested.store(false, Ordering::Relaxed);
                        waiting_authorize = true;
                        set_status(shared, ServiceStatus::Connecting, tr!("Acepta la ventana de autorización en Discord…"));
                        s.pipe
                            .cmd("AUTHORIZE", json!({ "client_id": client_id, "scopes": ["rpc", "rpc.voice.read", "rpc.voice.write"] }), None)
                            .map_err(|e| e.to_string())?;
                    }
                }
            }
            ("AUTHORIZE", _) => {
                waiting_authorize = false;
                let code = data["code"].as_str().ok_or(tr!("Discord no devolvió código"))?.to_string();
                let secret = unprotect(&shared.cfg().app.secret_protected).ok_or(tr!("Falta el Client Secret"))?;
                let base = vec![
                    ("client_id", client_id.to_string()),
                    ("client_secret", secret),
                    ("grant_type", "authorization_code".to_string()),
                    ("code", code),
                ];
                let mut with_redirect = base.clone();
                with_redirect.push(("redirect_uri", "http://localhost".to_string()));
                let tok = rt.block_on(oauth(base)).or_else(|_| rt.block_on(oauth(with_redirect)))?;
                store_tokens(shared, &tok);
                let access = tok["access_token"].as_str().unwrap_or("").to_string();
                s.pipe.cmd("AUTHENTICATE", json!({ "access_token": access }), None).map_err(|e| e.to_string())?;
            }
            ("AUTHENTICATE", _) => {
                authed = true;
                shared.voice_auth_requested.store(false, Ordering::Relaxed);
                let uid = id_of(&data["user"]["id"]).unwrap_or(0);
                s.me = uid;
                let uname = data["user"]["global_name"].as_str().or(data["user"]["username"].as_str()).unwrap_or("?").to_string();
                // La caché de esta misma cuenta nos da los colores de rol.
                s.db = find_accounts().into_iter().find(|a| a.id == uid).and_then(|a| CacheDb::open(&a.db).ok());
                shared.rt().voice_user = uname.clone();
                // Las autorizaciones de antes de «Volumen hasta 1000 %» no incluyen cambiar volúmenes.
                let write = data["scopes"].as_array().is_some_and(|a| a.iter().any(|x| x == "rpc.voice.write"));
                shared.rt().voice_write = write;
                set_status(shared, ServiceStatus::On, "");
                shared.log(format!("Voz: conectado como {uname}"));
                s.pipe.cmd("SUBSCRIBE", json!({}), Some("VOICE_CHANNEL_SELECT")).map_err(|e| e.to_string())?;
                s.pipe.cmd("GET_SELECTED_VOICE_CHANNEL", json!({}), None).map_err(|e| e.to_string())?;
            }
            ("SET_USER_VOICE_SETTINGS", _) => {
                let mut rt = shared.rt();
                if !rt.boost_rpc_error.is_empty() {
                    rt.boost_rpc_error.clear();
                    drop(rt);
                    shared.repaint();
                }
            }
            ("GET_SELECTED_VOICE_CHANNEL", _) | ("GET_CHANNEL", _) => {
                s.set_channel(data).map_err(|e| e.to_string())?;
            }
            ("DISPATCH", e) => s.on_dispatch(e, data).map_err(|e| e.to_string())?,
            _ => {}
        }
    }
}

fn refresh(shared: &SharedRef, rt: &tokio::runtime::Handle, client_id: &str) -> Option<String> {
    let cfg = shared.cfg().voice.clone();
    let tok: Value = serde_json::from_str(&unprotect(&cfg.token_protected)?).ok()?;
    let refresh = tok["refresh_token"].as_str()?.to_string();
    let secret = unprotect(&shared.cfg().app.secret_protected)?;
    let form = vec![
        ("client_id", client_id.to_string()),
        ("client_secret", secret),
        ("grant_type", "refresh_token".to_string()),
        ("refresh_token", refresh),
    ];
    let v = rt.block_on(oauth(form)).ok()?;
    store_tokens(shared, &v);
    v["access_token"].as_str().map(str::to_owned)
}
