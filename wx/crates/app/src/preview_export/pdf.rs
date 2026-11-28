//! Self-contained HTML to selectable-text PDF, through an installed browser in headless mode.

use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use crate::widgets::progress::Progress;
use notepp_core::error::Error;

pub(super) fn render(html: &str, progress: &Progress) -> Result<Vec<u8>, Error> {
    let mut browser =
        crate::platform::headless::browser().ok_or_else(|| Error::Request("PDF export needs an installed Edge, Chrome or Chromium browser.".into()))?;
    let suffix = notepp_core::mcp::access::random_hex::<16>()?;
    let directory = std::env::temp_dir().join(format!("notepp-export-{suffix}"));
    std::fs::create_dir(&directory).map_err(|e| io(&e))?;
    let result = print(&mut browser, html, &directory, progress);
    let cleaned = std::fs::remove_dir_all(&directory).map_err(|e| Error::Io(format!("Cannot remove temporary PDF files at {}: {e}", directory.display())));
    match (result, cleaned) {
        (result, Ok(())) => result,
        (Ok(_), Err(e)) => Err(e),
        (Err(original), Err(cleanup)) => Err(Error::Io(format!("{original}\n{cleanup}"))),
    }
}

fn print(browser: &mut std::process::Command, html: &str, directory: &Path, progress: &Progress) -> Result<Vec<u8>, Error> {
    let input = directory.join("document.html");
    let output = directory.join("document.pdf");
    let html = html.replacen(
        "<head>",
        "<head><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src data:; style-src 'unsafe-inline'; font-src data:;\">",
        1,
    );
    std::fs::write(&input, html).map_err(|e| io(&e))?;
    let diagnostics = std::fs::File::create(directory.join("renderer.log")).map_err(|e| io(&e))?;
    browser.args([
        "--headless",
        "--disable-gpu",
        "--no-first-run",
        "--no-default-browser-check",
        "--disable-extensions",
        "--disable-sync",
        "--disable-background-networking",
        "--disable-component-update",
        "--disable-breakpad",
        "--disable-crash-reporter",
        "--disable-domain-reliability",
        "--no-pdf-header-footer",
    ]);
    browser.arg(format!("--user-data-dir={}", directory.join("profile").display()));
    browser.arg(format!("--print-to-pdf={}", output.display()));
    browser.arg(file_url(&input));
    browser.stdout(Stdio::null()).stderr(diagnostics);
    let mut child = browser.spawn().map_err(|e| io(&e))?;
    let started = Instant::now();
    loop {
        if progress.cancelled() || started.elapsed() > Duration::from_secs(60) {
            child.kill().map_err(|e| io(&e))?;
            child.wait().map_err(|e| io(&e))?;
            return Err(if progress.cancelled() { Error::Cancelled } else { Error::Timeout(60) });
        }
        if let Some(status) = child.try_wait().map_err(|e| io(&e))? {
            if !status.success() {
                return Err(Error::Request(format!("The PDF renderer failed ({status}).")));
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let bytes = std::fs::read(output).map_err(|e| io(&e))?;
    if !bytes.starts_with(b"%PDF-") {
        return Err(Error::Corrupt("The renderer did not produce a PDF.".into()));
    }
    Ok(bytes)
}

fn file_url(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let mut encoded = String::new();
    for byte in text.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(*byte, b'/' | b':' | b'-' | b'_' | b'.') {
            encoded.push(char::from(*byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    format!("file:///{}", encoded.trim_start_matches('/'))
}

fn io(error: &std::io::Error) -> Error {
    Error::Io(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_file_urls_escape_path_characters() {
        assert_eq!(file_url(Path::new(r"C:\temp\a #b.html")), "file:///C:/temp/a%20%23b.html");
    }

    #[test]
    #[ignore = "requires an installed Chromium browser and NOTEPP_TEST_PDF_PATH"]
    fn selectable_document_pdf() {
        let html = std::env::var_os("NOTEPP_TEST_PDF_HTML").map_or_else(
            || "<!doctype html><html><head><meta charset=\"utf-8\"></head><body><h1>Selectable heading</h1><p>Editable export text</p><p>FULL DOCUMENT END</p></body></html>".to_string(),
            |path| std::fs::read_to_string(path).expect("read preview snapshot"),
        );
        let bytes = render(&html, &Progress::default()).expect("PDF rendered");
        let path = std::env::var_os("NOTEPP_TEST_PDF_PATH").expect("explicit test output path");
        std::fs::write(path, bytes).expect("write test PDF");
    }
}
