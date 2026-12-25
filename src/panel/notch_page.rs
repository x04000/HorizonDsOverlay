//! Página «Isla» del panel: vista previa en vivo y todo lo que se puede cambiar.

use super::{Panel, NotchPreview};
use crate::config::{BorderStyle, BrandColors, NotchAlign, NotchEdge, NotchFill, NotchIcon, NotchInfo, NotchShape};
use crate::notch::Mode;
use crate::state::{SharedRef, ToastKind};
use crate::theme::{self, card, ic, muted, section, toggle_row, col_text, col_warn};
use eframe::egui::{self, pos2, vec2, Color32, Rect, RichText, Ui};

/// Opciones de los huecos de la isla recogida, en el orden del desplegable.
const INFOS: [NotchInfo; 8] =
    [NotchInfo::Place, NotchInfo::Clock, NotchInfo::Date, NotchInfo::Music, NotchInfo::System, NotchInfo::Timer, NotchInfo::Unread, NotchInfo::Off];

fn info_label(i: NotchInfo) -> &'static str {
    match i {
        NotchInfo::Place => tr!("Servidor o conversación"),
        NotchInfo::Clock => tr!("Hora"),
        NotchInfo::Date => tr!("Fecha"),
        NotchInfo::Music => tr!("Música que suena"),
        NotchInfo::System => tr!("CPU y RAM"),
        NotchInfo::Timer => tr!("Temporizador"),
        NotchInfo::Unread => tr!("Avisos sin leer"),
        NotchInfo::Off => tr!("Nada"),
    }
}

fn label(ui: &mut Ui, text: &str) {
    ui.add_sized(vec2(130.0, 22.0), egui::Label::new(RichText::new(text).color(col_text())).wrap_mode(egui::TextWrapMode::Truncate));
}

/// Dos colores con «De … a …» (o uno solo).
fn colors_row(ui: &mut Ui, cols: &mut [[u8; 3]; 2], two: bool) {
    ui.horizontal(|ui| {
        label(ui, if two { tr!("Colores") } else { tr!("Color") });
        if two {
            ui.label(RichText::new(tr!("De")).color(col_text()));
            ui.color_edit_button_srgb(&mut cols[0]);
            ui.label(RichText::new("a").color(col_text()));
            ui.color_edit_button_srgb(&mut cols[1]);
            if theme::secondary(ui, Some(ic::SWITCH), tr!("Invertir")).clicked() {
                cols.swap(0, 1);
            }
        } else {
            ui.color_edit_button_srgb(&mut cols[0]);
        }
    });
}

/// Llamadas de servidor o de MD: llegan por la conexión de voz con tu aplicación. Si no está
/// activa, se dice aquí por qué no salen.
fn voice_note(ui: &mut Ui, shared: &SharedRef) {
    use crate::state::ServiceStatus;
    let (status, err) = {
        let rt = shared.rt();
        (rt.voice_status, rt.voice_error.clone())
    };
    match status {
        ServiceStatus::On => {
            ui.label(muted(tr!("Conexión de voz activa: sale en cualquier llamada, de servidor o de MD.")));
        }
        ServiceStatus::Connecting => {
            ui.label(muted(tr!("Conectando con la voz de Discord…")));
        }
        _ => {
            let why = if err.trim().is_empty() { tr!("está desactivada").to_string() } else { err };
            ui.label(RichText::new(tr!("Las llamadas salen con la conexión de voz de «Aplicación de Discord», y ahora no está activa: {}", why)).color(col_warn()).size(12.5));
        }
    }
}

impl Panel {
    pub(super) fn notch_page(&mut self, ui: &mut Ui, shared: &SharedRef) {
        Self::header(
            ui,
            tr!("Isla"),
            tr!("Una pieza arriba o abajo de Discord, como el notch de un Mac, que enseña lo que elijas y crece cuando pasa algo. Solo recibe clics abierta y con los botones de la música; si no, lo de debajo se sigue usando."),
        );
        let orig = shared.cfg().overlay.notch.clone();
        let theme_cols = shared.cfg().overlay.look.palette();
        let mut n = orig.clone();
        if let Some(p) = self.picked_notch_icon.lock().unwrap().take() {
            n.icon_path = p;
            n.icon = NotchIcon::Custom;
        }

        // ---- Activar y vista previa
        card(ui, "", |ui| {
            toggle_row(ui, tr!("Usar la isla"), tr!("Desactivada por defecto. Todo lo de esta página se ve aquí abajo aunque esté apagada."), &mut n.enabled);
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr!("Vista previa")).color(col_text()));
                let mut i = match self.notch_preview.mode {
                    Mode::Compact => 0,
                    Mode::Toast => 1,
                    Mode::Open => 2,
                };
                if theme::segmented(ui, &mut i, &[tr!("Recogida"), tr!("Con un aviso"), tr!("Abierta")]) {
                    self.notch_preview.mode = [Mode::Compact, Mode::Toast, Mode::Open][i];
                }
            });
            let mode = self.notch_preview.mode;
            let h = if mode == Mode::Open { 330.0 } else { 96.0 };
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), egui::Sense::hover());
            // Fondo parecido a Discord: su barra de arriba y el chat.
            let p = ui.painter();
            p.rect_filled(rect, 8.0, Color32::from_rgb(0x31, 0x33, 0x38));
            let bar = if n.edge == NotchEdge::Bottom {
                Rect::from_min_max(pos2(rect.left(), rect.bottom() - 32.0), rect.max)
            } else {
                Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + 32.0))
            };
            let corners = if n.edge == NotchEdge::Bottom { egui::CornerRadius { nw: 0, ne: 0, sw: 8, se: 8 } } else { egui::CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 } };
            p.rect_filled(bar, corners, Color32::from_rgb(0x1E, 0x1F, 0x22));
            let (voice, toasts) = {
                let rt = shared.rt();
                (rt.voice.clone(), rt.toasts.iter().map(|t| (t.text.clone(), t.kind, t.at.elapsed().as_secs_f32())).collect::<Vec<_>>())
            };
            // En «Con un aviso» se enseña el último aviso de verdad o, si no hay, uno que dice
            // que es de muestra.
            let sample = [(tr!("Así se ve un aviso en la isla").to_string(), ToastKind::Info, 1.0f32)];
            let toasts: &[(String, ToastKind, f32)] = match mode {
                Mode::Toast if toasts.is_empty() => &sample,
                Mode::Toast => &toasts,
                _ => &[],
            };
            let data = crate::notch::Data::new(shared, voice.as_ref(), toasts, 6.0, None);
            self.notch_preview.notch.preview(ui, rect, &n, theme_cols, &data, mode);
            if data.media.is_none() && (n.uses(NotchInfo::Music) || n.open.music) {
                ui.label(muted(if n.enabled { tr!("La música sale cuando algo suena en Windows (Spotify, el navegador...).") } else { tr!("Activa la isla para ver aquí la música que suena.") }));
            }
        });

        // ---- Estilo
        ui.add_space(14.0);
        section(ui, tr!("Estilo"), tr!("Forma, colores y tamaño."));
        card(ui, "", |ui| {
            ui.horizontal(|ui| {
                label(ui, tr!("Forma"));
                const SHAPES: [NotchShape; 4] = [NotchShape::Mac, NotchShape::Pill, NotchShape::Card, NotchShape::Split];
                let mut i = SHAPES.iter().position(|s| *s == n.shape).unwrap_or(1);
                if theme::segmented(ui, &mut i, &[tr!("Mac"), tr!("Pastilla"), tr!("Tarjeta"), tr!("Dividida")]) {
                    n.shape = SHAPES[i];
                }
            });
            ui.label(muted(match n.shape {
                NotchShape::Mac => tr!("Pegada al borde, con las esquinas de fuera curvadas hacia dentro, como el notch de un Mac."),
                NotchShape::Pill => tr!("Flotando, con los extremos redondos."),
                NotchShape::Card => tr!("Flotando, con las esquinas poco redondeadas."),
                NotchShape::Split => tr!("El icono en una burbuja aparte y el resto al lado; al abrirse se juntan."),
            }));
            ui.separator();
            ui.horizontal(|ui| {
                label(ui, tr!("Relleno"));
                const FILLS: [NotchFill; 4] = [NotchFill::Black, NotchFill::Theme, NotchFill::Color, NotchFill::Gradient];
                let mut i = FILLS.iter().position(|s| *s == n.fill).unwrap_or(0);
                if theme::segmented(ui, &mut i, &[tr!("Negro"), tr!("Tema oscurecido"), tr!("Un color"), tr!("Degradado")]) {
                    n.fill = FILLS[i];
                }
            });
            match n.fill {
                NotchFill::Color => colors_row(ui, &mut n.fill_colors, false),
                NotchFill::Gradient => colors_row(ui, &mut n.fill_colors, true),
                _ => {}
            }
            ui.horizontal(|ui| {
                label(ui, tr!("Opacidad"));
                ui.add(egui::Slider::new(&mut n.opacity, 0.35..=1.0).show_value(false));
                ui.label(muted(format!("{:.0} %", n.opacity * 100.0)));
            });
            ui.label(muted(tr!("Con colores claros el texto pasa a oscuro solo, para que se lea.")));
            ui.separator();
            ui.horizontal(|ui| {
                label(ui, tr!("Borde"));
                const STYLES: [BorderStyle; 4] = [BorderStyle::Off, BorderStyle::Line, BorderStyle::Glow, BorderStyle::Flow];
                let mut i = STYLES.iter().position(|s| *s == n.border).unwrap_or(0);
                if theme::segmented(ui, &mut i, &[tr!("Sin borde"), tr!("Línea"), tr!("Resplandor"), tr!("En movimiento")]) {
                    n.border = STYLES[i];
                }
            });
            if n.border != BorderStyle::Off {
                ui.horizontal(|ui| {
                    label(ui, tr!("Color del borde"));
                    const MODES: [BrandColors; 3] = [BrandColors::Theme, BrandColors::Custom, BrandColors::Solid];
                    let mut i = MODES.iter().position(|m| *m == n.border_colors).unwrap_or(0);
                    if theme::segmented(ui, &mut i, &[tr!("Degradado del tema"), tr!("Degradado propio"), tr!("Color liso")]) {
                        n.border_colors = MODES[i];
                    }
                });
                match n.border_colors {
                    BrandColors::Custom => colors_row(ui, &mut n.border_custom, true),
                    BrandColors::Solid => colors_row(ui, &mut n.border_custom, false),
                    BrandColors::Theme => {}
                }
                if n.border == BorderStyle::Flow && !theme::motion() {
                    ui.label(RichText::new(tr!("Las animaciones de Windows están desactivadas: el borde se queda quieto.")).color(col_warn()).size(12.5));
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                label(ui, tr!("Tamaño"));
                ui.add(egui::Slider::new(&mut n.scale, 0.8..=1.4).show_value(false));
                ui.label(muted(format!("{:.0} %", n.scale * 100.0)));
            });
        });

        // ---- Posición
        ui.add_space(14.0);
        section(ui, tr!("Posición"), tr!("En qué borde de Discord va y hacia qué lado."));
        card(ui, "", |ui| {
            ui.horizontal(|ui| {
                label(ui, tr!("Borde"));
                let mut i = if n.edge == NotchEdge::Bottom { 1 } else { 0 };
                if theme::segmented(ui, &mut i, &[tr!("Arriba"), tr!("Abajo")]) {
                    n.edge = [NotchEdge::Top, NotchEdge::Bottom][i];
                }
            });
            if n.edge == NotchEdge::Bottom {
                ui.label(muted(tr!("Abajo queda encima del cuadro de mensaje mientras está abierta o con un aviso.")));
            }
            ui.horizontal(|ui| {
                label(ui, tr!("Alineación"));
                const ALIGNS: [NotchAlign; 3] = [NotchAlign::Left, NotchAlign::Center, NotchAlign::Right];
                let mut i = ALIGNS.iter().position(|s| *s == n.align).unwrap_or(1);
                if theme::segmented(ui, &mut i, &[tr!("Izquierda"), tr!("Centro"), tr!("Derecha")]) {
                    n.align = ALIGNS[i];
                }
            });
            ui.horizontal(|ui| {
                label(ui, tr!("Desplazamiento"));
                ui.add(egui::Slider::new(&mut n.offset, -600.0..=600.0).show_value(false));
                ui.label(muted(format!("{:+.0} px", n.offset)));
                if n.offset != 0.0 && theme::secondary(ui, Some(ic::REFRESH), tr!("A cero")).clicked() {
                    n.offset = 0.0;
                }
            });
            ui.add_enabled_ui(n.shape != NotchShape::Mac, |ui| {
                ui.horizontal(|ui| {
                    label(ui, tr!("Separación del borde"));
                    ui.add(egui::Slider::new(&mut n.gap, 0.0..=40.0).show_value(false));
                    ui.label(muted(format!("{:.0} px", n.gap)));
                });
            });
            if n.shape == NotchShape::Mac {
                ui.label(muted(tr!("La forma Mac va siempre pegada al borde.")));
            }
            ui.separator();
            toggle_row(ui, tr!("Icono a la derecha"), tr!("El icono pasa al otro extremo y el resto se ordena al revés"), &mut n.mirror);
        });

        // ---- Icono
        ui.add_space(14.0);
        section(ui, tr!("Icono"), tr!("Lo que va en el extremo de la isla."));
        let picker = self.picked_notch_icon.clone();
        card(ui, "", |ui| {
            ui.horizontal(|ui| {
                label(ui, tr!("Icono"));
                const ICONS: [NotchIcon; 4] = [NotchIcon::Horizon, NotchIcon::Diamond, NotchIcon::Custom, NotchIcon::Off];
                let mut i = ICONS.iter().position(|s| *s == n.icon).unwrap_or(0);
                if theme::segmented(ui, &mut i, &[tr!("Logo de Horizon"), tr!("Rombo"), tr!("Imagen propia"), tr!("Ninguno")]) {
                    n.icon = ICONS[i];
                }
            });
            if n.icon == NotchIcon::Custom {
                let path = n.icon_path.trim().to_string();
                let name = std::path::Path::new(&path).file_name().map(|x| x.to_string_lossy().into_owned());
                match &name {
                    Some(f) if std::path::Path::new(&path).is_file() => {
                        ui.label(RichText::new(tr!("Imagen: {}", f)).color(col_text()));
                    }
                    Some(f) => {
                        ui.label(RichText::new(tr!("No se encuentra «{}»: se usa el logo de Horizon.", f)).color(col_warn()).size(12.5));
                    }
                    None => {
                        ui.label(muted(tr!("Sin imagen elegida: se usa el logo de Horizon.")));
                    }
                }
                ui.horizontal(|ui| {
                    if theme::secondary(ui, Some(ic::FOLDER), tr!("Elegir imagen")).clicked() {
                        let ctx = ui.ctx().clone();
                        std::thread::spawn(move || {
                            if let Some(p) = crate::win::pick_image() {
                                *picker.lock().unwrap() = Some(p);
                                ctx.request_repaint();
                            }
                        });
                    }
                });
                ui.label(muted(tr!("PNG, GIF o APNG; los animados se mueven.")));
            }
        });

        // ---- Recogida
        ui.add_space(14.0);
        section(ui, tr!("Qué enseña recogida"), tr!("Lo que se ve siempre, al lado del icono."));
        card(ui, "", |ui| {
            for (title, slot, salt) in [(tr!("Centro"), &mut n.main, "notch-main"), (tr!("Lado"), &mut n.side, "notch-side")] {
                ui.horizontal(|ui| {
                    label(ui, title);
                    egui::ComboBox::from_id_salt(salt).selected_text(info_label(*slot)).width(220.0).show_ui(ui, |ui| {
                        for i in INFOS {
                            ui.selectable_value(slot, i, info_label(i));
                        }
                    });
                });
            }
            ui.label(muted(tr!("Si algo no tiene nada que enseñar (sin música, sin temporizador...), su hueco desaparece. Los avisos sin leer salen solos en un globo rojo si no los has puesto en un hueco.")));
            ui.separator();
            toggle_row(ui, tr!("Cambiar en llamada"), tr!("El icono pasa a ser unas barras que se mueven cuando alguien habla, y el lado, el tiempo de llamada"), &mut n.auto_call);
            voice_note(ui, shared);
            ui.separator();
            toggle_row(ui, tr!("Cambiar con música sonando"), tr!("La canción ocupa el centro y su portada el icono mientras suena"), &mut n.auto_music);
        });

        // ---- Abierta
        ui.add_space(14.0);
        section(ui, tr!("Qué enseña abierta"), tr!("Al dejar el ratón encima un momento."));
        card(ui, "", |ui| {
            toggle_row(ui, tr!("Abrir al pasar el ratón"), "", &mut n.hover);
            ui.add_enabled_ui(n.hover, |ui| {
                ui.separator();
                let o = &mut n.open;
                ui.columns(2, |cols| {
                    toggle_row(&mut cols[0], tr!("Hora y fecha"), "", &mut o.clock);
                    toggle_row(&mut cols[1], tr!("Servidor y canal"), "", &mut o.place);
                    toggle_row(&mut cols[0], tr!("Avisos sin leer"), "", &mut o.unread);
                    toggle_row(&mut cols[1], tr!("Tu llamada"), "", &mut o.call);
                    toggle_row(&mut cols[0], tr!("Música"), "", &mut o.music);
                    toggle_row(&mut cols[1], tr!("CPU y RAM"), "", &mut o.system);
                    toggle_row(&mut cols[0], tr!("Temporizador"), "", &mut o.timer);
                });
                if n.open.music {
                    ui.label(muted(tr!("La música trae portada, progreso y botones para la canción anterior, pausar y la siguiente. Mientras la isla está abierta con la música, su zona recibe clics.")));
                }
            });
            ui.separator();
            toggle_row(ui, tr!("Avisos dentro de la isla"), tr!("Borrados, recordatorios y demás avisos salen en la isla en vez de en la pila de arriba"), &mut n.toasts);
        });
        ui.add_space(8.0);
        if theme::secondary(ui, Some(ic::REFRESH), tr!("Volver al estilo inicial")).clicked() {
            n = crate::config::NotchCfg { enabled: n.enabled, ..Default::default() };
        }

        if n != orig {
            shared.edit_cfg(|c| c.overlay.notch = n);
        }
    }
}

impl NotchPreview {
    pub(super) fn new(rt: tokio::runtime::Handle) -> Self {
        // Solo depuración: HZ_NOTCH_DEMO=toast|open abre la vista previa en ese estado.
        let mode = match cfg!(debug_assertions).then(|| std::env::var("HZ_NOTCH_DEMO").ok()).flatten().as_deref() {
            Some("open") => Mode::Open,
            Some("toast") => Mode::Toast,
            _ => Mode::Compact,
        };
        Self { notch: crate::notch::Notch::new(rt), mode }
    }
}
