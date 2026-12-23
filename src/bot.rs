//! "User App" de Discord: comandos que se instalan en tu cuenta (no en un servidor)
//! y se pueden usar en cualquier DM, grupo o servidor. Es una aplicación oficial con
//! su propio token de bot: nada de self-bots ni de automatizar tu cuenta.

use crate::clipboard::fix_url;
use crate::config::{ClipboardCfg, Reminder, SavedMessage};
use crate::state::{ServiceStatus, SharedRef, ToastKind};
use crate::util;
use serenity::all::*;
use serenity::async_trait;
use std::sync::{Arc, Mutex, OnceLock};

static STOP: Mutex<Option<tokio::sync::oneshot::Sender<()>>> = Mutex::new(None);
static HTTP: Mutex<Option<Arc<Http>>> = Mutex::new(None);

pub fn http_client() -> &'static reqwest::Client {
    static C: OnceLock<reqwest::Client> = OnceLock::new();
    C.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(concat!("HorizonDsOverlay/", env!("CARGO_PKG_VERSION")))
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .expect("http client")
    })
}

pub fn invite_url(app_id: u64) -> String {
    format!("https://discord.com/oauth2/authorize?client_id={app_id}&integration_type=1&scope=applications.commands")
}

/// Gestionar y crear expresiones (emojis y stickers): lo único que necesita el bot para
/// copiar emojis a un servidor.
const EXPRESSIONS: u64 = (1 << 30) | (1 << 43);

/// Enlace para añadir el bot a un servidor tuyo con permiso para crear emojis.
pub fn guild_invite_url(app_id: u64) -> String {
    format!("https://discord.com/oauth2/authorize?client_id={app_id}&integration_type=0&scope=bot&permissions={EXPRESSIONS}")
}

/// Servidores en los que está tu bot: (id, nombre, puede crear emojis).
pub async fn bot_guilds() -> Result<Vec<(u64, String, bool)>, String> {
    let http = HTTP.lock().unwrap().clone().ok_or(tr!("El bot no está conectado."))?;
    let list = http.get_guilds(None, Some(200)).await.map_err(|e| e.to_string())?;
    Ok(list
        .into_iter()
        .map(|g| {
            let p = g.permissions.bits();
            let can = p & EXPRESSIONS != 0 || g.permissions.administrator();
            (g.id.get(), g.name, can)
        })
        .collect())
}

/// Sube un emoji a un servidor con el bot. `bytes` es la imagen (PNG o GIF, máx. 256 KB).
pub async fn upload_emoji(guild: u64, name: &str, bytes: &[u8], animated: bool) -> Result<(), String> {
    use base64::Engine;
    let http = HTTP.lock().unwrap().clone().ok_or(tr!("El bot no está conectado."))?;
    if bytes.len() > 256 * 1024 {
        return Err(tr!("pesa {} KB y Discord admite como mucho 256 KB", bytes.len() / 1024));
    }
    let mime = if animated { "image/gif" } else { "image/png" };
    let image = format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes));
    let body = serde_json::json!({ "name": name, "image": image });
    http.create_emoji(GuildId::new(guild), &body, Some("Copiado con Horizon dsOverlay")).await.map(|_| ()).map_err(|e| match e {
        serenity::Error::Http(HttpError::UnsuccessfulRequest(r)) => r.error.message,
        e => e.to_string(),
    })
}

pub fn start(shared: SharedRef, rt: &tokio::runtime::Handle, token: String) {
    if shared.bot_running.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    rt.spawn(async move {
        run(shared.clone(), token).await;
        shared.bot_running.store(false, std::sync::atomic::Ordering::SeqCst);
        *HTTP.lock().unwrap() = None;
        let mut r = shared.rt();
        if r.bot != ServiceStatus::Error {
            r.bot = ServiceStatus::Off;
        }
        drop(r);
        shared.repaint();
    });
}

pub fn stop() {
    if let Some(tx) = STOP.lock().unwrap().take() {
        let _ = tx.send(());
    }
}

fn set_status(shared: &SharedRef, s: ServiceStatus) {
    shared.rt().bot = s;
    shared.repaint();
}

async fn run(shared: SharedRef, token: String) {
    set_status(&shared, ServiceStatus::Connecting);
    let handler = Handler { shared: shared.clone(), token: token.clone() };
    let mut client = match Client::builder(&token, GatewayIntents::empty()).event_handler(handler).await {
        Ok(c) => c,
        Err(e) => {
            shared.log(format!("Bot: no se pudo crear el cliente: {e}"));
            set_status(&shared, ServiceStatus::Error);
            return;
        }
    };
    *HTTP.lock().unwrap() = Some(client.http.clone());
    let (tx, rx) = tokio::sync::oneshot::channel();
    *STOP.lock().unwrap() = Some(tx);
    let manager = client.shard_manager.clone();
    tokio::select! {
        r = client.start() => {
            if let Err(e) = r {
                shared.log(format!("Bot desconectado: {e}"));
                set_status(&shared, ServiceStatus::Error);
                return;
            }
        }
        _ = rx => {
            manager.shutdown_all().await;
            shared.log("Bot detenido");
        }
    }
    set_status(&shared, ServiceStatus::Off);
}

/// Envía un DM con el texto del recordatorio (si el bot está conectado).
pub async fn dm_user(user_id: u64, text: String) -> Result<(), String> {
    let http = HTTP.lock().unwrap().clone().ok_or(tr!("bot desconectado"))?;
    let channel = UserId::new(user_id).create_dm_channel(&http).await.map_err(|e| e.to_string())?;
    channel.say(&http, text).await.map_err(|e| e.to_string())?;
    Ok(())
}

struct Handler {
    shared: SharedRef,
    token: String,
}

const EVERYWHERE: &str = r#""integration_types":[0,1],"contexts":[0,1,2]"#;

/// Lo que incluye la app, para el panel: (cómo se usa, qué hace). Slash primero; luego los
/// del menú contextual (clic derecho → Apps).
pub const HELP: &[(&str, &str)] = &[
    ("/timestamp", trk!("Fecha que cada uno ve en su zona horaria")),
    ("/remind", trk!("Recordatorio en el overlay y por DM")),
    ("/poll", trk!("Encuesta nativa de Discord (2 a 10 opciones)")),
    ("/translate", trk!("Traduce un texto, solo para ti o para todos")),
    ("/convert", trk!("Unidades: longitud, peso, volumen, velocidad, datos, tiempo y temperatura")),
    ("/calc", trk!("Calculadora")),
    (trk!("/roll  /choose  /coin"), trk!("Dados, elección y moneda al azar")),
    ("/text", trk!("Spoilers, aLtErNaDo, ᴠᴇʀsᴀʟɪᴛᴀs y otros estilos")),
    ("/snippet", trk!("Envía un snippet (con autocompletado)")),
    ("/fx", trk!("Arregla un enlace para que se incruste")),
    (trk!("/userinfo  /avatar"), trk!("Fecha de creación de la cuenta, ID, avatar y banner")),
    ("/emoji", trk!("Imagen de un emoji de servidor a tamaño completo")),
    ("/color", trk!("Muestra un color")),
    ("/password", trk!("Contraseña segura que solo ves tú")),
    (trk!("Ver avatar · Info de usuario"), trk!("Clic derecho en un usuario → Apps")),
    (trk!("Traducir · Ver en bruto"), trk!("Clic derecho en un mensaje → Apps")),
    (trk!("Arreglar enlaces"), trk!("Responde con los enlaces del mensaje ya arreglados")),
    (trk!("Guardar mensaje"), trk!("Lo guarda en Utilidades → Guardados")),
    (trk!("Recordar en 1h"), trk!("Te avisa de un mensaje dentro de una hora")),
];

fn command_defs() -> serde_json::Value {
    // Las opciones de /text salen de la misma lista que la pestaña Utilidades.
    let text_choices = util::TEXT_FX.iter().enumerate().map(|(i, (_, name))| format!(r#"{{"name":{},"value":{i}}}"#, serde_json::Value::from(*name))).collect::<Vec<_>>().join(",");
    let json = format!(
        r#"[
  {{"name":"timestamp","type":1,"description":"Crea una marca de tiempo que cada uno ve en su zona horaria",{EVERYWHERE},
    "options":[
      {{"name":"cuando","type":3,"required":true,"description":"p. ej. 'en 2h', '18:30', 'mañana 10:00', '24/12 21:00'"}},
      {{"name":"formato","type":3,"required":false,"description":"Si lo eliges, se publica directamente","choices":[
        {{"name":"Relativo (dentro de 2 horas)","value":"R"}},{{"name":"Hora (18:30)","value":"t"}},
        {{"name":"Fecha (24/12/2026)","value":"d"}},{{"name":"Fecha larga","value":"D"}},
        {{"name":"Fecha y hora","value":"f"}},{{"name":"Completo","value":"F"}}]}}]}},
  {{"name":"calc","type":1,"description":"Calculadora (+ - * / ^ %, sqrt, sin, log, pi…)",{EVERYWHERE},
    "options":[{{"name":"expresion","type":3,"required":true,"description":"p. ej. (2+3)^2 / 4"}},
               {{"name":"privado","type":5,"required":false,"description":"Solo lo ves tú"}}]}},
  {{"name":"roll","type":1,"description":"Tira dados",{EVERYWHERE},
    "options":[{{"name":"dados","type":3,"required":false,"description":"p. ej. 2d6+3 (por defecto 1d20)"}}]}},
  {{"name":"choose","type":1,"description":"Elige al azar entre varias opciones",{EVERYWHERE},
    "options":[{{"name":"opciones","type":3,"required":true,"description":"Separadas por comas o |"}}]}},
  {{"name":"remind","type":1,"description":"Te recuerda algo (aviso en el overlay y por DM)",{EVERYWHERE},
    "options":[{{"name":"cuando","type":3,"required":true,"description":"p. ej. '20m', '1h30m', 'mañana 9:00'"}},
               {{"name":"texto","type":3,"required":true,"description":"Qué recordarte"}}]}},
  {{"name":"snippet","type":1,"description":"Envía uno de tus snippets del panel",{EVERYWHERE},
    "options":[{{"name":"nombre","type":3,"required":true,"autocomplete":true,"description":"Nombre del snippet"}}]}},
  {{"name":"fx","type":1,"description":"Arregla un enlace para que se incruste bien y sin rastreadores",{EVERYWHERE},
    "options":[{{"name":"enlace","type":3,"required":true,"description":"Enlace de X, Instagram, TikTok, Reddit…"}}]}},
  {{"name":"color","type":1,"description":"Muestra un color y sus valores",{EVERYWHERE},
    "options":[{{"name":"hex","type":3,"required":true,"description":"p. ej. #7c6cff"}}]}},
  {{"name":"avatar","type":1,"description":"Avatar y banner a máxima resolución",{EVERYWHERE},
    "options":[{{"name":"usuario","type":6,"required":false,"description":"Por defecto, tú"}}]}},
  {{"name":"poll","type":1,"description":"Encuesta nativa de Discord",{EVERYWHERE},
    "options":[{{"name":"pregunta","type":3,"required":true,"max_length":300,"description":"Qué preguntas"}},
               {{"name":"opciones","type":3,"required":true,"description":"De 2 a 10, separadas por comas o |"}},
               {{"name":"horas","type":4,"required":false,"min_value":1,"max_value":768,"description":"Cuánto dura (por defecto 24 h)"}},
               {{"name":"varias","type":5,"required":false,"description":"Se puede votar más de una"}}]}},
  {{"name":"translate","type":1,"description":"Traduce un texto",{EVERYWHERE},
    "options":[{{"name":"texto","type":3,"required":true,"description":"Lo que quieres traducir"}},
               {{"name":"a","type":3,"required":false,"description":"Idioma (por defecto el de Ajustes)","choices":[
                 {{"name":"Español","value":"es"}},{{"name":"Inglés","value":"en"}},{{"name":"Francés","value":"fr"}},
                 {{"name":"Alemán","value":"de"}},{{"name":"Italiano","value":"it"}},{{"name":"Portugués","value":"pt"}},
                 {{"name":"Japonés","value":"ja"}},{{"name":"Coreano","value":"ko"}},{{"name":"Chino","value":"zh-CN"}},
                 {{"name":"Ruso","value":"ru"}},{{"name":"Catalán","value":"ca"}}]}},
               {{"name":"publico","type":5,"required":false,"description":"Que lo vean todos (por defecto solo tú)"}}]}},
  {{"name":"userinfo","type":1,"description":"Cuándo se creó una cuenta, su ID y su perfil",{EVERYWHERE},
    "options":[{{"name":"usuario","type":6,"required":false,"description":"Por defecto, tú"}}]}},
  {{"name":"convert","type":1,"description":"Convierte unidades (km, mi, kg, lb, °C, °F, GB, h…)",{EVERYWHERE},
    "options":[{{"name":"valor","type":10,"required":true,"description":"Cantidad"}},
               {{"name":"de","type":3,"required":true,"autocomplete":true,"description":"Unidad de origen"}},
               {{"name":"a","type":3,"required":true,"autocomplete":true,"description":"Unidad de destino"}}]}},
  {{"name":"text","type":1,"description":"Transforma un texto (spoilers, aLtErNaDo, ᴠᴇʀsᴀʟɪᴛᴀs…)",{EVERYWHERE},
    "options":[{{"name":"estilo","type":4,"required":true,"description":"Cómo transformarlo","choices":[{text_choices}]}},
               {{"name":"texto","type":3,"required":true,"description":"El texto"}}]}},
  {{"name":"coin","type":1,"description":"Lanza una moneda",{EVERYWHERE}}},
  {{"name":"password","type":1,"description":"Genera una contraseña segura (solo la ves tú)",{EVERYWHERE},
    "options":[{{"name":"longitud","type":4,"required":false,"min_value":8,"max_value":128,"description":"Caracteres (por defecto 20)"}},
               {{"name":"simbolos","type":5,"required":false,"description":"Incluir símbolos (por defecto sí)"}}]}},
  {{"name":"emoji","type":1,"description":"Imagen de un emoji de servidor a tamaño completo",{EVERYWHERE},
    "options":[{{"name":"emoji","type":3,"required":true,"description":"Pega o escribe el emoji"}}]}},
  {{"name":"Ver avatar","type":2,{EVERYWHERE}}},
  {{"name":"Info de usuario","type":2,{EVERYWHERE}}},
  {{"name":"Traducir","type":3,{EVERYWHERE}}},
  {{"name":"Guardar mensaje","type":3,{EVERYWHERE}}},
  {{"name":"Recordar en 1h","type":3,{EVERYWHERE}}},
  {{"name":"Ver en bruto","type":3,{EVERYWHERE}}},
  {{"name":"Arreglar enlaces","type":3,{EVERYWHERE}}}
]"#
    );
    let mut v: serde_json::Value = serde_json::from_str(&json).expect("command json");
    localize(&mut v);
    v
}

/// Locales de Discord de cada idioma del programa (el español es el texto por defecto).
const LOCALES: [(crate::i18n::Lang, &[&str]); 9] = [
    (crate::i18n::Lang::En, &["en-US", "en-GB"]),
    (crate::i18n::Lang::Pt, &["pt-BR"]),
    (crate::i18n::Lang::Fr, &["fr"]),
    (crate::i18n::Lang::De, &["de"]),
    (crate::i18n::Lang::It, &["it"]),
    (crate::i18n::Lang::Ja, &["ja"]),
    (crate::i18n::Lang::Zh, &["zh-CN", "zh-TW"]),
    (crate::i18n::Lang::Ko, &["ko"]),
    (crate::i18n::Lang::Ru, &["ru"]),
];

/// Lo que Discord deja traducir de cada comando: (objeto JSON, campo, clave en las tablas).
/// Las descripciones, los nombres de los comandos de menú contextual y de las opciones a
/// elegir se buscan tal cual; los nombres de las opciones (minúsculas, sin espacios), con
/// `opción:` delante para no mezclarlos con textos sueltos iguales.
#[cfg(test)]
fn localizable(v: &serde_json::Value, out: &mut Vec<String>) {
    let Some(a) = v.as_array() else { return };
    for c in a {
        if c["type"] != 1 {
            out.extend(c["name"].as_str().map(String::from));
        }
        out.extend(c["description"].as_str().map(String::from));
        for o in c["options"].as_array().into_iter().flatten() {
            out.extend(o["name"].as_str().map(|n| format!("opción:{n}")));
            out.extend(o["description"].as_str().map(String::from));
            for ch in o["choices"].as_array().into_iter().flatten() {
                out.extend(ch["name"].as_str().map(String::from));
            }
        }
    }
}

/// Añade `name_localizations` y `description_localizations`: cada persona ve los comandos en
/// el idioma de su Discord. El nombre de base no cambia, que es con el que llegan.
fn localize(v: &mut serde_json::Value) {
    fn add(obj: &mut serde_json::Value, field: &str, key: &str) {
        let mut map = serde_json::Map::new();
        for (lang, locales) in LOCALES {
            if let Some(t) = crate::i18n::lookup(lang, key) {
                for l in locales {
                    map.insert(l.to_string(), t.into());
                }
            }
        }
        if !map.is_empty() {
            obj[format!("{field}_localizations")] = map.into();
        }
    }
    let Some(a) = v.as_array_mut() else { return };
    for c in a {
        if c["type"] != 1 {
            if let Some(n) = c["name"].as_str().map(String::from) {
                add(c, "name", &n);
            }
        }
        if let Some(d) = c["description"].as_str().map(String::from) {
            add(c, "description", &d);
        }
        for o in c["options"].as_array_mut().into_iter().flatten() {
            if let Some(n) = o["name"].as_str().map(String::from) {
                add(o, "name", &format!("opción:{n}"));
            }
            if let Some(d) = o["description"].as_str().map(String::from) {
                add(o, "description", &d);
            }
            for ch in o["choices"].as_array_mut().into_iter().flatten() {
                if let Some(n) = ch["name"].as_str().map(String::from) {
                    add(ch, "name", &n);
                }
            }
        }
    }
}

/// Las claves de las traducciones de los comandos (para los tests de las tablas).
#[cfg(test)]
pub fn command_keys() -> Vec<String> {
    let mut out = Vec::new();
    let mut json = command_defs();
    // Sin las traducciones ya añadidas: solo los textos de base.
    if let Some(a) = json.as_array_mut() {
        for c in a {
            strip(c);
        }
    }
    fn strip(v: &mut serde_json::Value) {
        if let Some(o) = v.as_object_mut() {
            o.remove("name_localizations");
            o.remove("description_localizations");
            for (_, x) in o.iter_mut() {
                strip(x);
            }
        } else if let Some(a) = v.as_array_mut() {
            for x in a {
                strip(x);
            }
        }
    }
    localizable(&json, &mut out);
    out.sort();
    out.dedup();
    out
}

async fn register_commands(token: &str, app_id: u64) -> Result<usize, String> {
    let res = http_client()
        .put(format!("https://discord.com/api/v10/applications/{app_id}/commands"))
        .header("Authorization", format!("Bot {token}"))
        .json(&command_defs())
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        let status = res.status();
        let body = res.text().await.unwrap_or_default();
        return Err(format!("{status}: {body}"));
    }
    let v: serde_json::Value = res.json().await.map_err(|e| e.to_string())?;
    Ok(v.as_array().map_or(0, |a| a.len()))
}

#[async_trait]
impl EventHandler for Handler {
    async fn ready(&self, _ctx: Context, ready: Ready) {
        let app_id = ready.application.id.get();
        {
            let mut rt = self.shared.rt();
            rt.bot = ServiceStatus::On;
            rt.bot_user = ready.user.name.clone();
            rt.bot_app_id = app_id;
        }
        self.shared.log(format!("Bot conectado como {}", ready.user.name));
        match register_commands(&self.token, app_id).await {
            Ok(n) => self.shared.log(format!("{n} comandos registrados (pueden tardar un poco en aparecer)")),
            Err(e) => self.shared.log(format!("Error registrando comandos: {e}")),
        }
    }

    async fn interaction_create(&self, ctx: Context, interaction: Interaction) {
        match interaction {
            Interaction::Command(cmd) => {
                if !self.allowed(cmd.user.id) {
                    let _ = respond(&ctx, &cmd, tr!("Esta app es privada.").into(), true).await;
                    return;
                }
                if let Err(e) = self.command(&ctx, &cmd).await {
                    self.shared.log(format!("/{}: {e}", cmd.data.name));
                }
            }
            Interaction::Autocomplete(ac) => self.autocomplete(&ctx, &ac).await,
            _ => {}
        }
    }
}

fn opt_str(cmd: &CommandInteraction, name: &str) -> Option<String> {
    cmd.data.options.iter().find(|o| o.name == name).and_then(|o| o.value.as_str()).map(str::to_owned)
}

fn opt_bool(cmd: &CommandInteraction, name: &str) -> Option<bool> {
    cmd.data.options.iter().find(|o| o.name == name).and_then(|o| o.value.as_bool())
}

fn opt_int(cmd: &CommandInteraction, name: &str) -> Option<i64> {
    cmd.data.options.iter().find(|o| o.name == name).and_then(|o| o.value.as_i64())
}

fn opt_num(cmd: &CommandInteraction, name: &str) -> Option<f64> {
    cmd.data.options.iter().find(|o| o.name == name).and_then(|o| o.value.as_f64())
}

/// Usuario de una opción (o el que usa el comando).
fn opt_user(cmd: &CommandInteraction, name: &str) -> User {
    cmd.data
        .options
        .iter()
        .find(|o| o.name == name)
        .and_then(|o| o.value.as_user_id())
        .and_then(|id| cmd.data.resolved.users.get(&id).cloned())
        .unwrap_or_else(|| cmd.user.clone())
}

/// Ficha de una cuenta: lo que da Discord de cualquier usuario sin pedir nada más.
fn userinfo_embed(user: &User, banner: Option<String>) -> CreateEmbed {
    let created = user.id.created_at().unix_timestamp();
    let avatar = user.avatar_url().unwrap_or_else(|| user.default_avatar_url());
    let mut e = CreateEmbed::new()
        .title(user.global_name.clone().unwrap_or_else(|| user.name.clone()))
        .thumbnail(avatar)
        .color(user.accent_colour.map_or(ACCENT, |c| c.0))
        .field(tr!("Usuario"), format!("@{}", user.name), true)
        .field("ID", format!("`{}`", user.id.get()), true)
        .field(tr!("Cuenta creada"), format!("<t:{}:D> (<t:{}:R>)", created, created), false)
        .field(tr!("Perfil"), format!("<@{}>", user.id.get()), true);
    if user.bot {
        e = e.field(tr!("Tipo"), "Bot", true);
    }
    if let Some(b) = banner {
        e = e.image(b);
    }
    e
}

/// Enlaces de un texto (lo que empieza por http:// o https:// hasta el siguiente espacio).
fn links(text: &str) -> Vec<&str> {
    text.split(|c: char| c.is_whitespace() || c == '<' || c == '>').filter(|w| w.starts_with("https://") || w.starts_with("http://")).collect()
}

async fn respond(ctx: &Context, cmd: &CommandInteraction, content: String, ephemeral: bool) -> serenity::Result<()> {
    let msg = CreateInteractionResponseMessage::new().content(content).ephemeral(ephemeral);
    cmd.create_response(&ctx.http, CreateInteractionResponse::Message(msg)).await
}

async fn respond_embed(ctx: &Context, cmd: &CommandInteraction, embed: CreateEmbed, ephemeral: bool) -> serenity::Result<()> {
    let msg = CreateInteractionResponseMessage::new().embed(embed).ephemeral(ephemeral);
    cmd.create_response(&ctx.http, CreateInteractionResponse::Message(msg)).await
}

const ACCENT: u32 = 0x7C6CFF;

fn avatar_embed(user: &User, banner: Option<String>) -> CreateEmbed {
    let avatar = user.avatar_url().unwrap_or_else(|| user.default_avatar_url()).replace("size=1024", "size=4096");
    let mut desc = format!("[Avatar]({})", avatar);
    if let Some(b) = &banner {
        desc.push_str(&tr!(" · [Banner]({})", b));
    }
    let mut e = CreateEmbed::new().title(user.name.clone()).description(desc).image(avatar).color(ACCENT);
    if let Some(b) = banner {
        e = e.thumbnail(b);
    }
    e
}

async fn user_banner(ctx: &Context, id: UserId) -> Option<String> {
    ctx.http.get_user(id).await.ok()?.banner_url().map(|b| b.replace("size=1024", "size=4096"))
}

fn message_link(cmd: &CommandInteraction, msg: &Message) -> String {
    let guild = cmd.guild_id.map_or("@me".to_string(), |g| g.get().to_string());
    format!("https://discord.com/channels/{guild}/{}/{}", msg.channel_id.get(), msg.id.get())
}

fn message_text(msg: &Message) -> String {
    let mut text = msg.content.clone();
    for a in &msg.attachments {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&a.url);
    }
    text
}

pub async fn translate(text: &str, to: &str) -> Result<(String, String), String> {
    let res: serde_json::Value = http_client()
        .get("https://translate.googleapis.com/translate_a/single")
        .query(&[("client", "gtx"), ("sl", "auto"), ("tl", to), ("dt", "t"), ("q", text)])
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let out: String = res
        .get(0)
        .and_then(|v| v.as_array())
        .map(|parts| parts.iter().filter_map(|p| p.get(0)?.as_str()).collect())
        .ok_or(tr!("respuesta inesperada del traductor"))?;
    let from = res.get(2).and_then(|v| v.as_str()).unwrap_or("?").to_string();
    Ok((out, from))
}

fn all_fixes() -> ClipboardCfg {
    ClipboardCfg {
        enabled: true,
        strip_trackers: true,
        twitter: true,
        instagram: true,
        tiktok: true,
        reddit: true,
        bluesky: true,
        notify: false,
    }
}

fn parse_hex(s: &str) -> Option<u32> {
    let h = s.trim().trim_start_matches('#');
    let h = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h.to_string() };
    (h.len() == 6).then(|| u32::from_str_radix(&h, 16).ok()).flatten()
}

impl Handler {
    fn allowed(&self, user: UserId) -> bool {
        let cfg = self.shared.cfg();
        if !cfg.bot.owner_only {
            return true;
        }
        match cfg.bot.owner_id.trim().parse::<u64>() {
            Ok(owner) => owner == user.get(),
            Err(_) => true,
        }
    }

    fn add_reminder(&self, due: i64, text: String, user: u64) {
        let id = self.shared.next_id();
        self.shared.edit_cfg(|c| c.reminders.push(Reminder { id, due, text, user_id: Some(user) }));
    }

    async fn autocomplete(&self, ctx: &Context, ac: &CommandInteraction) {
        let typed = ac.data.autocomplete().map(|o| o.value.to_lowercase()).unwrap_or_default();
        let names: Vec<String> = if ac.data.name == "convert" {
            // Unidades; en «a», solo las de la misma magnitud que «de».
            let kind = opt_str(ac, "de").and_then(|d| util::unit(&d)).map(|u| u.2).filter(|_| ac.data.autocomplete().is_some_and(|o| o.name == "a"));
            util::UNITS
                .iter()
                .filter(|u| kind.is_none_or(|k| u.2 == k))
                .filter(|u| typed.is_empty() || u.0.to_lowercase().starts_with(&typed) || u.1.iter().any(|a| a.starts_with(&typed)))
                .take(25)
                .map(|u| u.0.to_string())
                .collect()
        } else {
            self.shared
                .cfg()
                .snippets
                .iter()
                .filter(|s| s.name.to_lowercase().contains(&typed))
                .take(25)
                .map(|s| s.name.chars().take(100).collect())
                .collect()
        };
        let mut resp = CreateAutocompleteResponse::new();
        for n in names {
            resp = resp.add_string_choice(n.clone(), n);
        }
        let _ = ac.create_response(&ctx.http, CreateInteractionResponse::Autocomplete(resp)).await;
    }

    async fn command(&self, ctx: &Context, cmd: &CommandInteraction) -> serenity::Result<()> {
        let name = cmd.data.name.as_str();
        self.shared.log(format!("{} usó /{}", cmd.user.name, name));
        match name {
            "timestamp" => {
                let input = opt_str(cmd, "cuando").unwrap_or_default();
                let Some(dt) = util::parse_when(&input) else {
                    return respond(ctx, cmd, tr!("No entiendo «{}». Prueba con `en 2h`, `18:30` o `24/12 21:00`.", input), true).await;
                };
                let ts = dt.timestamp();
                if let Some(f) = opt_str(cmd, "formato") {
                    return respond(ctx, cmd, format!("<t:{ts}:{f}>"), false).await;
                }
                let lines: Vec<String> =
                    util::TS_FORMATS.iter().map(|(f, label)| format!("**{}:** <t:{ts}:{f}>\n`<t:{ts}:{f}>`", crate::i18n::tr(label))).collect();
                respond(ctx, cmd, lines.join("\n"), true).await
            }
            "calc" => {
                let expr = opt_str(cmd, "expresion").unwrap_or_default();
                let private = opt_bool(cmd, "privado").unwrap_or(false);
                match util::calc(&expr) {
                    Ok(v) => respond(ctx, cmd, format!("`{expr}` = **{}**", util::fmt_num(v)), private).await,
                    Err(e) => respond(ctx, cmd, tr!("Error: {}", e), true).await,
                }
            }
            "roll" => {
                let spec = opt_str(cmd, "dados").unwrap_or_else(|| "1d20".into());
                match util::roll(&spec) {
                    Ok((rolls, m, total)) => {
                        let list = rolls.iter().map(|r| r.to_string()).collect::<Vec<_>>().join(", ");
                        let modtxt = match m {
                            0 => String::new(),
                            m if m > 0 => format!(" + {m}"),
                            m => format!(" − {}", -m),
                        };
                        respond(ctx, cmd, format!("`{spec}` → [{list}]{modtxt} = **{total}**"), false).await
                    }
                    Err(e) => respond(ctx, cmd, tr!("Error: {}", e), true).await,
                }
            }
            "choose" => {
                use rand::seq::SliceRandom;
                let raw = opt_str(cmd, "opciones").unwrap_or_default();
                let opts = util::split_options(&raw);
                if opts.len() < 2 {
                    return respond(ctx, cmd, tr!("Dame al menos dos opciones separadas por comas.").into(), true).await;
                }
                let pick = opts.choose(&mut rand::thread_rng()).copied().unwrap_or_default();
                respond(ctx, cmd, tr!("Entre {} opciones elijo **{}**", opts.len(), pick), false).await
            }
            "remind" => {
                let when = opt_str(cmd, "cuando").unwrap_or_default();
                let text = opt_str(cmd, "texto").unwrap_or_default();
                let Some(dt) = util::parse_when(&when).filter(|d| *d > chrono::Local::now()) else {
                    return respond(ctx, cmd, tr!("No entiendo «{}» (o ya ha pasado).", when), true).await;
                };
                self.add_reminder(dt.timestamp(), text.clone(), cmd.user.id.get());
                respond(ctx, cmd, tr!("Te lo recordaré <t:{}:R>: {}", dt.timestamp(), text), true).await
            }
            "snippet" => {
                let name = opt_str(cmd, "nombre").unwrap_or_default();
                let text = self.shared.cfg().snippets.iter().find(|s| s.name.eq_ignore_ascii_case(&name)).map(|s| s.text.clone());
                match text {
                    Some(t) => respond(ctx, cmd, t, false).await,
                    None => respond(ctx, cmd, tr!("No hay ningún snippet llamado «{}».", name), true).await,
                }
            }
            "fx" => {
                let link = opt_str(cmd, "enlace").unwrap_or_default();
                match fix_url(&link, &all_fixes()) {
                    Some(fixed) => respond(ctx, cmd, fixed, false).await,
                    None => respond(ctx, cmd, tr!("Ese enlace ya está bien (o no lo reconozco).").into(), true).await,
                }
            }
            "color" => {
                let input = opt_str(cmd, "hex").unwrap_or_default();
                let Some(c) = parse_hex(&input) else {
                    return respond(ctx, cmd, tr!("Formato: `#RRGGBB` o `#RGB`").into(), true).await;
                };
                let (r, g, b) = ((c >> 16) & 255, (c >> 8) & 255, c & 255);
                let embed = CreateEmbed::new()
                    .title(format!("#{c:06X}"))
                    .description(format!("RGB `{r}, {g}, {b}`\nDecimal `{c}`"))
                    .thumbnail(format!("https://singlecolorimage.com/get/{c:06x}/96x96"))
                    .color(c);
                respond_embed(ctx, cmd, embed, false).await
            }
            "avatar" => {
                let user = cmd
                    .data
                    .options
                    .iter()
                    .find(|o| o.name == "usuario")
                    .and_then(|o| o.value.as_user_id())
                    .and_then(|id| cmd.data.resolved.users.get(&id).cloned())
                    .unwrap_or_else(|| cmd.user.clone());
                let banner = user_banner(ctx, user.id).await;
                respond_embed(ctx, cmd, avatar_embed(&user, banner), false).await
            }
            "poll" => {
                let question = opt_str(cmd, "pregunta").unwrap_or_default();
                let raw = opt_str(cmd, "opciones").unwrap_or_default();
                let opts = util::split_options(&raw);
                if !(2..=10).contains(&opts.len()) {
                    return respond(ctx, cmd, tr!("Una encuesta lleva de 2 a 10 opciones (has puesto {}). Sepáralas con comas o con |.", opts.len()), true).await;
                }
                if let Some(long) = opts.iter().find(|o| o.chars().count() > 55) {
                    return respond(ctx, cmd, tr!("«{}» es demasiado larga: cada opción admite 55 caracteres.", long), true).await;
                }
                let hours = opt_int(cmd, "horas").unwrap_or(24).clamp(1, 768) as u64;
                let mut poll = CreatePoll::new()
                    .question(question)
                    .answers(opts.iter().map(|o| CreatePollAnswer::new().text(*o)).collect())
                    .duration(std::time::Duration::from_secs(hours * 3600));
                if opt_bool(cmd, "varias").unwrap_or(false) {
                    poll = poll.allow_multiselect();
                }
                let msg = CreateInteractionResponseMessage::new().poll(poll);
                cmd.create_response(&ctx.http, CreateInteractionResponse::Message(msg)).await
            }
            "translate" => {
                let text = opt_str(cmd, "texto").unwrap_or_default();
                let to = opt_str(cmd, "a").unwrap_or_else(|| self.shared.cfg().translate_to.clone());
                let public = opt_bool(cmd, "publico").unwrap_or(false);
                if public {
                    cmd.defer(&ctx.http).await?;
                } else {
                    cmd.defer_ephemeral(&ctx.http).await?;
                }
                let content = match translate(&text, &to).await {
                    Ok((t, from)) if public => format!("{t}\n-# {from} → {to}"),
                    Ok((t, from)) => format!("**{from} → {to}**\n{t}"),
                    Err(e) => tr!("No se pudo traducir: {}", e),
                };
                cmd.edit_response(&ctx.http, EditInteractionResponse::new().content(content)).await.map(|_| ())
            }
            "userinfo" => {
                let user = opt_user(cmd, "usuario");
                let banner = user_banner(ctx, user.id).await;
                respond_embed(ctx, cmd, userinfo_embed(&user, banner), false).await
            }
            "Info de usuario" => {
                let Some(ResolvedTarget::User(user, _)) = cmd.data.target() else { return Ok(()) };
                let user = user.clone();
                let banner = user_banner(ctx, user.id).await;
                respond_embed(ctx, cmd, userinfo_embed(&user, banner), true).await
            }
            "convert" => {
                let v = opt_num(cmd, "valor").unwrap_or(0.0);
                let (from, to) = (opt_str(cmd, "de").unwrap_or_default(), opt_str(cmd, "a").unwrap_or_default());
                match util::convert(v, &from, &to) {
                    Ok((out, a, b)) => respond(ctx, cmd, format!("{} {a} = **{} {b}**", util::fmt_short(v), util::fmt_short(out)), false).await,
                    Err(e) => respond(ctx, cmd, tr!("No se puede: {}.", e), true).await,
                }
            }
            "text" => {
                let i = opt_int(cmd, "estilo").unwrap_or(0).max(0) as usize;
                let text = opt_str(cmd, "texto").unwrap_or_default();
                let Some((fx, _)) = util::TEXT_FX.get(i) else { return respond(ctx, cmd, tr!("Estilo desconocido.").into(), true).await };
                let out = util::transform(&text, *fx);
                if out.chars().count() > 2000 {
                    return respond(ctx, cmd, tr!("Queda demasiado largo para un mensaje (más de 2000 caracteres).").into(), true).await;
                }
                respond(ctx, cmd, out, false).await
            }
            "coin" => {
                use rand::Rng;
                let heads = rand::thread_rng().gen_bool(0.5);
                respond(ctx, cmd, tr!("La moneda cae en **{}**", if heads { "cara" } else { "cruz" }), false).await
            }
            "password" => {
                let len = opt_int(cmd, "longitud").unwrap_or(20).clamp(8, 128) as usize;
                let p = util::password(len, opt_bool(cmd, "simbolos").unwrap_or(true));
                respond(ctx, cmd, tr!("```\n{}\n```-# Generada en tu PC con el generador seguro del sistema; no se guarda en ningún sitio.", p), true).await
            }
            "emoji" => {
                let input = opt_str(cmd, "emoji").unwrap_or_default();
                let Some((name, id, animated)) = util::custom_emoji(&input) else {
                    return respond(ctx, cmd, tr!("Eso no es un emoji de servidor. Escríbelo con `:` y elígelo de la lista, o pega uno de un mensaje.").into(), true).await;
                };
                let ext = if animated { "gif" } else { "png" };
                let url = format!("https://cdn.discordapp.com/emojis/{id}.{ext}?size=4096&quality=lossless");
                let embed = CreateEmbed::new().title(format!(":{name}:")).url(url.clone()).image(url).color(ACCENT).footer(CreateEmbedFooter::new(format!("ID {id}")));
                respond_embed(ctx, cmd, embed, false).await
            }
            "Ver en bruto" => {
                let Some(ResolvedTarget::Message(msg)) = cmd.data.target() else { return Ok(()) };
                let raw = msg.content.replace("```", "`\u{200b}``");
                let body = if raw.is_empty() { "(sin texto)".to_string() } else { format!("```md\n{raw}\n```") };
                let extra: Vec<String> = msg.attachments.iter().map(|a| a.url.clone()).collect();
                let mut out = format!("**{}** · <t:{}:f>\n{}", msg.author.name, msg.timestamp.unix_timestamp(), body);
                if !extra.is_empty() {
                    out.push_str(&tr!("\nAdjuntos:\n{}", extra.join("\n")));
                }
                out = out.chars().take(2000).collect();
                respond(ctx, cmd, out, true).await
            }
            "Arreglar enlaces" => {
                let Some(ResolvedTarget::Message(msg)) = cmd.data.target() else { return Ok(()) };
                let fixed: Vec<String> = links(&msg.content).into_iter().filter_map(|l| fix_url(l, &all_fixes())).collect();
                if fixed.is_empty() {
                    return respond(ctx, cmd, tr!("Ese mensaje no tiene enlaces que arreglar.").into(), true).await;
                }
                respond(ctx, cmd, fixed.join("\n"), false).await
            }
            "Ver avatar" => {
                let Some(ResolvedTarget::User(user, _)) = cmd.data.target() else { return Ok(()) };
                let user = user.clone();
                let banner = user_banner(ctx, user.id).await;
                respond_embed(ctx, cmd, avatar_embed(&user, banner), true).await
            }
            "Traducir" => {
                let Some(ResolvedTarget::Message(msg)) = cmd.data.target() else { return Ok(()) };
                let text = msg.content.clone();
                if text.trim().is_empty() {
                    return respond(ctx, cmd, tr!("Ese mensaje no tiene texto.").into(), true).await;
                }
                cmd.defer_ephemeral(&ctx.http).await?;
                let to = self.shared.cfg().translate_to.clone();
                let content = match translate(&text, &to).await {
                    Ok((t, from)) => format!("**{from} → {to}**\n{t}"),
                    Err(e) => tr!("No se pudo traducir: {}", e),
                };
                cmd.edit_response(&ctx.http, EditInteractionResponse::new().content(content)).await.map(|_| ())
            }
            "Guardar mensaje" => {
                let Some(ResolvedTarget::Message(msg)) = cmd.data.target() else { return Ok(()) };
                let saved = SavedMessage {
                    author: msg.author.name.clone(),
                    content: message_text(msg),
                    link: message_link(cmd, msg),
                    saved_at: chrono::Utc::now().timestamp(),
                };
                self.shared.edit_cfg(|c| c.saved.insert(0, saved));
                self.shared.toast(ToastKind::Success, tr!("Mensaje de {} guardado", msg.author.name));
                respond(ctx, cmd, tr!("Guardado en Horizon dsOverlay (Utilidades → Guardados).").into(), true).await
            }
            "Recordar en 1h" => {
                let Some(ResolvedTarget::Message(msg)) = cmd.data.target() else { return Ok(()) };
                let due = chrono::Local::now().timestamp() + 3600;
                let preview: String = msg.content.chars().take(120).collect();
                let text = tr!("Mensaje de {}: {}\n{}", msg.author.name, preview, message_link(cmd, msg));
                self.add_reminder(due, text, cmd.user.id.get());
                respond(ctx, cmd, tr!("Te lo recuerdo <t:{}:R>.", due), true).await
            }
            _ => respond(ctx, cmd, tr!("Comando desconocido (¿versión antigua?).").into(), true).await,
        }
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn commands_json_is_valid() {
        let v = super::command_defs();
        let a = v.as_array().unwrap();
        assert_eq!(a.len(), 24);
        // Discord admite como mucho 5 comandos de menú contextual de cada tipo.
        for t in [2, 3] {
            assert!(a.iter().filter(|c| c["type"] == t).count() <= 5, "tipo {t}");
        }
        // Los nombres traducidos cumplen las reglas de Discord: opciones en minúsculas y sin
        // espacios, todo de 1 a 32 caracteres; descripciones de 1 a 100.
        for c in a {
            for o in c["options"].as_array().into_iter().flatten() {
                for (_, n) in o["name_localizations"].as_object().into_iter().flatten() {
                    let n = n.as_str().unwrap();
                    assert!((1..=32).contains(&n.chars().count()) && n.chars().all(|ch| ch.is_alphanumeric() && !ch.is_uppercase() || ch == '-' || ch == '_'), "{n:?}");
                }
            }
            for (_, d) in c["description_localizations"].as_object().into_iter().flatten() {
                assert!((1..=100).contains(&d.as_str().unwrap().chars().count()), "{d}");
            }
        }
        // Todos los slash del JSON salen en la ayuda del panel.
        for c in a.iter().filter(|c| c["type"] == 1) {
            let n = format!("/{}", c["name"].as_str().unwrap());
            assert!(super::HELP.iter().any(|(h, _)| h.split_whitespace().any(|w| w == n)), "{n} no está en HELP");
        }
    }

    #[test]
    fn finds_links_in_a_message() {
        assert_eq!(super::links("mira <https://x.com/a/status/1> y https://b.c/d\nok"), vec!["https://x.com/a/status/1", "https://b.c/d"]);
    }

    #[test]
    fn hex() {
        assert_eq!(super::parse_hex("#fff"), Some(0xFFFFFF));
        assert_eq!(super::parse_hex("7c6cff"), Some(0x7C6CFF));
        assert_eq!(super::parse_hex("zz"), None);
    }
}
