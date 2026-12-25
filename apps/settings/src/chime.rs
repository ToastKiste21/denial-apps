//! The sounds Denial's shell plays for its notifications: files it installs,
//! one for each word `notifications.sound` takes. The shell plays them when a
//! notification arrives; Settings plays one so it can be heard as it is
//! picked.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::presence::Presence;

const FOLDER: &str = "/usr/share/denial/sounds/notifications";

/// Whether Denial's sounds are installed.
pub fn available() -> bool {
    static SOUNDS: Presence = Presence::new(FOLDER);
    SOUNDS.get()
}

/// The file of `word`; None for silence.
fn file(folder: &Path, word: &str) -> Option<PathBuf> {
    (word != "none").then(|| folder.join(word).with_extension("wav"))
}

/// Plays the sound of `word` to its end; blocks.
pub fn play(word: &str) {
    static SAID: AtomicBool = AtomicBool::new(false);
    let Some(file) = file(Path::new(FOLDER), word) else {
        return;
    };
    let played = Command::new("pw-play")
        .arg("--media-role=Notification")
        .arg(&file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let why = match played {
        Ok(status) if status.success() => return,
        Ok(status) => status.to_string(),
        Err(error) => error.to_string(),
    };
    if !SAID.swap(true, Ordering::Relaxed) {
        eprintln!("settings: playing {}: {why}", file.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_names_its_file_and_none_is_silence() {
        let folder = Path::new("/sounds");
        assert_eq!(file(folder, "glass"), Some("/sounds/glass.wav".into()));
        assert_eq!(file(folder, "none"), None);
    }
}
