//! Utilidades Win32: localizar la ventana de Discord, atajos globales, pegado,
//! autoarranque, instancia única y cifrado DPAPI.

use crate::state::{DiscordWin, SharedRef};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use windows::core::{w, BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB};
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Título de la ventana transparente del overlay (la buscamos por él).
pub const HUD_TITLE: PCWSTR = w!("Horizon dsOverlay HUD");

const DISCORD_EXES: [&str; 4] = ["discord.exe", "discordcanary.exe", "discordptb.exe", "discorddevelopment.exe"];

fn process_exe(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        if !ok {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        path.rsplit('\\').next().map(|s| s.to_ascii_lowercase())
    }
}

fn window_pid(hwnd: HWND) -> u32 {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

struct Search {
    best: Option<(HWND, i64)>,
    pid_cache: Vec<(u32, bool)>,
}

unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let s = &mut *(lparam.0 as *mut Search);
    if !IsWindowVisible(hwnd).as_bool() || GetWindowTextLengthW(hwnd) == 0 {
        return TRUE;
    }
    // No filtramos por clase de ventana: Discord ha cambiado de motor (Electron → otro)
    // y la clase cambia; basta con el ejecutable y quedarnos con la ventana más grande.
    let pid = window_pid(hwnd);
    let is_discord = match s.pid_cache.iter().find(|(p, _)| *p == pid) {
        Some((_, d)) => *d,
        None => {
            let d = process_exe(pid).is_some_and(|e| DISCORD_EXES.contains(&e.as_str()));
            s.pid_cache.push((pid, d));
            d
        }
    };
    if is_discord {
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r).is_ok() {
            let area = (r.right - r.left) as i64 * (r.bottom - r.top) as i64;
            if s.best.map_or(true, |(_, a)| area > a) {
                s.best = Some((hwnd, area));
            }
        }
    }
    TRUE
}

pub(crate) fn find_discord_hwnd() -> Option<HWND> {
    let mut s = Search { best: None, pid_cache: Vec::new() };
    unsafe {
        let _ = EnumWindows(Some(enum_cb), LPARAM(&mut s as *mut Search as isize));
    }
    s.best.map(|(h, _)| h)
}

/// ¿Es un proceso de Discord (cualquiera de sus ejecutables)?
pub(crate) fn is_discord_pid(pid: u32) -> bool {
    process_exe(pid).is_some_and(|e| DISCORD_EXES.contains(&e.as_str()))
}

/// Proceso de la ventana principal de Discord (el proceso raíz: el audio sale de él o de sus hijos).
pub(crate) fn discord_pid() -> Option<u32> {
    find_discord_hwnd().map(window_pid).filter(|p| *p != 0)
}

fn describe(hwnd: HWND) -> Option<DiscordWin> {
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() || !IsWindowVisible(hwnd).as_bool() {
            return None;
        }
        let minimized = IsIconic(hwnd).as_bool();
        let mut rc = RECT::default();
        GetClientRect(hwnd, &mut rc).ok()?;
        let mut pt = POINT { x: 0, y: 0 };
        let _ = ClientToScreen(hwnd, &mut pt);
        let fg = GetForegroundWindow();
        let own = std::process::id();
        let focused = fg == hwnd || (!fg.0.is_null() && window_pid(fg) == own);
        let rect = [pt.x, pt.y, rc.right - rc.left, rc.bottom - rc.top];
        // Otra ventana delante (un juego en la otra pantalla no cuenta: no tapa a Discord).
        let covered = !focused && !fg.0.is_null() && window_pid(fg) != window_pid(hwnd) && {
            let mut r = RECT::default();
            GetWindowRect(fg, &mut r).is_ok() && covers_half(rect, [r.left, r.top, r.right - r.left, r.bottom - r.top])
        };
        Some(DiscordWin {
            found: true,
            minimized,
            focused,
            covered,
            rect,
            hwnd: hwnd.0 as isize,
        })
    }
}

/// ¿`over` tapa al menos la mitad del área de `base`? (rectángulos x, y, ancho, alto)
fn covers_half(base: [i32; 4], over: [i32; 4]) -> bool {
    let w = (base[0] + base[2]).min(over[0] + over[2]) - base[0].max(over[0]);
    let h = (base[1] + base[3]).min(over[1] + over[3]) - base[1].max(over[1]);
    w > 0 && h > 0 && (w as i64 * h as i64) * 2 >= base[2] as i64 * base[3] as i64
}

fn window_title(hwnd: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// Color de fondo de la zona de contenido: el más repetido en una columna pegada al borde
/// izquierdo del chat, donde nunca hay texto.
fn sample_bg(main: [i32; 4]) -> Option<[u8; 3]> {
    let col = [main[0] + 3, main[1], 1, main[3]];
    let img = crate::uia::grab(col)?;
    let mut counts: Vec<([u8; 3], u32)> = Vec::new();
    for y in (main[1] + 60..main[1] + main[3] - 60).step_by(23) {
        let Some(p) = crate::uia::pixel(&img, col[0], y) else { continue };
        match counts.iter_mut().find(|(c, _)| *c == p) {
            Some(e) => e.1 += 1,
            None => counts.push((p, 1)),
        }
    }
    counts.into_iter().max_by_key(|e| e.1).map(|e| e.0)
}

fn hud_hwnd() -> Option<HWND> {
    unsafe { FindWindowW(PCWSTR::null(), HUD_TITLE).ok().filter(|h| !h.0.is_null()) }
}

fn is_topmost(h: HWND) -> bool {
    unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 }
}

/// Coloca el overlay justo encima de Discord en el orden de ventanas (sin «siempre
/// encima»): así se ve aunque Discord no tenga el foco, pero cualquier ventana que pongas
/// delante de Discord también queda delante del overlay. Sin Discord a la vista, el
/// overlay pasa a «siempre encima» para que los avisos se vean.
fn place_hud(hud: HWND, discord: Option<HWND>) {
    const FLAGS: SET_WINDOW_POS_FLAGS = SET_WINDOW_POS_FLAGS(SWP_NOMOVE.0 | SWP_NOSIZE.0 | SWP_NOACTIVATE.0 | SWP_NOOWNERZORDER.0);
    unsafe {
        let Some(d) = discord else {
            if !is_topmost(hud) {
                let _ = SetWindowPos(hud, Some(HWND_TOPMOST), 0, 0, 0, 0, FLAGS);
            }
            return;
        };
        let above = GetWindow(d, GW_HWNDPREV).unwrap_or_default();
        if above == hud {
            return;
        }
        if is_topmost(hud) {
            let _ = SetWindowPos(hud, Some(HWND_NOTOPMOST), 0, 0, 0, 0, FLAGS);
        }
        // Debajo de la ventana que tenga Discord encima; si es «siempre encima» (barra de
        // tareas…) o no hay ninguna, Discord está arriba del todo y vamos a la cima normal.
        let after = if above.0.is_null() || is_topmost(above) { HWND_TOP } else { above };
        let _ = SetWindowPos(hud, Some(after), 0, 0, 0, 0, FLAGS);
    }
}

/// Hilo que sigue la ventana de Discord. Solo pide repintado cuando algo cambia.
pub fn spawn_tracker(shared: SharedRef) {
    std::thread::Builder::new()
        .name("discord-tracker".into())
        .spawn(move || {
            let mut cached: Option<HWND> = None;
            let mut last_search = Instant::now() - Duration::from_secs(10);
            let mut prev_lbutton = false;
            let mut prev_rbutton = false;
            let mut hud: Option<HWND> = None;
            let mut last_other_fg: Option<HWND> = None;
            let own_pid = std::process::id();
            let mut last_title = String::new();
            // Solo depuración: HZ_NAV_DEMO lanza una transición de prueba cada 5 s.
            let demo = cfg!(debug_assertions) && std::env::var_os("HZ_NAV_DEMO").is_some();
            let mut last_demo = Instant::now();
            // Servidor de la barra bajo el cursor (para la tarjeta de voz al pasar el ratón).
            let mut rail_hover: Option<u64> = None;
            let mut notch_hover = false;
            loop {
                if demo && last_demo.elapsed() > Duration::from_secs(5) {
                    last_demo = Instant::now();
                    let bg = shared.rt().adorn.main.and_then(sample_bg);
                    shared.rt().nav = Some(crate::state::NavEvent { at: Instant::now(), channel: "#demo".into(), server: "Horizon".into(), bg });
                    shared.repaint();
                }
                // ¿Cursor encima de algo clicable del overlay? Entonces dejamos de ser click-through.
                {
                    let mut pt = POINT::default();
                    let _ = unsafe { GetCursorPos(&mut pt) };
                    let alt = key_down(VK_MENU);
                    let alt_changed = shared.alt_down.swap(alt, Ordering::Relaxed) != alt;
                    let (hot, moved, rail) = {
                        let mut rt = shared.rt();
                        let moved = rt.cursor != [pt.x, pt.y];
                        rt.cursor = [pt.x, pt.y];
                        let rail = rt.adorn.rail_at([pt.x, pt.y]).map(|r| r.1);
                        (rt.hot_rects.iter().any(|r| pt.x >= r[0] && pt.y >= r[1] && pt.x < r[0] + r[2] && pt.y < r[1] + r[3]), moved, rail)
                    };
                    let rail_changed = std::mem::replace(&mut rail_hover, rail) != rail;
                    let in_notch = shared.rt().notch_rect.is_some_and(|r| pt.x >= r[0] && pt.y >= r[1] && pt.x < r[0] + r[2] && pt.y < r[1] + r[3]);
                    let notch_changed = std::mem::replace(&mut notch_hover, in_notch) != in_notch;
                    // Con la estela del ratón, cada movimiento dentro de Discord se pinta.
                    let trail = moved && shared.cfg().overlay.look.cursor_trail != crate::config::CursorTrail::Off && {
                        let d = shared.rt().discord;
                        let [x, y, w, h] = d.rect;
                        d.found && pt.x >= x && pt.y >= y && pt.x < x + w && pt.y < y + h
                    };
                    if shared.hot_hover.swap(hot, Ordering::Relaxed) != hot || alt_changed || (alt && moved) || rail_changed || trail || notch_changed {
                        shared.repaint();
                    }
                    let lb = key_down(VK_LBUTTON);
                    if lb && !prev_lbutton && !hot {
                        shared.outside_click.store(true, Ordering::Relaxed);
                        // Efecto de onda: solo dentro de Discord y con animaciones.
                        let d = shared.rt().discord;
                        let [x, y, w, h] = d.rect;
                        let inside = d.found && pt.x >= x && pt.y >= y && pt.x < x + w && pt.y < y + h;
                        if inside && shared.cfg().overlay.look.ripple && crate::theme::motion() {
                            let mut rt = shared.rt();
                            rt.ripples.retain(|r| r.1.elapsed() < Duration::from_millis(600));
                            rt.ripples.push(([pt.x, pt.y], Instant::now()));
                        }
                        shared.repaint();
                    }
                    // Al soltar un clic dentro de Discord casi siempre cambia algo: leer ya.
                    if !lb && prev_lbutton {
                        let d = shared.rt().discord;
                        let [x, y, w, h] = d.rect;
                        if d.found && pt.x >= x && pt.y >= y && pt.x < x + w && pt.y < y + h {
                            shared.uia(crate::uia::UiaReq::Wake);
                        }
                    }
                    prev_lbutton = lb;
                    // Clic derecho dentro de Discord: puede ser en alguien de tu llamada
                    // (tarjeta «Volumen hasta 1000 %» junto al menú de Discord).
                    let rb = key_down(VK_RBUTTON);
                    if rb && !prev_rbutton && !hot {
                        let d = shared.rt().discord;
                        let [x, y, w, h] = d.rect;
                        if d.found && pt.x >= x && pt.y >= y && pt.x < x + w && pt.y < y + h && shared.cfg().boost.enabled {
                            shared.rt().right_click = Some([pt.x, pt.y]);
                            shared.repaint();
                        }
                    }
                    prev_rbutton = rb;
                }
                // Un clic en una marca no debe dejar el foco en el overlay: se devuelve a
                // la ventana que lo tenía (salvo en modo edición, donde sí lo queremos).
                unsafe {
                    let fg = GetForegroundWindow();
                    if !fg.0.is_null() {
                        if window_pid(fg) != own_pid {
                            last_other_fg = Some(fg);
                        } else if Some(fg) == hud && !shared.interactive.load(Ordering::Relaxed) {
                            if let Some(prev) = last_other_fg.filter(|h| IsWindow(Some(*h)).as_bool()) {
                                let _ = SetForegroundWindow(prev);
                            }
                        }
                    }
                }
                if shared.quit_requested.load(Ordering::Relaxed) {
                    return;
                }
                let mut info = cached.and_then(describe);
                if info.is_none() && last_search.elapsed() > Duration::from_millis(1500) {
                    last_search = Instant::now();
                    cached = find_discord_hwnd();
                    info = cached.and_then(describe);
                }
                let info = info.unwrap_or_default();
                // Cambio de canal o de servidor: Discord cambia el título de su ventana en el
                // mismo instante, mucho antes de que se pueda releer su interfaz.
                if let Some(h) = cached.filter(|_| info.found) {
                    let title = window_title(h);
                    if title != last_title {
                        let prev = std::mem::replace(&mut last_title, title.clone());
                        let now = crate::state::NavEvent::parse_title(&title);
                        {
                            let mut rt = shared.rt();
                            rt.place = now.clone();
                            rt.unread = crate::state::NavEvent::unread(&title);
                        }
                        shared.repaint();
                        if !prev.is_empty() && now.is_some() && now != crate::state::NavEvent::parse_title(&prev) {
                            let (channel, server) = now.unwrap_or_default();
                            let bg = shared.rt().adorn.main.and_then(sample_bg);
                            shared.rt().nav = Some(crate::state::NavEvent { at: Instant::now(), channel, server, bg });
                            shared.uia(crate::uia::UiaReq::Wake);
                            shared.repaint();
                        }
                    }
                }
                if hud.is_none_or(|h| unsafe { !IsWindow(Some(h)).as_bool() }) {
                    hud = hud_hwnd();
                }
                // Cursor propio: solo con el ratón encima de Discord (o de lo que Horizon pinta
                // sobre él), no encima de otra ventana que lo tape.
                {
                    let want = shared.cfg().overlay.look.cursor.clone();
                    let over = want.enabled
                        && info.found
                        && !info.minimized
                        && cached.is_some_and(|d| unsafe {
                            let mut pt = POINT::default();
                            let _ = GetCursorPos(&mut pt);
                            let root = GetAncestor(WindowFromPoint(pt), GA_ROOT);
                            root == d || hud == Some(root)
                        });
                    crate::cursor::set(over.then_some(&want));
                }
                if let Some(h) = hud {
                    let strip = shared.strip_mode.load(Ordering::Relaxed);
                    let visible = info.found && !info.minimized && !strip;
                    place_hud(h, cached.filter(|_| visible));
                }
                let changed = {
                    let mut rt = shared.rt();
                    let changed = rt.discord != info;
                    rt.discord = info;
                    changed
                };
                if changed {
                    shared.repaint();
                }
                // Con Discord delante se sigue a ~60 Hz (mover la ventana, cambiar de canal);
                // detrás basta con menos.
                let tick = match (info.found, info.focused) {
                    (true, true) => 16,
                    (true, false) => 33,
                    _ => 400,
                };
                std::thread::sleep(Duration::from_millis(tick));
            }
        })
        .expect("tracker thread");
}

fn key_down(vk: VIRTUAL_KEY) -> bool {
    unsafe { (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0 }
}

/// Atajos globales: Ctrl+Shift+O (modo interactivo), Ctrl+Shift+H (ocultar overlay),
/// Ctrl+Shift+P (abrir panel).
pub fn spawn_hotkeys(shared: SharedRef) {
    std::thread::Builder::new()
        .name("hotkeys".into())
        .spawn(move || {
            let keys = [VIRTUAL_KEY(b'O' as u16), VIRTUAL_KEY(b'H' as u16), VIRTUAL_KEY(b'P' as u16)];
            let mut prev = [false; 3];
            loop {
                if shared.quit_requested.load(Ordering::Relaxed) {
                    return;
                }
                let mods = key_down(VK_CONTROL) && key_down(VK_SHIFT);
                for (i, k) in keys.iter().enumerate() {
                    let down = mods && key_down(*k);
                    if down && !prev[i] {
                        match i {
                            0 => {
                                shared.interactive.fetch_xor(true, Ordering::Relaxed);
                                shared.overlay_hidden.store(false, Ordering::Relaxed);
                            }
                            1 => {
                                shared.overlay_hidden.fetch_xor(true, Ordering::Relaxed);
                                shared.interactive.store(false, Ordering::Relaxed);
                            }
                            _ => shared.panel_requested.store(true, Ordering::Relaxed),
                        }
                        shared.repaint();
                    }
                    prev[i] = down;
                }
                std::thread::sleep(Duration::from_millis(30));
            }
        })
        .expect("hotkey thread");
}

fn key_input(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Copia el texto, enfoca Discord y pulsa Ctrl+V. No envía el mensaje: eso lo decides tú.
pub fn paste_into_discord(hwnd: isize, text: String) {
    std::thread::spawn(move || {
        if arboard::Clipboard::new().and_then(|mut c| c.set_text(text)).is_err() {
            return;
        }
        unsafe {
            let h = HWND(hwnd as *mut _);
            let _ = SetForegroundWindow(h);
            std::thread::sleep(Duration::from_millis(120));
            let v = VIRTUAL_KEY(b'V' as u16);
            let inputs = [
                key_input(VK_CONTROL, false),
                key_input(v, false),
                key_input(v, true),
                key_input(VK_CONTROL, true),
            ];
            SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        }
    });
}

/// Franja superior central de la pantalla principal, solo para los avisos
/// cuando Discord no está a la vista (así no cubrimos toda la pantalla).
pub fn toast_strip() -> [i32; 4] {
    let w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let strip = 560.min(w);
    [(w - strip) / 2, 0, strip, 520]
}

/// winit marca la ventana como WS_EX_LAYERED al activar el click-through, pero no fija su
/// opacidad, y Windows no pinta una ventana layered sin atributos. Lo arreglamos aquí.
/// Devuelve true si hubo que aplicar el arreglo.
pub fn ensure_layered_visible(title: PCWSTR) -> bool {
    unsafe {
        let Ok(hwnd) = FindWindowW(PCWSTR::null(), title) else { return false };
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if ex & WS_EX_LAYERED.0 == 0 {
            return false;
        }
        let mut alpha = 0u8;
        let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
        let _ = GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut flags));
        if flags.0 & LWA_ALPHA.0 != 0 && alpha == 255 {
            return false;
        }
        SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA).is_ok()
    }
}

/// Activa o quita WS_EX_NOACTIVATE en la ventana del overlay (winit lo pisa al cambiar
/// el click-through, así que lo comprobamos en cada frame: es una llamada muy barata).
pub fn set_noactivate(title: PCWSTR, on: bool) {
    unsafe {
        let Ok(hwnd) = FindWindowW(PCWSTR::null(), title) else { return };
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let want = if on { ex | WS_EX_NOACTIVATE.0 } else { ex & !WS_EX_NOACTIVATE.0 };
        if want != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, want as isize);
        }
    }
}

/// Ventana sin la barra de Windows: le devuelve las esquinas redondeadas de Windows 11 y la
/// sombra (un borde de 1 px del marco de DWM dentro de la ventana basta para que la dibuje).
/// Devuelve false si la ventana aún no existe.
pub fn style_frameless(title: &str) -> bool {
    use windows::Win32::Graphics::Dwm::{DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
    use windows::Win32::UI::Controls::MARGINS;
    let wide: Vec<u16> = title.encode_utf16().chain([0]).collect();
    unsafe {
        let Ok(hwnd) = FindWindowW(PCWSTR::null(), PCWSTR(wide.as_ptr())) else { return false };
        if hwnd.0.is_null() {
            return false;
        }
        let pref = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &pref as *const _ as *const _, std::mem::size_of_val(&pref) as u32);
        let _ = DwmExtendFrameIntoClientArea(hwnd, &MARGINS { cxLeftWidth: 0, cxRightWidth: 0, cyTopHeight: 1, cyBottomHeight: 0 });
    }
    true
}

pub fn focus_window(hwnd: isize) {
    unsafe {
        let _ = SetForegroundWindow(HWND(hwnd as *mut _));
    }
}

pub fn beep() {
    unsafe {
        let _ = MessageBeep(MB_ICONASTERISK);
    }
}

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_NAME: PCWSTR = w!("Horizon dsOverlay");
const OLD_RUN_NAME: PCWSTR = w!("DiscordOverlay");

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    unsafe {
        // La entrada de la versión anterior apunta a un ejecutable que ya no existe.
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, OLD_RUN_NAME);
        let res = if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let value = format!("\"{}\"", exe.display());
            let wide: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                RUN_NAME,
                REG_SZ.0,
                Some(wide.as_ptr() as *const _),
                (wide.len() * 2) as u32,
            )
        } else {
            let r = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME);
            if r == ERROR_FILE_NOT_FOUND {
                ERROR_SUCCESS
            } else {
                r
            }
        };
        if res == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(tr!("Error de registro {}", res.0))
        }
    }
}

/// Devuelve false si ya hay otra instancia en marcha.
/// Espera (como mucho `timeout`) a que termine el proceso `pid`.
pub fn wait_for_exit(pid: u32, timeout: std::time::Duration) {
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(h, timeout.as_millis() as u32);
            let _ = CloseHandle(h);
        }
    }
}

pub fn single_instance() -> bool {
    unsafe {
        match CreateMutexW(None, true, w!("Local\\HorizonDsOverlay.SingleInstance")) {
            // El handle se queda abierto a propósito hasta que termine el proceso.
            Ok(_) => GetLastError() != ERROR_ALREADY_EXISTS,
            Err(_) => true,
        }
    }
}

pub fn dpapi_protect(data: &[u8]) -> Option<Vec<u8>> {
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        CryptProtectData(&input, PCWSTR::null(), None, None, None, 0, &mut out).ok()?;
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(out.pbData as *mut _)));
        Some(v)
    }
}

pub fn dpapi_unprotect(data: &[u8]) -> Option<Vec<u8>> {
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        CryptUnprotectData(&input, None, None, None, None, 0, &mut out).ok()?;
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(out.pbData as *mut _)));
        Some(v)
    }
}

/// Respeta «Mostrar animaciones en Windows» (Configuración → Accesibilidad → Efectos visuales).
pub fn animations_enabled() -> bool {
    let mut on = BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut BOOL as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    on.as_bool()
}

pub fn open_folder(path: &std::path::Path) {
    let _ = std::process::Command::new("explorer").arg(path).spawn();
}

/// Diálogo «Abrir» de Windows para elegir una imagen. Bloquea hasta que se cierra: llámalo
/// desde un hilo propio, no desde el de la interfaz.
pub fn pick_image() -> Option<String> {
    use windows::Win32::UI::Controls::Dialogs::*;
    let mut buf = [0u16; 1024];
    let filter: Vec<u16> = "Imágenes (PNG, GIF, APNG)\0*.png;*.gif;*.apng\0".encode_utf16().chain([0]).collect();
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        lpstrTitle: w!("Icono para el botón de inicio de Discord"),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    unsafe { GetOpenFileNameW(&mut ofn) }.as_bool().then(|| {
        let n = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..n])
    })
}

/// Elige un cursor de Windows (`.cur` o `.ani`).
pub fn pick_cursor() -> Option<String> {
    use windows::Win32::UI::Controls::Dialogs::*;
    let mut buf = [0u16; 1024];
    let filter: Vec<u16> = "Cursores (CUR, ANI)\0*.cur;*.ani\0".encode_utf16().chain([0]).collect();
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        lpstrTitle: w!("Cursor para Discord"),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    unsafe { GetOpenFileNameW(&mut ofn) }.as_bool().then(|| {
        let n = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..n])
    })
}

pub fn open_url(url: &str) {
    let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
}

#[cfg(test)]
mod tests {
    use super::covers_half;

    #[test]
    fn a_window_on_the_other_screen_does_not_cover_discord() {
        let discord = [-1920, 179, 1920, 1064];
        // Juego a pantalla completa en la pantalla principal: no se tocan.
        assert!(!covers_half(discord, [0, 0, 2560, 1440]));
        // Una ventana pequeña encima de Discord: tapa menos de la mitad.
        assert!(!covers_half(discord, [-1500, 400, 600, 400]));
        // Una ventana maximizada en la misma pantalla.
        assert!(covers_half(discord, [-1928, 172, 1936, 1080]));
    }
}
