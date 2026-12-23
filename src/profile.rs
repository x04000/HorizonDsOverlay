//! Tu perfil de Discord para el inicio del panel: lo que enseña la tarjeta de perfil de Discord
//! (banner, avatar con marco, efecto de perfil, insignias, etiqueta de servidor…) y datos de
//! la cuenta. Todo sale de la caché local de Discord; no se pide nada a la red salvo las
//! imágenes, que están en el CDN público. El correo y el teléfono no se leen.

use crate::dcache::{snowflake_time, AvatarLook, CacheDb};
use chrono::{DateTime, Local};
use serde_json::Value;

/// Una capa del efecto de perfil: imagen (APNG) y dónde va, en píxeles de la tarjeta de
/// referencia de Discord.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectLayer {
    pub src: String,
    pub pos: [f32; 2],
    pub size: [f32; 2],
    pub z: i64,
    /// Cuándo aparece (ms desde que se abre la tarjeta) y cuánto dura su animación.
    pub start: f32,
    pub duration: f32,
    /// Se repite, esperando `loop_delay` ms entre una vez y la siguiente.
    pub looped: bool,
    pub loop_delay: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Effect {
    pub title: String,
    pub layers: Vec<EffectLayer>,
    /// Fotograma fijo: lo que queda cuando termina la animación.
    pub still: Option<String>,
    /// Versión para cuando las animaciones de Windows están apagadas.
    pub reduced: Option<String>,
}

impl Effect {
    /// Cuándo empieza cada capa en una sola pasada del efecto. Discord repite el fondo en
    /// bucle y saca las demás capas en alguna de sus vueltas: aquí cada capa se ve una vez, y
    /// las que se repiten caen en la primera vuelta del fondo (la capa en bucle que empieza
    /// en 0), así se ve el efecto completo una sola vez.
    fn starts(&self) -> Vec<f32> {
        let period = self.layers.iter().find(|l| l.looped && l.start <= 0.0).map(|l| l.duration + l.loop_delay.max(0.0)).filter(|p| *p > 0.0);
        self.layers
            .iter()
            .map(|l| match period {
                Some(p) if l.looped => l.start.max(0.0) % p,
                _ => l.start.max(0.0),
            })
            .collect()
    }

    /// Lo que dura la pasada: hasta que acaba la última capa.
    pub fn pass_ms(&self) -> f32 {
        self.layers.iter().zip(self.starts()).map(|(l, s)| s + l.duration).fold(0.0, f32::max)
    }

    /// Capas que se ven a `t` ms de empezar la pasada, con el instante de su animación (ms).
    /// Vacío al terminar la pasada.
    pub fn at(&self, t: f32) -> Vec<(usize, u64)> {
        if t < 0.0 || t >= self.pass_ms() {
            return vec![];
        }
        self.layers
            .iter()
            .zip(self.starts())
            .enumerate()
            .filter_map(|(i, (l, s))| {
                let local = t - s;
                (local >= 0.0 && local < l.duration).then_some((i, local as u64))
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Badge {
    pub icon: String,
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MyProfile {
    pub id: u64,
    pub name: String,
    pub username: String,
    pub look: Option<AvatarLook>,
    pub banner: Option<String>,
    /// Color del banner si no hay imagen.
    pub banner_color: Option<u32>,
    /// Colores del perfil (Nitro): fondo de la tarjeta en degradado.
    pub theme: Option<[u32; 2]>,
    /// Estilo de nombre: colores (hasta cuatro), fuente y efecto (ver `namefont`).
    pub name_colors: Vec<u32>,
    pub name_font: u8,
    pub name_effect: u8,
    pub pronouns: String,
    pub bio: String,
    /// Etiqueta de servidor: texto e imagen de la insignia.
    pub tag: Option<(String, Option<String>)>,
    pub badges: Vec<Badge>,
    pub effect: Option<Effect>,
    /// Placa de nombre: imagen fija y nombre.
    pub nameplate: Option<(String, String)>,
    pub created: Option<DateTime<Local>>,
    /// 0 sin Nitro, 1 Classic, 2 Nitro, 3 Basic.
    pub premium: u8,
    pub premium_since: Option<DateTime<Local>>,
    pub boost_since: Option<DateTime<Local>>,
    pub friends: usize,
    pub blocked: usize,
    pub incoming: usize,
    pub outgoing: usize,
    pub guilds: usize,
    /// Tipos de las cuentas conectadas (steam, spotify…).
    pub connections: Vec<String>,
    pub collectibles: usize,
    pub mfa: bool,
    pub verified: bool,
    /// Discord tiene guardado tu perfil completo (insignias, biografía, efecto). Lo guarda
    /// la primera vez que abres tu perfil.
    pub full: bool,
}

impl MyProfile {
    /// Máximo de servidores: 200 con Nitro, 100 si no.
    pub fn guild_limit(&self) -> usize {
        if self.premium == 2 {
            200
        } else {
            100
        }
    }

    /// Discord limita la lista de amigos a 1000.
    pub const FRIEND_LIMIT: usize = 1000;
}

fn id_of(v: &Value) -> Option<u64> {
    v.as_str().and_then(|s| s.parse().ok()).or_else(|| v.as_u64())
}

fn time(v: &Value) -> Option<DateTime<Local>> {
    v.as_str().and_then(|s| DateTime::parse_from_rfc3339(s).ok()).map(|d| d.with_timezone(&Local))
}

fn colors(v: &Value) -> Vec<u32> {
    v.as_array().map(|a| a.iter().filter_map(|c| c.as_u64().map(|c| c as u32)).collect()).unwrap_or_default()
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").trim().to_string()
}

/// El efecto de perfil equipado, buscado en tu colección (o en la tienda, si está en caché).
fn effect(collectibles: &Value, sku: &str) -> Option<Effect> {
    let owned = collectibles["owned"].as_array().into_iter().flatten();
    let products = collectibles["products"].as_object().into_iter().flat_map(|m| m.values());
    let item = owned
        .chain(products)
        .flat_map(|p| p["items"].as_array().into_iter().flatten().map(move |it| (p, it)))
        .find(|(p, it)| it["type"].as_u64() == Some(1) && (it["sku_id"].as_str() == Some(sku) || p["sku_id"].as_str() == Some(sku)))
        .map(|(_, it)| it)?;
    let mut layers: Vec<EffectLayer> = item["effects"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| {
            Some(EffectLayer {
                src: e["src"].as_str()?.to_string(),
                pos: [e["position"]["x"].as_f64().unwrap_or(0.0) as f32, e["position"]["y"].as_f64().unwrap_or(0.0) as f32],
                size: [e["width"].as_f64()? as f32, e["height"].as_f64()? as f32],
                z: e["zIndex"].as_i64().unwrap_or(0),
                start: e["start"].as_f64().unwrap_or(0.0) as f32,
                duration: e["duration"].as_f64().unwrap_or(0.0) as f32,
                looped: e["loop"].as_bool().unwrap_or(false),
                loop_delay: e["loopDelay"].as_f64().unwrap_or(0.0) as f32,
            })
        })
        .collect();
    layers.sort_by_key(|l| l.z);
    let src = |k: &str| item[k].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
    let (still, reduced) = (src("staticFrameSrc").or(src("reducedMotionSrc")), src("reducedMotionSrc").or(src("staticFrameSrc")));
    if layers.is_empty() && still.is_none() {
        return None;
    }
    Some(Effect { title: text(&item["title"]), layers, still, reduced })
}

pub fn read(db: &CacheDb) -> Option<MyProfile> {
    let me = db.get("meta", "me")?;
    let id = id_of(&me["id"])?;
    // Perfil global (sin servidor) que guarda Discord al abrir tu perfil.
    let profiles = db.get("meta", "domain.profiles").unwrap_or(Value::Null);
    let prof = profiles["profiles"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|p| id_of(&p["key"][0]) == Some(id) && p["key"][1].is_null())
        .map(|p| p["value"].clone())
        .unwrap_or(Value::Null);
    let up = &prof["user_profile"];
    let user = if prof["user"].is_object() { &prof["user"] } else { &me };

    let banner = up["banner"].as_str().or(user["banner"].as_str()).map(|h| {
        let ext = if h.starts_with("a_") { "gif" } else { "png" };
        format!("https://cdn.discordapp.com/banners/{id}/{h}.{ext}?size=600")
    });
    let theme = match colors(&up["theme_colors"]).as_slice() {
        [a, b, ..] => Some([*a, *b]),
        _ => None,
    };
    let tag = user["primary_guild"].as_object().filter(|g| g["identity_enabled"].as_bool() == Some(true)).and_then(|g| {
        let t = g.get("tag")?.as_str()?.to_string();
        let badge = match (g.get("identity_guild_id").and_then(id_of), g.get("badge").and_then(Value::as_str)) {
            (Some(gid), Some(b)) => Some(format!("https://cdn.discordapp.com/clan-badges/{gid}/{b}.png?size=32")),
            _ => None,
        };
        Some((t, badge))
    });
    let badges = prof["badges"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| Some(Badge { icon: format!("https://cdn.discordapp.com/badge-icons/{}.png", b["icon"].as_str()?), label: text(&b["description"]) }))
        .collect();
    let collectibles = db.get("meta", "domain.collectibles").unwrap_or(Value::Null);
    let effect = up["profile_effect"]["sku_id"].as_str().and_then(|s| effect(&collectibles, s));
    let nameplate = user["collectibles"]["nameplate"].as_object().and_then(|n| {
        let asset = n.get("asset")?.as_str()?;
        Some((format!("https://cdn.discordapp.com/assets/collectibles/{asset}static.png"), n.get("label").and_then(Value::as_str).unwrap_or("").to_string()))
    });

    // Relaciones: 1 amigo, 2 bloqueado, 3 solicitud recibida, 4 enviada.
    let (mut friends, mut blocked, mut incoming, mut outgoing) = (0, 0, 0, 0);
    for (_, r) in db.all("relationships") {
        match r["type"].as_u64() {
            Some(1) => friends += 1,
            Some(2) => blocked += 1,
            Some(3) => incoming += 1,
            Some(4) => outgoing += 1,
            _ => {}
        }
    }
    let connections = db.get("meta", "domain.connections").unwrap_or(Value::Null);
    let mut connections: Vec<String> = connections["accounts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|a| a["revoked"].as_bool() != Some(true))
        .filter_map(|a| a["type"].as_str().map(str::to_owned))
        .collect();
    if connections.is_empty() {
        connections = prof["connected_accounts"].as_array().into_iter().flatten().filter_map(|a| a["type"].as_str().map(str::to_owned)).collect();
    }
    connections.sort();
    connections.dedup();

    let look = db.avatar_look(None, id);
    // La tarjeta pinta el avatar a ~90 px: se pide más grande que en las listas.
    let look = AvatarLook {
        avatar: look.avatar.replace("size=128", "size=256"),
        deco: look.deco.map(|d| crate::dcache::Deco { still: d.still.replace("size=96", "size=240"), moving: d.moving.replace("size=96", "size=240"), ..d }),
        ..look
    };
    let shown = text(&user["global_name"]);
    Some(MyProfile {
        id,
        name: if shown.is_empty() { text(&user["username"]) } else { shown },
        username: text(&user["username"]),
        look: Some(look),
        banner,
        banner_color: up["accent_color"].as_u64().or(user["accent_color"].as_u64()).map(|c| c as u32),
        theme,
        name_colors: colors(&user["display_name_styles"]["colors"]),
        name_font: user["display_name_styles"]["font_id"].as_u64().unwrap_or(11) as u8,
        name_effect: user["display_name_styles"]["effect_id"].as_u64().unwrap_or(1) as u8,
        pronouns: text(&up["pronouns"]),
        bio: text(&up["bio"]),
        tag,
        badges,
        effect,
        nameplate,
        created: snowflake_time(id),
        premium: prof["premium_type"].as_u64().or(me["premium_type"].as_u64()).unwrap_or(0) as u8,
        premium_since: time(&prof["premium_since"]),
        boost_since: time(&prof["premium_guild_since"]),
        friends,
        blocked,
        incoming,
        outgoing,
        guilds: db.keys("guilds").len(),
        connections,
        collectibles: collectibles["owned"].as_array().map_or(0, |a| a.len()),
        mfa: me["mfa_enabled"].as_bool().unwrap_or(false),
        verified: me["verified"].as_bool().unwrap_or(false),
        full: prof.is_object(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn finds_the_equipped_profile_effect_in_the_collection() {
        let col = json!({
            "owned": [{"sku_id": "9", "items": [{"type": 1, "sku_id": "9", "title": "Nieve", "reducedMotionSrc": "still.png",
                "effects": [{"src": "top.png", "width": 450.0, "height": 880.0, "position": {"x": 0.0, "y": 0.0}, "zIndex": 2},
                            {"src": "back.png", "width": 450.0, "height": 880.0, "position": {"x": 0.0, "y": 10.0}, "zIndex": 1}]}]},
                      {"sku_id": "5", "items": [{"type": 0, "sku_id": "5", "asset": "a_deco"}]}]
        });
        let e = effect(&col, "9").unwrap();
        assert_eq!(e.title, "Nieve");
        assert_eq!(e.layers.iter().map(|l| l.src.as_str()).collect::<Vec<_>>(), ["back.png", "top.png"]);
        assert_eq!(e.layers[0].pos, [0.0, 10.0]);
        assert_eq!(e.reduced.as_deref(), Some("still.png"));
        assert!(effect(&col, "5").is_none());
        assert!(effect(&col, "404").is_none());
    }

    #[test]
    fn effect_timeline_follows_discord() {
        // Los tiempos del efecto «Shooting Stars»: un fondo que se repite sin pausa y una
        // estrella que sale a los 5,76 s y se repite cada 2,88 + 4,32 s.
        let layer = |start, looped, delay| EffectLayer { src: String::new(), pos: [0.0; 2], size: [450.0, 880.0], z: 0, start, duration: 2880.0, looped, loop_delay: delay };
        let e = Effect { title: String::new(), layers: vec![layer(0.0, true, 0.0), layer(5760.0, true, 4320.0)], still: None, reduced: None };
        // Una sola pasada: el fondo una vez y la estrella encima, juntos.
        assert_eq!(e.pass_ms(), 2880.0);
        assert_eq!(e.at(100.0), vec![(0, 100), (1, 100)]);
        assert_eq!(e.at(2000.0), vec![(0, 2000), (1, 2000)]);
        // Terminada la pasada no queda ninguna capa: no se repite.
        assert!(e.at(2880.0).is_empty());
        assert!(e.at(6000.0).is_empty());
        // Una capa que no se repite sale en su momento.
        let intro = Effect { layers: vec![layer(0.0, true, 0.0), layer(4000.0, false, 0.0)], ..e.clone() };
        assert_eq!(intro.pass_ms(), 6880.0);
        assert_eq!(intro.at(5000.0), vec![(1, 1000)]);
    }
}
