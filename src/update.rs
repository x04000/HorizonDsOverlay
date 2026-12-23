//! Actualizaciones. Horizon lee `version.txt` del repositorio de GitHub (primera línea: la
//! versión publicada; opcionalmente `sha256 <huella>` del instalador). Si hay una más nueva lo
//! avisa, y con «Actualizar ahora» descarga el instalador de la última Release, comprueba su
//! huella, lo abre en modo actualización y se cierra para que pueda escribir encima.
//!
//! Una copia que no está instalada con el instalador (compilada a mano, por ejemplo) no se
//! sobrescribe: el botón abre la página de descargas.

use crate::state::{SharedRef, ToastKind};
use crate::tr;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

pub const VERSION_URL: &str = "https://raw.githubusercontent.com/x04000/HorizonDsOverlay/main/version.txt";
pub const SETUP_URL: &str = "https://github.com/x04000/HorizonDsOverlay/releases/latest/download/HorizonDsOverlay-Setup.exe";
pub const RELEASES_URL: &str = "https://github.com/x04000/HorizonDsOverlay/releases/latest";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Cada cuánto se vuelve a mirar con Horizon abierto.
const EVERY: Duration = Duration::from_secs(6 * 3600);
/// Primera comprobación, un poco después de abrir (para no competir con el arranque).
const FIRST_AFTER: Duration = Duration::from_secs(8);

#[derive(Clone, Debug, Default, PartialEq)]
pub enum UpdateState {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available {
        version: String,
        sha256: Option<String>,
    },
    /// Descargando el instalador (0 a 1).
    Downloading(f32),
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UpdateReq {
    Check,
    Install,
}

/// Lo que dice `version.txt`.
#[derive(Debug, PartialEq)]
pub struct Published {
    pub version: String,
    pub sha256: Option<String>,
}

/// Primera línea útil: la versión (con o sin «v»). Una línea `sha256 <hex>` o `sha256=<hex>`
/// da la huella del instalador. Las líneas que empiezan por `#` son comentarios.
pub fn parse_published(text: &str) -> Option<Published> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
    let version = lines.next()?.trim_start_matches(['v', 'V']).to_string();
    parse_version(&version)?;
    let sha256 = lines
        .filter_map(|l| l.strip_prefix("sha256"))
        .map(|rest| rest.trim_start_matches(['=', ':', ' ', '\t']).trim().to_ascii_lowercase())
        .find(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()));
    Some(Published { version, sha256 })
}

/// «1.2.3» → (1, 2, 3); también «1.2» y «1».
pub fn parse_version(v: &str) -> Option<(u32, u32, u32)> {
    let mut parts = v.trim().split(['.', '-', '+']).map(|p| p.parse::<u32>());
    let major = parts.next()?.ok()?;
    let minor = parts.next().and_then(|p| p.ok()).unwrap_or(0);
    let patch = parts.next().and_then(|p| p.ok()).unwrap_or(0);
    Some((major, minor, patch))
}

pub fn is_newer(published: &str, current: &str) -> bool {
    match (parse_version(published), parse_version(current)) {
        (Some(p), Some(c)) => p > c,
        _ => false,
    }
}

/// Esta copia es la que instaló el instalador (la de «Aplicaciones instaladas»).
pub fn installed_here() -> bool {
    let Some(loc) = installed_location() else { return false };
    let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) else { return false };
    let norm = |p: &std::path::Path| p.display().to_string().trim_end_matches('\\').to_lowercase();
    norm(&loc) == norm(&dir)
}

fn installed_location() -> Option<PathBuf> {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let mut buf = vec![0u16; 1024];
    let mut len = (buf.len() * 2) as u32;
    let key = HSTRING::from("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\HorizonDsOverlay");
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, &key, &HSTRING::from("InstallLocation"), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut len)) };
    if r != ERROR_SUCCESS {
        return None;
    }
    let n = (len as usize / 2).saturating_sub(1);
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..n]))).filter(|p| !p.as_os_str().is_empty())
}

fn sha256_hex(data: &[u8]) -> Option<String> {
    use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
    let mut out = [0u8; 32];
    let status = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) };
    status.is_ok().then(|| out.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn spawn(shared: SharedRef) {
    std::thread::Builder::new()
        .name("update".into())
        .spawn(move || {
            let started = Instant::now();
            let mut last_check: Option<Instant> = None;
            loop {
                if shared.quit_requested.load(Ordering::Relaxed) {
                    return;
                }
                let req = shared.rt().update_req.take();
                let auto = shared.cfg().check_updates;
                let due = match last_check {
                    None => started.elapsed() >= FIRST_AFTER,
                    Some(t) => t.elapsed() >= EVERY,
                };
                match req {
                    Some(UpdateReq::Install) => install(&shared),
                    Some(UpdateReq::Check) => {
                        check(&shared, true);
                        last_check = Some(Instant::now());
                    }
                    None if auto && due => {
                        check(&shared, false);
                        last_check = Some(Instant::now());
                    }
                    None => {}
                }
                std::thread::sleep(Duration::from_millis(400));
            }
        })
        .expect("hilo de actualizaciones");
}

fn set(shared: &SharedRef, state: UpdateState) {
    shared.rt().update = state;
    shared.repaint();
}

fn runtime() -> Option<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread().enable_all().build().ok()
}

fn check(shared: &SharedRef, by_hand: bool) {
    set(shared, UpdateState::Checking);
    let Some(rt) = runtime() else { return };
    let res: Result<Published, String> = rt.block_on(async {
        let resp = crate::bot::http_client().get(VERSION_URL).header("Cache-Control", "no-cache").send().await.map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(tr!("el servidor respondió {}", resp.status().as_u16()));
        }
        let text = resp.text().await.map_err(|e| e.to_string())?;
        parse_published(&text).ok_or_else(|| tr!("version.txt no tiene un número de versión").to_string())
    });
    match res {
        Ok(p) if is_newer(&p.version, VERSION) => {
            let was_known = matches!(&shared.rt().update, UpdateState::Available { version, .. } if *version == p.version);
            shared.log(format!("Actualización disponible: {}", p.version));
            if !was_known && !by_hand {
                shared.toast(ToastKind::Info, tr!("Hay una versión nueva de Horizon: {}", p.version));
            }
            set(shared, UpdateState::Available { version: p.version, sha256: p.sha256 });
        }
        Ok(_) => set(shared, UpdateState::UpToDate),
        Err(e) => {
            shared.log(format!("No se pudo buscar actualizaciones: {e}"));
            set(shared, UpdateState::Failed(e));
        }
    }
}

fn install(shared: &SharedRef) {
    let UpdateState::Available { version, sha256 } = shared.rt().update.clone() else { return };
    if !installed_here() {
        crate::win::open_url(RELEASES_URL);
        return;
    }
    set(shared, UpdateState::Downloading(0.0));
    let path = std::env::temp_dir().join(format!("HorizonDsOverlay-Setup-{version}.exe"));
    let Some(rt) = runtime() else { return };
    let res: Result<Vec<u8>, String> = rt.block_on(async {
        // El instalador pesa unos 20 MB: más margen que el cliente normal.
        let client = reqwest::Client::builder()
            .user_agent(concat!("HorizonDsOverlay/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(300))
            .build()
            .map_err(|e| e.to_string())?;
        let mut resp = client.get(SETUP_URL).send().await.map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(tr!("el servidor respondió {}", resp.status().as_u16()));
        }
        let total = resp.content_length().unwrap_or(0) as f32;
        let mut data = Vec::with_capacity(total as usize);
        let mut shown = 0.0f32;
        while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
            data.extend_from_slice(&chunk);
            if total > 0.0 {
                let p = data.len() as f32 / total;
                if p - shown >= 0.01 {
                    shown = p;
                    set(shared, UpdateState::Downloading(p.min(1.0)));
                }
            }
        }
        Ok(data)
    });
    let back = UpdateState::Available { version: version.clone(), sha256: sha256.clone() };
    let data = match res {
        Ok(d) => d,
        Err(e) => {
            shared.log(format!("No se pudo descargar la actualización: {e}"));
            set(shared, UpdateState::Failed(e));
            return;
        }
    };
    if let Some(want) = &sha256 {
        if sha256_hex(&data).as_deref() != Some(want.as_str()) {
            shared.log("La huella del instalador descargado no coincide con version.txt");
            set(shared, UpdateState::Failed(tr!("El instalador descargado no coincide con su huella SHA-256: no se ha abierto.").to_string()));
            return;
        }
    }
    if let Err(e) = std::fs::write(&path, &data) {
        set(shared, UpdateState::Failed(e.to_string()));
        return;
    }
    let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.display().to_string())).unwrap_or_default();
    let spawned = std::process::Command::new(&path)
        .args(["--update", "--pid", &std::process::id().to_string(), "--lang", crate::i18n::current().code(), "--dir", &dir])
        .spawn();
    match spawned {
        Ok(_) => {
            shared.log(format!("Actualizando a {version}: se abre el instalador y Horizon se cierra"));
            shared.quit_requested.store(true, Ordering::Relaxed);
            shared.repaint();
        }
        Err(e) => {
            set(shared, back);
            shared.toast(ToastKind::Info, tr!("No se pudo abrir el instalador: {}", e));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_version_file() {
        let h = "a".repeat(64);
        assert_eq!(parse_published("1.2.0\n"), Some(Published { version: "1.2.0".into(), sha256: None }));
        assert_eq!(parse_published(&format!("# Horizon\nv1.3\nsha256 {h}\n")), Some(Published { version: "1.3".into(), sha256: Some(h.clone()) }));
        assert_eq!(parse_published(&format!("2.0.1\r\nsha256={}\r\n", h.to_uppercase())).unwrap().sha256, Some(h));
        assert_eq!(parse_published("hola"), None);
        assert_eq!(parse_published(""), None);
    }

    #[test]
    fn compares_versions() {
        assert!(is_newer("1.0.1", "1.0.0"));
        assert!(is_newer("1.10", "1.9.9"));
        assert!(is_newer("2", "1.99.0"));
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(!is_newer("0.9.9", "1.0.0"));
        assert!(!is_newer("basura", "1.0.0"));
    }

    #[test]
    fn hashes_like_sha256() {
        assert_eq!(sha256_hex(b"abc").unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
