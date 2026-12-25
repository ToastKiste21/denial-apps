//! A Wi-Fi network as a QR code that another device joins it with: the
//! network the phone is on, and its hotspot. The code holds the password,
//! so it is made, and the password read from NetworkManager, only when the
//! user asks to see it; leaving the screen drops both.

use std::io::Cursor;
use std::sync::Arc;

use denial_look::words::fill;
use denial_look_gpui::{Icon, island, say, solid};
use gpui::{
    Context, Div, FontWeight, Image, ImageFormat, SharedString, Task, div, img, prelude::*, px,
};

use super::Settings;
use super::networks::refused;
use super::parts::{Fill, ROW_PAD};
use crate::qr::{self, Code};

/// The code's side on screen, in lp, at most.
const SIDE: f32 = 280.0;
/// Light modules around a code, which a camera needs to find it.
const QUIET: usize = 4;

/// The network whose code shows.
pub(super) struct Shared {
    /// NetworkManager's object for it.
    id: String,
    image: Arc<Image>,
    /// The code's side in lp, a whole number of device pixels for each
    /// module, so that its edges are sharp.
    side: f32,
    /// None for an open network.
    password: Option<String>,
}

#[derive(Default)]
pub(super) struct Sharing {
    shared: Option<Shared>,
    /// Reading the password.
    asking: Option<Task<()>>,
}

/// `code` as a picture of `pixels` pixels for each module, black on white
/// whatever the look: cameras want it dark on light.
fn picture(code: &Code, pixels: usize) -> Option<Image> {
    let side = (code.size + 2 * QUIET) * pixels;
    let module = |at: u32| (at as usize / pixels).checked_sub(QUIET);
    let picture = image::GrayImage::from_fn(side as u32, side as u32, |x, y| {
        let dark = match (module(x), module(y)) {
            (Some(x), Some(y)) if x < code.size && y < code.size => code.dark(x, y),
            _ => false,
        };
        image::Luma([if dark { 0 } else { 255 }])
    });
    let mut png = Cursor::new(Vec::new());
    picture
        .write_to(&mut png, image::ImageFormat::Png)
        .map_err(|error| eprintln!("settings: drawing a QR code: {error}"))
        .ok()?;
    Some(Image::from_bytes(ImageFormat::PNG, png.into_inner()))
}

impl Settings {
    /// Takes the code away, and the password with it.
    pub(super) fn hide_shared(&mut self, cx: &mut Context<Self>) {
        self.links.sharing = Sharing::default();
        cx.notify();
    }

    /// Reads the password of the network NetworkManager keeps as `id` and
    /// shows its code.
    fn share(
        &mut self,
        id: String,
        ssid: Vec<u8>,
        hidden: bool,
        protected: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(link) = self.wifi.link.clone() else {
            return;
        };
        let scale = self.scale.max(0.5);
        self.links.sharing.asking = Some(cx.spawn(async move |this, cx| {
            let made = async {
                let nm = link.hosts().ok_or("NetworkManager stopped")?;
                let password = match protected {
                    true => Some(
                        nm.password(&id)
                            .await
                            .map_err(|error| refused(&error))?
                            .ok_or("NetworkManager keeps no password for it")?,
                    ),
                    false => None,
                };
                let code = Code::of(&qr::wifi(&ssid, password.as_deref(), hidden))
                    .ok_or("it did not work")?;
                let modules = code.size + 2 * QUIET;
                let pixels = ((SIDE * scale) as usize / modules).max(1);
                let image = picture(&code, pixels).ok_or("it did not work")?;
                Ok::<_, &'static str>(Shared {
                    id,
                    image: Arc::new(image),
                    side: (modules * pixels) as f32 / scale,
                    password,
                })
            }
            .await;
            let _ = this.update(cx, |view, cx| {
                match made {
                    Ok(shared) => view.links.sharing.shared = Some(shared),
                    Err(why) => view.note(
                        fill("Could not read the password: {why}", &[("why", &say(why))]),
                        cx,
                    ),
                }
                cx.notify();
            });
        }));
    }

    /// The row that shows the code of network `id`, or the code itself with
    /// the password under it, for a device without a camera.
    pub(super) fn share_island(
        &self,
        id: &str,
        ssid: &[u8],
        hidden: bool,
        protected: bool,
        live: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let shown = self.links.sharing.shared.as_ref();
        let Some(shared) = shown.filter(|shared| shared.id == id) else {
            let row = self
                .row(
                    "share",
                    Some(Icon::Share),
                    "Show as a QR code",
                    Some(
                        if protected {
                            "Whoever scans it joins the network. The password is in it"
                        } else {
                            "Whoever scans it joins the network"
                        }
                        .into(),
                    ),
                    (true, true),
                )
                .child(self.chevron());
            let (id, ssid) = (id.to_owned(), ssid.to_vec());
            return island(&self.look).child(self.live(row, live, cx, move |this, _, cx| {
                this.share(id.clone(), ssid.clone(), hidden, protected, cx)
            }));
        };
        let secondary = solid(self.look.palette.secondary);
        let password = shared.password.clone().map(|password| {
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(14.))
                        .text_color(secondary)
                        .child(say("Password")),
                )
                // Not said through the words: it is nobody's word.
                .child(
                    div()
                        .max_w_full()
                        .text_center()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(SharedString::from(password)),
                )
        });
        let hide = self.button(
            "hide-code",
            "Hide",
            Fill::Control,
            live,
            cx,
            |this, _, cx| this.hide_shared(cx),
        );
        island(&self.look)
            .flex()
            .flex_col()
            .items_center()
            .gap(px(12.))
            .p(px(ROW_PAD))
            .child(
                img(shared.image.clone())
                    .size(px(shared.side))
                    .rounded(px(8.)),
            )
            .child(
                div()
                    .text_center()
                    .text_color(secondary)
                    .child(say("Point the other device's camera at it")),
            )
            .children(password)
            .child(self.buttons([hide]).w_full())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_has_its_light_edge_and_the_finder_after_it() {
        let code = Code::of(b"WIFI:T:nopass;S:Gast;;").unwrap();
        let picture = picture(&code, 3).unwrap();
        let read = image::load_from_memory(picture.bytes()).unwrap().to_luma8();
        let side = ((code.size + 2 * QUIET) * 3) as u32;
        assert_eq!(read.dimensions(), (side, side));
        let edge = (QUIET * 3) as u32;
        assert_eq!(read.get_pixel(edge - 1, edge - 1).0, [255]);
        assert_eq!(read.get_pixel(edge, edge).0, [0]);
        assert_eq!(
            read.get_pixel(edge + 3, edge + 3).0,
            [255],
            "the finder's ring"
        );
        assert_eq!(read.get_pixel(side - 1, side - 1).0, [255]);
    }
}
