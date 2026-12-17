//! Validated, toolkit-independent snapshots from the bundled preview exporter.

use crate::{docx::EmbeddedImage, error::Error, textools::base64_decode};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Pdf,
    Docx,
    Png,
    Clipboard,
    Image,
}

impl Action {
    pub fn of(id: usize) -> Option<Self> {
        use crate::commands as c;
        match id {
            c::ID_PREVIEW_PDF => Some(Self::Pdf),
            c::ID_PREVIEW_DOCX => Some(Self::Docx),
            c::ID_PREVIEW_PNG => Some(Self::Png),
            c::ID_PREVIEW_COPY => Some(Self::Clipboard),
            c::ID_PREVIEW_COPY_IMAGE => Some(Self::Image),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Docx => "docx",
            Self::Png => "png",
            Self::Clipboard => "clipboard",
            Self::Image => "image",
        }
    }

    pub fn extension(self) -> Option<&'static str> {
        match self {
            Self::Pdf => Some("pdf"),
            Self::Docx => Some("docx"),
            Self::Png => Some("png"),
            Self::Clipboard | Self::Image => None,
        }
    }
}

/// Quote page payloads as JSON data, never executable interpolation.
pub fn quoted(text: &str) -> String {
    Value::String(text.into()).to_string()
}

pub fn request(id: u64, action: Action, source: &str) -> String {
    serde_json::json!({"id": id, "action": action.key(), "sources": super::image_sources(source)}).to_string()
}

/// Windows rich-clipboard envelope; offsets count UTF-8 bytes, not characters.
pub fn html_format(fragment: &str) -> String {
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

#[derive(Debug)]
pub struct Reply {
    pub id: u64,
    pub error: Option<String>,
    pub print_ready: bool,
    pub fragment: Option<String>,
    pub text: Option<String>,
    png: Option<String>,
    images: Vec<(String, String)>,
}

impl Reply {
    /// Validate the page response before any destination is touched.
    ///
    /// # Errors
    /// Rejects oversized or malformed snapshots and missing identifiers.
    pub fn parse(raw: &str) -> Result<Self, Error> {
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

    /// Decode the captured PNG.
    ///
    /// # Errors
    /// Rejects missing or invalid base64 data.
    pub fn png_bytes(&self) -> Result<Vec<u8>, Error> {
        base64_decode(self.png.as_deref().ok_or_else(|| missing("PNG"))?)
    }

    /// Decode embedded document pictures and diagrams.
    ///
    /// # Errors
    /// Rejects invalid base64 data.
    pub fn embedded_images(&self) -> Result<Vec<EmbeddedImage>, Error> {
        self.images.iter().map(|(source, png)| Ok(EmbeddedImage { source: source.clone(), png: base64_decode(png)? })).collect()
    }
}

fn string(value: &Value, field: &str) -> Result<Option<String>, Error> {
    match value.get(field) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(missing(field)),
    }
}

pub fn missing(field: &str) -> Error {
    Error::InvalidRequest(format!("The preview did not return valid {field}."))
}
