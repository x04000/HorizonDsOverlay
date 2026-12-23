//! Emojis Unicode como los pinta Discord: con las imágenes de Twemoji en vez de la fuente de
//! emojis de Windows, que egui solo sabe pintar de un color.

use unicode_segmentation::UnicodeSegmentation;

/// Trozo de texto: letras normales o un emoji (un grafema entero, con sus modificadores).
#[derive(Debug, PartialEq, Eq)]
pub enum Seg<'a> {
    Text(&'a str),
    Emoji(&'a str),
}

/// Parte el texto en trozos de letras y emojis, sin perder ni un byte.
pub fn split(s: &str) -> Vec<Seg<'_>> {
    let mut out = Vec::new();
    let mut text_from: Option<usize> = None;
    for (i, g) in s.grapheme_indices(true) {
        if is_emoji(g) {
            if let Some(from) = text_from.take() {
                out.push(Seg::Text(&s[from..i]));
            }
            out.push(Seg::Emoji(g));
        } else if text_from.is_none() {
            text_from = Some(i);
        }
    }
    if let Some(from) = text_from {
        out.push(Seg::Text(&s[from..]));
    }
    out
}

/// Si un grafema se pinta como emoji en Discord. Los símbolos de texto que Twemoji no tiene
/// (♡, por ejemplo) no se descargan bien y se quedan como texto al pintarlos.
pub fn is_emoji(g: &str) -> bool {
    let mut chars = g.chars();
    let Some(first) = chars.next() else { return false };
    let rest: Vec<char> = chars.collect();
    // Teclas: 1️⃣, #️⃣...
    if rest.contains(&'\u{20E3}') {
        return true;
    }
    let c = first as u32;
    matches!(c,
        0x1F000..=0x1FAFF
        | 0x2600..=0x27BF
        | 0x2300..=0x23FF
        | 0x2B05..=0x2B07
        | 0x2B1B..=0x2B1C
        | 0x2B50
        | 0x2B55
        | 0x2194..=0x21AA
        | 0x203C
        | 0x2049
        | 0x2122
        | 0x2139
        | 0x3030
        | 0x303D
        | 0x3297
        | 0x3299
    ) || (matches!(c, 0xA9 | 0xAE) && rest.contains(&'\u{FE0F}'))
}

/// Imagen de Twemoji (la misma familia de dibujos que usa Discord) de un emoji.
pub fn twemoji_url(g: &str) -> String {
    let zwj = g.contains('\u{200D}');
    let code: Vec<String> = g.chars().filter(|c| zwj || *c != '\u{FE0F}').map(|c| format!("{:x}", c as u32)).collect();
    format!("https://cdn.jsdelivr.net/gh/jdecked/twemoji@latest/assets/72x72/{}.png", code.join("-"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emojis_are_split_from_text_like_discord() {
        assert_eq!(split("x04000 🪽"), vec![Seg::Text("x04000 "), Seg::Emoji("🪽")]);
        // Un emoji con tono de piel y una familia (ZWJ) son un solo emoji.
        assert_eq!(split("a👍🏽b👨‍👩‍👧"), vec![Seg::Text("a"), Seg::Emoji("👍🏽"), Seg::Text("b"), Seg::Emoji("👨‍👩‍👧")]);
        // Los números no son emojis; 1️⃣ sí. ♡ se prueba como emoji: Twemoji no lo tiene, así
        // que al pintarlo se queda como texto.
        assert_eq!(split("1 ♡ 1️⃣"), vec![Seg::Text("1 "), Seg::Emoji("♡"), Seg::Text(" "), Seg::Emoji("1️⃣")]);
        assert_eq!(split("ファム"), vec![Seg::Text("ファム")]);
    }

    #[test]
    fn twemoji_file_names() {
        assert!(twemoji_url("🪽").ends_with("/1fabd.png"));
        // Sin unión ZWJ, el selector FE0F no va en el nombre; con ella, sí.
        assert!(twemoji_url("❤️").ends_with("/2764.png"));
        assert!(twemoji_url("❤️‍🔥").ends_with("/2764-fe0f-200d-1f525.png"));
        assert!(twemoji_url("👍🏽").ends_with("/1f44d-1f3fd.png"));
    }
}
