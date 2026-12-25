//! Whether the device reads the light around it: steinerd knows.

use std::sync::atomic::{AtomicBool, Ordering};

static PRESENT: AtomicBool = AtomicBool::new(false);
static TURNS: AtomicBool = AtomicBool::new(false);

/// Asks steinerd; a device without it has no light sensor to follow.
pub async fn probe() {
    PRESENT.store(read("HasLight").await.unwrap_or(false), Ordering::Relaxed);
    TURNS.store(
        read("HasOrientation").await.unwrap_or(false),
        Ordering::Relaxed,
    );
}

/// Whether it can tell how the device is held.
pub fn turns() -> bool {
    TURNS.load(Ordering::Relaxed)
}

pub fn present() -> bool {
    PRESENT.load(Ordering::Relaxed)
}

async fn read(property: &str) -> zbus::Result<bool> {
    let bus = zbus::Connection::system().await?;
    zbus::Proxy::new(
        &bus,
        "org.steinerd",
        "/org/steinerd",
        "org.steinerd.Sensors1",
    )
    .await?
    .get_property(property)
    .await
}
