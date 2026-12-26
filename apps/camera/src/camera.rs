//! The Camera window. A camera is judged on its picture, so it keeps to
//! Denial's mobile materials (denial/docs/MOBILE_APP_MATERIALS.md) as an
//! opaque window: always the dark palette on black, raised islands for the
//! controls, glass only over its own picture. The preview is centred, the
//! top pill holds the timer and the grid, the lenses sit on the preview with
//! a flower for a macro camera, and the last photo, the shutter and the
//! camera switch are centred under it. For video, the shutter is red, and the
//! pill says how long it has run.
//! The gallery (`gallery`) shows the photos one by one and as a grid.

mod gallery;

use denial_haptics::Haptics;
use denial_look::words::{Language, fill, language, numeral, tr};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use denial_look::mobile::GESTURE_INSET;
use denial_look::{Appearance, INSET, Look, SettingsWatch, Tween, decelerate, floating, motion, palette};
use denial_look_gpui::{Icon, color, icon, island, notice_chip, solid};
use gpui::{
    App, AsyncApp, AsyncWindowContext, ClickEvent, ClipboardItem, Context, DispatchPhase, ElementId, FocusHandle, Focusable, Font, FontWeight, HitboxBehavior, KeyDownEvent, ListState,
    ObjectFit, PinchEvent, RenderImage, SharedString, Stateful, Subscription, Svg, Task, TouchDragEvent, TouchPhase, Transformation, WeakEntity, Window, actions,
    canvas, div, img, prelude::*, px, radians, relative,
};

use braun::client::Info;
use braun::proto::{EXPOSURE_MOST, LIGHT_OFF, LIGHT_ON};

use crate::clipboard;
use crate::codes::{self, Code};
use crate::engine::{Command, Commands, Event, Facing, exposes};
use crate::flash::Flash;
use crate::library::{self, Loaded, Request};
use crate::turn;
use crate::wifi::{self, Refused};

use gallery::{GridRow, Picked, Viewer};

actions!(camera, [Back]);

/// The top pill, which holds the timer and the grid.
const BAR: f32 = 44.0;
/// The shutter: a ring, a gap and the release disc.
const SHUTTER: f32 = 80.0;
const RING: f32 = 4.0;
const RELEASE: f32 = 64.0;
const RELEASE_PRESSED: f32 = 56.0;
const RELEASE_BUSY: f32 = 44.0;
/// The preview outside what a video shows is this much darker.
const OUTSIDE: f32 = 0.6;
/// The dot before a video's time.
const DOT: f32 = 10.0;
/// The stop square the shutter shows during the timer.
const STOP: f32 = 26.0;
/// The last photo and the camera switch.
const SIDE: f32 = 52.0;
const SIDE_RADIUS: f32 = 12.0;
const ICON: f32 = 24.0;
/// Room under the preview for a chip above the shutter.
const CHIP_ROOM: f32 = 30.0;
/// The lens buttons on the preview, and their glass.
const ZOOM: f32 = 38.0;
const ZOOM_TINT: f32 = 0.35;
/// The crops each way's own camera offers.
const ZOOMS: [f32; 2] = [1.0, 2.0];
/// Two fingers crop any camera up to this far; more shows only blur.
const ZOOM_MOST: f32 = 6.0;
/// braun hears of a crop that keeps changing this often.
const ZOOM_EVERY: Duration = Duration::from_millis(66);
/// The timer's choices, seconds; 0 is off.
const TIMERS: [u32; 3] = [0, 3, 10];
/// The last photo grows from this part of its size when a photo is saved.
const ARRIVAL_FROM: f32 = 0.5;
/// The focus mark: it lands this much larger and settles.
const MARK: f32 = 64.0;
const MARK_LAND: f32 = 1.3;
const MARK_FOR: Duration = Duration::from_millis(900);
/// It stays this long where the exposure can be changed beside it.
const ADJUST_FOR: Duration = Duration::from_millis(3000);
/// The exposure's line beside the mark: a finger moves one stop in this many
/// lp, the sun on the line as far, and the sun comes in steps of this many
/// stops.
const STOP_LENGTH: f32 = 30.0;
const STOP_STEP: f32 = 0.1;
const SUN: f32 = 22.0;
/// The rule-of-thirds lines.
const GRID_ALPHA: f32 = 0.4;
/// Tint over the blurred last frame while the camera opens.
const OPENING_TINT: f32 = 0.35;
/// As much of a link as its card shows, in letters.
const LINK_SHOWN: usize = 200;
/// The preview blinks dark this deep when the burst starts.
const BLINK: f32 = 0.75;
/// One turn of the developing arc.
const SPIN: Duration = Duration::from_millis(900);
/// How far up from the lowest edge a swipe leaves the camera, lp.
const LEAVE: f32 = 56.0;
/// A code's card stays this long after the code was last seen.
const CODE_FOR: Duration = Duration::from_millis(4000);
/// One that was tapped stays this long after the last tap.
const CODE_HELD: Duration = Duration::from_secs(30);
/// Joining a network is given up after this.
const JOIN_FOR: Duration = Duration::from_secs(45);
/// The title over photos, as deniald's `front_camera` has it.
const PHOTOS_TITLE: &str = "Camera photos";
const NOTICE: Duration = Duration::from_millis(motion::NOTICE);

enum State {
    Opening,
    Live,
    Failed(SharedString),
}

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Camera,
    Viewer,
    Grid,
}

impl Screen {
    /// The window's title. deniald hands the volume keys to the viewfinder and
    /// knows the photos by this title, which is why it is never translated:
    /// over them the keys change the volume.
    fn title(self) -> SharedString {
        match self {
            Screen::Camera => denial_look_gpui::say("Camera"),
            Screen::Viewer | Screen::Grid => PHOTOS_TITLE.into(),
        }
    }
}

/// A video on its way.
#[derive(Clone, Copy, PartialEq)]
enum Filming {
    /// Asked for.
    Asked,
    /// It has run since.
    Since(Instant),
}

/// What the code before the camera says.
struct Card {
    code: Code,
    /// When it was last seen.
    seen: Instant,
    /// When the card was last tapped: it stays then, for whoever reads it.
    held: Option<Instant>,
    /// Asking whether to join the network.
    asks: bool,
}

impl Card {
    fn new(code: Code, now: Instant) -> Self {
        Self {
            code,
            seen: now,
            held: None,
            asks: false,
        }
    }

    fn holds(&self, now: Instant) -> bool {
        self.held.is_some_and(|held| now - held < CODE_HELD)
    }

    fn gone(&self, now: Instant) -> bool {
        !self.holds(now) && now - self.seen >= CODE_FOR
    }

    /// `code` is before the camera: true if this card gives way to it. A
    /// card in someone's hands does not.
    fn sees(&mut self, code: &Code, now: Instant) -> bool {
        if self.code == *code {
            self.seen = now;
            return false;
        }
        !self.holds(now)
    }
}

/// A sentence on a chip.
struct Notice {
    text: SharedString,
    at: Instant,
    /// Until it is tapped: whoever holds the phone may look elsewhere.
    stays: bool,
}

impl Notice {
    fn shows(&self, now: Instant) -> bool {
        self.stays || now - self.at < NOTICE
    }
}

/// The crop of the camera open.
struct Zoom {
    /// What the lens buttons show.
    now: f32,
    /// What braun was told last.
    told: f32,
    pinch: Option<Pinch>,
}

/// Two fingers on a picture.
#[derive(Clone, Copy)]
struct Pinch {
    /// The scale they started at.
    from: f32,
    /// How many times as far apart they are since.
    apart: f32,
}

impl Pinch {
    /// The scale once two fingers on a picture shown at `now` are `delta` more
    /// of the distance they started at apart: 1 to `most`. `pinch` is kept
    /// from one move to the next.
    fn follow(pinch: &mut Option<Pinch>, now: f32, phase: TouchPhase, delta: f32, most: f32) -> f32 {
        let start = Pinch { from: now, apart: 1.0 };
        let mut held = pinch.filter(|_| phase != TouchPhase::Started).unwrap_or(start);
        held.apart += delta;
        *pinch = (!matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled)).then_some(held);
        (held.from * held.apart).clamp(1.0, most)
    }
}

impl Zoom {
    const WHOLE: Zoom = Zoom {
        now: 1.0,
        told: 1.0,
        pinch: None,
    };

    /// Two fingers move apart or together.
    fn pinched(&mut self, phase: TouchPhase, delta: f32) {
        let crop = Pinch::follow(&mut self.pinch, self.now, phase, delta, ZOOM_MOST);
        self.now = (crop * 100.0).round() / 100.0;
    }

    /// Which of the lenses `crops`, narrower and narrower, shows this crop:
    /// the last one it is not wider than.
    fn lens(&self, crops: impl Iterator<Item = f32>) -> Option<usize> {
        crops.enumerate().filter(|&(_, crop)| crop <= self.now).map(|(at, _)| at).last()
    }
}

struct Mark {
    x: f32,
    y: f32,
    settle: Tween,
    /// When the exposure was last changed beside it.
    touched: Instant,
}

impl Mark {
    /// How much of its time is over, 0 to 1; none once it is gone.
    fn aged(&self, now: Instant, adjusts: bool) -> Option<f32> {
        let lasts = if adjusts { ADJUST_FOR } else { MARK_FOR };
        let age = (now - self.touched).as_secs_f32() / lasts.as_secs_f32();
        (age < 1.0).then_some(age)
    }
}

pub struct Camera {
    look: Look,
    haptics: Haptics,
    font: Font,
    focus_handle: FocusHandle,
    commands: Commands,
    recycle: async_channel::Sender<Vec<u8>>,
    library: async_channel::Sender<Request>,
    screen: Screen,
    /// Over the lock screen: no photo taken before is known here, and the
    /// top bar has a way out.
    locked: bool,
    /// The screen fading in.
    entered: Option<Tween>,
    /// The window can be seen; Denial suspends it otherwise.
    shown: bool,
    /// What the camera was last told: closed (true) or open.
    closed: bool,
    /// The phone's edge that is up, as steinerd names it, followed while the
    /// camera is open.
    up: String,
    _up: Option<Task<()>>,
    /// The angle the controls stand at, and the one they turn from, degrees.
    angle: f32,
    angle_from: f32,
    angle_tween: Option<Tween>,
    /// Wider than tall: Denial has turned the whole window, and the controls
    /// stay as they are in it.
    wide: bool,
    /// The last photo's thumbnail as it stands on the camera screen, and what
    /// it was made from.
    last: Option<(PathBuf, f32, Arc<RenderImage>)>,

    /// The cameras braun offers.
    cameras: Vec<Info>,
    /// The camera open or opening.
    camera: Option<String>,
    facing: Facing,
    /// How many times as tall as it is wide the open camera's frame is,
    /// upright.
    aspect: f32,
    /// The open camera can focus.
    lens: bool,
    state: State,
    preview: Option<Arc<RenderImage>>,
    zoom: Zoom,
    /// Tells braun of the crop while it keeps changing.
    zooming: bool,
    _zooming: Option<Task<()>>,
    /// The lens the flower left, its camera and crop: a second tap goes
    /// back to it.
    before_macro: Option<(String, f32)>,
    grid: bool,
    /// Seconds the timer waits; 0 is off.
    timer: u32,
    /// When the timer takes the photo.
    countdown: Option<Instant>,
    _countdown: Option<Task<()>>,
    /// The shutter takes videos.
    video: bool,
    filming: Option<Filming>,
    /// Counts a running video's seconds.
    _filming: Option<Task<()>>,
    /// The minutes the disk has room for, once they are few.
    film_left: Option<u64>,
    /// The burst is being taken.
    capturing: bool,
    /// Photos being developed.
    developing: usize,
    flash: Option<Tween>,
    mark: Option<Mark>,
    /// Stops more or less than metered, for the camera open.
    exposure: f32,
    /// The exposure a finger moving over the preview started from.
    adjusting: Option<f32>,
    /// What the lamp does for photos.
    photo_flash: Flash,
    /// The lamp is lit for videos; off whenever the shutter turns to them.
    light: bool,
    /// The switch's half turn when the cameras change.
    turn: Option<Tween>,
    /// The last photo growing into its place when it is saved.
    arrival: Option<Tween>,
    notice: Option<Notice>,
    card: Option<Card>,
    _card: Option<Task<()>>,
    /// A network being joined.
    joining: bool,
    _joining: Option<Task<()>>,

    /// Newest first.
    photos: Vec<PathBuf>,
    thumbnails: HashMap<PathBuf, Arc<RenderImage>>,
    /// The photos the viewer shows and its neighbours, screen-sized.
    screens: HashMap<PathBuf, Arc<RenderImage>>,
    asked_thumbnails: HashSet<PathBuf>,
    /// The photos whose thumbnails the grid needs, beside the newest one's.
    kept: Range<usize>,
    asked_screens: HashSet<PathBuf>,
    /// The zoomed photo at its full size, and the one asked for.
    full: Option<(PathBuf, Arc<RenderImage>)>,
    asked_full: Option<PathBuf>,
    viewer: Viewer,
    /// The grid's rows, a day's caption or a row of its photos, worked out
    /// when the photos change.
    grid_rows: Vec<GridRow>,
    grid_list: ListState,
    /// The photos picked in the grid, to delete.
    picked: Picked,
    /// The status bar's height over the window, where Camera lays itself
    /// out under it.
    status_top: f32,

    _insets: Option<Subscription>,
    _events: Task<()>,
    _loaded: Task<()>,
    _settings: Task<()>,
    _visibility: Subscription,
}

impl Focusable for Camera {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// Denial's look as the camera wears it: dark and opaque whatever the
/// appearance, so nothing but the picture colours what is seen.
fn camera_look() -> Look {
    let mut look = Look::load();
    look.appearance = Appearance::Dark;
    look.palette = palette::DARK;
    look.window_alpha = 1.0;
    look.panel_alpha = 1.0;
    look
}

impl Camera {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        locked: bool,
        commands: Commands,
        events: async_channel::Receiver<Event>,
        recycle: async_channel::Sender<Vec<u8>>,
        library: async_channel::Sender<Request>,
        loaded: async_channel::Receiver<Loaded>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // On a phone the camera reaches the top of the screen: photos show
        // under the status bar, and the bars sit below it.
        let (status_top, insets) = denial_look_gpui::under_status_bar(window, cx, |this: &mut Self| &mut this.status_top);
        let look = camera_look();
        let (haptics, taps) = Haptics::start(denial_look::vibration_strength());
        cx.background_spawn(taps).detach();
        let mut camera = Self {
            font: gpui::font(look.font_family(&cx.text_system().all_font_names())),
            look,
            haptics,
            focus_handle: cx.focus_handle(),
            commands,
            recycle,
            library,
            screen: Screen::Camera,
            locked,
            entered: None,
            shown: true,
            closed: false,
            up: String::new(),
            _up: Some(Self::follow_up(cx)),
            angle: 0.0,
            angle_from: 0.0,
            angle_tween: None,
            wide: false,
            last: None,
            cameras: Vec::new(),
            camera: None,
            facing: Facing::Back,
            aspect: 4.0 / 3.0,
            lens: false,
            state: State::Opening,
            preview: None,
            zoom: Zoom::WHOLE,
            zooming: false,
            _zooming: None,
            before_macro: None,
            grid: false,
            timer: 0,
            countdown: None,
            _countdown: None,
            video: false,
            filming: None,
            _filming: None,
            film_left: None,
            capturing: false,
            developing: 0,
            flash: None,
            mark: None,
            exposure: 0.0,
            adjusting: None,
            photo_flash: Flash::load(),
            light: false,
            turn: None,
            arrival: None,
            notice: None,
            card: None,
            _card: None,
            joining: false,
            _joining: None,
            photos: if locked { Vec::new() } else { library::photos() },
            thumbnails: HashMap::new(),
            screens: HashMap::new(),
            asked_thumbnails: HashSet::new(),
            kept: 0..0,
            asked_screens: HashSet::new(),
            full: None,
            asked_full: None,
            viewer: Viewer::default(),
            grid_rows: Vec::new(),
            grid_list: denial_look_gpui::list_state(0),
            picked: Picked::default(),
            status_top,
            _insets: insets,
            _events: cx.spawn_in(window, async move |this, cx| Self::follow(this, events, cx).await),
            _loaded: cx.spawn_in(window, async move |this, cx| Self::follow_library(this, loaded, cx).await),
            _settings: cx.spawn(async move |this, cx| Self::follow_settings(this, cx).await),
            // Denial suspends a window no one can see; the camera closes
            // with it.
            _visibility: cx.observe_window_visibility(window, |this, visibility, _, cx| {
                this.shown = visibility.is_visible();
                this.sync_camera(cx);
            }),
        };
        if let Some(newest) = camera.photos.first().cloned() {
            camera.ask_thumbnail(newest);
        }
        camera.regroup();
        if camera.photo_flash != Flash::Off {
            camera.sync_light();
        }
        camera
    }

    async fn follow(this: WeakEntity<Self>, events: async_channel::Receiver<Event>, cx: &mut AsyncWindowContext) {
        while let Ok(event) = events.recv().await {
            if this
                .update_in(cx, |view, window, cx| view.event(event, window, cx))
                .is_err()
            {
                return;
            }
        }
    }

    async fn follow_library(
        this: WeakEntity<Self>,
        loaded: async_channel::Receiver<Loaded>,
        cx: &mut AsyncWindowContext,
    ) {
        while let Ok(image) = loaded.recv().await {
            if this
                .update_in(cx, |view, window, cx| view.loaded(image, window, cx))
                .is_err()
            {
                return;
            }
        }
    }

    fn follow_up(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let followed = turn::follow(|up| {
                let _ = this.update(cx, |view, cx| view.held(up, cx));
            });
            if let Err(error) = followed.await {
                eprintln!("camera: which way up the phone is held: {error}");
            }
        })
    }

    /// The phone has this edge `up` now: the controls turn upright.
    fn held(&mut self, up: String, cx: &mut Context<Self>) {
        let angle = turn::nearest(self.angle, turn::upright(&up));
        self.up = up;
        if angle != self.angle {
            self.angle_from = self.angle_at(Instant::now());
            self.angle = angle;
            self.angle_tween = Some(self.look.tween(motion::SLIDE));
            cx.notify();
        }
    }

    fn angle_at(&self, now: Instant) -> f32 {
        if self.wide {
            return 0.0;
        }
        let t = self.angle_tween.map_or(1.0, |tween| decelerate(tween.progress(now)));
        self.angle_from + (self.angle - self.angle_from) * t
    }

    /// `icon` as it stands upright, `more` degrees further.
    fn stand(&self, icon: Svg, now: Instant, more: f32) -> Svg {
        icon.with_transformation(Transformation::rotate(radians((self.angle_at(now) + more).to_radians())))
    }

    /// Keeps `last` the newest photo's thumbnail, turned as the controls are.
    fn stand_last(&mut self, window: &mut Window) {
        let newest = self.photos.first();
        let angle = if self.wide { 0.0 } else { self.angle };
        let made = self.last.as_ref().map(|(path, angle, _)| (path, *angle));
        if made.is_some_and(|made| Some(made) == newest.map(|path| (path, angle))) {
            return;
        }
        let turned = newest.and_then(|path| {
            let image = turn::turned(self.thumbnails.get(path)?, angle)?;
            Some((path.clone(), angle, image))
        });
        // The one before stays until the new one is decoded.
        if (turned.is_some() || newest.is_none())
            && let Some((.., old)) = std::mem::replace(&mut self.last, turned)
        {
            let _ = window.drop_image(old);
        }
    }

    /// Takes Denial's look afresh whenever its settings change.
    async fn follow_settings(this: WeakEntity<Self>, cx: &mut AsyncApp) {
        let mut watch = match SettingsWatch::new() {
            Ok(watch) => watch,
            Err(error) => return eprintln!("camera: following Denial's settings: {error}"),
        };
        loop {
            if let Err(error) = watch.changed().await {
                return eprintln!("camera: following Denial's settings: {error}");
            }
            let (look, strength) = cx
                .background_spawn(async { (camera_look(), denial_look::vibration_strength()) })
                .await;
            let taken = this.update(cx, |view, cx| {
                view.font = gpui::font(look.font_family(&cx.text_system().all_font_names()));
                view.look = look;
                view.haptics.set_strength(strength);
                cx.notify();
            });
            if taken.is_err() {
                return;
            }
        }
    }

    fn event(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        if taps(&event) {
            self.haptics.click();
        }
        match event {
            // Opening lasts until the first frame: the last frame shown
            // stays blurred until then.
            Event::Cameras(cameras) => {
                // The camera thread opens the main back camera until told
                // otherwise.
                if self.camera.is_none() {
                    self.camera = Facing::Back.camera(&cameras).map(|camera| camera.id.clone());
                }
                self.cameras = cameras;
            }
            Event::Opened { id, aspect, lens } => {
                if let Some(camera) = self.cameras.iter().find(|camera| camera.id == id) {
                    self.facing = Facing::of(camera);
                }
                self.camera = Some(id);
                self.aspect = aspect;
                self.lens = lens;
            }
            Event::Preview(image) => {
                if let Some(old) = self.preview.replace(image) {
                    let _ = window.drop_image(old.clone());
                    if let Ok(old) = Arc::try_unwrap(old)
                        && let Some(frame) = old.into_frames().into_iter().next()
                    {
                        let _ = self.recycle.try_send(frame.image.into_bytes());
                    }
                }
                self.state = State::Live;
            }
            Event::Captured => self.capturing = false,
            Event::Saved(path) => {
                self.developing = self.developing.saturating_sub(1);
                if !self.photos.contains(&path) {
                    self.photos.insert(0, path.clone());
                    self.regroup();
                    // The viewer keeps showing the photo it showed.
                    if self.screen != Screen::Camera {
                        self.viewer.index += 1;
                    }
                }
                self.ask_thumbnail(path);
                self.arrival = Some(self.look.tween(motion::NEW_MESSAGE));
                self.note(tr("Saved to Pictures"));
            }
            Event::PhotoFailed(error) => {
                self.capturing = false;
                self.developing = self.developing.saturating_sub(1);
                self.note(error);
            }
            Event::Filming => {
                self.filming = Some(Filming::Since(Instant::now()));
                self._filming = Some(cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(Duration::from_secs(1)).await;
                        let running = this.update(cx, |view, cx| {
                            cx.notify();
                            view.filming.is_some()
                        });
                        if !matches!(running, Ok(true)) {
                            return;
                        }
                    }
                }));
            }
            Event::FilmLeft(minutes) => self.film_left = minutes,
            Event::FilmEnded => {
                self.film_left = None;
                self.filming = None;
                self._filming = None;
            }
            Event::Filmed(Ok(())) => self.note(tr("Saved to Videos")),
            Event::Filmed(Err(error)) => {
                self.filming = None;
                self.note(error);
                if let Some(notice) = &mut self.notice {
                    notice.stays = true;
                }
            }
            Event::Code(code) => return self.found(code, cx),
            Event::Again => self.state = State::Opening,
            Event::Failed(error) => self.state = State::Failed(error.into()),
        }
        cx.notify();
    }

    fn loaded(&mut self, image: Loaded, window: &mut Window, cx: &mut Context<Self>) {
        match image {
            Loaded::Thumbnail(path, image) => {
                if self.kept_thumbnails().any(|kept| *kept == path) {
                    self.thumbnails.insert(path, image);
                } else {
                    self.asked_thumbnails.remove(&path);
                    let _ = window.drop_image(image);
                }
            }
            Loaded::Screen(path, image) => {
                if self.wanted_screens().contains(&path) {
                    self.screens.insert(path, image);
                } else {
                    self.asked_screens.remove(&path);
                    let _ = window.drop_image(image);
                }
            }
            Loaded::Full(path, image) => {
                if self.wanted_full().as_ref() == Some(&path) {
                    if let Some((_, old)) = self.full.replace((path, image)) {
                        let _ = window.drop_image(old);
                    }
                } else {
                    let _ = window.drop_image(image);
                }
            }
            Loaded::Failed(path) => eprintln!("camera: cannot show {}", path.display()),
        }
        cx.notify();
    }

    fn ask_thumbnail(&mut self, path: PathBuf) {
        if self.asked_thumbnails.insert(path.clone()) {
            let _ = self.library.try_send(Request::Thumbnail(path));
        }
    }

    fn note(&mut self, text: impl Into<SharedString>) {
        self.notice = Some(Notice {
            text: text.into(),
            at: Instant::now(),
            stays: false,
        });
    }

    /// Opens the camera on the camera screen while the window is seen, and
    /// closes it otherwise.
    fn sync_camera(&mut self, cx: &mut Context<Self>) {
        let closed = !self.shown || self.screen != Screen::Camera;
        if closed != self.closed && self.commands.try_send(Command::Hide(closed)).is_ok() {
            self.closed = closed;
            self.exposure = 0.0;
            self.mark = None;
            self.card = None;
            if closed {
                // The timer would find no camera.
                self.cancel_countdown();
                self._up = None;
            } else {
                self.state = State::Opening;
                self._up = Some(Self::follow_up(cx));
                // The camera over the lock screen may have changed it.
                let kept = Flash::load();
                if kept != self.photo_flash {
                    self.photo_flash = kept;
                    self.sync_light();
                }
            }
        }
    }

    fn go(&mut self, screen: Screen, window: &mut Window, cx: &mut Context<Self>) {
        // The camera closes with this screen, and a video would end.
        if self.filming.is_some() {
            return;
        }
        if screen != Screen::Camera {
            self.cancel_countdown();
        }
        self.screen = screen;
        window.set_window_title(&screen.title());
        self.entered = Some(self.look.tween(motion::IN));
        self.sync_camera(cx);
        cx.notify();
    }

    /// The shutter: the photo now, or after the timer; during the timer, a
    /// stop; after a failure, another try.
    fn release(&mut self, cx: &mut Context<Self>) {
        if matches!(self.state, State::Failed(_)) {
            self.cancel_countdown();
            self.retry(cx);
        } else if self.countdown.is_some() {
            self.cancel_countdown();
            cx.notify();
        } else if self.filming.is_some() {
            let _ = self.commands.try_send(Command::Film(false));
        } else if self.timer > 0 {
            if matches!(self.state, State::Live) && !self.capturing {
                self.start_countdown(cx);
            }
        } else {
            self.shoot(cx);
        }
    }

    /// The volume keys, which Denial hands to the camera in front, are the
    /// shutter on its screen.
    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !volume(&event.keystroke.key) {
            return;
        }
        cx.stop_propagation();
        // A key held down repeats; it takes one photo.
        if !event.is_held && self.shown && self.screen == Screen::Camera {
            self.release(cx);
        }
    }

    /// Opens the camera that failed again; the camera thread also looks for
    /// braun and its cameras anew when it had none.
    fn retry(&mut self, cx: &mut Context<Self>) {
        if self.commands.try_send(Command::Hide(self.closed)).is_ok() {
            self.state = State::Opening;
            self.exposure = 0.0;
            cx.notify();
        }
    }

    fn start_countdown(&mut self, cx: &mut Context<Self>) {
        self.countdown = Some(Instant::now() + Duration::from_secs(self.timer.into()));
        self._countdown = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                let waiting = this.update(cx, |view, cx| {
                    let Some(end) = view.countdown else {
                        return false;
                    };
                    cx.notify();
                    if Instant::now() < end {
                        return true;
                    }
                    view.countdown = None;
                    view.shoot(cx);
                    false
                });
                if !matches!(waiting, Ok(true)) {
                    return;
                }
            }
        }));
        cx.notify();
    }

    fn cancel_countdown(&mut self) {
        self.countdown = None;
        self._countdown = None;
    }

    fn shoot(&mut self, cx: &mut Context<Self>) {
        if self.capturing || !matches!(self.state, State::Live) {
            return;
        }
        if self.films() {
            if self.commands.try_send(Command::Film(true)).is_ok() {
                self.filming = Some(Filming::Asked);
                cx.notify();
            }
            return;
        }
        if self.commands.try_send(Command::Shoot(self.up.clone())).is_ok() {
            self.capturing = true;
            self.developing += 1;
            self.flash = Some(self.look.tween(motion::OUT));
            cx.notify();
        }
    }

    /// braun records video from the open camera.
    fn can_film(&self) -> bool {
        self.cameras
            .iter()
            .any(|camera| Some(&camera.id) == self.camera.as_ref() && camera.video)
    }

    /// The shutter takes a video now.
    fn films(&self) -> bool {
        self.video && self.can_film()
    }

    /// Turns to the other way's own camera.
    fn switch(&mut self, cx: &mut Context<Self>) {
        let next = self.facing.other();
        let Some(id) = next.camera(&self.cameras).map(|camera| camera.id.clone()) else {
            return;
        };
        if self.open(id) {
            self.facing = next;
            self.before_macro = None;
            self.turn = Some(self.look.tween(motion::SLIDE));
            cx.notify();
        }
    }

    /// Opens camera `id`, unless a burst or a video is being taken; true if
    /// asked.
    fn open(&mut self, id: String) -> bool {
        if self.capturing || self.filming.is_some() || self.commands.try_send(Command::Open(id.clone())).is_err() {
            return false;
        }
        self.camera = Some(id);
        self.state = State::Opening;
        self.mark = None;
        self.exposure = 0.0;
        // It may take photos only.
        self.sync_light();
        true
    }

    /// A lens button: camera `id` at `crop`; true if asked.
    fn pick(&mut self, id: &str, crop: f32, cx: &mut Context<Self>) -> bool {
        if self.camera.as_deref() != Some(id) && !self.open(id.to_string()) {
            return false;
        }
        self.before_macro = None;
        self.set_zoom(crop, cx);
        cx.notify();
        true
    }

    /// The flower: the macro camera whole, and on a second tap the lens it
    /// was picked from.
    fn toggle_macro(&mut self, cx: &mut Context<Self>) {
        let id_of = |camera: &Info| camera.id.clone();
        let Some(id) = self.facing.macro_camera(&self.cameras).map(id_of) else {
            return;
        };
        let own = self.facing.camera(&self.cameras).map(id_of);
        let before = self.before_macro.as_ref();
        let tap = macro_tap(self.camera.as_deref(), &id, before, own.as_deref());
        // Opening the macro keeps the lens it leaves; going back forgets it.
        let left = self.camera.clone().map(|camera| (camera, self.zoom.now));
        let (camera, crop, back_to, said) = match tap {
            Some(MacroTap::Open) => (id, 1.0, left, tr("Macro on")),
            Some(MacroTap::Back(camera, crop)) => (camera, crop, None, tr("Macro off")),
            None => return,
        };
        if self.pick(&camera, crop, cx) {
            self.before_macro = back_to;
            self.note(said);
        }
    }

    /// The lens buttons facing this way, widest first: this way's own
    /// camera at each of `ZOOMS`, and each other camera the device places
    /// against the main one. Each is the camera, its crop and the main
    /// camera's zoom that shows the same.
    fn lenses(&self) -> Vec<(String, f32, f32)> {
        let Some(own) = self.facing.camera(&self.cameras) else {
            return Vec::new();
        };
        let base = own.zoom.unwrap_or(1.0);
        let mut lenses: Vec<_> = ZOOMS.iter().map(|&crop| (own.id.clone(), crop, base * crop)).collect();
        lenses.extend(
            self.facing
                .cameras(&self.cameras)
                .filter(|camera| camera.id != own.id)
                .filter_map(|camera| Some((camera.id.clone(), 1.0, camera.zoom?))),
        );
        lenses.sort_by(|a, b| a.2.total_cmp(&b.2));
        lenses
    }

    fn set_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        self.zoom.pinch = None;
        if zoom != self.zoom.now {
            self.zoom.now = zoom;
            self.zoomed(cx);
        }
    }

    /// Two fingers on the preview, or on a touchpad over it: the crop follows
    /// them between the lens buttons' steps and past them.
    fn pinch(&mut self, event: &PinchEvent, cx: &mut Context<Self>) {
        if !matches!(self.state, State::Live) {
            return;
        }
        let before = self.zoom.now;
        self.zoom.pinched(event.phase, event.delta);
        if self.zoom.now != before {
            self.zoomed(cx);
        }
    }

    /// The crop changed: braun hears of it at once, and of what follows only
    /// so often, but always of the last.
    fn zoomed(&mut self, cx: &mut Context<Self>) {
        self.mark = None;
        cx.notify();
        if std::mem::replace(&mut self.zooming, true) {
            return;
        }
        self.tell_zoom();
        self._zooming = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(ZOOM_EVERY).await;
                let goes_on = this.update(cx, |view, _| {
                    view.zooming = view.zoom.now != view.zoom.told;
                    view.tell_zoom();
                    view.zooming
                });
                if !matches!(goes_on, Ok(true)) {
                    return;
                }
            }
        }));
    }

    fn tell_zoom(&mut self) {
        let zoom = self.zoom.now;
        if zoom != self.zoom.told && self.commands.try_send(Command::Zoom(zoom)).is_ok() {
            self.zoom.told = zoom;
        }
    }

    /// A tap on the preview: focus there, and with a braun that can, meter
    /// there and offer to change the exposure.
    fn focus_at(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        // Beside a card held, a tap lets go of it.
        if let Some(card) = self.card.as_mut().filter(|card| card.holds(Instant::now())) {
            card.held = None;
            card.asks = false;
            return cx.notify();
        }
        let adjusts = exposes(&self.cameras);
        if !(self.lens || adjusts) || !matches!(self.state, State::Live) {
            return;
        }
        // What is tapped is metered afresh.
        self.expose(0.0);
        if self.commands.try_send(Command::Focus(x, y)).is_ok() {
            self.mark = Some(Mark {
                x,
                y,
                settle: self.look.tween(motion::LIFT),
                touched: Instant::now(),
            });
            cx.notify();
        }
    }

    fn expose(&mut self, stops: f32) {
        if stops != self.exposure && self.commands.try_send(Command::Exposure(stops)).is_ok() {
            self.exposure = stops;
        }
    }

    /// A finger moving up or down over the preview while the mark shows
    /// changes the exposure; true while the touch is ours.
    fn adjust(&mut self, event: &TouchDragEvent, cx: &mut Context<Self>) -> bool {
        let now = Instant::now();
        let adjusts = exposes(&self.cameras);
        let Some(mark) = self.mark.as_mut().filter(|mark| adjusts && mark.aged(now, true).is_some()) else {
            self.adjusting = None;
            return false;
        };
        if event.phase == TouchPhase::Started {
            self.adjusting = Some(self.exposure);
        }
        let Some(from) = self.adjusting else {
            return false;
        };
        mark.touched = now;
        self.expose(stops(from, f32::from(event.start_position.y - event.position.y)));
        if matches!(event.phase, TouchPhase::Ended | TouchPhase::Cancelled) {
            self.adjusting = None;
        }
        cx.notify();
        true
    }

    /// A code is before the camera: its card shows, until it has not been seen
    /// for a while. Nothing else comes of it.
    fn found(&mut self, code: Code, cx: &mut Context<Self>) {
        if !reads(self.locked, self.films(), self.closed) {
            return;
        }
        let now = Instant::now();
        if self.card.as_mut().is_some_and(|card| !card.sees(&code, now)) {
            return;
        }
        self.card = Some(Card::new(code, now));
        self._card = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(500)).await;
                let shown = this.update(cx, |view, cx| {
                    let gone = view.card.as_ref().is_none_or(|card| card.gone(Instant::now()));
                    if gone {
                        view.card = None;
                        cx.notify();
                    }
                    !gone
                });
                if !matches!(shown, Ok(true)) {
                    return;
                }
            }
        }));
        cx.notify();
    }

    /// The card, tapped: it stays from now on. None over the lock screen and
    /// wherever else codes are not heeded, so nothing on it does anything
    /// there.
    fn tapped_card(&mut self) -> Option<&mut Card> {
        let reads = reads(self.locked, self.films(), self.closed);
        let card = self.card.as_mut().filter(|_| reads)?;
        card.held = Some(Instant::now());
        Some(card)
    }

    /// Copy on the card: the address or the text, or the network's password,
    /// marked as one.
    fn copy_code(&mut self, cx: &mut Context<Self>) {
        let Some(card) = self.tapped_card() else {
            return;
        };
        let text = match card.code.clone() {
            Code::Link { url, .. } => url,
            Code::Text(text) => text,
            Code::Wifi { password: None, .. } => return,
            Code::Wifi { password: Some(password), .. } => {
                let copying = cx.background_spawn(async move { clipboard::copy_secret(&password) });
                return cx
                    .spawn(async move |this, cx| {
                        let copied = copying.await;
                        let _ = this.update(cx, |view, cx| {
                            view.note(tr(if copied { "Password copied" } else { "Not copied" }));
                            cx.notify();
                        });
                    })
                    .detach();
            }
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.note(tr("Copied"));
        cx.notify();
    }

    /// Connect on a network's card: first it asks, and joins once that is
    /// tapped too.
    fn connect(&mut self, cx: &mut Context<Self>) {
        let joining = self.joining;
        let Some(card) = self.tapped_card().filter(|_| !joining) else {
            return;
        };
        let Code::Wifi { name, password, join: Some(join) } = card.code.clone() else {
            return;
        };
        cx.notify();
        if !std::mem::replace(&mut card.asks, true) {
            return;
        }
        self.card = None;
        self.joining = true;
        self.note(fill("Connecting to {name}", &[("name", &name)]));
        self._joining = Some(cx.spawn(async move |this, cx| {
            let limit = cx.background_executor().timer(JOIN_FOR);
            let joined = wifi::join(&name, password.as_deref(), join, limit).await;
            let _ = this.update(cx, |view, cx| {
                view.joining = false;
                view.note(match joined {
                    Ok(()) => fill("Connected to {name}", &[("name", &name)]),
                    Err(Refused(why)) => fill("Not connected: {error}", &[("error", tr(why))]),
                });
                cx.notify();
            });
        }));
    }

    /// The button on a link's card: the address goes to the browser. Never
    /// from over the lock screen.
    fn open_link(&mut self, url: &str, cx: &mut Context<Self>) {
        if reads(self.locked, self.films(), self.closed) {
            self.card = None;
            cx.open_url(url);
            cx.notify();
        }
    }

    /// The camera open has a lamp.
    fn has_light(&self) -> bool {
        self.cameras
            .iter()
            .any(|camera| Some(&camera.id) == self.camera.as_ref() && camera.light)
    }

    fn sync_light(&self) {
        let _ = self.commands.try_send(Command::Light(lamp(self.photo_flash, self.light, self.films())));
    }

    fn back(&mut self, _: &Back, window: &mut Window, cx: &mut Context<Self>) {
        match self.screen {
            Screen::Camera if self.locked => window.remove_window(),
            Screen::Camera => {}
            Screen::Viewer => self.viewer_back(window, cx),
            Screen::Grid if self.picked.back() => cx.notify(),
            Screen::Grid => self.go(Screen::Camera, window, cx),
        }
    }

    /// The preview's place: centred in the window, as wide as the window
    /// allows, in the camera's upright aspect, leaving room for the top
    /// pill above and the controls below.
    fn preview_bounds(&self, width: f32, height: f32) -> (f32, f32, f32, f32) {
        let aspect = self.aspect;
        let above = self.status_top + 2.0 * INSET + BAR;
        let below = GESTURE_INSET + (SHUTTER + 2.0 * CHIP_ROOM);
        let room = (height - above - below).max(0.0);
        let mut preview_width = width - 2.0 * INSET;
        let mut preview_height = preview_width * aspect;
        if preview_height > room {
            preview_height = room;
            preview_width = preview_height / aspect;
        }
        let top = ((height - preview_height) / 2.0).clamp(above, (height - below - preview_height).max(above));
        ((width - preview_width) / 2.0, top, preview_width, preview_height)
    }

    fn animating(&self, now: Instant) -> bool {
        let running = |tween: &Option<Tween>| tween.is_some_and(|tween| tween.running(now));
        running(&self.entered)
            || match self.screen {
                Screen::Camera => {
                    running(&self.flash)
                        || running(&self.angle_tween)
                        || running(&self.turn)
                        || running(&self.arrival)
                        || self.developing > 0
                        || self
                            .mark
                            .as_ref()
                            .is_some_and(|mark| mark.aged(now, exposes(&self.cameras)).is_some())
                        || self.notice.as_ref().is_some_and(|notice| !notice.stays && notice.shows(now))
                }
                Screen::Viewer => self.viewer.animating(now),
                Screen::Grid => self.notice.as_ref().is_some_and(|notice| !notice.stays && notice.shows(now)),
            }
    }

    /// A raised round control: its pressed fill is the control colour.
    fn round(&self, id: &'static str, diameter: f32) -> Stateful<gpui::Div> {
        let pressed = solid(self.look.palette.control);
        island(&self.look)
            .id(id)
            .flex_none()
            .size(px(diameter))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .active(move |control| control.bg(pressed))
    }

    /// A button with a word in it, on an island over the preview.
    fn pill(&self, id: &'static str, label: &'static str) -> Stateful<gpui::Div> {
        div()
            .id(id)
            .h(px(BAR))
            .px(px(20.))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(solid(self.look.palette.control))
            .text_size(px(15.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(solid(self.look.palette.foreground))
            .cursor_pointer()
            .active(|pill| pill.opacity(0.7))
            .child(label)
    }

    fn top_bar(&self, top: f32, now: Instant, cx: &mut Context<Self>) -> impl IntoElement {
        let look = &self.look;
        let tint = |on: bool| solid(if on { look.accent } else { look.palette.foreground });
        let pressed = solid(look.palette.control);
        let button = |id: &'static str| {
            div()
                .id(id)
                .h_full()
                .min_w(px(BAR))
                .px(px(10.))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .rounded_full()
                .cursor_pointer()
                .active(move |button| button.bg(pressed))
        };
        let timer_on = self.timer > 0;
        let timer = button("timer")
            .child(self.stand(icon(Icon::Timer, px(20.), tint(timer_on)), now, 0.0))
            .when(timer_on, |button| {
                button
                    .text_color(tint(true))
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(fill("{seconds} s", &[("seconds", &self.timer.to_string())]))
            })
            .on_click(cx.listener(|this, _, _, cx| {
                let at = TIMERS.iter().position(|&timer| timer == this.timer).unwrap_or(0);
                this.timer = TIMERS[(at + 1) % TIMERS.len()];
                this.note(match this.timer {
                    0 => tr("Timer off").to_string(),
                    seconds => fill("Timer {seconds} s", &[("seconds", &seconds.to_string())]),
                });
                cx.notify();
            }));
        let grid = button("grid")
            .child(self.stand(icon(Icon::Gridlines, px(20.), tint(self.grid)), now, 0.0))
            .on_click(cx.listener(|this, _, _, cx| {
                this.grid = !this.grid;
                cx.notify();
            }));
        let video = self.can_film().then(|| {
            button("video")
                .child(self.stand(icon(Icon::Video, px(20.), tint(self.video)), now, 0.0))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.cancel_countdown();
                    this.video = !this.video;
                    this.light = false;
                    this.note(tr(if this.video { "Video" } else { "Photo" }));
                    this.sync_light();
                    this.card = None;
                    let _ = this.commands.try_send(Command::Photos(!this.video));
                    cx.notify();
                }))
        });
        let light = self.has_light().then(|| {
            let films = self.films();
            let on = if films { self.light } else { self.photo_flash != Flash::Off };
            button("light")
                .child(self.stand(icon(Icon::Flash, px(20.), tint(on)), now, 0.0))
                .when(!films && self.photo_flash == Flash::Auto, |button| {
                    button
                        .text_color(tint(true))
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("A")
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    let said = if this.films() {
                        this.light = !this.light;
                        if this.light { "Light on" } else { "Light off" }
                    } else {
                        this.photo_flash = this.photo_flash.next();
                        this.photo_flash.save();
                        this.photo_flash.says()
                    };
                    this.note(tr(said));
                    this.sync_light();
                    cx.notify();
                }))
        });
        let time = self.filming.map(|filming| {
            let seconds = match filming {
                Filming::Asked => 0,
                Filming::Since(start) => start.elapsed().as_secs(),
            };
            div()
                .h_full()
                .px(px(14.))
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(
                    div()
                        .size(px(DOT))
                        .rounded_full()
                        .bg(color(look.palette.error, if filming == Filming::Asked { 0.4 } else { 1.0 })),
                )
                .child(film_time(seconds))
                .children(self.film_left.map(|minutes| {
                    div()
                        .text_size(px(14.))
                        .text_color(solid(look.palette.error))
                        .child(fill("{minutes} min left", &[("minutes", &minutes.max(1).to_string())]))
                }))
        });
        let pill = island(look).h_full().rounded_full().p(px(2.)).flex().items_center().gap(px(2.));
        // Nothing else leads out: the lock screen lies under the window.
        let close = self.locked.then(|| {
            self.round("close", BAR)
                .absolute()
                .left(px(INSET))
                .top_0()
                .child(icon(Icon::Close, px(20.), solid(look.palette.foreground)))
                .on_click(cx.listener(|_, _, window, _| window.remove_window()))
        });
        div()
            .absolute()
            .top(px(top))
            .left_0()
            .right_0()
            .h(px(BAR))
            .flex()
            .justify_center()
            .child(match time {
                Some(time) => pill.child(time),
                None => pill.children(light).child(timer).child(grid).children(video),
            })
            .children(close)
    }

    fn preview(&self, bounds: (f32, f32, f32, f32), now: Instant, cx: &mut Context<Self>) -> impl IntoElement {
        let (left, top, width, height) = bounds;
        let look = &self.look;
        // GPUI clips to rectangles: everything inside takes the radius too.
        let radius = px(look.group_radius());
        let layer = || div().absolute().inset_0().rounded(radius);
        let mut area = div()
            .id("preview")
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(width))
            .h(px(height))
            .rounded(radius)
            .bg(solid(look.palette.canvas))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                let at = event.position();
                let x = (f32::from(at.x) - left) / width;
                let y = (f32::from(at.y) - top) / height;
                this.focus_at(x.clamp(0.0, 1.0), y.clamp(0.0, 1.0), cx);
            }))
            .on_pinch(cx.listener(|this, event: &PinchEvent, _, cx| this.pinch(event, cx)));
        if let Some(image) = &self.preview
            && !matches!(self.state, State::Failed(_))
        {
            area = area.child(img(image.clone()).size_full().rounded(radius).object_fit(ObjectFit::Cover));
            if matches!(self.state, State::Opening) {
                area = area.child(
                    layer()
                        .backdrop_blur(px(floating::BACKDROP_BLUR))
                        .bg(color(look.palette.glass, OPENING_TINT)),
                );
            }
        }
        if self.films() {
            // The video is 16 to 9 of the middle, along the frame's long side.
            let (across, down) = film_window(self.aspect);
            let (side, end) = (width * (1.0 - across) / 2.0, height * (1.0 - down) / 2.0);
            let dark = || div().absolute().bg(color(0x000000, OUTSIDE));
            if side > 0.5 {
                area = area
                    .child(dark().left_0().top_0().bottom_0().w(px(side)).rounded_l(radius))
                    .child(dark().right_0().top_0().bottom_0().w(px(side)).rounded_r(radius));
            }
            if end > 0.5 {
                area = area
                    .child(dark().top_0().left_0().right_0().h(px(end)).rounded_t(radius))
                    .child(dark().bottom_0().left_0().right_0().h(px(end)).rounded_b(radius));
            }
        }
        if self.grid {
            let line = || div().absolute().bg(color(0xffffff, GRID_ALPHA));
            for third in [1.0 / 3.0, 2.0 / 3.0] {
                area = area
                    .child(line().top(px(height * third)).left_0().right_0().h(px(1.)))
                    .child(line().left(px(width * third)).top_0().bottom_0().w(px(1.)));
            }
        }
        if let Some(flash) = self.flash.filter(|flash| flash.running(now)) {
            let t = flash.progress(now);
            area = area.child(layer().bg(color(0x000000, BLINK * (1.0 - t))));
        }
        let adjusts = exposes(&self.cameras);
        if let Some((mark, t)) = self.mark.as_ref().and_then(|mark| Some((mark, mark.aged(now, adjusts)?))) {
            let land = MARK_LAND + (1.0 - MARK_LAND) * decelerate(mark.settle.progress(now));
            let size = MARK * land;
            area = area.child(
                div()
                    .absolute()
                    .left(px(mark.x * width - size / 2.0))
                    .top(px(mark.y * height - size / 2.0))
                    .size(px(size))
                    .rounded_full()
                    .border(px(1.5))
                    .border_color(color(0xffffff, 0.9 * (1.0 - t * t))),
            );
            if adjusts {
                area = area
                    .child(self.exposure_line((mark.x * width, mark.y * height), (width, height), 1.0 - t * t, now))
                    .child(self.adjuster(cx));
            }
        }
        if let Some(end) = self.countdown {
            let left = end.saturating_duration_since(now).as_secs_f32().ceil().max(1.0);
            area = area.child(
                layer().flex().items_center().justify_center().child(
                    div()
                        .text_size(px(120.))
                        .font_weight(FontWeight::LIGHT)
                        .text_color(solid(0xffffff))
                        .child(format!("{left}")),
                ),
            );
        }
        let message = match &self.state {
            State::Failed(error) => Some(error.clone()),
            State::Opening | State::Live => None,
        };
        area = area.children(message.map(|message| {
            div().absolute().inset_0().flex().items_center().justify_center().p(px(24.)).child(
                island(look)
                    .p(px(16.))
                    .text_size(px(15.))
                    .text_color(solid(look.palette.foreground))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(14.))
                    .child(div().text_center().child(message))
                    .child(
                        self.pill("retry", tr("Try again")).on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.retry(cx);
                        })),
                    ),
            )
        }));
        area.children(self.code_card(cx)).child(self.lens_buttons(now, cx))
    }

    /// What the code before the camera says, over the lenses: a link with its
    /// host first, a network with its password, or text; and what can be done
    /// with it.
    fn code_card(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let card = self.card.as_ref()?;
        let look = &self.look;
        let button = |id, label| self.pill(id, label).mt(px(6.));
        let copy = |label| {
            button("copy-code", label).on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.copy_code(cx);
            }))
        };
        let connect = || {
            button("connect", tr("Connect")).on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.connect(cx);
            }))
        };
        let (title, lines, buttons) = match &card.code {
            Code::Link { url, host } => {
                let mut whole: String = url.chars().take(LINK_SHOWN).collect();
                if whole.len() < url.len() {
                    whole.push('…');
                }
                let url = url.clone();
                let open = button("open-link", tr("Open link")).on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_link(&url, cx);
                }));
                (host.clone(), vec![whole], vec![open, copy(tr("Copy"))])
            }
            Code::Wifi { name, .. } if card.asks => {
                let cancel = button("cancel", tr("Cancel")).on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    if let Some(card) = this.tapped_card() {
                        card.asks = false;
                    }
                    cx.notify();
                }));
                let asks = fill("Connect to {name}?", &[("name", name)]);
                (asks, Vec::new(), vec![connect(), cancel])
            }
            Code::Wifi { name, password, join } => {
                let mut lines = vec![fill("Network: {name}", &[("name", name)])];
                lines.push(match password {
                    Some(password) => fill("Password: {password}", &[("password", password)]),
                    None => tr("No password").into(),
                });
                let mut buttons = Vec::new();
                buttons.extend(join.filter(|_| !self.joining).map(|_| connect()));
                buttons.extend(password.as_ref().map(|_| copy(tr("Copy password"))));
                (tr("Wi-Fi network").to_string(), lines, buttons)
            }
            Code::Text(text) => (tr("QR code").to_string(), vec![codes::shown(text)], vec![copy(tr("Copy"))]),
        };
        Some(
            div()
                .absolute()
                .left(px(INSET))
                .right(px(INSET))
                .bottom(px(12. + ZOOM + 6. + 10.))
                .flex()
                .justify_center()
                .child(
                    island(look)
                        .id("code")
                        .occlude()
                        .max_w(px(480.))
                        .p(px(14.))
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .text_color(solid(look.palette.foreground))
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.tapped_card();
                        }))
                        .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child(title))
                        .children(lines.into_iter().map(|line| {
                            div().text_size(px(14.)).text_color(solid(look.palette.secondary)).child(line)
                        }))
                        .child(div().flex().flex_wrap().gap(px(8.)).children(buttons)),
                ),
        )
    }

    /// The exposure beside the mark at `at`: a line, and the sun on it as far
    /// up as the picture is brighter.
    fn exposure_line(&self, at: (f32, f32), area: (f32, f32), alpha: f32, now: Instant) -> impl IntoElement {
        let half = EXPOSURE_MOST * STOP_LENGTH;
        let gap = MARK / 2.0 + 16.0;
        // Beside the mark where there is room, and whole.
        let x = if at.0 + gap + SUN < area.0 { at.0 + gap } else { at.0 - gap - SUN };
        let edge = half + SUN / 2.0;
        let y = at.1.clamp(edge, (area.1 - edge).max(edge));
        let sun = half - self.exposure * STOP_LENGTH;
        let ink = color(0xffffff, 0.9 * alpha);
        let line = move |top: f32, bottom: f32| {
            div()
                .absolute()
                .left(px(SUN / 2.0 - 0.5))
                .top(px(top + SUN / 2.0))
                .w(px(1.))
                .h(px((bottom - top).max(0.0)))
                .bg(ink)
        };
        let clear = SUN / 2.0 + 3.0;
        div()
            .absolute()
            .left(px(x))
            .top(px(y - edge))
            .w(px(SUN))
            .h(px(2.0 * edge))
            .child(line(0.0, sun - clear))
            .child(line(sun + clear, 2.0 * half))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(sun))
                    .child(self.stand(icon(Icon::Sun, px(SUN), ink), now, 0.0)),
            )
    }

    /// Takes the touches that change the exposure, all over the preview but
    /// where a button lies on it. A tap stays a tap.
    fn adjuster(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble
                        || (event.phase == TouchPhase::Started && !hitbox.is_hovered(window))
                    {
                        return;
                    }
                    let ours = this.update(cx, |view, cx| view.adjust(event, cx)).unwrap_or(false);
                    if ours && event.phase == TouchPhase::Started {
                        window.prevent_default();
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }

    /// The lenses on the preview, on glass over the picture: .6, 1 and 2
    /// with an ultrawide, and a flower for a macro camera.
    fn lens_buttons(&self, now: Instant, cx: &mut Context<Self>) -> impl IntoElement {
        let look = &self.look;
        let (accent, plain) = (solid(look.accent), solid(look.palette.foreground));
        let tint = |chosen: bool| if chosen { accent } else { plain };
        let glass = color(look.palette.glass, ZOOM_TINT);
        let lens = |id: ElementId, chosen: bool| {
            div()
                .id(id)
                .h(px(ZOOM))
                .min_w(px(ZOOM))
                .px(px(6.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .when(chosen, |button| button.bg(glass))
        };
        let flower = self.facing.macro_camera(&self.cameras).map(|camera| {
            let chosen = self.camera.as_deref() == Some(camera.id.as_str());
            let size = px(if chosen { 20. } else { 18. });
            lens("macro".into(), chosen)
                .child(self.stand(icon(Icon::Flower, size, tint(chosen)), now, 0.0))
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_macro(cx);
                }))
        });
        let lenses = self.lenses();
        // The camera's lens the crop is at or just past says the crop itself.
        let own: Vec<usize> = (0..lenses.len())
            .filter(|&at| self.camera.as_deref() == Some(lenses[at].0.as_str()))
            .collect();
        let shown = self.zoom.lens(own.iter().map(|&at| lenses[at].1)).map(|at| own[at]);
        let buttons = lenses.into_iter().enumerate().map(|(index, (id, crop, zoom))| {
            let chosen = shown == Some(index);
            let zoom = if chosen { zoom / crop * self.zoom.now } else { zoom };
            lens(("lens", index).into(), chosen)
                .text_size(px(if chosen { 13. } else { 12. }))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tint(chosen))
                .child(zoom_label(zoom, chosen))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.pick(&id, crop, cx);
                }))
        });
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(12.))
            .flex()
            .justify_center()
            .child(
                div()
                    .occlude()
                    .p(px(3.))
                    .gap(px(4.))
                    .flex()
                    .rounded_full()
                    .backdrop_blur(px(floating::BACKDROP_BLUR))
                    .bg(color(look.palette.glass, ZOOM_TINT))
                    .children(buttons)
                    .children(flower),
            )
    }

    /// The last photo, the shutter and the switch, centred in the room
    /// between the preview and the gesture zone.
    fn controls(&self, room: (f32, f32), now: Instant, cx: &mut Context<Self>) -> impl IntoElement {
        let look = &self.look;
        let foreground = look.palette.foreground;
        let ready = matches!(self.state, State::Live) && !self.capturing;
        let last = self.last.as_ref().map(|(.., thumbnail)| {
            let thumbnail = thumbnail.clone();
            let grow = self.arrival.map_or(1.0, |arrival| decelerate(arrival.progress(now)));
            let size = SIDE * (ARRIVAL_FROM + (1.0 - ARRIVAL_FROM) * grow);
            let radius = px(SIDE_RADIUS * size / SIDE);
            div()
                .id("last")
                .flex_none()
                .size(px(SIDE))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .active(|last| last.opacity(0.7))
                .child(
                    div()
                        .relative()
                        .size(px(size))
                        .child(img(thumbnail).size_full().rounded(radius).object_fit(ObjectFit::Cover))
                        .when(self.developing > 0, |frame| frame.child(self.developing_arc(radius))),
                )
                .on_click(cx.listener(|this, _, window, cx| this.open_viewer(0, false, window, cx)))
        });
        let fill = if self.films() { look.palette.error } else { foreground };
        let disc = if self.countdown.is_some() || self.filming.is_some() {
            div().size(px(STOP)).rounded(px(6.)).bg(solid(fill))
        } else {
            let release = if self.capturing { RELEASE_BUSY } else { RELEASE };
            div()
                .size(px(release))
                .rounded_full()
                .bg(color(fill, if ready { 1.0 } else { 0.4 }))
        };
        let still = self.countdown.is_none() && self.filming.is_none();
        let shutter = div()
            .id("shutter")
            .group("shutter")
            .flex_none()
            .size(px(SHUTTER))
            .rounded_full()
            .border(px(RING))
            .border_color(solid(foreground))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(div().id("release").child(disc).when(ready && still, |disc| {
                disc.group_active("shutter", |disc| disc.size(px(RELEASE_PRESSED)))
            }))
            .on_click(cx.listener(|this, _, _, cx| this.release(cx)));
        let turn = self.turn.map_or(0.0, |turn| decelerate(turn.progress(now)));
        let flip = self
            .round("flip", SIDE)
            .child(self.stand(icon(Icon::Flip, px(ICON), solid(foreground)), now, 180.0 * turn))
            .on_click(cx.listener(|this, _, _, cx| this.switch(cx)));
        let (top, bottom) = room;
        let side = |child: Option<Stateful<gpui::Div>>| div().flex_1().flex().justify_center().children(child);
        div()
            .absolute()
            .left(px(INSET))
            .right(px(INSET))
            .top(px(top))
            .h(px(bottom - top))
            .flex()
            .items_center()
            .child(side(last.filter(|_| self.filming.is_none())))
            .child(shutter)
            .child(side(self.filming.is_none().then_some(flip)))
    }

    /// A turning arc over the last photo while photos are developed.
    fn developing_arc(&self, radius: gpui::Pixels) -> impl IntoElement {
        let turn = epoch().elapsed().as_secs_f32() / SPIN.as_secs_f32();
        div()
            .absolute()
            .inset_0()
            .rounded(radius)
            .bg(color(0x000000, 0.45))
            .flex()
            .items_center()
            .justify_center()
            .child(
                icon(Icon::Progress, px(ICON), solid(0xffffff))
                    .with_transformation(Transformation::rotate(radians(std::f32::consts::TAU * turn.fract()))),
            )
    }

    /// A chip a gutter under the preview: what was just done, or that
    /// photos are developing.
    fn notice(&self, top: f32, now: Instant, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let text: SharedString = match &self.notice {
            Some(notice) if notice.shows(now) => notice.text.clone(),
            _ if self.developing > 1 => fill("Developing {count} photos", &[("count", &self.developing.to_string())]).into(),
            _ if self.developing > 0 => tr("Developing").into(),
            _ => return None,
        };
        Some(
            div()
                .absolute()
                .top(px(top + INSET))
                .left_0()
                .right_0()
                .px(px(INSET))
                .flex()
                .justify_center()
                .child(
                    notice_chip(&self.look, text)
                        .id("notice")
                        .bg(solid(self.look.palette.raised))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.notice = None;
                            cx.notify();
                        })),
                ),
        )
    }

    fn camera_screen(&self, window: &Window, now: Instant, cx: &mut Context<Self>) -> impl IntoElement {
        let size = window.viewport_size();
        let height = f32::from(size.height);
        let bounds = self.preview_bounds(f32::from(size.width), height);
        let below = bounds.1 + bounds.3;
        let bar_top = ((bounds.1 - self.status_top - BAR) / 2.0 + self.status_top).max(self.status_top + INSET);
        div()
            .size_full()
            .relative()
            .child(self.top_bar(bar_top, now, cx))
            .child(self.preview(bounds, now, cx))
            .children(self.notice(below, now, cx))
            .child(self.controls((below, height - GESTURE_INSET), now, cx))
            .children(self.locked.then(|| self.way_out()))
    }

    /// The lowest edge, with the line Denial's own gesture has there: over
    /// the lock screen Denial leaves the touches to this window, so a swipe
    /// up from it closes the camera here.
    fn way_out(&self) -> impl IntoElement {
        div()
            .id("way-out")
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(GESTURE_INSET))
            .flex()
            .items_center()
            .justify_center()
            .child(div().w(px(120.)).h(px(4.)).rounded_full().bg(color(self.look.palette.foreground, 0.5)))
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        window.on_mouse_event(move |event: &TouchDragEvent, phase, window, _| {
                            if phase != DispatchPhase::Bubble || !bounds.contains(&event.start_position) {
                                return;
                            }
                            // Claims the touch, and so hears of its moves.
                            if event.phase == TouchPhase::Started {
                                window.prevent_default();
                            }
                            if left(f32::from(event.start_position.y), f32::from(event.position.y)) {
                                window.remove_window();
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
    }
}

/// Whether the window heeds codes: on the camera screen, for photos, and
/// never over the lock screen.
fn reads(locked: bool, films: bool, closed: bool) -> bool {
    !locked && !films && !closed
}

/// Whether the hand feels `event`: a photo is taken. Not before, since its
/// frames are exposed until then, and the tap would shake them.
fn taps(event: &Event) -> bool {
    matches!(event, Event::Captured)
}

/// The exposure once a finger that started at `from` has moved up by `up`.
fn stops(from: f32, up: f32) -> f32 {
    let stops = (from + up / STOP_LENGTH).clamp(-EXPOSURE_MOST, EXPOSURE_MOST);
    (stops / STOP_STEP).round() * STOP_STEP
}

/// What the lamp does, as braun numbers it: the `flash` for photos, and for
/// a `video` whether it is `lit`.
fn lamp(flash: Flash, lit: bool, video: bool) -> u8 {
    match (video, lit) {
        (false, _) => flash.light(),
        (true, false) => LIGHT_OFF,
        (true, true) => LIGHT_ON,
    }
}

/// Whether `key`, as GPUI names it, is one of the volume keys.
fn volume(key: &str) -> bool {
    matches!(key, "xf86audioraisevolume" | "xf86audiolowervolume")
}

/// Whether a swipe from `start` up to `now` leaves the camera.
fn left(start: f32, now: f32) -> bool {
    start - now > LEAVE
}

/// A zoom as a lens button shows it: ".6" and "2", and chosen "0.6×" and
/// "2×". German writes the nought: "0,6".
fn zoom_label(zoom: f32, chosen: bool) -> String {
    let zoom = (zoom * 10.0).round() / 10.0;
    let number = numeral(if zoom.fract() == 0.0 {
        format!("{zoom}")
    } else {
        format!("{zoom:.1}")
    });
    match (chosen, language()) {
        (true, _) => format!("{number}×"),
        (false, Language::German) => number,
        (false, Language::English | Language::Chinese) => {
            number.trim_start_matches('0').to_string()
        }
    }
}

/// How long a video has run: "0:07", "12:30", "1:00:05".
fn film_time(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// The part of a preview `aspect` times as tall as it is wide that a video
/// shows, across and down.
fn film_window(aspect: f32) -> (f32, f32) {
    if aspect >= 1.0 {
        ((aspect * 9.0 / 16.0).min(1.0), (16.0 / 9.0 / aspect).min(1.0))
    } else {
        ((16.0 / 9.0 * aspect).min(1.0), (9.0 / 16.0 / aspect).min(1.0))
    }
}

/// What a tap on the flower does.
#[derive(Debug, PartialEq)]
enum MacroTap {
    Open,
    /// Back to this camera at this crop.
    Back(String, f32),
}

/// A tap on the flower while `open` is open: the macro camera `macro_id`
/// unless it is open, else the lens `before` it, else this way's `own`
/// camera whole.
fn macro_tap(
    open: Option<&str>,
    macro_id: &str,
    before: Option<&(String, f32)>,
    own: Option<&str>,
) -> Option<MacroTap> {
    if open != Some(macro_id) {
        return Some(MacroTap::Open);
    }
    match before {
        Some((camera, crop)) => Some(MacroTap::Back(camera.clone(), *crop)),
        None => own.map(|camera| MacroTap::Back(camera.to_owned(), 1.0)),
    }
}

/// A fixed instant for motion that only turns, such as the developing arc.
fn epoch() -> Instant {
    static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

impl Render for Camera {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        if self.animating(now) {
            window.request_animation_frame();
        }
        self.keep_thumbnails(window);
        if self.screen == Screen::Camera {
            let size = window.viewport_size();
            self.wide = size.width > size.height;
            self.stand_last(window);
        }
        let entered = self.entered.map_or(1.0, |entered| entered.progress(now));
        let screen = match self.screen {
            Screen::Camera => self.camera_screen(window, now, cx).into_any_element(),
            Screen::Viewer => self.viewer_screen(window, now, cx).into_any_element(),
            Screen::Grid => self.grid_screen(window, now, cx).into_any_element(),
        };
        div()
            .size_full()
            .relative()
            .key_context("Camera")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::back))
            .on_key_down(cx.listener(Self::key))
            .bg(solid(0x000000))
            .font(self.font.clone())
            .text_color(solid(self.look.palette.foreground))
            .line_height(relative(1.3))
            .child(div().size_full().opacity(entered).child(screen))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_reads_as_a_lens_button_shows_it() {
        assert_eq!(
            (zoom_label(0.6, false), zoom_label(0.6, true)),
            (".6".into(), "0.6×".into())
        );
        assert_eq!(
            (zoom_label(2.0, false), zoom_label(2.0, true)),
            ("2".into(), "2×".into())
        );
        denial_look::words::in_german(
            "camera::tests::zoom_reads_as_a_lens_button_shows_it",
            crate::words::GERMAN,
            crate::words::GERMAN_ONE,
            || {
                assert_eq!(
                    (zoom_label(0.6, false), zoom_label(0.6, true)),
                    ("0,6".into(), "0,6×".into())
                );
                assert_eq!(
                    (zoom_label(2.0, false), zoom_label(2.0, true)),
                    ("2".into(), "2×".into())
                );
            },
        );
    }

    #[test]
    fn two_fingers_zoom_without_steps_and_within_bounds() {
        let mut zoom = Zoom::WHOLE;
        zoom.pinched(TouchPhase::Started, 0.0);
        zoom.pinched(TouchPhase::Moved, 0.25);
        zoom.pinched(TouchPhase::Moved, 0.25);
        assert_eq!(zoom.now, 1.5);
        zoom.pinched(TouchPhase::Ended, 0.0);
        // The next two start where these left it.
        zoom.pinched(TouchPhase::Started, 0.0);
        zoom.pinched(TouchPhase::Moved, 1.0);
        assert_eq!(zoom.now, 3.0);
        zoom.pinched(TouchPhase::Moved, 5.0);
        assert_eq!(zoom.now, ZOOM_MOST);
        // Past the end the fingers come back the way they went.
        zoom.pinched(TouchPhase::Moved, -5.0);
        assert_eq!(zoom.now, 3.0);
        zoom.pinched(TouchPhase::Moved, -1.9);
        assert_eq!(zoom.now, 1.0);
        zoom.pinched(TouchPhase::Cancelled, 0.0);
        assert!(zoom.pinch.is_none());
        // Moves whose start went elsewhere still count from here.
        zoom.pinched(TouchPhase::Moved, 0.5);
        assert_eq!(zoom.now, 1.5);
    }

    #[test]
    fn a_crop_between_the_lenses_shows_on_the_one_before() {
        let lens = |now| Zoom { now, ..Zoom::WHOLE }.lens(ZOOMS.into_iter());
        assert_eq!([1.0, 1.9, 2.0, 5.3].map(lens), [Some(0), Some(0), Some(1), Some(1)]);
        // Of an ultrawide or the macro, whole only.
        assert_eq!(Zoom { now: 3.0, ..Zoom::WHOLE }.lens([1.0].into_iter()), Some(0));
        assert_eq!(Zoom::WHOLE.lens(std::iter::empty()), None);
        assert_eq!(zoom_label(1.52, true), "1.5×");
        assert_eq!(zoom_label(1.98, true), "2×");
    }

    #[test]
    fn a_swipe_up_leaves_and_a_touch_does_not() {
        assert!(left(900.0, 800.0));
        assert!(!left(900.0, 880.0));
        assert!(!left(900.0, 990.0));
    }

    #[test]
    fn the_title_tells_the_photos_from_the_viewfinder() {
        for screen in [Screen::Viewer, Screen::Grid] {
            assert_eq!(screen.title(), "Camera photos");
        }
        denial_look::words::in_german(
            "camera::tests::the_title_tells_the_photos_from_the_viewfinder",
            crate::words::GERMAN,
            crate::words::GERMAN_ONE,
            || {
                assert_eq!(Screen::Camera.title(), "Kamera");
                assert_eq!(Screen::Grid.title(), "Camera photos");
            },
        );
    }

    #[test]
    fn the_volume_keys_are_the_shutter_as_xkb_names_them() {
        // GPUI names a key it has no name of its own for as XKB does, in
        // small letters.
        for name in ["XF86AudioRaiseVolume", "XF86AudioLowerVolume"] {
            assert!(volume(&name.to_lowercase()));
        }
        for name in ["XF86AudioMute", "XF86Back", "Up", "space"] {
            assert!(!volume(&name.to_lowercase()));
        }
    }

    #[test]
    fn a_photo_is_felt_once_its_frames_are_in() {
        assert!(taps(&Event::Captured));
        for other in [
            Event::Saved("a.jpg".into()),
            Event::PhotoFailed(String::new()),
            Event::Filming,
            Event::Again,
        ] {
            assert!(!taps(&other));
        }
    }

    #[test]
    fn a_finger_moves_the_exposure_two_stops_either_way() {
        assert_eq!(stops(0.0, 0.0), 0.0);
        assert_eq!(stops(0.0, STOP_LENGTH), 1.0);
        assert_eq!(stops(1.0, -STOP_LENGTH), 0.0);
        assert_eq!(stops(1.0, 500.0), EXPOSURE_MOST);
        assert_eq!(stops(1.0, -500.0), -EXPOSURE_MOST);
        // No message for each pixel.
        assert_eq!(stops(0.0, 1.0), stops(0.0, 0.0));
    }

    #[test]
    fn the_lamp_flashes_for_photos_and_is_lit_for_videos() {
        for lit in [false, true] {
            assert_eq!(lamp(Flash::Off, lit, false), 0);
            assert_eq!(lamp(Flash::Auto, lit, false), 3);
            assert_eq!(lamp(Flash::On, lit, false), 2);
        }
        // The flash chosen for photos never lights a video.
        for flash in [Flash::Off, Flash::Auto, Flash::On] {
            assert_eq!((lamp(flash, false, true), lamp(flash, true, true)), (0, 1));
        }
    }

    #[test]
    fn codes_are_for_photos_and_never_over_the_lock_screen() {
        assert!(reads(false, false, false));
        for (films, closed) in [(false, false), (false, true), (true, false), (true, true)] {
            assert!(!reads(true, films, closed));
        }
        assert!(!reads(false, true, false) && !reads(false, false, true));
    }

    #[test]
    fn a_card_tapped_stays_and_keeps_its_code() {
        let start = Instant::now();
        let after = |seconds| start + Duration::from_secs(seconds);
        let (menu, other) = (Code::Text("menu".into()), Code::Text("other".into()));
        let mut card = Card::new(menu.clone(), start);
        assert!(!card.gone(after(3)) && card.gone(after(4)));
        assert!(!card.sees(&menu, after(3)));
        assert!(!card.gone(after(6)) && card.gone(after(7)));
        assert!(card.sees(&other, after(3)));

        card.held = Some(after(5));
        assert!(!card.gone(after(34)) && card.gone(after(35)));
        assert!(!card.sees(&other, after(34)));
        assert!(card.sees(&other, after(35)));
    }

    #[test]
    fn a_video_says_how_long_it_has_run() {
        assert_eq!(film_time(7), "0:07");
        assert_eq!(film_time(750), "12:30");
        assert_eq!(film_time(3605), "1:00:05");
    }

    #[test]
    fn a_video_is_the_middle_along_the_long_side() {
        assert_eq!(film_window(4.0 / 3.0), (0.75, 1.0));
        assert_eq!(film_window(0.75), (1.0, 0.75));
        assert_eq!(film_window(16.0 / 9.0), (1.0, 1.0));
        assert_eq!(film_window(2.0), (1.0, 8.0 / 9.0));
    }

    #[test]
    fn the_flower_opens_the_macro_and_goes_back_to_the_lens_it_left() {
        let tap = |open, before| macro_tap(open, "back-macro", before, Some("back-main"));
        let back = |crop| Some(MacroTap::Back("back-main".into(), crop));
        let at_two = ("back-main".to_string(), 2.0);
        assert_eq!(tap(Some("back-main"), None), Some(MacroTap::Open));
        assert_eq!(tap(None, None), Some(MacroTap::Open));
        assert_eq!(tap(Some("back-macro"), Some(&at_two)), back(2.0));
        assert_eq!(tap(Some("back-macro"), None), back(1.0));
        // With no camera of its own, a way has nothing to go back to.
        let alone = macro_tap(Some("back-macro"), "back-macro", None, None);
        assert_eq!(alone, None);
    }
}
