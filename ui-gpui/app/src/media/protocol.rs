//! Pure parsing and script building for the retained image and whiteboard pages.
use super::state::Kind;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

/// Image content is base64 of at most 64 MiB; the envelope adds a little more.
pub(crate) const MAX_MESSAGE: usize = 96 * 1024 * 1024;
pub(crate) const MAX_SCENE: usize = 32 * 1024 * 1024;
const CHUNK: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Binding {
    pub document: u64,
    pub revision: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ProtocolError {
    TooLarge,
    Malformed(&'static str),
    Stale,
    Page(String),
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge => f.write_str("A media page message exceeded its size limit."),
            Self::Malformed(what) => write!(f, "Malformed media page message: {what}."),
            Self::Stale => f.write_str("A stale media page message was rejected."),
            Self::Page(text) => write!(f, "Media page: {text}"),
        }
    }
}

impl std::error::Error for ProtocolError {}

#[derive(Debug, PartialEq)]
pub(crate) struct AgentReply {
    pub id: Value,
    pub result: Option<Value>,
    pub error: Option<String>,
    pub scene: Option<Value>,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Incoming {
    Ready,
    State { edited: bool, content: String },
    Data(String),
    Save,
    Paste,
    Copy,
    Flushed,
    Focus,
    Shortcut(String),
    Tab(bool),
    Menu(String),
    Agent(Box<AgentReply>),
}

#[derive(Deserialize)]
struct Envelope {
    binding: Option<Binding>,
    body: String,
}

#[derive(Deserialize)]
struct Board {
    #[serde(rename = "type")]
    kind: String,
    content: Option<String>,
    delta: Option<i64>,
    key: Option<String>,
    id: Option<Value>,
    result: Option<Value>,
    error: Option<String>,
    scene: Option<Value>,
}

/// Validate the envelope against the current page binding and parse its body. Only the page's first `ready` may be unbound.
pub(crate) fn parse(message: &str, kind: Kind, current: Option<Binding>) -> Result<Incoming, ProtocolError> {
    if message.len() > MAX_MESSAGE {
        return Err(ProtocolError::TooLarge);
    }
    let envelope: Envelope = serde_json::from_str(message).map_err(|_| ProtocolError::Malformed("envelope"))?;
    let incoming = match kind {
        Kind::Image => image_body(&envelope.body)?,
        Kind::Whiteboard => board_body(&envelope.body)?,
    };
    match (envelope.binding, &incoming) {
        (None, Incoming::Ready) => Ok(incoming),
        (Some(binding), _) if Some(binding) == current => Ok(incoming),
        _ => Err(ProtocolError::Stale),
    }
}

fn image_body(body: &str) -> Result<Incoming, ProtocolError> {
    if let Some(text) = body.strip_prefix("error:") {
        return Err(ProtocolError::Page(text.chars().take(512).collect()));
    }
    if let Some(rest) = body.strip_prefix("state:") {
        let (flag, content) = rest.split_once(':').ok_or(ProtocolError::Malformed("state"))?;
        let edited = match flag {
            "1" => true,
            "0" => false,
            _ => return Err(ProtocolError::Malformed("state flag")),
        };
        return Ok(Incoming::State { edited, content: content.to_owned() });
    }
    if let Some(json) = body.strip_prefix("agent-done:") {
        let mut value: Value = serde_json::from_str(json).map_err(|_| ProtocolError::Malformed("agent reply"))?;
        let id = value.get_mut("id").map(Value::take).ok_or(ProtocolError::Malformed("agent id"))?;
        let error = value.get("error").and_then(Value::as_str).map(str::to_owned);
        let result = value.get_mut("result").map(Value::take);
        return Ok(Incoming::Agent(Box::new(AgentReply { id, result, error, scene: None })));
    }
    Ok(match body {
        "ready" => Incoming::Ready,
        "save" => Incoming::Save,
        "paste" => Incoming::Paste,
        "flushed" => Incoming::Flushed,
        "focus" => Incoming::Focus,
        "tab:next" => Incoming::Tab(true),
        "tab:prev" => Incoming::Tab(false),
        other if other.starts_with("copy-image:") => Incoming::Copy,
        other => match (other.strip_prefix("shortcut:"), other.strip_prefix("menu:")) {
            (Some(chord), _) => Incoming::Shortcut(chord.chars().take(32).collect()),
            (_, Some(key)) => Incoming::Menu(key.chars().take(8).collect()),
            _ => return Err(ProtocolError::Malformed("image message")),
        },
    })
}

fn board_body(body: &str) -> Result<Incoming, ProtocolError> {
    if body.starts_with("error:") {
        return Err(ProtocolError::Page(body.chars().skip(6).take(512).collect()));
    }
    let message: Board = serde_json::from_str(body).map_err(|_| ProtocolError::Malformed("whiteboard message"))?;
    let scene = |content: Option<String>| match content {
        Some(text) if text.len() <= MAX_SCENE => Ok(text),
        Some(_) => Err(ProtocolError::TooLarge),
        None => Err(ProtocolError::Malformed("scene")),
    };
    Ok(match message.kind.as_str() {
        "wb-ready" => Incoming::Ready,
        "wb-state" => Incoming::State { edited: true, content: scene(message.content)? },
        "wb-data" => Incoming::Data(scene(message.content)?),
        "wb-save-request" => Incoming::Save,
        "wb-focus" => Incoming::Focus,
        "wb-tab" => Incoming::Tab(message.delta.unwrap_or(1) >= 0),
        "wb-menu" => Incoming::Menu(message.key.unwrap_or_default().chars().take(8).collect()),
        "wb-agent-done" => Incoming::Agent(Box::new(AgentReply {
            id: message.id.ok_or(ProtocolError::Malformed("agent id"))?,
            result: message.result,
            error: message.error,
            scene: message.scene,
        })),
        _ => return Err(ProtocolError::Malformed("whiteboard type")),
    })
}

/// Scripts that deliver `text` in bounded chunks, then run `call` with it bound to `v`. They must be evaluated in order.
pub(crate) fn deliver(text: &str, call: &str) -> Vec<String> {
    let mut scripts = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let mut end = CHUNK.min(rest.len());
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        let (head, tail) = rest.split_at(end);
        scripts.push(format!("(window.noteppChunks=window.noteppChunks||[]).push({});", json(head)));
        rest = tail;
    }
    scripts.push(format!("(()=>{{const v=(window.noteppChunks||[]).join('');window.noteppChunks=[];{call}}})();"));
    scripts
}

fn json(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into())
}

pub(crate) fn bind(binding: Binding) -> String {
    format!("window.noteppBinding={{document:{},revision:{}}};", binding.document, binding.revision)
}

pub(crate) fn load(kind: Kind, mime: &str, content: &str) -> Vec<String> {
    match kind {
        Kind::Image => deliver(content, &format!("window.np.load({},v);", json(mime))),
        Kind::Whiteboard => deliver(content, "window.postMessage({type:'wb-load',content:v},'*');"),
    }
}

/// Reload a whiteboard scene while keeping the current zoom, scroll and selection (history steps and pastes).
pub(crate) fn reload_board(content: &str) -> Vec<String> {
    deliver(content, "window.postMessage({type:'wb-load',keepView:true,content:v},'*');")
}

pub(crate) fn pixels(width: u32, height: u32, rgba_b64: &str) -> Vec<String> {
    deliver(rgba_b64, &format!("window.np.pastePixels({width},{height},v);"))
}

pub(crate) fn theme(kind: Kind, dark: bool) -> String {
    match kind {
        Kind::Image => format!("window.np.setTheme({dark});"),
        Kind::Whiteboard => format!("document.body.classList.toggle('dark',{dark});window.postMessage({{type:'wb-theme',dark:{dark}}},'*');"),
    }
}

pub(crate) fn flush(kind: Kind) -> String {
    match kind {
        Kind::Image => "window.np.flush();".into(),
        Kind::Whiteboard => "window.postMessage({type:'wb-get-data'},'*');".into(),
    }
}

pub(crate) fn agent(kind: Kind, id: &Value, op: &Value) -> String {
    match kind {
        Kind::Image => format!("window.np.agent({id},{op});"),
        Kind::Whiteboard => format!("window.postMessage({{type:'wb-agent',id:{id},op:{op}}},'*');"),
    }
}

/// Undo and redo belong to the page engine; these drive its own controls.
pub(crate) fn history(kind: Kind, redo: bool) -> Option<String> {
    match (kind, redo) {
        (Kind::Image, false) => Some("document.getElementById('undo').click();".into()),
        (Kind::Image, true) => Some("document.getElementById('redo').click();".into()),
        (Kind::Whiteboard, _) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const B: Binding = Binding { document: 3, revision: 2 };

    fn wrap(binding: Option<Binding>, body: &str) -> String {
        serde_json::json!({"binding": binding, "body": body}).to_string()
    }

    #[test]
    fn only_the_current_binding_or_an_unbound_ready_is_accepted() {
        assert_eq!(parse(&wrap(Some(B), "save"), Kind::Image, Some(B)), Ok(Incoming::Save));
        assert_eq!(parse(&wrap(None, "ready"), Kind::Image, None), Ok(Incoming::Ready));
        assert_eq!(parse(&wrap(None, "save"), Kind::Image, Some(B)), Err(ProtocolError::Stale));
        assert_eq!(parse(&wrap(Some(Binding { revision: 1, ..B }), "save"), Kind::Image, Some(B)), Err(ProtocolError::Stale));
        assert_eq!(parse(&wrap(Some(B), "save"), Kind::Image, None), Err(ProtocolError::Stale));
        assert!(parse("not json", Kind::Image, None).is_err());
    }

    #[test]
    fn image_messages_parse_with_flags_and_page_errors() {
        let state = parse(&wrap(Some(B), "state:1:QUJD"), Kind::Image, Some(B));
        assert_eq!(state, Ok(Incoming::State { edited: true, content: "QUJD".into() }));
        assert_eq!(parse(&wrap(Some(B), "tab:prev"), Kind::Image, Some(B)), Ok(Incoming::Tab(false)));
        assert!(matches!(parse(&wrap(Some(B), "error:boom"), Kind::Image, Some(B)), Err(ProtocolError::Page(_))));
        assert!(parse(&wrap(Some(B), "state:2:x"), Kind::Image, Some(B)).is_err());
        let done = parse(&wrap(Some(B), r#"agent-done:{"id":4,"result":{"ok":1}}"#), Kind::Image, Some(B));
        assert!(matches!(done, Ok(Incoming::Agent(ref reply)) if reply.result.is_some() && reply.error.is_none()));
    }

    #[test]
    fn board_messages_parse_and_oversized_scenes_are_refused() {
        let body = r#"{"type":"wb-state","content":"{}"}"#;
        assert_eq!(parse(&wrap(Some(B), body), Kind::Whiteboard, Some(B)), Ok(Incoming::State { edited: true, content: "{}".into() }));
        assert_eq!(parse(&wrap(None, r#"{"type":"wb-ready"}"#), Kind::Whiteboard, None), Ok(Incoming::Ready));
        assert_eq!(parse(&wrap(Some(B), r#"{"type":"wb-tab","delta":-1}"#), Kind::Whiteboard, Some(B)), Ok(Incoming::Tab(false)));
        assert!(parse(&wrap(Some(B), r#"{"type":"wb-evil"}"#), Kind::Whiteboard, Some(B)).is_err());
        let huge = serde_json::json!({"type": "wb-state", "content": "x".repeat(MAX_SCENE + 1)}).to_string();
        assert_eq!(parse(&wrap(Some(B), &huge), Kind::Whiteboard, Some(B)), Err(ProtocolError::TooLarge));
    }

    #[test]
    fn delivery_chunks_on_char_boundaries_and_quotes_content() {
        let text = "é\"</script>".repeat(CHUNK);
        let scripts = deliver(&text, "x(v);");
        assert!(scripts.len() > 2);
        assert!(scripts.last().is_some_and(|last| last.contains("x(v);")));
        let joined = scripts.iter().filter_map(|s| s.strip_prefix("(window.noteppChunks=window.noteppChunks||[]).push(")).count();
        assert_eq!(joined, scripts.len() - 1);
        assert!(scripts.iter().all(|s| s.len() < CHUNK * 7));
    }

    #[test]
    fn page_commands_target_the_right_engine() {
        assert!(history(Kind::Image, true).is_some_and(|script| script.contains("'redo'")));
        assert!(history(Kind::Whiteboard, true).is_none());
        assert!(agent(Kind::Whiteboard, &Value::from(1), &serde_json::json!({"tool": "sync"})).contains("wb-agent"));
        assert!(load(Kind::Whiteboard, "", "{}")[0].contains("push(\"{}\")"));
    }
}
