//! «Hora en el mundo»: la hora de otras zonas con las reglas de Windows (cambios de horario de
//! verano incluidos), sin bases de datos aparte.

use std::sync::OnceLock;
use windows::core::HSTRING;
use windows::Win32::Foundation::{ERROR_SUCCESS, SYSTEMTIME};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
use windows::Win32::System::SystemInformation::GetSystemTime;
use windows::Win32::System::Time::{EnumDynamicTimeZoneInformation, SystemTimeToTzSpecificLocalTimeEx, DYNAMIC_TIME_ZONE_INFORMATION};

/// Una zona horaria de Windows.
pub struct Zone {
    /// Clave de Windows («Tokyo Standard Time»): lo que se guarda en la configuración.
    pub key: String,
    /// Nombre para enseñar («(UTC+09:00) Osaka, Sapporo, Tokio»), en el idioma de Windows.
    pub display: String,
    info: DYNAMIC_TIME_ZONE_INFORMATION,
}

// SAFETY: la estructura solo tiene números y arrays; no hay punteros.
unsafe impl Send for Zone {}
unsafe impl Sync for Zone {}

fn wide(buf: &[u16]) -> String {
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..n])
}

fn display_name(key: &str) -> Option<String> {
    let mut buf = vec![0u16; 256];
    let mut len = (buf.len() * 2) as u32;
    let sub = HSTRING::from(format!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Time Zones\\{key}"));
    let r = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, &sub, &HSTRING::from("Display"), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut len)) };
    (r == ERROR_SUCCESS).then(|| wide(&buf))
}

/// Todas las zonas de Windows, ordenadas por desfase (como en la configuración de Windows).
pub fn zones() -> &'static [Zone] {
    static ZONES: OnceLock<Vec<Zone>> = OnceLock::new();
    ZONES.get_or_init(|| {
        let mut out = Vec::new();
        for i in 0..1000u32 {
            let mut info = DYNAMIC_TIME_ZONE_INFORMATION::default();
            if unsafe { EnumDynamicTimeZoneInformation(i, &mut info) } != ERROR_SUCCESS.0 {
                break;
            }
            let key = wide(&info.TimeZoneKeyName);
            let display = display_name(&key).unwrap_or_else(|| key.clone());
            out.push(Zone { key, display, info });
        }
        // Bias en minutos al oeste de UTC: más negativo = más al este.
        out.sort_by_key(|z| -z.info.Bias);
        out
    })
}

pub fn find(key: &str) -> Option<&'static Zone> {
    zones().iter().find(|z| z.key == key)
}

/// Nombre corto para la etiqueta: la primera ciudad de «(UTC+09:00) Osaka, Sapporo, Tokio».
pub fn short_label(display: &str) -> String {
    let rest = display.split_once(") ").map_or(display, |(_, r)| r);
    rest.split(',').next().unwrap_or(rest).trim().to_string()
}

/// Hora local de la zona ahora mismo: (hora, minuto, días respecto a tu fecha: -1, 0 o +1).
pub fn now_in(zone: &Zone) -> Option<(u16, u16, i32)> {
    let utc: SYSTEMTIME = unsafe { GetSystemTime() };
    let mut there = SYSTEMTIME::default();
    unsafe { SystemTimeToTzSpecificLocalTimeEx(Some(&zone.info), &utc, &mut there) }.ok()?;
    use chrono::Datelike;
    let here = chrono::Local::now().date_naive();
    let that = chrono::NaiveDate::from_ymd_opt(there.wYear as i32, there.wMonth as u32, there.wDay as u32)?;
    let days = (that - here).num_days().clamp(-1, 1) as i32;
    let _ = here.day();
    Some((there.wHour, there.wMinute, days))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_labels() {
        assert_eq!(short_label("(UTC+09:00) Osaka, Sapporo, Tokio"), "Osaka");
        assert_eq!(short_label("(UTC) Tiempo universal coordinado"), "Tiempo universal coordinado");
    }

    #[test]
    fn windows_has_zones_and_utc_matches() {
        let z = zones();
        assert!(z.len() > 50, "solo {} zonas", z.len());
        let utc = find("UTC").expect("zona UTC");
        let (h, m, _) = now_in(utc).expect("hora en UTC");
        let now = chrono::Utc::now();
        use chrono::Timelike;
        assert_eq!((h as u32, m as u32 / 5), (now.hour(), now.minute() / 5));
    }
}
