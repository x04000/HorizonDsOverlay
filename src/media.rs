//! Lo que suena en Windows (Spotify, el navegador, el reproductor...), por los controles de
//! medios del sistema: los mismos que salen junto al volumen de Windows. Título, artista,
//! portada y progreso, y pausar o cambiar de canción cuando lo pides. Solo se consulta
//! mientras la isla lo enseña (`Shared::media_wanted`).

use crate::state::SharedRef;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager as Manager, GlobalSystemMediaTransportControlsSessionMediaProperties as Props,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};

/// Lado de la portada guardada, en píxeles.
pub const ART: usize = 96;

#[derive(Clone, Debug)]
pub struct Media {
    pub title: String,
    pub artist: String,
    /// Aplicación que suena («Spotify.exe», «Chrome»...).
    pub app: String,
    pub playing: bool,
    /// (posición en s en el momento `at`, duración en s), si la aplicación las da.
    pub pos: Option<(f64, f64, Instant)>,
    /// Portada cuadrada (ART × ART, RGBA) y un número que cambia con cada portada nueva.
    pub art: Option<Arc<Vec<u8>>>,
    pub art_id: u64,
}

impl Media {
    /// Posición y duración ahora mismo (segundos).
    pub fn position(&self) -> Option<(f64, f64)> {
        let (p, d, at) = self.pos?;
        let now = if self.playing { p + at.elapsed().as_secs_f64() } else { p };
        Some((now.clamp(0.0, d), d))
    }

    /// Nombre corto de la aplicación: «Spotify.exe» → «Spotify».
    pub fn app_name(&self) -> String {
        // Las conocidas por su nombre (los navegadores a veces dan un identificador interno).
        let low = self.app.to_lowercase();
        for (k, name) in [("spotify", "Spotify"), ("msedge", "Edge"), ("chrome", "Chrome"), ("firefox", "Firefox"), ("brave", "Brave"), ("opera", "Opera"), ("vivaldi", "Vivaldi"), ("zunemusic", "Media Player"), ("vlc", "VLC")] {
            if low.contains(k) {
                return name.into();
            }
        }
        let a = self.app.rsplit('\\').next().unwrap_or(&self.app);
        // «Paquete!App»: lo de después del «!» suele ser genérico; entonces vale el paquete.
        let a = match a.split_once('!') {
            Some((pkg, app)) if app.eq_ignore_ascii_case("app") => pkg,
            Some((_, app)) => app,
            None => a,
        };
        let a = a.trim_end_matches(".exe").trim_end_matches(".EXE");
        let a = a.rsplit('.').next().unwrap_or(a);
        let a = a.split('_').next().unwrap_or(a);
        // Un código sin minúsculas (p. ej. «OHKYLKZ56AX4…») no es un nombre: mejor nada.
        if a.len() > 12 && !a.chars().any(|c| c.is_lowercase()) {
            return String::new();
        }
        let mut c = a.chars();
        c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Cmd {
    Toggle,
    Next,
    Prev,
}

static TX: OnceLock<Mutex<Sender<Cmd>>> = OnceLock::new();

/// Pausar, seguir o cambiar de canción (se hace en el hilo de los medios).
pub fn command(cmd: Cmd) {
    if let Some(tx) = TX.get() {
        let _ = tx.lock().unwrap_or_else(|e| e.into_inner()).send(cmd);
    }
}

pub fn spawn(shared: SharedRef) {
    let (tx, rx) = channel::<Cmd>();
    let _ = TX.set(Mutex::new(tx));
    let _ = std::thread::Builder::new().name("media".into()).spawn(move || {
        unsafe {
            let _ = windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED);
        }
        let mut mgr: Option<Manager> = None;
        let mut key = String::new();
        let mut art: Option<Arc<Vec<u8>>> = None;
        let mut art_id = 0u64;
        let mut art_tries = 0u8;
        loop {
            if shared.quit_requested.load(Ordering::Relaxed) {
                return;
            }
            let wanted = shared.media_wanted.load(Ordering::Relaxed);
            let wait = if wanted { Duration::from_millis(700) } else { Duration::from_secs(1) };
            // Una orden pendiente se atiende al momento (y se vuelve a leer en seguida).
            let cmd = rx.recv_timeout(wait).ok();
            if !wanted && cmd.is_none() {
                if shared.rt().media.is_some() {
                    shared.rt().media = None;
                }
                continue;
            }
            if mgr.is_none() {
                mgr = Manager::RequestAsync().and_then(|op| op.get()).ok();
            }
            let Some(m) = &mgr else { continue };
            if let Some(cmd) = cmd {
                if let Ok(s) = m.GetCurrentSession() {
                    let op = match cmd {
                        Cmd::Toggle => s.TryTogglePlayPauseAsync(),
                        Cmd::Next => s.TrySkipNextAsync(),
                        Cmd::Prev => s.TrySkipPreviousAsync(),
                    };
                    let _ = op.and_then(|o| o.get());
                }
                std::thread::sleep(Duration::from_millis(150));
            }
            let info = read(m, &mut key, &mut art, &mut art_id, &mut art_tries);
            let changed = {
                let mut rt = shared.rt();
                let changed = differs(rt.media.as_ref(), info.as_ref());
                rt.media = info;
                changed
            };
            if changed {
                shared.repaint();
            }
        }
    });
}

/// ¿Ha cambiado algo que se vea? (la posición solo si salta, p. ej. al buscar en la canción).
fn differs(a: Option<&Media>, b: Option<&Media>) -> bool {
    match (a, b) {
        (None, None) => false,
        (Some(a), Some(b)) => {
            a.title != b.title
                || a.artist != b.artist
                || a.playing != b.playing
                || a.art_id != b.art_id
                || match (a.position(), b.position()) {
                    (Some(x), Some(y)) => (x.0 - y.0).abs() > 1.5 || (x.1 - y.1).abs() > 0.5,
                    (x, y) => x.is_some() != y.is_some(),
                }
        }
        _ => true,
    }
}

fn read(m: &Manager, key: &mut String, art: &mut Option<Arc<Vec<u8>>>, art_id: &mut u64, tries: &mut u8) -> Option<Media> {
    let s = m.GetCurrentSession().ok()?;
    let props = s.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let title = props.Title().map(|t| t.to_string()).unwrap_or_default();
    if title.trim().is_empty() {
        return None;
    }
    let artist = props.Artist().map(|t| t.to_string()).unwrap_or_default();
    let app = s.SourceAppUserModelId().map(|t| t.to_string()).unwrap_or_default();
    let playing = s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|st| st == Status::Playing);
    let pos = s.GetTimelineProperties().ok().and_then(|tl| {
        let p = tl.Position().ok()?.Duration as f64 / 1e7;
        let start = tl.StartTime().ok()?.Duration as f64 / 1e7;
        let end = tl.EndTime().ok()?.Duration as f64 / 1e7;
        let dur = end - start;
        if dur <= 1.0 {
            return None;
        }
        // La aplicación dice dónde iba en su última actualización: se suma lo que ha pasado.
        let upd = tl.LastUpdatedTime().ok()?.UniversalTime;
        let now = (chrono::Utc::now().timestamp_millis() + 11_644_473_600_000) * 10_000;
        let age = if playing && upd > 0 { ((now - upd) as f64 / 1e7).clamp(0.0, dur) } else { 0.0 };
        Some(((p - start + age).clamp(0.0, dur), dur, Instant::now()))
    });
    // Portada: al cambiar de canción (y unos reintentos, porque algunas la dan tarde).
    let k = format!("{app}\n{title}\n{artist}");
    if *key != k {
        *key = k;
        *art = None;
        *tries = 0;
    }
    if art.is_none() && *tries < 4 {
        *tries += 1;
        if let Some(px) = thumbnail(&props) {
            *art = Some(Arc::new(px));
            *art_id += 1;
        }
    }
    Some(Media { title, artist, app, playing, pos, art: art.clone(), art_id: *art_id })
}

/// Portada recortada al cuadrado del centro y escalada a ART × ART.
fn thumbnail(props: &Props) -> Option<Vec<u8>> {
    use windows::Graphics::Imaging::*;
    let stream = props.Thumbnail().ok()?.OpenReadAsync().ok()?.get().ok()?;
    let dec = BitmapDecoder::CreateAsync(&stream).ok()?.get().ok()?;
    let (w, h) = (dec.PixelWidth().ok()?, dec.PixelHeight().ok()?);
    if w == 0 || h == 0 {
        return None;
    }
    let side = ART as u32;
    let min = w.min(h) as f64;
    let (sw, sh) = (((w as f64) * side as f64 / min).round() as u32, ((h as f64) * side as f64 / min).round() as u32);
    let t = BitmapTransform::new().ok()?;
    t.SetScaledWidth(sw).ok()?;
    t.SetScaledHeight(sh).ok()?;
    t.SetInterpolationMode(BitmapInterpolationMode::Fant).ok()?;
    t.SetBounds(BitmapBounds { X: (sw - side.min(sw)) / 2, Y: (sh - side.min(sh)) / 2, Width: side.min(sw), Height: side.min(sh) }).ok()?;
    let data = dec
        .GetPixelDataTransformedAsync(BitmapPixelFormat::Rgba8, BitmapAlphaMode::Straight, &t, ExifOrientationMode::RespectExifOrientation, ColorManagementMode::DoNotColorManage)
        .ok()?
        .get()
        .ok()?;
    let px = data.DetachPixelData().ok()?.to_vec();
    (px.len() == ART * ART * 4).then_some(px)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_names_are_short() {
        let m = |app: &str| Media { title: String::new(), artist: String::new(), app: app.into(), playing: false, pos: None, art: None, art_id: 0 };
        assert_eq!(m("Spotify.exe").app_name(), "Spotify");
        assert_eq!(m("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic").app_name(), "Media Player");
        assert_eq!(m("MSEdge").app_name(), "Edge");
        assert_eq!(m("OHKYLKZ56AX4GJKMRAS3ZZ772Y").app_name(), "");
        assert_eq!(m("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App").app_name(), "AppleMusicWin");
        assert_eq!(m("chrome").app_name(), "Chrome");
    }

    /// Lee lo que suena ahora en este PC. Solo enseña la forma de los datos, no el contenido.
    #[test]
    #[ignore]
    fn reads_what_is_playing() {
        unsafe {
            let _ = windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED);
        }
        let m = Manager::RequestAsync().unwrap().get().unwrap();
        let (mut k, mut a, mut id, mut t) = (String::new(), None, 0, 0);
        match read(&m, &mut k, &mut a, &mut id, &mut t) {
            None => println!("nada sonando"),
            Some(x) => println!(
                "título {} letras · artista {} letras · app {} · sonando {} · posición {:?} · portada {}",
                x.title.chars().count(),
                x.artist.chars().count(),
                x.app_name(),
                x.playing,
                x.position().map(|(p, d)| (p.round(), d.round())),
                x.art.as_ref().map_or(0, |a| a.len())
            ),
        }
    }
}
