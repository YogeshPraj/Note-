//! Shared messages and script arguments for the bundled picture editor.

/// What the page said.
#[derive(Debug, PartialEq)]
pub enum Message {
    Ready,
    Loaded(u64),
    State { edited: bool, content: String },
    DocumentState { tab: u64, edited: bool, content: String, scene: String },
    Save,
    Paste,
    Shortcut(crate::shortcuts::Chord),
    Error(String),
    Flushed,
    Focus,
    CopyImage(String),
    Tab(i32),
    Area(bool),
    Menu(String),
    AgentDone(crate::whiteboard::protocol::AgentDone),
    Committed(String),
}

/// Parse a prefixed page message without assigning it to the currently active tab.
pub fn parse(msg: &str) -> Option<Message> {
    Some(match msg {
        "ready" => Message::Ready,
        "save" => Message::Save,
        "paste" => Message::Paste,
        "flushed" => Message::Flushed,
        "focus" => Message::Focus,
        "tab:next" => Message::Tab(1),
        "tab:prev" => Message::Tab(-1),
        "area:next" => Message::Area(true),
        "area:prev" => Message::Area(false),
        m if m.starts_with("document-loaded:") => Message::Loaded(m[16..].parse().ok()?),
        m if m.starts_with("page-committed:") => Message::Committed(m[15..].to_string()),
        m if m.starts_with("shortcut:") => Message::Shortcut(crate::shortcuts::parse(&m[9..])?),
        m if m.starts_with("error:") => Message::Error(m[6..].to_string()),
        m if m.starts_with("menu:") => Message::Menu(m[5..].to_string()),
        m if m.starts_with("copy-image:") => Message::CopyImage(m.to_string()),
        m if m.starts_with("agent-done:") => Message::AgentDone(crate::whiteboard::protocol::agent_done(&serde_json::from_str(&m[11..]).ok()?)?),
        m if m.starts_with("document-state:") => {
            let v: serde_json::Value = serde_json::from_str(&m[15..]).ok()?;
            Message::DocumentState {
                tab: v["tab"].as_str()?.parse().ok()?,
                edited: v["edited"].as_bool()?,
                content: v["content"].as_str()?.to_string(),
                scene: v["scene"].as_str()?.to_string(),
            }
        }
        m => {
            let (flag, content) = m.strip_prefix("state:")?.split_once(':')?;
            Message::State { edited: flag == "1", content: content.to_string() }
        }
    })
}

/// Restore the stable document and its editable scene without interpolating unquoted page data.
pub fn load_script(tab: u64, content: &str, scene: Option<&str>) -> String {
    let quote = |text: &str| serde_json::Value::String(text.to_owned()).to_string();
    let mime = super::content_mime(content);
    format!("window.np.document('{}');window.np.restore({},'{}',{})", tab, quote(scene.unwrap_or("")), mime, quote(content))
}

/// Decode a clipboard-copy message with exact bounded RGBA dimensions.
///
/// # Errors
/// The message, dimensions or pixel count is invalid.
pub fn copy_pixels(message: &str) -> Result<(u32, u32, Vec<u8>), crate::error::Error> {
    let invalid = || crate::error::Error::InvalidRequest("Invalid clipboard picture message.".into());
    let mut parts = message.strip_prefix("copy-image:").ok_or_else(invalid)?.splitn(3, ':');
    let width: u32 = parts.next().ok_or_else(invalid)?.parse().map_err(|_| invalid())?;
    let height: u32 = parts.next().ok_or_else(invalid)?.parse().map_err(|_| invalid())?;
    let content = parts.next().ok_or_else(invalid)?;
    let count = u64::from(width) * u64::from(height);
    if width == 0 || height == 0 || width > 16000 || height > 16000 || count > 64_000_000 || crate::num::to_u64(content.len()) > 342_000_000 {
        return Err(invalid());
    }
    let rgba = crate::textools::base64_decode(content)?;
    if crate::num::to_u64(rgba.len()) != count * 4 {
        return Err(invalid());
    }
    Ok((width, height, rgba))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixed_messages_preserve_document_ids_and_commit_tokens() {
        assert_eq!(parse("ready"), Some(Message::Ready));
        assert_eq!(parse("save"), Some(Message::Save));
        assert_eq!(parse("paste"), Some(Message::Paste));
        assert_eq!(parse("shortcut:Ctrl+W"), crate::shortcuts::parse("Ctrl+W").map(Message::Shortcut));
        assert_eq!(parse("shortcut:not-a-key"), None);
        assert_eq!(parse("error:Cannot paste"), Some(Message::Error("Cannot paste".into())));
        assert_eq!(parse("tab:prev"), Some(Message::Tab(-1)));
        assert_eq!(parse("menu:f"), Some(Message::Menu("f".into())));
        assert_eq!(parse("state:1:AAAA"), Some(Message::State { edited: true, content: "AAAA".into() }));
        assert_eq!(parse("document-loaded:42"), Some(Message::Loaded(42)));
        assert_eq!(parse("page-committed:7:42"), Some(Message::Committed("7:42".into())));
        assert_eq!(
            parse(r#"document-state:{"tab":"42","edited":true,"content":"AAAA","scene":"editable"}"#),
            Some(Message::DocumentState { tab: 42, edited: true, content: "AAAA".into(), scene: "editable".into() })
        );
        assert!(matches!(parse(r#"agent-done:{"id":7,"result":{"width":2}}"#), Some(Message::AgentDone(d)) if d.id == 7 && d.result["width"] == 2));
        for invalid in ["document-loaded:bad", "document-state:{}", "agent-done:not json", "state:oops", "something else"] {
            assert_eq!(parse(invalid), None);
        }
    }

    #[test]
    fn restoring_a_scene_quotes_data_and_copy_rejects_malformed_pixels() {
        let scene = r#"{"quote":"'\\\n"}"#;
        let script = load_script(42, "AAAA", Some(scene));
        assert!(script.contains(&serde_json::Value::String(scene.into()).to_string()));
        assert!(script.starts_with("window.np.document('42');"));
        assert_eq!(copy_pixels("copy-image:1:1:AQID/w==").unwrap(), (1, 1, vec![1, 2, 3, 255]));
        for invalid in ["copy-image:0:1:", "copy-image:2:1:AQID/w==", "copy-image:16001:1:", "copy-image:8001:8000:", "copy-image:1:1:???"] {
            assert!(copy_pixels(invalid).is_err());
        }
    }
}
