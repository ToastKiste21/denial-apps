//! What a video needs beside braun's frames (`braun::record` writes them
//! and the microphone): which way up the phone is held, the screen kept on,
//! and a file with its date as its name.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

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
    _awake: Option<Awake>,
}

impl Film {
    /// A video to come, in `~/Videos/Camera`.
    pub fn new(front: bool) -> Result<Self, &'static str> {
        let folder = PathBuf::from(std::env::var_os("HOME").ok_or("no home folder")?).join("Videos/Camera");
        std::fs::create_dir_all(&folder).map_err(|_| "Videos/Camera cannot be made")?;
        let path = crate::engine::dated(&folder, "VID", "mp4", &crate::engine::local_time());
        if !enough(&path) {
            return Err("not enough room for a video");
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
        Ok(())
    }

    /// Whether the video has to end: the encoder went, or the disk is full,
    /// which a look every two seconds says early enough.
    pub fn ends(&mut self) -> bool {
        self.frames += 1;
        self.recorder.as_ref().is_some_and(Recorder::failed)
            || (self.frames.is_multiple_of(60) && !enough(&self.path))
    }

    pub fn stop(self) -> Option<Finishing> {
        self.recorder.map(Recorder::stop)
    }
}

fn enough(path: &std::path::Path) -> bool {
    record::room(path).is_none_or(|room| room > record::LEAST_ROOM)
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
