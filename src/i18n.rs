//! Idiomas del programa.
//!
//! Los textos se escriben en español en el código y ese texto es la clave: `tr!` con el texto
//! devuelve su traducción al idioma activo, y `tr!` con una plantilla y argumentos además
//! rellena los huecos. Las traducciones están en `src/i18n/<código>.txt`, una por línea: el texto en
//! español, un tabulador y la traducción (`\n` para saltos de línea). Lo que falte en una tabla
//! sale en español; el test `every_text_is_translated` impide que falte nada.
//!
//! Huecos: `{}` toma el siguiente argumento y `{0}`, `{1}`… uno concreto (para cuando otro
//! idioma los ordena distinto); admiten precisión y ancho como en `format!` (`{:.1}`, `{:>3}`).
//! `{{` y `}}` son llaves literales.

use std::collections::HashMap;
use std::fmt::{Display, Write};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Es,
    En,
    Pt,
    Fr,
    De,
    It,
    Ja,
    Zh,
    Ko,
    Ru,
}

impl Lang {
    pub const ALL: [Lang; 10] = [Lang::Es, Lang::En, Lang::Pt, Lang::Fr, Lang::De, Lang::It, Lang::Ja, Lang::Zh, Lang::Ko, Lang::Ru];

    /// Código que se guarda en la configuración.
    pub fn code(self) -> &'static str {
        match self {
            Lang::Es => "es",
            Lang::En => "en",
            Lang::Pt => "pt",
            Lang::Fr => "fr",
            Lang::De => "de",
            Lang::It => "it",
            Lang::Ja => "ja",
            Lang::Zh => "zh",
            Lang::Ko => "ko",
            Lang::Ru => "ru",
        }
    }

    /// Nombre del idioma en ese idioma (así lo encuentra quien no entiende el activo).
    pub fn native(self) -> &'static str {
        match self {
            Lang::Es => "Español",
            Lang::En => "English",
            Lang::Pt => "Português",
            Lang::Fr => "Français",
            Lang::De => "Deutsch",
            Lang::It => "Italiano",
            Lang::Ja => "日本語",
            Lang::Zh => "简体中文",
            Lang::Ko => "한국어",
            Lang::Ru => "Русский",
        }
    }

    pub fn from_code(code: &str) -> Option<Lang> {
        Lang::ALL.into_iter().find(|l| l.code() == code)
    }

    fn table(self) -> Option<&'static str> {
        match self {
            Lang::Es => None,
            Lang::En => Some(include_str!("i18n/en.txt")),
            Lang::Pt => Some(include_str!("i18n/pt.txt")),
            Lang::Fr => Some(include_str!("i18n/fr.txt")),
            Lang::De => Some(include_str!("i18n/de.txt")),
            Lang::It => Some(include_str!("i18n/it.txt")),
            Lang::Ja => Some(include_str!("i18n/ja.txt")),
            Lang::Zh => Some(include_str!("i18n/zh.txt")),
            Lang::Ko => Some(include_str!("i18n/ko.txt")),
            Lang::Ru => Some(include_str!("i18n/ru.txt")),
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn current() -> Lang {
    Lang::ALL[CURRENT.load(Ordering::Relaxed) as usize % Lang::ALL.len()]
}

/// Idioma del ajuste: un código, o «auto» (o vacío) para el de Windows.
pub fn set(setting: &str) {
    let lang = Lang::from_code(setting).unwrap_or_else(system);
    CURRENT.store(Lang::ALL.iter().position(|l| *l == lang).unwrap_or(0) as u8, Ordering::Relaxed);
}

/// Idioma de la interfaz de Windows, si es uno de los que hay; si no, inglés.
pub fn system() -> Lang {
    let id = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
    match id & 0x3ff {
        0x0a => Lang::Es,
        0x16 => Lang::Pt,
        0x0c => Lang::Fr,
        0x07 => Lang::De,
        0x10 => Lang::It,
        0x11 => Lang::Ja,
        0x04 => Lang::Zh,
        0x12 => Lang::Ko,
        0x19 => Lang::Ru,
        _ => Lang::En,
    }
}

fn unescape(s: &str) -> String {
    s.replace("\\n", "\n").replace("\\t", "\t")
}

fn parse(src: &'static str) -> HashMap<String, &'static str> {
    src.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.split_once('\t'))
        .map(|(k, v)| {
            let v: &'static str = if v.contains('\\') { Box::leak(unescape(v).into_boxed_str()) } else { v };
            (unescape(k), v)
        })
        .collect()
}

/// La traducción de un texto a un idioma concreto, si está en su tabla.
pub fn lookup(lang: Lang, key: &str) -> Option<&'static str> {
    static TABLES: OnceLock<Vec<HashMap<String, &'static str>>> = OnceLock::new();
    let tables = TABLES.get_or_init(|| Lang::ALL.iter().map(|l| l.table().map(parse).unwrap_or_default()).collect());
    let i = Lang::ALL.iter().position(|l| *l == lang)?;
    tables[i].get(key).copied()
}

/// El texto en un idioma concreto (el mismo si es español o falta).
pub fn text_in(lang: Lang, key: &'static str) -> &'static str {
    match lang {
        Lang::Es => key,
        lang => lookup(lang, key).unwrap_or(key),
    }
}

/// El texto en el idioma activo (o el mismo, en español o si falta).
pub fn tr(key: &'static str) -> &'static str {
    text_in(current(), key)
}

/// Rellena los huecos de una plantilla ya traducida.
pub fn fill(template: &str, args: &[&(dyn Display + Sync)]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut next = 0;
    let mut chars = template.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        match c {
            '{' if chars.peek().map(|p| p.1) == Some('{') => {
                chars.next();
                out.push('{');
            }
            '}' if chars.peek().map(|p| p.1) == Some('}') => {
                chars.next();
                out.push('}');
            }
            '{' => {
                let Some(end) = template[i..].find('}') else {
                    out.push_str(&template[i..]);
                    break;
                };
                let spec = &template[i + 1..i + end];
                while chars.peek().is_some_and(|p| p.0 <= i + end) {
                    chars.next();
                }
                let (idx, fmt) = spec.split_once(':').unwrap_or((spec, ""));
                let arg = if idx.is_empty() {
                    next += 1;
                    args.get(next - 1)
                } else {
                    idx.parse::<usize>().ok().and_then(|n| args.get(n))
                };
                let Some(arg) = arg else { continue };
                write_spec(&mut out, *arg, fmt);
            }
            _ => out.push(c),
        }
    }
    out
}

/// Escribe un argumento con el formato `[<|>|^][ancho][.precisión]`.
fn write_spec(out: &mut String, arg: &(dyn Display + Sync), fmt: &str) {
    let (align, rest) = match fmt.chars().next() {
        Some(a @ ('<' | '>' | '^')) => (Some(a), &fmt[1..]),
        _ => (None, fmt),
    };
    let (width, prec) = rest.split_once('.').map_or((rest, None), |(w, p)| (w, p.parse::<usize>().ok()));
    let width = width.parse::<usize>().unwrap_or(0);
    let _ = match (align, prec) {
        (Some('<'), Some(p)) => write!(out, "{arg:<width$.p$}"),
        (Some('^'), Some(p)) => write!(out, "{arg:^width$.p$}"),
        (Some('>'), Some(p)) => write!(out, "{arg:>width$.p$}"),
        (Some('<'), None) => write!(out, "{arg:<width$}"),
        (Some('^'), None) => write!(out, "{arg:^width$}"),
        (Some(_), None) => write!(out, "{arg:>width$}"),
        (None, Some(p)) => write!(out, "{arg:width$.p$}"),
        (None, None) => write!(out, "{arg:width$}"),
        (Some(_), Some(p)) => write!(out, "{arg:width$.p$}"),
    };
}

/// `tr!(texto)` → `&'static str` traducido; `tr!(plantilla, a, …)` → `String`.
#[macro_export]
macro_rules! tr {
    ($key:literal) => {
        $crate::i18n::tr($key)
    };
    ($key:literal, $($arg:expr),+ $(,)?) => {
        $crate::i18n::fill($crate::i18n::tr($key), &[$(&$arg as &(dyn ::std::fmt::Display + Sync)),+])
    };
}

/// Marca un texto de una constante como clave sin traducirlo: se traduce donde se usa, con
/// `i18n::tr`. Así el test sabe que tiene que estar en las tablas.
#[macro_export]
macro_rules! trk {
    ($key:literal) => {
        $key
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_handles_order_precision_and_braces() {
        assert_eq!(fill("{} de {}", &[&3, &"5"]), "3 de 5");
        assert_eq!(fill("{1} / {0}", &[&"a", &"b"]), "b / a");
        assert_eq!(fill("{:.1} ms {{x}}", &[&2.345]), "2.3 ms {x}");
        assert_eq!(fill("[{:>3}]", &[&7]), "[  7]");
        assert_eq!(fill("sin {}", &[]), "sin ");
    }

    /// Los literales de `tr!` en el código, con `\n` y `\"` como en el archivo de traducción.
    fn keys_in_source() -> Vec<(String, String)> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut keys = Vec::new();
        // También las subcarpetas (p. ej. `src/panel/`).
        let mut files = Vec::new();
        let mut dirs = vec![dir];
        while let Some(d) = dirs.pop() {
            for entry in std::fs::read_dir(d).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    dirs.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    files.push(path);
                }
            }
        }
        for path in files {
            let src = std::fs::read_to_string(&path).unwrap();
            let mut rest = src.as_str();
            while let Some((at, len)) = rest.find("tr!(\"").map(|a| (a, 5)).into_iter().chain(rest.find("trk!(\"").map(|a| (a, 6))).min() {
                // `include_str!("…")` también acaba en «tr!(»: solo cuenta si empieza ahí la macro.
                let macro_start = rest[..at].chars().next_back().is_none_or(|c| !c.is_alphanumeric() && c != '_');
                rest = &rest[at + len..];
                if !macro_start {
                    continue;
                }
                let mut key = String::new();
                let mut chars = rest.chars();
                while let Some(c) = chars.next() {
                    match c {
                        '\\' => match chars.next() {
                            Some('n') => key.push('\n'),
                            Some('t') => key.push('\t'),
                            Some(o) => key.push(o),
                            None => {}
                        },
                        '"' => break,
                        c => key.push(c),
                    }
                }
                keys.push((key, path.file_name().unwrap().to_string_lossy().into_owned()));
            }
        }
        keys
    }

    /// Los textos del código y los de los comandos del bot (que se traducen con las tablas
    /// pero no pasan por `tr!`).
    fn all_keys() -> Vec<(String, String)> {
        let mut keys = keys_in_source();
        keys.extend(crate::bot::command_keys().into_iter().map(|k| (k, "comandos del bot".into())));
        keys
    }

    #[test]
    fn every_text_is_translated() {
        let keys = all_keys();
        assert!(keys.len() > 100, "{} textos", keys.len());
        let holes = |s: &str| s.replace("{{", "").replace("}}", "").matches('{').count();
        let mut missing = Vec::new();
        for lang in Lang::ALL.into_iter().skip(1) {
            for (k, file) in &keys {
                match lookup(lang, k) {
                    None => missing.push(format!("{} · {file} · {k:?}", lang.code())),
                    Some(v) if holes(v) != holes(k) => {
                        missing.push(format!("{} · huecos distintos · {k:?} → {v:?}", lang.code()))
                    }
                    _ => {}
                }
            }
        }
        missing.sort();
        missing.dedup();
        assert!(missing.is_empty(), "{} sin traducir:\n{}", missing.len(), missing.iter().take(40).cloned().collect::<Vec<_>>().join("\n"));
    }

    /// Para traducir a un idioma nuevo: `HZ_I18N_DUMP=<archivo> cargo test dump_keys -- --ignored`
    /// escribe todos los textos, uno por línea y con `\n` escapado, listos para añadir el
    /// tabulador y la traducción.
    #[test]
    #[ignore]
    fn dump_keys() {
        let path = std::env::var("HZ_I18N_DUMP").expect("HZ_I18N_DUMP");
        let mut keys: Vec<String> = all_keys().into_iter().map(|(k, _)| k.replace('\n', "\\n")).collect();
        keys.sort();
        keys.dedup();
        std::fs::write(path, keys.join("\n") + "\n").unwrap();
    }

    #[test]
    fn tables_have_no_leftovers() {
        let keys: std::collections::HashSet<String> = all_keys().into_iter().map(|(k, _)| k).collect();
        for lang in Lang::ALL.into_iter().skip(1) {
            let extra: Vec<String> = parse(lang.table().unwrap()).into_keys().filter(|k| !keys.contains(k)).collect();
            assert!(extra.is_empty(), "{}: {} sobran: {:?}", lang.code(), extra.len(), extra.iter().take(10).collect::<Vec<_>>());
        }
    }
}
