#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
mod i18n;
mod profile;
mod ambient;
mod apng;
mod avatars;
mod activity;
mod focus;
mod inbox;
mod boost;
mod calls;
mod bot;
mod clipboard;
mod composer;
mod cursor;
mod config;
mod marks;
mod dcache;
mod embed;
mod emoji;
mod namefont;
mod media;
mod notch;
mod gif;
mod game;
mod update;
mod devapp;
mod overlay;
mod panel;
mod rpc;
mod scroll;
mod state;
mod theme;
mod tts;
mod uia;
mod util;
mod voice;
mod win;
mod worldclock;

use config::Config;
use eframe::egui::{self, ViewportBuilder, ViewportCommand, ViewportId};
use state::{Shared, SharedRef, ToastKind};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

struct App {
    shared: SharedRef,
    overlay: overlay::Overlay,
    panel: panel::Panel,
    panel_open: bool,
    told_tray: bool,
    /// Ya se le han pedido a Windows las esquinas redondeadas y la sombra del panel.
    panel_styled: bool,
    icon: Arc<egui::IconData>,
    last_save: Instant,
    _tray: Option<TrayIcon>,
}

fn build_tray(shared: &SharedRef) -> Option<TrayIcon> {
    let open = MenuItem::new(tr!("Abrir panel"), true, None);
    let edit = MenuItem::new(tr!("Editar overlay"), true, None);
    let hide = MenuItem::new(tr!("Ocultar / mostrar overlay"), true, None);
    let focus = MenuItem::new(tr!("Empezar o pausar la concentración"), true, None);
    let quit = MenuItem::new(tr!("Salir"), true, None);
    let menu = Menu::new();
    menu.append_items(&[&open, &edit, &hide, &focus, &PredefinedMenuItem::separator(), &quit]).ok()?;
    let icon = tray_icon::Icon::from_rgba(theme::ICON_32.to_vec(), 32, 32).ok()?;
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip(config::APP_NAME)
        .with_icon(icon)
        .build()
        .ok()?;

    let (open_id, edit_id, hide_id, quit_id) = (open.id().clone(), edit.id().clone(), hide.id().clone(), quit.id().clone());
    let focus_id = focus.id().clone();
    let s = shared.clone();
    MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
        if e.id == open_id {
            s.panel_requested.store(true, Ordering::Relaxed);
        } else if e.id == edit_id {
            s.interactive.store(true, Ordering::Relaxed);
            s.overlay_hidden.store(false, Ordering::Relaxed);
        } else if e.id == hide_id {
            s.overlay_hidden.fetch_xor(true, Ordering::Relaxed);
        } else if e.id == focus_id {
            crate::focus::start_or_pause(&s);
        } else if e.id == quit_id {
            s.quit_requested.store(true, Ordering::Relaxed);
        }
        s.repaint();
    }));
    let s = shared.clone();
    TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
            s.panel_requested.store(true, Ordering::Relaxed);
            s.repaint();
        }
    }));
    Some(tray)
}

fn spawn_stats(shared: SharedRef) {
    std::thread::Builder::new()
        .name("stats".into())
        .spawn(move || {
            let mut sys = sysinfo::System::new();
            loop {
                if shared.quit_requested.load(Ordering::Relaxed) {
                    return;
                }
                if shared.stats_wanted.load(Ordering::Relaxed) {
                    sys.refresh_cpu_usage();
                    sys.refresh_memory();
                    shared.rt().stats = state::SysStats {
                        cpu: sys.global_cpu_usage(),
                        ram_used: sys.used_memory(),
                        ram_total: sys.total_memory(),
                    };
                    shared.repaint();
                    std::thread::sleep(Duration::from_secs(2));
                } else {
                    std::thread::sleep(Duration::from_millis(500));
                }
            }
        })
        .expect("stats thread");
}

fn spawn_reminders(shared: SharedRef, rt: &tokio::runtime::Handle) {
    rt.spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        loop {
            tick.tick().await;
            let now = chrono::Local::now().timestamp();
            let due: Vec<config::Reminder> = {
                let cfg = shared.cfg();
                if !cfg.reminders.iter().any(|r| r.due <= now) {
                    continue;
                }
                cfg.reminders.iter().filter(|r| r.due <= now).cloned().collect()
            };
            shared.edit_cfg(|c| c.reminders.retain(|r| r.due > now));
            for r in due {
                win::beep();
                shared.toast(ToastKind::Alert, r.text.clone());
                if let Some(user) = r.user_id {
                    if let Err(e) = bot::dm_user(user, tr!("**Recordatorio:** {}", r.text)).await {
                        shared.log(format!("No se pudo enviar el DM del recordatorio: {e}"));
                    }
                }
            }
        }
    });
}

impl App {
    fn save_if_needed(&mut self, force: bool) {
        if (force || self.last_save.elapsed() > Duration::from_millis(800))
            && self.shared.config_dirty.swap(false, Ordering::Relaxed)
        {
            self.last_save = Instant::now();
            if let Err(e) = self.shared.cfg().clone().save() {
                self.shared.log(format!("No se pudo guardar la configuración: {e}"));
            }
        } else if self.shared.config_dirty.load(Ordering::Relaxed) {
            // Hay cambios sin guardar: volver a mirar en un momento.
            if let Some(ctx) = self.shared.ctx.get() {
                ctx.request_repaint_after(Duration::from_millis(900));
            }
        }
    }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.shared.quit_requested.load(Ordering::Relaxed) {
            cursor::restore();
            bot::stop();
            activity::flush();
            calls::flush(&self.shared);
            inbox::flush();
            self.save_if_needed(true);
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        // La ventana raíz es el overlay: Alt+F4 sobre ella solo sale del modo edición.
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.shared.interactive.store(false, Ordering::Relaxed);
        }

        // Tema de color elegido (panel y overlay comparten contexto).
        let (palette, surface) = {
            let cfg = self.shared.cfg();
            use chrono::Timelike;
            (cfg.overlay.look.palette(), cfg.overlay.look.panel_at(chrono::Local::now().hour()).index())
        };
        theme::apply_palette(ctx, palette, surface);

        let panel_id = ViewportId::from_hash_of("panel");
        if self.shared.panel_requested.swap(false, Ordering::Relaxed) {
            if self.panel_open {
                ctx.send_viewport_cmd_to(panel_id, ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd_to(panel_id, ViewportCommand::Focus);
            }
            self.panel_open = true;
        }

        self.overlay.update(ctx, &self.shared);

        if self.panel_open {
            let mut builder = ViewportBuilder::default()
                .with_title(config::APP_NAME)
                .with_inner_size([1060.0, 820.0])
                .with_min_inner_size([820.0, 540.0])
                // Barra de título propia (ver `Panel::title_bar`).
                .with_decorations(false)
                .with_icon(self.icon.clone());
            // Solo depuración: HZ_PANEL_OFFSCREEN abre el panel fuera de la pantalla y sin
            // activarlo, para capturarlo sin quitar el foco a lo que estés usando.
            if cfg!(debug_assertions) && std::env::var_os("HZ_PANEL_OFFSCREEN").is_some() {
                builder = builder.with_position([-12000.0, 200.0]).with_active(false);
            }
            let shared = self.shared.clone();
            let panel = &mut self.panel;
            let mut close = false;
            let styled = &mut self.panel_styled;
            ctx.show_viewport_immediate(panel_id, builder, |ctx, _class| {
                panel.show(ctx, &shared);
                if ctx.input(|i| i.viewport().close_requested()) || std::mem::take(&mut panel.close_requested) {
                    close = true;
                }
                // Sin la barra de Windows se pierden las esquinas redondeadas y la sombra de
                // Windows 11: se vuelven a pedir una vez creada la ventana.
                if !*styled {
                    *styled = win::style_frameless(config::APP_NAME);
                }
            });
            if close {
                self.panel_styled = false;
            }
            if close {
                self.panel_open = false;
                if !self.told_tray {
                    self.told_tray = true;
                    self.shared.toast(ToastKind::Info, tr!("Horizon dsOverlay sigue en la bandeja. Ctrl+Shift+P para abrir el panel."));
                }
            }
        }

        self.save_if_needed(false);
    }
}

fn main() -> eframe::Result {
    // Copia de Horizon haciéndose pasar por un juego («Juego simulado → Detectado de verdad»):
    // no arranca nada, solo espera a que Horizon se cierre.
    if std::env::args().nth(1).as_deref() == Some(game::STUB_ARG) {
        game::stub_main();
        return Ok(());
    }
    // Actualización portable: la copia vieja aún se está cerrando y tiene el candado de
    // instancia única.
    let after_update = update::after_update_pid();
    if let Some(pid) = after_update {
        win::wait_for_exit(pid, std::time::Duration::from_secs(20));
    }
    // Solo depuración: con otra carpeta de datos (HZ_DATA_DIR) puede abrirse junto a la copia
    // instalada, para capturas y pruebas sin cerrar la tuya.
    let separate = cfg!(debug_assertions) && std::env::var_os("HZ_DATA_DIR").is_some();
    if !separate && !win::single_instance() {
        return Ok(());
    }
    let mut config = Config::load();
    i18n::set(&config.lang);
    config.narrator.localize_defaults();
    if config.autostart {
        // Rehace la entrada con la ruta de este ejecutable (por si cambió de nombre o de sitio).
        let _ = win::set_autostart(true);
    }
    let start_hidden = config.start_hidden;
    let bot_autostart = config.bot.autostart && !config.bot.token_protected.is_empty();
    let shared = Shared::new(config);
    if after_update.is_some() {
        shared.toast(ToastKind::Info, tr!("Horizon se ha actualizado a la versión {}", update::VERSION));
    }

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("async")
        .enable_all()
        .build()
        .expect("tokio runtime");
    let handle = runtime.handle().clone();

    let icon = Arc::new(egui::IconData { rgba: theme::ICON_64.to_vec(), width: 64, height: 64 });
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("Horizon dsOverlay HUD")
            .with_transparent(true)
            .with_decorations(false)
            .with_mouse_passthrough(true)
            .with_taskbar(false)
            .with_resizable(false)
            .with_active(false)
            .with_inner_size([320.0, 240.0])
            .with_position([0.0, 0.0])
            .with_icon(icon.clone()),
        persist_window: false,
        ..Default::default()
    };

    eframe::run_native(
        config::APP_NAME,
        options,
        Box::new(move |cc| {
            theme::setup(&cc.egui_ctx);
            // Si la vez anterior se cerró con el cursor propio puesto, se devuelve el tuyo; y
            // si Horizon falla, también.
            cursor::cleanup_at_start();
            let prev_hook = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                cursor::restore();
                prev_hook(info);
            }));
            let _ = shared.ctx.set(cc.egui_ctx.clone());
            // Los hilos arrancan después de crear la ventana, cuando el proceso ya es DPI-aware.
            win::spawn_tracker(shared.clone());
            win::spawn_hotkeys(shared.clone());
            clipboard::spawn_watcher(shared.clone());
            rpc::spawn(shared.clone());
            game::spawn(shared.clone());
            update::spawn(shared.clone());
            boost::spawn(shared.clone());
            calls::spawn(shared.clone());
            focus::spawn(shared.clone());
            spawn_stats(shared.clone());
            media::spawn(shared.clone());
            spawn_reminders(shared.clone(), &handle);
            dcache::spawn(shared.clone());
            voice::spawn(shared.clone(), handle.clone());
            uia::spawn(shared.clone(), handle.clone());
            scroll::spawn(shared.clone());
            composer::spawn(shared.clone());
            if bot_autostart {
                panel::start_bot(&shared, &handle);
            }
            shared.log("Horizon dsOverlay iniciado");
            let tray = build_tray(&shared);
            Ok(Box::new(App {
                shared: shared.clone(),
                overlay: overlay::Overlay::new(handle.clone()),
                panel: panel::Panel::new(handle.clone()),
                // Solo depuración: HZ_NO_PANEL arranca sin abrir el panel (pruebas sin quitar el foco).
                panel_open: if cfg!(debug_assertions) && std::env::var_os("HZ_PANEL_OFFSCREEN").is_some() {
                    true
                } else {
                    !start_hidden && !(cfg!(debug_assertions) && std::env::var_os("HZ_NO_PANEL").is_some())
                },
                told_tray: false,
                panel_styled: false,
                icon,
                last_save: Instant::now(),
                _tray: tray,
            }))
        }),
    )?;
    drop(runtime);
    Ok(())
}
