mod camera;
mod clipboard;
mod codes;
mod engine;
mod exif;
mod film;
mod flash;
mod library;
mod qr;
mod reader;
mod turn;
mod wifi;
mod words;

use gpui::{
    App, Bounds, Focusable, KeyBinding, TitlebarOptions, WindowBackgroundAppearance, WindowBounds,
    WindowOptions, prelude::*, px, size,
};
use gpui_platform::application;

use crate::camera::{Back, Camera};

const APP_ID: &str = "org.denialwm.Camera";
/// The camera over Denial's lock screen: an app of its own, for which Denial
/// makes room there, and which knows only the photos it took itself.
const LOCKED_APP_ID: &str = "org.denialwm.Camera.Locked";
const LOCKED: &str = "--locked";
/// The program under this name reads a Wi-Fi code for another; see `reader`.
const READER: &str = "read-wifi-code";

fn main() {
    let locked = std::env::args().nth(1).as_deref() == Some(LOCKED);
    denial_look::words::register_chinese(words::CHINESE);
    denial_look::words::register_german(words::GERMAN, words::GERMAN_ONE);
    // The window's title is said before anything has a look.
    denial_look::words::load();
    let called = std::env::args_os().next().unwrap_or_default();
    if std::path::Path::new(&called).file_name() == Some(READER.as_ref()) {
        return reader::run();
    }
    let (commands, inbox) = engine::commands();
    // One preview frame waits at most; the camera drops frames the window
    // has no time for.
    let (engine_events, events) = async_channel::bounded(1);
    let (recycle_tx, recycle_rx) = async_channel::bounded(2);
    let finish = commands.clone();
    let engine = std::thread::Builder::new()
        .name("camera".into())
        // Over the lock screen no code is read: nothing opens from there.
        .spawn(move || engine::run(inbox, engine_events, recycle_rx, !locked))
        .expect("camera thread");
    let (library, library_requests) = async_channel::unbounded();
    let (library_loaded, loaded) = async_channel::bounded(4);
    std::thread::Builder::new()
        .name("library".into())
        .spawn(move || library::run(library_requests, library_loaded))
        .expect("library thread");
    application()
        .with_assets(denial_look_gpui::Assets)
        .run(move |cx: &mut App| {
            denial_look_gpui::zoom_app(denial_look::Surface::Window);
            // Denial's Back gesture arrives as KEY_BACK, which GPUI names `back`.
            cx.bind_keys([
                KeyBinding::new("back", Back, None),
                KeyBinding::new("escape", Back, None),
            ]);
            let bounds = Bounds::centered(None, size(px(540.), px(1100.)), cx);
            let open_window = cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_background: WindowBackgroundAppearance::Opaque,
                    titlebar: Some(TitlebarOptions {
                        title: Some(denial_look_gpui::say("Camera")),
                        ..Default::default()
                    }),
                    app_id: Some(if locked { LOCKED_APP_ID } else { APP_ID }.into()),
                    ..Default::default()
                },
                move |window, cx| {
                    cx.new(|cx| Camera::new(locked, commands, events, recycle_tx, library, loaded, window, cx))
                },
            );
            cx.spawn(async move |cx| {
                let window = open_window.await.unwrap();
                window
                    .update(cx, |view, window, cx| {
                        window.focus(&view.focus_handle(cx), cx);
                    })
                    .unwrap();
            })
            .detach();
            cx.on_window_closed(|cx, _| cx.quit()).detach();
            cx.activate(true);
        });
    engine::end(&finish, engine, wifi::finish);
}
