//! The Markdown formatting toolbar: a row of buttons shown above the editor while a Markdown file is active.
//! Each button runs the command with its id.

use notepp_core::commands as c;
use notepp_core::{keymap::KeyMap, registry};
use wxdragon::prelude::*;

use crate::app::Shared;
use crate::widgets::controls::Button;
use crate::widgets::dock::Dock;

pub const HEIGHT: i32 = 38;

const EXPORT: &[usize] = &[c::ID_PREVIEW_PDF, c::ID_PREVIEW_DOCX, c::ID_PREVIEW_PNG];
const COPY: &[usize] = &[c::ID_PREVIEW_COPY, c::ID_PREVIEW_COPY_IMAGE];

#[derive(Clone, Copy, PartialEq)]
enum Style {
    Plain,
    Bold,
    Italic,
    Strike,
}

/// What the bar shows, left to right: command, label, tooltip, width, font style. `None` is a gap between groups.
type Slot = Option<(usize, &'static str, &'static str, i32, Style)>;

fn layout() -> Vec<Slot> {
    let b = |id, label, tip, width, style| Some((id, label, tip, width, style));
    vec![
        b(c::ID_MD_BOLD, "B", "Bold", 30, Style::Bold),
        b(c::ID_MD_ITALIC, "I", "Italic", 30, Style::Italic),
        b(c::ID_MD_STRIKE, "S", "Strikethrough", 30, Style::Strike),
        b(c::ID_MD_CODE, "</>", "Inline code", 38, Style::Plain),
        None,
        b(c::ID_MD_H1, "H1", "Heading 1", 34, Style::Plain),
        b(c::ID_MD_H2, "H2", "Heading 2", 34, Style::Plain),
        b(c::ID_MD_H3, "H3", "Heading 3", 34, Style::Plain),
        None,
        b(c::ID_MD_QUOTE, "\u{275D}", "Quote", 30, Style::Plain),
        b(c::ID_MD_BULLET, "\u{2022}\u{2261}", "Bulleted list", 40, Style::Plain),
        b(c::ID_MD_NUMBERED, "1.", "Numbered list", 32, Style::Plain),
        b(c::ID_MD_TASK, "[x]", "Task list", 32, Style::Plain),
        None,
        b(c::ID_MD_LINK, "Link", "Insert link", 46, Style::Plain),
        b(c::ID_MD_IMAGE, "Image", "Insert image", 54, Style::Plain),
        b(c::ID_MD_TABLE, "Table", "Insert table", 50, Style::Plain),
        b(c::ID_MD_CODEBLOCK, "{ }", "Code block", 38, Style::Plain),
        b(c::ID_MD_RULE, "\u{2015}", "Horizontal rule", 30, Style::Plain),
    ]
}

/// The (initially hidden) empty bar inside `frame`; its buttons are added by [`wire`].
pub fn create(frame: &Frame) -> Dock {
    Dock::new(frame)
}

pub fn wire(app: &Shared) {
    let bar = app.borrow().mdbar.panel();
    let t = crate::widgets::theme::current();
    let (mut x, y, gap) = (t.px(8), t.px(5), t.px(8));
    for slot in layout() {
        match slot {
            None => x += gap,
            Some((id, label, tip, w, style)) => {
                let b = Button::new(&bar, label);
                b.set_size_with_pos(x, y, t.px(w), t.px(28));
                let size = 9;
                let font = match style {
                    Style::Plain => None,
                    Style::Bold => Font::builder().with_point_size(size).with_weight(FontWeight::Bold).build(),
                    Style::Italic => Font::builder().with_point_size(size).with_style(FontStyle::Italic).build(),
                    Style::Strike => Font::builder().with_point_size(size).with_strikethrough(true).build(),
                };
                if let Some(f) = font {
                    b.set_font(&f);
                }
                b.set_tooltip(tip);
                let a = app.clone();
                b.on_click(move |_| crate::app::run_command(&a, id));
                x += t.px(w) + t.px(2);
            }
        }
    }
    sharing(app, bar, x + gap, y);
}

fn sharing(app: &Shared, bar: Panel, mut x: i32, y: i32) {
    let t = crate::widgets::theme::current();
    for (label, tip, width, ids) in [("Export \u{25BE}", "Export Markdown", 64, EXPORT), ("Copy \u{25BE}", "Copy Markdown preview", 58, COPY)] {
        let button = Button::new(&bar, label);
        button.set_tooltip(tip);
        button.set_size_with_pos(x, y, t.px(width), t.px(28));
        let app = app.clone();
        button.on_click(move |_| {
            let (frame, menu) = {
                let app = app.borrow();
                (app.frame, share_menu(ids, &app.keymap, registry::CommandState::of(&app.ws)))
            };
            let at = button.client_to_screen(Point::new(0, button.get_size().height));
            crate::popups::show(&app, &frame, menu, at);
        });
        x += t.px(width + 2);
    }
}

fn share_menu(ids: &[usize], keys: &KeyMap, state: registry::CommandState) -> crate::menu_spec::MenuSpec {
    ids.iter().filter_map(|&id| registry::spec(id)).fold(crate::menu_spec::MenuSpec::new(), |menu, spec| {
        let key = keys.shown(spec.id).unwrap_or_else(|| spec.hint());
        let label = if key.is_empty() { spec.menu.to_string() } else { format!("{}\t{key}", spec.menu) };
        menu.item_if(spec.id, &label, registry::is_enabled(spec.id, state))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu_spec::Entry;

    #[test]
    fn sharing_menus_follow_effective_shortcuts_and_markdown_availability() {
        let overrides = [(c::ID_PREVIEW_PDF.to_string(), "Ctrl+Alt+Shift+P".into())].into_iter().collect();
        let keys = KeyMap::build(&overrides);
        let markdown = registry::CommandState { markdown: true, ..registry::CommandState::default() };
        let export = share_menu(EXPORT, &keys, markdown);
        assert!(matches!(&export.entries()[0], Entry::Item { id, label, enabled: true, .. }
            if *id == c::ID_PREVIEW_PDF && label == "PDF...\tCtrl+Alt+Shift+P"));
        for ids in [EXPORT, COPY] {
            assert!(
                share_menu(ids, &keys, registry::CommandState::default()).entries().iter().all(|entry| matches!(entry, Entry::Item { enabled: false, .. }))
            );
        }
    }
}
