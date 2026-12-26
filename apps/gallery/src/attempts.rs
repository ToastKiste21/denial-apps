//! What the decoder was asked for, and which files it could not read.

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Attempts {
    asked: RefCell<HashSet<PathBuf>>,
    no_thumbnail: HashSet<PathBuf>,
    /// Pictures the decoder could not read for the viewer.
    unreadable: HashSet<PathBuf>,
}

impl Attempts {
    /// Whether to ask for the thumbnail of `path` now: it neither failed nor
    /// is on its way.
    pub fn ask_thumbnail(&self, path: &Path) -> bool {
        !self.no_thumbnail.contains(path) && self.asked.borrow_mut().insert(path.to_path_buf())
    }

    pub fn thumbnail_read(&mut self, path: &Path) {
        self.no_thumbnail.remove(path);
    }

    pub fn thumbnail_failed(&mut self, path: PathBuf) {
        // Nobody waits for the answer about a file that has changed since.
        if self.asked.borrow().contains(&path) {
            self.no_thumbnail.insert(path);
        }
    }

    /// The viewer has the picture, so its thumbnail is worth another try.
    pub fn picture_read(&mut self, path: &Path) {
        self.unreadable.remove(path);
        if self.no_thumbnail.remove(path) {
            self.asked.borrow_mut().remove(path);
        }
    }

    pub fn picture_failed(&mut self, path: PathBuf) {
        self.unreadable.insert(path);
    }

    /// Whether `path` was tried and could not be read.
    pub fn failed(&self, path: &Path) -> bool {
        self.no_thumbnail.contains(path) || self.unreadable.contains(path)
    }

    /// The thumbnail of `path` was dropped, not the verdict on the file.
    pub fn thumbnail_dropped(&mut self, path: &Path) {
        self.asked.borrow_mut().remove(path);
    }

    /// The decoder forgot the thumbnails it had not come to.
    pub fn thumbnails_cancelled(&mut self) {
        self.asked.borrow_mut().clear();
    }

    /// The file at `path` is another one now.
    pub fn forget(&mut self, path: &Path) {
        self.asked.borrow_mut().remove(path);
        self.no_thumbnail.remove(path);
        self.unreadable.remove(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHOTO: &str = "/Pictures/a.png";

    #[test]
    fn a_picture_that_reads_after_all_is_no_longer_refused() {
        let path = Path::new(PHOTO);
        let mut attempts = Attempts::default();
        assert!(attempts.ask_thumbnail(path));
        attempts.thumbnail_failed(path.to_path_buf());
        assert!(attempts.failed(path));
        assert!(!attempts.ask_thumbnail(path));

        attempts.picture_read(path);
        assert!(!attempts.failed(path));
        assert!(attempts.ask_thumbnail(path));
    }

    #[test]
    fn a_changed_file_is_tried_again() {
        let path = Path::new(PHOTO);
        let mut attempts = Attempts::default();
        assert!(attempts.ask_thumbnail(path));
        attempts.thumbnail_failed(path.to_path_buf());
        attempts.picture_failed(path.to_path_buf());

        attempts.forget(path);
        assert!(!attempts.failed(path));
        assert!(attempts.ask_thumbnail(path));
    }

    #[test]
    fn a_late_answer_about_the_old_file_does_not_count() {
        let path = Path::new(PHOTO);
        let mut attempts = Attempts::default();
        assert!(attempts.ask_thumbnail(path));
        attempts.forget(path);
        attempts.thumbnail_failed(path.to_path_buf());
        assert!(!attempts.failed(path));
        assert!(attempts.ask_thumbnail(path));
    }
}
