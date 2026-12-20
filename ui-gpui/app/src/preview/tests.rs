//! Preview rendering and the native message checks.
use super::*;

#[test]
fn renderer_retains_binding_and_uses_existing_safe_markdown_engine() {
    let binding = Binding { document: 9, revision: 7 };
    let rendered = render_content(binding, None, "# Title\n<script>alert(1)</script>", true).unwrap();
    assert_eq!(rendered.binding, binding);
    assert!(rendered.payload.contains("&lt;script&gt;"));
    assert!(!rendered.payload.contains("<script>"));
    assert_eq!(render_content(binding, Some(std::path::Path::new("a.json")), "{\"x\":1}", false).unwrap().kind, "json");
    assert!(render_content(binding, Some(std::path::Path::new("a.png")), "", false).is_err());
}

#[test]
fn native_envelopes_require_the_current_active_document_and_revision() {
    let binding = Binding { document: 1, revision: 7 };
    let envelope = Envelope { binding: Some(binding), body: "json:{\"x\":1}".into() };
    assert!(envelope.validate(Some(binding), true).is_ok());
    assert!(envelope.validate(Some(binding), false).is_err());
    assert!(envelope.validate(None, true).is_err());
    assert!(envelope.validate(Some(Binding { document: 2, ..binding }), true).is_err());
    assert!(envelope.validate(Some(Binding { revision: 8, ..binding }), true).is_err());
    assert!(Envelope { binding: None, body: "close".into() }.validate(Some(binding), true).is_err());
}
