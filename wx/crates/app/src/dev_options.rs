//! Developer mode: double-clicking the About box 20 times shows Help > Developer Options, where preview builds (the
//! next Note++, built with GPUI) can be chosen as the update source.

use notepp_core::settings::Settings;

use crate::app::App;
use crate::widgets::form::{self, Kind, Spec, ctl};

/// Double-clicks on the About box that turn developer mode on.
const UNLOCK_CLICKS: u32 = 20;

const PREVIEW: usize = 101;
const HIDE: usize = 102;

/// After the About box closed: enough double-clicks turn developer mode on (once; the setting is kept).
pub fn unlock(app: &mut App, clicks: u32) {
    if clicks < UNLOCK_CLICKS || app.ws.settings.developer {
        return;
    }
    apply(app, Settings { developer: true, ..app.ws.settings.clone() });
    app.flash = Some("Developer options are on: Help > Developer Options".into());
}

/// Help > Developer Options.
pub fn show(app: &mut App) {
    let s = &app.ws.settings;
    let spec = Spec {
        title: "Developer Options",
        size: (520, 250),
        ctls: vec![
            ctl(110, Kind::Label, "These options are for trying out unreleased versions of Note++.", 16, 14, 488, 20),
            ctl(PREVIEW, Kind::Check, "Get preview builds (the next Note++, built with GPUI)", 16, 44, 488, 20),
            ctl(
                111,
                Kind::Label,
                "Preview builds come from a private repository and need a GitHub sign-in that can read it (gh auth login). \
                 Installing one replaces this Note++: your tabs and settings are copied across, and this app's data folder \
                 is kept. To go back, reinstall Note++ 2.4.5.",
                36,
                68,
                468,
                72,
            ),
            ctl(HIDE, Kind::Check, "Hide Developer Options again", 16, 150, 488, 20),
        ],
        ok: "Apply",
        buttons: None,
        on_change: None,
        on_apply: None,
    };
    let preview = s.preview_updates;
    let Some(v) = form::run(&app.frame, spec, |f| f.set_checked(PREVIEW, preview)) else { return };
    let (preview, developer) = (v.checked(PREVIEW), !v.checked(HIDE));
    let changed = preview != app.ws.settings.preview_updates;
    apply(app, Settings { developer, preview_updates: preview && developer, ..app.ws.settings.clone() });
    if changed || !developer {
        app.update_channel_changed();
    }
}

fn apply(app: &mut App, s: Settings) {
    let menus = s.developer != app.ws.settings.developer;
    crate::settings_ui::apply_settings(app, s);
    if menus {
        app.reinstall_menus();
    }
}
