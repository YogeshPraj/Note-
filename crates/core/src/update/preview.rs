//! Preview builds (Help > Developer Options): the GPUI app's releases in the private preview repository, read with the
//! user's GitHub sign-in and signed with the preview key. Installing one replaces this app (a hand-over to another
//! program), so the newest preview is offered whatever its version.

use super::{Channel, Error, Release, Source};

const API: &str = "https://api.github.com/repos/YogeshPraj/Note-preview/releases?per_page=30";
pub(super) const SOURCE: Source = Source {
    asset: "NotePP-GPUI-windows-x64.zip",
    // Assets of a private repository come through the API (with the token), not the browser download address.
    prefix: "https://api.github.com/repos/YogeshPraj/Note-preview/releases/assets/",
    field: "url",
    channel: Channel::Preview,
};
/// The program in a preview archive.
pub(super) const EXE: &str = "notepp-gpui.exe";
/// The public half of the preview signing key (the preview repository's `UPDATE_SIGNING_KEY`).
pub(super) const KEY: [u8; 32] = [
    0x71, 0x2c, 0x17, 0xab, 0x20, 0x25, 0x63, 0x23, 0x24, 0x5f, 0xb1, 0x0d, 0xe3, 0xe9, 0xb3, 0x07, 0xeb, 0xee, 0xd9, 0xe8, 0x98, 0xcf, 0xd0, 0x3a, 0xed, 0xab,
    0x4d, 0xe1, 0xe9, 0x1f, 0xae, 0x41,
];

/// The GitHub token that can read the preview repository: `NOTEPP_UPDATE_TOKEN`, else the GitHub CLI's sign-in. The
/// app never stores it.
pub(super) fn token() -> Result<String, Error> {
    let set = std::env::var("NOTEPP_UPDATE_TOKEN").ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    let token = set.or_else(|| {
        let mut gh = std::process::Command::new("gh");
        gh.args(["auth", "token"]).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            gh.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let out = gh.output().ok().filter(|o| o.status.success())?;
        Some(String::from_utf8(out.stdout).ok()?.trim().to_string()).filter(|t| !t.is_empty())
    });
    token.ok_or(Error::UpdateNeedsSignIn)
}

/// A GET for the preview repository. ureq drops `Authorization` on redirects, so the token never reaches the storage
/// host GitHub sends a download to.
pub(super) fn get(agent: &ureq::Agent, url: &str, accept: &str, token: &str) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    agent.get(url).header("Accept", accept).header("User-Agent", "NotePP-native-updater").header("Authorization", format!("Bearer {token}")).call()
}

/// The newest complete preview release.
///
/// # Errors
/// No sign-in, the network, or GitHub's answer.
pub(super) fn check() -> Result<Option<Release>, Error> {
    let token = token()?;
    let mut res = get(&super::agent(), API, "application/vnd.github+json", &token).map_err(|e| Error::GithubUnreachable(e.to_string()))?;
    let body = res.body_mut().read_to_string().map_err(|e| Error::GithubRead(e.to_string()))?;
    super::pick(&body, None, &SOURCE)
}
