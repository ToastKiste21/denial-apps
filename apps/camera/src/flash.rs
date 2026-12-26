//! What the flash does for photos. The choice stays across restarts, in
//! `$XDG_STATE_HOME/denial/camera/flash`, for the camera and the one over the
//! lock screen alike.

use std::path::{Path, PathBuf};

use braun::proto::{LIGHT_AUTO, LIGHT_FLASH, LIGHT_OFF};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Flash {
    #[default]
    Off,
    /// In the dark only. An older braun, which does not know it, leaves the
    /// lamp off.
    Auto,
    On,
}

impl Flash {
    const ALL: [Flash; 3] = [Flash::Off, Flash::Auto, Flash::On];

    /// What a tap on the button turns it to.
    pub fn next(self) -> Self {
        match self {
            Flash::Off => Flash::Auto,
            Flash::Auto => Flash::On,
            Flash::On => Flash::Off,
        }
    }

    /// As braun numbers it.
    pub fn light(self) -> u8 {
        match self {
            Flash::Off => LIGHT_OFF,
            Flash::Auto => LIGHT_AUTO,
            Flash::On => LIGHT_FLASH,
        }
    }

    /// What the camera says of it, in English.
    pub fn says(self) -> &'static str {
        match self {
            Flash::Off => "Flash off",
            Flash::Auto => "Flash automatic",
            Flash::On => "Flash on",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Flash::Off => "off",
            Flash::Auto => "auto",
            Flash::On => "on",
        }
    }

    /// The choice kept; off without one.
    pub fn load() -> Self {
        path().map_or(Flash::Off, |path| Self::read(&path))
    }

    pub fn save(self) {
        if let Some(path) = path()
            && let Err(error) = self.write(&path)
        {
            eprintln!("camera: saving {}: {error}", path.display());
        }
    }

    fn read(path: &Path) -> Self {
        let kept = std::fs::read_to_string(path).unwrap_or_default();
        Self::ALL.into_iter().find(|flash| flash.name() == kept.trim()).unwrap_or_default()
    }

    fn write(self, path: &Path) -> std::io::Result<()> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        // Written beside and renamed over, so a crash never leaves half a file.
        let temporary = path.with_extension("new");
        std::fs::write(&temporary, self.name())?;
        std::fs::rename(&temporary, path)
    }
}

fn path() -> Option<PathBuf> {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")))
        .map(|state| state.join("denial/camera/flash"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tap_goes_from_off_over_automatic_to_on() {
        let mut flash = Flash::default();
        let lights = [(); 4].map(|()| {
            let light = flash.light();
            flash = flash.next();
            light
        });
        assert_eq!(lights, [LIGHT_OFF, LIGHT_AUTO, LIGHT_FLASH, LIGHT_OFF]);
    }

    #[test]
    fn the_choice_is_kept() {
        let folder = std::env::temp_dir().join(format!("camera-flash-{}", std::process::id()));
        let path = folder.join("denial/camera/flash");
        assert_eq!(Flash::read(&path), Flash::Off);
        for flash in Flash::ALL {
            flash.write(&path).unwrap();
            assert_eq!(Flash::read(&path), flash);
        }
        std::fs::write(&path, "blinding").unwrap();
        assert_eq!(Flash::read(&path), Flash::Off);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn all_it_says_is_translated() {
        for flash in Flash::ALL {
            for table in [crate::words::CHINESE, crate::words::GERMAN] {
                assert!(table.iter().any(|(english, _)| *english == flash.says()), "{flash:?}");
            }
        }
    }
}
