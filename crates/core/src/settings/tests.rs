use super::*;

#[test]
fn presets_are_complete_and_valid() {
    for p in PRESETS {
        assert_eq!(p.colors.len(), ROLES.len());
        assert!(p.colors.iter().all(|h| parse_hex(h).is_some()), "{}", p.name);
    }
    let mut s = Settings::default();
    s.apply_preset(true, Some(&PRESETS[0]));
    assert_eq!(themed(Theme::dark(), &s.dark_colors).bg, (0x27, 0x28, 0x22));
    s.apply_preset(true, None);
    assert!(s.dark_colors.is_empty());
}

#[test]
fn hex_round_trips() {
    assert_eq!(parse_hex("#FF8000"), Some((255, 128, 0)));
    assert_eq!(parse_hex("00ff00"), Some((0, 255, 0)));
    assert_eq!(parse_hex("#12345"), None);
    assert_eq!(parse_hex("zzzzzz"), None);
    assert_eq!(to_hex((1, 2, 255)), "#0102FF");
}

#[test]
fn overrides_apply_and_diff() {
    let base = Theme::light();
    let mut map = BTreeMap::new();
    map.insert("keyword".to_string(), "#112233".to_string());
    map.insert("nonsense".to_string(), "#000000".to_string());
    let t = themed(base.clone(), &map);
    assert_eq!(t.keyword, (0x11, 0x22, 0x33));
    assert_eq!(t.string, base.string);
    let entered: Vec<(&str, String)> = ROLES.iter().map(|(_, k)| (*k, to_hex(color_of(&t, k).unwrap()))).collect();
    assert_eq!(diff_from(&base, &entered), BTreeMap::from([("keyword".to_string(), "#112233".to_string())]));
}

#[test]
fn every_role_exists_in_the_theme() {
    let t = Theme::dark();
    assert!(ROLES.iter().all(|(_, k)| color_of(&t, k).is_some()));
}

#[test]
fn clamping_and_defaults() {
    let mut s = Settings { font_size: 500, tab_width: 0, edge_column: -4, font: "  ".into(), ..Default::default() };
    s.clamp();
    assert_eq!((s.font_size, s.tab_width, s.edge_column, s.font.as_str()), (72, 1, 0, "Cascadia Code"));
    let back: Settings = serde_json::from_str("{\"tab_width\": 2}").unwrap();
    assert_eq!(back.tab_width, 2);
    assert!(back.line_numbers);
    assert!(!back.mcp_enabled, "agents stay out until the user lets them in");
    assert_eq!(back.mcp_level, "read");
}
