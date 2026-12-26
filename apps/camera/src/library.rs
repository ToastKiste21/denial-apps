//! The photos in ~/Pictures/Camera, newest first, and their images for the
//! gallery: square thumbnails, cached in ~/.cache/denial-camera/thumbnails,
//! screen-sized photos, and the whole photo while it is zoomed, decoded on a
//! thread of their own so the window never waits for a JPEG.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::RenderImage;
use image::metadata::Orientation;
use image::{DynamicImage, Frame, ImageDecoder, ImageReader, ImageResult, RgbImage, RgbaImage};

/// Side of a thumbnail, px: a third of the 12R's width.
const THUMBNAIL: u32 = 420;
/// Longest side of a photo as the viewer shows it, px.
const SCREEN: u32 = 2048;
const THUMBNAIL_QUALITY: u8 = 85;

#[derive(Debug, PartialEq)]
pub enum Request {
    Thumbnail(PathBuf),
    Screen(PathBuf),
    Full(PathBuf),
}

pub enum Loaded {
    Thumbnail(PathBuf, Arc<RenderImage>),
    Screen(PathBuf, Arc<RenderImage>),
    Full(PathBuf, Arc<RenderImage>),
    Failed(PathBuf),
}

pub fn folder() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("HOME")?).join("Pictures/Camera"))
}

/// The photos, newest first: their names are their date and time.
pub fn photos() -> Vec<PathBuf> {
    let Some(folder) = folder() else {
        return Vec::new();
    };
    let mut photos: Vec<PathBuf> = std::fs::read_dir(folder)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|extension| extension == "jpg"))
                .collect()
        })
        .unwrap_or_default();
    photos.sort_by(|a, b| b.cmp(a));
    photos
}

/// Removes `photo` and its thumbnail. The raw kept beside it, if any, stays:
/// it belongs to the tuning work, not to the gallery.
pub fn delete(photo: &Path) -> std::io::Result<()> {
    std::fs::remove_file(photo)?;
    if let Some(thumbnail) = thumbnail_path(photo) {
        let _ = std::fs::remove_file(thumbnail);
    }
    Ok(())
}

fn thumbnail_path(photo: &Path) -> Option<PathBuf> {
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))?;
    Some(cache.join("denial-camera/thumbnails").join(photo.file_name()?))
}

/// What is asked for and not yet decoded.
#[derive(Default)]
struct Queue {
    full: Option<PathBuf>,
    screens: VecDeque<PathBuf>,
    thumbnails: Vec<PathBuf>,
}

impl Queue {
    fn take(&mut self, request: Request) {
        match request {
            Request::Full(path) => self.full = Some(path),
            Request::Screen(path) => self.screens.push_back(path),
            Request::Thumbnail(path) => {
                // Asked for again after it was let go: once is enough.
                self.thumbnails.retain(|asked| *asked != path);
                self.thumbnails.push(path);
            }
        }
    }

    /// The zoomed photo first, then screen photos, as someone is looking at
    /// them, then thumbnails, the last asked for first: those are the ones
    /// on the screen now. Only the latest zoomed photo counts.
    fn next(&mut self) -> Option<Request> {
        let full = self.full.take().map(Request::Full);
        full.or_else(|| self.screens.pop_front().map(Request::Screen))
            .or_else(|| self.thumbnails.pop().map(Request::Thumbnail))
    }

    fn is_empty(&self) -> bool {
        self.full.is_none() && self.screens.is_empty() && self.thumbnails.is_empty()
    }
}

/// Serves `requests` until the window goes away.
pub fn run(requests: async_channel::Receiver<Request>, loaded: async_channel::Sender<Loaded>) {
    let mut queue = Queue::default();
    loop {
        let wait = queue.is_empty();
        let next = if wait {
            requests.recv_blocking().ok()
        } else {
            requests.try_recv().ok()
        };
        match next {
            Some(request) => queue.take(request),
            None if wait => return,
            None => {}
        }
        // Take everything asked meanwhile before choosing.
        while let Ok(request) = requests.try_recv() {
            queue.take(request);
        }
        let event = match queue.next() {
            Some(Request::Full(path)) => match open(&path) {
                Ok((rgb, held)) => Loaded::Full(path, render(&turned(rgb, held))),
                Err(_) => Loaded::Failed(path),
            },
            Some(Request::Screen(path)) => match screen(&path) {
                Some(image) => Loaded::Screen(path, image),
                None => Loaded::Failed(path),
            },
            Some(Request::Thumbnail(path)) => match thumbnail(&path) {
                Some(image) => Loaded::Thumbnail(path, image),
                None => Loaded::Failed(path),
            },
            None => continue,
        };
        if loaded.send_blocking(event).is_err() {
            return;
        }
    }
}

/// A photo as its pixels lie, and how it is to be turned when shown.
fn open(photo: &Path) -> ImageResult<(RgbImage, Orientation)> {
    let mut decoder = ImageReader::open(photo)?.into_decoder()?;
    let held = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    Ok((DynamicImage::from_decoder(decoder)?.into_rgb8(), held))
}

fn turned(rgb: RgbImage, held: Orientation) -> RgbImage {
    let mut image = DynamicImage::ImageRgb8(rgb);
    image.apply_orientation(held);
    image.into_rgb8()
}

fn screen(photo: &Path) -> Option<Arc<RenderImage>> {
    let (rgb, held) = open(photo).ok()?;
    let (width, height) = rgb.dimensions();
    let scale = (SCREEN as f32 / width.max(height) as f32).min(1.0);
    let rgb = if scale < 1.0 {
        image::imageops::thumbnail(
            &rgb,
            (width as f32 * scale).round() as u32,
            (height as f32 * scale).round() as u32,
        )
    } else {
        rgb
    };
    Some(render(&turned(rgb, held)))
}

fn thumbnail(photo: &Path) -> Option<Arc<RenderImage>> {
    small(photo, thumbnail_path(photo)).map(|small| render(&small))
}

/// The middle square of `photo`, upright, from the file `cached` when it is
/// as new as the photo.
fn small(photo: &Path, cached: Option<PathBuf>) -> Option<RgbImage> {
    let modified = |path: &Path| std::fs::metadata(path).and_then(|meta| meta.modified()).ok();
    if let Some(cached) = &cached
        && modified(cached) >= modified(photo)
        && let Ok(image) = image::open(cached)
    {
        return Some(image.into_rgb8());
    }
    let (rgb, held) = open(photo).ok()?;
    let (width, height) = rgb.dimensions();
    let side = width.min(height);
    let square = image::imageops::crop_imm(&rgb, (width - side) / 2, (height - side) / 2, side, side).to_image();
    let small = turned(image::imageops::thumbnail(&square, THUMBNAIL, THUMBNAIL), held);
    if let Some(cached) = cached {
        let saved = cached
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::File::create(&cached))
            .and_then(|file| {
                image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(file), THUMBNAIL_QUALITY)
                    .encode_image(&small)
                    .map_err(std::io::Error::other)
            });
        if let Err(error) = saved {
            eprintln!("camera: caching the thumbnail of {}: {error}", photo.display());
        }
    }
    Some(small)
}

/// GPUI takes BGRA.
fn render(rgb: &RgbImage) -> Arc<RenderImage> {
    let (width, height) = rgb.dimensions();
    let mut bgra = Vec::with_capacity(width as usize * height as usize * 4);
    for pixel in rgb.pixels() {
        let [r, g, b] = pixel.0;
        bgra.extend_from_slice(&[b, g, r, 255]);
    }
    Arc::new(RenderImage::new([Frame::new(
        RgbaImage::from_raw(width, height, bgra).expect("image size"),
    )]))
}

/// When a photo was taken, from its name: year, month, day, hour, minute.
pub fn taken(photo: &Path) -> Option<[u32; 5]> {
    let stem = photo.file_stem()?.to_str()?;
    let digits = stem.strip_prefix("IMG_")?;
    let number = |range: std::ops::Range<usize>| digits.get(range)?.parse::<u32>().ok();
    Some([number(0..4)?, number(4..6)?, number(6..8)?, number(9..11)?, number(11..13)?])
}

/// What the gallery tells about a photo.
pub struct Info {
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
    /// From the raw notes kept beside the photo, if any: the sensor, the
    /// exposure in µs, the analogue and digital gain.
    pub exposure: Option<(String, f32, f32, f32)>,
}

pub fn info(photo: &Path) -> Option<Info> {
    let mut decoder = ImageReader::open(photo).ok()?.into_decoder().ok()?;
    let (mut width, mut height) = decoder.dimensions();
    if matches!(
        decoder.orientation(),
        Ok(Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH)
    ) {
        (width, height) = (height, width);
    }
    let bytes = std::fs::metadata(photo).ok()?.len();
    let exposure = photo
        .parent()
        .zip(photo.file_stem())
        .and_then(|(folder, stem)| std::fs::read_to_string(folder.join("raw").join(stem).with_extension("txt")).ok())
        .and_then(|notes| {
            let field = |name: &str| {
                notes
                    .lines()
                    .find_map(|line| line.strip_prefix(name)?.strip_prefix(' '))
                    .map(str::to_owned)
            };
            let number = |name: &str| field(name)?.parse::<f32>().ok();
            Some((field("sensor")?, number("exposure_us")?, number("gain")?, number("digital").unwrap_or(1.0)))
        });
    Some(Info {
        width,
        height,
        bytes,
        exposure,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn what_is_on_the_screen_is_decoded_first() {
        let path = |name: &str| PathBuf::from(name);
        let mut queue = Queue::default();
        for name in ["a", "b", "c", "a"] {
            queue.take(Request::Thumbnail(path(name)));
        }
        for name in ["d", "e"] {
            queue.take(Request::Screen(path(name)));
            queue.take(Request::Full(path(name)));
        }
        let served: Vec<Request> = std::iter::from_fn(|| queue.next()).collect();
        let thumbnails = ["a", "c", "b"].map(|name| Request::Thumbnail(path(name)));
        let mut expected = vec![Request::Full(path("e")), Request::Screen(path("d")), Request::Screen(path("e"))];
        expected.extend(thumbnails);
        assert_eq!(served, expected);
        assert!(queue.is_empty());
    }

    #[test]
    fn photos_are_shown_as_they_were_held() {
        let folder = std::env::temp_dir().join(format!("camera-library-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        // Red at the left as the pixels lie: with the phone's left edge up,
        // that is where up was.
        let (red, blue) = (Rgb([220, 20, 20]), Rgb([20, 20, 220]));
        let pixels = RgbImage::from_fn(640, 480, |x, _| if x < 320 { red } else { blue });
        let raw = folder.join("a.jpg.partial");
        pixels.save_with_format(&raw, image::ImageFormat::Jpeg).unwrap();
        let photo = folder.join("IMG_20261226_090500.jpg");
        crate::exif::keep(&raw, &photo, crate::exif::orientation(90), "2026:12:26 09:05:00").unwrap();

        let is = |pixel: &Rgb<u8>, like: Rgb<u8>| pixel.0.iter().zip(like.0).all(|(a, b)| a.abs_diff(b) < 40);
        let upright = |image: &RgbImage| {
            let (width, height) = image.dimensions();
            is(image.get_pixel(width / 2, height / 8), red) && is(image.get_pixel(width / 2, height * 7 / 8), blue)
        };
        let (rgb, held) = open(&photo).unwrap();
        let whole = turned(rgb, held);
        assert_eq!(whole.dimensions(), (480, 640));
        assert!(upright(&whole));
        let shown = screen(&photo).unwrap();
        assert_eq!((shown.size(0).width.0, shown.size(0).height.0), (480, 640));
        // Made, and then taken from the cache.
        let cached = folder.join("small.jpg");
        for _ in 0..2 {
            assert!(upright(&small(&photo, Some(cached.clone())).unwrap()));
        }
        let info = info(&photo).unwrap();
        assert_eq!((info.width, info.height), (480, 640));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
