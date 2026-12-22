mod areas;
mod availability;
mod chrome;
mod documents;
mod documents_agent;
mod documents_attrs;
mod documents_commands;
mod documents_compare;
mod documents_compare_view;
mod documents_external;
mod documents_files;
mod documents_forms;
mod documents_identity;
mod documents_keyflow;
mod documents_media;
mod documents_paste;
mod documents_protect;
mod documents_recycle;
mod documents_security;
mod documents_summary;
mod documents_tools;
mod editor;
mod files;
mod find_files;
mod layout;
mod media;
mod menus;
mod native;
mod navigation;
mod popups;
mod preferences;
mod preview;
mod recovery;
mod results;
pub(crate) mod search;
mod services;
mod tabs;
#[cfg(test)]
mod tests;
mod toolbar;
mod workspace;

use crate::{library::LibraryView, rust_editor::Editor};
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _, Subscription, Task, Window, div,
};
use notepp_core::{doc::Enc, settings::Settings};
use notepp_ui_gpui::{
    GpuiContext, GpuiWindow,
    chrome::{ChromeLabels, ChromeView},
};
use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
};

#[derive(Debug)]
struct Document {
    id: u64,
    editor: Entity<Editor>,
    path: Option<PathBuf>,
    encoding: Enc,
    baseline: Option<Vec<u8>>,
    meta: crate::storage::TabMeta,
}

#[derive(Debug)]
enum Page {
    Document(Document),
    Media(Entity<crate::media::Media>),
    Compare(Entity<documents_compare_view::CompareView>),
    Preferences(Entity<notepp_ui_gpui::settings::Settings>),
}

pub(crate) struct Application {
    chrome: Entity<ChromeView>,
    owner: Option<GpuiWindow>,
    pages: Vec<Page>,
    active: usize,
    next_id: u64,
    settings: Settings,
    dark: bool,
    message: String,
    task: Option<Task<()>>,
    cancel: Option<Arc<AtomicBool>>,
    subscriptions: Vec<Subscription>,
    editor_subscriptions: std::collections::HashMap<gpui_kit::EntityId, Subscription>,
    closing: Option<files::Closing>,
    recovery: recovery::Recovery,
    last_document: Option<u64>,
    search: search::SearchState,
    profile: PathBuf,
    session_dir: PathBuf,
    last_title: String,
    preview: preview::State,
    menu_specs: Vec<(String, notepp_core::menu::MenuSpec)>,
    preferences: preferences::State,
    layout: layout::model::LayoutModel,
    modes: layout::modes::Modes,
    workspace: Option<workspace::tree::TreeModel>,
    workbench: Option<Entity<workspace::Workbench>>,
    /// The open Personal Library panel and the subscription to it.
    library: Option<(Entity<LibraryView>, Subscription)>,
    documents: documents::State,
    services: services::Services,
    toolbar_commands: Vec<usize>,
    markdown_tools: bool,
    native: Option<native::Hosted>,
}

impl std::fmt::Debug for Application {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Application").field("pages", &self.pages).field("active", &self.active).finish_non_exhaustive()
    }
}

impl Application {
    pub(crate) fn new(paths: Vec<PathBuf>, profile: PathBuf, running: crate::platform::launch::Running, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut app = Self::with_profiles(paths, profile, running.session_dir.clone(), window, cx);
        app.native_start(running, window, cx);
        app.update_startup(window, cx);
        app.mcp_start(window, cx);
        app
    }

    #[cfg(test)]
    fn with_profile(paths: Vec<PathBuf>, profile: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_profiles(paths, profile.clone(), profile, window, cx)
    }

    fn state(profile: PathBuf, session_dir: PathBuf, cx: &mut Context<Self>) -> Self {
        let chrome = cx.new(|cx| ChromeView::new(ChromeLabels::default(), cx));
        Self {
            chrome,
            owner: None,
            pages: Vec::new(),
            active: 0,
            next_id: 0,
            settings: Settings::default(),
            dark: false,
            message: "Starting Note++...".into(),
            task: None,
            cancel: None,
            subscriptions: Vec::new(),
            editor_subscriptions: std::collections::HashMap::new(),
            closing: None,
            recovery: recovery::Recovery::default(),
            last_document: None,
            search: search::SearchState::default(),
            profile,
            session_dir,
            last_title: "Note++".into(),
            preview: preview::State::default(),
            menu_specs: menus::build(),
            preferences: preferences::State::default(),
            layout: layout::model::LayoutModel::default(),
            modes: layout::modes::Modes::default(),
            workspace: None,
            workbench: None,
            library: None,
            documents: documents::State::default(),
            services: services::Services::default(),
            toolbar_commands: Vec::new(),
            markdown_tools: false,
            native: None,
        }
    }

    fn with_profiles(paths: Vec<PathBuf>, profile: PathBuf, session_dir: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut app = Self::state(profile, session_dir, cx);
        let target = cx.weak_entity();
        match GpuiWindow::new("Note++", &mut GpuiContext { window, app: cx }, move |window, cx| {
            if let Err(error) = target.update(cx, |app, cx| {
                if !app.native_close_button(cx) {
                    app.request_exit(window, cx);
                }
            }) {
                eprintln!("Cannot request application shutdown: {error}");
            }
            false
        }) {
            Ok(owner) => app.owner = Some(owner),
            Err(error) => app.message = format!("Cannot initialize the application window: {error}"),
        }
        app.subscribe(window, cx);
        app.workbench_install(window, cx);
        app.configure_chrome(cx);
        app.startup(paths, window, cx);
        app
    }

    fn document(&self) -> Option<&Document> {
        match self.pages.get(self.active) {
            Some(Page::Document(document)) => Some(document),
            _ => None,
        }
    }

    fn document_index(&self, id: u64) -> Option<usize> {
        self.pages.iter().position(|page| matches!(page, Page::Document(document) if document.id == id))
    }

    fn report(&mut self, message: impl std::fmt::Display, cx: &mut Context<Self>) {
        self.message = message.to_string();
        self.services.notices.record(&self.message);
        eprintln!("{}", self.message);
        self.sync(cx);
    }

    fn busy(&self) -> bool {
        self.cancel.is_some() || self.recovery.phase == recovery::Phase::Stopping
    }
}

impl Render for Application {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::platform::clipboard::flush(cx);
        self.search_after_open(window, cx);
        self.update_title(window, cx);
        self.update_visibility(window, cx);
        self.update_preview_visibility(cx);
        self.update_media_visibility(cx);
        div()
            .size_full()
            .key_context("NoteppApp")
            .on_action(cx.listener(|app, action: &crate::commands::CoreCommand, window, cx| app.command(action.0, window, cx)))
            .child(self.chrome.clone())
    }
}
