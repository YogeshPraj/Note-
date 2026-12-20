//! Retryable import: never overwrite independently configured preferences or mark a partial import complete.

use std::io;
use std::path::Path;

/// Import preferences from earlier native builds, filling only missing settings.
///
/// # Errors
/// Any required read, parse, copy, settings write or marker write failed. The next launch retries.
pub fn migrate_legacy_native() -> io::Result<()> {
    migrate(&super::app_data().join("notepp-native"), &super::config_dir())
}

fn optional(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn settings(path: &Path) -> io::Result<serde_json::Map<String, serde_json::Value>> {
    let Some(bytes) = optional(path)? else { return Ok(serde_json::Map::new()) };
    match serde_json::from_slice(&bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))? {
        serde_json::Value::Object(map) => Ok(map),
        _ => Err(io::Error::new(io::ErrorKind::InvalidData, format!("{} is not a settings object", path.display()))),
    }
}

fn migrate(legacy: &Path, dir: &Path) -> io::Result<()> {
    if !legacy.try_exists()? || dir.join(".native-imported").try_exists()? {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    let destination = dir.join("contextmenu.txt");
    if !destination.try_exists()?
        && let Some(menu) = optional(&legacy.join("contextmenu.txt"))?
    {
        crate::files::atomic_write(&destination, &menu)?;
    }
    let path = dir.join("settings.json");
    let mut current = settings(&path)?;
    if !current.contains_key("font") {
        let old = settings(&legacy.join("settings.json"))?;
        if !old.is_empty() {
            for (key, value) in old {
                current.entry(key).or_insert(value);
            }
            crate::files::atomic_write(&path, &serde_json::to_vec_pretty(&current).map_err(io::Error::other)?)?;
        }
    }
    crate::files::atomic_write(&dir.join(".native-imported"), b"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_import_is_retryable_and_preserves_existing_preferences() {
        let root = std::env::temp_dir().join(format!("notepp-migration-{}-{}", std::process::id(), super::super::ticket()));
        let (old, new) = (root.join("old"), root.join("new"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(old.join("settings.json"), br#"{"font":"old","tab_width":8}"#).unwrap();
        std::fs::write(new.join("settings.json"), br#"{"tab_width":2}"#).unwrap();
        std::fs::create_dir(old.join("contextmenu.txt")).unwrap();
        assert!(migrate(&old, &new).is_err());
        assert!(!new.join(".native-imported").exists());
        assert_eq!(settings(&new.join("settings.json")).unwrap()["tab_width"], 2);
        std::fs::remove_dir(old.join("contextmenu.txt")).unwrap();
        std::fs::write(old.join("contextmenu.txt"), b"old menu").unwrap();
        let mut permissions = std::fs::metadata(new.join("settings.json")).unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(new.join("settings.json"), permissions.clone()).unwrap();
        assert!(migrate(&old, &new).is_err());
        assert!(!new.join(".native-imported").exists());
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        std::fs::set_permissions(new.join("settings.json"), permissions).unwrap();
        migrate(&old, &new).unwrap();
        let result = settings(&new.join("settings.json")).unwrap();
        assert_eq!(result["font"], "old");
        assert_eq!(result["tab_width"], 2);
        std::fs::write(old.join("contextmenu.txt"), b"changed").unwrap();
        migrate(&old, &new).unwrap();
        assert_eq!(std::fs::read(new.join("contextmenu.txt")).unwrap(), b"old menu");
        std::fs::remove_dir_all(root).unwrap();
    }
}
