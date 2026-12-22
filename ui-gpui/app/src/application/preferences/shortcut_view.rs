//! The shortcut mapper page: filter the commands, pick one, press or type its shortcut. The effective `KeyMap` decides what is
//! in force; conflicts the core reports are listed inline.
use super::{
    intent::{self, Intent},
    shortcuts::{self, Capture, MapRow},
};
use gpui_kit::{
    AnyView, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, Subscription, UniformListScrollHandle, Window,
    component::{
        ActiveTheme as _, Icon, IconName, Sizable as _,
        button::Button,
        h_flex,
        input::{Input, InputEvent, InputState},
        list::ListItem,
        scroll::ScrollableElement as _,
    },
    div, uniform_list,
};
use notepp_core::keymap::{KeyMap, Problem};
use notepp_ui_gpui::settings::{Report, Value};
use std::collections::BTreeMap;

pub(super) struct ShortcutView {
    overrides: BTreeMap<String, String>,
    keys: KeyMap,
    problems: Vec<Problem>,
    rows: Vec<MapRow>,
    selected: Option<usize>,
    filter: Entity<InputState>,
    chord: Entity<InputState>,
    capture: FocusHandle,
    scroll: UniformListScrollHandle,
    report: Report,
    serial: u64,
    status: String,
    _subscriptions: Vec<Subscription>,
}

impl std::fmt::Debug for ShortcutView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShortcutView").field("selected", &self.selected).finish_non_exhaustive()
    }
}

pub(super) fn build(overrides: BTreeMap<String, String>, report: Report, window: &mut Window, cx: &mut gpui_kit::App) -> AnyView {
    cx.new(|cx| ShortcutView::new(overrides, report, window, cx)).into()
}

impl ShortcutView {
    fn new(overrides: BTreeMap<String, String>, report: Report, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter commands"));
        let chord = cx.new(|cx| InputState::new(window, cx).placeholder("Shortcut, for example Ctrl+Alt+K"));
        let on_filter = cx.subscribe(&filter, |_, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let on_chord = cx.subscribe(&chord, |view, _, event, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                view.apply(cx);
            }
        });
        let keys = KeyMap::build(&overrides);
        let problems = shortcuts::problems(&overrides);
        Self {
            overrides,
            keys,
            problems,
            rows: shortcuts::rows(),
            selected: None,
            filter,
            chord,
            capture: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            report,
            serial: 0,
            status: String::new(),
            _subscriptions: vec![on_filter, on_chord],
        }
    }

    fn select(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = Some(id);
        let text = self.rows.iter().find(|row| row.id == id).map(|row| shortcuts::effective(&self.keys, row)).unwrap_or_default();
        self.chord.update(cx, |input, cx| input.set_value(text, window, cx));
        self.status.clear();
        cx.notify();
    }

    fn send(&mut self, intent: Intent, cx: &mut Context<Self>) -> bool {
        self.serial = self.serial.wrapping_add(1);
        let sent = intent::encode(self.serial, intent)
            .map_err(|error| error.to_string())
            .and_then(|text| (self.report)(Value::Text(text), cx).map_err(|error| error.to_string()));
        if let Err(message) = &sent {
            self.status.clone_from(message);
        }
        sent.is_ok()
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.keys = KeyMap::build(&self.overrides);
        self.problems = shortcuts::problems(&self.overrides);
        self.status = self.problems.first().map(ToString::to_string).unwrap_or_default();
        cx.notify();
    }

    fn apply(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected else {
            self.status = "Select a command first.".into();
            return cx.notify();
        };
        let text = self.chord.read(cx).value().to_string();
        match shortcuts::assign(&mut self.overrides.clone(), id, &text) {
            Ok(()) if self.send(Intent::Shortcut { id, text: text.clone() }, cx) => {
                let _ = shortcuts::assign(&mut self.overrides, id, &text);
                self.refresh(cx);
            }
            Ok(()) => cx.notify(),
            Err(error) => {
                self.status = error.to_string();
                cx.notify();
            }
        }
    }

    fn clear(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        let intent = match (all, self.selected) {
            (true, _) => Intent::ShortcutsResetAll,
            (false, Some(id)) => Intent::ShortcutReset { id },
            (false, None) => {
                self.status = "Select a command first.".into();
                return cx.notify();
            }
        };
        if self.send(intent, cx) {
            match (all, self.selected) {
                (false, Some(id)) => shortcuts::reset(&mut self.overrides, id),
                _ => self.overrides.clear(),
            }
            self.refresh(cx);
            if let Some(id) = self.selected {
                self.select(id, window, cx);
            }
        } else {
            cx.notify();
        }
    }

    fn pressed(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        match shortcuts::capture(&event.keystroke.key, modifiers.control, modifiers.alt, modifiers.shift) {
            Capture::Chord(text) => {
                self.chord.update(cx, |input, cx| input.set_value(text, window, cx));
                self.status.clear();
            }
            Capture::Rejected(text) => self.status = format!("\"{text}\" is not usable; letters and digits need Ctrl or Alt."),
            Capture::Cancel | Capture::Waiting => {}
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn matching(&self, cx: &gpui_kit::App) -> Vec<MapRow> {
        let filter = self.filter.read(cx).value().to_lowercase();
        self.rows.iter().filter(|row| filter.is_empty() || row.name.to_lowercase().contains(&filter)).copied().collect()
    }

    fn command_row(&self, row: MapRow, conflicted: bool, cx: &Context<Self>) -> ListItem {
        let shown = shortcuts::effective(&self.keys, &row);
        ListItem::new(("shortcut-row", row.id))
            .selected(self.selected == Some(row.id))
            .accessibility_label(format!("{}: {shown}", row.name))
            .w_full()
            .h(gpui_kit::rems(2.))
            .text_sm()
            .text_color(if conflicted { cx.theme().danger } else { cx.theme().foreground })
            .on_click(cx.listener(move |view, _, window, cx| view.select(row.id, window, cx)))
            .child(
                h_flex()
                    .w_full()
                    .gap_4()
                    .child(div().flex_1().min_w_0().truncate().child(row.name))
                    .child(div().flex_shrink_0().text_color(cx.theme().muted_foreground).child(shown)),
            )
    }
}

impl Render for ShortcutView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let matching = self.matching(cx);
        let list = uniform_list(
            "shortcut-rows",
            matching.len(),
            cx.processor(move |view, range: std::ops::Range<usize>, _, cx| {
                let conflicted = shortcuts::conflicted(&view.problems);
                matching.get(range).unwrap_or_default().iter().map(|row| view.command_row(*row, conflicted.contains(&row.id), cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap_2()
            .child("Filter commands")
            .child(Input::new(&self.filter).prefix(Icon::new(IconName::Search).small()).cleanable(true).id("shortcut-filter").aria_label("Filter commands"))
            .child(
                div()
                    .id("shortcut-list")
                    .h(gpui_kit::rems(20.))
                    .border_1()
                    .border_color(cx.theme().border)
                    .relative()
                    .child(list)
                    .vertical_scrollbar(&self.scroll),
            )
            .child(
                div()
                    .id("shortcut-capture")
                    .track_focus(&self.capture)
                    .tab_index(0)
                    .p_2()
                    .border_1()
                    .border_color(cx.theme().border)
                    .focus(|style| style.border_color(cx.theme().ring))
                    .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| view.pressed(event, window, cx)))
                    .child("Focus here and press the new shortcut"),
            )
            .child("Shortcut")
            .child(Input::new(&self.chord).id("shortcut-chord").aria_label("Shortcut"))
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .child(Button::new("shortcut-apply").label("Assign").on_click(cx.listener(|view, _, _, cx| view.apply(cx))))
                    .child(Button::new("shortcut-reset").label("Reset").on_click(cx.listener(|view, _, window, cx| view.clear(false, window, cx))))
                    .child(Button::new("shortcut-reset-all").label("Reset all").on_click(cx.listener(|view, _, window, cx| view.clear(true, window, cx)))),
            )
            .children(self.problems.iter().enumerate().map(|(index, problem)| {
                div().id(("shortcut-problem", index)).role(gpui_kit::Role::Alert).text_color(cx.theme().danger).child(problem.to_string())
            }))
            .children((!self.status.is_empty()).then(|| div().text_color(cx.theme().muted_foreground).child(self.status.clone())))
    }
}
