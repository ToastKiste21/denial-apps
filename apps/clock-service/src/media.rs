//! Holds what else plays while an alarm rings: an alarm raises the volume,
//! and music would come with it. Players are paused over MPRIS, which on a
//! phone with Android apps includes theirs, and play on afterwards.

use std::time::Duration;

use async_io::Timer;
use futures_lite::future;
use zbus::{Connection, Proxy, fdo::DBusProxy};

const PLAYERS: &str = "org.mpris.MediaPlayer2.";
/// The alarm waits no longer than this for players that do not answer.
const PATIENCE: Duration = Duration::from_millis(700);

/// Pauses the players that play, and says which.
pub async fn pause(bus: &Connection) -> Vec<String> {
    let (paused, players) = async_channel::unbounded();
    let pausing = async {
        let names = match DBusProxy::new(bus).await {
            Ok(proxy) => proxy.list_names().await.unwrap_or_default(),
            Err(_) => Vec::new(),
        };
        for name in names {
            if name.starts_with(PLAYERS) && tell(bus, &name, "Playing", "Pause").await {
                let _ = paused.try_send(name.to_string());
            }
        }
    };
    future::or(pausing, async {
        Timer::after(PATIENCE).await;
    })
    .await;
    std::iter::from_fn(|| players.try_recv().ok()).collect()
}

/// Lets the players `pause` named play on, unless somebody stopped them.
pub async fn resume(bus: &Connection, players: &[String]) {
    let resuming = async {
        for name in players {
            tell(bus, name, "Paused", "Play").await;
        }
    };
    future::or(resuming, async {
        Timer::after(PATIENCE).await;
    })
    .await;
}

/// Calls `method` of the player `name` if its status is `status`; whether it
/// took it.
async fn tell(bus: &Connection, name: &str, status: &str, method: &str) -> bool {
    let told = async {
        let player: Proxy<'_> = zbus::proxy::Builder::new(bus)
            .destination(name.to_owned())?
            .path("/org/mpris/MediaPlayer2")?
            .interface("org.mpris.MediaPlayer2.Player")?
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await?;
        if player.get_property::<String>("PlaybackStatus").await? != status {
            return Ok(false);
        }
        player.call::<_, _, ()>(method, &()).await?;
        zbus::Result::Ok(true)
    };
    told.await.unwrap_or(false)
}
