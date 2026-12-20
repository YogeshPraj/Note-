use super::*;

#[test]
fn session_round_trips() {
    let s = Session {
        tabs: vec![SessionTab {
            title: "new 1".into(),
            path: None,
            text: Some("héllo\nworld".into()),
            caret: 3,
            top: 1,
            enc: "utf8".into(),
            eol: "lf".into(),
            encrypted: false,
            pinned: false,
            favourite: false,
            color: None,
            kind: "text".into(),
            lang: Some("JSON".into()),
        }],
        active: 0,
        wrap: true,
        dark: false,
        minimap: true,
        recent: vec!["C:\\a\\b.txt".into()],
        favourites: vec!["C:\\a\\c.txt".into()],
        workspace: Some("C:\\proj".into()),
        tree_hidden: true,
        search_engine: 2,
        symbols: crate::view::Symbols::default(),
        date_format: "yyyy".into(),
        kept: Vec::new(),
        dock: Some(SessionDock { tab: 0, side: DockSide::Bottom, share: 300 }),
        floats: vec![SessionFloat { tab: 1, rect: FloatRect { x: 1, y: 2, w: 300, h: 200, maximized: true } }],
        window: Some(FloatRect { x: -1500, y: 40, w: 900, h: 700, maximized: true }),
    };
    let p = std::env::temp_dir().join("notepp_session_test.json");
    s.save(&p).unwrap();
    assert_eq!(Session::load(&p).unwrap(), Some(s));
    let _ = std::fs::remove_file(&p);
}

#[test]
fn an_older_snapshot_never_overwrites_a_newer_one() {
    // The autosave writes on a worker thread; closing the window writes at once. Whichever comes last, the newest
    // snapshot is what stays on disk.
    let p = std::env::temp_dir().join(format!("notepp_session_order_{}.json", std::process::id()));
    let with = |marker: &str| Session { date_format: marker.into(), ..Session::default() };
    let (older, newer) = (ticket(), ticket());
    with("newer").save_in_order(&p, newer).unwrap();
    with("older").save_in_order(&p, older).unwrap();
    assert_eq!(Session::load(&p).unwrap().map(|s| s.date_format), Some("newer".into()));
    let _ = std::fs::remove_file(&p);
}

#[test]
fn tabs_this_app_cannot_show_are_written_back_unchanged() {
    // An unsaved diagram of the older app must survive a load and a save here, content and all.
    let json = r#"{"tabs":[
            {"id":1,"name":"a.txt","filePath":null,"content":"hi","language":"plaintext","active":true,"dirty":true},
            {"id":2,"name":"flow.drawio","filePath":null,"content":"<mxfile>unsaved</mxfile>","language":"drawio","type":"drawio","active":false,"dirty":true}
        ]}"#;
    let p = std::env::temp_dir().join(format!("notepp_session_kept_{}.json", std::process::id()));
    std::fs::write(&p, json).unwrap();
    let s = Session::load(&p).unwrap().unwrap();
    assert_eq!((s.tabs.len(), s.kept.len()), (1, 1));
    s.save(&p).unwrap();
    let back: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
    let drawio = &back["tabs"][1];
    assert_eq!((drawio["type"].as_str(), drawio["content"].as_str()), (Some("drawio"), Some("<mxfile>unsaved</mxfile>")));
    assert_eq!(Session::load(&p).unwrap().unwrap().kept.len(), 1, "it is kept again on the next load");
    let _ = std::fs::remove_file(&p);
}

#[test]
fn reads_a_session_written_by_the_previous_version_of_the_app() {
    let json = r##"{"tabs":[
            {"id":1,"name":"a.json","filePath":"C:\\x\\a.json","content":"{}","language":"json","encoding":"UTF-8","eol":"Windows (CR LF)","active":false,"dirty":false,"pinned":true,"color":"#4488dd"},
            {"id":2,"name":"new 1","filePath":null,"content":"hello","language":"plaintext","encoding":"UTF-16 LE","eol":"Unix (LF)","active":true,"dirty":true,"pinned":false,"color":null},
            {"id":3,"name":"board","filePath":null,"content":"{}","language":"whiteboard","type":"whiteboard","encoding":"UTF-8","eol":"Windows (CR LF)","active":false,"dirty":true},
            {"id":4,"name":"d.drawio","filePath":null,"content":"<x/>","language":"drawio","type":"drawio","active":false}
        ]}"##;
    let p = std::env::temp_dir().join("notepp_session_old.json");
    std::fs::write(&p, json).unwrap();
    let s = Session::load(&p).unwrap().unwrap();
    let _ = std::fs::remove_file(&p);
    assert_eq!(s.tabs.len(), 3, "the diagram tab has no counterpart");
    assert_eq!(s.active, 1);
    assert_eq!(s.tabs[0].text.as_deref(), Some("{}"), "a file that is gone keeps the stored text");
    let here =
        serde_json::json!({"tabs":[{"name":"Cargo.toml","filePath":concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"),"content":"stale","dirty":false}]});
    assert_eq!(tab_from_json(&here["tabs"][0]).unwrap().text, None, "a clean file is read from disk");
    assert!(s.tabs[0].pinned && s.tabs[0].color == Some(crate::workspace::TAB_COLORS[5].1));
    assert_eq!((s.tabs[1].text.as_deref(), s.tabs[1].enc.as_str(), s.tabs[1].eol.as_str()), (Some("hello"), "utf16le", "lf"));
    assert_eq!(s.tabs[2].kind, "whiteboard");
}

#[test]
fn what_is_written_keeps_the_older_shape() {
    let t = SessionTab {
        title: "n.py".into(),
        path: Some("C:\\n.py".into()),
        text: Some("x".into()),
        caret: 1,
        top: 0,
        enc: "utf8bom".into(),
        eol: "cr".into(),
        pinned: false,
        favourite: false,
        color: Some(crate::workspace::TAB_COLORS[0].1),
        encrypted: false,
        kind: "text".into(),
        lang: None,
    };
    let v = tab_to_json(0, &t, true);
    assert_eq!((v["id"].as_u64(), v["name"].as_str(), v["filePath"].as_str(), v["content"].as_str()), (Some(1), Some("n.py"), Some("C:\\n.py"), Some("x")));
    assert_eq!(
        (v["language"].as_str(), v["encoding"].as_str(), v["eol"].as_str(), v["color"].as_str(), v["active"].as_bool(), v["dirty"].as_bool()),
        (Some("python"), Some("UTF-8 BOM"), Some("Macintosh (CR)"), Some("#E05A5A"), Some(true), Some(true))
    );
    let back = tab_from_json(&v).unwrap();
    assert_eq!(back, t);
    let enc = SessionTab { encrypted: true, text: Some("{\"env\":1}".into()), ..t };
    let v = tab_to_json(0, &enc, false);
    assert!(v["content"].is_null() && v["encrypted"] == true, "protected text never goes into `content`");
    assert_eq!(tab_from_json(&v).unwrap(), enc);
}

#[test]
fn corrupt_session_is_reported() {
    let p = std::env::temp_dir().join("notepp_session_bad.json");
    std::fs::write(&p, "{ not json").unwrap();
    assert_eq!(Session::load(&p).unwrap_err().kind(), std::io::ErrorKind::InvalidData);
    let _ = std::fs::remove_file(&p);
}

#[test]
fn corrupt_primary_is_archived_without_replacing_the_last_good_generation() {
    let dir = std::env::temp_dir().join(format!("notepp-recovery-{}-{}", std::process::id(), ticket()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("session.json");
    let s = Session { date_format: "good".into(), ..Session::default() };
    s.save(&path).unwrap();
    s.save(&path).unwrap();
    std::fs::write(&path, b"{truncated").unwrap();
    assert!(Session::load(&path).is_err());
    Session::default().save(&path).unwrap();
    assert_eq!(Session::load(&Session::backup_path(&path)).unwrap().unwrap().date_format, "good");
    let archives: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.to_string_lossy().contains(".bad.")).collect();
    assert_eq!(archives.len(), 1);
    assert_eq!(std::fs::read(&archives[0]).unwrap(), b"{truncated");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn load_distinguishes_missing_unreadable_and_structurally_invalid_sessions() {
    let dir = std::env::temp_dir().join(format!("notepp-load-errors-{}-{}", std::process::id(), ticket()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("session.json");
    assert!(Session::load(&path).unwrap().is_none());
    assert!(Session::load(&dir).is_err());
    assert!(Session::default().save(&dir).is_err());
    for data in [r#"{"tabs":{}}"#, r#"{"tabs":[null]}"#, r#"{"tabs":[],"native":{"wrap":"bad"}}"#, r#"{"tabs":[],"noteppSessionVersion":99}"#] {
        std::fs::write(&path, data).unwrap();
        assert_eq!(Session::load(&path).unwrap_err().kind(), std::io::ErrorKind::InvalidData);
    }

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn session_ordering_is_independent_for_each_destination() {
    let root = std::env::temp_dir().join(format!("notepp-session-paths-{}-{}", std::process::id(), ticket()));
    let (a, b) = (root.join("a.json"), root.join("b.json"));
    let (older, newer) = (ticket(), ticket());
    Session::default().save_in_order(&a, newer).unwrap();
    Session::default().save_in_order(&b, older).unwrap();
    assert!(Session::load(&a).unwrap().is_some());
    assert!(Session::load(&b).unwrap().is_some());
    std::fs::remove_dir_all(root).unwrap();
}
