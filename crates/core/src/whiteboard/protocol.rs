//! Toolkit-independent messages exchanged with the bundled whiteboard.

/// A page's answer to an agent request.
#[derive(Debug, PartialEq)]
pub struct AgentDone {
    pub id: u64,
    pub result: serde_json::Value,
    pub error: Option<String>,
    pub scene: Option<String>,
}

/// An event emitted by a whiteboard page.
#[derive(Debug, PartialEq)]
pub enum Event {
    Ready,
    State(String),
    DocumentState(u64, String),
    Data(String),
    SaveRequest,
    Focus,
    Tab(i32),
    Area(bool),
    Menu(String),
    AgentDone(AgentDone),
    Committed(String),
}

/// Decode an agent response.
pub fn agent_done(v: &serde_json::Value) -> Option<AgentDone> {
    Some(AgentDone {
        id: v.get("id")?.as_u64()?,
        result: v.get("result").cloned().unwrap_or_default(),
        error: v.get("error").and_then(|e| e.as_str()).map(str::to_string),
        scene: v.get("scene").and_then(|s| s.as_str()).map(str::to_string),
    })
}

/// Decode a message without allowing page text to become executable script.
pub fn parse(msg: &str) -> Option<Event> {
    let v: serde_json::Value = serde_json::from_str(msg).ok()?;
    let content = || v.get("content").and_then(|c| c.as_str()).unwrap_or("").to_string();
    Some(match v.get("type")?.as_str()? {
        "wb-ready" => Event::Ready,
        "wb-state" => match v["tab"].as_str().and_then(|s| s.parse().ok()) {
            Some(tab) => Event::DocumentState(tab, content()),
            None => Event::State(content()),
        },
        "wb-data" => Event::Data(content()),
        "wb-save-request" => Event::SaveRequest,
        "wb-focus" => Event::Focus,
        "wb-agent-done" => Event::AgentDone(agent_done(&v)?),
        "wb-menu" => Event::Menu(v.get("key").and_then(|k| k.as_str()).unwrap_or("").to_string()),
        "wb-tab" => Event::Tab(if v.get("delta").and_then(serde_json::Value::as_i64) == Some(-1) { -1 } else { 1 }),
        "wb-area" => Event::Area(v["forward"].as_bool().unwrap_or(true)),
        "wb-committed" => Event::Committed(v.get("token")?.as_str()?.into()),
        _ => return None,
    })
}

/// Load a scene using a quoted string, never interpolating scene contents as code.
pub fn load_script(tab: u64, scene: &str) -> String {
    format!("window.postMessage({{type:'wb-load',tab:'{tab}',content:{}}},'*')", serde_json::Value::String(scene.into()))
}

/// Validate the scene envelopes accepted by the bundled page.
///
/// # Errors
/// The JSON is malformed or is not a supported whiteboard scene.
pub fn validate_scene(scene: &str) -> Result<(), crate::error::Error> {
    let value: serde_json::Value = serde_json::from_str(scene).map_err(|error| crate::error::Error::Json(error.to_string()))?;
    let envelope = value["__wb__"] == true && matches!(value["version"].as_f64(), Some(1.0 | 2.0));
    if value["elements"].is_array() && (envelope || value["type"] == "excalidraw") {
        Ok(())
    } else {
        Err(crate::error::Error::InvalidRequest("Unsupported whiteboard scene envelope.".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn document_ids_and_commit_tokens_are_not_interchangeable() {
        assert_eq!(parse(r#"{"type":"wb-state","tab":"42","content":"scene"}"#), Some(Event::DocumentState(42, "scene".into())));
        assert_eq!(parse(r#"{"type":"wb-committed","token":"7:42"}"#), Some(Event::Committed("7:42".into())));
        assert_eq!(parse(r#"{"type":"wb-committed","token":42}"#), None);
        assert_eq!(parse("not json"), None);
    }

    #[test]
    fn load_quotes_the_entire_scene() {
        let scene = "\"'});alert('not code');\n\\";
        assert_eq!(load_script(42, scene), format!("window.postMessage({{type:'wb-load',tab:'42',content:{}}},'*')", serde_json::to_string(scene).unwrap()));
    }

    #[test]
    fn invalid_or_unknown_scenes_are_not_loaded_as_empty_drawings() {
        for scene in ["not json", "{}", r#"{"__wb__":true,"version":3,"elements":[]}"#] {
            assert!(validate_scene(scene).is_err());
        }
        for scene in [
            super::super::empty_scene(),
            r#"{"__wb__":true,"version":1,"elements":[]}"#.into(),
            r#"{"__wb__":true,"version":2.0,"elements":[]}"#.into(),
            r#"{"type":"excalidraw","elements":[]}"#.into(),
        ] {
            assert!(validate_scene(&scene).is_ok());
        }
    }
}
