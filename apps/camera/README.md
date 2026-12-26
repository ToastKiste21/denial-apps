# Camera

Camera app for Denial phones, written with GPUI. The cameras are braun's,
Phonewave's camera service (phonewave/services/camera/braun): it finds
them, streams them, runs exposure, white balance and focus, renders the
preview and develops the photos. The app opens the camera picked (the
main back camera first), shows braun's previews, and names and keeps the
photos.

It keeps to Denial's mobile materials
(denial/docs/MOBILE_APP_MATERIALS.md) as an opaque window: a camera is judged
on its picture, so it is always dark, on black, whatever the appearance, with
raised islands for its controls and glass only over its own picture. The
preview is centred in the camera's upright aspect. Above it, a pill holds the
timer (off, 3 s, 10 s; the shutter shows a stop while it counts) and the
rule-of-thirds grid. On the preview, the lenses facing that way, by the
main camera's zoom each shows: the way's own camera at 1x and 2x, where 2x
crops the middle of the frame in the preview, its metering and the photo,
and each other camera the device places against the main one in braun's
calibration, such as an ultrawide at .6. With an auxiliary camera facing
that way, which braun reports for a macro, depth or monochrome one, a flower
follows the lenses: it opens the first such camera whole as the macro, and a
second tap goes back to the lens it left, at its crop, as a lens or the
camera switch does. Under it: the last photo, with a
turning arc while photos develop, the shutter and the camera switch, which
opens the other way's own camera.
Two fingers on the preview crop it without steps, up to 6x; the lens the crop is
past shows it, and a tap on a lens goes back to its own. In the gallery they zoom
a photo, up to 8x. The app takes both from GPUI's `PinchEvent`, which GPUI's
Wayland client makes of a touchpad's gesture only: fingers on a screen reach the
app once it does so for them too.
A tap on the preview focuses there, on a camera that can focus. A braun that
knows `Exposure` also meters there, on every camera, and for three seconds a
line with a sun stands beside the mark: a finger moving up or down over the
preview makes the picture up to two stops brighter or darker, until the next
tap or another camera.

A QR code before a back camera is read twice a second while the shutter takes
photos (`src/qr.rs`, on a thread of its own), and a card says what is in it,
until it has been gone for four seconds: text, a Wi-Fi network with its
password, or a web address with its host first. A card that was tapped stays
for half a minute, or until a tap beside it. Nothing happens by itself. An
address has a button that opens it, if it is a plain `http` or `https` one. Text
and addresses can be copied, and so can the password, which `wl-copy` marks as
one, so that Denial keeps it out of the clipboard history.

Under the name `read-wifi-code` the program has no window: it reads a Wi-Fi code
for Denial's shell, which shows the picture, and joins the network when told to
(`src/reader.rs`). The password stays with it.

Connect joins the network after a question, over NetworkManager with the calls
Settings makes (`src/wifi.rs`). It is offered for open networks and for those
with a WPA password, where the card shows name and password whole; the access
point decides between WPA2 and WPA3, and one that is open where the code has a
password is not joined. A new network is written down only once the phone is on
it, with a private address if Settings says so for new networks. One the phone
knows already is joined as it is kept. If its password does not work and the
code has another one, the code's is tried as a network of its own, kept beside
the old one if it works: a code never changes what is kept. A join goes on when
the window closes, with the camera already free. The camera over the lock screen
reads no codes.

The phone gives a short tap once a photo's frames are in, not while they are
exposed, as strong as Settings has it, where Phonewave's `hapticd` runs.

Where a camera says it has a lamp, the pill starts with a lightning bolt. For
photos a tap turns the flash from off to automatic, an A beside the bolt, which
flashes in the dark only, and to on; braun decides what is dark. The choice is
kept in `$XDG_STATE_HOME/denial/camera/flash`, also for the camera over the
lock screen, and is off at first. While the shutter takes videos the bolt is a
steady light instead, off whenever the shutter turns to videos. It goes out
when the window is hidden. An older braun says of no camera that it has a
lamp, and the app then offers neither this nor the exposure.

Either volume key is the shutter too, once per press, where Denial hands them
to the camera in front. Over the gallery the window's title is `Camera photos`,
in every language: Denial goes by it and leaves the keys to the volume there.

Where braun offers video, the pill has a third button, which turns the
shutter red: it then starts and stops a video. The preview is darker outside
the 16 to 9 a video shows, the pill says how long it has run, and the lenses
stay put but for the 2x crop. The screen stays on. Leaving the app ends the
video and keeps it.

Denial keeps the window upright while the phone is turned. The icons and the
last photo turn instead, so they stand upright for whoever holds it.

When the camera fails, the preview says why, and a button there or the shutter
tries again. A sensor that falls silent is tried once more without asking.

The gallery (`src/camera/gallery.rs`, `src/library.rs`) shows the photos one
by one: swipe between them, tap to hide the bars, double tap to zoom in
around the tap (2.5x, from the whole photo decoded for it) and out again;
a zoomed photo pans freely and keeps going after a fling. Its bars and
panels are smoke over the backdrop blur. The top bar has the day,
time and place, the bottom bar All photos, Info (date, size, file, and the
exposure when the raw notes are kept) and Delete, with a confirmation. The
JPEG and its thumbnail go; a kept raw stays. All photos is a grid by day.
Holding a photo there picks it, taps then pick more, and Delete in the top bar
deletes them all after a confirmation; Back lets them go.
Thumbnails are cached in `~/.cache/denial-camera/thumbnails`; in memory are
only those near what the grid shows. Photos are
decoded screen-sized on a thread of their own, the shown one and its
neighbours only. The camera is closed while the gallery is open.

While Denial suspends the window (minimized, or not in front), the camera is
closed, and it opens again when the window is shown. A photo asked for just
before is taken first: braun may still wait for the focus, so the camera stays
open until the burst is in, three seconds at most.

## Over the lock screen

`camera --locked` is the camera Denial shows over its lock screen
(`org.denialwm.Camera.Locked.desktop`, which no launcher lists). It is an app
of its own, `org.denialwm.Camera.Locked`, and never reads the photo folder:
its gallery holds only the photos taken since it opened. A cross beside the
pill, or a swipe up from the lowest edge, closes it; Denial closes it when
the phone unlocks or its screen turns off. A photo still developing then is
written before the app ends.

## Photos

Photos are JPEGs at the sensor's full output in
`~/Pictures/Camera/IMG_<date>_<time>.jpg`. braun writes each into
`<name>.jpg.partial`, which the app renames once braun says it is whole.
The arc on the last photo turns while photos develop.

braun's photos are upright for a phone held upright. The edge that is up comes
from steinerd, which the app follows while the camera is open, and goes into
the photo as its EXIF orientation, with the date and time; the pixels stay as
braun wrote them. The place a photo was taken at is not in it. The gallery
turns photos as their EXIF says.

## Videos

Videos are H.264 at 1280x720 and as many frames a second as the camera has
(30 at most), with the default microphone as AAC, in
`~/Videos/Camera/VID_<date>_<time>.mp4`. braun renders the frames on the GPU;
`braun::record` encodes them with `ffmpeg` (libx264) on the CPU and records
with `parec`, so both have to be on `PATH`. A video taken with the phone on its
side plays upright: the edge that is up when it starts comes from steinerd,
and goes into the file as its rotation. A video ends by itself when the disk
has less than 500 MB left. Its file can be played even when the app or ffmpeg
is killed.

While `~/Videos/Camera/1080p` exists, videos are 1920x1080. That is for phones
with a fast CPU: encoding 30 such frames a second takes about one and a half
cores of a Dimensity 700.

## Raw frames for tuning

While `~/Pictures/Camera/raw` exists, every photo also keeps the raw frame
the preview showed when the shutter was pressed, as braun keeps it:
`<photo name>.raw`, packed RAW10 as the sensor sends it, and
`<photo name>.txt` with the sensor, size, stride, Bayer order, black level,
exposure, white balance gains, colour temperature and matrix. Remove the
folder to stop.

## Build

On the host, `cargo run --release` builds it; it opens a camera where braun
runs.

For the phones, Phonewave's `denial-apps` recipe packages every app, built
against the Arch Linux ARM sysroot; from the workspace root,
`phonewave/tools/phone-install HOST denial-apps` installs them on one. The
package puts the binary in `/usr/lib/denial-apps/`. It runs next to braun.

Both write to `target/` at the denial-apps root.
