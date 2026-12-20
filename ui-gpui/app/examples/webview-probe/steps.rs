//! Serial native export steps of the browser probe: real exporter page, real `PrintToPdf`, real diagram drawing. No mocks.
use crate::preview::{
    Binding, Preview,
    capture::{self, Request},
    reply::{Header, Reply},
    work,
};
use notepp_core::{image::decode_export_png, textools::base64_decode};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::atomic::AtomicBool};

/// Document identity used for the exported content; replies must carry exactly this binding.
pub(crate) const BINDING: Binding = Binding { document: 3, revision: 1 };
const VALID_DIAGRAM: &str = "graph TD; A-->B;";
const BROKEN_DIAGRAM: &str = "graph TD; A--";
const PNG: u64 = 1;
const DOCX: u64 = 2;
const PDF: u64 = 3;
const DIAGRAM_OK: u64 = 4;
const DIAGRAM_BAD: u64 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Png,
    Docx,
    PdfCapture,
    PdfPrint,
    PdfFinish,
    DiagramOk,
    DiagramBad,
    Done,
}

/// What a step decided: keep waiting, or the whole sequence finished with its result.
#[derive(Debug)]
pub(crate) enum Outcome {
    Waiting,
    Finished(Value),
}

#[derive(Debug)]
pub(crate) struct Steps {
    stage: Stage,
    text: String,
    root: PathBuf,
    result: serde_json::Map<String, Value>,
}

type Step = Result<Outcome, String>;

fn text<E: std::fmt::Display>(error: E) -> String {
    error.to_string()
}

fn reply_header(raw: &str, id: u64) -> Result<Header, String> {
    let header = Header::parse(raw).map_err(text)?;
    if header.id != id {
        return Err(format!("Reply for request {} arrived while waiting for {id}.", header.id));
    }
    match header.error {
        Some(error) => Err(format!("The exporter reported: {error}")),
        None => Ok(header),
    }
}

impl Steps {
    pub(crate) fn new(root: PathBuf, text: &str) -> Self {
        Self { stage: Stage::Png, text: text.to_owned(), root, result: serde_json::Map::new() }
    }

    /// Starts the first capture; the page must already show `BINDING`.
    pub(crate) fn start(view: &Preview) -> Result<(), String> {
        Self::capture(view, PNG, "png")
    }

    /// The current stage, for failure and timeout reports.
    pub(crate) fn stage_name(&self) -> String {
        format!("{:?}", self.stage)
    }

    fn capture(view: &Preview, id: u64, action: &'static str) -> Result<(), String> {
        view.capture(&Request { id, action, sources: &[] }).map_err(text)
    }

    pub(crate) fn on_export(&mut self, view: &Preview, binding: Option<Binding>, raw: &str) -> Step {
        if binding != Some(BINDING) {
            return Err(format!("Export reply carried binding {binding:?}."));
        }
        match self.stage {
            Stage::Png => self.png(view, raw),
            Stage::Docx => self.docx(view, raw),
            Stage::PdfCapture => self.pdf_ready(view, raw),
            Stage::PdfFinish => self.pdf_done(view, raw),
            stage => Err(format!("Unexpected export reply in stage {stage:?}.")),
        }
    }

    fn png(&mut self, view: &Preview, raw: &str) -> Step {
        reply_header(raw, PNG)?;
        let bytes = Reply::parse(raw).and_then(|reply| reply.png_bytes()).map_err(text)?;
        let (width, height, _) = decode_export_png(&bytes).map_err(text)?;
        if width < 2 || height < 2 {
            return Err(format!("The captured PNG is {width}x{height}."));
        }
        self.result.insert("png".into(), json!({ "width": width, "height": height, "bytes": bytes.len() }));
        self.stage = Stage::Docx;
        Self::capture(view, DOCX, "docx")?;
        Ok(Outcome::Waiting)
    }

    fn docx(&mut self, view: &Preview, raw: &str) -> Step {
        reply_header(raw, DOCX)?;
        let reply = Reply::parse(raw).map_err(text)?;
        let embedded = reply.embedded_images().map_err(text)?.len();
        let path = self.root.join("probe.docx");
        work::write_docx(&work::docx_source(&self.text), &reply, &path, &AtomicBool::new(false)).map_err(text)?;
        let bytes = std::fs::read(&path).map_err(text)?;
        let has = |needle: &[u8]| bytes.windows(needle.len()).any(|window| window == needle);
        if !bytes.starts_with(b"PK\x03\x04") || !has(b"word/document.xml") || embedded == 0 || !has(b"word/media/") {
            return Err(format!("The DOCX is not a package with an editable document and the rendered diagram ({embedded} embedded)."));
        }
        self.result.insert("docx".into(), json!({ "bytes": bytes.len(), "diagrams": embedded }));
        self.stage = Stage::PdfCapture;
        Self::capture(view, PDF, "pdf")?;
        Ok(Outcome::Waiting)
    }

    fn pdf_ready(&mut self, view: &Preview, raw: &str) -> Step {
        if !reply_header(raw, PDF)?.print_ready {
            return Err("The PDF capture did not report a print surface.".into());
        }
        view.print_pdf(PDF, &self.root.join("probe.pdf")).map_err(text)?;
        self.stage = Stage::PdfPrint;
        Ok(Outcome::Waiting)
    }

    /// Native `PrintToPdf` completion: exactly once, with the failure text if the runtime refused.
    pub(crate) fn on_printed(&mut self, view: &Preview, id: u64, error: Option<String>) -> Step {
        if self.stage != Stage::PdfPrint || id != PDF {
            return Err(format!("Unexpected native PDF completion {id} in stage {:?}.", self.stage));
        }
        if let Some(error) = error {
            return Err(format!("Native PrintToPdf failed: {error}"));
        }
        view.finish_pdf(PDF).map_err(text)?;
        self.stage = Stage::PdfFinish;
        Ok(Outcome::Waiting)
    }

    fn pdf_done(&mut self, view: &Preview, raw: &str) -> Step {
        if !reply_header(raw, PDF)?.finished {
            return Err("The PDF cleanup did not report completion.".into());
        }
        let bytes = std::fs::read(self.root.join("probe.pdf")).map_err(text)?;
        if !bytes.starts_with(b"%PDF-") || bytes.len() < 1000 || !bytes.windows(5).any(|window| window == b"%%EOF") {
            return Err(format!("The PDF file is not a complete document ({} bytes).", bytes.len()));
        }
        self.result.insert("pdf".into(), json!({ "bytes": bytes.len() }));
        self.stage = Stage::DiagramOk;
        Self::diagram(view, DIAGRAM_OK, VALID_DIAGRAM)?;
        Ok(Outcome::Waiting)
    }

    fn diagram(view: &Preview, id: u64, source: &str) -> Result<(), String> {
        view.eval(&capture::diagram(id, source).map_err(text)?).map_err(text)
    }

    /// A diagram reply from the page: the valid one must be a decodable PNG, the broken one Mermaid's own error.
    pub(crate) fn on_diagram(&mut self, view: &Preview, raw: &str) -> Step {
        let value: Value = serde_json::from_str(raw).map_err(text)?;
        let expected = match self.stage {
            Stage::DiagramOk => DIAGRAM_OK,
            Stage::DiagramBad => DIAGRAM_BAD,
            stage => return Err(format!("Unexpected diagram reply in stage {stage:?}.")),
        };
        if value["id"].as_u64() != Some(expected) {
            return Err(format!("Diagram reply for {} arrived while waiting for {expected}.", value["id"]));
        }
        if expected == DIAGRAM_OK {
            self.valid_diagram(&value)?;
            self.stage = Stage::DiagramBad;
            Self::diagram(view, DIAGRAM_BAD, BROKEN_DIAGRAM)?;
            return Ok(Outcome::Waiting);
        }
        let error = value["error"].as_str().filter(|error| error.starts_with("Mermaid says:") && value.get("result").is_none());
        let error = error.ok_or_else(|| format!("The broken diagram did not return Mermaid's own error: {raw:.200}"))?;
        self.result.insert("diagram_error".into(), json!(error.chars().take(200).collect::<String>()));
        self.stage = Stage::Done;
        Ok(Outcome::Finished(Value::Object(std::mem::take(&mut self.result))))
    }

    fn valid_diagram(&mut self, value: &Value) -> Result<(), String> {
        let encoded = value["result"]["image_png"].as_str().filter(|_| value.get("error").is_none()).ok_or("The valid diagram returned no PNG.")?;
        let bytes = base64_decode(encoded).map_err(text)?;
        let (width, height, _) = decode_export_png(&bytes).map_err(text)?;
        self.result.insert("diagram".into(), json!({ "width": width, "height": height, "bytes": bytes.len() }));
        Ok(())
    }
}
