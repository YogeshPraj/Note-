//! Validated preview images and their inline `DrawingML`.

use std::io::Cursor;

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

use super::MAX_PART;
use crate::error::Error;

/// A preview image, supplied as PNG bytes without fetching its source.
///
/// `source` is the original Markdown image destination, or the trimmed content of a Mermaid fence.
#[derive(Debug)]
pub struct EmbeddedImage {
    pub source: String,
    pub png: Vec<u8>,
}

pub(super) enum Content<'a> {
    Markdown(Event<'a>),
    Drawing(String),
    Diagram(String),
}

pub(super) struct Media<'a> {
    pub(super) png: &'a [u8],
    width: u64,
    height: u64,
}

impl<'a> Media<'a> {
    fn decode(image: &'a EmbeddedImage) -> Result<Self, Error> {
        let invalid = |reason| Error::InvalidRequest(format!("Invalid DOCX PNG for {:?}: {reason}", image.source));
        if crate::num::to_u64(image.png.len()) > MAX_PART {
            return Err(invalid("image exceeds 64 MiB".into()));
        }
        let mut reader = image::ImageReader::with_format(Cursor::new(&image.png), image::ImageFormat::Png);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(16_384);
        limits.max_image_height = Some(16_384);
        limits.max_alloc = Some(MAX_PART);
        reader.limits(limits);
        let decoded = reader.decode().map_err(|e| invalid(e.to_string()))?;
        let (width, height) = (u64::from(decoded.width()), u64::from(decoded.height()));
        if width == 0 || height == 0 {
            return Err(invalid("image dimensions must be positive".into()));
        }
        Ok(Self { png: &image.png, width, height })
    }

    fn drawing(&self, media_id: usize, drawing_id: usize) -> String {
        // A4 minus the document's one-inch margins, at 96 pixels per inch. Never enlarge an image.
        let (mut cx, mut cy) = (self.width * 9_525, self.height * 9_525);
        for (maximum, horizontal) in [(5_731_510, true), (8_863_330, false)] {
            let dimension = if horizontal { cx } else { cy };
            if dimension > maximum {
                cx = (cx * maximum / dimension).max(1);
                cy = (cy * maximum / dimension).max(1);
            }
        }
        format!(
            r#"<w:r><w:drawing><wp:inline xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{cx}" cy="{cy}"/><wp:docPr id="{drawing_id}" name="Image {drawing_id}"/><wp:cNvGraphicFramePr><a:graphicFrameLocks xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" noChangeAspect="1"/></wp:cNvGraphicFramePr><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:nvPicPr><pic:cNvPr id="0" name="image{media_id}.png"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rIdImage{media_id}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#
        )
    }
}

pub(super) const OPTIONS: Options = Options::ENABLE_TABLES.union(Options::ENABLE_STRIKETHROUGH).union(Options::ENABLE_TASKLISTS);

pub(super) fn prepare<'a>(src: &'a str, images: &'a [EmbeddedImage]) -> Result<(Vec<Content<'a>>, Vec<Media<'a>>), Error> {
    let media: Vec<_> = images.iter().map(Media::decode).collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    let mut events = Parser::new_ext(src, OPTIONS);
    let mut drawing_id = 0;
    while let Some(event) = events.next() {
        let diagram = matches!(&event, Event::Start(Tag::CodeBlock(_)));
        let source = match event {
            Event::Start(Tag::Image { dest_url, .. }) => {
                let mut depth = 1usize;
                for alt in events.by_ref() {
                    match alt {
                        Event::Start(Tag::Image { .. }) => depth += 1,
                        Event::End(TagEnd::Image) => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                dest_url.to_string()
            }
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) if info.split_whitespace().next() == Some("mermaid") => {
                let mut source = String::new();
                for code in events.by_ref() {
                    match code {
                        Event::End(TagEnd::CodeBlock) => break,
                        Event::Text(text) => source.push_str(&text),
                        _ => {}
                    }
                }
                source.trim().to_string()
            }
            event => {
                out.push(Content::Markdown(event));
                continue;
            }
        };
        let index = images
            .iter()
            .position(|image| image.source == source)
            .ok_or_else(|| Error::InvalidRequest(format!("Missing DOCX image or rendered Mermaid diagram for {source:?}")))?;
        drawing_id += 1;
        let xml = media[index].drawing(index + 1, drawing_id);
        out.push(if diagram { Content::Diagram(xml) } else { Content::Drawing(xml) });
    }
    Ok((out, media))
}
