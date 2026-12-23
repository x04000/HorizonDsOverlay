//! Seguimiento del desplazamiento por imagen.
//!
//! Discord (Chromium) solo actualiza la posición de sus elementos en el árbol de
//! accesibilidad cada ~150 ms mientras se desplaza una lista: preguntar más a menudo no da
//! posiciones nuevas, y lo pintado encima avanzaba a saltos. Aquí se mira la propia imagen de
//! la ventana de Discord (Windows Graphics Capture, solo esa ventana: el overlay no sale) y,
//! fotograma a fotograma, cuánto se ha movido cada lista comparando unas tiras verticales
//! finas con las de un fotograma de referencia. Lo pintado se mueve exactamente lo mismo.
//!
//! Las posiciones leídas por accesibilidad mientras una lista se mueve llegan con retraso:
//! esas lecturas no se usan para esa lista (se siguen moviendo las de antes) hasta que lleva
//! [`SETTLE`] quieta. Las imágenes no se guardan en ningún sitio: se leen y se descartan.

use crate::state::SharedRef;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Lo que una lista tiene que llevar quieta para fiarse de una lectura por accesibilidad
/// (Discord tarda hasta ~150 ms en poner al día sus posiciones, más la lectura).
pub const SETTLE: Duration = Duration::from_millis(250);

/// Estado de una lista con scroll, publicado en cada fotograma.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ListMotion {
    pub list: [i32; 4],
    /// Desplazamiento acumulado del contenido en píxeles (positivo: hacia abajo).
    pub offset: i32,
    /// Último fotograma en que se movió.
    pub moved: Instant,
}

/// Tiras de cada lista: la primera, pegada a la izquierda (ahí están los avatares del chat y
/// de los DMs, lo más reconocible); las otras, repartidas por el ancho.
const BAND_W: i32 = 40;

fn bands(list: [i32; 4]) -> Vec<(i32, i32)> {
    let w = list[2];
    let bw = BAND_W.min(w / 3).max(4);
    let xs = [16.min(w - bw), (w - bw) * 45 / 100, (w - bw) * 78 / 100];
    xs.iter().map(|x| (list[0] + (*x).max(0), bw)).collect()
}

/// Perfil de una lista: luminosidad media de cada fila de píxeles de cada tira, tira tras
/// tira (`bands` × `h`). `px` es BGRA con `pitch` bytes por fila y las tiras una al lado de
/// otra, cada una de `bw` píxeles.
pub fn profile(px: &[u8], pitch: usize, bands: usize, bw: usize, h: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; bands * h];
    for b in 0..bands {
        for y in 0..h {
            let row = &px[y * pitch + b * bw * 4..y * pitch + (b + 1) * bw * 4];
            let sum: u32 = row.chunks_exact(4).map(|p| (p[2] as u32 * 77 + p[1] as u32 * 150 + p[0] as u32 * 29) >> 8).sum();
            out[b * h + y] = sum as f32 / bw as f32;
        }
    }
    out
}

#[derive(Debug, PartialEq)]
pub enum Est {
    /// El contenido está `d` píxeles más abajo que en la referencia.
    Shift(i32),
    /// No se parece a la referencia en ninguna posición: ha cambiado (otro canal, otra vista).
    Changed,
    /// Sin nada reconocible (lista vacía, un color liso): no se sabe.
    Flat,
}

/// Diferencia media entre `cur` y `key` movida `d` filas, mirando una fila de cada `step`.
fn cost(key: &[f32], cur: &[f32], bands: usize, h: usize, d: i32, step: usize) -> Option<f32> {
    let (from, to) = (d.max(0) as usize, (h as i32 + d.min(0)) as usize);
    if to <= from || to - from < h / 4 {
        return None;
    }
    let mut sum = 0.0;
    let mut n = 0;
    for b in 0..bands {
        let (k, c) = (&key[b * h..(b + 1) * h], &cur[b * h..(b + 1) * h]);
        for y in (from..to).step_by(step) {
            sum += (c[y] - k[(y as i32 - d) as usize]).abs();
            n += 1;
        }
    }
    Some(sum / n as f32)
}

/// Cuánto se ha movido `cur` respecto a `key`. `hint`: lo último medido (casi siempre se
/// parece); `maxd`: el máximo que se busca.
pub fn estimate(key: &[f32], cur: &[f32], bands: usize, h: usize, hint: i32, maxd: i32) -> Est {
    // Cuánto varía la referencia: sin variación no hay nada que seguir.
    let mean = key.iter().sum::<f32>() / key.len().max(1) as f32;
    let spread = key.iter().map(|v| (v - mean).abs()).sum::<f32>() / key.len().max(1) as f32;
    if spread < 1.5 {
        return Est::Flat;
    }
    // Lo normal: igual que antes, o lo mismo que el fotograma anterior.
    for d in [hint, 0] {
        if cost(key, cur, bands, h, d, 1).is_some_and(|c| c < 0.25) {
            return Est::Shift(d);
        }
    }
    // Búsqueda gruesa (una fila de cada 3) y luego fina alrededor de lo mejor.
    let mut best = (f32::MAX, 0);
    for d in -maxd..=maxd {
        if let Some(c) = cost(key, cur, bands, h, d, 3) {
            if c < best.0 {
                best = (c, d);
            }
        }
    }
    let mut fine = (f32::MAX, best.1);
    for d in best.1 - 3..=best.1 + 3 {
        if let Some(c) = cost(key, cur, bands, h, d, 1) {
            if c < fine.0 {
                fine = (c, d);
            }
        }
    }
    // Si quedarse quieto o seguir igual sale casi tan bien, se prefiere: evita temblores por
    // un cambio pequeño (una fila resaltada al pasar el ratón, un GIF dentro del chat).
    for d in [0, hint] {
        if cost(key, cur, bands, h, d, 1).is_some_and(|c| c <= fine.0 * 1.1 + 0.05) {
            fine.1 = d;
        }
    }
    if fine.0 > spread * 0.35 {
        return Est::Changed;
    }
    Est::Shift(fine.1)
}

/// Una lista seguida: el perfil de referencia y dónde estaba entonces.
struct Track {
    list: [i32; 4],
    key: Vec<f32>,
    key_off: i32,
    /// Medido respecto a la referencia en el último fotograma.
    last: i32,
    offset: i32,
    moved: Instant,
}

impl Track {
    fn new(list: [i32; 4]) -> Self {
        Track { list, key: Vec::new(), key_off: 0, last: 0, offset: 0, moved: Instant::now() - Duration::from_secs(10) }
    }

    fn feed(&mut self, prof: Vec<f32>, nb: usize, now: Instant) {
        let h = self.list[3] as usize;
        if self.key.len() != prof.len() {
            self.key = prof;
            self.key_off = self.offset;
            self.last = 0;
            return;
        }
        let est = estimate(&self.key, &prof, nb, h, self.last, (h as i32 / 2).min(400));
        // Solo depuración: HZ_SCROLL_LOG=1 escribe cada movimiento detectado.
        if cfg!(debug_assertions) && std::env::var_os("HZ_SCROLL_LOG").is_some() && est != Est::Shift(self.last) {
            let c = |d| cost(&self.key, &prof, nb, h, d, 1).unwrap_or(-1.0);
            eprintln!("[scroll] {}x{} {:?} (antes {}) coste0 {:.2} costeX {:.2}", self.list[2], self.list[3], est, self.last, c(0), match est { Est::Shift(d) => c(d), _ => -1.0 });
        }
        match est {
            Est::Shift(d) => {
                let off = self.key_off + d;
                if off != self.offset {
                    self.offset = off;
                    self.moved = now;
                }
                let still = d == self.last;
                self.last = d;
                // Referencia nueva cuando queda poco en común con la vieja, o cuando la lista
                // está quieta (igual que en el fotograma anterior): así recoge los cambios
                // pequeños, como un aviso nuevo, y no busca de nuevo en cada fotograma.
                if d.abs() > h as i32 / 3 || still {
                    self.key = prof;
                    self.key_off = self.offset;
                    self.last = 0;
                }
            }
            Est::Changed => {
                // Otro contenido: no es un desplazamiento. Se empieza de nuevo desde aquí.
                self.key = prof;
                self.key_off = self.offset;
                self.last = 0;
            }
            Est::Flat => {}
        }
    }
}

pub(crate) mod wgc {
    //! Captura de la ventana de Discord con Windows Graphics Capture.
    use windows::core::Interface;
    use windows::Foundation::TypedEventHandler;
    use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
    use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
    use windows::Graphics::DirectX::DirectXPixelFormat;
    use windows::Graphics::SizeInt32;
    use windows::Win32::Foundation::{HMODULE, HWND, RECT};
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
    use windows::Win32::Graphics::Dxgi::IDXGIDevice;
    use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
    use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;

    pub struct Capture {
        device: ID3D11Device,
        context: ID3D11DeviceContext,
        d3d: IDirect3DDevice,
        pool: Direct3D11CaptureFramePool,
        session: GraphicsCaptureSession,
        size: SizeInt32,
        hwnd: HWND,
        /// Textura de lectura por tamaño pedido (se reutiliza).
        staging: Option<(u32, u32, ID3D11Texture2D)>,
    }

    pub struct Frame {
        tex: ID3D11Texture2D,
        /// Esquina de la imagen en la pantalla.
        pub origin: [i32; 2],
        pub size: [i32; 2],
    }

    impl Capture {
        pub fn new(hwnd: isize, notify: std::sync::mpsc::Sender<()>) -> windows::core::Result<Capture> {
            unsafe {
                let mut device = None;
                let mut context = None;
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_HARDWARE,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )?;
                let device: ID3D11Device = device.ok_or_else(windows::core::Error::empty)?;
                let context = context.ok_or_else(windows::core::Error::empty)?;
                let dxgi: IDXGIDevice = device.cast()?;
                let d3d: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?;
                let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
                let hwnd = HWND(hwnd as *mut _);
                let item: GraphicsCaptureItem = interop.CreateForWindow(hwnd)?;
                let size = item.Size()?;
                let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&d3d, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size)?;
                pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
                    let _ = notify.send(());
                    Ok(())
                }))?;
                let session = pool.CreateCaptureSession(&item)?;
                // Sin el marco amarillo de «se está capturando» ni el cursor (Windows 11).
                let _ = session.SetIsBorderRequired(false);
                let _ = session.SetIsCursorCaptureEnabled(false);
                session.StartCapture()?;
                Ok(Capture { device, context, d3d, pool, session, size, hwnd, staging: None })
            }
        }

        /// El fotograma más reciente, si ha llegado alguno desde la última vez.
        pub fn latest(&mut self) -> Option<Frame> {
            let mut last = None;
            while let Ok(f) = self.pool.TryGetNextFrame() {
                last = Some(f);
            }
            let f = last?;
            let size = f.ContentSize().ok()?;
            if size != self.size {
                // La ventana ha cambiado de tamaño: el siguiente ya vendrá bien.
                self.size = size;
                let _ = self.pool.Recreate(&self.d3d, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size);
                return None;
            }
            let access: IDirect3DDxgiInterfaceAccess = f.Surface().ok()?.cast().ok()?;
            let tex: ID3D11Texture2D = unsafe { access.GetInterface() }.ok()?;
            // La imagen empieza en el borde visible de la ventana (sin la sombra ni el borde
            // invisible para redimensionar).
            let mut r = RECT::default();
            unsafe { DwmGetWindowAttribute(self.hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut RECT as *mut _, std::mem::size_of::<RECT>() as u32) }.ok()?;
            Some(Frame { tex, origin: [r.left, r.top], size: [size.Width, size.Height] })
        }

        /// Copia las tiras `(x, ancho)` (en píxeles de la imagen), de la fila `y` a la `y + h`,
        /// una al lado de otra, y llama a `f` con los píxeles BGRA y los bytes por fila.
        pub fn read_bands<R>(&mut self, frame: &Frame, bands: &[(i32, i32)], y: i32, h: i32, f: impl FnOnce(&[u8], usize) -> R) -> Option<R> {
            let total: i32 = bands.iter().map(|b| b.1).sum();
            if total <= 0 || h <= 0 {
                return None;
            }
            let (w, hh) = (total as u32, h as u32);
            if self.staging.as_ref().is_none_or(|s| s.0 < w || s.1 < hh) {
                let desc = D3D11_TEXTURE2D_DESC {
                    Width: w.max(self.staging.as_ref().map_or(0, |s| s.0)),
                    Height: hh.max(self.staging.as_ref().map_or(0, |s| s.1)),
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_STAGING,
                    BindFlags: 0,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    MiscFlags: 0,
                };
                let mut t = None;
                unsafe { self.device.CreateTexture2D(&desc, None, Some(&mut t)) }.ok()?;
                self.staging = Some((desc.Width, desc.Height, t?));
            }
            let staging = self.staging.as_ref()?.2.clone();
            unsafe {
                let mut dx = 0u32;
                for (x, bw) in bands {
                    let b = D3D11_BOX { left: *x as u32, top: y as u32, front: 0, right: (*x + *bw) as u32, bottom: (y + h) as u32, back: 1 };
                    self.context.CopySubresourceRegion(&staging, 0, dx, 0, 0, &frame.tex, 0, Some(&b));
                    dx += *bw as u32;
                }
                let mut m = D3D11_MAPPED_SUBRESOURCE::default();
                self.context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut m)).ok()?;
                let pitch = m.RowPitch as usize;
                let data = std::slice::from_raw_parts(m.pData as *const u8, pitch * h as usize);
                let out = f(data, pitch);
                self.context.Unmap(&staging, 0);
                Some(out)
            }
        }
    }

    impl Drop for Capture {
        fn drop(&mut self) {
            let _ = self.session.Close();
            let _ = self.pool.Close();
        }
    }
}

pub fn spawn(shared: SharedRef) {
    std::thread::Builder::new()
        .name("scroll-capture".into())
        .spawn(move || run(shared))
        .expect("scroll thread");
}

fn run(shared: SharedRef) {
    // La captura usa objetos de Windows Runtime: apartamento multihilo, como el de UIA.
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    let (tx, rx) = mpsc::channel::<()>();
    let mut cap: Option<(isize, wgc::Capture)> = None;
    let mut failed_at: Option<Instant> = None;
    let mut tracks: Vec<Track> = Vec::new();
    // Hubo movimiento y aún no se ha pedido la lectura de cuando se queda quieto.
    let mut settle_pending = false;
    let mut stats = (0u32, Duration::ZERO, Instant::now());
    loop {
        if shared.quit_requested.load(Ordering::Relaxed) {
            return;
        }
        let d = shared.rt().discord;
        let on = {
            let c = shared.cfg();
            c.overlay.enabled && c.overlay.ultra_focused
        };
        if !(on && d.found && !d.minimized) || failed_at.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
            if cap.take().is_some() || shared.rt().pixel_scroll {
                shared.rt().pixel_scroll = false;
                tracks.clear();
            }
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }
        if cap.as_ref().is_none_or(|c| c.0 != d.hwnd) {
            tracks.clear();
            match wgc::Capture::new(d.hwnd, tx.clone()) {
                Ok(c) => {
                    cap = Some((d.hwnd, c));
                    failed_at = None;
                    shared.rt().pixel_scroll = true;
                }
                Err(e) => {
                    shared.log(format!("Seguimiento por imagen no disponible ({e}); se usa la accesibilidad."));
                    failed_at = Some(Instant::now());
                    continue;
                }
            }
        }
        // Espera al siguiente fotograma de Discord (llega solo cuando cambia algo), o a que se
        // cumpla el plazo de quieto tras un movimiento.
        let settle_left = tracks.iter().map(|t| SETTLE.saturating_sub(t.moved.elapsed())).max().unwrap_or_default();
        let wait = if settle_pending && !settle_left.is_zero() { settle_left.min(Duration::from_millis(100)) } else { Duration::from_millis(100) };
        match rx.recv_timeout(wait) {
            Ok(()) => while rx.try_recv().is_ok() {},
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
        let now = Instant::now();
        let Some((_, c)) = cap.as_mut() else { continue };
        if let Some(frame) = c.latest() {
            let t = Instant::now();
            let lists = {
                let mut l = shared.rt().adorn.lists.clone();
                l.dedup();
                l
            };
            tracks.retain(|tr| lists.contains(&tr.list));
            for l in &lists {
                // En coordenadas de la imagen, dentro de ella.
                let (x, y) = (l[0] - frame.origin[0], l[1] - frame.origin[1]);
                if x < 0 || y < 0 || x + l[2] > frame.size[0] || y + l[3] > frame.size[1] || l[3] < 40 {
                    continue;
                }
                let bs: Vec<(i32, i32)> = bands(*l).into_iter().map(|(bx, bw)| (bx - frame.origin[0], bw)).collect();
                let nb = bs.len();
                let bw = bs[0].1 as usize;
                let Some(prof) = c.read_bands(&frame, &bs, y, l[3], |px, pitch| profile(px, pitch, nb, bw, l[3] as usize)) else { continue };
                let i = match tracks.iter().position(|tr| tr.list == *l) {
                    Some(i) => i,
                    None => {
                        tracks.push(Track::new(*l));
                        tracks.len() - 1
                    }
                };
                tracks[i].feed(prof, nb, now);
            }
            stats = (stats.0 + 1, stats.1 + t.elapsed(), stats.2);
            publish(&shared, &tracks);
        }
        let moving = tracks.iter().any(|t| t.moved.elapsed() < SETTLE);
        if moving {
            settle_pending = true;
        } else if settle_pending {
            // Quieto el tiempo suficiente: una lectura ahora ya trae las posiciones buenas.
            settle_pending = false;
            shared.uia(crate::uia::UiaReq::Wake);
        }
        if cfg!(debug_assertions) && stats.2.elapsed() > Duration::from_secs(5) && stats.0 > 0 {
            let offs: Vec<String> = tracks.iter().map(|t| format!("{}x{}:{}", t.list[2], t.list[3], t.offset)).collect();
            shared.log(format!("[scroll] {} fotogramas · {:.2} ms de media · listas {}", stats.0, stats.1.as_secs_f64() * 1000.0 / stats.0 as f64, offs.join(" ")));
            stats = (0, Duration::ZERO, Instant::now());
        }
    }
}

/// Publica el estado de cada lista y el desplazamiento respecto a la última lectura.
fn publish(shared: &SharedRef, tracks: &[Track]) {
    let motion: Vec<ListMotion> = tracks.iter().map(|t| ListMotion { list: t.list, offset: t.offset, moved: t.moved }).collect();
    let changed = {
        let mut rt = shared.rt();
        let shifts = shifts_for(&rt.adorn.refs, &motion);
        let generation = rt.adorn.generation;
        rt.motion = motion;
        let changed = rt.shift != (generation, shifts.clone());
        rt.shift = (generation, shifts);
        changed
    };
    if changed {
        shared.repaint();
    }
}

/// Desplazamiento de cada lista desde que valen las posiciones de la última lectura.
pub fn shifts_for(refs: &[([i32; 4], i32)], motion: &[ListMotion]) -> Vec<([i32; 4], i32)> {
    refs.iter()
        .filter_map(|(l, r)| {
            let m = motion.iter().find(|m| m.list == *l)?;
            (m.offset != *r).then_some((*l, m.offset - *r))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Una lista de prueba: filas de 44 px con un «avatar» oscuro y un «nombre» de largo
    /// distinto en cada fila, desplazada `scroll` píxeles. Devuelve BGRA de 3 tiras de 8 px.
    fn list(scroll: i32, h: usize) -> Vec<u8> {
        let mut px = Vec::with_capacity(h * 24 * 4);
        for y in 0..h {
            let yy = y as i32 + scroll;
            let row = yy.div_euclid(44);
            let inrow = yy.rem_euclid(44);
            for b in 0..3 {
                for x in 0..8 {
                    let v: u8 = if (8..36).contains(&inrow) {
                        match b {
                            0 => 60,
                            _ if (x as i32 + b * 8) < (row * 7).rem_euclid(17) + 4 => 220,
                            _ => 40,
                        }
                    } else {
                        40
                    };
                    let v = v.saturating_add((row.rem_euclid(5) * 6) as u8 * (b != 0 && (14..30).contains(&inrow)) as u8);
                    px.extend_from_slice(&[v, v, v, 255]);
                }
            }
        }
        px
    }

    fn prof(scroll: i32) -> Vec<f32> {
        profile(&list(scroll, 600), 24 * 4, 3, 8, 600)
    }

    #[test]
    fn finds_how_far_a_list_scrolled() {
        let key = prof(0);
        // El contenido sube al bajar en la lista: desplazamiento negativo.
        for s in [1, 7, 23, 44, 90, 150] {
            assert_eq!(estimate(&key, &prof(s), 3, 600, 0, 300), Est::Shift(-s), "bajar {s}");
            assert_eq!(estimate(&key, &prof(-s), 3, 600, 0, 300), Est::Shift(s), "subir {s}");
        }
        assert_eq!(estimate(&key, &key, 3, 600, 0, 300), Est::Shift(0));
    }

    #[test]
    fn a_new_view_is_not_taken_for_a_scroll() {
        let key = prof(0);
        let other: Vec<f32> = key.iter().enumerate().map(|(i, v)| if (i / 13) % 2 == 0 { 255.0 - v } else { *v * 0.3 }).collect();
        assert_eq!(estimate(&key, &other, 3, 600, 0, 300), Est::Changed);
        assert_eq!(estimate(&vec![40.0; 1800], &prof(5), 3, 600, 0, 300), Est::Flat);
    }

    #[test]
    fn tracking_does_not_drift_over_a_long_scroll() {
        let mut t = Track::new([0, 0, 24, 600]);
        let now = Instant::now();
        // El primer fotograma es la referencia.
        t.feed(prof(0), 3, now);
        let mut s = 0;
        for step in [3, 9, 17, 25, 31, 37, 41, 43, 40, 33, 22, 12, 5, 2, 1, 0] {
            s += step;
            t.feed(prof(s), 3, now);
        }
        assert_eq!(t.offset, -s);
    }

    #[test]
    fn shifts_are_measured_from_the_reading_refs() {
        let now = Instant::now();
        let l = [0, 0, 10, 100];
        let m = [ListMotion { list: l, offset: -30, moved: now }];
        assert_eq!(shifts_for(&[(l, -10)], &m), vec![(l, -20)]);
        assert!(shifts_for(&[(l, -30)], &m).is_empty());
        assert!(shifts_for(&[([1, 1, 1, 1], 0)], &m).is_empty());
    }
}
