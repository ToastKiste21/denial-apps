//! Setting a photo as Denial's wallpaper, as Settings does: a copy goes to
//! the wallpaper folder, where Settings and the shell's picker offer it, and
//! `$XDG_STATE_HOME/denial/wallpaper`, which the shell watches, names it.
//! `wallpaper-depth` runs in the background when installed.

use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder};
use serde_json::{Value, json};

/// The shorter side of a wallpaper, in pixels, at most: enough for a phone's
/// screen held either way, and a camera's photo does not fill the shell's
/// memory.
const LONGEST_SHORT_SIDE: u32 = 2400;
const QUALITY: u8 = 92;

fn state_file() -> Option<PathBuf> {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state"))
        })
        .map(|dir| dir.join("denial/wallpaper"))
}

/// Built-in panel names (phone and laptop screens) that follow `"all"`
/// rather than keeping an external monitor override, matching Settings.
fn is_built_in_output(name: &str) -> bool {
    name.starts_with("DSI-")
        || name.starts_with("eDP-")
        || name.starts_with("LVDS-")
        || name.eq_ignore_ascii_case("Built-in")
}

/// The wallpaper folder, as Settings and the shell find it.
fn folder() -> Option<PathBuf> {
    std::env::var_os("DENIAL_WALLPAPER_DIR")
        .filter(|folder| !folder.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Pictures/Wallpapers"))
        })
}

/// `photo` as a file in the wallpaper folder: itself when it is there, else
/// a copy, upright and not larger than needed. The copy stays when the photo
/// is deleted, and says nothing of where the photo was taken.
fn in_folder(photo: &Path, folder: &Path) -> std::io::Result<PathBuf> {
    if photo.parent() == Some(folder) {
        return Ok(photo.to_path_buf());
    }
    let bytes = encoded(photo)?;
    std::fs::create_dir_all(folder)?;
    let stem = photo.file_stem().unwrap_or_default().to_string_lossy();
    for number in 0..1000 {
        let file = folder.join(match number {
            0 => format!("{stem}.jpg"),
            _ => format!("{stem} ({number}).jpg"),
        });
        match std::fs::read(&file) {
            // The same photo, set as the wallpaper before.
            Ok(there) if there == bytes => return Ok(file),
            Ok(_) => continue,
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        let temporary = folder.join(format!(".{stem}.{}.tmp", std::process::id()));
        // A link, unlike a rename, never takes another file's place.
        let written =
            std::fs::write(&temporary, &bytes).and_then(|()| std::fs::hard_link(&temporary, &file));
        let _ = std::fs::remove_file(&temporary);
        match written {
            Ok(()) => return Ok(file),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

fn encoded(photo: &Path) -> std::io::Result<Vec<u8>> {
    let mut decoder = image::ImageReader::open(photo)?
        .with_guessed_format()?
        .into_decoder()
        .map_err(Error::other)?;
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder).map_err(Error::other)?;
    picture.apply_orientation(orientation);
    let (width, height) = (picture.width(), picture.height());
    let short = width.min(height);
    if short > LONGEST_SHORT_SIDE {
        let side = |long: u32| (long as u64 * LONGEST_SHORT_SIDE as u64 / short as u64) as u32;
        picture = picture.resize_exact(side(width), side(height), FilterType::Triangle);
    }
    let mut bytes = Vec::new();
    picture
        .to_rgb8()
        .write_with_encoder(JpegEncoder::new_with_quality(&mut bytes, QUALITY))
        .map_err(Error::other)?;
    Ok(bytes)
}

/// Sets `photo` as Denial's wallpaper across the default display(s), keeping
/// existing version, dimming and external-monitor overrides intact.
pub fn set_as_wallpaper(photo: &Path) -> std::io::Result<()> {
    let canonical = std::fs::canonicalize(photo).unwrap_or_else(|_| photo.to_path_buf());
    let path = state_file().ok_or(ErrorKind::NotFound)?;
    let wallpaper = in_folder(&canonical, &folder().ok_or(ErrorKind::NotFound)?)?;
    set_in_state_file(&path, &wallpaper)?;
    if depth_installed() {
        make_depth(&wallpaper);
    }
    Ok(())
}

fn set_in_state_file(state_path: &Path, photo: &Path) -> std::io::Result<()> {
    let mut state = std::fs::read(state_path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({ "version": 5 }));

    state["all"] = json!(format!("file:{}", photo.display()));
    for key in ["outputs", "outputAlignments", "outputZooms"] {
        if let Some(map) = state.get_mut(key).and_then(Value::as_object_mut) {
            map.retain(|name, _| !is_built_in_output(name));
        }
    }
    state["alignmentX"] = json!(0.0);
    state["alignmentY"] = json!(0.0);
    state["horizontalAlignment"] = json!("center");
    state["verticalAlignment"] = json!("center");
    state["zoom"] = json!(1.0);

    if let Some(folder) = state_path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let temporary = state_path.with_extension("tmp");
    std::fs::write(&temporary, serde_json::to_vec(&state)?)?;
    std::fs::rename(&temporary, state_path)
}

fn depth_installed() -> bool {
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|folder| folder.join("wallpaper-depth").is_file())
    })
}

fn make_depth(file: &Path) {
    let started = Command::new("nice")
        .args(["-n", "19", "wallpaper-depth", "mask"])
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    match started {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Err(error) => eprintln!("gallery: starting wallpaper-depth: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_photo_is_copied_once_and_replaces_nothing() {
        let dir = std::env::temp_dir().join(format!("denial-gallery-wf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let folder = dir.join("Wallpapers");
        let photo = dir.join("beach.png");
        image::RgbImage::new(3000, 2500).save(&photo).unwrap();

        // The folder is missing, the photo is large.
        let first = in_folder(&photo, &folder).unwrap();
        assert_eq!(first, folder.join("beach.jpg"));
        assert_eq!(image::image_dimensions(&first).unwrap(), (2880, 2400));
        assert_eq!(in_folder(&photo, &folder).unwrap(), first);
        assert_eq!(in_folder(&first, &folder).unwrap(), first);

        // Another photo of that name.
        image::RgbImage::from_pixel(60, 40, image::Rgb([200, 0, 0]))
            .save(&photo)
            .unwrap();
        let second = in_folder(&photo, &folder).unwrap();
        assert_eq!(second, folder.join("beach (1).jpg"));
        assert_eq!(image::image_dimensions(&first).unwrap(), (2880, 2400));

        // No picture, no file.
        let broken = dir.join("broken.heic");
        std::fs::write(&broken, b"ftypheic").unwrap();
        assert!(in_folder(&broken, &folder).is_err());
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn writes_wallpaper_state_preserving_external_monitors() {
        let dir = std::env::temp_dir().join(format!("denial-gallery-wp-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let state_path = dir.join("wallpaper");
        std::fs::write(
            &state_path,
            serde_json::to_vec(&json!({
                "version": 5,
                "dim": 0.2,
                "outputs": { "DSI-1": "file:/old.jpg", "DP-1": "file:/desk.jpg" },
                "outputAlignments": { "DSI-1": {"x": 0.5, "y": 0.0}, "DP-1": {"x": -0.5, "y": 0.0} }
            }))
            .unwrap(),
        )
        .unwrap();

        set_in_state_file(&state_path, Path::new("/home/user/Pictures/sunset.jpg")).unwrap();
        let saved: Value =
            serde_json::from_slice(&std::fs::read(&state_path).unwrap()).unwrap();
        assert_eq!(saved["all"], json!("file:/home/user/Pictures/sunset.jpg"));
        assert_eq!(saved["dim"], json!(0.2));
        assert_eq!(saved["outputs"], json!({ "DP-1": "file:/desk.jpg" }));
        assert_eq!(
            saved["outputAlignments"],
            json!({ "DP-1": {"x": -0.5, "y": 0.0} })
        );
        assert_eq!(saved["zoom"], json!(1.0));
        assert!(saved.get("outputZooms").is_none(), "{saved}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
