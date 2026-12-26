//! The camera thread. braun (Phonewave's camera service) finds the cameras,
//! streams them and develops the photos; this thread opens the camera the
//! window picks, passes on what the window asks, turns braun's previews into
//! images and names the photos. The window talks to it through `Command`s
//! and hears back through `Event`s.

use std::collections::HashMap;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use braun::client::{self, Info, Session};
use braun::proto::{LIGHT_OFF, LIGHT_ON, Reply, Request};
use denial_look::words::{fill, tr, translate};
use gpui::RenderImage;
use image::{Frame, RgbaImage};

use crate::codes::{Code, Reader};
use crate::film::{Ending, Film};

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

/// Whether braun takes `Request::Exposure` and meters where it is told to: it
/// has since it knows of lamps, and an older one says of no camera that it
/// has one.
pub fn exposes(cameras: &[Info]) -> bool {
    cameras.iter().any(|camera| camera.light)
}

pub enum Command {
    /// Open camera `id`.
    Open(String),
    /// The window is hidden (true) or shown again: the camera closes while
    /// no one can see it.
    Hide(bool),
    /// Take a photo; the phone's edge that is up, as steinerd names it.
    Shoot(String),
    /// Focus on this point of the preview, 0 to 1 across and down.
    Focus(f32, f32),
    /// Crop the middle `1 / zoom` of the frame, in the preview and the
    /// photos.
    Zoom(f32),
    /// Expose this many stops more or less than metered; each camera opens
    /// at 0.
    Exposure(f32),
    /// The lamp, as braun numbers it: off, on, or a flash for each photo.
    Light(u8),
    /// Whether the shutter takes photos: only then codes are read.
    Photos(bool),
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
    /// The disk has room for this many more minutes of it, once they are few.
    FilmLeft(Option<u64>),
    /// The video has ended and is being written.
    FilmEnded,
    /// The video is written, or why it is not.
    Filmed(Result<(), String>),
    /// What a QR code in the preview says, for each time it is seen.
    Code(Code),
    /// The sensor skipped: the camera opens again by itself.
    Again,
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
    /// How it was held, and when: what goes into its EXIF.
    orientation: u16,
    taken: String,
}

/// What this thread needs of a session with braun.
trait Link {
    fn fd(&self) -> BorrowedFd<'_>;
    fn send(&self, request: &Request, fds: &[BorrowedFd<'_>]) -> std::io::Result<()>;
    fn next(&mut self) -> std::io::Result<Option<Reply>>;
    fn frame(&self, slot: u32, width: u32, height: u32) -> Option<&[u8]>;
    fn video(&self, slot: u32) -> Option<&[u8]>;
}

impl Link for Session {
    fn fd(&self) -> BorrowedFd<'_> {
        self.fd()
    }
    fn send(&self, request: &Request, fds: &[BorrowedFd<'_>]) -> std::io::Result<()> {
        self.send(request, fds)
    }
    fn next(&mut self) -> std::io::Result<Option<Reply>> {
        self.next(false)
    }
    fn frame(&self, slot: u32, width: u32, height: u32) -> Option<&[u8]> {
        self.frame(slot, width, height)
    }
    fn video(&self, slot: u32) -> Option<&[u8]> {
        self.video(slot)
    }
}

/// A new session with braun, and the cameras it offers.
type Connect = fn() -> Result<(Box<dyn Link>, Vec<Info>), String>;

fn connect() -> Result<(Box<dyn Link>, Vec<Info>), String> {
    Session::connect()
        .and_then(|session| Ok((Box::new(session) as Box<dyn Link>, client::cameras()?)))
        .map_err(|error| error.to_string())
}

struct Engine {
    connect: Connect,
    /// Where photos go.
    folder: Option<PathBuf>,
    events: async_channel::Sender<Event>,
    recycle: async_channel::Receiver<Vec<u8>>,
    codes: Option<Reader>,
    photos: bool,
    session: Option<Box<dyn Link>>,
    cameras: Vec<Info>,
    /// The camera the window picked; until it does, the main back one.
    wanted: Option<String>,
    zoom: f32,
    /// What braun forgets when a camera opens.
    exposure: f32,
    light: u8,
    shown: bool,
    /// The camera asked for and not failed since.
    open: Option<String>,
    /// Something failed: nothing is tried again until the window asks for
    /// something, so that two apps never take the camera back and forth.
    stalled: bool,
    /// The sensor sent no frame: the camera opens again then. That happens
    /// once; `steady` counts the frames since, and enough allow it again.
    again: Option<Instant>,
    steady: u32,
    shots: HashMap<u32, Shot>,
    next_shot: u32,
    film: Option<Film>,
    /// The window is hidden, but a photo's burst is still to come: the camera
    /// closes after it, and by then at the latest.
    closing: Option<Instant>,
    /// The window is gone: nothing goes on past this.
    finish: Option<Instant>,
}

/// How long photos may still take once the window is gone.
const FINISH: Duration = Duration::from_secs(20);
/// What braun says when a sensor falls silent, after the camera's name.
const SILENT: &str = "no frame from the sensor";
/// How long after that the camera opens again.
const AGAIN: Duration = Duration::from_secs(1);
/// Frames after which a camera works: some three seconds of them.
const STEADY: u32 = 90;
/// How long the camera stays open for a burst once the window is hidden:
/// braun waits up to two seconds for the focus, and a burst takes nearly one.
const CLOSE: Duration = Duration::from_secs(3);

/// Runs the camera until the window goes away; with `codes`, QR codes before
/// it are read.
pub fn run(
    inbox: Inbox,
    events: async_channel::Sender<Event>,
    recycle: async_channel::Receiver<Vec<u8>>,
    codes: bool,
) {
    let found = events.clone();
    let mut engine = Engine::new(connect, crate::library::folder(), events, recycle);
    if codes {
        engine.codes = Reader::new(move |code| found.send_blocking(Event::Code(code)).is_ok())
            .inspect_err(|error| eprintln!("camera: no QR codes: {error}"))
            .ok();
    }
    engine.run(&inbox);
}

/// Ends the camera thread once the window is gone: a photo still developing is
/// written first. `rest` waits for what goes on without a camera, which is free
/// by then, and its lamp dark.
pub fn end(commands: &Commands, engine: std::thread::JoinHandle<()>, rest: impl FnOnce()) {
    // A thread that does not listen lets go of the camera only when the program
    // ends, so nothing is waited for.
    if let Err(async_channel::TrySendError::Full(_)) = commands.try_send(Command::Finish) {
        return;
    }
    let _ = engine.join();
    rest();
}

impl Engine {
    fn new(
        connect: Connect,
        folder: Option<PathBuf>,
        events: async_channel::Sender<Event>,
        recycle: async_channel::Receiver<Vec<u8>>,
    ) -> Self {
        Self {
            connect,
            folder,
            events,
            recycle,
            codes: None,
            photos: true,
            session: None,
            cameras: Vec::new(),
            wanted: None,
            zoom: 1.0,
            exposure: 0.0,
            light: LIGHT_OFF,
            shown: true,
            open: None,
            stalled: false,
            again: None,
            steady: STEADY,
            shots: HashMap::new(),
            next_shot: 1,
            film: None,
            closing: None,
            finish: None,
        }
    }

    fn run(mut self, inbox: &Inbox) {
        loop {
            self.close_when_taken();
            if let Some(end) = self.finish {
                if self.shots.is_empty() || self.session.is_none() || Instant::now() >= end {
                    return;
                }
            } else {
                if self.again.is_some_and(|at| Instant::now() >= at) {
                    self.again = None;
                    self.stalled = false;
                }
                self.catch_up();
            }
            let next = [self.finish, self.closing, self.again].into_iter().flatten().min();
            // Rounded up, so that it is past when the wait ends.
            let timeout = next.map_or(-1, |at| {
                at.saturating_duration_since(Instant::now()).as_millis() as libc::c_int + 1
            });
            let mut fds = vec![libc::pollfd {
                fd: inbox.wake.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            }];
            if let Some(session) = &self.session {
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
                    Ok(command) => self.command(command),
                    Err(async_channel::TryRecvError::Empty) => break,
                    // ffmpeg closes a running video's file by itself.
                    Err(async_channel::TryRecvError::Closed) => return,
                }
            }
            self.replies();
            if self.finish.is_none() && self.events.is_closed() {
                return;
            }
        }
    }

    /// Closes the camera of a hidden window once no burst needs it any more.
    fn close_when_taken(&mut self) {
        let Some(end) = self.closing else {
            return;
        };
        if Instant::now() < end && self.shots.values().any(|shot| !shot.captured) {
            return;
        }
        self.closing = None;
        if self.open.take().is_some() {
            // braun turns the lamp off with the camera.
            self.send(&Request::Close, &[]);
        }
    }

    /// Connects to braun and opens the camera when they should be and are
    /// not, unless stalled.
    fn catch_up(&mut self) {
        if self.stalled {
            return;
        }
        if self.session.is_none() {
            match (self.connect)() {
                Ok((session, cameras)) => {
                    let _ = self.events.send_blocking(Event::Cameras(cameras.clone()));
                    self.cameras = cameras;
                    let _ = session.send(&Request::Zoom(self.zoom), &[]);
                    self.session = Some(session);
                }
                Err(error) => {
                    return self.failed(fill(
                        "camera service: {error}",
                        &[("error", &error)],
                    ));
                }
            }
        }
        if self.shown && self.open.is_none() {
            self.open_wanted();
        }
    }

    fn expose(&mut self) {
        if exposes(&self.cameras) {
            self.send(&Request::Exposure(self.exposure), &[]);
        }
    }

    /// Sets the open camera's lamp, if it has one.
    fn shine(&mut self, light: u8) {
        if self.cameras.iter().any(|camera| Some(&camera.id) == self.open.as_ref() && camera.light) {
            self.send(&Request::Light(light), &[]);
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
    fn send(&mut self, request: &Request, fds: &[BorrowedFd<'_>]) -> bool {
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
        self.again = None;
        if self.cameras.is_empty() {
            // There may be some by now: braun says so to a new session.
            self.session = None;
        }
        match command {
            Command::Open(id) => {
                self.end_film(None);
                self.wanted = Some(id);
                self.exposure = 0.0;
                if self.shown && self.session.is_some() {
                    self.open_wanted();
                }
            }
            Command::Hide(hidden) => {
                self.shown = !hidden;
                self.end_film(None);
                // A lit lamp does not wait for a burst; a flash is part of it.
                if hidden && self.light == LIGHT_ON {
                    self.shine(LIGHT_OFF);
                }
                // Shown again in time, the camera simply stays open.
                let closing = std::mem::replace(&mut self.closing, hidden.then(|| Instant::now() + CLOSE));
                // The burst of a hidden camera keeps its exposure; the camera
                // shown again starts as metered.
                if !hidden {
                    let corrected = std::mem::take(&mut self.exposure) != 0.0;
                    if closing.is_some() && corrected {
                        self.expose();
                    }
                    if closing.is_some() && self.light == LIGHT_ON {
                        self.shine(LIGHT_ON);
                    }
                }
            }
            Command::Zoom(zoom) => {
                self.zoom = zoom;
                self.send(&Request::Zoom(zoom), &[]);
            }
            Command::Focus(x, y) => {
                self.send(&Request::Focus(x, y), &[]);
            }
            Command::Exposure(stops) => {
                self.exposure = stops;
                self.expose();
            }
            Command::Light(light) => {
                self.light = light;
                self.shine(light);
            }
            Command::Photos(photos) => self.photos = photos,
            Command::Film(true) => self.film(),
            Command::Film(false) => self.end_film(None),
            Command::Finish => {
                // No one hears of anything any more: a send must not wait.
                self.events = async_channel::bounded(1).0;
                self.end_film(None);
                // A photo may still be written for seconds.
                if self.light == LIGHT_ON {
                    self.shine(LIGHT_OFF);
                }
                self.finish = Some(Instant::now() + FINISH);
            }
            Command::Shoot(up) => {
                if let Err(error) = self.shoot(&up) {
                    let _ = self
                        .events
                        .send_blocking(Event::PhotoFailed(not_saved(&error.to_string())));
                }
            }
        }
    }

    /// A front camera is open.
    fn front(&self) -> bool {
        self.cameras
            .iter()
            .any(|camera| Some(&camera.id) == self.open.as_ref() && Facing::of(camera) == Facing::Front)
    }

    /// Asks braun for a video of the open camera.
    fn film(&mut self) {
        if self.film.is_some() {
            return;
        }
        let front = self.front();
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
    fn shoot(&mut self, up: &str) -> std::io::Result<()> {
        let now = local_time();
        // braun's photos are upright for a phone held upright.
        let orientation = crate::exif::orientation(braun::record::rotation(0, up, self.front()));
        let path = self.photo_path(&now).ok_or_else(|| std::io::Error::other(tr("no home folder")))?;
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
                orientation,
                taken: exif_time(&now),
            },
        );
        Ok(())
    }

    /// `~/Pictures/Camera/IMG_<date>_<time>.jpg`, in local time.
    fn photo_path(&self, now: &libc::tm) -> Option<PathBuf> {
        Some(dated(self.folder.as_ref()?, "IMG", "jpg", now))
    }

    fn replies(&mut self) {
        loop {
            let reads = self.shown && self.photos && !self.front();
            let Some(session) = &mut self.session else {
                return;
            };
            let reply = match session.next() {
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
                    // Each camera opens as metered and dark.
                    if self.exposure != 0.0 {
                        self.expose();
                    }
                    if self.light != LIGHT_OFF {
                        self.shine(self.light);
                    }
                }
                Reply::Frame { slot, width, height, .. } => {
                    self.steady = self.steady.saturating_add(1);
                    // A front camera's preview is mirrored.
                    if reads
                        && let Some(codes) = &mut self.codes
                        && let Some(picture) = session.frame(slot, width, height)
                    {
                        codes.look(picture, width, height);
                    }
                    // The window takes one preview at a time; skip copying
                    // frames it has no time for yet, or no one sees.
                    if self.events.is_full() || !self.shown {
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
                    let mut ends = None;
                    let mut runs = false;
                    let mut left = None;
                    if let Some(film) = &mut self.film
                        && let (Some(recorder), Some(nv12)) = (&mut film.recorder, session.video(slot))
                    {
                        recorder.frame(time, nv12);
                        runs = recorder.started() && !std::mem::replace(&mut film.told, true);
                        let before = film.left;
                        ends = film.ends();
                        left = (film.left != before).then_some(film.left);
                    }
                    self.send(&Request::ReleaseVideo(slot), &[]);
                    if runs {
                        let _ = self.events.send_blocking(Event::Filming);
                    }
                    if let Some(left) = left {
                        let _ = self.events.send_blocking(Event::FilmLeft(left));
                    }
                    match ends {
                        Some(Ending::Room(why)) => self.end_film(Some(why.into())),
                        Some(Ending::Encoder) => self.end_film(None),
                        None => {}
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
                    let event = match crate::exif::keep(&shot.partial, &shot.path, shot.orientation, &shot.taken) {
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
                    if self.shown && self.steady >= STEADY && error.ends_with(SILENT) {
                        eprintln!("camera: {error}, once more");
                        self.steady = 0;
                        self.stalled = true;
                        self.again = Some(Instant::now() + AGAIN);
                        let _ = self.events.send_blocking(Event::Again);
                    } else {
                        self.failed(error);
                    }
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
/// It may start with a camera's name, which stays.
fn worded(error: &str) -> String {
    if let Some(words) = translate(error) {
        return words.to_owned();
    }
    let named = error.split_once(": ").and_then(|(name, rest)| Some(format!("{name}: {}", translate(rest)?)));
    named.unwrap_or_else(|| error.to_owned())
}

fn not_saved(error: &str) -> String {
    fill("saving the photo: {error}", &[("error", &worded(error))])
}

fn not_filmed(error: &str) -> String {
    fill("saving the video: {error}", &[("error", &worded(error))])
}

pub fn local_time() -> libc::tm {
    let now = unsafe { libc::time(std::ptr::null_mut()) };
    // SAFETY: localtime_r fills `tm` from `now`.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&now, &mut tm) };
    tm
}

/// As EXIF writes a time: "2026:12:26 09:05:00".
fn exif_time(tm: &libc::tm) -> String {
    format!(
        "{:04}:{:02}:{:02} {:02}:{:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

/// A file no one has yet in `folder`: `<kind>_<date>_<time>.<extension>`.
pub fn dated(folder: &std::path::Path, kind: &str, extension: &str, tm: &libc::tm) -> PathBuf {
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
    use braun::proto;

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
            light: role == "main" && facing == "back",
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

    /// braun's side of a session, as a test plays it.
    struct Braun {
        socket: OwnedFd,
        /// The photos asked for and not yet written, and their files.
        shots: Vec<(u32, OwnedFd)>,
    }

    impl Braun {
        /// The next request that is not one of housekeeping.
        fn hears(&mut self) -> Request {
            loop {
                let mut poll = libc::pollfd {
                    fd: self.socket.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                };
                // SAFETY: one valid pollfd.
                assert!(unsafe { libc::poll(&mut poll, 1, 10_000) } > 0, "the app says nothing");
                let (bytes, fds) = proto::recv(self.socket.as_fd(), true).unwrap().unwrap();
                match Request::decode(&bytes).unwrap() {
                    Request::Release(_) | Request::Zoom(_) => {}
                    Request::Shoot(shot, size) => {
                        self.shots.push((shot, fds.into_iter().next().unwrap()));
                        return Request::Shoot(shot, size);
                    }
                    request => return request,
                }
            }
        }

        /// Whether the app says nothing for `time`.
        fn hears_nothing(&self, time: Duration) -> bool {
            std::thread::sleep(time);
            matches!(proto::recv(self.socket.as_fd(), false), Ok(None))
        }

        fn says(&self, reply: Reply) {
            proto::send(self.socket.as_fd(), &reply.encode(), &[]).unwrap();
        }

        /// Writes photo `shot`: a small grey JPEG, wider than it is tall.
        fn saves(&mut self, shot: u32) {
            let at = self.shots.iter().position(|(id, _)| *id == shot).unwrap();
            let file = std::fs::File::from(self.shots.remove(at).1);
            image::codecs::jpeg::JpegEncoder::new(file)
                .encode_image(&image::RgbImage::from_pixel(32, 24, image::Rgb([90; 3])))
                .unwrap();
            self.says(Reply::Saved(shot));
        }
    }

    struct Wire(OwnedFd);

    impl Link for Wire {
        fn fd(&self) -> BorrowedFd<'_> {
            self.0.as_fd()
        }
        fn send(&self, request: &Request, fds: &[BorrowedFd<'_>]) -> std::io::Result<()> {
            proto::send(self.0.as_fd(), &request.encode(), fds)
        }
        fn next(&mut self) -> std::io::Result<Option<Reply>> {
            Ok(proto::recv(self.0.as_fd(), false)?.and_then(|(bytes, _)| Reply::decode(&bytes)))
        }
        fn frame(&self, _: u32, width: u32, height: u32) -> Option<&[u8]> {
            static GREY: [u8; 4 * 64 * 64] = [90; 4 * 64 * 64];
            GREY.get(..(width * height * 4) as usize)
        }
        fn video(&self, _: u32) -> Option<&[u8]> {
            None
        }
    }

    thread_local! {
        /// The sockets the engine of this thread connects to.
        static SOCKETS: std::cell::RefCell<Vec<OwnedFd>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    /// The engine on a thread of its own, with a braun the test plays and a
    /// folder of its own.
    struct Stage {
        commands: Commands,
        events: async_channel::Receiver<Event>,
        braun: Braun,
        folder: PathBuf,
        engine: std::thread::JoinHandle<()>,
    }

    impl Stage {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("camera-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            let (ours, theirs) = proto::pair().unwrap();
            let (commands, inbox) = commands();
            let (sender, events) = async_channel::bounded(64);
            let photos = folder.clone();
            let engine = std::thread::spawn(move || {
                SOCKETS.with_borrow_mut(|sockets| sockets.push(theirs));
                let connect: Connect = || {
                    let socket = SOCKETS.with_borrow_mut(Vec::pop).ok_or("no braun")?;
                    Ok((Box::new(Wire(socket)), phone()))
                };
                Engine::new(connect, Some(photos), sender, async_channel::bounded(1).1).run(&inbox);
            });
            Self {
                commands,
                events,
                braun: Braun {
                    socket: ours,
                    shots: Vec::new(),
                },
                folder,
                engine,
            }
        }

        fn tell(&self, command: Command) {
            assert!(self.commands.try_send(command).is_ok());
        }

        /// The first event `pick` takes.
        fn event<T>(&self, mut pick: impl FnMut(Event) -> Option<T>) -> T {
            let end = Instant::now() + Duration::from_secs(10);
            loop {
                if let Some(picked) = self.events.try_recv().ok().and_then(&mut pick) {
                    return picked;
                }
                assert!(Instant::now() < end, "the engine does not say so");
                std::thread::sleep(Duration::from_millis(5));
            }
        }

        fn saved(&self) -> PathBuf {
            self.event(|event| match event {
                Event::Saved(path) => Some(path),
                Event::PhotoFailed(error) => panic!("no photo: {error}"),
                _ => None,
            })
        }

        /// Opens the main camera and asks for a photo.
        fn shoots(&mut self) {
            assert_eq!(self.braun.hears(), Request::Open("back-main".into()));
            self.tell(Command::Shoot(String::new()));
            assert_eq!(self.braun.hears(), Request::Shoot(1, None));
        }

        fn ends(self) {
            self.tell(Command::Finish);
            self.engine.join().unwrap();
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    #[test]
    fn a_photo_is_taken_before_a_hidden_camera_closes() {
        let mut stage = Stage::new("hidden");
        stage.shoots();
        stage.tell(Command::Hide(true));
        // braun still waits for the focus.
        assert!(stage.braun.hears_nothing(Duration::from_millis(300)));
        stage.braun.says(Reply::Captured(1));
        assert_eq!(stage.braun.hears(), Request::Close);
        stage.braun.saves(1);
        assert!(stage.saved().is_file());
        stage.ends();
    }

    #[test]
    fn a_photo_says_how_the_phone_was_held_and_when() {
        let mut stage = Stage::new("held");
        assert_eq!(stage.braun.hears(), Request::Open("back-main".into()));
        let mut shot = 0;
        let mut take = |stage: &mut Stage, up: &str| {
            shot += 1;
            stage.tell(Command::Shoot(up.into()));
            assert_eq!(stage.braun.hears(), Request::Shoot(shot, None));
            stage.braun.says(Reply::Captured(shot));
            stage.braun.saves(shot);
            let path = stage.saved();
            let mut bytes = std::fs::read(&path).unwrap();
            // The date in the photo is the one in its name.
            let [year, month, day, hour, minute] = crate::library::taken(&path).unwrap();
            let date = format!("{year:04}:{month:02}:{day:02} {hour:02}:{minute:02}:");
            assert!(bytes.windows(date.len()).any(|part| part == date.as_bytes()));
            bytes.truncate(64);
            let held = u16::from_le_bytes([bytes[30], bytes[31]]);
            (held, crate::library::info(&path).map(|info| (info.width, info.height)).unwrap())
        };
        // Held on its side, a photo is shown the other way round.
        assert_eq!(take(&mut stage, "normal"), (1, (32, 24)));
        assert_eq!(take(&mut stage, "left-up"), (6, (24, 32)));
        assert_eq!(take(&mut stage, "bottom-up"), (3, (32, 24)));
        assert_eq!(take(&mut stage, "right-up"), (8, (24, 32)));
        assert_eq!(take(&mut stage, "undefined"), (1, (32, 24)));
        // The front camera sees the phone turn the other way.
        stage.tell(Command::Open("front-main".into()));
        assert_eq!(stage.braun.hears(), Request::Open("front-main".into()));
        assert_eq!(take(&mut stage, "normal"), (1, (32, 24)));
        assert_eq!(take(&mut stage, "left-up"), (8, (24, 32)));
        assert_eq!(take(&mut stage, "bottom-up"), (3, (32, 24)));
        assert_eq!(take(&mut stage, "right-up"), (6, (24, 32)));
        // Nothing else is left beside the photos.
        assert_eq!(std::fs::read_dir(&stage.folder).unwrap().count(), 9);
        stage.ends();
    }

    /// braun opens the camera last asked for.
    fn opened() -> Reply {
        Reply::Opened {
            width: 3000,
            height: 4000,
            lens: true,
            slots: 3,
            slot_bytes: 1 << 14,
        }
    }

    #[test]
    fn the_lamp_and_the_exposure_come_back_as_they_should() {
        let mut stage = Stage::new("lamp");
        let open = |id: &str| Request::Open(id.into());
        assert_eq!(stage.braun.hears(), open("back-main"));
        stage.braun.says(opened());
        // Nothing to say while both are as a camera opens with.
        assert!(stage.braun.hears_nothing(Duration::from_millis(100)));
        stage.tell(Command::Light(LIGHT_ON));
        assert_eq!(stage.braun.hears(), Request::Light(LIGHT_ON));
        stage.tell(Command::Exposure(1.5));
        assert_eq!(stage.braun.hears(), Request::Exposure(1.5));
        // Another camera starts without the correction and has no lamp.
        stage.tell(Command::Open("front-main".into()));
        assert_eq!(stage.braun.hears(), open("front-main"));
        stage.braun.says(opened());
        assert!(stage.braun.hears_nothing(Duration::from_millis(100)));
        stage.tell(Command::Open("back-main".into()));
        assert_eq!(stage.braun.hears(), open("back-main"));
        stage.braun.says(opened());
        assert_eq!(stage.braun.hears(), Request::Light(LIGHT_ON));
        // Hidden, it goes dark at once, even while a photo is taken.
        stage.tell(Command::Exposure(-1.0));
        assert_eq!(stage.braun.hears(), Request::Exposure(-1.0));
        stage.tell(Command::Shoot(String::new()));
        assert_eq!(stage.braun.hears(), Request::Shoot(1, None));
        stage.tell(Command::Hide(true));
        assert_eq!(stage.braun.hears(), Request::Light(LIGHT_OFF));
        stage.tell(Command::Hide(false));
        assert_eq!(stage.braun.hears(), Request::Exposure(0.0));
        assert_eq!(stage.braun.hears(), Request::Light(LIGHT_ON));
        // Nor does it shine on until the photo is written.
        stage.tell(Command::Finish);
        assert_eq!(stage.braun.hears(), Request::Light(LIGHT_OFF));
        stage.braun.says(Reply::Captured(1));
        stage.braun.saves(1);
        stage.ends();
    }

    #[test]
    fn the_camera_is_free_before_anything_else_is_waited_for() {
        let mut stage = Stage::new("free");
        stage.shoots();
        stage.tell(Command::Light(LIGHT_ON));
        assert_eq!(stage.braun.hears(), Request::Light(LIGHT_ON));
        let mut braun = stage.braun;
        let written = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let writes = written.clone();
        let braun = std::thread::spawn(move || {
            assert_eq!(braun.hears(), Request::Light(LIGHT_OFF));
            std::thread::sleep(Duration::from_millis(200));
            braun.says(Reply::Captured(1));
            writes.store(true, std::sync::atomic::Ordering::SeqCst);
            braun.saves(1);
            braun
        });
        let mut waited = false;
        end(&stage.commands, stage.engine, || {
            assert!(written.load(std::sync::atomic::Ordering::SeqCst), "the camera is still taken");
            let braun = braun.join().unwrap();
            // Its session with braun is over; a program another test starts
            // may have the socket for a moment longer.
            let mut poll = libc::pollfd {
                fd: braun.socket.as_raw_fd(),
                events: 0,
                revents: 0,
            };
            // SAFETY: one valid pollfd.
            assert_eq!(unsafe { libc::poll(&mut poll, 1, 1000) }, 1);
            assert_ne!(poll.revents & libc::POLLHUP, 0);
            waited = true;
        });
        assert!(waited);
        let _ = std::fs::remove_dir_all(&stage.folder);
    }

    #[test]
    fn nothing_is_waited_for_while_the_camera_is_not_free() {
        let (commands, _inbox) = commands();
        while commands.try_send(Command::Photos(true)).is_ok() {}
        end(&commands, std::thread::spawn(std::thread::park), || panic!("waited"));
    }

    #[test]
    fn an_older_braun_hears_of_neither() {
        let mut cameras = phone();
        assert!(exposes(&cameras));
        for camera in &mut cameras {
            camera.light = false;
        }
        assert!(!exposes(&cameras));
        let (ours, theirs) = proto::pair().unwrap();
        let mut engine = Engine::new(connect, None, async_channel::bounded(8).0, async_channel::bounded(1).1);
        engine.session = Some(Box::new(Wire(theirs)));
        engine.cameras = cameras;
        engine.open = Some("back-main".into());
        engine.command(Command::Exposure(1.0));
        engine.command(Command::Light(LIGHT_ON));
        assert!(matches!(proto::recv(ours.as_fd(), false), Ok(None)));
    }

    #[test]
    fn a_silent_sensor_is_tried_once_more_and_then_when_asked() {
        let mut stage = Stage::new("silent");
        let open = Request::Open("back-main".into());
        assert_eq!(stage.braun.hears(), open);
        stage.braun.says(Reply::Failed(0, "OV50E40: no frame from the sensor".into()));
        stage.event(|event| match event {
            Event::Again => Some(()),
            Event::Failed(error) => panic!("{error}"),
            _ => None,
        });
        assert_eq!(stage.braun.hears(), open);
        let failed = |stage: &Stage| {
            stage.event(|event| match event {
                Event::Failed(error) => Some(error),
                _ => None,
            })
        };
        stage.braun.says(Reply::Failed(0, "OV50E40: no frame from the sensor".into()));
        assert_eq!(failed(&stage), "OV50E40: no frame from the sensor");
        assert!(stage.braun.hears_nothing(AGAIN + Duration::from_millis(300)));
        // Try again, as the window asks for it.
        stage.tell(Command::Hide(false));
        assert_eq!(stage.braun.hears(), open);
        // Two apps never take the camera back and forth.
        stage.braun.says(Reply::Failed(0, "another app took the camera".into()));
        failed(&stage);
        assert!(stage.braun.hears_nothing(AGAIN + Duration::from_millis(300)));
        stage.ends();
    }

    #[test]
    fn german_names_the_camera_that_failed() {
        denial_look::words::in_german(
            "engine::tests::german_names_the_camera_that_failed",
            crate::words::GERMAN,
            crate::words::GERMAN_ONE,
            || {
                assert_eq!(worded("S5KJN1: no frame from the sensor"), "S5KJN1: der Sensor liefert kein Bild");
                assert_eq!(worded("another app took the camera"), "Eine andere App verwendet die Kamera");
                assert_eq!(worded("S5KJN1: something new"), "S5KJN1: something new");
            },
        );
    }

    #[test]
    fn a_hidden_camera_does_not_wait_forever_and_not_without_a_photo() {
        let mut stage = Stage::new("late");
        stage.shoots();
        let hidden = Instant::now();
        stage.tell(Command::Hide(true));
        assert_eq!(stage.braun.hears(), Request::Close);
        let waited = hidden.elapsed();
        assert!(waited >= CLOSE && waited < CLOSE + Duration::from_secs(1), "{waited:?}");
        stage.braun.says(Reply::Captured(1));
        stage.tell(Command::Hide(false));
        assert_eq!(stage.braun.hears(), Request::Open("back-main".into()));
        let hidden = Instant::now();
        stage.tell(Command::Hide(true));
        assert_eq!(stage.braun.hears(), Request::Close);
        assert!(hidden.elapsed() < Duration::from_secs(1));
        stage.braun.saves(1);
        stage.ends();
    }

    #[test]
    fn a_camera_shown_again_during_a_burst_stays_open() {
        let mut stage = Stage::new("again");
        stage.shoots();
        stage.tell(Command::Hide(true));
        stage.tell(Command::Hide(false));
        stage.braun.says(Reply::Captured(1));
        assert!(stage.braun.hears_nothing(Duration::from_millis(300)));
        stage.braun.saves(1);
        stage.saved();
        stage.ends();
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
