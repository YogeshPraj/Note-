use self::{dialogs::DialogDemo, progress::ProgressDemo};
use super::Gallery;
use gpui::component::{ActiveTheme, IconName};
use gpui::{App, AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled, Subscription, Window, div};
use notepp_ui_gpui::{
    GpuiWindow,
    chrome::{self, ChromeEvent, ChromeLabels, ChromeView, Header, MenuHeading},
    contract::{
        chrome::{Segment, Tab, TabEvent, Tone, ToolEvent},
        error::{Result, UiError},
        menu::Entry,
        quick_pick::Item,
    },
    forms::{Form, FormEvent},
    quick_pick::{QuickPickEvent, QuickPickView},
    settings::{Settings, SettingsEvent},
};

mod dialogs;
mod models;
mod progress;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Panel {
    Controls,
    Forms,
    Settings,
    QuickPick,
    Progress,
    Dialogs,
}

impl Panel {
    fn title(self) -> &'static str {
        match self {
            Self::Controls => "Controls",
            Self::Forms => "Forms",
            Self::Settings => "Settings",
            Self::QuickPick => "Quick pick",
            Self::Progress => "Progress",
            Self::Dialogs => "Dialogs",
        }
    }
    fn id(self) -> usize {
        match self {
            Self::Controls => 0,
            Self::Forms => 1,
            Self::Settings => 2,
            Self::QuickPick => 3,
            Self::Progress => 4,
            Self::Dialogs => 5,
        }
    }
}

#[derive(Debug)]
pub(super) struct Showcase {
    chrome: Entity<ChromeView>,
    controls: Entity<Gallery>,
    form: Entity<Form>,
    settings: Entity<Settings>,
    picker: Entity<QuickPickView>,
    progress: Entity<ProgressDemo>,
    dialogs: Entity<DialogDemo>,
    order: Vec<Panel>,
    active: Panel,
    subscriptions: Vec<Subscription>,
}

impl Showcase {
    pub(super) fn mount(controls: Entity<Gallery>, owner: GpuiWindow, window: &mut Window, app: &mut App) -> Result<Entity<Self>> {
        let order = vec![Panel::Controls, Panel::Forms, Panel::Settings, Panel::QuickPick, Panel::Progress, Panel::Dialogs];
        let items = order.iter().map(|panel| Item::new(format!("Open {}", panel.title()), "Gallery example", panel.id())).collect();
        let picker = QuickPickView::mount("Gallery examples", items, 100, 8, window, app)?;
        let form = models::form(window, app)?;
        let settings = models::settings(window, app)?;
        let chrome = app.new(|cx| ChromeView::new(ChromeLabels::default(), cx));
        let progress = app.new(|_| ProgressDemo::default());
        let dialogs = app.new(|_| DialogDemo::new(owner));
        let view = app.new(|cx| {
            let mut view = Self { chrome, controls, form, settings, picker, progress, dialogs, order, active: Panel::Controls, subscriptions: Vec::new() };
            view.subscribe(window, cx);
            view
        });
        view.update(app, Showcase::configure)?;
        Ok(view)
    }

    fn configure(&mut self, cx: &mut Context<Self>) -> Result<()> {
        let entries = self.order.iter().map(|panel| Entry::item(panel.id(), panel.title(), true, None)).collect();
        self.chrome.update(cx, |view, cx| {
            view.set_menus(vec![MenuHeading { label: "&Examples".into(), entries }], cx);
            view.set_tools(
                vec![notepp_ui_gpui::contract::chrome::ToolItem::Button {
                    cmd: Panel::QuickPick.id(),
                    tip: "Find a gallery example".into(),
                    icon: Some(IconName::Search),
                    faded: None,
                }],
                Vec::new(),
                cx,
            );
            view.set_header(Some(Header { title: "Presentation adapter catalog".into(), current: true, ..Header::default() }), cx);
            view.set_status("Example data only; the shipping application is unchanged".into(), vec![Segment::text("GPUI Kit")], cx);
        });
        self.select(Panel::Controls, cx)
    }

    fn subscribe(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.subscriptions = vec![
            cx.subscribe_in(&self.chrome, window, |view, _, event, window, cx| {
                if let Err(error) = view.chrome_event(event, window, cx) {
                    view.report_error(&error, window, cx);
                }
            }),
            cx.subscribe_in(&self.picker, window, |view, _, event, window, cx| {
                let result = match event {
                    QuickPickEvent::Activated(id) => view.command(*id, cx),
                    QuickPickEvent::Cancelled => view.select(Panel::Controls, cx),
                };
                if let Err(error) = result {
                    view.report_error(&error, window, cx);
                }
            }),
            cx.subscribe(&self.form, |view, _, event, cx| {
                let status = match event {
                    FormEvent::Changed(id) => format!("Form field {id} changed"),
                    FormEvent::Applied(_) => "Form values accepted".into(),
                    FormEvent::Cancelled => "Form cancelled; the gallery remains open".into(),
                };
                view.status(status, cx);
            }),
            cx.subscribe(&self.settings, |view, _, event, cx| {
                view.status(
                    match event {
                        SettingsEvent::Changed { key, .. } => format!("Setting updated: {key}"),
                        SettingsEvent::PageSelected(page) => format!("Settings page: {page}"),
                    },
                    cx,
                );
            }),
        ];
    }

    fn select(&mut self, panel: Panel, cx: &mut Context<Self>) -> Result<()> {
        let selected = self.order.iter().position(|candidate| *candidate == panel).ok_or(UiError::InvalidInput("Unknown gallery panel"))?;
        let tabs = self
            .order
            .iter()
            .map(|panel| Tab { title: panel.title().into(), dirty: false, badge: None, pinned: true, color: None, level: 0, beside: false })
            .collect();
        self.chrome.update(cx, |view, cx| {
            view.set_tabs(tabs, Some(selected), cx)?;
            match panel {
                Panel::Controls => view.set_content(self.controls.clone(), cx),
                Panel::Forms => view.set_content(self.form.clone(), cx),
                Panel::Settings => view.set_content(self.settings.clone(), cx),
                Panel::QuickPick => view.set_content(self.picker.clone(), cx),
                Panel::Progress => view.set_content(self.progress.clone(), cx),
                Panel::Dialogs => view.set_content(self.dialogs.clone(), cx),
            }
            Ok::<(), UiError>(())
        })?;
        self.active = panel;
        Ok(())
    }

    fn command(&mut self, id: usize, cx: &mut Context<Self>) -> Result<()> {
        let panel = self.order.iter().find(|panel| panel.id() == id).copied().ok_or(UiError::InvalidInput("Unknown gallery command"))?;
        self.select(panel, cx)
    }

    fn chrome_event(&mut self, event: &ChromeEvent, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        match event {
            ChromeEvent::Tab(TabEvent::Select(index)) => {
                let panel = self.order.get(*index).copied().ok_or(UiError::InvalidInput("Unknown gallery tab"))?;
                self.select(panel, cx)?;
            }
            ChromeEvent::Tab(TabEvent::Move(from, to)) => {
                if *from >= self.order.len() || *to >= self.order.len() {
                    return Err(UiError::InvalidInput("Invalid gallery tab move"));
                }
                let panel = self.order.remove(*from);
                self.order.insert(*to, panel);
                self.select(self.active, cx)?;
            }
            ChromeEvent::Command(id) | ChromeEvent::Tool(ToolEvent::Command(id)) => self.command(*id, cx)?,
            ChromeEvent::Error(error) => return Err(error.clone()),
            ChromeEvent::Tab(_) => chrome::notify("The gallery uses fixed example tabs", Tone::Info, window, cx),
            _ => {}
        }
        Ok(())
    }

    fn status(&self, message: String, cx: &mut Context<Self>) {
        self.chrome.update(cx, |view, cx| view.set_status(message, vec![Segment::text("GPUI Kit")], cx));
    }

    fn report_error(&self, error: &UiError, window: &mut Window, cx: &mut Context<Self>) {
        self.status(error.to_string(), cx);
        chrome::notify(error.to_string(), Tone::Error, window, cx);
    }
}

impl Render for Showcase {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(cx.theme().background).text_color(cx.theme().foreground).child(self.chrome.clone())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]
    use super::*;
    use gpui::{TestAppContext, base::Root, test::TestWindowExt};
    use notepp_ui_gpui::{contract::theme::Theme, theme};

    #[gpui::test]
    fn catalog_mounts_and_renders_every_example_panel(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui::init(cx);
            theme::apply(&Theme::light(), cx).expect("valid theme");
        });
        let mut catalog = None;
        let handle = cx.add_window(|window, cx| {
            let controls = cx.new(|cx| Gallery::new(window, cx));
            let owner = crate::connect(&controls, window, cx).expect("control ports");
            let view = Showcase::mount(controls, owner, window, cx).expect("complete gallery models");
            catalog = Some(view.clone());
            Root::new(view, window, cx)
        });
        let catalog = catalog.expect("gallery retained");
        for panel in [Panel::Controls, Panel::Forms, Panel::Settings, Panel::QuickPick, Panel::Progress, Panel::Dialogs] {
            cx.update_window(handle.into(), |_, window, cx| {
                catalog.update(cx, |view, cx| view.select(panel, cx)).expect("valid example panel");
                window.render_frame(cx);
            })
            .expect("live gallery");
        }
    }
}
