//! «Juego simulado»: Discord enseña «Jugando a …» con el juego que elijas por su ID.
//!
//! Dos modos:
//! - Rich Presence: el IPC local presentándose con el ID del juego. Discord pone su nombre y su
//!   icono, pero no lo cuenta como jugado.
//! - Detectado de verdad: Horizon se abre a sí mismo, sin ventana, con el nombre del ejecutable
//!   del juego (sacado de la lista pública de Discord). Discord lo detecta como el juego, así
//!   que cuenta para la racha y el tiempo jugado. Esa copia no hace nada y se cierra con Horizon.
//!
//! Ninguno toca Discord ni su tráfico ni usa tu cuenta.

use crate::bot::http_client;
use crate::config::{data_dir, GameInfo, GameMode};
use crate::state::{ServiceStatus, SharedRef};
use discord_rich_presence::{activity, DiscordIpc, DiscordIpcClient};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

const API: &str = "https://discord.com/api/v10";

/// Primer argumento de la copia que se hace pasar por el juego.
pub const STUB_ARG: &str = "--hz-game-stub";

/// Un juego de la lista de Discord, con sus otros nombres para buscar.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    /// El ejecutable de Windows que Discord busca (puede llevar carpetas: «win64/juego.exe»).
    #[serde(default)]
    pub exe: String,
    /// Argumentos que Discord exige en la línea de comandos (casi nunca).
    #[serde(default)]
    pub args: String,
}

impl Entry {
    pub fn info(&self) -> GameInfo {
        GameInfo { id: self.id.clone(), name: self.name.clone(), icon: self.icon.clone() }
    }
}

pub fn looks_like_id(s: &str) -> bool {
    crate::devapp::looks_like_id(s)
}

/// Nombre e icono de una aplicación por su ID (endpoint público, sin cuenta).
pub async fn lookup(id: &str) -> Result<GameInfo, String> {
    let id = id.trim();
    if !looks_like_id(id) {
        return Err(tr!("Un ID son 17 a 20 cifras, sin espacios.").into());
    }
    let r = http_client()
        .get(format!("{API}/applications/{id}/rpc"))
        .send()
        .await
        .map_err(|e| tr!("No se pudo contactar con Discord ({})", e))?;
    let status = r.status().as_u16();
    let v = r.json::<Value>().await.unwrap_or(Value::Null);
    match status {
        200 => Ok(GameInfo {
            id: id.to_string(),
            name: v["name"].as_str().unwrap_or("?").to_string(),
            icon: v["icon"].as_str().unwrap_or("").to_string(),
        }),
        404 => Err(tr!("Discord no tiene ningún juego ni aplicación con ese ID.").into()),
        s => Err(tr!("Discord respondió {}: {}", s, v["message"].as_str().unwrap_or(""))),
    }
}

fn cache_path() -> PathBuf {
    data_dir().join("games2.json")
}

/// El mejor ejecutable de Windows de un juego: el del juego (no el lanzador), sin argumentos
/// especiales y con un nombre normal; a igualdad, el de menos carpetas.
fn best_exe(app: &Value) -> Option<(String, String)> {
    let mut list: Vec<(bool, bool, bool, usize, String, String)> = app["executables"]
        .as_array()?
        .iter()
        .filter(|e| e["os"].as_str() == Some("win32"))
        .filter_map(|e| {
            let name = e["name"].as_str()?.trim().to_string();
            let args = e["arguments"].as_str().unwrap_or("").trim().to_string();
            let launcher = e["is_launcher"].as_bool().unwrap_or(false);
            Some((launcher, !args.is_empty(), name.starts_with('>'), name.matches('/').count(), name, args))
        })
        .filter(|e| e.4.ends_with(".exe"))
        .collect();
    list.sort_by(|a, b| (a.0, a.1, a.2, a.3).cmp(&(b.0, b.1, b.2, b.3)));
    list.into_iter().next().map(|e| (e.4.trim_start_matches('>').to_string(), e.5))
}

/// La lista de juegos que Discord sabe detectar. Pesa unos 13 MB: se baja una vez y se guarda
/// recortada (ID, nombre, icono, alias y ejecutable) durante una semana.
pub async fn catalog() -> Result<Vec<Entry>, String> {
    let path = cache_path();
    let fresh = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < Duration::from_secs(7 * 24 * 3600));
    if fresh {
        if let Some(list) = read_cache(&path) {
            return Ok(list);
        }
    }
    let downloaded = async {
        let r = http_client()
            .get(format!("{API}/applications/detectable"))
            .timeout(Duration::from_secs(90))
            .send()
            .await
            .map_err(|e| tr!("No se pudo contactar con Discord ({})", e))?;
        if !r.status().is_success() {
            return Err(tr!("Discord respondió {}: {}", r.status().as_u16(), ""));
        }
        let v = r.json::<Vec<Value>>().await.map_err(|e| tr!("No se pudo leer la lista de juegos ({})", e))?;
        Ok::<_, String>(
            v.iter()
                .filter_map(|a| {
                    let (exe, args) = best_exe(a).unwrap_or_default();
                    Some(Entry {
                        id: a["id"].as_str()?.to_string(),
                        name: a["name"].as_str()?.to_string(),
                        icon: a["icon_hash"].as_str().or(a["icon"].as_str()).unwrap_or("").to_string(),
                        aliases: a["aliases"].as_array().map(|x| x.iter().filter_map(|s| s.as_str().map(str::to_owned)).collect()).unwrap_or_default(),
                        exe,
                        args,
                    })
                })
                .collect::<Vec<_>>(),
        )
    }
    .await;
    match downloaded {
        Ok(list) => {
            if let Ok(b) = serde_json::to_vec(&list) {
                let _ = std::fs::write(&path, b);
            }
            Ok(list)
        }
        // Sin conexión: mejor una lista vieja que ninguna.
        Err(e) => read_cache(&path).ok_or(e),
    }
}

fn read_cache(path: &Path) -> Option<Vec<Entry>> {
    std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<Vec<Entry>>(&b).ok()).filter(|l| !l.is_empty())
}

/// Los que mejor encajan: primero los que empiezan por lo escrito, luego los que lo contienen.
pub fn search<'a>(list: &'a [Entry], query: &str, max: usize) -> Vec<&'a Entry> {
    let q = query.trim().to_lowercase();
    if q.chars().count() < 2 {
        return Vec::new();
    }
    let mut hits: Vec<(u8, usize, &Entry)> = list
        .iter()
        .filter_map(|e| {
            let name = e.name.to_lowercase();
            let rank = if name == q {
                0
            } else if name.starts_with(&q) {
                1
            } else if e.aliases.iter().any(|a| a.to_lowercase().starts_with(&q)) {
                2
            } else if name.contains(&q) {
                3
            } else if e.aliases.iter().any(|a| a.to_lowercase().contains(&q)) {
                4
            } else {
                return None;
            };
            Some((rank, e.name.len(), e))
        })
        .collect();
    hits.sort_by_key(|h| (h.0, h.1));
    hits.into_iter().take(max).map(|h| h.2).collect()
}

// ------------------------------------------------------------------ Detectado de verdad

/// Lo que hace la copia: una ventana pequeña fuera de la pantalla (Discord solo detecta juegos
/// con ventana), sin icono en la barra de tareas y sin quitar el foco, hasta que el Horizon que
/// la abrió se cierre (aunque sea a la fuerza). Así nunca queda un «juego» abierto de más.
pub fn stub_main() {
    use windows::core::w;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE};
    use windows::Win32::UI::WindowsAndMessaging::*;

    let Some(parent) = std::env::args().nth(2).and_then(|p| p.parse::<u32>().ok()) else { return };
    // SAFETY: handle propio; el hilo solo espera a que el proceso padre termine.
    let Ok(h) = (unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, parent) }) else { return };
    let raw = h.0 as isize;
    std::thread::spawn(move || {
        let h = HANDLE(raw as *mut _);
        // SAFETY: ver arriba.
        unsafe {
            WaitForSingleObject(h, INFINITE);
            let _ = CloseHandle(h);
        }
        std::process::exit(0);
    });

    extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        // SAFETY: procedimiento de ventana estándar.
        unsafe {
            if msg == WM_DESTROY {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
    }
    // SAFETY: registro y bucle de mensajes Win32 normales en este hilo.
    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: w!("HorizonGameStub"), ..Default::default() };
        RegisterClassW(&class);
        let title = std::env::current_exe().ok().and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned())).unwrap_or_default();
        let title: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("HorizonGameStub"),
            windows::core::PCWSTR(title.as_ptr()),
            WS_POPUP,
            -32000,
            -32000,
            1,
            1,
            None,
            None,
            None,
            None,
        ) else {
            return;
        };
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Carpeta de las copias, con la ruta que Discord espera (p. ej. `…\games\<id>\win64\juego.exe`).
fn stub_path(id: &str, exe: &str) -> Option<PathBuf> {
    let mut p = data_dir().join("games").join(id);
    for part in exe.split(['/', '\\']).filter(|s| !s.is_empty()) {
        // Nada de «..» ni rutas absolutas: el nombre viene de internet.
        if part == ".." || part == "." || part.contains(':') {
            return None;
        }
        p.push(part);
    }
    Some(p)
}

/// Deja en su sitio la copia de Horizon con el nombre del juego. Primero como enlace (no ocupa
/// espacio); si no se puede, como copia normal.
fn prepare_stub(path: &Path) -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    // Siempre la versión actual de Horizon (la de antes puede no saber hacer de copia).
    let _ = std::fs::remove_file(path);
    if std::fs::hard_link(&me, path).is_ok() {
        return Ok(());
    }
    std::fs::copy(&me, path).map(|_| ()).map_err(|e| e.to_string())
}

fn start_stub(path: &Path, args: &str) -> std::io::Result<Child> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut cmd = Command::new(path);
    cmd.arg(STUB_ARG).arg(std::process::id().to_string());
    if !args.is_empty() {
        cmd.raw_arg(args);
    }
    if let Some(dir) = path.parent() {
        cmd.current_dir(dir);
    }
    cmd.creation_flags(CREATE_NO_WINDOW).spawn()
}

/// El ejecutable de un juego por su ID, de la lista de Discord (bajándola si hace falta).
fn exe_for(id: &str) -> Result<(String, String), String> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    let list = rt.block_on(catalog())?;
    let e = list.iter().find(|e| e.id == id).ok_or(tr!("Este juego no está en la lista de juegos que Discord detecta: usa el modo «Solo en el perfil».").to_string())?;
    if e.exe.is_empty() {
        return Err(tr!("Discord no detecta este juego en Windows: usa el modo «Solo en el perfil».").into());
    }
    Ok((e.exe.clone(), e.args.clone()))
}

// ------------------------------------------------------------------------- Hilo

fn apply(client: &mut DiscordIpcClient, show_elapsed: bool, started: i64) -> Result<(), String> {
    let mut act = activity::Activity::new();
    if show_elapsed {
        act = act.timestamps(activity::Timestamps::new().start(started));
    }
    client.set_activity(act).map_err(|e| e.to_string())
}

/// Lo que está en marcha ahora mismo.
enum Running {
    None,
    /// (ID del juego, conexión, desde cuándo).
    Presence(String, DiscordIpcClient, i64),
    /// (ID del juego, la copia).
    Stub(String, Child),
}

impl Running {
    fn key(&self) -> Option<(GameMode, &str)> {
        match self {
            Running::None => None,
            Running::Presence(id, ..) => Some((GameMode::Presence, id)),
            Running::Stub(id, _) => Some((GameMode::Detected, id)),
        }
    }

    fn stop(&mut self) {
        match std::mem::replace(self, Running::None) {
            Running::None => {}
            Running::Presence(_, mut c, _) => {
                let _ = c.clear_activity();
                let _ = c.close();
            }
            Running::Stub(_, mut child) => {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

pub fn spawn(shared: SharedRef) {
    std::thread::Builder::new()
        .name("fake-game".into())
        .spawn(move || {
            let mut running = Running::None;
            let mut applied: Option<bool> = None;
            let mut last_apply = Instant::now();
            // El ejecutable ya resuelto de cada juego (para no leer la lista cada vez).
            let mut exes: std::collections::HashMap<String, Result<(String, String), String>> = Default::default();
            let set_status = |s: ServiceStatus, err: String, exe: String| {
                let mut rt = shared.rt();
                if rt.game != s || rt.game_error != err || rt.game_exe != exe {
                    rt.game = s;
                    rt.game_error = err;
                    rt.game_exe = exe;
                    drop(rt);
                    shared.repaint();
                }
            };
            loop {
                if shared.quit_requested.load(Ordering::Relaxed) {
                    running.stop();
                    return;
                }
                let cfg = shared.cfg().game.clone();
                let id = cfg.game.as_ref().map(|g| g.id.trim().to_string()).filter(|id| looks_like_id(id));
                let Some(id) = id.filter(|_| cfg.enabled) else {
                    running.stop();
                    applied = None;
                    set_status(ServiceStatus::Off, String::new(), String::new());
                    std::thread::sleep(Duration::from_millis(500));
                    continue;
                };
                if running.key().is_some_and(|(m, rid)| m != cfg.mode || rid != id) {
                    running.stop();
                    applied = None;
                }

                match cfg.mode {
                    GameMode::Detected => {
                        if let Running::Stub(_, child) = &mut running {
                            match child.try_wait() {
                                Ok(None) => {
                                    std::thread::sleep(Duration::from_millis(500));
                                    continue;
                                }
                                // Se cerró (alguien lo terminó): se vuelve a abrir.
                                _ => running = Running::None,
                            }
                        }
                        set_status(ServiceStatus::Connecting, String::new(), String::new());
                        let found = exes.entry(id.clone()).or_insert_with(|| exe_for(&id)).clone();
                        // Un fallo de red no se queda guardado: se reintenta.
                        if found.is_err() {
                            exes.remove(&id);
                        }
                        let started = found.and_then(|(exe, args)| {
                            let path = stub_path(&id, &exe).ok_or(tr!("Nombre de ejecutable no válido").to_string())?;
                            prepare_stub(&path)?;
                            let child = start_stub(&path, &args).map_err(|e| e.to_string())?;
                            Ok((exe, child))
                        });
                        match started {
                            Ok((exe, child)) => {
                                shared.log(format!("Juego simulado: abierto {exe}"));
                                running = Running::Stub(id, child);
                                let name = exe.rsplit('/').next().unwrap_or(&exe).to_string();
                                set_status(ServiceStatus::On, String::new(), name);
                            }
                            Err(e) => {
                                set_status(ServiceStatus::Error, e, String::new());
                                std::thread::sleep(Duration::from_secs(5));
                            }
                        }
                    }
                    GameMode::Presence => {
                        if matches!(running, Running::None) {
                            set_status(ServiceStatus::Connecting, String::new(), String::new());
                            match DiscordIpcClient::new(&id).map_err(|e| e.to_string()).and_then(|mut c| {
                                c.connect().map_err(|e| e.to_string())?;
                                Ok(c)
                            }) {
                                Ok(c) => running = Running::Presence(id.clone(), c, chrono::Utc::now().timestamp()),
                                Err(e) => {
                                    set_status(ServiceStatus::Error, tr!("¿Discord abierto? {}", e), String::new());
                                    std::thread::sleep(Duration::from_secs(5));
                                    continue;
                                }
                            }
                        }
                        // Reaplicar cada minuto sirve para notar que Discord se cerró y reconectar.
                        if last_apply.elapsed() > Duration::from_secs(60) {
                            applied = None;
                        }
                        if applied != Some(cfg.show_elapsed) {
                            last_apply = Instant::now();
                            let Running::Presence(_, c, started) = &mut running else { continue };
                            match apply(c, cfg.show_elapsed, *started) {
                                Ok(()) => {
                                    applied = Some(cfg.show_elapsed);
                                    set_status(ServiceStatus::On, String::new(), String::new());
                                }
                                Err(e) => {
                                    running = Running::None;
                                    applied = None;
                                    set_status(ServiceStatus::Error, e, String::new());
                                    std::thread::sleep(Duration::from_secs(3));
                                    continue;
                                }
                            }
                        }
                        std::thread::sleep(Duration::from_millis(500));
                    }
                }
            }
        })
        .expect("game thread");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(name: &str, aliases: &[&str]) -> Entry {
        Entry { id: "1".into(), name: name.into(), icon: String::new(), aliases: aliases.iter().map(|s| s.to_string()).collect(), exe: String::new(), args: String::new() }
    }

    #[test]
    fn search_ranks_prefix_first() {
        let list = vec![e("Super Minecraft Mod", &[]), e("Minecraft Dungeons", &[]), e("Minecraft", &[]), e("Fortnite", &["FN"]), e("Other", &["Minecraft Legends"])];
        let names: Vec<&str> = search(&list, "minec", 10).iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Minecraft", "Minecraft Dungeons", "Other", "Super Minecraft Mod"]);
        assert_eq!(search(&list, "fn", 10)[0].name, "Fortnite");
        assert!(search(&list, "m", 10).is_empty());
    }

    #[test]
    fn picks_the_game_exe() {
        let app = serde_json::json!({ "executables": [
            { "os": "win32", "name": "garenalol/gamedata/lol.exe", "is_launcher": false },
            { "os": "win32", "name": "league of legends.exe", "is_launcher": false },
            { "os": "win32", "name": "leagueclientux.exe", "is_launcher": true },
            { "os": "darwin", "name": "league of legends", "is_launcher": false },
        ]});
        assert_eq!(best_exe(&app), Some(("league of legends.exe".into(), String::new())));
        let mc = serde_json::json!({ "executables": [
            { "os": "win32", "name": ">javaw.exe", "arguments": "net.minecraft.client.main.Main" },
            { "os": "win32", "name": "content/minecraft.exe" },
        ]});
        assert_eq!(best_exe(&mc), Some(("content/minecraft.exe".into(), String::new())));
        assert_eq!(best_exe(&serde_json::json!({ "executables": [{ "os": "darwin", "name": "x" }] })), None);
    }

    #[test]
    fn stub_path_stays_inside() {
        assert!(stub_path("1", "win64/game.exe").unwrap().ends_with("games\\1\\win64\\game.exe"));
        assert!(stub_path("1", "../../evil.exe").is_none());
        assert!(stub_path("1", "c:/windows/evil.exe").is_none());
    }

    /// Red real: `HZ_DATA_DIR=<carpeta> cargo test -- --ignored catalog_and_lookup --nocapture`.
    #[test]
    #[ignore]
    fn catalog_and_lookup() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let t = Instant::now();
        let list = rt.block_on(catalog()).expect("catalog");
        println!("lista: {} juegos en {:?}", list.len(), t.elapsed());
        for q in ["minecraft", "valorant", "league of legends", "fortnite"] {
            let hits: Vec<String> = search(&list, q, 1).iter().map(|e| format!("{} ({}) exe {:?} {:?}", e.name, e.id, e.exe, e.args)).collect();
            println!("{q}: {hits:?}");
        }
        let id = search(&list, "minecraft", 1)[0].id.clone();
        let g = rt.block_on(lookup(&id)).expect("lookup");
        println!("lookup {id}: {} icono {:?}", g.name, g.icon_url());
        assert!(rt.block_on(lookup("12345678901234567")).is_err());
    }
}
