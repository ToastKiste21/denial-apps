//! Taking an alarm away and bringing it back as it was.

use denial_clock::dbus::Clock1Proxy;
use denial_clock::model::Alarm;

/// An alarm just deleted, for as long as the notice offers to undo it.
pub struct Deleted {
    pub alarm: Alarm,
    /// Closes once denial-clockd has answered the deletion.
    answered: async_channel::Receiver<()>,
}

impl Deleted {
    /// With the sender for whoever deletes it: dropping that is the answer.
    pub fn new(alarm: Alarm) -> (Self, async_channel::Sender<()>) {
        let (sender, answered) = async_channel::bounded(1);
        (Self { alarm, answered }, sender)
    }

    /// Sets the alarm again under its own id, on or off as it was, and a
    /// snooze it was in with it. Only after the deletion: the two could
    /// overtake each other, and the alarm would be gone.
    pub async fn bring_back(self, proxy: &Clock1Proxy<'_>) -> zbus::Result<()> {
        let _ = self.answered.recv().await;
        let json = serde_json::to_string(&self.alarm)
            .map_err(|error| zbus::Error::Failure(error.to_string()))?;
        proxy.upsert_alarm(&json).await.map(|_| ())
    }
}

/// Deletes the alarm `id`, and says so to `answered`.
pub async fn delete(
    proxy: &Clock1Proxy<'_>,
    id: &str,
    answered: async_channel::Sender<()>,
) -> zbus::Result<()> {
    let deleted = proxy.delete_alarm(id).await;
    drop(answered);
    deleted
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixStream;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use denial_clock::dbus::CLOCK_PATH;
    use futures_lite::future::{block_on, zip};

    use super::*;

    /// A made-up denial-clockd, slow to delete.
    struct Service(Arc<Mutex<Vec<Alarm>>>);

    #[zbus::interface(name = "org.denialwm.Clock1")]
    impl Service {
        async fn upsert_alarm(&self, json: String) -> zbus::fdo::Result<String> {
            let alarm: Alarm = serde_json::from_str(&json)
                .map_err(|error| zbus::fdo::Error::InvalidArgs(error.to_string()))?;
            let id = alarm.id.clone();
            self.0.lock().unwrap().push(alarm);
            Ok(id)
        }

        async fn delete_alarm(&self, id: String) {
            async_io::Timer::after(Duration::from_millis(50)).await;
            self.0.lock().unwrap().retain(|alarm| alarm.id != id);
        }
    }

    async fn service(alarms: Arc<Mutex<Vec<Alarm>>>) -> (zbus::Connection, Clock1Proxy<'static>) {
        let (server, client) = UnixStream::pair().unwrap();
        let guid = zbus::Guid::generate();
        let server = zbus::connection::Builder::async_io_unix_stream(server)
            .server(guid)
            .unwrap()
            .p2p()
            .serve_at(CLOCK_PATH, Service(alarms))
            .unwrap()
            .build();
        let client = zbus::connection::Builder::async_io_unix_stream(client)
            .p2p()
            .build();
        let (server, client) = zip(server, client).await;
        let proxy = Clock1Proxy::new(&client.unwrap()).await.unwrap();
        (server.unwrap(), proxy)
    }

    fn alarm(id: &str, enabled: bool) -> Alarm {
        Alarm {
            enabled,
            label: "Early shift".into(),
            days: 0b11,
            snoozed_until: Some(2_000_000_000),
            ..Alarm::new(id.into(), 5, 30)
        }
    }

    #[test]
    fn a_deleted_alarm_comes_back_as_it_was() {
        for enabled in [true, false] {
            let gone = alarm("a", enabled);
            let alarms = Arc::new(Mutex::new(vec![gone.clone(), alarm("b", true)]));
            block_on(async {
                let (_server, proxy) = service(alarms.clone()).await;
                let (deleted, answered) = Deleted::new(gone.clone());
                // Undone before the service has even answered the deletion.
                let (delete, back) =
                    zip(delete(&proxy, "a", answered), deleted.bring_back(&proxy)).await;
                delete.unwrap();
                back.unwrap();
            });
            assert_eq!(*alarms.lock().unwrap(), [alarm("b", true), gone]);
        }
    }

    #[test]
    fn a_service_that_is_gone_is_an_error() {
        block_on(async {
            let (server, proxy) = service(Arc::default()).await;
            server.close().await.unwrap();
            let (deleted, answered) = Deleted::new(alarm("a", true));
            assert!(delete(&proxy, "a", answered).await.is_err());
            assert!(deleted.bring_back(&proxy).await.is_err());
        });
    }
}
