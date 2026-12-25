//! The camera thread. braun (Phonewave's camera service) finds the cameras,
//! streams them and develops the photos; this thread opens the camera the
//! window picks, passes on what the window asks, turns braun's previews into
//! images and names the photos. The window talks to it through `Command`s
//! and hears back through `Event`s.

use std::collections::HashMap;
use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use braun::client::{self, Info, Session};
use braun::proto::{Reply, Request};
use denial_look::words::{fill, tr, translate};
use gpui::RenderImage;
use image::{Frame, RgbaImage};

use crate::film::Film;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Facing {
    Back,
    Front,
}

impl Facing {
    pub fn other(self) -> Self {
        match self {
            Facing::Back => Facing::Front,
            Facing::Front => Facing::Back,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Facing::Back => "back",
            Facing::Front => "front",
        }
    }

    pub fn of(camera: &Info) -> Self {
        if camera.facing == Facing::Front.name() {
            Facing::Front
        } else {
            Facing::Back
        }
    }

    /// The cameras facing this way that are cameras to show: not auxiliary
    /// ones.
    pub fn cameras(self, cameras: &[Info]) -> impl Iterator<Item = &Info> {
        cameras
            .iter()
            .filter(move |camera| Facing::of(camera) == self && camera.role != "auxiliary")
    }

    /// The camera to open facing this way: its main one, else the first.
    pub fn camera(self, cameras: &[Info]) -> Option<&Info> {
        self.cameras(cameras)
            .find(|camera| camera.role == "main")
            .or_else(|| self.cameras(cameras).next())
    }

    /// The macro camera facing this way: its first auxiliary one. braun
    /// calls macro, depth and monochrome cameras auxiliary and says no
    /// more, and no phone it knows has two.
    pub fn macro_camera(self, cameras: &[Info]) -> Option<&Info> {
        cameras
            .iter()
            .find(|camera| Facing::of(camera) == self && camera.role == "auxiliary")
    }
}

pub enum Command {
    /// Open camera `id`.
    Open(String),
    /// The window is hidden (true) or shown again: the camera closes while
    /// no one can see it.
    Hide(bool),
    Shoot,
    /// Focus on this point of the preview, 0 to 1 across and down.
    Focus(f32, f32),
    /// Crop the middle `1 / zoom` of the frame, in the preview and the
    /// photos.
    Zoom(f32),
    /// Record a video, or end the one running.
    Film(bool),
    /// The window is gone: the thread, and the camera with it, ends once the
    /// photos taken are written.
    Finish,
}

pub enum Event {
    /// The cameras braun offers.
    Cameras(Vec<Info>),
    /// Camera `id` is open: its frame upright is `aspect` times as tall as
    /// it is wide, and it can focus if it has a `lens`.
    Opened { id: String, aspect: f32, lens: bool },
    Preview(Arc<RenderImage>),
    /// The burst is in; the photo is being developed.
    Captured,
    Saved(PathBuf),
    /// A photo failed; the camera goes on.
    PhotoFailed(String),
    /// The video runs from now on.
    Filming,
    /// The video has ended and is being written.
    FilmEnded,
    /// The video is written, or why it is not.
    Filmed(Result<(), String>),
    /// The camera failed, or braun did.
    Failed(String),
}

/// Commands to the camera thread, which wake it.
#[derive(Clone)]
pub struct Commands {
    sender: async_channel::Sender<Command>,
    wake: Arc<OwnedFd>,
}

impl Commands {
    pub fn try_send(&self, command: Command) -> Result<(), async_channel::TrySendError<Command>> {
        self.sender.try_send(command)?;
        let one = 1u64.to_ne_bytes();
        // SAFETY: writes 8 bytes to the eventfd.
        unsafe { libc::write(self.wake.as_raw_fd(), one.as_ptr().cast(), one.len()) };
        Ok(())
    }
}

/// The camera thread's side of `Commands`.
pub struct Inbox {
    receiver: async_channel::Receiver<Command>,
    wake: Arc<OwnedFd>,
}

pub fn commands() -> (Commands, Inbox) {
    let (sender, receiver) = async_channel::bounded(8);
    // SAFETY: a new eventfd this process owns.
    let wake = Arc::new(unsafe { OwnedFd::from_raw_fd(libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK)) });
    (
        Commands {
            sender,
            wake: wake.clone(),
        },
        Inbox { receiver, wake },
    )
}

/// A photo braun is taking.
struct Shot {
    path: PathBuf,
    /// Where braun writes it, until it is whole.
    partial: PathBuf,
    /// Its burst is in: it no longer needs the camera.
    captured: bool,
}

struct Engine {
    events: async_channel::Sender<Event>,
    recycle: async_channel::Receiver<Vec<u8>>,
    session: Option<Session>,
    cameras: Vec<Info>,
    /// The camera the window picked; until it does, the main back one.
    wanted: Option<String>,
    zoom: f32,
    shown: bool,
    /// The camera asked for and not failed since.
    open: Option<String>,
    /// Something failed: nothing is tried again until the window asks for
    /// something, so that two apps never take the camera back and forth.
    stalled: bool,
    shots: HashMap<u32, Shot>,
    next_shot: u32,
    film: Option<Film>,
    /// The window is gone: nothing goes on past this.
    finish: Option<Instant>,
}

/// How long photos may still take once the window is gone.
const FINISH: Duration = Duration::from_secs(20);

/// Runs the camera until the window goes away.
pub fn run(
    inbox: Inbox,
    events: async_channel::Sender<Event>,
    recycle: async_channel::Receiver<Vec<u8>>,
) {
    let mut engine = Engine {
        events,
        recycle,
        session: None,
        cameras: Vec::new(),
        wanted: None,
        zoom: 1.0,
        shown: true,
        open: None,
        stalled: false,
        shots: HashMap::new(),
        next_shot: 1,
        film: None,
        finish: None,
    };
    loop {
        let timeout = match engine.finish {
            Some(end) => {
                let left = end.saturating_duration_since(Instant::now());
                if engine.shots.is_empty() || engine.session.is_none() || left.is_zero() {
                    return;
                }
                left.as_millis() as libc::c_int
            }
            None => {
                engine.catch_up();
                -1
            }
        };
        let mut fds = vec![libc::pollfd {
            fd: inbox.wake.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        }];
        if let Some(session) = &engine.session {
            fds.push(libc::pollfd {
                fd: session.fd().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            });
        }
        // SAFETY: `fds` holds valid pollfds for the call.
        unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout) };
        let mut count = [0u8; 8];
        // SAFETY: reads the eventfd's count into 8 bytes.
        unsafe { libc::read(inbox.wake.as_raw_fd(), count.as_mut_ptr().cast(), count.len()) };
        loop {
            match inbox.receiver.try_recv() {
                Ok(command) => engine.command(command),
                Err(async_channel::TryRecvError::Empty) => break,
                // ffmpeg closes a running video's file by itself.
                Err(async_channel::TryRecvError::Closed) => return,
            }
        }
        engine.replies();
        if engine.finish.is_none() && engine.events.is_closed() {
            return;
        }
    }
}

impl Engine {
    /// Connects to braun and opens the camera when they should be and are
    /// not, unless stalled.
    fn catch_up(&mut self) {
        if self.stalled {
            return;
        }
        if self.session.is_none() {
            match Session::connect().and_then(|session| Ok((session, client::cameras()?))) {
                Ok((session, cameras)) => {
                    let _ = self.events.send_blocking(Event::Cameras(cameras.clone()));
                    self.cameras = cameras;
                    let _ = session.send(&Request::Zoom(self.zoom), &[]);
                    self.session = Some(session);
                }
                Err(error) => {
                    return self.failed(fill(
                        "camera service: {error}",
                        &[("error", &error.to_string())],
                    ));
                }
            }
        }
        if self.shown && self.open.is_none() {
            self.open_wanted();
        }
    }

    fn open_wanted(&mut self) {
        let wanted = self.wanted.clone().or_else(|| Facing::Back.camera(&self.cameras).map(|camera| camera.id.clone()));
        let Some(id) = wanted else {
            return self.failed(tr("no camera").into());
        };
        if self.send(&Request::Open(id.clone()), &[]) {
            self.open = Some(id);
        }
    }

    /// Sends `request`; false if braun is gone.
    fn send(&mut self, request: &Request, fds: &[std::os::fd::BorrowedFd<'_>]) -> bool {
        let Some(session) = &self.session else {
            return false;
        };
        if session.send(request, fds).is_ok() {
            return true;
        }
        self.lost(tr("the camera service stopped").into());
        false
    }

    fn command(&mut self, command: Command) {
        self.stalled = false;
        match command {
            Command::Open(id) => {
                self.end_film(None);
                self.wanted = Some(id);
                if self.shown && self.session.is_some() {
                    self.open_wanted();
                }
            }
            Command::Hide(hidden) => {
                self.shown = !hidden;
                self.end_film(None);
                if hidden && self.open.take().is_some() {
                    self.send(&Request::Close, &[]);
                }
            }
            Command::Zoom(zoom) => {
                self.zoom = zoom;
                self.send(&Request::Zoom(zoom), &[]);
            }
            Command::Focus(x, y) => {
                self.send(&Request::Focus(x, y), &[]);
            }
            Command::Film(true) => self.film(),
            Command::Film(false) => self.end_film(None),
            Command::Finish => {
                // No one hears of anything any more: a send must not wait.
                self.events = async_channel::bounded(1).0;
                self.end_film(None);
                self.finish = Some(Instant::now() + FINISH);
            }
            Command::Shoot => {
                if let Err(error) = self.shoot() {
                    let _ = self
                        .events
                        .send_blocking(Event::PhotoFailed(not_saved(&error.to_string())));
                }
            }
        }
    }

    /// Asks braun for a video of the open camera.
    fn film(&mut self) {
        if self.film.is_some() {
            return;
        }
        let front = self
            .cameras
            .iter()
            .any(|camera| Some(&camera.id) == self.open.as_ref() && Facing::of(camera) == Facing::Front);
        let film = if self.open.is_some() {
            Film::new(front)
        } else {
            Err("no camera is open")
        };
        match film {
            Ok(film) => {
                let size = film.size;
                self.film = Some(film);
                self.send(&Request::Record(Some(size)), &[]);
            }
            Err(error) => {
                let _ = self.events.send_blocking(Event::Filmed(Err(not_filmed(error))));
            }
        }
    }

    /// Ends the video, if one runs, and has the rest written on a thread of
    /// its own. With an `error`, that is why it ends; what it has is kept.
    fn end_film(&mut self, error: Option<String>) {
        let Some(film) = self.film.take() else {
            return;
        };
        if self.session.is_some() {
            self.send(&Request::Record(None), &[]);
        }
        let _ = self.events.send_blocking(Event::FilmEnded);
        let events = self.events.clone();
        let finishing = film.stop();
        std::thread::spawn(move || {
            let written = finishing.map(|finishing| finishing.wait());
            let result = match (written, error) {
                (Some(Ok(video)), None) => {
                    eprintln!("camera: a video: {video:?}");
                    Ok(())
                }
                // What it has is kept.
                (Some(Ok(_)), Some(error)) => Err(fill(
                    "the video ended early: {error}",
                    &[("error", &worded(&error))],
                )),
                (Some(Err(error)), None) | (_, Some(error)) => Err(not_filmed(&error)),
                (None, None) => Err(not_filmed("the camera sent no video")),
            };
            let _ = events.send_blocking(Event::Filmed(result));
        });
    }

    /// Opens the photo's files and asks braun for it. While
    /// `~/Pictures/Camera/raw` exists, each photo also keeps the raw frame
    /// the preview showed when the shutter was pressed, with how it was
    /// exposed and rendered, beside the name of the photo: `<name>.raw`
    /// (packed RAW10 as the sensor sends it) and `<name>.txt`.
    fn shoot(&mut self) -> std::io::Result<()> {
        let path = photo_path().ok_or_else(|| std::io::Error::other(tr("no home folder")))?;
        let folder = path.parent().expect("a photo's folder").to_path_buf();
        std::fs::create_dir_all(&folder)?;
        let partial = path.with_extension("jpg.partial");
        let jpeg = std::fs::File::create(&partial)?;
        let mut files = vec![jpeg];
        let raw = folder.join("raw");
        if raw.is_dir() {
            let stem = path.file_stem().unwrap_or_default();
            files.push(std::fs::File::create(raw.join(stem).with_extension("raw"))?);
            files.push(std::fs::File::create(raw.join(stem).with_extension("txt"))?);
        }
        let shot = self.next_shot;
        self.next_shot += 1;
        let fds: Vec<_> = files.iter().map(|file| file.as_fd()).collect();
        if !self.send(&Request::Shoot(shot, None), &fds) {
            let _ = std::fs::remove_file(&partial);
            return Err(std::io::Error::other(tr("the camera service stopped")));
        }
        self.shots.insert(
            shot,
            Shot {
                path,
                partial,
                captured: false,
            },
        );
        Ok(())
    }

    fn replies(&mut self) {
        loop {
            let Some(session) = &mut self.session else {
                return;
            };
            let reply = match session.next(false) {
                Ok(Some(reply)) => reply,
                Ok(None) => return,
                Err(_) => return self.lost(tr("the camera service stopped").into()),
            };
            match reply {
                Reply::Opened { width, height, lens, .. } => {
                    let _ = self.events.send_blocking(Event::Opened {
                        id: self.open.clone().unwrap_or_default(),
                        aspect: height as f32 / width.max(1) as f32,
                        lens,
                    });
                }
                Reply::Frame { slot, width, height, .. } => {
                    // The window takes one preview at a time; skip copying
                    // frames it has no time for yet.
                    if self.events.is_full() {
                        self.send(&Request::Release(slot), &[]);
                        continue;
                    }
                    let pixels = session.frame(slot, width, height).map(|src| {
                        let mut buf = self.recycle.try_recv().unwrap_or_default();
                        buf.clear();
                        buf.extend_from_slice(src);
                        buf
                    });
                    self.send(&Request::Release(slot), &[]);
                    let Some(image) = pixels.and_then(|pixels| RgbaImage::from_raw(width, height, pixels)) else {
                        continue;
                    };
                    let _ = self.events.try_send(Event::Preview(Arc::new(RenderImage::new([Frame::new(image)]))));
                }
                Reply::Recording {
                    width,
                    height,
                    rotation,
                    ..
                } => {
                    let started = self.film.as_mut().map(|film| film.start(width, height, rotation));
                    if let Some(Err(error)) = started {
                        self.end_film(Some(error.to_string()));
                    }
                }
                Reply::Video { slot, time } => {
                    let mut ends = false;
                    let mut runs = false;
                    if let Some(film) = &mut self.film
                        && let (Some(recorder), Some(nv12)) = (&mut film.recorder, session.video(slot))
                    {
                        recorder.frame(time, nv12);
                        runs = recorder.started() && !std::mem::replace(&mut film.told, true);
                        ends = film.ends();
                    }
                    self.send(&Request::ReleaseVideo(slot), &[]);
                    if runs {
                        let _ = self.events.send_blocking(Event::Filming);
                    }
                    if ends {
                        self.end_film(None);
                    }
                }
                Reply::RecordFailed(error) => self.end_film(Some(error)),
                Reply::Captured(shot) => {
                    if let Some(shot) = self.shots.get_mut(&shot) {
                        shot.captured = true;
                    }
                    let _ = self.events.send_blocking(Event::Captured);
                }
                Reply::Saved(shot) => {
                    let Some(shot) = self.shots.remove(&shot) else {
                        continue;
                    };
                    let event = match std::fs::rename(&shot.partial, &shot.path) {
                        Ok(()) => Event::Saved(shot.path),
                        Err(error) => Event::PhotoFailed(not_saved(&error.to_string())),
                    };
                    let _ = self.events.send_blocking(event);
                }
                Reply::Failed(0, error) => {
                    self.end_film(None);
                    // The bursts not yet in went with the camera.
                    self.fail_shots(|shot| !shot.captured, &error);
                    self.open = None;
                    self.failed(error);
                }
                Reply::Failed(shot, error) => {
                    if let Some(shot) = self.shots.remove(&shot) {
                        let _ = std::fs::remove_file(&shot.partial);
                        let _ = self
                            .events
                            .send_blocking(Event::PhotoFailed(worded(&error)));
                    }
                }
            }
        }
    }

    fn fail_shots(&mut self, which: impl Fn(&Shot) -> bool, error: &str) {
        let failed: Vec<u32> = self.shots.iter().filter(|(_, shot)| which(shot)).map(|(&id, _)| id).collect();
        for id in failed {
            if let Some(shot) = self.shots.remove(&id) {
                let _ = std::fs::remove_file(&shot.partial);
                let _ = self
                    .events
                    .send_blocking(Event::PhotoFailed(not_saved(error)));
            }
        }
    }

    /// braun went away: every photo with it.
    fn lost(&mut self, error: String) {
        self.session = None;
        self.open = None;
        self.end_film(None);
        self.fail_shots(|_| true, &error);
        self.failed(error);
    }

    fn failed(&mut self, error: String) {
        let _ = self.events.send_blocking(Event::Failed(worded(&error)));
        self.stalled = true;
    }
}

/// What braun says went wrong, in the user's language when the app has it.
fn worded(error: &str) -> String {
    translate(error).unwrap_or(error).to_owned()
}

fn not_saved(error: &str) -> String {
    fill("saving the photo: {error}", &[("error", &worded(error))])
}

fn not_filmed(error: &str) -> String {
    fill("saving the video: {error}", &[("error", &worded(error))])
}

/// `~/Pictures/Camera/IMG_<date>_<time>.jpg`, in local time.
fn photo_path() -> Option<PathBuf> {
    Some(dated(&crate::library::folder()?, "IMG", "jpg"))
}

/// A file no one has yet in `folder`: `<kind>_<date>_<time>.<extension>`.
pub fn dated(folder: &std::path::Path, kind: &str, extension: &str) -> PathBuf {
    let now = unsafe { libc::time(std::ptr::null_mut()) };
    // SAFETY: localtime_r fills `tm` from `now`.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&now, &mut tm) };
    let name = format!(
        "{kind}_{:04}{:02}{:02}_{:02}{:02}{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    );
    let mut path = folder.join(format!("{name}.{extension}"));
    let mut index = 1;
    while path.exists() || path.with_extension(format!("{extension}.partial")).exists() {
        path = folder.join(format!("{name}_{index}.{extension}"));
        index += 1;
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera(id: &str, facing: &str, role: &str, zoom: Option<f32>) -> Info {
        Info {
            id: id.into(),
            name: id.into(),
            facing: facing.into(),
            role: role.into(),
            zoom,
            width: 3000,
            height: 4000,
            lens: role == "main",
            tuned: true,
            video: true,
        }
    }

    /// A phone with a main, an ultrawide and a macro camera at the back and
    /// a main one at the front.
    fn phone() -> Vec<Info> {
        vec![
            camera("front-main", "front", "main", Some(1.0)),
            camera("back-main", "back", "main", Some(1.0)),
            camera("back-wide", "back", "ultrawide", Some(0.6)),
            camera("back-macro", "back", "auxiliary", None),
        ]
    }

    fn id(camera: Option<&Info>) -> Option<&str> {
        camera.map(|camera| camera.id.as_str())
    }

    fn ids<'a>(cameras: impl Iterator<Item = &'a Info>) -> Vec<&'a str> {
        cameras.map(|camera| camera.id.as_str()).collect()
    }

    #[test]
    fn the_macro_is_the_first_auxiliary_camera_facing_that_way() {
        let mut cameras = phone();
        assert_eq!(id(Facing::Back.macro_camera(&cameras)), Some("back-macro"));
        assert_eq!(id(Facing::Front.macro_camera(&cameras)), None);
        cameras.push(camera("back-depth", "back", "auxiliary", None));
        assert_eq!(id(Facing::Back.macro_camera(&cameras)), Some("back-macro"));
    }

    #[test]
    fn lenses_leave_auxiliary_cameras_out() {
        let cameras = phone();
        let back = ids(Facing::Back.cameras(&cameras));
        assert_eq!(back, ["back-main", "back-wide"]);
        assert_eq!(id(Facing::Back.camera(&cameras)), Some("back-main"));
        assert_eq!(ids(Facing::Front.cameras(&cameras)), ["front-main"]);
    }
}
