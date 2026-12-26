//! What a video needs beside braun's frames (`braun::record` writes them
//! and the microphone): which way up the phone is held, the screen kept on,
//! and a file with its date as its name.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use braun::record::{self, Finishing, Recorder};
use zbus::blocking::{Connection, connection::Builder};

/// A video's size, as the sensor lies.
pub const SIZE: (u32, u32) = (1280, 720);
/// While this file exists in `~/Videos/Camera`, videos are 1080p. Encoding
/// them takes a slow phone's CPU whole.
const LARGE: &str = "1080p";
const LARGE_SIZE: (u32, u32) = (1920, 1080);
/// The sensor service and the shell answer at once or not at all.
const ANSWER: Duration = Duration::from_millis(300);

/// The disk is full: said when a video cannot start and when one ends.
const NO_ROOM: &str = "not enough room for a video";
/// How long a video runs before it says how fast it grows.
const GROWS: Duration = Duration::from_secs(10);
/// With less than this many minutes left, a video says so.
const SOON: u64 = 10;

/// Why a video has to end.
#[derive(Debug, PartialEq)]
pub enum Ending {
    /// The encoder went: it says why when the video is stopped.
    Encoder,
    Room(&'static str),
}

/// The video asked for, or running.
pub struct Film {
    pub path: PathBuf,
    pub size: (u32, u32),
    /// The phone's edge that is up, as steinerd names it. A video keeps
    /// the way up it starts with.
    pub up: String,
    pub front: bool,
    /// Once braun has said its frames come.
    pub recorder: Option<Recorder>,
    /// The window has heard that it runs.
    pub told: bool,
    frames: u32,
    /// Since when braun's frames come.
    since: Option<Instant>,
    /// Bytes free beside the video.
    room: fn(&std::path::Path) -> Option<u64>,
    /// The minutes the disk has room for, once they are few.
    pub left: Option<u64>,
    _awake: Option<Awake>,
}

impl Film {
    /// A video to come, in `~/Videos/Camera`.
    pub fn new(front: bool) -> Result<Self, &'static str> {
        let folder = PathBuf::from(std::env::var_os("HOME").ok_or("no home folder")?).join("Videos/Camera");
        std::fs::create_dir_all(&folder).map_err(|_| "Videos/Camera cannot be made")?;
        let path = crate::engine::dated(&folder, "VID", "mp4", &crate::engine::local_time());
        if !enough(record::room(&path)) {
            return Err(NO_ROOM);
        }
        let large = folder.join(LARGE).exists();
        Ok(Self {
            path,
            size: if large { LARGE_SIZE } else { SIZE },
            up: up(),
            front,
            recorder: None,
            told: false,
            frames: 0,
            since: None,
            room: record::room,
            left: None,
            _awake: Awake::new(),
        })
    }

    /// braun's frames come: `mounted` is the rotation it says.
    pub fn start(&mut self, width: u32, height: u32, mounted: u32) -> std::io::Result<()> {
        self.recorder = Some(Recorder::start(&record::Options {
            path: self.path.clone(),
            width,
            height,
            rotation: record::rotation(mounted, &self.up, self.front),
            sound: true,
        })?);
        self.since = Some(Instant::now());
        Ok(())
    }

    /// Why the video has to end, if it does: the encoder went, or the disk is
    /// full, which a look every two seconds says early enough.
    pub fn ends(&mut self) -> Option<Ending> {
        self.frames += 1;
        if self.recorder.as_ref().is_some_and(Recorder::failed) {
            return Some(Ending::Encoder);
        }
        if !self.frames.is_multiple_of(60) {
            return None;
        }
        let room = (self.room)(&self.path);
        if !enough(room) {
            return Some(Ending::Room(NO_ROOM));
        }
        let ran = self.since.map_or(Duration::ZERO, |since| since.elapsed());
        let bytes = std::fs::metadata(&self.path).map_or(0, |file| file.len());
        self.left = room.and_then(|room| minutes_left(room, bytes, ran));
        None
    }

    pub fn stop(self) -> Option<Finishing> {
        self.recorder.map(Recorder::stop)
    }
}

fn enough(room: Option<u64>) -> bool {
    room.is_none_or(|room| room > record::LEAST_ROOM)
}

/// The minutes a video that took `bytes` for the time it `ran` can go on
/// with `room` bytes free; none while there are many or it is too early.
fn minutes_left(room: u64, bytes: u64, ran: Duration) -> Option<u64> {
    if ran < GROWS || bytes == 0 {
        return None;
    }
    let seconds = room.saturating_sub(record::LEAST_ROOM) as f64 / (bytes as f64 / ran.as_secs_f64());
    let minutes = (seconds / 60.0) as u64;
    (minutes < SOON).then_some(minutes)
}

/// What `ask` answers, unless it takes longer than `ANSWER`.
fn soon<T: Send + 'static>(ask: impl FnOnce() -> zbus::Result<T> + Send + 'static) -> Option<T> {
    let (sender, answer) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(ask());
    });
    answer.recv_timeout(ANSWER).ok()?.ok()
}

/// The edge that is up, from Phonewave's sensor service; empty when there is
/// none, which films as held upright.
fn up() -> String {
    soon(|| {
        let bus = Connection::system()?;
        let sensors = zbus::blocking::Proxy::new(&bus, "org.steinerd", "/org/steinerd", "org.steinerd.Sensors1")?;
        // Its answer comes with the first reading; the claim goes with the
        // connection.
        let _: () = sensors.call("Claim", &("orientation",))?;
        sensors.get_property("Orientation")
    })
    .unwrap_or_default()
}

/// The screen stays on, and with it the camera, until this is dropped.
struct Awake {
    /// The shell lets go when it closes.
    _bus: Connection,
}

impl Awake {
    fn new() -> Option<Self> {
        soon(|| {
            let bus = Builder::session()?.build()?;
            let _: u32 = bus
                .call_method(
                    Some("org.freedesktop.ScreenSaver"),
                    "/org/freedesktop/ScreenSaver",
                    Some("org.freedesktop.ScreenSaver"),
                    "Inhibit",
                    &("Camera", "recording a video"),
                )?
                .body()
                .deserialize()?;
            Ok(Self { _bus: bus })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn film(room: fn(&std::path::Path) -> Option<u64>) -> Film {
        Film {
            path: PathBuf::from("/nowhere/VID.mp4"),
            size: SIZE,
            up: String::new(),
            front: false,
            recorder: None,
            told: false,
            frames: 0,
            since: None,
            room,
            left: None,
            _awake: None,
        }
    }

    /// What the video says over its first two seconds.
    fn ends(mut film: Film) -> Option<Ending> {
        (0..60).find_map(|_| film.ends())
    }

    #[test]
    fn a_video_that_fills_the_disk_says_so() {
        assert_eq!(ends(film(|_| Some(record::LEAST_ROOM))), Some(Ending::Room(NO_ROOM)));
        assert_eq!(ends(film(|_| Some(record::LEAST_ROOM + 1))), None);
        assert_eq!(ends(film(|_| None)), None);
    }

    #[test]
    fn a_video_says_when_few_minutes_are_left() {
        // Ten megabytes a second, as many bytes as ten seconds take.
        let (rate, ran) = (10_000_000, Duration::from_secs(10));
        let left = |seconds: u64| minutes_left(record::LEAST_ROOM + rate * seconds, rate * 10, ran);
        assert_eq!(left(3600), None);
        assert_eq!(left(600), None);
        assert_eq!(left(599), Some(9));
        assert_eq!(left(59), Some(0));
        assert_eq!(minutes_left(record::LEAST_ROOM + rate, rate, Duration::from_secs(1)), None);
        assert_eq!(minutes_left(0, rate * 10, ran), Some(0));
    }
}
