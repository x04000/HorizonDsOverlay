//! Fuentes y efectos de los estilos de nombre de Discord (`display_name_styles`).
//!
//! Discord sirve sus fuentes de nombre en woff2 con nombres propios («Monkey Bars», «Tempo»...),
//! pero casi todas son fuentes libres (licencia OFL) de Google Fonts: se comprobó leyendo el
//! copyright de cada archivo. egui no lee woff2, así que se descarga el TTF del mismo tipo de
//! letra y peso desde Google Fonts, una vez, y se guarda en la carpeta de datos.

use eframe::egui::{self, Color32, FontData, FontFamily};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// La fuente libre que hay detrás de cada `font_id` de Discord, con el peso que usa Discord.
/// Las que no tienen versión libre (Medieval, Vampyre, Pricedown) y la 11 (la normal) no están.
pub fn google(id: u8) -> Option<(&'static str, u16)> {
    Some(match id {
        3 => ("Cherry Bomb One", 400),
        4 => ("Chicle", 400),
        6 => ("MuseoModerno", 500),
        8 => ("Pixelify Sans", 400),
        12 => ("Zilla Slab", 600),
        13 => ("Playpen Sans", 700),
        14 => ("Orbitron", 700),
        15 => ("New Rocker", 400),
        16 => ("Kalam", 700),
        _ => return None,
    })
}

enum State {
    Loading,
    Ready(Vec<u8>),
    Installed,
    Failed,
}

#[derive(Clone)]
pub struct NameFonts {
    fonts: Arc<Mutex<HashMap<u8, State>>>,
    rt: tokio::runtime::Handle,
}

fn family_name(id: u8) -> String {
    format!("discord-name-{id}")
}

fn cache_path(id: u8) -> std::path::PathBuf {
    crate::config::data_dir().join("fonts").join(format!("name-{id}.ttf"))
}

fn looks_like_font(b: &[u8]) -> bool {
    b.len() > 1024 && (b.starts_with(&[0, 1, 0, 0]) || b.starts_with(b"true") || b.starts_with(b"OTTO"))
}

impl NameFonts {
    pub fn new(rt: tokio::runtime::Handle) -> Self {
        Self { fonts: Arc::default(), rt }
    }

    /// La familia de egui para ese estilo de nombre, o None mientras no está (o si no tiene
    /// fuente libre): entonces se pinta con la fuente normal.
    pub fn family(&self, ctx: &egui::Context, id: u8) -> Option<FontFamily> {
        google(id)?;
        let mut fonts = self.fonts.lock().unwrap();
        match fonts.get(&id) {
            Some(State::Installed) => return Some(FontFamily::Name(family_name(id).into())),
            Some(State::Loading | State::Failed) => return None,
            Some(State::Ready(_)) => {
                let Some(State::Ready(bytes)) = fonts.insert(id, State::Installed) else { unreachable!() };
                install(ctx, id, bytes);
                // Las fuentes nuevas se usan desde el siguiente fotograma.
                ctx.request_repaint();
                return None;
            }
            None => {}
        }
        if let Some(bytes) = std::fs::read(cache_path(id)).ok().filter(|b| looks_like_font(b)) {
            fonts.insert(id, State::Ready(bytes));
            ctx.request_repaint();
            return None;
        }
        fonts.insert(id, State::Loading);
        let (all, ctx) = (self.fonts.clone(), ctx.clone());
        self.rt.spawn(async move {
            let got = download(id).await;
            if cfg!(debug_assertions) {
                if let Err(e) = &got {
                    eprintln!("[namefont] {id}: {e}");
                }
            }
            let state = match got {
                Ok(bytes) => {
                    let path = cache_path(id);
                    let _ = std::fs::create_dir_all(path.parent().unwrap_or(&path));
                    let _ = std::fs::write(&path, &bytes);
                    State::Ready(bytes)
                }
                Err(_) => State::Failed,
            };
            all.lock().unwrap().insert(id, state);
            ctx.request_repaint();
        });
        None
    }
}

/// Pide a Google Fonts el CSS de la fuente (con un agente que no es un navegador devuelve TTF)
/// y descarga el archivo que enlaza.
async fn download(id: u8) -> Result<Vec<u8>, String> {
    let (name, weight) = google(id).ok_or("sin fuente")?;
    let css_url = format!("https://fonts.googleapis.com/css2?family={}:wght@{weight}", name.replace(' ', "+"));
    let http = crate::bot::http_client();
    let css = http.get(&css_url).send().await.map_err(|e| e.to_string())?.error_for_status().map_err(|e| e.to_string())?.text().await.map_err(|e| e.to_string())?;
    let url = css.split("url(").nth(1).and_then(|r| r.split(')').next()).filter(|u| u.starts_with("https://fonts.gstatic.com/")).ok_or("CSS sin enlace")?;
    let bytes = http.get(url).send().await.map_err(|e| e.to_string())?.error_for_status().map_err(|e| e.to_string())?.bytes().await.map_err(|e| e.to_string())?;
    if !looks_like_font(&bytes) {
        return Err("no es una fuente TTF".into());
    }
    Ok(bytes.to_vec())
}

/// Añade la fuente con su propia familia; lo que no tenga (emojis, japonés...) sale de la
/// fuente seminegrita de siempre.
fn install(ctx: &egui::Context, id: u8, bytes: Vec<u8>) {
    let mut defs = ctx.fonts(|f| f.lock().fonts.definitions().clone());
    let key = family_name(id);
    defs.font_data.insert(key.clone(), Arc::new(FontData::from_owned(bytes)));
    let mut list = vec![key.clone()];
    list.extend(defs.families.get(&FontFamily::Name("semibold".into())).cloned().unwrap_or_default());
    defs.families.insert(FontFamily::Name(key.into()), list);
    ctx.set_fonts(defs);
}

/// Colores de cada letra según el efecto del estilo (1 liso, 2 degradado, 3 neón, 4 cómic,
/// 5 relieve, 6 brillo, 7 prisma, 8 gominola), con los colores elegidos.
pub fn letter_colors(effect: u8, colors: &[Color32], letters: usize) -> Vec<Color32> {
    let colors: Vec<Color32> = if colors.is_empty() { vec![crate::theme::col_text()] } else { colors.to_vec() };
    let n = letters.max(1);
    let along = |stops: &[Color32], k: f32| -> Color32 {
        if stops.len() == 1 {
            return stops[0];
        }
        let x = k.clamp(0.0, 1.0) * (stops.len() - 1) as f32;
        let i = (x.floor() as usize).min(stops.len() - 2);
        crate::marks::lerp_color(stops[i], stops[i + 1], x - i as f32)
    };
    (0..n)
        .map(|i| {
            let k = if n == 1 { 0.0 } else { i as f32 / (n - 1) as f32 };
            match effect {
                2 | 6 => along(&colors, k),
                7 => {
                    // Prisma: una vuelta por todos los colores y de vuelta al primero.
                    let mut ring = colors.clone();
                    ring.push(colors[0]);
                    along(&ring, k)
                }
                8 => colors[i % colors.len()],
                _ => colors[0],
            }
        })
        .collect()
}

/// Lo que se pinta alrededor de las letras: halo (neón, brillo), contorno oscuro (cómic) o
/// sombra (relieve, gominola).
#[derive(Debug, PartialEq)]
pub enum Extra {
    None,
    Halo,
    Outline,
    Shadow,
}

pub fn extra(effect: u8) -> Extra {
    match effect {
        3 | 6 => Extra::Halo,
        4 => Extra::Outline,
        5 | 8 => Extra::Shadow,
        _ => Extra::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_effects_colour_each_letter() {
        let (a, b) = (Color32::from_rgb(255, 0, 0), Color32::from_rgb(0, 0, 255));
        let g = letter_colors(2, &[a, b], 3);
        assert_eq!((g[0], g[2]), (a, b));
        assert_eq!(letter_colors(1, &[a, b], 3), vec![a; 3]);
        assert_eq!(letter_colors(8, &[a, b], 3), vec![a, b, a]);
        // Prisma: vuelve al primer color al final.
        assert_eq!(letter_colors(7, &[a, b], 5)[4], a);
        assert_eq!(google(13), Some(("Playpen Sans", 700)));
        assert_eq!(google(11), None);
    }
}
