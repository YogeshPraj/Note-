//! Validation of snapshots returned by the preview, and the rich clipboard envelope.

use notepp_core::error::Error;
use notepp_core::textools::base64_decode;
use serde_json::Value;

#[derive(Debug)]
pub(super) struct Reply {
    pub id: u64,
    pub error: Option<String>,
    pub print_ready: bool,
    fragment: Option<String>,
    text: Option<String>,
    png: Option<String>,
    images: Vec<(String, String)>,
}

impl Reply {
    pub(super) fn parse(raw: &str) -> Result<Self, Error> {
        if raw.len() > 384_000_000 {
            return Err(Error::InvalidRequest("The preview snapshot exceeds the export size limit.".into()));
        }
        let value: Value = serde_json::from_str(raw).map_err(|e| Error::Json(e.to_string()))?;
        let mut images = Vec::new();
        if let Some(items) = value.get("images") {
            for image in items.as_array().ok_or_else(|| missing("images"))? {
                let source = image["source"].as_str().ok_or_else(|| missing("image source"))?;
                let png = image["png"].as_str().ok_or_else(|| missing("image PNG"))?;
                images.push((source.to_string(), png.to_string()));
            }
        }
        Ok(Self {
            id: value["id"].as_u64().ok_or_else(|| missing("request id"))?,
            error: string(&value, "error")?,
            print_ready: match value.get("printReady") {
                None => false,
                Some(Value::Bool(ready)) => *ready,
                Some(_) => return Err(missing("print readiness")),
            },
            fragment: string(&value, "fragment")?,
            text: string(&value, "text")?,
            png: string(&value, "png")?,
            images,
        })
    }

    pub(super) fn png_bytes(&self) -> Result<Vec<u8>, Error> {
        base64_decode(self.png.as_deref().ok_or_else(|| missing("PNG"))?)
    }

    pub(super) fn embedded_images(&self) -> Result<Vec<notepp_core::docx::EmbeddedImage>, Error> {
        self.images.iter().map(|(source, png)| Ok(notepp_core::docx::EmbeddedImage { source: source.clone(), png: base64_decode(png)? })).collect()
    }
}

fn string(value: &Value, field: &str) -> Result<Option<String>, Error> {
    match value.get(field) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(missing(field)),
    }
}

pub(super) fn missing(field: &str) -> Error {
    Error::InvalidRequest(format!("The preview did not return valid {field}."))
}

pub(super) fn copy_html(owner: isize, reply: &Reply) -> Result<(), Error> {
    let html = reply.fragment.as_deref().ok_or_else(|| missing("HTML fragment"))?;
    let text = reply.text.as_deref().ok_or_else(|| missing("clipboard text"))?;
    let payload = html_format(html);
    if crate::platform::current().set_clipboard_format(owner, "HTML Format", payload.as_bytes(), text) {
        Ok(())
    } else {
        Err(Error::Request("Cannot copy formatted content: the clipboard is busy or HTML clipboard formats are unavailable.".into()))
    }
}

fn html_format(fragment: &str) -> String {
    let header =
        |start, end, fs, fe| format!("Version:1.0\r\nStartHTML:{start:010}\r\nEndHTML:{end:010}\r\nStartFragment:{fs:010}\r\nEndFragment:{fe:010}\r\n");
    let prefix = "<html><body><!--StartFragment-->";
    let suffix = "<!--EndFragment--></body></html>";
    let start = header(0, 0, 0, 0).len();
    let fs = start + prefix.len();
    let fe = fs + fragment.len();
    let end = fe + suffix.len();
    format!("{}{prefix}{fragment}{suffix}", header(start, end, fs, fe))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rich_clipboard_offsets_count_utf8_bytes() {
        let fragment = "<h1>caf\u{e9}</h1><p>text</p>";
        assert_eq!(notepp_core::textools::html_fragment(html_format(fragment).as_bytes()), fragment);
    }

    #[test]
    fn malformed_snapshots_are_errors() {
        assert!(Reply::parse(r#"{"id":1,"images":[{"png":"AA=="}]}"#).is_err());
        assert!(Reply::parse(r#"{"id":1,"png":42}"#).is_err());
        assert!(Reply::parse(r#"{"html":"ok"}"#).is_err());
        let reply = Reply::parse(r#"{"id":1,"png":"not base64!"}"#).unwrap();
        assert!(reply.png_bytes().is_err());
    }
}
