//! Strict session replacement and recovery from the last valid snapshot.

use super::Session;
use std::io::Write;
use std::path::Path;

pub(super) fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", path.extension().unwrap_or_default().to_string_lossy()));
    let outcome = (|| {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, path)
    })();
    if outcome.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    outcome
}

impl Session {
    /// Restore the primary session, or a valid previous snapshot with a warning.
    ///
    /// # Errors
    /// Reports failure when neither the primary nor the previous snapshot can be read.
    pub fn recover(path: &Path) -> std::io::Result<(Option<Self>, Option<String>)> {
        match Self::load_checked(path) {
            Ok(Some(session)) => Ok((Some(session), None)),
            primary => {
                let backup = path.with_extension("json.bak");
                match Self::load_checked(&backup)? {
                    Some(session) => Ok((
                        Some(session),
                        Some(format!("Recovered the previous session from {}. The latest session was missing or unreadable.", backup.display())),
                    )),
                    None => primary.map(|session| (session, None)),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corrupt_primary_recovers_without_replacing_the_good_backup() {
        let dir = std::env::temp_dir().join(format!("notepp-recovery-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("session.json");
        let first = Session { date_format: "first".into(), ..Session::default() };
        let second = Session { date_format: "second".into(), ..Session::default() };
        first.save(&path).unwrap();
        second.save(&path).unwrap();
        std::fs::write(&path, "{broken").unwrap();
        assert!(Session::load_checked(&path).is_err());
        let (recovered, warning) = Session::recover(&path).unwrap();
        assert_eq!(recovered, Some(first.clone()));
        assert!(warning.is_some());
        second.save(&path).unwrap();
        assert_eq!(Session::load(&path.with_extension("json.bak")), Some(first));
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_file(path.with_extension("json.bak")).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
