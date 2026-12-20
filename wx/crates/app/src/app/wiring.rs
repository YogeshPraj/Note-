//! Event wiring: menu keys, commands, the whiteboard and preview pages, the timers.

use super::*;

/// Clicking a bar hands it the focus once the click has been handled; give it back to the editor (unless a command has put
/// it somewhere deliberate, such as the find box).
pub(crate) fn refocus_editor(app: &Shared) {
    let Ok(a) = app.try_borrow() else { return };
    let (frame, stc, bars) = (a.frame, a.stc(), [a.chrome.menu, a.chrome.tools, a.chrome.tabs, a.chrome.status]);
    let library = a.ws.is_library().then_some(a.library.controls.query);
    let page = (a.ws.is_page() && library.is_none()).then(|| a.current_page());
    let took = a.menu_took_focus.replace(false);
    crate::widgets::defer::later(&frame, move || {
        if let (true, Some(query)) = (took || frame.has_focus() || bars.iter().any(WxWidget::has_focus), library) {
            query.set_focus();
        } else if let (true, Some(page)) = (took, &page) {
            page.set_focus();
        } else if took || frame.has_focus() || bars.iter().any(WxWidget::has_focus) {
            stc.set_focus();
        }
    });
}

/// A page in a web view (the whiteboard, the preview) keeps the keyboard while a menu is open, and its keys never reach
/// the menu (Esc, arrows). Markdown toolbar buttons also return focus to the editor after their menu closes.
pub(crate) fn take_focus_for_menu(app: &Shared) {
    let Ok(a) = app.try_borrow() else { return };
    if a.ws.is_page() || a.preview.split || a.ws.is_markdown() {
        a.menu_took_focus.set(true);
        crate::widgets::native::current().focus_window(a.frame.get_handle() as isize);
    }
}

/// Open menu `i` of the menu bar; from the keyboard its first item is highlighted.
pub(super) fn open_menu(a: &Shared, i: usize, keyboard: bool) {
    popups::bar_menu(a, i, keyboard);
}

/// Open the menu whose title underlines key (Alt+letter); an empty key is F10 and opens the first.
pub(crate) fn open_menu_for_key(a: &Shared, key: &str) {
    let Some(ch) = key.chars().next() else { return open_menu(a, 0, true) };
    let Some(titles) = a.try_borrow().ok().map(|app| app.chrome.menu_titles()) else { return };
    if let Some(i) = crate::widgets::menu_bar::menu_for_key(&titles, ch) {
        open_menu(a, i, true);
    }
}

/// The main window's keys: Alt+letter, an open menu, Ctrl+Tab, a picture on Ctrl+V and F10, as `core::key_routing` decides.
pub(super) fn wire_menu_keys(app: &Shared, frame: Frame) {
    let a = app.clone();
    frame.on_char_hook(move |e| super::keys::on_key(&a, &e, notepp_core::key_routing::Place::Main));
    // Switching to another program closes an open menu; coming back looks for files other programs changed or deleted.
    let a = app.clone();
    frame.on_activate(move |e| {
        if let wxdragon::event::WindowEventData::Activate(act) = &e {
            if act.is_active() {
                // After the activation: the check may ask questions, which must not open inside this event.
                let a = a.clone();
                crate::widgets::defer::later(&frame, move || {
                    if let Ok(mut app) = a.try_borrow_mut() {
                        app.main_activated();
                        app.check_files_on_disk();
                    }
                });
            } else {
                crate::widgets::popup_menu::deactivated();
            }
        }
        e.skip(true);
    });
    // Moving, resizing or minimising the window would leave the menu hanging where it was.
    frame.on_size(|e| {
        crate::widgets::popup_menu::close_all();
        e.skip(true);
    });
    frame.on_move_event(|e| {
        crate::widgets::popup_menu::close_all();
        e.skip(true);
    });
}

/// One entry for menu items and toolbar buttons. Modeless windows need the shared handle, so they
/// are opened here, with nothing borrowed.
pub(crate) fn run_command(a: &Shared, id: usize) {
    if a.try_borrow().is_ok_and(|app| app.lifecycle.closing) {
        return;
    }
    trace(id, "event");
    // The enabled rule first: some commands below open their window directly instead of going through `execute`.
    if a.try_borrow().is_ok_and(|app| !notepp_core::registry::is_enabled(id, notepp_core::registry::CommandState::of(&app.ws))) {
        return;
    }
    match id {
        id if crate::library::run_command(a, id) => return,
        notepp_core::commands::ID_FLOAT_TAB => return float_pane::undock(a),
        id if (notepp_core::commands::ID_DOCK_BASE..notepp_core::commands::ID_DOCK_BASE + notepp_core::session::DockSide::ALL.len()).contains(&id) => {
            return dock_board::dock(a, notepp_core::session::DockSide::ALL[id - notepp_core::commands::ID_DOCK_BASE]);
        }
        notepp_core::commands::ID_PREFS => return crate::settings_window::open(a, "general"),
        notepp_core::commands::ID_STYLE_CFG => return crate::settings_window::open(a, "colours"),
        notepp_core::commands::ID_SHORTCUTS => return crate::settings_window::open(a, "shortcuts"),
        notepp_core::commands::ID_EDIT_CONTEXT => return crate::settings_window::open(a, "context"),
        notepp_core::commands::ID_ENC_SETTINGS => return crate::settings_window::open(a, "security"),
        notepp_core::commands::ID_TAB_COLOR_CUSTOM => return crate::popups::custom_tab_colour(a),
        notepp_core::commands::ID_CAPTURE_SCREEN | notepp_core::commands::ID_CAPTURE_REGION => return crate::capture::run(a, id),
        ID_SAVEAS if a.try_borrow().is_ok_and(|app| app.ws.is_markdown()) => return crate::preview_export::save_as(a),
        id if crate::preview_export::owns(id) => return crate::preview_export::start(a, id),
        ID_FIND => return crate::find::open_panel(a, Mode::Find),
        ID_REPLACE => return crate::find::open_panel(a, Mode::Replace),
        ID_PALETTE => return crate::palette::open_commands(a),
        ID_QUICKOPEN => return crate::palette::open_files(a),
        ID_INCR => return crate::incr::open(a),
        ID_FIF => return crate::find::open_panel(a, Mode::InFiles),
        ID_MARK => return crate::find::open_panel(a, Mode::Mark),
        ID_FINDNEXT | ID_FINDPREV => return crate::find::step(a, id == ID_FINDNEXT),
        ID_GOTO => return crate::find::goto_line(a),
        id if crate::brain::run_command(a, id) => return,
        _ => {}
    }
    if let Ok(mut app) = a.try_borrow_mut() {
        app.command(id);
    }
    image_pane::send_pending_paste(a);
}
/// Messages from the Excalidraw page: readiness, scene changes, save requests.
pub(super) fn wire_whiteboard(app: &Shared, wbv: &WebPane) {
    let a = app.clone();
    wbv.on_script_message_received(move |e| {
        let msg = e.get_string().unwrap_or_default();
        let Some(ev) = wbm::parse(&msg) else { return };
        match ev {
            wbm::Event::Tab(delta) => return switch_tab(&a, delta),
            wbm::Event::Menu(key) => return open_menu_for_key(&a, &key),
            _ => {}
        }
        let scene_is_in = matches!(ev, wbm::Event::Data(_));
        if let Ok(mut app) = a.try_borrow_mut() {
            app.wb_event(ev);
        }
        if scene_is_in {
            dock_board::scene_arrived(&a);
        }
    });
}

/// Messages from the picture editor page: readiness, the edited picture, save and copy requests, the window's keys.
pub(super) fn wire_image(app: &Shared) {
    let imgv = app.borrow().imgv.clone();
    let a = app.clone();
    imgv.on_script_message_received(move |e| {
        let msg = notepp_core::jsonpath::page_text(&e.get_string().unwrap_or_default());
        let Some(m) = crate::imageedit::parse(&msg) else { return };
        match m {
            crate::imageedit::Message::Tab(delta) => switch_tab(&a, delta),
            crate::imageedit::Message::Menu(key) => open_menu_for_key(&a, &key),
            crate::imageedit::Message::Shortcut(chord) => {
                if let Ok(app) = a.try_borrow()
                    && app.ws.main_is_image()
                {
                    image_pane::shortcut_from_page(&a, app.ws.tabs[app.ws.main_index()].id, chord);
                }
            }
            crate::imageedit::Message::Paste => {
                if let Ok(app) = a.try_borrow()
                    && app.ws.main_is_image()
                {
                    image_pane::paste_from_page(&a, app.ws.tabs[app.ws.main_index()].id);
                }
            }
            crate::imageedit::Message::CopyImage(copy) => {
                if let Some((w, h, rgba)) = preview::parse_image(&copy) {
                    crate::services::clipboard::copy_image(w, h, &rgba);
                }
            }
            m => {
                let flushed = m == crate::imageedit::Message::Flushed;
                if let Ok(mut app) = a.try_borrow_mut() {
                    app.image_message(m);
                }
                if flushed {
                    dock_board::scene_arrived(&a);
                }
            }
        }
    });
}

/// Go to the next (1) or previous (-1) tab and give the keyboard to what that tab shows: a page keeps it otherwise.
pub(crate) fn switch_tab(app: &Shared, delta: i32) {
    run_command(app, if delta < 0 { notepp_core::commands::ID_PREV_TAB } else { notepp_core::commands::ID_NEXT_TAB });
    focus_shown_tab(app);
}

/// Give the keyboard to what the active tab shows, just after the event in hand (it may have been in the preview page).
fn focus_shown_tab(app: &Shared) {
    let a = app.clone();
    let frame = app.borrow().frame;
    crate::widgets::defer::later(&frame, move || {
        let Ok(app) = a.try_borrow() else { return };
        app.focus_shown();
    });
}

pub(super) fn wire(app: &Shared, frame: Frame, stc: &StyledTextCtrl, view: &WebPane) {
    wire_events(app, frame, stc, view);
    super::timers::wire_timers(app, frame);
    crate::hotkey::start(app, frame);
    super::mcp::wire_mcp(app, frame);
}

#[allow(clippy::too_many_lines, reason = "wires each window event to its action, one block per event")]
pub(super) fn wire_events(app: &Shared, frame: Frame, stc: &StyledTextCtrl, view: &WebPane) {
    // The preview page finished loading: draw the current document in it.
    let a = app.clone();
    view.on_loaded(move |_| {
        let a = a.clone();
        crate::widgets::defer::later(&frame, move || {
            if let Ok(mut app) = a.try_borrow_mut() {
                app.view.mark_ready();
                app.preview_update(true);
            }
        });
    });
    // Messages from the page (close, refresh, lazy-loading of Mermaid / the JSON editor).
    let a = app.clone();
    let pv = view.clone();
    view.on_script_message_received(move |e| {
        let msg = notepp_core::jsonpath::page_text(&e.get_string().unwrap_or_default());
        match msg.as_str() {
            m if m.starts_with("preview-export:") => {
                let a = a.clone();
                let payload = m[15..].to_string();
                crate::widgets::defer::later(&frame, move || crate::preview_export::finish(&a, &payload));
            }
            // The libraries go in from the main loop: scripts run from inside the page's own message callback get dropped.
            "need-mermaid" => {
                let pv = pv.clone();
                crate::widgets::defer::later(&frame, move || preview::load_mermaid(&pv));
            }
            "need-highlight" => {
                let pv = pv.clone();
                crate::widgets::defer::later(&frame, move || preview::load_highlighter(&pv));
            }
            "need-katex" => {
                let pv = pv.clone();
                crate::widgets::defer::later(&frame, move || preview::load_katex(&pv));
            }
            "tab:next" | "tab:prev" => switch_tab(&a, if msg == "tab:prev" { -1 } else { 1 }),
            m if m.starts_with("menu:") => open_menu_for_key(&a, &m[5..]),
            m if m.starts_with("copy-image:") => {
                if let Some((w, h, rgba)) = preview::parse_image(m) {
                    crate::services::clipboard::copy_image(w, h, &rgba);
                }
            }
            m if m.starts_with("agent-done:") => {
                let done = serde_json::from_str(&m[11..]).ok().and_then(|v| wbm::agent_done(&v));
                if let (Some(done), Ok(mut app)) = (done, a.try_borrow_mut()) {
                    app.mcp_board_done(done);
                }
            }
            "need-jsoneditor" => {
                let pv = pv.clone();
                crate::widgets::defer::later(&frame, move || preview::load_json_editor(&pv));
            }
            "max" => {
                if let Ok(mut app) = a.try_borrow_mut() {
                    let on = !app.preview.maximized;
                    app.set_preview_maximized(on);
                }
            }
            "close" => {
                if let Ok(mut app) = a.try_borrow_mut() {
                    app.set_preview(false);
                    app.refresh();
                }
            }
            "refresh" => {
                if let Ok(mut app) = a.try_borrow_mut() {
                    app.preview_update(true);
                }
            }
            other => {
                if let Ok(mut app) = a.try_borrow_mut() {
                    app.page_message(other);
                }
            }
        }
    });
    // Menu commands.
    let a = app.clone();
    frame.on_menu(move |e| run_command(&a, crate::platform::wx::to_usize(e.get_id())));

    // Every change to the text counts, for the session autosave (an edit can keep the length the same).
    crate::autoindent::wire(stc);
    stc.on_stc_change(|_| {
        EDITS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    });
    // Caret moves, edits and selection changes update the status bar.
    let a = app.clone();
    stc.on_stc_update_ui(move |_| {
        if let Ok(mut app) = a.try_borrow_mut() {
            app.refresh();
        }
    });

    // Toolbar buttons and the tab strip.
    let a = app.clone();
    let handler: Rc<dyn Fn(Act)> = Rc::new(move |act| {
        refocus_editor(&a);
        if let Act::Menu(i) = act {
            return open_menu(&a, i, false);
        }
        // Popup menus are modal: nothing may be borrowed while they are open (their commands re-enter the app).
        match act {
            Act::Context(i, x, y) => {
                let at = {
                    let Ok(mut app) = a.try_borrow_mut() else { return };
                    app.ws.activate(i);
                    app.refresh();
                    app.chrome.tabs.client_to_screen(Point::new(x, y))
                };
                return popups::tab_menu(&a, at);
            }
            Act::Status(seg, x, y) => {
                let at = match a.try_borrow() {
                    Ok(app) => app.chrome.status.client_to_screen(Point::new(x, y)),
                    Err(_) => return,
                };
                return popups::status_menu(&a, seg, at);
            }
            _ => {}
        }
        let a2 = a.clone();
        let Ok(mut app) = a.try_borrow_mut() else { return };
        match act {
            Act::Cmd(id) => {
                drop(app);
                return run_command(&a2, id);
            }
            Act::Select(i) => {
                app.ws.activate(i);
                app.refresh();
                drop(app);
                return focus_shown_tab(&a2);
            }
            Act::Close(i) => {
                let App { ws, ui, .. } = &mut *app;
                ws.close(ui, i);
            }
            Act::New => {
                app.ws.new_tab();
            }
            Act::Move(from, to) => app.ws.move_tab_to(from, to),
            Act::Menu(..) | Act::Context(..) | Act::Status(..) => {}
        }
        app.refresh();
    });
    app.borrow().chrome.set_handler(handler);
    // Resting on another tab shows the start of its text. Nothing is read while the app is busy (a dialog, a menu).
    let a = app.clone();
    app.borrow().chrome.set_tab_preview(move |i| a.try_borrow().map(|app| app.ws.tab_preview(i, TIP_LINES, TIP_WIDTH)).unwrap_or_default());
}
