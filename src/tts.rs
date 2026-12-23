//! Narrador de voz (VcNarrator): lee en voz alta quién entra y sale de tu canal con la
//! síntesis de voz de Windows (SAPI). Un hilo propio con su apartamento COM.

use std::sync::mpsc::{self, Sender};
use std::sync::OnceLock;
use windows::core::HSTRING;
use windows::Win32::Media::Speech::{ISpVoice, SpVoice, SPF_ASYNC, SPF_IS_NOT_XML};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED};

struct Say {
    text: String,
    volume: u8,
    rate: i8,
}

static TX: OnceLock<Sender<Say>> = OnceLock::new();

fn worker() -> Sender<Say> {
    let (tx, rx) = mpsc::channel::<Say>();
    std::thread::Builder::new()
        .name("tts".into())
        .spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let voice: Option<ISpVoice> = CoCreateInstance(&SpVoice, None, CLSCTX_ALL).ok();
            for s in rx {
                let Some(v) = voice.as_ref() else { continue };
                let _ = v.SetVolume(s.volume.min(100) as u16);
                let _ = v.SetRate(s.rate.clamp(-10, 10) as i32);
                // Asíncrono: los anuncios se encolan y no bloquean este hilo.
                let _ = v.Speak(&HSTRING::from(s.text), (SPF_ASYNC.0 | SPF_IS_NOT_XML.0) as u32, None);
            }
        })
        .expect("tts thread");
    tx
}

pub fn say(text: impl Into<String>, volume: u8, rate: i8) {
    let _ = TX.get_or_init(worker).send(Say { text: text.into(), volume, rate });
}

/// Sustituye el nombre en la plantilla del usuario: `{nombre}` o su versión en otro idioma.
pub fn fill(template: &str, name: &str) -> String {
    let t = if template.trim().is_empty() { "{nombre}" } else { template };
    ["{nombre}", "{name}", "{nome}", "{nom}"].iter().fold(t.to_string(), |t, p| t.replace(p, name))
}

#[cfg(test)]
mod tests {
    #[test]
    fn fill() {
        assert_eq!(super::fill("{nombre} ha entrado", "Ana"), "Ana ha entrado");
        assert_eq!(super::fill("", "Ana"), "Ana");
    }
}
