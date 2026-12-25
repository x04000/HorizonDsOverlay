//! Amplificador del audio de Discord para el plugin «Volumen hasta 1000 %».
//!
//! Discord solo deja subir a una persona hasta el 200 %. Para pasar de ahí sin tocar el
//! cliente, Horizon graba lo que suena en Discord (captura de audio por proceso de Windows,
//! la misma que usa OBS en «Captura de audio de aplicación») y lo vuelve a reproducir en la
//! salida predeterminada con la ganancia que falta. El volumen de cada persona dentro de
//! Discord lo ajusta `voice.rs` por el RPC oficial, de modo que solo suba quien tú elijas.
//!
//! Lo que suena = original (1×) + copia × (G − 1) = G × original. La copia llega unos
//! milisegundos tarde; con ganancias altas casi todo lo que oyes es la copia.

use crate::state::SharedRef;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use windows::core::{implement, Interface, Ref, Result as WinResult, HRESULT};
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, IAgileObject, IAgileObject_Impl, BLOB, CLSCTX_ALL, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};
use windows::Win32::System::Variant::VT_BLOB;

/// Ganancia del amplificador cuando hace falta: 1000 % = 167 % en Discord × 6.
pub const MAX_GAIN: f32 = 6.0;
const RATE: u32 = 48_000;
const CH: usize = 2;
/// Techo de la suma (original + copia), para que no sature.
const CEILING: f32 = 0.97;

/// Ganancia pedida (bits de un f32). 1.0 = apagado.
static GAIN: AtomicU32 = AtomicU32::new(0x3F80_0000);

pub fn set_gain(g: f32) {
    GAIN.store(g.clamp(1.0, MAX_GAIN).to_bits(), Ordering::Relaxed);
}

pub fn gain() -> f32 {
    f32::from_bits(GAIN.load(Ordering::Relaxed))
}

/// Hilo que enciende el amplificador cuando hace falta (ganancia > 1) y lo apaga cuando no.
pub fn spawn(shared: SharedRef) {
    std::thread::Builder::new()
        .name("boost".into())
        .spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            loop {
                if shared.quit_requested.load(Ordering::Relaxed) {
                    return;
                }
                if gain() <= 1.001 {
                    std::thread::sleep(Duration::from_millis(300));
                    continue;
                }
                let Some(pid) = crate::win::discord_pid() else {
                    set_error(&shared, tr!("Discord no está abierto").to_string());
                    std::thread::sleep(Duration::from_secs(2));
                    continue;
                };
                match run(&shared, pid) {
                    Ok(()) => set_error(&shared, String::new()),
                    Err(e) => {
                        shared.log(format!("Amplificador: {e}"));
                        set_error(&shared, e);
                        std::thread::sleep(Duration::from_secs(3));
                    }
                }
            }
        })
        .expect("boost thread");
}

fn set_error(shared: &SharedRef, e: String) {
    let mut rt = shared.rt();
    if rt.boost_error != e {
        rt.boost_error = e;
        drop(rt);
        shared.repaint();
    }
}

fn set_active(shared: &SharedRef, on: bool) {
    let mut rt = shared.rt();
    if rt.boost_active != on {
        rt.boost_active = on;
        drop(rt);
        shared.repaint();
    }
}

fn format() -> WAVEFORMATEX {
    let block = (CH * 2) as u16;
    WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: CH as u16,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * block as u32,
        nBlockAlign: block,
        wBitsPerSample: 16,
        cbSize: 0,
    }
}

#[implement(IActivateAudioInterfaceCompletionHandler, IAgileObject)]
struct Activated(isize);

impl IActivateAudioInterfaceCompletionHandler_Impl for Activated_Impl {
    fn ActivateCompleted(&self, _op: Ref<'_, IActivateAudioInterfaceAsyncOperation>) -> WinResult<()> {
        unsafe { SetEvent(HANDLE(self.0 as _)) }
    }
}

impl IAgileObject_Impl for Activated_Impl {}

/// Cliente de audio que captura todo lo que suena en Discord (y sus procesos hijos).
fn loopback_client(pid: u32) -> std::result::Result<IAudioClient, String> {
    unsafe {
        let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS { TargetProcessId: pid, ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE },
            },
        };
        // Sin liberar: `params` está en la pila y PropVariantClear lo daría a CoTaskMemFree.
        let pv = std::mem::ManuallyDrop::new(PROPVARIANT {
            Anonymous: PROPVARIANT_0 {
                Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 {
                    vt: VT_BLOB,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: PROPVARIANT_0_0_0 { blob: BLOB { cbSize: std::mem::size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32, pBlobData: &mut params as *mut _ as *mut u8 } },
                }),
            },
        });
        let event = CreateEventW(None, false, false, None).map_err(|e| e.to_string())?;
        let handler: IActivateAudioInterfaceCompletionHandler = Activated(event.0 as isize).into();
        let op = ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&*pv as *const PROPVARIANT), &handler);
        let waited = op.as_ref().ok().map(|_| WaitForSingleObject(event, 5000));
        let _ = CloseHandle(event);
        let op = op.map_err(|e| tr!("Windows no permite capturar el audio de Discord: {}", e.message()))?;
        if waited != Some(WAIT_OBJECT_0) {
            return Err(tr!("Windows no respondió al pedir el audio de Discord").into());
        }
        let mut hr = HRESULT(0);
        let mut unk = None;
        op.GetActivateResult(&mut hr, &mut unk).map_err(|e| e.message())?;
        hr.ok().map_err(|e| tr!("Windows no permite capturar el audio de Discord: {}", e.message()))?;
        let client: IAudioClient = unk.ok_or("sin cliente de audio")?.cast().map_err(|e| e.message())?;
        let fmt = format();
        client
            .Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, 200_000, 0, &fmt, None)
            .map_err(|e| e.message())?;
        Ok(client)
    }
}

/// Salida en la que suena la voz de Discord. Con Sonar de SteelSeries u otros mezcladores,
/// Discord abre una sesión en la salida predeterminada (sonidos de la interfaz) y otra en el
/// canal elegido para la voz («Chat»); la copia tiene que ir a la de la voz. Se elige la
/// sesión de Discord que más suena ahora; si nada suena, una activa que no esté en la salida
/// predeterminada; si no, cualquiera activa; si no, cualquiera.
fn discord_device(en: &IMMDeviceEnumerator) -> Option<IMMDevice> {
    unsafe {
        let def = en.GetDefaultAudioEndpoint(eRender, eConsole).ok().map(|d| device_id(&d));
        let col = en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE).ok()?;
        let mut best: Option<(f32, IMMDevice)> = None;
        for i in 0..col.GetCount().unwrap_or(0) {
            let Ok(dev) = col.Item(i) else { continue };
            let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { continue };
            let Ok(list) = mgr.GetSessionEnumerator() else { continue };
            let is_default = def.as_deref() == Some(device_id(&dev).as_str());
            for j in 0..list.GetCount().unwrap_or(0) {
                let Ok(s) = list.GetSession(j) else { continue };
                let Ok(s2) = s.cast::<IAudioSessionControl2>() else { continue };
                let pid = s2.GetProcessId().unwrap_or(0);
                if pid == 0 || !crate::win::is_discord_pid(pid) {
                    continue;
                }
                let peak = s.cast::<IAudioMeterInformation>().ok().and_then(|m| m.GetPeakValue().ok()).unwrap_or(0.0);
                let active = s.GetState().ok() == Some(AudioSessionStateActive);
                let score = if peak > 0.001 { 10.0 + peak } else { 0.0 } + if active { 2.0 } else { 0.0 } + if is_default { 0.0 } else { 1.0 };
                if best.as_ref().is_none_or(|b| score > b.0) {
                    best = Some((score, dev.clone()));
                }
            }
        }
        best.map(|b| b.1)
    }
}

fn device_id(dev: &IMMDevice) -> String {
    unsafe {
        match dev.GetId() {
            Ok(p) => {
                let s = p.to_string().unwrap_or_default();
                windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
                s
            }
            Err(_) => String::new(),
        }
    }
}

/// Id de la salida de Discord ahora mismo (para notar si la cambia).
fn discord_device_id() -> Option<String> {
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        discord_device(&en).map(|d| device_id(&d))
    }
}

/// Cliente de salida en el dispositivo de Discord (o el predeterminado si no se encuentra) y su id.
fn render_client() -> std::result::Result<(IAudioClient, String), String> {
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| e.message())?;
        let dev = match discord_device(&en) {
            Some(d) => d,
            None => en.GetDefaultAudioEndpoint(eRender, eConsole).map_err(|_| tr!("No hay salida de audio predeterminada").to_string())?,
        };
        let id = device_id(&dev);
        let client: IAudioClient = dev.Activate(CLSCTX_ALL, None).map_err(|e| e.message())?;
        let fmt = format();
        client
            .Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 300_000, 0, &fmt, None)
            .map_err(|e| e.message())?;
        Ok((client, id))
    }
}

/// Limitador: decide cuánto de la copia se puede sumar sin pasar del techo.
struct Limiter {
    env: f32,
    release: f32,
}

impl Limiter {
    fn new() -> Self {
        // Vuelve a subir en unos 150 ms tras un pico.
        Self { env: 1.0, release: 1.0 - (-1.0 / (0.15 * RATE as f32)).exp() }
    }

    /// Ganancia total (original + copia) para un fotograma con este pico.
    fn total(&mut self, peak: f32, want: f32) -> f32 {
        let allowed = if peak > 1e-6 { (CEILING / peak).min(want) } else { want };
        if allowed < self.env {
            self.env = allowed;
        } else {
            self.env += (allowed - self.env) * self.release;
        }
        self.env.max(1.0)
    }
}

/// Copia amplificada de un bloque estéreo intercalado (solo la parte que falta: total − 1).
fn process(lim: &mut Limiter, want: f32, input: &[i16], out: &mut VecDeque<i16>) {
    for f in input.chunks_exact(CH) {
        let l = f[0] as f32 / 32768.0;
        let r = f[1] as f32 / 32768.0;
        let extra = lim.total(l.abs().max(r.abs()), want) - 1.0;
        for x in [l, r] {
            out.push_back(((x * extra).clamp(-1.0, 1.0) * 32767.0) as i16);
        }
    }
}

fn run(shared: &SharedRef, pid: u32) -> std::result::Result<(), String> {
    let cap = loopback_client(pid)?;
    let (ren, ren_id) = render_client()?;
    unsafe {
        let capture: IAudioCaptureClient = cap.GetService().map_err(|e| e.message())?;
        let render: IAudioRenderClient = ren.GetService().map_err(|e| e.message())?;
        let ren_size = ren.GetBufferSize().map_err(|e| e.message())?;
        cap.Start().map_err(|e| e.message())?;
        ren.Start().map_err(|e| e.message())?;
        set_active(shared, true);
        shared.log(format!("Amplificador: encendido (Discord pid {pid})"));
        let mut queue: VecDeque<i16> = VecDeque::new();
        let mut lim = Limiter::new();
        let mut idle_since: Option<Instant> = None;
        let mut last_check = Instant::now();
        let mut moved = false;
        // Poco retraso: como mucho 12 ms en la salida y 20 ms en cola (si se pasa, se tira lo
        // más viejo). Cuanto más tarde llega la copia, más se nota como eco.
        let max_queue = (RATE as usize * 20 / 1000) * CH;
        let max_pad = (RATE * 12 / 1000).min(ren_size);
        let result = loop {
            if shared.quit_requested.load(Ordering::Relaxed) {
                break Ok(());
            }
            let want = gain();
            if want <= 1.001 {
                if idle_since.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(5) {
                    break Ok(());
                }
            } else {
                idle_since = None;
            }
            if last_check.elapsed() > Duration::from_secs(2) {
                last_check = Instant::now();
                if crate::win::discord_pid() != Some(pid) {
                    break Err(tr!("Discord se cerró o se reinició").into());
                }
                // Discord cambió de salida (visto dos veces seguidas, para que un sonido suelto
                // en otra salida no la haga saltar): empezar otra vez en la nueva.
                if discord_device_id().is_some_and(|id| id != ren_id) {
                    if moved {
                        break Ok(());
                    }
                    moved = true;
                } else {
                    moved = false;
                }
            }
            // Capturar todo lo que haya.
            loop {
                let n = match capture.GetNextPacketSize() {
                    Ok(n) => n,
                    Err(e) => return finish(shared, &cap, &ren, Err(e.message())),
                };
                if n == 0 {
                    break;
                }
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                if let Err(e) = capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None) {
                    return finish(shared, &cap, &ren, Err(e.message()));
                }
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    queue.extend(std::iter::repeat_n(0i16, frames as usize * CH));
                } else {
                    let input = std::slice::from_raw_parts(data as *const i16, frames as usize * CH);
                    process(&mut lim, want.max(1.0), input, &mut queue);
                }
                let _ = capture.ReleaseBuffer(frames);
            }
            if queue.len() > max_queue {
                let drop_n = (queue.len() - max_queue / 2) / CH * CH;
                queue.drain(..drop_n);
            }
            // Reproducir lo que quepa.
            let padding = match ren.GetCurrentPadding() {
                Ok(p) => p,
                Err(e) => break Err(e.message()),
            };
            let room = max_pad.saturating_sub(padding) as usize;
            let frames = room.min(queue.len() / CH);
            if frames > 0 {
                match render.GetBuffer(frames as u32) {
                    Ok(buf) => {
                        let dst = std::slice::from_raw_parts_mut(buf as *mut i16, frames * CH);
                        for (d, s) in dst.iter_mut().zip(queue.drain(..frames * CH)) {
                            *d = s;
                        }
                        let _ = render.ReleaseBuffer(frames as u32, 0);
                    }
                    Err(e) => break Err(e.message()),
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        };
        finish(shared, &cap, &ren, result)
    }
}

fn finish(shared: &SharedRef, cap: &IAudioClient, ren: &IAudioClient, r: std::result::Result<(), String>) -> std::result::Result<(), String> {
    unsafe {
        let _ = cap.Stop();
        let _ = ren.Stop();
    }
    set_active(shared, false);
    shared.log("Amplificador: apagado".to_string());
    r
}

/// Ganancia del amplificador y volumen de cada persona en Discord para que suene cada una a
/// lo que pides. `wanted` = (persona, % que quieres, 0 a 1000). Devuelve (G, [(persona, % en
/// Discord, 0 a 200)]).
///
/// Si alguien pasa del 200 %, el amplificador va siempre a ×6 y todos bajan en Discord en la
/// misma proporción: así el original (que no se puede quitar, la captura de Windows va
/// después del mezclador) suena 6 veces más bajo que la copia y apenas se nota doble.
pub fn plan(wanted: &[(u64, f32)]) -> (f32, Vec<(u64, f32)>) {
    let top = wanted.iter().map(|w| w.1).fold(0.0f32, f32::max);
    let g = if top > 200.0 { MAX_GAIN } else { 1.0 };
    (g, wanted.iter().map(|&(id, v)| (id, (v / g).clamp(0.0, 200.0))).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_keeps_others_where_they_were() {
        // Una persona al 600 %, otra al 120 %: amplificador ×6, en Discord 100 % y 20 %.
        let (g, v) = plan(&[(1, 600.0), (2, 120.0)]);
        assert_eq!(g, 6.0);
        assert_eq!(v, vec![(1, 100.0), (2, 20.0)]);
        // Hasta el 200 % no hace falta el amplificador.
        let (g, v) = plan(&[(1, 150.0), (2, 80.0)]);
        assert_eq!(g, 1.0);
        assert_eq!(v, vec![(1, 150.0), (2, 80.0)]);
    }

    /// Con Discord abierto: activa la captura y la salida sin reproducir nada y cuenta los
    /// fotogramas que llegan en 2 s (no guarda audio). `cargo test boost -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn activates_on_this_machine() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let pid = crate::win::discord_pid().expect("Discord abierto");
        unsafe {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let def = device_id(&en.GetDefaultAudioEndpoint(eRender, eConsole).unwrap());
            let dis = discord_device(&en).map(|d| device_id(&d));
            println!("salida predeterminada: {def}\nsalida de Discord:     {}", dis.as_deref().unwrap_or("(no encontrada)"));
        }
        let cap = loopback_client(pid).expect("captura");
        let (ren, _) = render_client().expect("salida");
        unsafe {
            println!("salida: búfer de {} fotogramas", ren.GetBufferSize().unwrap());
            let capture: IAudioCaptureClient = cap.GetService().unwrap();
            cap.Start().unwrap();
            let (mut frames_total, mut packets, mut silent) = (0u64, 0u32, 0u32);
            let t = Instant::now();
            while t.elapsed() < Duration::from_secs(2) {
                while capture.GetNextPacketSize().unwrap() > 0 {
                    let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                    capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None).unwrap();
                    frames_total += frames as u64;
                    packets += 1;
                    if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                        silent += 1;
                    }
                    capture.ReleaseBuffer(frames).unwrap();
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            let _ = cap.Stop();
            println!("captura: {packets} paquetes, {frames_total} fotogramas ({silent} en silencio) en 2 s");
        }
    }

    /// Todas las sesiones de audio de Discord en cada salida (dispositivo, proceso, estado).
    #[test]
    #[ignore]
    fn list_discord_sessions() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let col = en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE).unwrap();
            for i in 0..col.GetCount().unwrap() {
                let dev = col.Item(i).unwrap();
                let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { continue };
                let list = mgr.GetSessionEnumerator().unwrap();
                for j in 0..list.GetCount().unwrap() {
                    let s = list.GetSession(j).unwrap();
                    let s2: IAudioSessionControl2 = s.cast().unwrap();
                    let pid = s2.GetProcessId().unwrap_or(0);
                    if pid != 0 && crate::win::is_discord_pid(pid) {
                        println!("{}  pid {pid}  estado {:?}", device_id(&dev), s.GetState().map(|x| x.0));
                    }
                }
            }
        }
    }

    /// ¿La captura por proceso recoge el audio antes o después del volumen del mezclador?
    /// Reproduce un tono casi inaudible (-60 dB) en este proceso, lo captura, y repite con el
    /// proceso silenciado en el mezclador. No toca Discord.
    #[test]
    #[ignore]
    fn capture_vs_mixer_mute() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let (ren, _) = render_client().unwrap();
            let render: IAudioRenderClient = ren.GetService().unwrap();
            let vol: ISimpleAudioVolume = ren.GetService().unwrap();
            let size = ren.GetBufferSize().unwrap();
            ren.Start().unwrap();
            let cap = loopback_client(std::process::id()).unwrap();
            let capture: IAudioCaptureClient = cap.GetService().unwrap();
            cap.Start().unwrap();
            let mut phase = 0f32;
            let mut measure = |mute: bool| -> f32 {
                vol.SetMute(mute, std::ptr::null()).unwrap();
                let (mut sum, mut n) = (0f64, 0u64);
                let t = Instant::now();
                while t.elapsed() < Duration::from_millis(800) {
                    let room = size - ren.GetCurrentPadding().unwrap();
                    if room > 0 {
                        let buf = render.GetBuffer(room).unwrap() as *mut i16;
                        for i in 0..room as usize {
                            let s = (phase.sin() * 33.0) as i16;
                            phase += 2.0 * std::f32::consts::PI * 440.0 / RATE as f32;
                            *buf.add(i * 2) = s;
                            *buf.add(i * 2 + 1) = s;
                        }
                        render.ReleaseBuffer(room, 0).unwrap();
                    }
                    while capture.GetNextPacketSize().unwrap() > 0 {
                        let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                        capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None).unwrap();
                        if t.elapsed() > Duration::from_millis(300) && flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 {
                            for x in std::slice::from_raw_parts(data as *const i16, frames as usize * 2) {
                                sum += (*x as f64).powi(2);
                                n += 1;
                            }
                        }
                        capture.ReleaseBuffer(frames).unwrap();
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                if n == 0 { 0.0 } else { (sum / n as f64).sqrt() as f32 }
            };
            let on = measure(false);
            let muted = measure(true);
            vol.SetMute(false, std::ptr::null()).unwrap();
            println!("RMS sin silenciar: {on:.1}  silenciado en el mezclador: {muted:.1}");
        }
    }

    #[test]
    fn limiter_never_passes_ceiling() {
        let mut lim = Limiter::new();
        let mut out = VecDeque::new();
        let loud = [16000i16, -16000];
        process(&mut lim, 5.0, &loud, &mut out);
        let copy = out[0] as f32 / 32768.0;
        let original = loud[0] as f32 / 32768.0;
        assert!(original + copy <= CEILING + 1e-3);
    }
}
