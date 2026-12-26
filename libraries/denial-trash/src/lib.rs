//! The Trash of the FreeDesktop specification, `~/.local/share/Trash`, for
//! the apps that delete: Files, which also brings things back from it, and
//! Gallery. What is put here keeps its place of origin beside it.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

/// The user's Trash.
pub fn root() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .map(|data| data.join("Trash"))
}

/// A place in the Trash kept for one thing: `info` is written and says where
/// it came from, `file` is where it goes.
#[derive(Debug)]
pub struct Place {
    pub file: PathBuf,
    pub info: PathBuf,
}

impl Place {
    /// Gives the place up; nothing was put there.
    pub fn give_up(self) {
        let _ = fs::remove_file(self.info);
    }
}

/// Keeps a place in `trash` for `source`, under its own name or a numbered
/// one when that is taken.
pub fn reserve(trash: &Path, source: &Path) -> io::Result<Place> {
    let (files, infos) = (trash.join("files"), trash.join("info"));
    for folder in [trash, &files, &infos] {
        make_private(folder)?;
    }
    let source = std::path::absolute(source)?;
    let name = source.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    for attempt in 0u32..10_000 {
        let name = numbered(name.as_bytes(), attempt);
        let file = files.join(&name);
        let mut info_name = name;
        info_name.push(".trashinfo");
        let info = infos.join(info_name);
        if file.symlink_metadata().is_ok() {
            continue;
        }
        let mut out = match OpenOptions::new().write(true).create_new(true).open(&info) {
            Ok(out) => out,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        let place = Place { file, info };
        let text = format!(
            "[Trash Info]\nPath={}\nDeletionDate={}\n",
            encoded(&source),
            now()
        );
        return match out.write_all(text.as_bytes()) {
            Ok(()) => Ok(place),
            Err(error) => {
                place.give_up();
                Err(error)
            }
        };
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// Moves the file `source` to the user's Trash and says where it lies now.
/// It is never deleted instead: when it cannot be moved it stays.
pub fn put(source: &Path) -> io::Result<PathBuf> {
    put_in(&root().ok_or(io::ErrorKind::NotFound)?, source)
}

fn put_in(trash: &Path, source: &Path) -> io::Result<PathBuf> {
    source.symlink_metadata()?;
    let place = reserve(trash, source)?;
    match fs::rename(source, &place.file) {
        Ok(()) => Ok(place.file),
        Err(error) if error.raw_os_error() == Some(libc::EXDEV) => {
            // From a card or a stick: a whole copy first, then the original.
            let copied =
                fs::copy(source, &place.file).and_then(|_| File::open(&place.file)?.sync_all());
            if let Err(error) = copied {
                let _ = fs::remove_file(&place.file);
                place.give_up();
                return Err(error);
            }
            if let Err(error) = fs::remove_file(source) {
                let _ = fs::remove_file(&place.file);
                place.give_up();
                return Err(error);
            }
            Ok(place.file)
        }
        Err(error) => {
            place.give_up();
            Err(error)
        }
    }
}

/// `name`, or with a number before its ending: `photo.jpg`, `photo.1.jpg`.
fn numbered(name: &[u8], attempt: u32) -> OsString {
    if attempt == 0 {
        return OsString::from_vec(name.to_vec());
    }
    let dot = match name.iter().rposition(|byte| *byte == b'.') {
        Some(at) if at > 0 => at,
        _ => name.len(),
    };
    let mut out = name[..dot].to_vec();
    out.extend_from_slice(format!(".{attempt}").as_bytes());
    out.extend_from_slice(&name[dot..]);
    OsString::from_vec(out)
}

/// Makes a folder nobody else reads, as the specification asks.
fn make_private(folder: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)
}

/// `path` as a `.trashinfo` writes it.
fn encoded(path: &Path) -> String {
    let mut out = String::new();
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The local time, as a `.trashinfo` writes it.
fn now() -> String {
    // SAFETY: `tm` is plain data; time and localtime_r only fill in ours.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        let secs = libc::time(std::ptr::null_mut());
        libc::localtime_r(&secs, &mut tm);
        tm
    };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("denial-trash-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_file_moves_and_keeps_its_origin() {
        let dir = scratch("put");
        let (trash, photo) = (dir.join("Trash"), dir.join("Ä b.jpg"));
        fs::write(&photo, b"one").unwrap();
        let there = put_in(&trash, &photo).unwrap();
        assert!(!photo.exists());
        assert_eq!(fs::read(&there).unwrap(), b"one");
        let info = fs::read_to_string(trash.join("info/Ä b.jpg.trashinfo")).unwrap();
        let path = format!("Path={}/%C3%84%20b.jpg\n", dir.display());
        assert!(
            info.starts_with("[Trash Info]\n") && info.contains(&path),
            "{info}"
        );

        // A second one of the same name does not take the first one's place.
        fs::write(&photo, b"two").unwrap();
        let second = put_in(&trash, &photo).unwrap();
        assert_eq!(second.file_name().unwrap(), "Ä b.1.jpg");
        assert_eq!(fs::read(&there).unwrap(), b"one");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn what_cannot_be_moved_stays_and_leaves_no_trace() {
        let dir = scratch("stay");
        let trash = dir.join("Trash");
        assert!(put_in(&trash, &dir.join("gone.jpg")).is_err());
        // Nothing fits into itself: the Trash forgets that it was asked.
        assert!(put_in(&trash, &dir).is_err());
        assert!(dir.is_dir());
        assert_eq!(fs::read_dir(trash.join("info")).unwrap().count(), 0);
        fs::remove_dir_all(&trash).unwrap();
        // The Trash cannot be made here: the file must not be deleted.
        fs::write(&trash, b"in the way").unwrap();
        let photo = dir.join("a.jpg");
        fs::write(&photo, b"one").unwrap();
        assert!(put_in(&trash, &photo).is_err());
        assert_eq!(fs::read(&photo).unwrap(), b"one");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn numbers_go_before_the_ending() {
        assert_eq!(numbered(b"a.tar.gz", 2), "a.tar.2.gz");
        assert_eq!(numbered(b"notes", 1), "notes.1");
        assert_eq!(numbered(b".profile", 1), ".profile.1");
    }
}
