//! Strictly typed snapshots returned by the preview exporter page.
use notepp_core::{docx::EmbeddedImage, textools::base64_decode};
use serde::Deserialize;
use std::io;

/// The small, cheap-to-parse part of a reply; large payload fields are skipped.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Header {
    pub id: u64,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub print_ready: bool,
    #[serde(default)]
    pub finished: bool,
    #[serde(default)]
    pub cancelled: bool,
}

impl Header {
    /// # Errors
    /// The body is not a JSON object with a numeric request id and correctly typed status fields.
    pub(crate) fn parse(raw: &str) -> io::Result<Self> {
        serde_json::from_str(raw).map_err(|error| invalid("header", &error))
    }
}

#[derive(Debug, Deserialize)]
struct Image {
    source: String,
    png: String,
}

/// A complete snapshot; PNG payloads stay base64 until a worker decodes them.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Reply {
    fragment: Option<String>,
    text: Option<String>,
    png: Option<String>,
    images: Vec<Image>,
}

impl Reply {
    /// # Errors
    /// Any payload field has the wrong type or an image lacks its source or PNG.
    pub(crate) fn parse(raw: &str) -> io::Result<Self> {
        serde_json::from_str(raw).map_err(|error| invalid("snapshot", &error))
    }

    /// # Errors
    /// The capture carried no HTML fragment.
    pub(crate) fn fragment(&self) -> io::Result<&str> {
        self.fragment.as_deref().ok_or_else(|| missing("HTML fragment"))
    }

    /// # Errors
    /// The capture carried no plain text.
    pub(crate) fn text(&self) -> io::Result<&str> {
        self.text.as_deref().ok_or_else(|| missing("clipboard text"))
    }

    /// # Errors
    /// The PNG is absent or is not valid base64.
    pub(crate) fn png_bytes(&self) -> io::Result<Vec<u8>> {
        base64_decode(self.png.as_deref().ok_or_else(|| missing("PNG"))?).map_err(io::Error::other)
    }

    /// # Errors
    /// An embedded PNG is not valid base64.
    pub(crate) fn embedded_images(&self) -> io::Result<Vec<EmbeddedImage>> {
        self.images.iter().map(|image| Ok(EmbeddedImage { source: image.source.clone(), png: base64_decode(&image.png).map_err(io::Error::other)? })).collect()
    }
}

fn invalid(part: &str, error: &serde_json::Error) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("The preview did not return a valid {part}: {error}"))
}

fn missing(field: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("The preview did not return valid {field}."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_snapshots_are_errors() {
        assert!(Reply::parse(r#"{"id":1,"images":[{"png":"AA=="}]}"#).is_err());
        assert!(Reply::parse(r#"{"id":1,"png":42}"#).is_err());
        assert!(Header::parse(r#"{"html":"ok"}"#).is_err());
        assert!(Header::parse(r#"{"id":1,"printReady":"yes"}"#).is_err());
        assert!(Reply::parse(r#"{"id":1,"png":"not base64!"}"#).unwrap().png_bytes().is_err());
    }

    #[test]
    fn headers_ignore_large_payload_fields_and_default_status() {
        let header = Header::parse(r#"{"id":7,"png":"AAAA","printReady":true}"#).unwrap();
        assert_eq!((header.id, header.print_ready, header.finished, header.cancelled, header.error), (7, true, false, false, None));
        assert!(Reply::parse(r#"{"id":7,"png":"iVBORw0KGgo="}"#).unwrap().png_bytes().is_ok());
    }
}
