//! Style configurator rules: role colours of the theme in use, presets, and theme file import/export through core helpers.
use notepp_core::{
    sci::Theme,
    settings::{self, ROLES, Settings},
    tables,
};
use std::{
    fmt,
    io::{self, Read as _},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

/// Theme files are small JSON documents; anything larger is not one.
const FILE_LIMIT: u64 = 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub label: &'static str,
    pub key: &'static str,
    pub hex: String,
}

#[derive(Debug)]
pub(super) enum ColourError {
    Invalid(String),
    Unknown(String),
    File { action: &'static str, detail: String },
    Theme(String),
}

impl fmt::Display for ColourError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(text) => write!(f, "\"{text}\" is not a colour; use #RRGGBB"),
            Self::Unknown(key) => write!(f, "\"{key}\" is not a colour role"),
            Self::File { action, detail } => write!(f, "Cannot {action} the theme file: {detail}"),
            Self::Theme(detail) => write!(f, "Not a theme file: {detail}"),
        }
    }
}

impl std::error::Error for ColourError {}

pub(super) fn base(dark: bool) -> Theme {
    if dark { Theme::dark() } else { Theme::light() }
}

/// The colour of every role in the theme in use, overrides applied.
pub(super) fn entries(settings: &Settings, dark: bool) -> Vec<Entry> {
    let theme = settings::themed(base(dark), settings.colors(dark));
    ROLES.iter().map(|&(label, key)| Entry { label, key, hex: settings::color_of(&theme, key).map(settings::to_hex).unwrap_or_default() }).collect()
}

/// Apply the shared theme at the user's interface size, then the style colours of the theme in use to the editor: its page,
/// margin, current line, selection and syntax.
///
/// # Errors
/// The shared theme could not be applied.
pub(super) fn apply_look(settings: &Settings, dark: bool, cx: &mut gpui_kit::App) -> notepp_ui_gpui::contract::error::Result<()> {
    use notepp_ui_gpui::contract::{error::UiError, theme::Theme as Shared};
    let roles = settings::themed(base(dark), settings.colors(dark));
    let role = |key: &str| settings::color_of(&roles, key);
    let colour = |key: &str| role(key).map(notepp_ui_gpui::theme::color);
    let mut shared = if dark { Shared::dark() } else { Shared::light() };
    shared.font.ui_size = settings.ui_font_size;
    if let (Some(bg), Some(fg)) = (role("bg"), role("fg")) {
        shared = shared.with_editor(bg, fg);
    }
    notepp_ui_gpui::theme::apply(&shared, cx)?;
    let style = |key: &str| serde_json::json!({ "color": role(key).map(settings::to_hex) });
    let syntax = serde_json::from_value(serde_json::json!({
        "keyword": style("keyword"), "type": style("ty"), "string": style("string"), "comment": style("comment"),
        "number": style("number"), "tag": style("mac"), "function": style("func"), "property": style("prop"),
    }))
    .map_err(|error| UiError::Backend { operation: "Colouring the editor", detail: error.to_string() })?;
    gpui_kit::component::Theme::update(cx, |theme| {
        let mut look = (*theme.highlight_theme).clone();
        look.style.syntax = syntax;
        look.style.editor_background = colour("bg");
        look.style.editor_foreground = colour("fg");
        look.style.editor_gutter_background = colour("line_no_bg");
        look.style.editor_line_number = colour("line_no_fg");
        look.style.editor_active_line_number = colour("fg");
        look.style.editor_active_line = colour("caret_line").filter(|_| settings.caret_line);
        theme.highlight_theme = std::sync::Arc::new(look);
        if let Some(selection) = colour("sel_bg") {
            theme.colors.selection = selection;
        }
    });
    Ok(())
}

/// Set one role. Only colours that differ from the built-in theme stay stored.
///
/// # Errors
/// Rejects roles the style configurator does not have and text that is not `#RRGGBB`.
pub(super) fn set(settings: &mut Settings, dark: bool, key: &str, text: &str) -> Result<(), ColourError> {
    if !ROLES.iter().any(|(_, role)| *role == key) {
        return Err(ColourError::Unknown(key.to_string()));
    }
    if settings::parse_hex(text).is_none() {
        return Err(ColourError::Invalid(text.trim().to_string()));
    }
    let entered: Vec<(&str, String)> = entries(settings, dark).into_iter().map(|e| (e.key, if e.key == key { text.to_string() } else { e.hex })).collect();
    let diff = settings::diff_from(&base(dark), &entered);
    if dark {
        settings.dark_colors = diff;
    } else {
        settings.light_colors = diff;
    }
    Ok(())
}

/// Back to the built-in colours of this mode.
pub(super) fn reset(settings: &mut Settings, dark: bool) {
    settings.apply_preset(dark, None);
}

/// Drop unparsable or unknown overrides, as when a profile was edited by hand.
pub(super) fn sanitize(settings: &mut Settings) {
    for dark in [false, true] {
        let entered: Vec<(&str, String)> =
            settings.colors(dark).iter().filter_map(|(k, v)| ROLES.iter().find(|(_, r)| *r == k.as_str()).map(|(_, r)| (*r, v.clone()))).collect();
        let diff = settings::diff_from(&base(dark), &entered);
        if dark {
            settings.dark_colors = diff;
        } else {
            settings.light_colors = diff;
        }
    }
}

/// `#RRGGBB` as a 24-bit value for drawing a swatch.
pub(super) fn swatch(hex: &str) -> Option<u32> {
    settings::parse_hex(hex).map(|(r, g, b)| (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b))
}

/// A parsed theme file, ready to adopt when the colours it was based on are still the current ones.
#[derive(Debug)]
pub(super) struct Imported {
    base: (std::collections::BTreeMap<String, String>, std::collections::BTreeMap<String, String>),
    next: (std::collections::BTreeMap<String, String>, std::collections::BTreeMap<String, String>),
    pub count: usize,
}

impl Imported {
    /// Adopt the colours unless they changed while the file was read; true when adopted.
    pub(super) fn adopt(self, settings: &mut Settings) -> bool {
        if (&settings.light_colors, &settings.dark_colors) != (&self.base.0, &self.base.1) {
            return false;
        }
        settings.light_colors = self.next.0;
        settings.dark_colors = self.next.1;
        true
    }
}

/// Read and parse a theme file (meant for a worker) against the colours of `settings`.
///
/// # Errors
/// Fails when the file cannot be read, is too large, holds no theme colours or `cancel` is raised.
pub(super) fn import(settings: &Settings, path: &Path, cancel: &AtomicBool) -> Result<Imported, ColourError> {
    let file_error = |error: io::Error| ColourError::File { action: "read", detail: error.to_string() };
    let mut bytes = Vec::new();
    std::fs::File::open(path).map_err(file_error)?.take(FILE_LIMIT + 1).read_to_end(&mut bytes).map_err(file_error)?;
    if !u64::try_from(bytes.len()).is_ok_and(|length| length <= FILE_LIMIT) {
        return Err(ColourError::Theme("larger than 1 MiB".into()));
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(ColourError::Theme("cancelled".into()));
    }
    let text = String::from_utf8(bytes).map_err(|_| ColourError::Theme("not UTF-8 text".into()))?;
    let mut updated = settings.clone();
    let count = tables::import_theme(&mut updated, &text).map_err(|error| ColourError::Theme(error.to_string()))?;
    Ok(Imported { base: (settings.light_colors.clone(), settings.dark_colors.clone()), next: (updated.light_colors, updated.dark_colors), count })
}
/// # Errors
/// Fails when `cancel` was raised before the commit or the file cannot be written; the existing destination is then left as it was.
pub(super) fn export(settings: &Settings, path: &Path, cancel: &AtomicBool) -> Result<(), ColourError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(ColourError::Theme("cancelled".into()));
    }
    notepp_core::files::atomic_write(path, tables::theme_json(settings).as_bytes())
        .map_err(|error| ColourError::File { action: "write", detail: error.to_string() })
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setting_a_role_validates_and_keeps_only_differences() {
        let mut s = Settings::default();
        assert!(matches!(set(&mut s, false, "fg", "red"), Err(ColourError::Invalid(_))));
        assert!(matches!(set(&mut s, false, "nope", "#112233"), Err(ColourError::Unknown(_))));
        set(&mut s, false, "fg", "#123456").unwrap();
        assert_eq!(s.light_colors.get("fg").map(String::as_str), Some("#123456"));
        assert!(s.dark_colors.is_empty());
        let built_in = entries(&Settings::default(), false).into_iter().find(|e| e.key == "fg").unwrap().hex;
        set(&mut s, false, "fg", &built_in).unwrap();
        assert!(s.light_colors.is_empty(), "the built-in colour is not an override");
    }

    #[test]
    fn reset_and_sanitize() {
        let mut s = Settings::default();
        set(&mut s, true, "bg", "#000001").unwrap();
        s.dark_colors.insert("bogus".into(), "#ffffff".into());
        s.dark_colors.insert("fg".into(), "zz".into());
        sanitize(&mut s);
        assert_eq!(s.dark_colors.keys().collect::<Vec<_>>(), ["bg"]);
        reset(&mut s, true);
        assert!(s.dark_colors.is_empty());
    }

    #[test]
    fn theme_files_round_trip_through_core_helpers() {
        let dir = std::env::temp_dir().join(format!("notepp-colours-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("theme.json");
        let mut s = Settings::default();
        set(&mut s, true, "keyword", "#ABCDEF").unwrap();
        let stop = AtomicBool::new(true);
        assert!(export(&s, &path, &stop).is_err() && !path.exists(), "cancelled before the commit writes nothing");
        export(&s, &path, &AtomicBool::new(false)).unwrap();
        let mut other = Settings::default();
        let cancel = AtomicBool::new(false);
        let imported = import(&other, &path, &cancel).unwrap();
        assert!(imported.count > 0);
        let mut changed = Settings::default();
        changed.dark_colors.insert("bg".into(), "#000001".into());
        assert!(!import(&other, &path, &cancel).unwrap().adopt(&mut changed), "colours changed meanwhile: not adopted");
        assert!(imported.adopt(&mut other));
        assert_eq!(other.dark_colors, s.dark_colors);
        std::fs::write(&path, "{\"light\":{}}").unwrap();
        assert!(matches!(import(&other, &path, &cancel), Err(ColourError::Theme(_))));
        assert!(import(&other, &dir.join("missing.json"), &cancel).is_err());
        cancel.store(true, Ordering::Relaxed);
        assert!(import(&other, &path, &cancel).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[gpui_kit::test]
    fn the_editor_and_buttons_take_the_theme_in_use(cx: &mut gpui_kit::TestAppContext) {
        use notepp_ui_gpui::theme::color;
        cx.update(gpui_kit::init);
        cx.update(|cx| {
            let mut s = Settings { ui_font_size: 12, ..Settings::default() };
            set(&mut s, false, "comment", "#112233").unwrap();
            apply_look(&s, false, cx).unwrap();
            let theme = gpui_kit::component::Theme::global(cx);
            let style = &theme.highlight_theme.style;
            assert_eq!(style.editor_background, Some(color((0xFF, 0xFF, 0xFF))));
            assert!(style.editor_active_line.is_some());
            assert_eq!(style.syntax.style("comment").and_then(|s| s.color), Some(color((0x11, 0x22, 0x33))));
            assert_ne!(theme.colors.muted_foreground, color((0x11, 0x22, 0x33)), "the comment colour is the editor's alone");
            assert_eq!(theme.colors.button_primary, color((0x00, 0x7A, 0xCC)));
            assert_eq!(theme.tokens.primary, theme.colors.primary.into(), "both copies of the accent agree");
            assert!((theme.font_size * 0.875).as_f32() - 16.0 < 0.01, "12 pt is 16 px");
            s.caret_line = false;
            apply_look(&s, false, cx).unwrap();
            assert_eq!(gpui_kit::component::Theme::global(cx).highlight_theme.style.editor_active_line, None);
        });
    }

    #[test]
    fn swatches_parse_hex() {
        assert_eq!(swatch("#102030"), Some(0x10_2030));
        assert_eq!(swatch("nope"), None);
    }
}
