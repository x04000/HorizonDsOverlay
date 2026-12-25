//! Concentración (Pomodoro) y «no molestar».
//!
//! - Concentración: una fase de trabajo (25 min por defecto) y luego un descanso (5 min). Al
//!   acabar cada fase sale un aviso, aunque esté activo «no molestar».
//! - No molestar: mientras dura, los avisos de Horizon no salen encima de Discord (siguen en el
//!   registro de Detección). Se activa por horario, con un juego o vídeo a pantalla completa
//!   (lo que Windows llama «ocupado» o «modo presentación») o mientras te concentras. Al
//!   terminar, un aviso dice cuántos se callaron.

use crate::config::FocusCfg;
use crate::state::{SharedRef, ToastKind};
use crate::tr;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Phase {
    #[default]
    Idle,
    Work,
    Break,
}

#[derive(Clone, Default, Debug)]
pub struct Focus {
    pub phase: Phase,
    /// Cuándo acaba la fase, si está corriendo.
    pub ends: Option<Instant>,
    /// Lo que quedaba al pausar.
    pub paused: Option<Duration>,
    /// Duración de la fase entera (para la barra).
    pub total: Duration,
    /// Rondas de concentración terminadas desde que abriste Horizon.
    pub rounds: u32,
}

impl Focus {
    pub fn left_at(&self, now: Instant) -> Duration {
        match (self.paused, self.ends) {
            (Some(p), _) => p,
            (None, Some(e)) => e.saturating_duration_since(now),
            _ => Duration::ZERO,
        }
    }

    pub fn left(&self) -> Duration {
        self.left_at(Instant::now())
    }

    /// Parte de la fase ya hecha, de 0 a 1.
    pub fn done(&self) -> f32 {
        if self.total.is_zero() {
            return 0.0;
        }
        1.0 - self.left().as_secs_f32() / self.total.as_secs_f32()
    }

    pub fn paused(&self) -> bool {
        self.paused.is_some()
    }

    /// Fase de trabajo corriendo (no en pausa).
    pub fn working(&self) -> bool {
        self.phase == Phase::Work && self.paused.is_none()
    }

    fn begin(&mut self, phase: Phase, minutes: u16, now: Instant) {
        self.phase = phase;
        self.total = Duration::from_secs(u64::from(minutes.max(1)) * 60);
        self.ends = Some(now + self.total);
        self.paused = None;
    }

    fn reset(&mut self) {
        *self = Focus { rounds: self.rounds, ..Default::default() };
    }

    /// Si la fase ha terminado, pasa a la siguiente y devuelve el aviso.
    fn advance(&mut self, cfg: &FocusCfg, now: Instant) -> Option<String> {
        if self.paused.is_some() || self.phase == Phase::Idle || self.ends.is_some_and(|e| now < e) {
            return None;
        }
        match self.phase {
            Phase::Work => {
                self.rounds += 1;
                self.begin(Phase::Break, cfg.break_min, now);
                Some(tr!("Buen trabajo: ahora descansa {} min", cfg.break_min).to_string())
            }
            _ => {
                self.reset();
                Some(tr!("Se acabó el descanso. ¿Otra ronda?").to_string())
            }
        }
    }
}

/// Empieza, pausa o sigue.
pub fn start_or_pause(shared: &SharedRef) {
    let minutes = shared.cfg().focus.work_min;
    {
        let mut rt = shared.rt();
        let f = &mut rt.focus;
        let now = Instant::now();
        match (f.phase, f.paused) {
            (Phase::Idle, _) => f.begin(Phase::Work, minutes, now),
            (_, Some(left)) => {
                f.ends = Some(now + left);
                f.paused = None;
            }
            (_, None) => {
                f.paused = Some(f.left_at(now));
                f.ends = None;
            }
        }
    }
    shared.repaint();
}

/// Para el temporizador (las rondas hechas se quedan).
pub fn stop(shared: &SharedRef) {
    shared.rt().focus.reset();
    shared.repaint();
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DndReason {
    Schedule,
    Fullscreen,
    Focus,
}

impl DndReason {
    pub fn label(self) -> &'static str {
        match self {
            Self::Schedule => tr!("por horario"),
            Self::Fullscreen => tr!("por pantalla completa"),
            Self::Focus => tr!("mientras te concentras"),
        }
    }
}

/// Hay un juego o un vídeo a pantalla completa delante, o Windows está en modo presentación.
/// «Ocupado» de Windows no sirve: lo dan también otros programas con capas encima de la
/// pantalla (overlays de audio o de la gráfica). Se mira la ventana de delante: si ocupa todo
/// su monitor y no es el escritorio ni Discord.
fn fullscreen_now(discord_focused: bool) -> bool {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN};
    use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, GetWindowRect};
    if unsafe { SHQueryUserNotificationState() }.is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE) {
        return true;
    }
    if discord_focused {
        return false;
    }
    unsafe {
        let h = GetForegroundWindow();
        if h.is_invalid() {
            return false;
        }
        let mut buf = [0u16; 64];
        let n = GetClassNameW(h, &mut buf).max(0) as usize;
        let class = String::from_utf16_lossy(&buf[..n]);
        if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            return false;
        }
        let mut r = RECT::default();
        if GetWindowRect(h, &mut r).is_err() {
            return false;
        }
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool() {
            return false;
        }
        let m = mi.rcMonitor;
        r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
    }
}

fn minute_of_day() -> u16 {
    use chrono::Timelike;
    let now = chrono::Local::now();
    (now.hour() * 60 + now.minute()) as u16
}

/// Cada segundo: avanza la concentración y decide si toca «no molestar».
pub fn spawn(shared: SharedRef) {
    std::thread::Builder::new()
        .name("focus".into())
        .spawn(move || {
            let started = Instant::now();
            let mut weekly_done = false;
            // Solo depuración: HZ_FOCUS_DEMO=1 empieza la concentración al abrir (capturas).
            if cfg!(debug_assertions) && std::env::var_os("HZ_FOCUS_DEMO").is_some() {
                start_or_pause(&shared);
            }
            loop {
                if shared.quit_requested.load(Ordering::Relaxed) {
                    return;
                }
                let (dnd, focus) = {
                    let cfg = shared.cfg();
                    (cfg.dnd.clone(), cfg.focus.clone())
                };
                let msg = shared.rt().focus.advance(&focus, Instant::now());
                if let Some(m) = msg {
                    shared.toast(ToastKind::Focus, m);
                }
                let working = shared.rt().focus.working();
                let reason = if working && focus.mute {
                    Some(DndReason::Focus)
                } else if dnd.scheduled && dnd.in_schedule(minute_of_day()) {
                    Some(DndReason::Schedule)
                } else if dnd.fullscreen && fullscreen_now(shared.rt().discord.focused) {
                    Some(DndReason::Fullscreen)
                } else {
                    None
                };
                let (changed, ended) = {
                    let mut rt = shared.rt();
                    let changed = rt.dnd != reason;
                    let ended = if rt.dnd.is_some() && reason.is_none() { Some(std::mem::take(&mut rt.muted)) } else { None };
                    rt.dnd = reason;
                    (changed, ended)
                };
                if let Some(n) = ended.filter(|n| *n > 0 && dnd.summary) {
                    shared.toast(ToastKind::Info, tr!("No molestar ha terminado: se callaron {} avisos (están en Detección).", n));
                }
                if changed {
                    shared.repaint();
                }
                // El resumen semanal, una vez por semana y con Horizon ya en marcha.
                if !weekly_done && started.elapsed() > Duration::from_secs(40) {
                    weekly_done = true;
                    crate::activity::weekly_toast(&shared);
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        })
        .expect("hilo de concentración");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{DndCfg, LookCfg, PanelTheme};

    #[test]
    fn work_then_break_then_idle() {
        let cfg = FocusCfg { work_min: 25, break_min: 5, mute: true };
        let t0 = Instant::now();
        let mut f = Focus::default();
        f.begin(Phase::Work, cfg.work_min, t0);
        assert_eq!(f.advance(&cfg, t0 + Duration::from_secs(60)), None);
        assert!(f.advance(&cfg, t0 + Duration::from_secs(25 * 60)).is_some());
        assert_eq!((f.phase, f.rounds), (Phase::Break, 1));
        let t1 = t0 + Duration::from_secs(25 * 60);
        assert!(f.advance(&cfg, t1 + Duration::from_secs(5 * 60)).is_some());
        assert_eq!((f.phase, f.rounds), (Phase::Idle, 1));
        // En pausa no avanza.
        f.begin(Phase::Work, 1, t0);
        f.paused = Some(Duration::from_secs(30));
        assert_eq!(f.advance(&cfg, t0 + Duration::from_secs(600)), None);
    }

    #[test]
    fn schedule_crosses_midnight() {
        let d = DndCfg { scheduled: true, from: 23 * 60, to: 8 * 60, ..Default::default() };
        assert!(d.in_schedule(23 * 60 + 30));
        assert!(d.in_schedule(3 * 60));
        assert!(!d.in_schedule(8 * 60));
        assert!(!d.in_schedule(15 * 60));
        let d = DndCfg { from: 14 * 60, to: 16 * 60, ..d };
        assert!(d.in_schedule(15 * 60) && !d.in_schedule(16 * 60));
    }

    #[test]
    fn panel_follows_the_hour() {
        let mut l = LookCfg { panel: PanelTheme::Midnight, ..Default::default() };
        assert_eq!(l.panel_at(12), PanelTheme::Midnight);
        l.auto_panel = true;
        assert_eq!(l.panel_at(12), PanelTheme::Light);
        assert_eq!(l.panel_at(22), PanelTheme::Midnight);
        assert_eq!(l.panel_at(7), PanelTheme::Midnight);
        l.panel = PanelTheme::Light;
        assert_eq!(l.panel_at(22), PanelTheme::Horizon);
    }

    #[test]
    #[ignore]
    fn print_notification_state() {
        eprintln!("pantalla completa ahora: {}", fullscreen_now(false));
    }
}
