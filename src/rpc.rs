//! Rich Presence personalizado a través del IPC local de Discord (como CustomRPC).

use crate::config::RpcCfg;
use crate::state::{ServiceStatus, SharedRef};
use discord_rich_presence::{activity, DiscordIpc, DiscordIpcClient};
use std::sync::atomic::Ordering;
use std::time::Duration;

fn valid_url(u: &str) -> bool {
    u.starts_with("https://") || u.starts_with("http://")
}

fn apply(client: &mut DiscordIpcClient, cfg: &RpcCfg, started: i64) -> Result<(), String> {
    let mut act = activity::Activity::new();
    if !cfg.details.trim().is_empty() {
        act = act.details(&cfg.details);
    }
    if !cfg.state.trim().is_empty() {
        act = act.state(&cfg.state);
    }
    let mut assets = activity::Assets::new();
    let mut has_assets = false;
    if !cfg.large_image.trim().is_empty() {
        assets = assets.large_image(&cfg.large_image);
        has_assets = true;
        if !cfg.large_text.trim().is_empty() {
            assets = assets.large_text(&cfg.large_text);
        }
    }
    if !cfg.small_image.trim().is_empty() {
        assets = assets.small_image(&cfg.small_image);
        has_assets = true;
        if !cfg.small_text.trim().is_empty() {
            assets = assets.small_text(&cfg.small_text);
        }
    }
    if has_assets {
        act = act.assets(assets);
    }
    let buttons: Vec<activity::Button> = [&cfg.button1, &cfg.button2]
        .into_iter()
        .filter(|(l, u)| !l.trim().is_empty() && valid_url(u.trim()))
        .map(|(l, u)| activity::Button::new(l, u.trim()))
        .collect();
    if !buttons.is_empty() {
        act = act.buttons(buttons);
    }
    if cfg.show_elapsed {
        act = act.timestamps(activity::Timestamps::new().start(started));
    }
    client.set_activity(act).map_err(|e| e.to_string())
}

pub fn spawn(shared: SharedRef) {
    std::thread::Builder::new()
        .name("rich-presence".into())
        .spawn(move || {
            let mut client: Option<(String, DiscordIpcClient)> = None;
            let mut applied: Option<RpcCfg> = None;
            let mut started = 0i64;
            // Discord limita SET_ACTIVITY (~5 cada 20 s): esperamos a que dejes de escribir.
            let mut pending: Option<(RpcCfg, std::time::Instant)> = None;
            // Reaplicamos cada minuto: así detectamos si Discord se cerró y reconectamos.
            let mut last_apply = std::time::Instant::now();
            let set_status = |s: ServiceStatus, err: String| {
                let mut rt = shared.rt();
                if rt.rpc != s || rt.rpc_error != err {
                    rt.rpc = s;
                    rt.rpc_error = err;
                    drop(rt);
                    shared.repaint();
                }
            };
            loop {
                if shared.quit_requested.load(Ordering::Relaxed) {
                    if let Some((_, mut c)) = client.take() {
                        let _ = c.clear_activity();
                        let _ = c.close();
                    }
                    return;
                }
                let cfg = shared.cfg().rpc.clone();
                let id = shared.cfg().app.client_id.trim().to_string();
                let want = cfg.enabled && !id.is_empty() && id.chars().all(|c| c.is_ascii_digit());

                if !want {
                    if let Some((_, mut c)) = client.take() {
                        let _ = c.clear_activity();
                        let _ = c.close();
                    }
                    applied = None;
                    let err = if cfg.enabled { tr!("Configura tu aplicación en «Aplicación de Discord»").to_string() } else { String::new() };
                    set_status(if cfg.enabled { ServiceStatus::Error } else { ServiceStatus::Off }, err);
                    std::thread::sleep(Duration::from_millis(700));
                    continue;
                }

                if client.as_ref().is_some_and(|(cid, _)| *cid != id) {
                    if let Some((_, mut c)) = client.take() {
                        let _ = c.close();
                    }
                }
                if client.is_none() {
                    set_status(ServiceStatus::Connecting, String::new());
                    match DiscordIpcClient::new(&id).map_err(|e| e.to_string()).and_then(|mut c| {
                        c.connect().map_err(|e| e.to_string())?;
                        Ok(c)
                    }) {
                        Ok(c) => {
                            client = Some((id.clone(), c));
                            applied = None;
                            if started == 0 {
                                started = chrono::Utc::now().timestamp();
                            }
                        }
                        Err(e) => {
                            set_status(ServiceStatus::Error, tr!("¿Discord abierto? {}", e));
                            std::thread::sleep(Duration::from_secs(5));
                            continue;
                        }
                    }
                }

                if last_apply.elapsed() > Duration::from_secs(60) {
                    applied = None;
                }
                if applied.as_ref() != Some(&cfg) && applied.is_some() {
                    match &pending {
                        Some((p, at)) if *p == cfg && at.elapsed() >= Duration::from_millis(1500) => {}
                        Some((p, _)) if *p == cfg => {
                            std::thread::sleep(Duration::from_millis(300));
                            continue;
                        }
                        _ => {
                            pending = Some((cfg.clone(), std::time::Instant::now()));
                            std::thread::sleep(Duration::from_millis(300));
                            continue;
                        }
                    }
                }
                if applied.as_ref() != Some(&cfg) {
                    pending = None;
                    last_apply = std::time::Instant::now();
                    let (_, c) = client.as_mut().expect("client");
                    match apply(c, &cfg, started) {
                        Ok(()) => {
                            applied = Some(cfg);
                            set_status(ServiceStatus::On, String::new());
                        }
                        Err(e) => {
                            client = None;
                            set_status(ServiceStatus::Error, e);
                            std::thread::sleep(Duration::from_secs(3));
                            continue;
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(700));
            }
        })
        .expect("rpc thread");
}
