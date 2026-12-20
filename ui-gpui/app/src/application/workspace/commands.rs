//! Command routing for the workspace tree, Quick Open and the Window menu.
use super::{side::Kind, windows};
use crate::application::Application;
use gpui_kit::{Context, Window};
use notepp_core::commands as c;

/// The plain command ids of this feature; Window > Sort By and Window > 1..9 are families, see `handles`.
pub(crate) const COMMANDS: &[usize] = &[
    c::ID_WORKSPACE_TOGGLE,
    c::ID_OPEN_FOLDER_WS,
    c::ID_OPEN_WORKSPACE,
    c::ID_TAB_REVEAL,
    c::ID_QUICKOPEN,
    c::ID_WINDOWS,
    c::ID_DOC_LIST,
    c::ID_FUNC_LIST,
    c::ID_CHAR_PANEL,
    c::ID_CLIP_HISTORY,
];

/// Every command this feature runs, including the generated Window families.
pub(crate) fn handles(id: usize) -> bool {
    COMMANDS.contains(&id) || windows::is_window_command(id)
}

impl Application {
    /// Menu check state of the workspace toggle and the side panels; None for ids that are not toggles.
    pub(in crate::application) fn workspace_checked(&self, id: usize, cx: &gpui_kit::App) -> Option<bool> {
        let kind = match id {
            c::ID_WORKSPACE_TOGGLE => return Some(self.workspace.is_some() && self.workbench.as_ref().is_some_and(|bench| !bench.read(cx).tree_hidden())),
            c::ID_DOC_LIST => Kind::Documents,
            c::ID_FUNC_LIST => Kind::Functions,
            c::ID_CHAR_PANEL => Kind::Characters,
            c::ID_CLIP_HISTORY => Kind::Clipboard,
            _ => return None,
        };
        Some(self.workbench.as_ref().is_some_and(|bench| bench.read(cx).side_kind() == Some(kind)))
    }

    /// Run a workspace command. True when the id belongs to this feature, including when it failed and said so.
    pub(in crate::application) fn workspace_command(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match id {
            c::ID_WORKSPACE_TOGGLE => self.toggle_tree(cx),
            c::ID_OPEN_WORKSPACE => self.choose_workspace(window, cx),
            c::ID_OPEN_FOLDER_WS => {
                match self.document().and_then(|doc| doc.path.as_deref()).and_then(std::path::Path::parent).map(std::path::Path::to_path_buf) {
                    Some(folder) => self.set_workspace(folder, cx),
                    None => self.report("Save the file first.", cx),
                }
            }
            c::ID_TAB_REVEAL => self.reveal_in_tree(cx),
            c::ID_QUICKOPEN => self.open_quick_open(window, cx),
            c::ID_WINDOWS => self.open_windows(window, cx),
            c::ID_DOC_LIST => self.toggle_side(Kind::Documents, cx),
            c::ID_FUNC_LIST => self.toggle_side(Kind::Functions, cx),
            c::ID_CHAR_PANEL => self.toggle_side(Kind::Characters, cx),
            c::ID_CLIP_HISTORY => self.toggle_side(Kind::Clipboard, cx),
            id if windows::sort_command(id).is_some() => self.sort_documents(id, cx),
            id => match windows::numbered_command(id) {
                Some(index) if index < self.pages.len() => self.select(index, window, cx),
                Some(_) => self.report("There is no such window.", cx),
                None => return false,
            },
        }
        true
    }
}
