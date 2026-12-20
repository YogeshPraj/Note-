use std::{
    collections::VecDeque,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};

use super::{MAX_FILE_BYTES, MAX_LIBRARY_BYTES, MAX_LINE_BYTES, MAX_NOTES, Progress, Snapshot, io_error, limit_error, metadata};
use crate::error::Error;

pub(super) fn snapshot(root: &Path, progress: &Progress) -> Result<Snapshot, Error> {
    progress.check()?;
    let mut snapshot = Snapshot { root: root.to_path_buf(), folders: Vec::new(), notes: Vec::new() };
    let (mut queue, mut bytes) = (VecDeque::from([PathBuf::new()]), 0usize);
    while let Some(relative) = queue.pop_front() {
        for entry in entries(&root.join(&relative), progress)? {
            progress.check()?;
            progress.entries.fetch_add(1, Ordering::Relaxed);
            if entry.file_name().as_encoded_bytes().starts_with(b".") {
                continue;
            }
            let path = entry.path();
            let kind = entry.file_type().map_err(|error| io_error(&path, &error))?;
            let relative = relative.join(entry.file_name());
            if kind.is_dir() {
                snapshot.folders.push(relative.clone());
                queue.push_back(relative);
            } else if kind.is_file() && is_markdown(&path) {
                if snapshot.notes.len() == MAX_NOTES {
                    return Err(limit_error(&path, "at most 8000 Markdown notes"));
                }
                let text = read(&path, progress)?;
                bytes = checked_total(bytes, text.len(), &path)?;
                snapshot.notes.push(metadata::note(&relative, text, progress)?);
                progress.notes.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
    progress.check()?;
    snapshot.notes.sort_by(|a, b| a.path.cmp(&b.path));
    snapshot.folders.sort();
    Ok(snapshot)
}

fn entries(directory: &Path, progress: &Progress) -> Result<Vec<fs::DirEntry>, Error> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(directory).map_err(|error| io_error(directory, &error))? {
        progress.check()?;
        entries.push(entry.map_err(|error| io_error(directory, &error))?);
    }
    entries.sort_by_key(fs::DirEntry::file_name);
    Ok(entries)
}

fn is_markdown(path: &Path) -> bool {
    path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
}

fn read(path: &Path, progress: &Progress) -> Result<String, Error> {
    let mut file = File::open(path).map_err(|error| io_error(path, &error))?;
    let mut bytes = Vec::new();
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        progress.check()?;
        let read = file.read(&mut chunk).map_err(|error| io_error(path, &error))?;
        if read == 0 {
            break;
        }
        if bytes.len() + read > MAX_FILE_BYTES {
            return Err(limit_error(path, "at most 8 MiB per note"));
        }
        bytes.extend_from_slice(&chunk[..read]);
    }
    let text = String::from_utf8(bytes).map_err(|error| Error::Corrupt(format!("Library note {} is not valid UTF-8: {error}", path.display())))?;
    validate_lines(&text, path)?;
    Ok(text)
}

fn validate_lines(text: &str, path: &Path) -> Result<(), Error> {
    if text.split(['\r', '\n']).any(|line| line.len() > MAX_LINE_BYTES) {
        return Err(limit_error(path, "at most 64 KiB of UTF-8 per line"));
    }
    Ok(())
}

fn checked_total(total: usize, added: usize, path: &Path) -> Result<usize, Error> {
    let next = total.checked_add(added).filter(|&bytes| bytes <= MAX_LIBRARY_BYTES);
    next.ok_or_else(|| limit_error(path, "at most 64 MiB of Markdown source per snapshot"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aggregate_limit_accepts_boundary_and_rejects_overflow() {
        let path = Path::new("note.md");
        assert_eq!(checked_total(MAX_LIBRARY_BYTES - 1, 1, path).unwrap(), MAX_LIBRARY_BYTES);
        assert!(checked_total(MAX_LIBRARY_BYTES, 1, path).is_err());
        assert!(checked_total(usize::MAX, 1, path).is_err());
    }
}
