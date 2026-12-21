use super::{ID_LIBRARY_CANCEL, ID_LIBRARY_FOLDER, ID_LIBRARY_OPEN, ID_LIBRARY_REFRESH, ID_LIBRARY_SEARCH, LibraryView};
use gpui_kit::{
    Context, Entity, InteractiveElement, IntoElement, ParentElement, Render, Role, StatefulInteractiveElement, Styled, TestSupportExt, Window,
    component::ActiveTheme, container_query, div, prelude::FluentBuilder as _, px, relative,
};
use notepp_core::{keymap::KeyMap, registry};
use notepp_ui_gpui::{
    ControlView, GpuiButton, GpuiContext, GpuiInput, GpuiList,
    contract::{
        control::{Action, Callback, Control, Input, InputEvent, List, ListEvent, TextValue},
        error::{Result, UiError},
        theme::Theme,
    },
    theme::length,
};
use std::{rc::Rc, sync::atomic::Ordering};

const COMMANDS: [usize; 5] = [ID_LIBRARY_FOLDER, ID_LIBRARY_REFRESH, ID_LIBRARY_SEARCH, ID_LIBRARY_OPEN, ID_LIBRARY_CANCEL];

#[derive(Debug)]
pub(super) struct Controls {
    buttons: Vec<(usize, Entity<ControlView>, GpuiButton)>,
    query_view: Entity<ControlView>,
    tags_view: Entity<ControlView>,
    folders_view: Entity<ControlView>,
    notes_view: Entity<ControlView>,
    pub(super) query: GpuiInput,
    pub(super) tags: GpuiInput,
    pub(super) folders: GpuiList,
    pub(super) notes: GpuiList,
}

impl Controls {
    pub(super) fn new(context: &mut GpuiContext<'_>) -> Result<Self> {
        let buttons = COMMANDS
            .iter()
            .map(|id| {
                let (view, port) = GpuiButton::new(format!("library-command-{id}"), label(*id, &KeyMap::default()), context);
                (*id, view, port)
            })
            .collect();
        let (query_view, query) = GpuiInput::new("library-query", context);
        let (tags_view, tags) = GpuiInput::new("library-tags", context);
        let (folders_view, folders) = GpuiList::new("library-folders", context);
        let (notes_view, notes) = GpuiList::new("library-notes", context);
        query.set_accessible_name(context, "Search text: all words")?;
        tags.set_accessible_name(context, "Exact tags, for example #work #rust")?;
        folders.set_accessible_name(context, "Library folders")?;
        notes.set_accessible_name(context, "Library notes")?;
        Ok(Self { buttons, query_view, tags_view, folders_view, notes_view, query, tags, folders, notes })
    }

    pub(super) fn labels(&self, keys: &KeyMap, context: &mut GpuiContext<'_>) -> Result<()> {
        for (id, _, button) in &self.buttons {
            let label = label(*id, keys);
            button.write_text(context, &label)?;
            button.set_accessible_name(context, &label)?;
        }
        Ok(())
    }

    pub(super) fn sync(&self, view: &LibraryView, context: &mut GpuiContext<'_>) -> Result<()> {
        let busy = view.jobs.active().is_some();
        for (id, _, button) in &self.buttons {
            let enabled = match *id {
                ID_LIBRARY_CANCEL => busy,
                ID_LIBRARY_REFRESH => view.root.is_some(),
                ID_LIBRARY_SEARCH => view.snapshot.is_some() && !busy,
                ID_LIBRARY_OPEN => view.selected.is_some_and(|index| index < view.rows.len()) && !busy,
                _ => true,
            };
            button.set_enabled(context, enabled)?;
        }
        self.folders.set_enabled(context, view.snapshot.is_some())?;
        self.notes.set_enabled(context, !view.rows.is_empty() && !busy)
    }
}

pub(super) fn label(id: usize, keys: &KeyMap) -> String {
    let Some(spec) = registry::spec(id) else { return String::new() };
    let text = spec.menu.replace('&', "");
    let shortcut = keys.shown(id).unwrap_or(spec.shortcut);
    if shortcut.is_empty() { text } else { format!("{text} ({shortcut})") }
}

impl LibraryView {
    pub(super) fn wire(&self, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        for (id, _, port) in &self.controls.buttons {
            let id = *id;
            let callback = self.bridge(window, cx, move |view, (), window, cx| {
                view.command(id, window, cx);
                Ok(())
            })?;
            port.on_activate(&mut GpuiContext { window, app: cx }, callback)?;
        }
        for input in [&self.controls.query, &self.controls.tags] {
            let callback = self.bridge(window, cx, |view, event, window, cx| {
                if matches!(event, InputEvent::Submitted(_)) {
                    view.command(ID_LIBRARY_SEARCH, window, cx);
                }
                Ok(())
            })?;
            input.on_input(&mut GpuiContext { window, app: cx }, callback)?;
        }
        self.wire_lists(window, cx)
    }

    fn wire_lists(&self, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        let callback = self.bridge(window, cx, |view, event: Result<ListEvent>, window, cx| {
            if view.snapshot.is_none() {
                return Ok(());
            }
            let row = match event? {
                ListEvent::Selected(row) => row,
                ListEvent::Activated(row) => Some(row),
            };
            view.folder = row.and_then(|row| row.checked_sub(1)).and_then(|row| view.folders.get(row)).cloned();
            view.start(false, window, cx)
        })?;
        self.controls.folders.on_list_event(&mut GpuiContext { window, app: cx }, callback)?;
        let callback = self.bridge(window, cx, |view, event: Result<ListEvent>, window, cx| {
            if view.jobs.active().is_some() {
                return Ok(());
            }
            match event? {
                ListEvent::Selected(row) => view.selected = row.filter(|row| *row < view.rows.len()),
                ListEvent::Activated(row) => {
                    view.selected = (row < view.rows.len()).then_some(row);
                    view.command(ID_LIBRARY_OPEN, window, cx);
                }
            }
            view.sync(window, cx)
        })?;
        self.controls.notes.on_list_event(&mut GpuiContext { window, app: cx }, callback)
    }

    pub(super) fn bridge<T: 'static>(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Self, T, &mut Window, &mut Context<Self>) -> Result<()> + 'static,
    ) -> Result<Callback<T>> {
        let weak = cx.entity().downgrade();
        self.owner.callback(
            &GpuiContext { window, app: cx },
            move |event, context| {
                weak.update(context.app, |view, cx| {
                    if let Err(error) = action(view, event, context.window, cx) {
                        view.fail(error, context.window, cx);
                    }
                })
                .map_err(|_| UiError::Detached)
            },
            Rc::new(|error| eprintln!("Library callback: {error}")),
        )
    }
}

impl Render for LibraryView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let spacing = Theme::default().spacing;
        let owner = cx.entity();
        let status = self.jobs.active().map_or_else(
            || self.status.clone(),
            |progress| format!("{} {} entries, {} notes", self.status, progress.entries.load(Ordering::Relaxed), progress.notes.load(Ordering::Relaxed)),
        );
        div()
            .id("personal-library")
            .test_support()
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .p(length(spacing.xl))
            .gap(length(spacing.md))
            .bg(cx.theme().background)
            .text_sm()
            .text_color(cx.theme().foreground)
            .child(div().text_lg().child("Personal Library"))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(cx.theme().muted_foreground)
                    .child(self.root.as_ref().map_or_else(|| "No folder selected".into(), |path| path.display().to_string())),
            )
            // Until a folder is chosen there is nothing to search, list or open: only the way to choose one is offered.
            .child(
                div().flex().flex_wrap().gap(length(spacing.md)).children(
                    self.controls.buttons.iter().filter(|(id, _, _)| self.root.is_some() || *id == ID_LIBRARY_FOLDER).map(|(_, view, _)| view.clone()),
                ),
            )
            .when(self.root.is_some(), |page| {
                page.child(self.render_inputs())
                    .child(div().flex_1().min_h_0().child(container_query(move |size, _, cx| owner.read(cx).render_lists(size.width < px(600.)))))
            })
            .child(div().id("library-status").role(Role::Status).child(status))
    }
}

impl LibraryView {
    fn render_inputs(&self) -> impl IntoElement + use<> {
        let spacing = Theme::default().spacing;
        div()
            .flex()
            .flex_shrink_0()
            .flex_wrap()
            .gap(length(spacing.md))
            .child(div().flex_basis(px(240.)).flex_grow_1().min_w_0().max_w_full().child("Search text (all words)").child(self.controls.query_view.clone()))
            .child(div().flex_basis(px(240.)).flex_grow_1().min_w_0().max_w_full().child("Exact tags (#work #rust)").child(self.controls.tags_view.clone()))
    }

    fn render_lists(&self, stacked: bool) -> impl IntoElement + use<> {
        let spacing = Theme::default().spacing;
        div()
            .flex()
            .size_full()
            .min_h_0()
            .when(stacked, gpui_kit::Styled::flex_col)
            .gap(length(spacing.xl))
            .child(
                div()
                    .id("library-folder-pane")
                    .test_support()
                    .map(|pane| if stacked { pane.w_full().h(relative(0.35)) } else { pane.w(px(240.)).max_w(relative(0.35)).h_full() })
                    .flex_shrink_0()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap(length(spacing.md))
                    .child("Folders")
                    .child(div().flex_1().min_h_0().child(self.controls.folders_view.clone())),
            )
            .child(
                div()
                    .id("library-note-pane")
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap(length(spacing.md))
                    .child("Notes — double-click or press Enter to open")
                    .child(div().flex_1().min_h_0().child(self.controls.notes_view.clone())),
            )
    }
}
