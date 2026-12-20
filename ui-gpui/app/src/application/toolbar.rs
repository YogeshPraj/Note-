use super::{Application, chrome, menus};
use gpui_kit::{Context, Window, assets::IconName};
use notepp_core::{
    commands as c,
    keymap::KeyMap,
    menu::MenuSpec,
    toolbar::{self, Tool},
};
use notepp_ui_gpui::contract::{
    chrome::{Pill, ToolItem},
    theme::Theme,
};

impl Application {
    pub(super) fn refresh_update_pill(&mut self, cx: &mut Context<Self>) {
        let text = self.services.update_pill(self.settings.auto_update);
        let enabled = self.enabled(c::ID_UPDATE_PILL, cx);
        let colour = if self.dark { Theme::dark() } else { Theme::light() }.colors.info;
        let pills = text.map(|text| Pill { text, colour, cmd: c::ID_UPDATE_PILL }).into_iter().collect();
        self.chrome.update(cx, |chrome, cx| {
            chrome.set_pills(pills, cx);
            if self.services.update_pill(self.settings.auto_update).is_some()
                && let Err(error) = chrome.set_tool_enabled(c::ID_UPDATE_PILL, enabled, cx)
            {
                eprintln!("Cannot update the download indicator: {error}");
            }
        });
    }

    pub(super) fn markdown_tools_visible(&self, cx: &Context<Self>) -> bool {
        self.settings.md_toolbar && self.document().is_some_and(|doc| doc.editor.read(cx).language_label() == "Markdown")
    }

    pub(super) fn configure_chrome(&mut self, cx: &mut Context<Self>) {
        let keys = KeyMap::build(&self.settings.shortcuts);
        self.markdown_tools = self.markdown_tools_visible(cx);
        let mut tools: Vec<_> = toolbar::LAYOUT
            .iter()
            .map(|tool| match tool {
                Tool::Separator => ToolItem::Separator,
                Tool::Button { id, tip } => button(*id, tip.map_or_else(|| chrome::label(*id, &keys), str::to_owned), icon(*id)),
            })
            .collect();
        if self.markdown_tools {
            tools.push(ToolItem::Separator);
            for id in c::ID_MD_BOLD..=c::ID_MD_RULE {
                tools.push(button(id, chrome::label(id, &keys), icon(id)));
            }
            tools.push(ToolItem::Separator);
            tools.push(button(c::ID_PREVIEW_PDF, "Export".into(), None));
            tools.push(button(c::ID_PREVIEW_COPY, "Copy".into(), None));
        }
        self.toolbar_commands = tools
            .iter()
            .filter_map(|tool| match tool {
                ToolItem::Button { cmd, .. } => Some(*cmd),
                ToolItem::Separator => None,
            })
            .collect();
        self.chrome.update(cx, |chrome, cx| chrome.set_tools(tools, Vec::new(), cx));
    }

    pub(super) fn markdown_dropdown(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        let menu = if id == c::ID_PREVIEW_PDF {
            MenuSpec::new().item(c::ID_PREVIEW_PDF, "PDF").item(c::ID_PREVIEW_DOCX, "DOCX").item(c::ID_PREVIEW_PNG, "PNG")
        } else {
            MenuSpec::new().item(c::ID_PREVIEW_COPY, "Clipboard").item(c::ID_PREVIEW_COPY_IMAGE, "As Image")
        };
        let keys = KeyMap::build(&self.settings.shortcuts);
        let entries = menus::entries(&menu, &keys, &|id| self.enabled(id, cx), &|_| None);
        if let Err(error) = self.chrome.update(cx, |chrome, cx| chrome.open_tool_popup(id, entries, window, cx)) {
            self.report(error, cx);
        }
    }
}

fn button(cmd: usize, tip: String, icon: Option<IconName>) -> ToolItem<IconName> {
    ToolItem::Button { cmd, tip, icon, faded: None }
}

fn icon(id: usize) -> Option<IconName> {
    Some(match id {
        c::ID_NEW => IconName::FilePlus,
        c::ID_NEW_WB => IconName::Square,
        c::ID_OPEN => IconName::FolderOpen,
        c::ID_SAVE | c::ID_SAVEALL => IconName::Save,
        c::ID_CLOSE => IconName::Close,
        c::ID_PRINT => IconName::Printer,
        c::ID_ENC_TOGGLE | c::ID_PW_TOOLBAR => IconName::Lock,
        c::ID_CUT => IconName::Scissors,
        c::ID_COPY => IconName::Copy,
        c::ID_PASTE => IconName::Clipboard,
        c::ID_UNDO => IconName::Undo,
        c::ID_REDO => IconName::Redo,
        c::ID_FIND | c::ID_REPLACE => IconName::Search,
        c::ID_ZOOMIN => IconName::ZoomIn,
        c::ID_ZOOMOUT => IconName::ZoomOut,
        c::ID_WRAP | c::ID_MD_CODE | c::ID_MD_CODEBLOCK => IconName::Code,
        c::ID_PREVIEW | c::ID_MD_IMAGE => IconName::Image,
        c::ID_LOG_FOLLOW => IconName::Monitor,
        c::ID_CAPTURE_SCREEN | c::ID_CAPTURE_REGION => IconName::Camera,
        c::ID_THEME => IconName::Palette,
        c::ID_MD_BOLD => IconName::Bold,
        c::ID_MD_ITALIC => IconName::Italic,
        c::ID_MD_STRIKE => IconName::Strikethrough,
        c::ID_MD_H1 => IconName::Heading1,
        c::ID_MD_H2 => IconName::Heading2,
        c::ID_MD_H3 => IconName::Heading3,
        c::ID_MD_QUOTE => IconName::Quote,
        c::ID_MD_BULLET => IconName::List,
        c::ID_MD_NUMBERED => IconName::ListOrdered,
        c::ID_MD_TASK => IconName::SquareCheck,
        c::ID_MD_LINK => IconName::Link,
        c::ID_MD_TABLE => IconName::Table,
        c::ID_MD_RULE => IconName::Minus,
        _ => return None,
    })
}
