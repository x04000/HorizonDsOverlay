//! Cursor propio dentro de Discord (archivos `.cur` o `.ani`, los que se descargan por
//! internet).
//!
//! Windows no deja cambiar el cursor de una ventana de otro programa desde fuera. Lo que sí
//! se puede es cambiar el cursor del sistema: se cambia solo mientras el ratón está encima de
//! Discord y, al salir, Windows vuelve a cargar tu esquema de cursores tal cual estaba
//! (`SPI_SETCURSORS`). Discord no se toca. Si Horizon se cerrara de golpe con el cursor
//! cambiado, un archivo marcador hace que se devuelva al volver a abrirlo.

use crate::config::CustomCursor;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use windows::core::PCWSTR;
use windows::Win32::UI::WindowsAndMessaging::*;

static APPLIED: AtomicBool = AtomicBool::new(false);
/// Archivos aplicados ahora mismo (para volver a aplicar si cambian).
static CURRENT: Mutex<Option<CustomCursor>> = Mutex::new(None);

fn marker() -> std::path::PathBuf {
    crate::config::data_dir().join("cursor-aplicado")
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Cada archivo con el cursor del sistema que sustituye.
fn roles(c: &CustomCursor) -> [(&str, SYSTEM_CURSOR_ID); 3] {
    [(c.normal.as_str(), OCR_NORMAL), (c.link.as_str(), OCR_HAND), (c.text.as_str(), OCR_IBEAM)]
}

pub fn has_any(c: &CustomCursor) -> bool {
    roles(c).iter().any(|(p, _)| !p.is_empty())
}

/// Pone o quita los cursores propios: `want` es la configuración si el ratón está encima de
/// Discord con el cursor propio activado.
pub fn set(want: Option<&CustomCursor>) {
    let mut cur = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
    match want.filter(|c| c.enabled && has_any(c)) {
        Some(c) => {
            if cur.as_ref() == Some(c) && APPLIED.load(Ordering::Relaxed) {
                return;
            }
            // Cambió un archivo: primero se vuelve al esquema normal (si no, un rol que ya no
            // tiene archivo se quedaría con el anterior).
            if APPLIED.load(Ordering::Relaxed) {
                reload_scheme();
            }
            let _ = std::fs::write(marker(), b"1");
            for (path, id) in roles(c) {
                if path.is_empty() {
                    continue;
                }
                let w = wide(path);
                unsafe {
                    // SetSystemCursor se queda con el cursor (lo destruye él).
                    if let Ok(h) = LoadCursorFromFileW(PCWSTR(w.as_ptr())) {
                        let _ = SetSystemCursor(h, id);
                    }
                }
            }
            APPLIED.store(true, Ordering::Relaxed);
            *cur = Some(c.clone());
        }
        None => {
            if APPLIED.swap(false, Ordering::Relaxed) {
                reload_scheme();
            }
            *cur = None;
        }
    }
}

/// Devuelve los cursores de tu esquema de Windows (al salir de Discord y al cerrar Horizon).
pub fn restore() {
    if APPLIED.swap(false, Ordering::Relaxed) {
        reload_scheme();
    }
}

/// Al arrancar: si la vez anterior Horizon se cerró con el cursor cambiado, se devuelve.
pub fn cleanup_at_start() {
    if marker().exists() {
        reload_scheme();
    }
}

fn reload_scheme() {
    unsafe {
        let _ = SystemParametersInfoW(SPI_SETCURSORS, 0, None, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    let _ = std::fs::remove_file(marker());
}

/// Copia el archivo elegido a la carpeta de Horizon (así sigue funcionando aunque muevas o
/// borres el original). Devuelve la ruta de la copia.
pub fn import(src: &str, role: &str) -> Result<String, String> {
    let ext = std::path::Path::new(src).extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).unwrap_or_default();
    if ext != "cur" && ext != "ani" {
        return Err(crate::tr!("Solo cursores de Windows (.cur o .ani).").into());
    }
    // Que Windows lo pueda abrir como cursor antes de guardarlo.
    let w = wide(src);
    let h = unsafe { LoadCursorFromFileW(PCWSTR(w.as_ptr())) }.map_err(|_| crate::tr!("Windows no reconoce ese archivo como cursor.").to_string())?;
    unsafe {
        let _ = DestroyCursor(h);
    }
    let dir = crate::config::data_dir().join("cursors");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // Un nombre nuevo cada vez: si no, Windows podría seguir usando la versión anterior.
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let dst = dir.join(format!("{role}-{stamp}.{ext}"));
    std::fs::copy(src, &dst).map_err(|e| e.to_string())?;
    // Las copias anteriores de este mismo rol sobran.
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with(&format!("{role}-")) && e.path() != dst {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    Ok(dst.to_string_lossy().to_string())
}

/// Imagen RGBA del cursor (primer fotograma si es animado), para la vista previa del panel.
/// Se pinta sobre negro y sobre blanco y de la diferencia sale la transparencia: así valen
/// también los cursores antiguos sin canal alfa.
pub fn preview(path: &str) -> Option<([usize; 2], Vec<u8>)> {
    let w = wide(path);
    unsafe {
        let h = LoadCursorFromFileW(PCWSTR(w.as_ptr())).ok()?;
        let out = render(HICON(h.0));
        let _ = DestroyCursor(h);
        out
    }
}

/// Dibuja un cursor o icono y lo devuelve en RGBA, recortado a lo que tiene dibujo.
fn render(h: HICON) -> Option<([usize; 2], Vec<u8>)> {
    use windows::Win32::Graphics::Gdi::*;
    const S: i32 = 96;
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: S, biHeight: -S, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let mut shots: Vec<Vec<u8>> = Vec::new();
        for bg in [0u8, 255u8] {
            let mut bits = std::ptr::null_mut();
            let Ok(bmp) = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else { break };
            let old = SelectObject(dc, bmp.into());
            std::ptr::write_bytes(bits as *mut u8, bg, (S * S * 4) as usize);
            let _ = DrawIconEx(dc, 0, 0, h, 0, 0, 0, None, DI_NORMAL);
            shots.push(std::slice::from_raw_parts(bits as *const u8, (S * S * 4) as usize).to_vec());
            SelectObject(dc, old);
            let _ = DeleteObject(bmp.into());
        }
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        let [black, white] = <[Vec<u8>; 2]>::try_from(shots).ok()?;
        let mut rgba = vec![0u8; (S * S * 4) as usize];
        let (mut maxx, mut maxy) = (0usize, 0usize);
        for i in 0..(S * S) as usize {
            let (b, wh) = (&black[i * 4..i * 4 + 3], &white[i * 4..i * 4 + 3]);
            let a = 255 - (0..3).map(|k| wh[k] as i32 - b[k] as i32).max().unwrap_or(255).clamp(0, 255);
            if a > 0 {
                for k in 0..3 {
                    // BGR → RGB, sin premultiplicar.
                    rgba[i * 4 + 2 - k] = ((b[k] as i32 * 255) / a).min(255) as u8;
                }
                rgba[i * 4 + 3] = a as u8;
                maxx = maxx.max(i % S as usize);
                maxy = maxy.max(i / S as usize);
            }
        }
        if maxx == 0 && maxy == 0 {
            return None;
        }
        // Recortado a lo que tiene dibujo (desde la esquina, donde está la punta).
        let (cw, ch) = (maxx + 1, maxy + 1);
        let mut out = Vec::with_capacity(cw * ch * 4);
        for y in 0..ch {
            out.extend_from_slice(&rgba[y * S as usize * 4..(y * S as usize + cw) * 4]);
        }
        Some(([cw, ch], out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lo que se ve de la flecha del sistema ahora mismo (cuántos píxeles tiene dibujo).
    fn arrow_ink() -> usize {
        let h = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap();
        render(HICON(h.0)).map_or(0, |(_, px)| px.chunks(4).filter(|p| p[3] > 0).count())
    }

    /// Cambia de verdad la flecha del sistema un instante y comprueba que vuelve igual.
    /// Ejecutar con HZ_DATA_DIR apuntando a una carpeta de pruebas.
    #[test]
    #[ignore]
    fn system_cursor_swaps_and_comes_back() {
        let before = arrow_ink();
        let c = CustomCursor { enabled: true, normal: r"C:\Windows\Cursors\aero_arrow_xl.cur".into(), ..Default::default() };
        set(Some(&c));
        let during = arrow_ink();
        assert!(marker().exists());
        set(None);
        let after = arrow_ink();
        println!("flecha: antes {before} px, con el propio {during} px, después {after} px");
        assert_ne!(before, during);
        assert_eq!(before, after);
        assert!(!marker().exists());
    }

    /// Ejecutar con HZ_DATA_DIR apuntando a una carpeta de pruebas.
    #[test]
    #[ignore]
    fn only_real_cursors_are_imported() {
        let p = import(r"C:\Windows\Cursors\aero_working.ani", "text").unwrap();
        assert!(std::path::Path::new(&p).is_file() && p.ends_with(".ani"));
        assert!(preview(&p).is_some());
        assert!(import(r"C:\Windows\win.ini", "text").is_err());
        let fake = crate::config::data_dir().join("falso.cur");
        std::fs::write(&fake, b"no soy un cursor").unwrap();
        assert!(import(&fake.to_string_lossy(), "text").is_err());
        let _ = std::fs::remove_file(fake);
    }
}
