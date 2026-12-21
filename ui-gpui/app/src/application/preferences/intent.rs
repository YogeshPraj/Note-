//! What the embedded editors ask the application to do. Each is sent as one settings value (JSON text) so it travels the
//! same typed event path as every other preference; the serial defeats the settings page's duplicate-value filter.
use serde::{Deserialize, Serialize};
use std::fmt;

pub(super) const KEY_SHORTCUTS: &str = "shortcuts_editor";
pub(super) const KEY_COLOURS: &str = "colours_editor";
pub(super) const KEY_CONTEXT: &str = "context_editor";

/// Intents are small; a larger payload is not from these editors.
const MAX_PAYLOAD: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub(super) enum Intent {
    Shortcut {
        id: usize,
        text: String,
    },
    ShortcutReset {
        id: usize,
    },
    ShortcutsResetAll,
    Colour {
        dark: bool,
        key: String,
        hex: String,
    },
    /// Ask for the colour with the system's picker.
    ColourPick {
        dark: bool,
        key: String,
    },
    ColoursReset {
        dark: bool,
    },
    /// An empty path asks the application to show the native Open / Save dialog.
    ThemeImport {
        path: String,
    },
    ThemeExport {
        path: String,
    },
    Context {
        names: Vec<String>,
    },
    /// The context-menu file text, edited as text.
    ContextText {
        text: String,
    },
}

#[derive(Debug, Serialize, Deserialize)]
struct Envelope {
    serial: u64,
    intent: Intent,
}

#[derive(Debug)]
pub(super) enum IntentError {
    TooLarge,
    Malformed(String),
}

impl fmt::Display for IntentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge => f.write_str("The preference request is too large"),
            Self::Malformed(detail) => write!(f, "The preference request is malformed: {detail}"),
        }
    }
}

impl std::error::Error for IntentError {}

pub(super) fn encode(serial: u64, intent: Intent) -> Result<String, IntentError> {
    serde_json::to_string(&Envelope { serial, intent }).map_err(|error| IntentError::Malformed(error.to_string()))
}

pub(super) fn decode(text: &str) -> Result<Intent, IntentError> {
    if text.len() > MAX_PAYLOAD {
        return Err(IntentError::TooLarge);
    }
    serde_json::from_str::<Envelope>(text).map(|envelope| envelope.intent).map_err(|error| IntentError::Malformed(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intents_round_trip_and_garbage_is_rejected() {
        let intent = Intent::Colour { dark: true, key: "fg".into(), hex: "#ffffff".into() };
        assert_eq!(decode(&encode(7, intent.clone()).unwrap()).unwrap(), intent);
        assert_ne!(encode(1, intent.clone()).unwrap(), encode(2, intent).unwrap(), "the serial makes repeats distinct");
        assert!(matches!(decode("{"), Err(IntentError::Malformed(_))));
        assert!(matches!(decode(&" ".repeat(MAX_PAYLOAD + 1)), Err(IntentError::TooLarge)));
    }
}
