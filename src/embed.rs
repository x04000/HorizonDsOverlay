//! Vistas previas (embeds) de los mensajes: se guardan con los borrados y editados y se pintan
//! como en Discord, debajo del enlace.

use crate::theme::{self, col_border, col_card_hi, col_muted, col_text};
use eframe::egui::{self, vec2, Color32, CornerRadius, Margin, Rect, RichText, Stroke};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Serialize, Deserialize, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Embed {
    /// rich, image, gifv, video, article, link...
    pub kind: String,
    pub url: String,
    pub provider: String,
    pub author: String,
    pub title: String,
    pub description: String,
    pub color: Option<u32>,
    pub fields: Vec<(String, String)>,
    pub footer: String,
    /// Imagen a enseñar (por el proxy de Discord) y su tamaño original.
    pub image: Option<String>,
    pub size: [u32; 2],
    /// Es una miniatura pequeña a la derecha, no una imagen grande.
    pub thumb: bool,
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").trim().to_string()
}

/// Los embeds de un mensaje de la caché (formato de la API de Discord).
pub fn of_message(m: &Value) -> Vec<Embed> {
    m["embeds"].as_array().into_iter().flatten().filter_map(of).take(10).collect()
}

fn of(e: &Value) -> Option<Embed> {
    let kind = text(&e["type"]);
    let media = |k: &str| {
        let m = &e[k];
        let u = m["proxy_url"].as_str().or(m["url"].as_str())?;
        Some((u.to_string(), [m["width"].as_u64().unwrap_or(0) as u32, m["height"].as_u64().unwrap_or(0) as u32]))
    };
    let big = media("image");
    let small = media("thumbnail");
    // En imágenes, GIF y vídeos la miniatura es el contenido: va grande.
    let media_kind = matches!(kind.as_str(), "image" | "gifv" | "video");
    let (image, thumb) = match (big, small) {
        (Some(b), _) => (Some(b), false),
        (None, Some(s)) => (Some(s), !media_kind),
        _ => (None, false),
    };
    let out = Embed {
        kind,
        url: text(&e["url"]),
        provider: text(&e["provider"]["name"]),
        author: text(&e["author"]["name"]),
        title: text(&e["title"]),
        description: text(&e["description"]),
        color: e["color"].as_u64().map(|c| c as u32),
        fields: e["fields"].as_array().into_iter().flatten().map(|f| (text(&f["name"]), text(&f["value"]))).filter(|(n, v)| !n.is_empty() || !v.is_empty()).collect(),
        footer: text(&e["footer"]["text"]),
        size: image.as_ref().map_or([0, 0], |(_, s)| *s),
        image: image.map(|(u, _)| u),
        thumb,
    };
    let empty = out.title.is_empty() && out.description.is_empty() && out.image.is_none() && out.fields.is_empty() && out.author.is_empty();
    (!empty).then_some(out)
}

impl Embed {
    /// Solo una imagen o un GIF, sin texto: Discord lo pinta sin marco.
    pub fn bare(&self) -> bool {
        matches!(self.kind.as_str(), "image" | "gifv" | "video") && self.description.is_empty() && self.fields.is_empty()
    }

    /// La imagen pedida en PNG (el cargador lee PNG y GIF) al tamaño en que se pinta.
    pub fn image_url(&self, width: f32) -> Option<String> {
        let url = self.image.as_ref()?;
        let [w, h] = self.size;
        let w_px = (width * 2.0).round().max(1.0) as u32;
        let sep = if url.contains('?') { '&' } else { '?' };
        Some(if w > 0 && h > 0 {
            let w_px = w_px.min(w);
            format!("{url}{sep}format=png&width={w_px}&height={}", (w_px as u64 * h as u64 / w as u64).max(1))
        } else {
            format!("{url}{sep}format=png")
        })
    }

    fn image_size(&self, max_w: f32, max_h: f32) -> egui::Vec2 {
        let [w, h] = self.size;
        if w == 0 || h == 0 {
            return vec2(max_w, max_w * 9.0 / 16.0).min(vec2(max_w, max_h));
        }
        let k = (max_w / w as f32).min(max_h / h as f32).min(1.0);
        vec2(w as f32 * k, h as f32 * k)
    }
}

/// Pinta un embed como en Discord: barra del color del embed, sitio, autor, título con enlace,
/// descripción, campos, imagen (o miniatura) y pie.
pub fn ui(ui: &mut egui::Ui, e: &Embed, width: f32, frame: &mut dyn FnMut(&str) -> Option<crate::avatars::Frame>) {
    let image = |ui: &mut egui::Ui, frame: &mut dyn FnMut(&str) -> Option<crate::avatars::Frame>, size: egui::Vec2| {
        let (r, resp) = ui.allocate_exact_size(size, egui::Sense::click());
        match e.image_url(size.x).and_then(|u| frame(&u)) {
            Some(f) => {
                ui.painter().add(egui::epaint::RectShape::filled(r, 6.0, Color32::WHITE).with_texture(f.tex, f.uv));
            }
            None => {
                ui.painter().rect_filled(r, 6.0, Color32::from_white_alpha(8));
            }
        }
        if !e.url.is_empty() && resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(&e.url).clicked() {
            crate::win::open_url(&e.url);
        }
    };
    if e.bare() {
        image(ui, frame, e.image_size(width.min(360.0), 260.0));
        return;
    }
    let bar = e.color.map(theme::rgb).unwrap_or(col_border());
    let resp = egui::Frame::new()
        .fill(col_card_hi())
        .stroke(Stroke::new(1.0, col_border()))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin { left: 14, right: 12, top: 10, bottom: 10 })
        .show(ui, |ui| {
            ui.set_width(width - 26.0);
            ui.spacing_mut().item_spacing.y = 4.0;
            let thumb = e.thumb && e.image.is_some();
            ui.horizontal_top(|ui| {
                let text_w = if thumb { width - 26.0 - 88.0 } else { width - 26.0 };
                ui.vertical(|ui| {
                    ui.set_width(text_w);
                    if !e.provider.is_empty() {
                        ui.label(RichText::new(&e.provider).color(col_muted()).size(11.5));
                    }
                    if !e.author.is_empty() {
                        ui.label(theme::semibold(&e.author, 13.0).color(col_text()));
                    }
                    if !e.title.is_empty() {
                        if e.url.is_empty() {
                            ui.label(theme::semibold(&e.title, 13.5).color(col_text()));
                        } else {
                            ui.hyperlink_to(theme::semibold(&e.title, 13.5).color(theme::accent()), &e.url);
                        }
                    }
                    if !e.description.is_empty() {
                        let d: String = e.description.chars().take(600).collect();
                        ui.add(egui::Label::new(RichText::new(d).color(col_text()).size(13.0)).wrap());
                    }
                    for (name, value) in e.fields.iter().take(10) {
                        ui.add_space(2.0);
                        ui.label(theme::semibold(name, 12.5).color(col_text()));
                        ui.add(egui::Label::new(RichText::new(value).color(col_text().gamma_multiply(0.85)).size(12.5)).wrap());
                    }
                });
                if thumb {
                    image(ui, frame, e.image_size(80.0, 80.0));
                }
            });
            if !thumb && e.image.is_some() {
                ui.add_space(4.0);
                image(ui, frame, e.image_size(width - 26.0, 280.0));
            }
            if !e.footer.is_empty() {
                ui.label(RichText::new(&e.footer).color(col_muted()).size(11.5));
            }
        });
    // Barra del color del embed, como la de Discord: es el color que eligió quien lo envió.
    let r = resp.response.rect;
    ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(4.0, r.height())), CornerRadius { nw: 6, sw: 6, ne: 0, se: 0 }, bar);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embeds_keep_what_discord_shows() {
        let m = serde_json::json!({ "embeds": [
            { "type": "article", "url": "https://x.y/a", "title": "Título", "description": "Texto", "provider": { "name": "Sitio" },
              "thumbnail": { "proxy_url": "https://media.discordapp.net/external/t.jpg", "width": 400, "height": 200 } },
            { "type": "gifv", "url": "https://tenor.com/v", "thumbnail": { "proxy_url": "https://media.discordapp.net/external/g.png?x=1", "width": 498, "height": 280 } },
            { "type": "link", "url": "https://vacio" }
        ]});
        let e = of_message(&m);
        assert_eq!(e.len(), 2, "un enlace sin nada que enseñar no es un embed");
        assert!(e[0].thumb && !e[0].bare());
        assert_eq!(e[0].provider, "Sitio");
        assert!(!e[1].thumb && e[1].bare());
        assert_eq!(e[1].image_url(249.0).unwrap(), "https://media.discordapp.net/external/g.png?x=1&format=png&width=498&height=280");
        assert_eq!(e[0].image_url(40.0).unwrap(), "https://media.discordapp.net/external/t.jpg?format=png&width=80&height=40");
    }
}
