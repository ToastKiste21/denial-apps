//! What a photo says about itself: which way up it was taken and when, as an
//! EXIF segment right after the JPEG's start. braun's photos are upright for
//! a phone held upright and carry none. The place a photo was taken at never
//! goes in, nor anything else.

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;

/// The EXIF orientation of a picture to turn `degrees` clockwise when shown.
pub fn orientation(degrees: u32) -> u16 {
    match degrees % 360 / 90 {
        0 => 1,
        1 => 6,
        2 => 3,
        _ => 8,
    }
}

/// An APP1 segment with `orientation` and `taken`, the local time as EXIF
/// writes it ("2026:12:26 09:05:00"): a little-endian TIFF.
fn segment(orientation: u16, taken: &str) -> Vec<u8> {
    const ASCII: u16 = 2;
    const SHORT: u16 = 3;
    const LONG: u16 = 4;
    const UNDEFINED: u16 = 7;
    // A directory: its count, 12 bytes an entry, and where the next one is.
    const FIRST: u32 = 8;
    const SECOND: u32 = FIRST + 2 + 3 * 12 + 4;
    const DATE: u32 = SECOND + 2 + 3 * 12 + 4;
    let mut date = taken.as_bytes().to_vec();
    date.push(0);
    // Each entry has its own: some readers take a shared one for a fault.
    let length = date.len() as u32;
    let mut tiff = Vec::from(*b"II*\0");
    tiff.extend(FIRST.to_le_bytes());
    let mut directory = |entries: [(u16, u16, u32, u32); 3]| {
        tiff.extend((entries.len() as u16).to_le_bytes());
        for (tag, kind, count, value) in entries {
            tiff.extend(tag.to_le_bytes());
            tiff.extend(kind.to_le_bytes());
            tiff.extend(count.to_le_bytes());
            tiff.extend(value.to_le_bytes());
        }
        tiff.extend(0u32.to_le_bytes());
    };
    directory([
        (0x0112, SHORT, 1, orientation.into()),
        // When the file was last changed, which is when it was taken.
        (0x0132, ASCII, length, DATE),
        // Where the second directory is.
        (0x8769, LONG, 1, SECOND),
    ]);
    directory([
        (0x9000, UNDEFINED, 4, u32::from_le_bytes(*b"0232")),
        // When the photo was taken, and when it became a file.
        (0x9003, ASCII, length, DATE + length),
        (0x9004, ASCII, length, DATE + 2 * length),
    ]);
    tiff.extend(date.repeat(3));
    let mut segment = vec![0xff, 0xe1];
    segment.extend(((2 + 6 + tiff.len()) as u16).to_be_bytes());
    segment.extend(b"Exif\0\0");
    segment.extend(tiff);
    segment
}

/// Moves the finished JPEG `from` to `to` with `orientation` and `taken` in
/// it. The photo comes first: where that cannot be written, it moves as it
/// is.
pub fn keep(from: &Path, to: &Path, orientation: u16, taken: &str) -> io::Result<()> {
    let marked = to.with_extension("jpg.marked.partial");
    match write_marked(from, &marked, orientation, taken).and_then(|()| std::fs::rename(&marked, to)) {
        Ok(()) => {
            let _ = std::fs::remove_file(from);
            Ok(())
        }
        Err(error) => {
            eprintln!("camera: {} stays without its date: {error}", to.display());
            let _ = std::fs::remove_file(&marked);
            std::fs::rename(from, to)
        }
    }
}

fn write_marked(from: &Path, to: &Path, orientation: u16, taken: &str) -> io::Result<()> {
    let mut photo = File::open(from)?;
    let mut start = [0; 2];
    photo.read_exact(&mut start)?;
    if start != [0xff, 0xd8] {
        return Err(io::Error::other("not a JPEG"));
    }
    let mut marked = File::create(to)?;
    marked.write_all(&start)?;
    marked.write_all(&segment(orientation, taken))?;
    io::copy(&mut photo, &mut marked)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_segment_is_laid_out_as_it_says() {
        let segment = segment(6, "2026:12:26 09:05:00");
        assert_eq!(usize::from(u16::from_be_bytes([segment[2], segment[3]])), segment.len() - 2);
        let tiff = &segment[10..];
        let word = |at: usize| u32::from_le_bytes(tiff[at..at + 4].try_into().unwrap()) as usize;
        let entry = |directory: usize, ix: usize| {
            let at = directory + 2 + ix * 12;
            (u16::from_le_bytes([tiff[at], tiff[at + 1]]), word(at + 8))
        };
        assert_eq!(entry(word(4), 0), (0x0112, 6));
        let (tag, second) = entry(word(4), 2);
        assert_eq!(tag, 0x8769);
        for (tag, date) in [entry(word(4), 1), entry(second, 1), entry(second, 2)] {
            assert!([0x0132, 0x9003, 0x9004].contains(&tag));
            assert_eq!(&tiff[date..date + 20], b"2026:12:26 09:05:00\0");
        }
        assert_eq!(entry(second, 2).1 + 20, tiff.len());
        // Three entries each, and none of them the directory of a place.
        assert_eq!((tiff[word(4)], tiff[second]), (3, 3));
        assert!((0..3).all(|ix| entry(word(4), ix).0 != 0x8825));
    }

    #[test]
    fn a_photo_that_cannot_be_marked_is_kept_as_it_is() {
        let folder = std::env::temp_dir().join(format!("camera-exif-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (from, to) = (folder.join("a.jpg.partial"), folder.join("a.jpg"));
        std::fs::write(&from, b"no JPEG").unwrap();
        keep(&from, &to, 6, "2026:12:26 09:05:00").unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"no JPEG");
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
