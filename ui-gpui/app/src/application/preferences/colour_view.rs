//! The style configurator page: one editable colour per role of the theme in use, plus theme file import and export.
use super::{
    colours::{self, Entry},
    intent::{self, Intent},
};
use gpui_kit::StatefulInteractiveElement as _;
use gpui_kit::{
    AnyView, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _, Subscription, Window,
    component::{
        ActiveTheme as _,
        button::Button,
        h_flex,
        input::{Input, InputEvent, InputState},
    },
    div, px, rems, rgb,
};
use notepp_core::settings::Settings;
use notepp_ui_gpui::settings::{Report, Value};

pub(super) struct ColourView {
    dark: bool,
    entries: Vec<(Entry, Entity<InputState>)>,
    report: Report,
    serial: u64,
    status: String,
    _subscriptions: Vec<Subscription>,
}

impl std::fmt::Debug for ColourView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ColourView").field("dark", &self.dark).finish_non_exhaustive()
    }
}

pub(super) fn build(settings: &Settings, dark: bool, report: Report, window: &mut Window, cx: &mut gpui_kit::App) -> AnyView {
    cx.new(|cx| ColourView::new(settings, dark, report, window, cx)).into()
}

impl ColourView {
    fn new(settings: &Settings, dark: bool, report: Report, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut subscriptions = Vec::new();
        let mut entries = Vec::new();
        for entry in colours::entries(settings, dark) {
            let hex = entry.hex.clone();
            let input = cx.new(|cx| InputState::new(window, cx).default_value(hex));
            let (key, role) = (entry.key, input.clone());
            subscriptions.push(cx.subscribe(&input, move |view, _, event, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    view.set(key, &role, cx);
                }
            }));
            entries.push((entry, input));
        }
        Self { dark, entries, report, serial: 0, status: String::new(), _subscriptions: subscriptions }
    }

    fn send(&mut self, intent: Intent, cx: &mut Context<Self>) -> bool {
        self.serial = self.serial.wrapping_add(1);
        let sent = intent::encode(self.serial, intent)
            .map_err(|error| error.to_string())
            .and_then(|text| (self.report)(Value::Text(text), cx).map_err(|error| error.to_string()));
        match &sent {
            Ok(()) => self.status.clear(),
            Err(message) => self.status.clone_from(message),
        }
        cx.notify();
        sent.is_ok()
    }

    fn set(&mut self, key: &'static str, input: &Entity<InputState>, cx: &mut Context<Self>) {
        let hex = input.read(cx).value().to_string();
        self.send(Intent::Colour { dark: self.dark, key: key.to_string(), hex }, cx);
    }

    fn file(&mut self, import: bool, cx: &mut Context<Self>) {
        let path = String::new();
        self.send(if import { Intent::ThemeImport { path } } else { Intent::ThemeExport { path } }, cx);
    }
}

impl Render for ColourView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.entries.iter().enumerate().map(|(index, (entry, input))| {
            let key = entry.key;
            let swatch = colours::swatch(&input.read(cx).value()).unwrap_or(0x0080_8080);
            h_flex()
                .gap_2()
                .items_center()
                .child(
                    Button::new(("colour-pick", index))
                        .w(rems(2.25))
                        .p_1()
                        .accessibility_label(format!("Choose the colour of {}", entry.label))
                        .tooltip("Choose a colour")
                        .child(div().w(rems(1.5)).h(rems(1.125)).rounded_sm().border_1().border_color(cx.theme().border).bg(rgb(swatch)))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.send(Intent::ColourPick { dark: view.dark, key: key.to_string() }, cx);
                        })),
                )
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .flex_wrap()
                        .gap_2()
                        .child(div().flex_basis(px(160.0)).flex_grow_1().min_w_0().child(entry.label))
                        .child(div().w(px(140.0)).max_w_full().child(Input::new(input).id(entry.key).aria_label(entry.label))),
                )
        });
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap_2()
            .children(rows)
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .child(Button::new("colours-reset").label("Reset colours").on_click(cx.listener(|view, _, _, cx| {
                        view.send(Intent::ColoursReset { dark: view.dark }, cx);
                    })))
                    .child(Button::new("theme-import").label("Import theme...").on_click(cx.listener(|view, _, _, cx| view.file(true, cx))))
                    .child(Button::new("theme-export").label("Export theme...").on_click(cx.listener(|view, _, _, cx| view.file(false, cx)))),
            )
            .children(
                (!self.status.is_empty())
                    .then(|| div().id("colours-error").role(gpui_kit::Role::Alert).text_color(cx.theme().danger).child(self.status.clone())),
            )
    }
}
