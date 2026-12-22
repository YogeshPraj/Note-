use notepp_core::{
    commands as c,
    keymap::KeyMap,
    main_menu,
    menu::{Entry as CoreEntry, MenuSpec},
};
use notepp_ui_gpui::contract::menu::Entry;
use std::path::PathBuf;

pub(super) struct Dynamic<'a> {
    pub recent: &'a [PathBuf],
    pub favourites: &'a [PathBuf],
    pub titles: &'a [String],
    pub active: usize,
    pub favourite: bool,
    pub can_toggle: bool,
    pub can_restore: bool,
}

pub(super) fn live(name: &str, menu: &MenuSpec, data: &Dynamic<'_>) -> MenuSpec {
    match name.replace('&', "").as_str() {
        "Favourites" => {
            let label = if data.favourite { "&Remove Current Tab from Favourites" } else { "&Add Current Tab to Favourites" };
            let mut menu = MenuSpec::new().item_if(c::ID_FAV_TOGGLE, label, data.can_toggle).sep();
            append_paths(&mut menu, data.favourites, c::ID_FAV_BASE, "(no favourites yet)");
            menu
        }
        "Window" => {
            let mut menu = menu.clone();
            if !data.titles.is_empty() {
                menu = menu.sep();
            }
            for (index, title) in data.titles.iter().take(9).enumerate() {
                menu = menu.check(c::ID_WINDOW_DOC_BASE + index, &format!("&{} {}", index + 1, title.replace('&', "&&")), index == data.active);
            }
            menu
        }
        _ => rewrite(menu, data),
    }
}

fn rewrite(menu: &MenuSpec, data: &Dynamic<'_>) -> MenuSpec {
    let mut updated = MenuSpec::new();
    for entry in menu.entries() {
        let mut entry = entry.clone();
        match &mut entry {
            CoreEntry::Sub { label, menu } if label == "&Recent Files" => {
                let mut recent = MenuSpec::new();
                append_paths(&mut recent, data.recent, c::ID_RECENT_BASE, "(no recent files)");
                *menu = recent.sep().item_if(c::ID_OPEN_ALL_RECENT, "Open All Recent Files", !data.recent.is_empty()).item_if(
                    c::ID_RECENT_CLEAR,
                    "Empty Recent Files List",
                    !data.recent.is_empty(),
                );
            }
            CoreEntry::Sub { menu, .. } => *menu = rewrite(menu, data),
            CoreEntry::Item { id, enabled, .. } if *id == c::ID_RESTORE_CLOSED => *enabled = data.can_restore,
            _ => {}
        }
        updated.push(entry);
    }
    updated
}

fn append_paths(menu: &mut MenuSpec, paths: &[PathBuf], base: usize, empty: &str) {
    if paths.is_empty() {
        menu.push(CoreEntry::Item { id: 0, label: empty.into(), enabled: false, check: None, swatch: None });
    }
    for (index, path) in paths.iter().take(100).enumerate() {
        let number = if index < 9 { format!("&{}", index + 1) } else { (index + 1).to_string() };
        menu.push(CoreEntry::Item {
            id: base + index,
            label: format!("{number}: {}", path.display().to_string().replace('&', "&&")),
            enabled: true,
            check: None,
            swatch: None,
        });
    }
}

pub(super) fn build() -> Vec<(String, MenuSpec)> {
    main_menu::set_keymap(&KeyMap::build(&std::collections::BTreeMap::default()));
    let (bar, menus) = main_menu::build_menus();
    main_menu::fill_file_menu(&menus, &[], false);
    main_menu::fill_favourites_menu(menus.favourites, &[], false, false);
    main_menu::fill_window_menu(menus.window, &[], 0);
    bar.into_iter().map(|(label, menu)| (label, main_menu::spec(menu).tidy())).collect()
}

pub(super) fn entries(menu: &MenuSpec, keys: &KeyMap, enabled: &impl Fn(usize) -> bool, checked: &impl Fn(usize) -> Option<bool>) -> Vec<Entry> {
    menu.entries()
        .iter()
        .map(|entry| match entry {
            notepp_core::menu::Entry::Item { id, label, enabled: available, check, swatch } => {
                Entry::item(*id, &effective_label(*id, label, keys), *available && enabled(*id), check.map(|initial| checked(*id).unwrap_or(initial)))
                    .with_swatch(*swatch)
            }
            notepp_core::menu::Entry::Sep => Entry::Sep,
            notepp_core::menu::Entry::Sub { label, menu } => Entry::sub(label, entries(menu, keys, enabled, checked)),
        })
        .collect()
}

fn effective_label(id: usize, label: &str, keys: &KeyMap) -> String {
    let name = label.split_once('\t').map_or(label, |(name, _)| name);
    keys.chord(id)
        .filter(|chord| !crate::commands::shadowed(keys, *chord))
        .map_or_else(|| name.into(), |chord| format!("{name}\t{}", notepp_core::shortcuts::format(&chord)))
}

pub(super) fn containing(menu: &MenuSpec, command: usize) -> Option<&MenuSpec> {
    for entry in menu.entries() {
        match entry {
            notepp_core::menu::Entry::Sub { menu, .. } => {
                if let Some(found) = containing(menu, command) {
                    return Some(found);
                }
            }
            notepp_core::menu::Entry::Item { id, .. } if *id == command => return Some(menu),
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use notepp_core::commands as c;

    #[test]
    fn original_nested_menu_data_keeps_labels_and_applies_live_command_state() {
        let menu = MenuSpec::new().sub("Text", MenuSpec::new().item(c::ID_NEW, "&New\tCtrl+N").check(c::ID_THEME, "&Dark Mode", false)).swatch(
            c::ID_TAB_COLOR_CUSTOM,
            "Custom colour",
            (12, 34, 56),
            true,
        );
        let keys = KeyMap::build(&[(c::ID_NEW.to_string(), "Ctrl+Alt+Shift+N".into())].into());
        let converted = entries(&menu, &keys, &|id| id != c::ID_NEW, &|id| (id == c::ID_THEME).then_some(true));
        let Entry::Sub { label, items } = &converted[0] else { panic!("Nested menu lost") };
        assert_eq!(label, "Text");
        let Entry::Item(new) = &items[0] else { panic!("Command lost") };
        assert_eq!((&*new.label, &*new.accel, new.enabled), ("&New", "Ctrl+Alt+Shift+N", false));
        let Entry::Item(theme) = &items[1] else { panic!("Switch lost") };
        assert_eq!(theme.check, Some(true));
        let Entry::Item(colour) = &converted[1] else { panic!("Swatch lost") };
        assert_eq!(colour.swatch, Some((12, 34, 56)));
    }

    #[test]
    fn generated_menu_commands_use_effective_overrides_not_literal_hints() {
        let id = 3140;
        let label = "Tab 1\tAlt+1";
        assert_eq!(effective_label(id, label, &KeyMap::build(&std::collections::BTreeMap::default())), "Tab 1");
        let keys = KeyMap::build(&[(id.to_string(), "Ctrl+Alt+1".into())].into());
        assert_eq!(effective_label(id, label, &keys), "Tab 1\tCtrl+Alt+1");
        let keys = KeyMap::build(&[(id.to_string(), String::new())].into());
        assert_eq!(effective_label(id, label, &keys), "Tab 1");
    }

    #[test]
    fn live_lists_replace_empty_placeholders_without_mutating_cached_menus() {
        let cached = MenuSpec::new().sub("&Recent Files", MenuSpec::new().item_if(0, "(no recent files)", false));
        let paths = [PathBuf::from("A&B.txt")];
        let mut data = Dynamic { recent: &paths, favourites: &paths, titles: &[], active: 0, favourite: false, can_toggle: true, can_restore: true };
        let populated = live("&File", &cached, &data);
        let CoreEntry::Sub { menu, .. } = &populated.entries()[0] else { panic!("Recent submenu lost") };
        let CoreEntry::Item { id, label, enabled, .. } = &menu.entries()[0] else { panic!("Recent item lost") };
        assert_eq!((*id, label.as_str(), *enabled), (c::ID_RECENT_BASE, "&1: A&&B.txt", true));
        data.recent = &[];
        let cleared = live("&File", &cached, &data);
        assert!(!cleared.ids().into_iter().any(|id| id == c::ID_RECENT_BASE));
        assert!(!cached.ids().into_iter().any(|id| id == c::ID_RECENT_BASE));
        let favourites = live("F&avourites", &cached, &data);
        assert!(favourites.ids().into_iter().any(|id| id == c::ID_FAV_BASE));
    }
}
