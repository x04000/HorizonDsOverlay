//! Funciones puras compartidas por el panel y el bot: fechas, duraciones,
//! calculadora, dados y transformaciones de texto.

use chrono::{DateTime, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};

/// "1h30m", "90s", "10 min", "2 días", "1h 15m"
pub fn parse_duration(input: &str) -> Option<Duration> {
    let s = input.trim().to_lowercase();
    // «en 2h», «in 2h» (inglés, alemán), «em 2h» (portugués), «dans 2h» (francés), «tra/fra 2h» (italiano).
    let s = ["en ", "in ", "em ", "dans ", "tra ", "fra ", "через "].iter().find_map(|p| s.strip_prefix(p)).unwrap_or(&s);
    let mut total = 0i64;
    let mut num = String::new();
    let mut chars = s.chars().peekable();
    let mut any = false;
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() || c == '.' || c == ',' {
            num.push(if c == ',' { '.' } else { c });
            continue;
        }
        if c.is_whitespace() && num.is_empty() {
            continue;
        }
        if c.is_whitespace() {
            // número separado de su unidad: "10 min"
            if chars.peek().is_some_and(|n| n.is_alphabetic()) {
                continue;
            }
            return None;
        }
        let mut unit = String::from(c);
        while let Some(&n) = chars.peek() {
            if n.is_alphabetic() {
                unit.push(n);
                chars.next();
            } else {
                break;
            }
        }
        let n: f64 = num.parse().ok()?;
        num.clear();
        let secs = match unit.as_str() {
            "s" | "seg" | "segs" | "segundo" | "segundos" | "sec" | "secs" | "second" | "seconds" | "sek" | "seconde" | "secondes" | "secondi" | "sekunde" | "sekunden" => 1.0,
            "m" | "min" | "mins" | "minuto" | "minutos" | "minute" | "minutes" | "minuten" | "minuti" => 60.0,
            "h" | "hr" | "hrs" | "hora" | "horas" | "hour" | "hours" | "heure" | "heures" | "std" | "stunde" | "stunden" | "ora" | "ore" => 3600.0,
            "d" | "dia" | "día" | "dias" | "días" | "day" | "days" | "j" | "jour" | "jours" | "t" | "tag" | "tage" | "g" | "giorno" | "giorni" => 86400.0,
            "w" | "sem" | "semana" | "semanas" | "week" | "weeks" | "semaine" | "semaines" | "woche" | "wochen" | "settimana" | "settimane" => 604800.0,
            _ => return None,
        };
        total += (n * secs) as i64;
        any = true;
    }
    if !num.is_empty() {
        // número suelto = minutos
        total += (num.parse::<f64>().ok()? * 60.0) as i64;
        any = true;
    }
    (any && total > 0).then(|| Duration::seconds(total))
}

fn local(dt: NaiveDateTime) -> Option<DateTime<Local>> {
    Local.from_local_datetime(&dt).earliest()
}

fn parse_time(s: &str) -> Option<NaiveTime> {
    let s = s.trim().trim_end_matches('h');
    NaiveTime::parse_from_str(s, "%H:%M")
        .or_else(|_| NaiveTime::parse_from_str(s, "%H:%M:%S"))
        .or_else(|_| NaiveTime::parse_from_str(&format!("{s}:00"), "%H:%M"))
        .ok()
}

/// Acepta: "en 2h", "18:30", "mañana 10:00", "2026-12-24 21:00", "24/12/2026 21:00",
/// "24/12 21:00", "2026-12-24", o un timestamp unix.
pub fn parse_when(input: &str) -> Option<DateTime<Local>> {
    let s = input.trim().to_lowercase();
    if s.is_empty() {
        return None;
    }
    let now = Local::now();
    if ["ahora", "now", "agora", "maintenant", "jetzt", "adesso", "ora", "今", "现在", "지금", "сейчас"].contains(&s.as_str()) {
        return Some(now);
    }
    if let Ok(n) = s.parse::<i64>() {
        if n > 100_000_000 {
            return Local.timestamp_opt(n, 0).single();
        }
    }
    if let Some(d) = parse_duration(&s) {
        if s.chars().any(|c| c.is_alphabetic()) {
            return Some(now + d);
        }
    }
    // Las palabras largas antes que las que contienen («pasado mañana» antes que «mañana»).
    let days_words = [
        ("pasado mañana", 2),
        ("depois de amanhã", 2),
        ("après-demain", 2),
        ("übermorgen", 2),
        ("dopodomani", 2),
        ("day after tomorrow", 2),
        ("明後日", 2),
        ("后天", 2),
        ("모레", 2),
        ("послезавтра", 2),
        ("mañana", 1),
        ("tomorrow", 1),
        ("amanhã", 1),
        ("demain", 1),
        ("morgen", 1),
        ("domani", 1),
        ("明日", 1),
        ("明天", 1),
        ("내일", 1),
        ("завтра", 1),
        ("hoy", 0),
        ("today", 0),
        ("hoje", 0),
        ("aujourd'hui", 0),
        ("heute", 0),
        ("oggi", 0),
        ("今日", 0),
        ("今天", 0),
        ("오늘", 0),
        ("сегодня", 0),
    ];
    for (prefix, days) in days_words {
        if let Some(rest) = s.strip_prefix(prefix) {
            let rest = [" a las", " at", " às", " à", " um", " alle", " в"].iter().find_map(|p| rest.strip_prefix(p)).unwrap_or(rest);
            let t = if rest.trim().is_empty() { NaiveTime::from_hms_opt(9, 0, 0)? } else { parse_time(rest)? };
            let date = now.date_naive() + Duration::days(days);
            return local(date.and_time(t));
        }
    }
    if let Some(t) = parse_time(&s) {
        let mut dt = local(now.date_naive().and_time(t))?;
        if dt < now {
            dt = local((now.date_naive() + Duration::days(1)).and_time(t))?;
        }
        return Some(dt);
    }
    let (date_part, time_part) = match s.split_once(' ') {
        Some((d, t)) => (d, Some(t)),
        None => (s.as_str(), None),
    };
    let year = now.format("%Y").to_string();
    let date = NaiveDate::parse_from_str(date_part, "%Y-%m-%d")
        .or_else(|_| NaiveDate::parse_from_str(date_part, "%d/%m/%Y"))
        .or_else(|_| NaiveDate::parse_from_str(date_part, "%d-%m-%Y"))
        .or_else(|_| NaiveDate::parse_from_str(&format!("{date_part}/{year}"), "%d/%m/%Y"))
        .ok()?;
    let time = match time_part {
        Some(t) => parse_time(t.trim_start_matches("a las "))?,
        None => NaiveTime::from_hms_opt(0, 0, 0)?,
    };
    local(date.and_time(time))
}

/// Estilos de las marcas de tiempo de Discord: (letra, nombre; se traduce donde se muestra).
pub const TS_FORMATS: [(&str, &str); 7] = [
    ("R", trk!("Relativo")),
    ("t", trk!("Hora corta")),
    ("T", trk!("Hora larga")),
    ("d", trk!("Fecha corta")),
    ("D", trk!("Fecha larga")),
    ("f", trk!("Fecha y hora")),
    ("F", trk!("Completo")),
];

const DAYS: [&str; 7] = [trk!("lunes"), trk!("martes"), trk!("miércoles"), trk!("jueves"), trk!("viernes"), trk!("sábado"), trk!("domingo")];
const MONTHS: [&str; 12] = [
    trk!("enero"),
    trk!("febrero"),
    trk!("marzo"),
    trk!("abril"),
    trk!("mayo"),
    trk!("junio"),
    trk!("julio"),
    trk!("agosto"),
    trk!("septiembre"),
    trk!("octubre"),
    trk!("noviembre"),
    trk!("diciembre"),
];

/// «dentro de 3 horas», «hace 1 minuto»… en el idioma del programa.
pub fn relative(dt: DateTime<Local>) -> String {
    let secs = (dt - Local::now()).num_seconds();
    let a = secs.abs();
    // Singular y plural van enteros en las tablas: cada idioma los forma a su manera.
    let txt = match a {
        0..=44 => tr!("unos segundos").to_string(),
        45..=5399 => match (a + 30) / 60 {
            1 => tr!("1 minuto").to_string(),
            v => tr!("{} minutos", v),
        },
        5400..=129_599 => match (a + 1800) / 3600 {
            1 => tr!("1 hora").to_string(),
            v => tr!("{} horas", v),
        },
        129_600..=2_591_999 => match (a + 43200) / 86400 {
            1 => tr!("1 día").to_string(),
            v => tr!("{} días", v),
        },
        2_592_000..=31_535_999 => match a / 2_592_000 {
            1 => tr!("1 mes").to_string(),
            v => tr!("{} meses", v),
        },
        _ => match a / 31_536_000 {
            1 => tr!("1 año").to_string(),
            v => tr!("{} años", v),
        },
    };
    if secs >= 0 { tr!("dentro de {}", txt) } else { tr!("hace {}", txt) }
}

/// Vista previa aproximada de cómo lo mostrará Discord (en el idioma del programa).
pub fn ts_preview(dt: DateTime<Local>, style: &str) -> String {
    use chrono::Datelike;
    let day = crate::i18n::tr(DAYS[dt.weekday().num_days_from_monday() as usize]);
    let month = crate::i18n::tr(MONTHS[dt.month0() as usize]);
    let time = dt.format("%H:%M").to_string();
    match style {
        "t" => time,
        "T" => dt.format("%H:%M:%S").to_string(),
        "d" => dt.format("%d/%m/%Y").to_string(),
        // Día, mes y año: {0}, {1} y {2}; {3} la hora y {4} el día de la semana.
        "D" => tr!("{0} de {1} de {2}", dt.day(), month, dt.year()),
        "f" => tr!("{0} de {1} de {2} {3}", dt.day(), month, dt.year(), time),
        "F" => tr!("{4}, {0} de {1} de {2} {3}", dt.day(), month, dt.year(), time, day),
        _ => relative(dt),
    }
}

// ---------- Calculadora ----------

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn peek(&mut self) -> Option<u8> {
        self.ws();
        self.s.get(self.i).copied()
    }
    fn eat(&mut self, c: u8) -> bool {
        if self.peek() == Some(c) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn expr(&mut self) -> Result<f64, String> {
        let mut v = self.term()?;
        loop {
            if self.eat(b'+') {
                v += self.term()?;
            } else if self.eat(b'-') {
                v -= self.term()?;
            } else {
                return Ok(v);
            }
        }
    }
    fn term(&mut self) -> Result<f64, String> {
        let mut v = self.unary()?;
        loop {
            if self.eat(b'*') || self.eat(b'x') {
                v *= self.unary()?;
            } else if self.eat(b'/') {
                v /= self.unary()?;
            } else if self.eat(b'%') {
                v %= self.unary()?;
            } else {
                return Ok(v);
            }
        }
    }
    fn unary(&mut self) -> Result<f64, String> {
        if self.eat(b'-') {
            return Ok(-self.unary()?);
        }
        if self.eat(b'+') {
            return self.unary();
        }
        self.power()
    }
    fn power(&mut self) -> Result<f64, String> {
        let base = self.atom()?;
        if self.eat(b'^') {
            return Ok(base.powf(self.unary()?));
        }
        Ok(base)
    }
    fn atom(&mut self) -> Result<f64, String> {
        match self.peek() {
            Some(b'(') => {
                self.i += 1;
                let v = self.expr()?;
                if !self.eat(b')') {
                    return Err(tr!("falta ')'").into());
                }
                Ok(v)
            }
            Some(c) if c.is_ascii_digit() || c == b'.' => {
                let start = self.i;
                while self.i < self.s.len() && (self.s[self.i].is_ascii_digit() || self.s[self.i] == b'.') {
                    self.i += 1;
                }
                let txt = std::str::from_utf8(&self.s[start..self.i]).unwrap_or("");
                txt.parse().map_err(|_| tr!("número inválido '{}'", txt))
            }
            Some(c) if c.is_ascii_alphabetic() => {
                let start = self.i;
                while self.i < self.s.len() && self.s[self.i].is_ascii_alphanumeric() {
                    self.i += 1;
                }
                let name = std::str::from_utf8(&self.s[start..self.i]).unwrap_or("").to_ascii_lowercase();
                match name.as_str() {
                    "pi" => return Ok(std::f64::consts::PI),
                    "e" => return Ok(std::f64::consts::E),
                    "tau" => return Ok(std::f64::consts::TAU),
                    _ => {}
                }
                if !self.eat(b'(') {
                    return Err(tr!("desconocido '{}'", name));
                }
                let a = self.expr()?;
                if !self.eat(b')') {
                    return Err(tr!("falta ')'").into());
                }
                Ok(match name.as_str() {
                    "sqrt" | "raiz" => a.sqrt(),
                    "abs" => a.abs(),
                    "sin" | "sen" => a.to_radians().sin(),
                    "cos" => a.to_radians().cos(),
                    "tan" => a.to_radians().tan(),
                    "ln" => a.ln(),
                    "log" => a.log10(),
                    "round" => a.round(),
                    "floor" => a.floor(),
                    "ceil" => a.ceil(),
                    _ => return Err(tr!("función desconocida '{}'", name)),
                })
            }
            _ => Err(tr!("expresión incompleta").into()),
        }
    }
}

pub fn calc(expr: &str) -> Result<f64, String> {
    let cleaned = expr.replace(',', ".").replace('×', "*").replace('÷', "/");
    let mut p = Parser { s: cleaned.as_bytes(), i: 0 };
    let v = p.expr()?;
    if p.peek().is_some() {
        return Err(tr!("sobra texto en la posición {}", p.i + 1));
    }
    Ok(v)
}

pub fn fmt_num(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        let s = format!("{v:.10}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

// ---------- Dados ----------

/// "2d6+3", "d20", "4d6-1"
pub fn roll(spec: &str) -> Result<(Vec<u32>, i64, i64), String> {
    use rand::Rng;
    let s = spec.trim().to_lowercase().replace(' ', "");
    let (dice, modifier) = match s.find(['+', '-']) {
        Some(i) => (&s[..i], s[i..].parse::<i64>().map_err(|_| tr!("modificador inválido"))?),
        None => (s.as_str(), 0),
    };
    let (n, sides) = dice.split_once('d').ok_or(tr!("usa el formato NdM, p. ej. 2d6"))?;
    let n: u32 = if n.is_empty() { 1 } else { n.parse().map_err(|_| tr!("número de dados inválido"))? };
    let sides: u32 = sides.parse().map_err(|_| tr!("caras inválidas"))?;
    if n == 0 || n > 100 || sides < 2 || sides > 1000 {
        return Err(tr!("entre 1 y 100 dados de 2 a 1000 caras").into());
    }
    let mut rng = rand::thread_rng();
    let rolls: Vec<u32> = (0..n).map(|_| rng.gen_range(1..=sides)).collect();
    let total = rolls.iter().map(|&r| r as i64).sum::<i64>() + modifier;
    Ok((rolls, modifier, total))
}

// ---------- Texto ----------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TextFx {
    SpoilerWords,
    SpoilerChars,
    Mock,
    SmallCaps,
    Wide,
    Regional,
    Upside,
    Quote,
    Code,
}

pub const TEXT_FX: [(TextFx, &str); 9] = [
    (TextFx::SpoilerWords, trk!("Spoiler por palabra")),
    (TextFx::SpoilerChars, trk!("Spoiler por letra")),
    (TextFx::Mock, trk!("aLtErNaDo")),
    (TextFx::SmallCaps, trk!("ᴠᴇʀsᴀʟɪᴛᴀs")),
    (TextFx::Wide, trk!("Ｅｓｐａｃｉａｄｏ")),
    (TextFx::Regional, "🇪 🇲 🇴 🇯 🇮"),
    (TextFx::Upside, trk!("ɐɹɹᴉqɐ ɐɾo")),
    (TextFx::Quote, trk!("> Cita")),
    (TextFx::Code, trk!("Bloque de código")),
];

fn small_cap(c: char) -> char {
    const FROM: &str = "abcdefghijklmnopqrstuvwxyz";
    const TO: &str = "ᴀʙᴄᴅᴇꜰɢʜɪᴊᴋʟᴍɴᴏᴘǫʀsᴛᴜᴠᴡxʏᴢ";
    FROM.chars().position(|f| f == c.to_ascii_lowercase()).and_then(|i| TO.chars().nth(i)).unwrap_or(c)
}

fn upside(c: char) -> char {
    const FROM: &str = "abcdefghijklmnopqrstuvwxyz.,!?'\"()[]{}<>_&";
    const TO: &str = "ɐqɔpǝɟƃɥᴉɾʞlɯuodbɹsʇnʌʍxʎz˙'¡¿,„)(][}{><‾⅋";
    FROM.chars().position(|f| f == c.to_ascii_lowercase()).and_then(|i| TO.chars().nth(i)).unwrap_or(c)
}

pub fn transform(text: &str, fx: TextFx) -> String {
    match fx {
        TextFx::SpoilerWords => text.split(' ').map(|w| if w.is_empty() { String::new() } else { format!("||{w}||") }).collect::<Vec<_>>().join(" "),
        TextFx::SpoilerChars => text.chars().map(|c| if c == ' ' { " ".into() } else { format!("||{c}||") }).collect(),
        TextFx::Mock => {
            let mut up = false;
            text.chars()
                .map(|c| {
                    if c.is_alphabetic() {
                        up = !up;
                        if up { c.to_lowercase().collect::<String>() } else { c.to_uppercase().collect() }
                    } else {
                        c.to_string()
                    }
                })
                .collect()
        }
        TextFx::SmallCaps => text.chars().map(small_cap).collect(),
        TextFx::Wide => text
            .chars()
            .map(|c| match c {
                '!'..='~' => char::from_u32(c as u32 + 0xFEE0).unwrap_or(c),
                ' ' => '\u{3000}',
                _ => c,
            })
            .collect(),
        TextFx::Regional => text
            .chars()
            .map(|c| {
                let l = c.to_ascii_lowercase();
                if l.is_ascii_lowercase() {
                    format!("{} ", char::from_u32(0x1F1E6 + (l as u32 - 'a' as u32)).unwrap_or(c))
                } else if c == ' ' {
                    "  ".into()
                } else {
                    c.to_string()
                }
            })
            .collect::<String>()
            .trim_end()
            .to_string(),
        TextFx::Upside => text.chars().rev().map(upside).collect(),
        TextFx::Quote => text.lines().map(|l| format!("> {l}")).collect::<Vec<_>>().join("\n"),
        TextFx::Code => format!("```\n{text}\n```"),
    }
}

// ---------- Unidades ----------

/// Unidad: (nombre que se muestra, otros nombres aceptados, magnitud, factor a la unidad base;
/// las temperaturas van aparte). Base: metro, kilo, litro, m/s, byte, segundo.
pub const UNITS: &[(&str, &[&str], &str, f64)] = &[
    ("mm", &["milimetro", "milimetros", "milímetro", "milímetros"], trk!("longitud"), 0.001),
    ("cm", &["centimetro", "centimetros", "centímetro", "centímetros"], trk!("longitud"), 0.01),
    ("m", &["metro", "metros"], trk!("longitud"), 1.0),
    ("km", &["kilometro", "kilometros", "kilómetro", "kilómetros"], trk!("longitud"), 1000.0),
    ("in", &["pulgada", "pulgadas", "inch", "inches", "\""], trk!("longitud"), 0.0254),
    ("ft", &["pie", "pies", "foot", "feet", "'"], trk!("longitud"), 0.3048),
    ("yd", &["yarda", "yardas"], trk!("longitud"), 0.9144),
    ("mi", &["milla", "millas", "mile", "miles"], trk!("longitud"), 1609.344),
    ("g", &["gramo", "gramos"], trk!("masa"), 0.001),
    ("kg", &["kilo", "kilos", "kilogramo", "kilogramos"], trk!("masa"), 1.0),
    ("t", &["tonelada", "toneladas"], trk!("masa"), 1000.0),
    ("oz", &["onza", "onzas", "ounce"], trk!("masa"), 0.028349523125),
    ("lb", &["libra", "libras", "lbs", "pound", "pounds"], trk!("masa"), 0.45359237),
    ("st", &["stone"], trk!("masa"), 6.35029318),
    ("ml", &["mililitro", "mililitros"], trk!("volumen"), 0.001),
    ("l", &["litro", "litros"], trk!("volumen"), 1.0),
    ("floz", &["fl oz", "onza liquida", "onzas liquidas"], trk!("volumen"), 0.0295735295625),
    ("taza", &["tazas", "cup", "cups"], trk!("volumen"), 0.2365882365),
    ("gal", &["galon", "galones", "galón", "gallon"], trk!("volumen"), 3.785411784),
    ("km/h", &["kmh", "kph"], trk!("velocidad"), 1.0 / 3.6),
    ("m/s", &["ms", "mps"], trk!("velocidad"), 1.0),
    ("mph", &["millas/h"], trk!("velocidad"), 0.44704),
    ("nudos", &["nudo", "kn", "kt"], trk!("velocidad"), 0.514444),
    ("B", &["byte", "bytes"], trk!("datos"), 1.0),
    ("KB", &["kilobyte", "kilobytes"], trk!("datos"), 1e3),
    ("MB", &["megabyte", "megabytes"], trk!("datos"), 1e6),
    ("GB", &["gigabyte", "gigabytes"], trk!("datos"), 1e9),
    ("TB", &["terabyte", "terabytes"], trk!("datos"), 1e12),
    ("KiB", &[], trk!("datos"), 1024.0),
    ("MiB", &[], trk!("datos"), 1048576.0),
    ("GiB", &[], trk!("datos"), 1073741824.0),
    ("s", &["seg", "segundo", "segundos"], trk!("tiempo"), 1.0),
    ("min", &["minuto", "minutos"], trk!("tiempo"), 60.0),
    ("h", &["hora", "horas"], trk!("tiempo"), 3600.0),
    ("día", &["dia", "dias", "días", "d"], trk!("tiempo"), 86400.0),
    ("semana", &["semanas", "sem", "w"], trk!("tiempo"), 604800.0),
    ("°C", &["c", "celsius", "ºc", "centigrados", "centígrados"], trk!("temperatura"), 0.0),
    ("°F", &["f", "fahrenheit", "ºf"], trk!("temperatura"), 0.0),
    ("K", &["kelvin"], trk!("temperatura"), 0.0),
];

/// La unidad que corresponde a lo escrito (nombre o alias, sin distinguir mayúsculas salvo en
/// los datos, donde «mb» y «Mb» se aceptan igual: aquí todo son bytes).
pub fn unit(name: &str) -> Option<&'static (&'static str, &'static [&'static str], &'static str, f64)> {
    let n = name.trim().to_lowercase();
    UNITS.iter().find(|u| u.0.to_lowercase() == n || u.1.iter().any(|a| a.to_lowercase() == n))
}

/// Convierte `v` de una unidad a otra de la misma magnitud.
pub fn convert(v: f64, from: &str, to: &str) -> Result<(f64, &'static str, &'static str), String> {
    let a = unit(from).ok_or_else(|| tr!("no conozco la unidad «{}»", from))?;
    let b = unit(to).ok_or_else(|| tr!("no conozco la unidad «{}»", to))?;
    if a.2 != b.2 {
        return Err(tr!("{} es {} y {} es {}: no se pueden convertir", a.0, crate::i18n::tr(a.2), b.0, crate::i18n::tr(b.2)));
    }
    let out = if a.2 == "temperatura" {
        let k = match a.0 {
            "°C" => v + 273.15,
            "°F" => (v - 32.0) * 5.0 / 9.0 + 273.15,
            _ => v,
        };
        match b.0 {
            "°C" => k - 273.15,
            "°F" => (k - 273.15) * 9.0 / 5.0 + 32.0,
            _ => k,
        }
    } else {
        v * a.3 / b.3
    };
    Ok((out, a.0, b.0))
}

/// Número con como mucho 4 decimales significativos tras la coma (para mostrar conversiones).
pub fn fmt_short(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

// ---------- Otros ----------

/// Contraseña aleatoria (generador criptográfico del sistema). Sin letras que se confunden
/// (l, I, O, 0) para que se pueda copiar a mano.
pub fn password(len: usize, symbols: bool) -> String {
    use rand::Rng;
    const LETTERS: &[u8] = b"abcdefghijkmnopqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    const SYMBOLS: &[u8] = b"!#$%&*+-=?@_";
    let pool: Vec<u8> = if symbols { [LETTERS, SYMBOLS].concat() } else { LETTERS.to_vec() };
    let mut rng = rand::rngs::OsRng;
    (0..len.clamp(8, 128)).map(|_| pool[rng.gen_range(0..pool.len())] as char).collect()
}

/// Emoji de servidor escrito como lo manda Discord: `<:nombre:id>` o `<a:nombre:id>`.
/// Devuelve (nombre, id, animado).
pub fn custom_emoji(s: &str) -> Option<(String, u64, bool)> {
    let s = s.trim();
    let inner = s.strip_prefix('<')?.strip_suffix('>')?;
    let (animated, rest) = match inner.strip_prefix("a:") {
        Some(r) => (true, r),
        None => (false, inner.strip_prefix(':')?),
    };
    let (name, id) = rest.split_once(':')?;
    Some((name.to_string(), id.parse().ok()?, animated))
}

/// Opciones separadas por `|` (si aparece alguna) o por comas, sin vacías.
pub fn split_options(raw: &str) -> Vec<&str> {
    let sep = if raw.contains('|') { '|' } else { ',' };
    raw.split(sep).map(str::trim).filter(|s| !s.is_empty()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_convert_within_their_kind() {
        let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
        assert!(near(convert(10.0, "km", "mi").unwrap().0, 6.213711922));
        assert!(near(convert(100.0, "celsius", "F").unwrap().0, 212.0));
        assert!(near(convert(-40.0, "°F", "°C").unwrap().0, -40.0));
        assert!(near(convert(0.0, "c", "kelvin").unwrap().0, 273.15));
        assert!(near(convert(1.0, "GiB", "MB").unwrap().0, 1073.741824));
        assert!(near(convert(90.0, "minutos", "h").unwrap().0, 1.5));
        assert!(convert(1.0, "kg", "km").unwrap_err().contains("no se pueden"));
        assert!(convert(1.0, "furlong", "km").is_err());
        assert_eq!(fmt_short(6.2137119), "6.2137");
        assert_eq!(fmt_short(2.0), "2");
    }

    #[test]
    fn passwords_and_emojis() {
        let p = password(24, false);
        assert_eq!(p.len(), 24);
        assert!(p.chars().all(|c| c.is_ascii_alphanumeric() && !"lIO0".contains(c)));
        assert_eq!(password(3, true).len(), 8);
        assert_eq!(custom_emoji("<a:party:123456>"), Some(("party".into(), 123456, true)));
        assert_eq!(custom_emoji(" <:ok:42> "), Some(("ok".into(), 42, false)));
        assert_eq!(custom_emoji("😀"), None);
        assert_eq!(split_options("a, b ,,c"), vec!["a", "b", "c"]);
        assert_eq!(split_options("sí, claro | no"), vec!["sí, claro", "no"]);
    }

    #[test]
    fn durations() {
        assert_eq!(parse_duration("1h30m").unwrap().num_seconds(), 5400);
        assert_eq!(parse_duration("10 min").unwrap().num_seconds(), 600);
        assert_eq!(parse_duration("en 2h").unwrap().num_seconds(), 7200);
        assert_eq!(parse_duration("1,5h").unwrap().num_seconds(), 5400);
        assert!(parse_duration("hola").is_none());
    }

    #[test]
    fn whens() {
        assert!(parse_when("2026-12-24 21:00").is_some());
        assert!(parse_when("24/12 21:00").is_some());
        assert!(parse_when("mañana 10:00").is_some());
        for s in ["明日 10:00", "明天 10:00", "내일 10:00", "завтра в 10:00", "через 2h", "tomorrow at 10:00", "amanhã às 10:00", "demain 10:00", "morgen um 10:00", "domani alle 10:00", "in 2 hours", "dans 10 minutes", "in 3 stunden", "tra 5 minuti"] {
            assert!(parse_when(s).is_some(), "{s}");
        }
        assert!(parse_when("18:30").unwrap() > Local::now());
        assert!(parse_when("en 5 min").unwrap() > Local::now());
        assert!(parse_when("tonteria").is_none());
    }

    #[test]
    fn calculator() {
        assert_eq!(calc("2+3*4").unwrap(), 14.0);
        assert_eq!(calc("(2+3)*4").unwrap(), 20.0);
        assert_eq!(calc("2^3^2").unwrap(), 512.0);
        assert_eq!(calc("-2^2").unwrap(), -4.0);
        assert_eq!(calc("sqrt(16) + 1,5").unwrap(), 5.5);
        assert!(calc("2+").is_err());
        assert_eq!(fmt_num(0.1 + 0.2), "0.3");
    }

    #[test]
    fn dice() {
        let (r, m, t) = roll("3d6+2").unwrap();
        assert_eq!(r.len(), 3);
        assert_eq!(m, 2);
        assert_eq!(t, r.iter().map(|&x| x as i64).sum::<i64>() + 2);
        assert!(roll("0d6").is_err());
    }

    #[test]
    fn text() {
        assert_eq!(transform("hola mundo", TextFx::SpoilerWords), "||hola|| ||mundo||");
        assert_eq!(transform("ab", TextFx::Regional), "🇦 🇧");
    }
}
