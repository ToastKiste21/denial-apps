//! Switches the hotspot off once nobody has been on it for a while, and says
//! so. It waits for NetworkManager to say that a connection came up or went,
//! and counts the guests only while the hotspot runs.

use std::time::{Duration, Instant};

use denial_data_use::hotspot::{Idle, Rest, UUID, guests};
use denial_look::words::{self, fill, tr};
use futures_lite::{FutureExt, StreamExt, future};
use zbus::zvariant::{OwnedObjectPath, OwnedValue};
use zbus::{Connection, MatchRule, MessageStream};

const NM: &str = "org.freedesktop.NetworkManager";
const ROOT: &str = "/org/freedesktop/NetworkManager";
const COUNT_EVERY: Duration = Duration::from_secs(30);

/// The hotspot as it runs.
struct Running {
    /// NetworkManager's object for it.
    active: OwnedObjectPath,
    interface: String,
}

/// Looks after the hotspot for as long as the system bus lives.
pub async fn follow(session: &Connection) -> zbus::Result<()> {
    let bus = Connection::system().await?;
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(NM)?
        .path(ROOT)?
        .interface("org.freedesktop.DBus.Properties")?
        .member("PropertiesChanged")?
        .arg(0, NM)?
        .build();
    let mut changes = MessageStream::for_match_rule(rule, &bus, Some(16)).await?;
    let mut idle = Idle::default();
    loop {
        // No NetworkManager, no hotspot.
        let running = running(&bus).await.unwrap_or_default();
        if let Some(running) = &running {
            let interface = running.interface.clone();
            let guests = apart(move || guests(&interface)).await;
            let rest = Rest::load();
            if idle.over(&running.active, guests, rest, Instant::now()) {
                match switch_off(&bus, &running.active).await {
                    Ok(()) => tell(session, rest).await,
                    Err(error) => eprintln!("denial-data-use: switching the hotspot off: {error}"),
                }
            }
        }
        let lost = async { changes.next().await.is_none() }
            .or(async {
                match running {
                    Some(_) => async_io::Timer::after(COUNT_EVERY).await,
                    None => future::pending().await,
                };
                false
            })
            .await;
        if lost {
            return Err(zbus::Error::Failure("the system bus went away".into()));
        }
    }
}

/// Runs `work` on a thread of its own: `iw` may take its time, and data is
/// counted meanwhile.
async fn apart<T: Send + 'static>(work: impl FnOnce() -> Option<T> + Send + 'static) -> Option<T> {
    let (done, result) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let _ = done.send_blocking(work());
    });
    result.recv().await.ok().flatten()
}

async fn property(
    bus: &Connection,
    path: &str,
    interface: &str,
    name: &str,
) -> zbus::Result<OwnedValue> {
    bus.call_method(
        Some(NM),
        path,
        Some("org.freedesktop.DBus.Properties"),
        "Get",
        &(interface, name),
    )
    .await?
    .body()
    .deserialize()
}

async fn running(bus: &Connection) -> zbus::Result<Option<Running>> {
    const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
    const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
    let connections = property(bus, ROOT, NM, "ActiveConnections").await?;
    for active in Vec::<OwnedObjectPath>::try_from(connections)? {
        // One may be gone by now.
        let Ok(uuid) = property(bus, &active, ACTIVE, "Uuid").await else {
            continue;
        };
        if String::try_from(uuid)? != UUID {
            continue;
        }
        let devices = property(bus, &active, ACTIVE, "Devices").await?;
        let devices = Vec::<OwnedObjectPath>::try_from(devices)?;
        // None yet while it starts: nothing to count guests on.
        let interface = match devices.first() {
            Some(device) => String::try_from(property(bus, device, DEVICE, "Interface").await?)?,
            None => String::new(),
        };
        return Ok(Some(Running { active, interface }));
    }
    Ok(None)
}

async fn switch_off(bus: &Connection, active: &OwnedObjectPath) -> zbus::Result<()> {
    bus.call_method(Some(NM), ROOT, Some(NM), "DeactivateConnection", &(active,))
        .await
        .map(drop)
}

async fn tell(session: &Connection, rest: Rest) {
    // The language the user has now.
    words::load();
    let minutes = rest.minutes.unwrap_or_default().to_string();
    let said = fill(
        "No device was on it for {count} minutes. You can change that time in Settings",
        &[("count", &minutes)],
    );
    let told = super::notify(
        session,
        tr("Hotspot"),
        "x-denial.hotspot",
        tr("Hotspot is off"),
        &said,
    );
    if let Err(error) = told.await {
        eprintln!("denial-data-use: notifying: {error}");
    }
}
