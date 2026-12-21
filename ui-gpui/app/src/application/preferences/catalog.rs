//! The preferences pages: the core's page model (labels, ranges, descriptions) narrowed to rows that have an effect here,
//! with the three big editors embedded. Rows another owner has not implemented are listed, never shown as dead controls.
use super::{
    apply::UI_SIZE_KEY,
    colour_view, context, context_view, intent, shortcut_view,
    state::{self, State},
};
use notepp_core::{
    settings::{Settings, UI_FONT_SIZE},
    settings_pages::{self, Control as Core, Editor, Facts, Row as CoreRow},
};
use notepp_ui_gpui::settings::{Control, Custom, Page, Row};
use std::rc::Rc;

const EDITOR_WIDTH: i32 = 760;
const FONT_KEY: &str = "font_family";

pub(super) fn facts(settings: &Settings, dark: bool, state: &State) -> Facts {
    let services = &state.services;
    Facts {
        settings: settings.clone(),
        dark,
        encryption: services.encryption.clone(),
        unlocked: services.unlocked,
        agents_status: services.agents_status.clone(),
        agents_allowed: services.agents_allowed.clone(),
    }
}

pub(super) fn build(settings: &Settings, dark: bool, state: &State) -> Vec<Page> {
    let mut missing = Vec::new();
    let mut pages = Vec::new();
    for page in settings_pages::pages(&facts(settings, dark, state)) {
        let mut rows = rows(&page.rows, settings, dark, state, &mut missing);
        if page.id == "appearance" {
            rows.splice(0..0, interface_rows(settings));
        }
        if !rows.is_empty() {
            pages.push(Page::new(page.id, &page.title, page.level, rows));
        }
    }
    nest(&mut pages);
    if !missing.is_empty() {
        pages.push(Page::new("unavailable", "Not available yet", 0, vec![unavailable_row(&missing)]));
    }
    pages
}

fn unavailable_row(missing: &[String]) -> Row {
    Row::new(
        "",
        "Original settings not yet available in this build",
        &format!("These have no effect in the GPUI application yet, so they are not offered: {}.", missing.join(", ")),
        Control::Heading,
    )
}

fn nest(pages: &mut [Page]) {
    let mut previous: Option<u8> = None;
    for page in pages {
        page.level = previous.map_or(0, |level| page.level.min(level.saturating_add(1)));
        previous = Some(page.level);
    }
}

fn rows(source: &[CoreRow], settings: &Settings, dark: bool, state: &State, missing: &mut Vec<String>) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut heading: Option<Row> = None;
    for row in source {
        let converted = match &row.control {
            Core::Heading => {
                heading = Some(Row::new("", &row.title, &row.desc, Control::Heading));
                continue;
            }
            Core::Editor(editor) => editor_row(*editor, row, settings, dark, state),
            Core::Button(label) if row.key == "font" => {
                rows.extend(heading.take());
                rows.extend(font_row(settings));
                Some(Row::new(row.key, &row.title, &row.desc, Control::Button(label.clone())))
            }
            other => state::offered(row.key).then(|| Row::new(row.key, &row.title, &row.desc, simple(other))),
        };
        match converted {
            Some(row) => {
                rows.extend(heading.take());
                rows.push(row);
            }
            None => missing.push(row.title.clone()),
        }
    }
    rows
}

fn simple(control: &Core) -> Control {
    match control {
        Core::Toggle(on) => Control::Toggle(*on),
        Core::Number { value, min, max } => Control::Number { value: *value, min: *min, max: *max },
        Core::Choice { options, selected } => Control::Choice { options: options.clone(), selected: *selected },
        Core::Dropdown { options, selected } => Control::Dropdown { options: options.clone(), selected: *selected },
        Core::Button(label) => Control::Button(label.clone()),
        Core::Heading | Core::Editor(_) => Control::Heading,
    }
}

fn font_row(settings: &Settings) -> Option<Row> {
    state::offered(FONT_KEY)
        .then(|| Row::new(FONT_KEY, "Font family", "Installed font family name, for example Cascadia Code.", Control::Text(settings.font.clone())))
}

/// The interface text size is this application's own: the wx one follows the system.
fn interface_rows(settings: &Settings) -> [Row; 2] {
    let (min, max) = UI_FONT_SIZE;
    let control = Control::Number { value: settings.ui_font_size.into(), min: min.into(), max: max.into() };
    let desc = format!("Menus, tabs, toolbar, status bar and these pages, in points ({min} to {max}). The editor's text has its own size.");
    [Row::new("", "Interface", "", Control::Heading), Row::new(UI_SIZE_KEY, "Interface text size", &desc, control)]
}

fn editor_row(editor: Editor, row: &CoreRow, settings: &Settings, dark: bool, state: &State) -> Option<Row> {
    let (key, height) = match editor {
        Editor::Shortcuts => (intent::KEY_SHORTCUTS, 520),
        Editor::Colours => (intent::KEY_COLOURS, 520),
        Editor::ContextMenu => (intent::KEY_CONTEXT, 520),
    };
    if !state::offered(key) {
        return None;
    }
    let build = match editor {
        Editor::Shortcuts => {
            let overrides = settings.shortcuts.clone();
            Rc::new(move |report, window: &mut _, cx: &mut _| shortcut_view::build(overrides.clone(), report, window, cx)) as notepp_ui_gpui::settings::Builder
        }
        Editor::Colours => {
            let snapshot = settings.clone();
            Rc::new(move |report, window: &mut _, cx: &mut _| colour_view::build(&snapshot, dark, report, window, cx))
        }
        Editor::ContextMenu => {
            let raw = context::base(&state.context_menu);
            Rc::new(move |report, window: &mut _, cx: &mut _| context_view::build(raw.clone(), report, window, cx))
        }
    };
    Some(Row::new(key, &row.title, &row.desc, Control::Custom(Custom { size: (EDITOR_WIDTH, height), build })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(pages: &[Page]) -> Vec<&'static str> {
        pages.iter().map(|page| page.id).collect()
    }

    #[test]
    fn offered_rows_are_shown_and_the_rest_are_listed() {
        let settings = Settings::default();
        let pages = build(&settings, false, &State::default());
        let ids = titles(&pages);
        assert!(ids.contains(&"editor") && ids.contains(&"shortcuts") && ids.contains(&"agents") && ids.contains(&"brain"));
        let keys: Vec<_> = pages.iter().flat_map(|p| &p.rows).map(|row| row.key).collect();
        assert!(keys.contains(&"tab") && keys.contains(&FONT_KEY) && keys.contains(&"enc_setup") && keys.contains(&"enc_lock"));
        assert_eq!(keys.contains(&"lock"), cfg!(windows), "the idle lock exists only where its consumer does");
        let unoffered = settings_pages::pages(&facts(&settings, false, &State::default()))
            .iter()
            .flat_map(|page| &page.rows)
            .any(|row| !matches!(row.control, Core::Heading | Core::Editor(_)) && row.key != "font" && !state::offered(row.key));
        assert_eq!(ids.contains(&"unavailable"), unoffered, "hidden rows are listed exactly when there are any");
    }
    #[test]
    fn implemented_service_rows_show_and_pages_validate() {
        let pages = build(&Settings::default(), true, &State::default());
        let keys: Vec<_> = pages.iter().flat_map(|p| &p.rows).map(|row| row.key).collect();
        assert!(keys.contains(&UI_SIZE_KEY));
        assert!(keys.contains(&"mcp_on") && keys.contains(&"start_with_os"));
        assert!(pages.iter().all(|p| p.rows.iter().all(|r| !matches!(r.control, Control::Heading) || r.key.is_empty())));
        assert_eq!(pages[0].level, 0);
    }
}
