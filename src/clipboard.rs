//! Vigila el portapapeles y reescribe enlaces para que Discord los incruste bien
//! (FxTwitter, ddinstagram…) y quita parámetros de rastreo (estilo ClearURLs).

use crate::config::ClipboardCfg;
use crate::state::{SharedRef, ToastKind};
use std::sync::atomic::Ordering;
use std::time::Duration;
use url::Url;
use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;

const TRACKERS: &[&str] = &[
    "si", "fbclid", "gclid", "dclid", "msclkid", "igshid", "igsh", "mc_cid", "mc_eid", "ref_src", "ref_url",
    "s", "t", "feature", "pp", "_hsenc", "_hsmi", "yclid", "twclid", "share_id", "utm_id",
];

/// Parámetros que solo son rastreo en ciertos dominios (p. ej. `t` en YouTube es el minuto).
fn is_tracker(host: &str, key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    if k.starts_with("utm_") {
        return true;
    }
    match k.as_str() {
        "t" | "s" => host.ends_with("x.com") || host.ends_with("twitter.com"),
        "feature" | "pp" => host.contains("youtube.com") || host.contains("youtu.be"),
        _ => TRACKERS.contains(&k.as_str()),
    }
}

fn swap_host(u: &mut Url, host: &str) -> bool {
    u.set_host(Some(host)).is_ok()
}

/// Devuelve el enlace corregido si ha cambiado algo.
pub fn fix_url(input: &str, cfg: &ClipboardCfg) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.contains(char::is_whitespace) || !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return None;
    }
    let mut u = Url::parse(trimmed).ok()?;
    let host = u.host_str()?.trim_start_matches("www.").trim_start_matches("m.").to_ascii_lowercase();

    let mut changed = false;
    if cfg.strip_trackers && u.query().is_some() {
        let kept: Vec<(String, String)> =
            u.query_pairs().filter(|(k, _)| !is_tracker(&host, k)).map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
        let before = u.query_pairs().count();
        if kept.len() != before {
            changed = true;
            if kept.is_empty() {
                u.set_query(None);
            } else {
                u.query_pairs_mut().clear().extend_pairs(kept);
            }
        }
    }

    let path = u.path().to_string();
    let rewrite = match host.as_str() {
        "x.com" | "twitter.com" if cfg.twitter && path.contains("/status/") => Some("fixupx.com"),
        "instagram.com" if cfg.instagram && (path.starts_with("/p/") || path.starts_with("/reel")) => {
            Some("ddinstagram.com")
        }
        "tiktok.com" | "vm.tiktok.com" if cfg.tiktok => Some("tnktok.com"),
        "reddit.com" | "old.reddit.com" if cfg.reddit && path.contains("/comments/") => Some("rxddit.com"),
        "bsky.app" if cfg.bluesky && path.contains("/post/") => Some("bskx.app"),
        _ => None,
    };
    if let Some(h) = rewrite {
        changed |= swap_host(&mut u, h);
    }

    changed.then(|| u.to_string())
}

pub fn spawn_watcher(shared: SharedRef) {
    std::thread::Builder::new()
        .name("clipboard".into())
        .spawn(move || {
            let mut clipboard = None;
            let mut last_seq = unsafe { GetClipboardSequenceNumber() };
            loop {
                std::thread::sleep(Duration::from_millis(250));
                if shared.quit_requested.load(Ordering::Relaxed) {
                    return;
                }
                // Leer el número de secuencia es casi gratis; solo abrimos el portapapeles si cambió.
                let seq = unsafe { GetClipboardSequenceNumber() };
                if seq == last_seq {
                    continue;
                }
                last_seq = seq;
                let cfg = shared.cfg().clipboard.clone();
                if !cfg.enabled {
                    continue;
                }
                if clipboard.is_none() {
                    clipboard = arboard::Clipboard::new().ok();
                }
                let Some(cb) = clipboard.as_mut() else { continue };
                let Ok(text) = cb.get_text() else { continue };
                if text.len() > 2048 {
                    continue;
                }
                if let Some(fixed) = fix_url(&text, &cfg) {
                    if cb.set_text(fixed.clone()).is_ok() {
                        last_seq = unsafe { GetClipboardSequenceNumber() };
                        {
                            let mut rt = shared.rt();
                            rt.fixed_links.push_front((text.trim().to_string(), fixed.clone()));
                            rt.fixed_links.truncate(30);
                        }
                        if cfg.notify {
                            shared.toast(ToastKind::Success, tr!("Enlace arreglado: {}", fixed));
                        } else {
                            shared.log(format!("Enlace arreglado: {fixed}"));
                        }
                    }
                }
            }
        })
        .expect("clipboard thread");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> ClipboardCfg {
        ClipboardCfg { tiktok: true, reddit: true, bluesky: true, ..Default::default() }
    }

    #[test]
    fn twitter_status() {
        assert_eq!(
            fix_url("https://x.com/user/status/123?s=20&t=abc", &cfg()).as_deref(),
            Some("https://fixupx.com/user/status/123")
        );
    }

    #[test]
    fn youtube_keeps_timestamp() {
        assert_eq!(
            fix_url("https://youtu.be/abc?si=XYZ&t=42", &cfg()).as_deref(),
            Some("https://youtu.be/abc?t=42")
        );
    }

    #[test]
    fn spotify_si() {
        assert_eq!(
            fix_url("https://open.spotify.com/track/1?si=abc", &cfg()).as_deref(),
            Some("https://open.spotify.com/track/1")
        );
    }

    #[test]
    fn untouched() {
        assert_eq!(fix_url("https://example.com/a?id=3", &cfg()), None);
        assert_eq!(fix_url("hola https://x.com/a/status/1", &cfg()), None);
        assert_eq!(fix_url("https://fixupx.com/a/status/1", &cfg()), None);
    }

    #[test]
    fn reddit_and_instagram() {
        assert_eq!(
            fix_url("https://www.reddit.com/r/rust/comments/abc/x/", &cfg()).as_deref(),
            Some("https://rxddit.com/r/rust/comments/abc/x/")
        );
        assert_eq!(
            fix_url("https://www.instagram.com/reel/abc/?igsh=zz", &cfg()).as_deref(),
            Some("https://ddinstagram.com/reel/abc/")
        );
    }
}
