//! Which way up the phone is held, as Phonewave's sensor service (steinerd)
//! says it while the camera is open.

use futures_lite::StreamExt;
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
