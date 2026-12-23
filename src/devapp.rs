//! Comprobaciones del asistente «Aplicación de Discord». Todo va contra la API oficial de
//! Discord con las credenciales de TU aplicación (nunca con tu cuenta).

use crate::bot::http_client;
use serde_json::{json, Value};

const API: &str = "https://discord.com/api/v10";

#[derive(Clone, Debug, PartialEq)]
pub struct AppInfo {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BotInfo {
    pub app_id: String,
    pub app_name: String,
    pub bot_name: String,
    /// Ya admite instalarse en cuentas de usuario (para los comandos en cualquier DM).
    pub user_install: bool,
}

pub fn looks_like_id(s: &str) -> bool {
    let s = s.trim();
    (17..=20).contains(&s.len()) && s.chars().all(|c| c.is_ascii_digit())
}

async fn body(r: reqwest::Response) -> (u16, Value) {
    let status = r.status().as_u16();
    let v = r.json::<Value>().await.unwrap_or(Value::Null);
    (status, v)
}

fn net_err(e: reqwest::Error) -> String {
    tr!("No se pudo contactar con Discord ({})", e)
}

/// El endpoint público `/applications/{id}/rpc` existe para cualquier aplicación.
pub async fn check_app_id(id: &str) -> Result<AppInfo, String> {
    let id = id.trim();
    if !looks_like_id(id) {
        return Err(tr!("Un Application ID son 17 a 20 cifras, sin espacios.").into());
    }
    let r = http_client().get(format!("{API}/applications/{id}/rpc")).send().await.map_err(net_err)?;
    match body(r).await {
        (200, v) => Ok(AppInfo { id: id.to_string(), name: v["name"].as_str().unwrap_or("?").to_string() }),
        (404, _) => Err(tr!("No existe ninguna aplicación con ese ID. Cópialo de «General Information → Application ID».").into()),
        (s, v) => Err(tr!("Discord respondió {}: {}", s, v["message"].as_str().unwrap_or(""))),
    }
}

/// Pide un token «client_credentials»: solo funciona si el secret es de esa aplicación.
pub async fn check_secret(id: &str, secret: &str) -> Result<(), String> {
    let r = http_client()
        .post(format!("{API}/oauth2/token"))
        .basic_auth(id.trim(), Some(secret.trim()))
        .form(&[("grant_type", "client_credentials"), ("scope", "identify")])
        .send()
        .await
        .map_err(net_err)?;
    match body(r).await {
        (200, _) => Ok(()),
        (401, _) => Err(tr!("Ese Client Secret no es de esta aplicación (o lo has regenerado después de copiarlo).").into()),
        (s, v) => Err(tr!("Discord respondió {}: {}", s, v["error_description"].as_str().or(v["error"].as_str()).unwrap_or(""))),
    }
}

pub async fn check_bot(token: &str) -> Result<BotInfo, String> {
    let r = http_client()
        .get(format!("{API}/applications/@me"))
        .header("Authorization", format!("Bot {}", token.trim()))
        .send()
        .await
        .map_err(net_err)?;
    match body(r).await {
        (200, v) => Ok(BotInfo {
            app_id: v["id"].as_str().unwrap_or("").to_string(),
            app_name: v["name"].as_str().unwrap_or("?").to_string(),
            bot_name: v["bot"]["username"].as_str().unwrap_or("").to_string(),
            user_install: v["integration_types_config"].get("1").is_some(),
        }),
        (401, _) => Err(tr!("Token no válido. En «Bot» pulsa «Reset Token» y copia el nuevo.").into()),
        (s, v) => Err(tr!("Discord respondió {}: {}", s, v["message"].as_str().unwrap_or(""))),
    }
}

/// Activa «User Install» con el permiso de comandos, conservando la instalación en servidores.
pub async fn enable_user_install(token: &str) -> Result<(), String> {
    let auth = format!("Bot {}", token.trim());
    let r = http_client().get(format!("{API}/applications/@me")).header("Authorization", &auth).send().await.map_err(net_err)?;
    let (_, cur) = body(r).await;
    let mut cfg = cur["integration_types_config"].as_object().cloned().unwrap_or_default();
    cfg.insert("1".into(), json!({ "oauth2_install_params": { "scopes": ["applications.commands"], "permissions": "0" } }));
    let r = http_client()
        .patch(format!("{API}/applications/@me"))
        .header("Authorization", &auth)
        .json(&json!({ "integration_types_config": cfg }))
        .send()
        .await
        .map_err(net_err)?;
    match body(r).await {
        (200, _) => Ok(()),
        (s, v) => Err(tr!("No se pudo activar «User Install» ({}): {}", s, v["message"].as_str().unwrap_or(""))),
    }
}
