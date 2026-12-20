//! Where a packaged build finds its resources and keeps its profile; the layout is written by `scripts\package-gpui.ps1`.
//!
//! A package is recognised by `assets\distribution.json` beside the executable. Any other build is a development build and
//! keeps using the repository assets and the review profile.
use std::{
    ffi::OsString,
    fmt, io,
    path::{Path, PathBuf},
};

/// Folder beside the executable that holds every web resource.
pub(crate) const ASSET_DIR: &str = "assets";
/// Marker written by the packaging script; its presence selects the packaged layout.
pub(crate) const MARKER: &str = "distribution.json";
/// Profile folder name, distinct from the shipping application's.
pub(crate) const PROFILE_DIR: &str = "NotePP-GPUI";
/// Files without which a packaged build must refuse to start the web surfaces.
pub(crate) const REQUIRED: &[&str] = &[
    "preview.html",
    "preview-export.js",
    "mermaid.min.js",
    "jsoneditor.min.js",
    "jsoneditor.min.css",
    "json5.min.js",
    "highlight.min.js",
    "katex.min.js",
    "html2canvas.min.js",
    "jsoneditor-icons.svg",
    "imageeditor.html",
    "imageagent.js",
    "whiteboard/whiteboard.html",
    "whiteboard/whiteboard.bundle.js",
    "whiteboard/whiteboard.bundle.css",
];

#[derive(Debug)]
pub(crate) enum DistributionError {
    /// The executable path has no parent folder.
    NoExecutableFolder(PathBuf),
    /// A packaged build lacks one of its required resources.
    MissingResource {
        root: PathBuf,
        name: &'static str,
    },
    /// No per-user data folder can be derived from the environment.
    NoProfileBase,
    Io(io::Error),
}

impl fmt::Display for DistributionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoExecutableFolder(path) => write!(f, "The executable {} has no parent folder.", path.display()),
            Self::MissingResource { root, name } => write!(f, "The package is incomplete: {name} is missing from {}.", root.display()),
            Self::NoProfileBase => f.write_str("No per-user data folder is available for the packaged profile."),
            Self::Io(error) => write!(f, "Cannot inspect the package: {error}"),
        }
    }
}

impl std::error::Error for DistributionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for DistributionError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// The resource root for the running executable: the sibling `assets` folder of a package, else `development`.
///
/// # Errors
/// Fails when the executable has no parent folder, or a sibling `assets` folder lacks the marker or a required resource.
pub(crate) fn asset_root(exe: &Path, development: &Path) -> Result<PathBuf, DistributionError> {
    let folder = exe.parent().ok_or_else(|| DistributionError::NoExecutableFolder(exe.to_path_buf()))?;
    let packaged = folder.join(ASSET_DIR);
    if !packaged.exists() {
        return Ok(development.to_path_buf());
    }
    // A sibling `assets` folder means a package: never fall back to developer paths when it is incomplete.
    for name in std::iter::once(&MARKER).chain(REQUIRED) {
        if !packaged.join(name).is_file() {
            return Err(DistributionError::MissingResource { root: packaged, name });
        }
    }
    Ok(packaged)
}

/// The per-user profile of a packaged build, from the environment values of the platform.
///
/// # Errors
/// Fails when neither a local application data folder nor a home folder is known.
pub(crate) fn packaged_profile(
    local_app_data: Option<OsString>,
    xdg_data_home: Option<OsString>,
    home: Option<OsString>,
) -> Result<PathBuf, DistributionError> {
    let nonempty = |value: Option<OsString>| value.filter(|value| !value.is_empty()).map(PathBuf::from);
    if cfg!(windows) {
        return nonempty(local_app_data).map(|base| base.join(PROFILE_DIR)).ok_or(DistributionError::NoProfileBase);
    }
    let base = nonempty(xdg_data_home).or_else(|| nonempty(home).map(|home| home.join(".local").join("share")));
    base.map(|base| base.join(PROFILE_DIR)).ok_or(DistributionError::NoProfileBase)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        sync::atomic::{AtomicUsize, Ordering},
    };

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    /// A unique directory under the system temp folder, removed (and any failure reported) when dropped.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> io::Result<Self> {
            let path = std::env::temp_dir().join(format!("notepp-gpui-dist-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            fs::create_dir(&path)?;
            Ok(Self(path))
        }

        fn exe(&self) -> PathBuf {
            self.0.join("notepp-gpui.exe")
        }

        fn write(&self, relative: &str) -> io::Result<()> {
            let path = self.0.join(ASSET_DIR).join(relative);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(path, "x")
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            if let Err(error) = fs::remove_dir_all(&self.0) {
                eprintln!("Cannot remove {}: {error}", self.0.display());
            }
        }
    }

    #[test]
    fn no_sibling_assets_is_a_development_build() -> io::Result<()> {
        let dir = Scratch::new()?;
        let development = Path::new("repo-assets");
        assert!(matches!(asset_root(&dir.exe(), development), Ok(root) if root == development));
        Ok(())
    }

    #[test]
    fn sibling_assets_without_marker_are_refused() -> io::Result<()> {
        let dir = Scratch::new()?;
        dir.write("preview.html")?;
        assert!(matches!(asset_root(&dir.exe(), Path::new("repo-assets")), Err(DistributionError::MissingResource { name: MARKER, .. })));
        Ok(())
    }

    #[test]
    fn marker_with_a_missing_resource_is_refused() -> io::Result<()> {
        let dir = Scratch::new()?;
        dir.write(MARKER)?;
        for name in &REQUIRED[1..] {
            dir.write(name)?;
        }
        assert!(matches!(asset_root(&dir.exe(), Path::new("repo-assets")), Err(DistributionError::MissingResource { name, .. }) if name == REQUIRED[0]));
        Ok(())
    }

    #[test]
    fn complete_package_resolves_to_its_assets() -> io::Result<()> {
        let dir = Scratch::new()?;
        dir.write(MARKER)?;
        for name in REQUIRED {
            dir.write(name)?;
        }
        assert!(matches!(asset_root(&dir.exe(), Path::new("repo-assets")), Ok(root) if root == dir.0.join(ASSET_DIR)));
        Ok(())
    }

    #[test]
    fn profile_is_the_exact_isolated_path() {
        let local = Some(OsString::from("base"));
        let expected = if cfg!(windows) { Path::new("base").join(PROFILE_DIR) } else { Path::new("data").join(PROFILE_DIR) };
        let got = packaged_profile(local, Some(OsString::from("data")), Some(OsString::from("home")));
        assert!(matches!(got, Ok(path) if path == expected));
        assert!(matches!(packaged_profile(None, None, None), Err(DistributionError::NoProfileBase)));
    }
}
