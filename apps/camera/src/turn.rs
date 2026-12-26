//! Which way up the phone is held, as Phonewave's sensor service (steinerd)
//! says it while the camera is open.

use std::sync::Arc;

use futures_lite::StreamExt;
use gpui::RenderImage;
use image::{Frame, RgbaImage};
use zbus::{Connection, Proxy};

/// Tells `tell` which of the phone's edges is up, as steinerd names it, now
/// and whenever that changes, until dropped: the claim on the sensor goes
/// with the connection. An error where there is no such service.
pub async fn follow(mut tell: impl FnMut(String)) -> zbus::Result<()> {
    let bus = Connection::system().await?;
    let sensors = Proxy::new(&bus, "org.steinerd", "/org/steinerd", "org.steinerd.Sensors1").await?;
    let mut changes = sensors.receive_property_changed::<String>("Orientation").await;
    // Its answer comes with the first reading.
    let _: () = sensors.call("Claim", &("orientation",)).await?;
    tell(sensors.get_property("Orientation").await?);
    while let Some(change) = changes.next().await {
        tell(change.get().await?);
    }
    Ok(())
}

/// The degrees clockwise a control is drawn at to stand upright for whoever
/// holds the phone with this edge `up`; the window itself stays as it is.
pub fn upright(up: &str) -> f32 {
    match up {
        "left-up" => -90.0,
        "bottom-up" => 180.0,
        "right-up" => 90.0,
        _ => 0.0,
    }
}

/// The angle that looks like `to` and is the nearest to `from`, so that
/// controls turn the short way round.
pub fn nearest(from: f32, to: f32) -> f32 {
    from + (to - from + 180.0).rem_euclid(360.0) - 180.0
}

/// `image`, a square one, turned clockwise by `degrees`, a multiple of 90:
/// GPUI turns icons but no images.
pub fn turned(image: &RenderImage, degrees: f32) -> Option<Arc<RenderImage>> {
    let side = image.size(0).width.0.max(0) as u32;
    let pixels = RgbaImage::from_raw(side, side, image.as_bytes(0)?.to_vec())?;
    let turned = match degrees.rem_euclid(360.0) as u32 {
        90 => image::imageops::rotate90(&pixels),
        180 => image::imageops::rotate180(&pixels),
        270 => image::imageops::rotate270(&pixels),
        _ => pixels,
    };
    Some(Arc::new(RenderImage::new([Frame::new(turned)])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_stand_upright_and_turn_the_short_way() {
        // Turned clockwise, the phone has its left edge up: what is drawn
        // turns back the other way. A video's picture turns as the phone did.
        for up in ["normal", "left-up", "bottom-up", "right-up", "undefined", ""] {
            let phone = braun::record::rotation(0, up, false) as f32;
            assert_eq!((upright(up) + phone).rem_euclid(360.0), 0.0, "{up}");
        }
        assert_eq!(nearest(0.0, -90.0), -90.0);
        assert_eq!(nearest(-90.0, 180.0), -180.0);
        assert_eq!(nearest(-180.0, 90.0), -270.0);
        assert_eq!(nearest(-270.0, 0.0), -360.0);
        assert_eq!(nearest(90.0, 90.0), 90.0);
    }

    #[test]
    fn an_image_turns_clockwise() {
        // Its number in reading order in each pixel.
        let pixels = RgbaImage::from_fn(2, 2, |x, y| image::Rgba([(y * 2 + x) as u8; 4]));
        let image = RenderImage::new([Frame::new(pixels)]);
        let read = |degrees| {
            let turned = turned(&image, degrees).unwrap();
            turned.as_bytes(0).unwrap().iter().step_by(4).copied().collect::<Vec<_>>()
        };
        assert_eq!(read(0.0), [0, 1, 2, 3]);
        assert_eq!(read(90.0), [2, 0, 3, 1]);
        assert_eq!(read(-90.0), [1, 3, 0, 2]);
        assert_eq!(read(180.0), [3, 2, 1, 0]);
    }
}
