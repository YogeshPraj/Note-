//! Named, bounded local resources only; no document path is a protocol capability.
use std::{
    io::{self, Read as _},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
use wry::http::{
    HeaderValue, Request, Response, StatusCode, Uri,
    header::{CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS},
};

const MAX_RESOURCE: u64 = 16 * 1024 * 1024;
const WHITEBOARD_DIR: &str = "whiteboard";

#[derive(Debug)]
pub(crate) struct Permit(Arc<AtomicUsize>);

impl Permit {
    pub(crate) fn acquire(active: Arc<AtomicUsize>) -> io::Result<Self> {
        active
            .try_update(Ordering::AcqRel, Ordering::Acquire, |count| (count < 8).then_some(count + 1))
            .map_err(|_| io::Error::new(io::ErrorKind::WouldBlock, "Webview resource request limit reached."))?;
        Ok(Self(active))
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Packaged builds read the verified `assets` folder beside the executable; development builds read the source tree.
pub(crate) fn asset_root() -> io::Result<PathBuf> {
    let development = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("assets");
    super::super::distribution::asset_root(&std::env::current_exe()?, &development).map_err(io::Error::other)
}

pub(crate) fn busy(error: &io::Error) -> Response<Vec<u8>> {
    eprintln!("{error}");
    let mut response = Response::new(error.to_string().into_bytes());
    *response.status_mut() = StatusCode::SERVICE_UNAVAILABLE;
    response
}

/// The pages this host can show. Each has its own page path and its own resource allowlist.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Surface {
    Preview,
    Image,
    Whiteboard,
}

impl Surface {
    pub(crate) const fn page(self) -> &'static str {
        match self {
            Self::Preview => "/preview.html",
            Self::Image => "/image.html",
            Self::Whiteboard => "/whiteboard.html",
        }
    }

    pub(crate) fn url(self) -> String {
        format!("notepp://localhost{}", self.page())
    }
}

pub(crate) fn surface_uri(surface: Surface, uri: &Uri) -> bool {
    trusted(uri) && uri.path() == surface.page() && uri.query().is_none()
}

pub(crate) fn surface_url(surface: Surface, url: &str) -> bool {
    url.split('#').next().and_then(|url| url.parse::<Uri>().ok()).is_some_and(|uri| surface_uri(surface, &uri))
}

fn trusted(uri: &Uri) -> bool {
    matches!(
        (uri.scheme_str(), uri.authority().map(wry::http::uri::Authority::as_str)),
        (Some("notepp"), Some("localhost")) | (Some("http" | "https"), Some("notepp.localhost"))
    )
}

pub(crate) fn serve_surface(surface: Surface, root: &Path, request: &Request<Vec<u8>>, remote_images: bool) -> Response<Vec<u8>> {
    let result = resource(surface, root, request, remote_images);
    let (status, mime, body) = match result {
        Ok((mime, bytes)) => (StatusCode::OK, mime, bytes),
        Err(error) => {
            eprintln!("Webview resource rejected: {error}");
            (StatusCode::NOT_FOUND, "text/plain", error.to_string().into_bytes())
        }
    };
    let mut response = Response::new(body);
    *response.status_mut() = status;
    response.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static(mime));
    response.headers_mut().insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    response
}

struct Named {
    dir: &'static str,
    name: String,
    mime: &'static str,
    // The export script posts through the enveloping bridge, never through raw IPC.
    envelope: bool,
}

fn plain(dir: &'static str, name: &str, mime: &'static str) -> Named {
    Named { dir, name: name.to_owned(), mime, envelope: false }
}

fn preview_named(path: &str) -> Option<Named> {
    match path {
        "/mermaid.min.js" => Some(plain("", "mermaid.min.js", "text/javascript")),
        "/jsoneditor.min.js" => Some(plain("", "jsoneditor.min.js", "text/javascript")),
        "/json5.min.js" => Some(plain("", "json5.min.js", "text/javascript")),
        "/highlight.min.js" => Some(plain("", "highlight.min.js", "text/javascript")),
        "/katex.min.js" => Some(plain("", "katex.min.js", "text/javascript")),
        "/html2canvas.min.js" => Some(plain("", "html2canvas.min.js", "text/javascript")),
        "/jsoneditor.min.css" => Some(plain("", "jsoneditor.min.css", "text/css")),
        "/img/jsoneditor-icons.svg" => Some(plain("", "jsoneditor-icons.svg", "image/svg+xml")),
        "/preview-export.js" => Some(Named { dir: "", name: "preview-export.js".into(), mime: "text/javascript", envelope: true }),
        _ => None,
    }
}

fn whiteboard_named(path: &str) -> Option<Named> {
    match path {
        "/whiteboard.bundle.js" => Some(plain(WHITEBOARD_DIR, "whiteboard.bundle.js", "text/javascript")),
        "/whiteboard.bundle.css" => Some(plain(WHITEBOARD_DIR, "whiteboard.bundle.css", "text/css")),
        _ => font_name(path).map(|name| plain(WHITEBOARD_DIR, &name, "font/woff2")),
    }
}

/// A bundled font by exact directory shape and file-name alphabet; no escapes, dots-first names or extra depth.
fn font_name(path: &str) -> Option<String> {
    let (depth, rest) =
        path.strip_prefix("/excalidraw-fonts/").map(|rest| (2, rest)).or_else(|| path.strip_prefix("/whiteboard-assets/").map(|rest| (1, rest)))?;
    let parts: Vec<&str> = rest.split('/').collect();
    let safe = |part: &&str| !part.is_empty() && !part.starts_with('.') && part.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    if parts.len() != depth || !parts.iter().all(safe) || !Path::new(rest).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("woff2")) {
        return None;
    }
    Some(path.trim_start_matches('/').to_owned())
}

fn resource(surface: Surface, root: &Path, request: &Request<Vec<u8>>, remote_images: bool) -> io::Result<(&'static str, Vec<u8>)> {
    if request.method() != "GET" || !trusted(request.uri()) || request.uri().query().is_some() {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "Untrusted resource request."));
    }
    let path = request.uri().path();
    if path == surface.page() {
        return generated(surface, root, remote_images).map(|page| ("text/html; charset=utf-8", page.into_bytes()));
    }
    let named = match surface {
        Surface::Preview => preview_named(path),
        Surface::Whiteboard => whiteboard_named(path),
        Surface::Image => None,
    };
    let named = named.ok_or_else(|| io::Error::new(io::ErrorKind::PermissionDenied, "Unknown local resource."))?;
    let mut bytes = read_named(&if named.dir.is_empty() { root.to_path_buf() } else { root.join(named.dir) }, &named.name)?;
    if named.envelope {
        let text = String::from_utf8(bytes).map_err(io::Error::other)?;
        bytes = text.replace("root.ipc.postMessage(", "root.noteppPost(").into_bytes();
    }
    Ok((named.mime, bytes))
}

fn read_named(root: &Path, name: &str) -> io::Result<Vec<u8>> {
    let root = root.canonicalize()?;
    let path = root.join(name).canonicalize()?;
    if !path.starts_with(&root) {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "Resource escapes the asset directory."));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)?.take(MAX_RESOURCE + 1).read_to_end(&mut bytes)?;
    if u64::try_from(bytes.len()).map_err(io::Error::other)? > MAX_RESOURCE {
        return Err(io::Error::other("Webview resource exceeds the 16 MiB limit."));
    }
    Ok(bytes)
}

fn generated(surface: Surface, root: &Path, remote_images: bool) -> io::Result<String> {
    match surface {
        Surface::Preview => Ok(preview_page(remote_images)),
        Surface::Image => Ok(image_page()),
        Surface::Whiteboard => {
            let html = read_named(&root.join(WHITEBOARD_DIR), "whiteboard.html")?;
            Ok(whiteboard_page(&String::from_utf8(html).map_err(io::Error::other)?))
        }
    }
}

/// Every page posts through this envelope; the shell rejects any message whose binding is not the current one.
const BRIDGE: &str = r"<script>
window.noteppPost = function(body) {
  window.ipc.postMessage(JSON.stringify({binding:window.noteppBinding || null, body:body}));
};
window.addEventListener('error', function(e) { window.noteppPost('error:' + e.message); });
window.addEventListener('unhandledrejection', function(e) { window.noteppPost('error:' + String(e.reason)); });
</script>";

/// Forwards the retained whiteboard engine's own protocol messages, its clicks and the window's tab and menu keys.
const BOARD_BRIDGE: &str = r"<script>
window.addEventListener('message', function(e) {
  var d = e.data;
  if (e.source === window && d && typeof d === 'object' && ['wb-ready', 'wb-state', 'wb-data', 'wb-save-request', 'wb-agent-done'].indexOf(d.type) >= 0) {
    window.noteppPost(JSON.stringify(d));
  }
});
window.addEventListener('pointerdown', function() { window.noteppPost(JSON.stringify({type: 'wb-focus'})); }, true);
window.addEventListener('keydown', function(e) {
  if (e.key === 'Tab' && e.ctrlKey && !e.altKey) {
    e.preventDefault(); e.stopPropagation();
    window.noteppPost(JSON.stringify({type: 'wb-tab', delta: e.shiftKey ? -1 : 1}));
  } else if ((e.altKey && !e.ctrlKey && /^[a-z0-9]$/i.test(e.key)) || (e.key === 'F10' && !e.altKey && !e.ctrlKey && !e.shiftKey)) {
    e.preventDefault(); e.stopPropagation();
    window.noteppPost(JSON.stringify({type: 'wb-menu', key: e.key === 'F10' ? '' : e.key}));
  }
}, true);
</script>";

const BOARD_POLICY: &str = "default-src 'self'; script-src 'self' 'unsafe-inline' 'unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; \
font-src 'self' data:; connect-src 'self' data: blob:; worker-src 'self' blob:; object-src 'none'; frame-src 'none'; base-uri 'none'; form-action 'none';";

fn image_page() -> String {
    include_str!("../../../../../assets/imageeditor.html")
        .replacen("/*image-agent*/", include_str!("../../../../../assets/imageagent.js"), 1)
        .replace("window.ipc.postMessage(m)", "window.noteppPost(m)")
        .replacen("</head>", &format!("{BRIDGE}</head>"), 1)
}

fn whiteboard_page(html: &str) -> String {
    html.replacen("default-src * 'unsafe-inline' 'unsafe-eval' data: blob:;", BOARD_POLICY, 1).replacen(
        "<script src=\"./whiteboard.bundle.js\">",
        &format!("{BRIDGE}{BOARD_BRIDGE}<script src=\"./whiteboard.bundle.js\">"),
        1,
    )
}

fn preview_page(remote_images: bool) -> String {
    let page = include_str!("../../../../../assets/preview.html")
        .replacen("script-src 'unsafe-inline';", "script-src 'self' 'unsafe-inline';", 1)
        .replacen("style-src 'unsafe-inline';", "style-src 'self' 'unsafe-inline';", 1)
        .replace("sandbox=\"allow-scripts\"", "sandbox=\"\"")
        .replace("window.ipc.postMessage(m)", "window.noteppPost(m)");
    let images = if remote_images { "img-src 'self' data: https: http:;" } else { "img-src 'self' data:;" };
    let page = page.replacen("img-src data: https: http:;", images, 1);
    page.replacen("</head>", &format!("{BRIDGE}</head>"), 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exact_native_and_wry_mapped_page_origins_can_send_messages() {
        for url in ["notepp://localhost/preview.html", "http://notepp.localhost/preview.html", "https://notepp.localhost/preview.html#heading"] {
            assert!(surface_url(Surface::Preview, url), "{url}");
        }
        for url in [
            "file:///preview.html",
            "https://notepp.localhost.evil/preview.html",
            "http://notepp.localhost:81/preview.html",
            "about:srcdoc",
            "notepp://localhost/preview.html?x=1",
        ] {
            assert!(!surface_url(Surface::Preview, url), "{url}");
        }
    }

    #[test]
    fn unknown_paths_encoded_traversal_and_writes_never_read_files() {
        for path in ["/../Cargo.toml", "/%2e%2e/Cargo.toml", "/private.md", "/preview.html?path=private.md"] {
            let request = Request::builder().uri(format!("notepp://localhost{path}")).body(Vec::new()).unwrap();
            assert_ne!(serve_surface(Surface::Preview, Path::new("nonexistent"), &request, false).status(), StatusCode::OK);
        }
        let request = Request::builder().method("POST").uri("notepp://localhost/preview.html").body(Vec::new()).unwrap();
        assert_ne!(serve_surface(Surface::Preview, Path::new("nonexistent"), &request, false).status(), StatusCode::OK);
    }

    #[test]
    fn preview_preserves_existing_engine_but_sandboxes_html_and_remote_images() {
        let page = preview_page(false);
        assert!(page.contains("window.np ="));
        assert!(page.contains("img-src 'self' data:;"));
        assert!(page.contains("sandbox=\"\""));
        assert!(!page.contains("sandbox=\"allow-scripts\""));
        assert!(preview_page(true).contains("img-src 'self' data: https: http:;"));
    }

    #[test]
    fn each_surface_trusts_only_its_own_page_and_resources() {
        assert!(surface_url(Surface::Image, "notepp://localhost/image.html"));
        assert!(surface_url(Surface::Whiteboard, "http://notepp.localhost/whiteboard.html"));
        assert!(!surface_url(Surface::Image, "notepp://localhost/preview.html"));
        assert!(!surface_url(Surface::Whiteboard, "notepp://localhost/image.html"));
        assert!(!surface_url(Surface::Preview, "notepp://localhost/whiteboard.html"));
        for path in ["/preview-export.js", "/html2canvas.min.js", "/mermaid.min.js"] {
            assert!(preview_named(path).is_some() && whiteboard_named(path).is_none(), "{path}");
        }
        let request = Request::builder().uri("notepp://localhost/mermaid.min.js").body(Vec::new()).unwrap();
        assert_ne!(serve_surface(Surface::Image, Path::new("."), &request, false).status(), StatusCode::OK);
    }

    #[test]
    fn whiteboard_fonts_are_exact_shapes_without_escapes_or_traversal() {
        assert_eq!(font_name("/excalidraw-fonts/Virgil/Virgil-Regular.woff2").as_deref(), Some("excalidraw-fonts/Virgil/Virgil-Regular.woff2"));
        assert!(font_name("/whiteboard-assets/Assistant-Bold-ZDZZ6JHA.woff2").is_some());
        for path in [
            "/excalidraw-fonts/../x.woff2",
            "/excalidraw-fonts/a/b/c.woff2",
            "/excalidraw-fonts/a.woff2",
            "/excalidraw-fonts/a/%2e%2e.woff2",
            "/excalidraw-fonts/a/.hidden.woff2",
            "/excalidraw-fonts/a/b.txt",
            "/whiteboard-assets/a/b.woff2",
            "/whiteboard-assets/a\\b.woff2",
        ] {
            assert!(font_name(path).is_none(), "{path}");
        }
    }

    #[test]
    fn media_pages_post_through_the_envelope_and_the_board_loses_its_open_policy() {
        let image = image_page();
        assert!(image.contains("window.noteppPost(m)") && !image.contains("window.ipc.postMessage(m)"));
        assert!(image.find("window.noteppPost = ").unwrap_or(usize::MAX) < image.find("window.np = {").unwrap_or(0));
        let board =
            whiteboard_page("<meta content=\"default-src * 'unsafe-inline' 'unsafe-eval' data: blob:;\"><script src=\"./whiteboard.bundle.js\"></script>");
        assert!(!board.contains("default-src *") && board.contains("connect-src 'self'"));
        assert!(board.find("wb-focus").unwrap_or(usize::MAX) < board.find("whiteboard.bundle.js").unwrap_or(0));
    }

    #[test]
    fn export_script_is_rewritten_to_the_enveloping_bridge() {
        let root = std::env::temp_dir().join(format!("notepp-webview-export-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("preview-export.js"), "root.ipc.postMessage('x');").unwrap();
        let request = Request::builder().uri("notepp://localhost/preview-export.js").body(Vec::new()).unwrap();
        let response = serve_surface(Surface::Preview, &root, &request, false);
        assert_eq!(response.body().as_slice(), b"root.noteppPost('x');");
        std::fs::remove_file(root.join("preview-export.js")).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn resource_admission_is_bounded_and_released_when_work_finishes() {
        let active = Arc::new(AtomicUsize::new(0));
        let mut permits = (0..8).map(|_| Permit::acquire(active.clone()).unwrap()).collect::<Vec<_>>();
        assert_eq!(Permit::acquire(active.clone()).unwrap_err().kind(), io::ErrorKind::WouldBlock);
        permits.pop();
        assert!(Permit::acquire(active).is_ok());
    }

    #[test]
    fn named_assets_still_refuse_oversized_files() {
        let root = std::env::temp_dir().join(format!("notepp-webview-size-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let path = root.join("highlight.min.js");
        std::fs::File::create(&path).unwrap().set_len(MAX_RESOURCE + 1).unwrap();
        let request = Request::builder().uri("notepp://localhost/highlight.min.js").body(Vec::new()).unwrap();
        assert_ne!(serve_surface(Surface::Preview, &root, &request, false).status(), StatusCode::OK);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
