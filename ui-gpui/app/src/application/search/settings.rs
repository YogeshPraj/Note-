//! The options shared by the Find panel and the commands that reuse them (Find Next, F3, Find in Files).
use notepp_core::search::Opts;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Mode {
    #[default]
    Find,
    Replace,
    InFiles,
    Mark,
    Incremental,
}

impl Mode {
    pub(crate) const ALL: [Self; 5] = [Self::Find, Self::Replace, Self::InFiles, Self::Mark, Self::Incremental];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Find => "Find",
            Self::Replace => "Replace",
            Self::InFiles => "Find in Files",
            Self::Mark => "Mark",
            Self::Incremental => "Incremental",
        }
    }
}

/// Everything the panel controls, read as one consistent snapshot. Each flag is one of the panel's checkboxes.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Settings {
    pub opts: Opts,
    /// Enter and the Find button search backwards.
    pub backward: bool,
    pub directory: String,
    pub filters: String,
    pub recursive: bool,
    pub hidden: bool,
    /// Find, Replace and Mark work on the selected tab only; off, they cover every open document tab.
    pub current_tab: bool,
    /// Find in Files: the folder follows the selected document's folder.
    pub follow: bool,
    /// Mark: also bookmark each marked line.
    pub bookmark: bool,
    /// Mark: clear earlier marks before each Mark All; off, marks add up until Clear Marks.
    pub purge: bool,
    /// Incremental: highlight every match as you type.
    pub highlight_all: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            opts: Opts { wrap: true, ..Opts::default() },
            backward: false,
            directory: String::new(),
            filters: "*.*".into(),
            recursive: true,
            hidden: false,
            current_tab: true,
            follow: false,
            bookmark: false,
            purge: false,
            highlight_all: false,
        }
    }
}

impl Settings {
    pub(crate) fn root(&self) -> PathBuf {
        PathBuf::from(self.directory.trim())
    }

    /// Options for a one-off token search (Select and Find, Volatile): keeps only the case choice.
    pub(crate) fn token(&self, token: String) -> Opts {
        Opts { find: token, match_case: self.opts.match_case, wrap: true, ..Opts::default() }
    }
}
