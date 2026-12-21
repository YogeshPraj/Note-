//! Which invisible characters are shown.

/// Which invisible characters are drawn.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Symbols {
    pub whitespace: bool,
    pub control: bool,
    pub eol: bool,
}
