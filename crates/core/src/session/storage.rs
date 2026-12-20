//! Validated session loading and recovery generations. A failed read never authorizes replacement.

use super::*;
use std::io;
use std::path::Path;

fn invalid(message: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_string())
}

impl Session {
    /// Load a session, distinguishing a first run from unreadable or damaged recovery data.
    ///
    /// # Errors
    /// Read, JSON, structural or unsupported-version errors. The file is not changed.
    pub fn load(path: &Path) -> io::Result<Option<Self>> {
        match std::fs::read(path) {
            Ok(bytes) => Self::parse(&bytes).map(Some),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn parse(bytes: &[u8]) -> io::Result<Self> {
        let root: serde_json::Value = serde_json::from_slice(bytes).map_err(invalid)?;
        if root.get("noteppSessionVersion").is_some_and(|v| v.as_u64() != Some(1)) {
            return Err(invalid("Unsupported session version; the original file has been retained"));
        }
        let entries = root.get("tabs").and_then(serde_json::Value::as_array).ok_or_else(|| invalid("Session tabs must be an array"))?;
        let (mut tabs, mut kept, mut active) = (Vec::new(), Vec::new(), 0);
        for v in entries {
            if !v.is_object() {
                return Err(invalid("Session tab must be an object"));
            }
            if let Some(t) = tab_from_json(v) {
                if v["active"].as_bool() == Some(true) {
                    active = tabs.len();
                }
                tabs.push(t);
            } else {
                kept.push(v.clone());
            }
        }
        let ex = match root.get("native") {
            Some(v) => serde_json::from_value::<Extras>(v.clone()).map_err(invalid)?,
            None => extras_from_settings(),
        };
        Ok(Self {
            tabs,
            active,
            wrap: ex.wrap,
            dark: ex.dark,
            minimap: ex.minimap,
            recent: ex.recent,
            favourites: ex.favourites,
            workspace: ex.workspace,
            tree_hidden: ex.tree_hidden,
            search_engine: ex.search_engine,
            symbols: ex.symbols,
            date_format: ex.date_format,
            kept,
            dock: ex.dock,
            floats: ex.floats,
            window: ex.window,
        })
    }

    /// The preceding valid session, retained independently of the current primary.
    pub fn backup_path(path: &Path) -> PathBuf {
        path.with_extension("json.bak")
    }

    /// Preserve a damaged primary under a unique name before a later save can replace it.
    ///
    /// # Errors
    /// Reading or preserving the original failed; no replacement is then permitted.
    pub fn preserve_failed(path: &Path) -> io::Result<PathBuf> {
        let bytes = std::fs::read(path)?;
        let copy = path.with_extension(format!("json.bad.{}.{}", std::process::id(), ticket()));
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&copy)?;
        use std::io::Write;
        file.write_all(&bytes)?;
        file.sync_all()?;
        Ok(copy)
    }

    /// Write a snapshot unless a newer one has already committed.
    ///
    /// # Errors
    /// The I/O or serialization error; the last successful ticket is unchanged on failure.
    pub fn save_in_order(&self, path: &Path, ticket: u64) -> io::Result<()> {
        let mut written = WRITTEN.lock().map_err(|_| io::Error::other("Session ordering lock failed"))?;
        if written.get(path).is_some_and(|previous| ticket <= *previous) {
            return Ok(());
        }
        self.save(path)?;
        written.insert(path.to_path_buf(), ticket);
        Ok(())
    }

    /// Atomically save, retaining the previous good generation or archiving a damaged primary first.
    ///
    /// # Errors
    /// Read, preservation, serialization or commit errors; an unreadable primary is never replaced.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let bytes = serde_json::to_vec(&self.to_json()).map_err(io::Error::other)?;
        match std::fs::read(path) {
            Ok(previous) => match Self::parse(&previous) {
                Ok(_) => crate::files::atomic_write(&Self::backup_path(path), &previous)?,
                Err(_) => {
                    Self::preserve_failed(path)?;
                }
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        crate::files::atomic_write(path, &bytes)
    }

    fn to_json(&self) -> serde_json::Value {
        let mut tabs: Vec<_> = self.tabs.iter().enumerate().map(|(i, t)| tab_to_json(i, t, i == self.active)).collect();
        for v in &self.kept {
            let mut v = v.clone();
            v["id"] = (tabs.len() + 1).into();
            v["active"] = false.into();
            tabs.push(v);
        }
        let extras = Extras {
            wrap: self.wrap,
            dark: self.dark,
            minimap: self.minimap,
            recent: self.recent.clone(),
            favourites: self.favourites.clone(),
            workspace: self.workspace.clone(),
            tree_hidden: self.tree_hidden,
            search_engine: self.search_engine,
            symbols: self.symbols,
            date_format: self.date_format.clone(),
            dock: self.dock,
            floats: self.floats.clone(),
            window: self.window,
        };
        serde_json::json!({ "noteppSessionVersion": 1, "tabs": tabs, "native": extras })
    }
}
