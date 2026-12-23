//! Lo que el instalador pide a Windows: registro, accesos directos, carpetas y diálogos.

use std::path::{Path, PathBuf};
use windows::core::{w, Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::{RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD, REG_SZ, RRF_RT_REG_SZ};
use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Programs, FileOpenDialog, IFileOpenDialog, IShellLinkW, SHGetKnownFolderPath, ShellExecuteW, ShellLink, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, KF_FLAG_DEFAULT, SIGDN_FILESYSPATH};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SW_SHOWNORMAL};

/// Entrada de «Aplicaciones instaladas» (solo para este usuario).
const UNINSTALL_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\HorizonDsOverlay";
/// Donde Horizon apunta «Iniciar con Windows» (mismo nombre que usa el programa).
const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_NAME: PCWSTR = w!("Horizon dsOverlay");
const RUN_KEY_STR: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_NAME_STR: &str = "Horizon dsOverlay";
const LINK_NAME: &str = "Horizon dsOverlay.lnk";

/// Carpeta de datos de Horizon (ajustes, registro, historial).
pub fn data_dir() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default().join("Horizon dsOverlay")
}

fn known_folder(id: &windows::core::GUID) -> Option<PathBuf> {
    unsafe {
        let p: PWSTR = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

pub fn start_menu_link() -> Option<PathBuf> {
    known_folder(&FOLDERID_Programs).map(|p| p.join(LINK_NAME))
}

pub fn desktop_link() -> Option<PathBuf> {
    known_folder(&FOLDERID_Desktop).map(|p| p.join(LINK_NAME))
}

pub fn make_link(lnk: &Path, target: &Path, dir: &Path, description: &str) -> windows::core::Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(target))?;
        link.SetWorkingDirectory(&HSTRING::from(dir))?;
        link.SetDescription(&HSTRING::from(description))?;
        link.SetIconLocation(&HSTRING::from(target), 0)?;
        let file: IPersistFile = link.cast()?;
        file.Save(&HSTRING::from(lnk), true)
    }
}

fn set_str(name: &str, value: &str) -> Result<(), String> {
    let wide: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    let r = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(UNINSTALL_KEY), &HSTRING::from(name), REG_SZ.0, Some(wide.as_ptr() as *const _), (wide.len() * 2) as u32) };
    if r == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!("{name}: {}", r.0))
    }
}

fn set_dword(name: &str, value: u32) -> Result<(), String> {
    let r = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(UNINSTALL_KEY), &HSTRING::from(name), REG_DWORD.0, Some(&value as *const u32 as *const _), 4) };
    if r == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!("{name}: {}", r.0))
    }
}

fn get_str(name: &str) -> Option<String> {
    read_str(&HSTRING::from(UNINSTALL_KEY), &HSTRING::from(name))
}

fn read_str(key: &HSTRING, name: &HSTRING) -> Option<String> {
    let mut buf = vec![0u16; 1024];
    let mut len = (buf.len() * 2) as u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut len)) };
    if r != ERROR_SUCCESS {
        return None;
    }
    let n = (len as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..n])).filter(|s| !s.is_empty())
}

pub fn installed_dir() -> Option<PathBuf> {
    get_str("InstallLocation").map(PathBuf::from)
}

pub fn installed_version() -> Option<String> {
    get_str("DisplayVersion")
}

pub fn register(dir: &Path, exe: &Path, uninst: &Path, version: &str, author: &str, url: &str, size_kb: u32) -> Result<(), String> {
    set_str("DisplayName", "Horizon dsOverlay")?;
    set_str("DisplayVersion", version)?;
    set_str("Publisher", author)?;
    set_str("DisplayIcon", &exe.display().to_string())?;
    set_str("InstallLocation", &dir.display().to_string())?;
    set_str("UninstallString", &format!("\"{}\" --uninstall", uninst.display()))?;
    set_str("QuietUninstallString", &format!("\"{}\" --uninstall --silent", uninst.display()))?;
    set_str("URLInfoAbout", url)?;
    set_dword("EstimatedSize", size_kb)?;
    set_dword("NoModify", 1)?;
    set_dword("NoRepair", 1)?;
    Ok(())
}

/// Quita la entrada de «Aplicaciones instaladas» y, solo si apunta a esta copia, la de
/// «Iniciar con Windows» (otra copia de Horizon, por ejemplo compilada a mano, conserva la suya).
pub fn unregister(dir: &Path) {
    let run = read_str(&HSTRING::from(RUN_KEY_STR), &HSTRING::from(RUN_NAME_STR));
    let ours = run.is_some_and(|v| v.trim_matches('"').to_lowercase().starts_with(&dir.display().to_string().to_lowercase()));
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(UNINSTALL_KEY));
        if ours {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME);
        }
    }
}

/// Diálogo de Windows para elegir carpeta.
pub fn pick_folder() -> Option<String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dialog.GetOptions().ok()?;
        dialog.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        dialog.Show(None).ok()?;
        let item = dialog.GetResult().ok()?;
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

pub fn open_url(url: &str) {
    unsafe {
        ShellExecuteW(None, w!("open"), &HSTRING::from(url), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

/// Esquinas redondeadas de Windows 11 en la ventana sin marco.
pub fn round_corners(title: &str) -> bool {
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
    unsafe {
        let Ok(hwnd) = FindWindowW(PCWSTR::null(), &HSTRING::from(title)) else { return false };
        if hwnd.0.is_null() {
            return false;
        }
        let pref = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &pref as *const _ as *const _, std::mem::size_of_val(&pref) as u32);
        true
    }
}

/// El desinstalador no puede borrarse mientras se ejecuta: deja a `cmd` borrarlo cuando se
/// cierre, y la carpeta solo si queda vacía (`rmdir` sin `/s`: nunca borra nada ajeno).
pub fn delete_after_exit(dir: &Path) {
    use std::os::windows::process::CommandExt;
    let Ok(me) = std::env::current_exe() else { return };
    let uninst = dir.join(crate::UNINSTALLER);
    if me.canonicalize().ok() != uninst.canonicalize().ok() {
        return;
    }
    let cmd = format!("/c ping 127.0.0.1 -n 3 >nul & del /f /q \"{}\" & rmdir \"{}\"", uninst.display(), dir.display());
    let _ = std::process::Command::new("cmd").raw_arg(cmd).current_dir(std::env::temp_dir()).creation_flags(0x0800_0000).spawn();
}

/// Espera a que se cierre el proceso `pid` (Horizon, al actualizarse), como mucho `timeout`.
pub fn wait_for_exit(pid: u32, timeout: std::time::Duration) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return };
        let _ = WaitForSingleObject(h, timeout.as_millis() as u32);
        let _ = CloseHandle(h);
    }
}
