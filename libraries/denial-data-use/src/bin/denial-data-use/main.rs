//! `denial-data-use`: counts mobile data for the user's session, warns when
//! the month's use reaches what they asked for in Settings, and switches
//! mobile data off there if they asked for that. The interface and the
//! switch are dmail's (`org.dmail.Data1` on the system bus). Without dmail
//! it waits. It reads two files a minute while data is connected, and
//! nothing while it is not. Beside that it looks after the hotspot
//! (`hotspot.rs`), with or without dmail.

mod hotspot;

use std::collections::HashMap;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use async_channel::Receiver;
use denial_data_use::{Date, Due, Ledger, Plan, SERVICE, written};
use denial_look::words::{self, fill, tr};
use futures_lite::{FutureExt, StreamExt, future};
use zbus::fdo::{DBusProxy, RequestNameFlags};
use zbus::zvariant::{OwnedValue, Value};
use zbus::{Connection, MatchRule, MessageStream};

const DMAIL: &str = "org.dmail";
const PATH: &str = "/org/dmail";
const DATA: &str = "org.dmail.Data1";
const RETRY: Duration = Duration::from_secs(10);
/// The ledger goes to the disk this often while data flows; whatever ends
/// the session writes it too.
const SAVE_EVERY: Duration = Duration::from_secs(5 * 60);

static GERMAN: &[(&str, &str)] = &[
    ("Mobile data", "Mobile Daten"),
    ("Hotspot", "Hotspot"),
    ("Hotspot is off", "Hotspot ist aus"),
    (
        "No device was on it for {count} minutes. You can change that time in Settings",
        "{count} Minuten lang war kein Gerät verbunden. Die Zeit kannst du in den Einstellungen ändern",
    ),
    ("Mobile data is off", "Mobile Daten sind aus"),
    (
        "About {used} used this month. You asked to be told at {at}.",
        "Diesen Monat etwa {used} verbraucht. Du wolltest ab {at} gewarnt werden.",
    ),
    (
        "About {used} used this month, and you set the end at {at}. You can turn mobile data on again.",
        "Diesen Monat etwa {used} verbraucht, abschalten wolltest du bei {at}. Du kannst mobile Daten wieder einschalten.",
    ),
];

static CHINESE: &[(&str, &str)] = &[
    ("Mobile data", "移动数据"),
    ("Hotspot", "热点"),
    ("Hotspot is off", "热点已关闭"),
    (
        "No device was on it for {count} minutes. You can change that time in Settings",
        "已有 {count} 分钟没有设备连接。你可以在设置中更改此时间",
    ),
    ("Mobile data is off", "移动数据已关闭"),
    (
        "About {used} used this month. You asked to be told at {at}.",
        "本月已使用约 {used}。你要求在达到 {at} 时提醒。",
    ),
    (
        "About {used} used this month, and you set the end at {at}. You can turn mobile data on again.",
        "本月已使用约 {used}，你设置的上限为 {at}。你可以重新打开移动数据。",
    ),
];

/// Data1 as it is now.
#[derive(Default)]
struct Data {
    enabled: bool,
    connected: bool,
    interface: String,
}

/// What a count is followed by.
enum Next {
    /// dmail came, went, or changed its data.
    Changed,
    /// The time for another count.
    Count,
    Lost,
    End,
}

struct Meter {
    ledger: Ledger,
    /// The ledger as it is on the disk.
    kept: Ledger,
    saved: Instant,
}

impl Meter {
    fn new() -> Self {
        let ledger = Ledger::load();
        Meter {
            kept: ledger.clone(),
            ledger,
            saved: Instant::now(),
        }
    }

    fn save(&mut self) {
        if self.kept == self.ledger {
            return;
        }
        match self.ledger.save() {
            Ok(()) => self.kept = self.ledger.clone(),
            Err(error) => eprintln!("denial-data-use: saving: {error}"),
        }
        self.saved = Instant::now();
    }
}

/// SIGTERM and SIGINT, from a thread that waits for them. Called before any
/// other thread starts, so that every one leaves them to it.
fn ending() -> Receiver<()> {
    let (ended, end) = async_channel::bounded(1);
    // SAFETY: the set is initialised by sigemptyset before it is used.
    let signals = unsafe {
        let mut signals: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut signals);
        libc::sigaddset(&mut signals, libc::SIGTERM);
        libc::sigaddset(&mut signals, libc::SIGINT);
        libc::pthread_sigmask(libc::SIG_BLOCK, &signals, std::ptr::null_mut());
        signals
    };
    std::thread::spawn(move || {
        let mut signal = 0;
        // SAFETY: both point to values that live through the call.
        unsafe { libc::sigwait(&signals, &mut signal) };
        let _ = ended.send_blocking(());
    });
    end
}

fn main() -> ExitCode {
    let end = ending();
    words::register_german(GERMAN, &[]);
    words::register_chinese(CHINESE);
    match future::block_on(run(&end)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("denial-data-use: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn run(end: &Receiver<()>) -> zbus::Result<()> {
    let session = Connection::session().await?;
    // One counts; Settings asks for the name to know that one does.
    session
        .request_name_with_flags(SERVICE, RequestNameFlags::DoNotQueue.into())
        .await?;
    let hotspot = async {
        loop {
            if let Err(error) = hotspot::follow(&session).await {
                eprintln!("denial-data-use: NetworkManager: {error}");
            }
            async_io::Timer::after(RETRY).await;
        }
    };
    count(&session, end).or(hotspot).await
}

/// Counts mobile data until the session ends.
async fn count(session: &Connection, end: &Receiver<()>) -> zbus::Result<()> {
    let mut meter = Meter::new();
    loop {
        let ended = follow(&mut meter, session, end).await;
        if let Some(today) = Date::today() {
            meter.ledger.take(None, today);
        }
        meter.save();
        match ended {
            Ok(()) => return Ok(()),
            Err(error) => eprintln!("denial-data-use: dmail: {error}"),
        }
        let over = async { end.recv().await.is_ok() }
            .or(async {
                async_io::Timer::after(RETRY).await;
                false
            })
            .await;
        if over {
            return Ok(());
        }
    }
}

/// Counts along with dmail until the session ends.
async fn follow(meter: &mut Meter, session: &Connection, end: &Receiver<()>) -> zbus::Result<()> {
    let bus = Connection::system().await?;
    let owners = DBusProxy::new(&bus)
        .await?
        .receive_name_owner_changed_with_args(&[(0, DMAIL)])
        .await?
        .map(|_| ());
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(DMAIL)?
        .path(PATH)?
        .interface("org.freedesktop.DBus.Properties")?
        .member("PropertiesChanged")?
        .arg(0, DATA)?
        .build();
    let changes = MessageStream::for_match_rule(rule, &bus, Some(16))
        .await?
        .map(|_| ());
    let mut events = std::pin::pin!(owners.or(changes));
    let mut data = Data::default();
    let mut ask = true;
    loop {
        if ask {
            // No dmail, no data.
            data = read(&bus).await.unwrap_or_default();
        }
        let mut wait = None;
        if let Some(today) = Date::today() {
            let plan = Plan::load();
            let interface = Some(data.interface.as_str());
            meter.ledger.take(interface, today);
            if let Some(due) = meter.ledger.due(&plan, today) {
                tell(meter, &plan, today, due, &data, &bus, session).await;
            }
            if ask || meter.saved.elapsed() >= SAVE_EVERY {
                meter.save();
            }
            wait = Some(meter.ledger.wait(&plan, today));
        }
        // The next change of dmail's, the next count while bytes flow, or
        // the end.
        let next = async { events.next().await.map_or(Next::Lost, |()| Next::Changed) }
            .or(async {
                match wait.filter(|_| data.connected) {
                    Some(wait) => async_io::Timer::after(wait).await,
                    None => future::pending().await,
                };
                Next::Count
            })
            .or(async {
                let _ = end.recv().await;
                Next::End
            })
            .await;
        ask = match next {
            Next::Changed => true,
            Next::Count => false,
            Next::Lost => return Err(zbus::Error::Failure("the system bus went away".into())),
            Next::End => return Ok(()),
        };
    }
}

async fn read(bus: &Connection) -> zbus::Result<Data> {
    let reply = bus
        .call_method(
            Some(DMAIL),
            PATH,
            Some("org.freedesktop.DBus.Properties"),
            "GetAll",
            &(DATA,),
        )
        .await?;
    let mut props: HashMap<String, OwnedValue> = reply.body().deserialize()?;
    let mut text = |name: &str| {
        (props.remove(name))
            .and_then(|value| String::try_from(value).ok())
            .unwrap_or_default()
    };
    let (state, interface) = (text("State"), text("Interface"));
    Ok(Data {
        enabled: (props.remove("Enabled"))
            .and_then(|value| bool::try_from(value).ok())
            .unwrap_or(false),
        connected: state == "connected",
        interface,
    })
}

/// Does what is due, and marks it done once it is: what fails is tried
/// again at the next count.
async fn tell(
    meter: &mut Meter,
    plan: &Plan,
    today: Date,
    due: Due,
    data: &Data,
    bus: &Connection,
    session: &Connection,
) {
    let used = meter.ledger.used(today.month_start(plan.first_day)).total();
    let (at, title, said) = match due {
        Due::Warn(told) => (
            told.at,
            "Mobile data",
            "About {used} used this month. You asked to be told at {at}.",
        ),
        // Nothing to switch off; it is, as soon as it is switched on.
        Due::Stop(_) if !data.enabled => return,
        Due::Stop(told) => {
            let off = bus
                .call_method(Some(DMAIL), PATH, Some(DATA), "SetEnabled", &(false,))
                .await;
            if let Err(error) = off {
                return eprintln!("denial-data-use: switching mobile data off: {error}");
            }
            // Done whether or not anyone could be told: else it would be
            // switched off again behind the user's back.
            meter.ledger.stopped = Some(told);
            (
                told.at,
                "Mobile data is off",
                "About {used} used this month, and you set the end at {at}. You can turn mobile data on again.",
            )
        }
    };
    // The language the user has now.
    words::load();
    let said = fill(said, &[("used", &written(used)), ("at", &written(at))]);
    let told = notify(
        session,
        tr("Mobile data"),
        "x-denial.data-use",
        tr(title),
        &said,
    );
    match told.await {
        Ok(()) => {
            if let Due::Warn(told) = due {
                meter.ledger.warned = Some(told);
            }
        }
        Err(error) => eprintln!("denial-data-use: notifying: {error}"),
    }
    meter.save();
}

async fn notify(
    session: &Connection,
    from: &str,
    category: &str,
    title: &str,
    said: &str,
) -> zbus::Result<()> {
    let hints: HashMap<&str, Value> = HashMap::from([
        ("desktop-entry", Value::from("org.denialwm.Settings")),
        ("category", Value::from(category)),
        ("urgency", Value::from(1u8)),
    ]);
    session
        .call_method(
            Some("org.freedesktop.Notifications"),
            "/org/freedesktop/Notifications",
            Some("org.freedesktop.Notifications"),
            "Notify",
            &(
                from,
                0u32,
                "",
                title,
                said,
                Vec::<&str>::new(),
                hints,
                -1i32,
            ),
        )
        .await
        .map(drop)
}

#[cfg(test)]
mod tests {
    #[test]
    fn table_is_sound() {
        for table in [super::GERMAN, super::CHINESE] {
            assert_eq!(denial_look::words::faults(table), Vec::<String>::new());
        }
    }
}
