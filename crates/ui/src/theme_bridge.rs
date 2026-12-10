//! Qt-facing theme tokens.
//!
//! QML only reads flat, presentation-ready properties. The TOML parsing,
//! validation, and alpha conversion stay in `aperture-core`.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name = Camel]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(i32, mode)]
        #[qproperty(bool, dark)]
        #[qproperty(QString, theme_name)]
        #[qproperty(QString, background)]
        #[qproperty(QString, surface)]
        #[qproperty(QString, surface_raised)]
        #[qproperty(QString, border)]
        #[qproperty(QString, text)]
        #[qproperty(QString, text_muted)]
        #[qproperty(QString, accent)]
        #[qproperty(QString, accent_text)]
        #[qproperty(QString, danger)]
        #[qproperty(QString, selection)]
        #[qproperty(QString, focus)]
        #[qproperty(i32, radius_small)]
        #[qproperty(i32, radius_medium)]
        #[qproperty(i32, radius_large)]
        #[qproperty(i32, row_height)]
        #[qproperty(i32, sidebar_width)]
        #[qproperty(i32, fast_ms)]
        #[qproperty(i32, slow_ms)]
        #[qproperty(bool, animations)]
        #[qproperty(QString, font_family)]
        type ThemeBridge = super::ThemeBridgeRust;

        /// Re-read `theme.toml` on a worker thread.
        #[qinvokable]
        fn reload(self: Pin<&mut Self>);

        /// Select the system, dark, or light palette (0, 1, 2).
        #[qinvokable]
        fn select_mode(self: Pin<&mut Self>, mode: i32);
    }

    impl cxx_qt::Threading for ThemeBridge {}
}

use core::pin::Pin;

use aperture_core::{PaletteMode, Theme, ThemeMode};
use cxx_qt::Threading;
use cxx_qt_lib::QString;

use crate::runtime;

pub struct ThemeBridgeRust {
    mode: i32,
    dark: bool,
    theme_name: QString,
    background: QString,
    surface: QString,
    surface_raised: QString,
    border: QString,
    text: QString,
    text_muted: QString,
    accent: QString,
    accent_text: QString,
    danger: QString,
    selection: QString,
    focus: QString,
    radius_small: i32,
    radius_medium: i32,
    radius_large: i32,
    row_height: i32,
    sidebar_width: i32,
    fast_ms: i32,
    slow_ms: i32,
    animations: bool,
    font_family: QString,
}

struct Snapshot {
    mode: i32,
    dark: bool,
    theme_name: QString,
    background: QString,
    surface: QString,
    surface_raised: QString,
    border: QString,
    text: QString,
    text_muted: QString,
    accent: QString,
    accent_text: QString,
    danger: QString,
    selection: QString,
    focus: QString,
    radius_small: i32,
    radius_medium: i32,
    radius_large: i32,
    row_height: i32,
    sidebar_width: i32,
    fast_ms: i32,
    slow_ms: i32,
    animations: bool,
    font_family: QString,
}

fn snapshot() -> Snapshot {
    let theme: Theme = runtime::theme()
        .lock()
        .map(|theme| theme.clone())
        .unwrap_or_else(|poisoned| poisoned.into_inner().clone());
    let mode = runtime::settings()
        .lock()
        .map(|settings| settings.theme)
        .unwrap_or(ThemeMode::System);
    let dark = match mode {
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
        ThemeMode::System => theme.default == PaletteMode::Dark,
    };
    let colors = if dark {
        &theme.dark.colors
    } else {
        &theme.light.colors
    };

    Snapshot {
        mode: match mode {
            ThemeMode::System => 0,
            ThemeMode::Dark => 1,
            ThemeMode::Light => 2,
        },
        dark,
        theme_name: QString::from(&theme.name),
        background: QString::from(colors.background.qml()),
        surface: QString::from(colors.surface.qml()),
        surface_raised: QString::from(colors.surface_raised.qml()),
        border: QString::from(colors.border.qml()),
        text: QString::from(colors.text.qml()),
        text_muted: QString::from(colors.text_muted.qml()),
        accent: QString::from(colors.accent.qml()),
        accent_text: QString::from(colors.accent_text.qml()),
        danger: QString::from(colors.danger.qml()),
        selection: QString::from(colors.selection.qml()),
        focus: QString::from(colors.focus.qml()),
        // Aperture is square-edged everywhere; ignore configured radii.
        radius_small: 0,
        radius_medium: 0,
        radius_large: 0,
        row_height: theme.metrics.row_height as i32,
        sidebar_width: theme.metrics.sidebar_width as i32,
        fast_ms: theme.motion.fast_ms as i32,
        slow_ms: theme.motion.slow_ms as i32,
        animations: true,
        font_family: QString::from(&theme.typography.family),
    }
}

impl Default for ThemeBridgeRust {
    fn default() -> Self {
        let snapshot = snapshot();
        Self {
            mode: snapshot.mode,
            dark: snapshot.dark,
            theme_name: snapshot.theme_name,
            background: snapshot.background,
            surface: snapshot.surface,
            surface_raised: snapshot.surface_raised,
            border: snapshot.border,
            text: snapshot.text,
            text_muted: snapshot.text_muted,
            accent: snapshot.accent,
            accent_text: snapshot.accent_text,
            danger: snapshot.danger,
            selection: snapshot.selection,
            focus: snapshot.focus,
            radius_small: snapshot.radius_small,
            radius_medium: snapshot.radius_medium,
            radius_large: snapshot.radius_large,
            row_height: snapshot.row_height,
            sidebar_width: snapshot.sidebar_width,
            fast_ms: snapshot.fast_ms,
            slow_ms: snapshot.slow_ms,
            animations: snapshot.animations,
            font_family: snapshot.font_family,
        }
    }
}

impl qobject::ThemeBridge {
    fn apply_snapshot(mut self: Pin<&mut Self>) {
        let snapshot = snapshot();
        self.as_mut().set_mode(snapshot.mode);
        self.as_mut().set_dark(snapshot.dark);
        self.as_mut().set_theme_name(snapshot.theme_name);
        self.as_mut().set_background(snapshot.background);
        self.as_mut().set_surface(snapshot.surface);
        self.as_mut().set_surface_raised(snapshot.surface_raised);
        self.as_mut().set_border(snapshot.border);
        self.as_mut().set_text(snapshot.text);
        self.as_mut().set_text_muted(snapshot.text_muted);
        self.as_mut().set_accent(snapshot.accent);
        self.as_mut().set_accent_text(snapshot.accent_text);
        self.as_mut().set_danger(snapshot.danger);
        self.as_mut().set_selection(snapshot.selection);
        self.as_mut().set_focus(snapshot.focus);
        self.as_mut().set_radius_small(snapshot.radius_small);
        self.as_mut().set_radius_medium(snapshot.radius_medium);
        self.as_mut().set_radius_large(snapshot.radius_large);
        self.as_mut().set_row_height(snapshot.row_height);
        self.as_mut().set_sidebar_width(snapshot.sidebar_width);
        self.as_mut().set_fast_ms(snapshot.fast_ms);
        self.as_mut().set_slow_ms(snapshot.slow_ms);
        self.as_mut().set_animations(snapshot.animations);
        self.as_mut().set_font_family(snapshot.font_family);
    }

    /// Re-read the theme file on a worker, then update every token on the Qt
    /// thread.
    pub fn reload(self: Pin<&mut Self>) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static RELOAD_SEQ: AtomicU64 = AtomicU64::new(0);
        let seq = RELOAD_SEQ.fetch_add(1, Ordering::SeqCst) + 1;
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            match Theme::load() {
                Ok(Some(theme)) => {
                    // Only the latest reload may replace the live theme;
                    // an older slow load must not overwrite a newer one.
                    if seq == RELOAD_SEQ.load(Ordering::SeqCst)
                        && let Ok(mut guard) = runtime::theme().lock()
                    {
                        *guard = theme;
                    }
                }
                Ok(None) => {}
                Err(error) => {
                    eprintln!("Aperture: {error}; keeping the current theme");
                }
            }
            if seq == RELOAD_SEQ.load(Ordering::SeqCst) {
                let _ = thread.queue(|mut object| object.as_mut().apply_snapshot());
            }
        });
    }

    /// Change the persisted palette preference and apply it immediately.
    pub fn select_mode(mut self: Pin<&mut Self>, mode: i32) {
        let theme_mode = match mode {
            1 => ThemeMode::Dark,
            2 => ThemeMode::Light,
            _ => ThemeMode::System,
        };
        let snapshot = {
            let mut settings = runtime::settings()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            settings.theme = theme_mode;
            runtime::bump_settings_version();
            settings.clone()
        };
        runtime::save_settings(snapshot);
        self.as_mut().apply_snapshot();
    }
}
