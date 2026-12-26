//! Joining the Wi-Fi network a QR code names, once whoever holds the phone
//! has said so. It goes over NetworkManager as Denial's Settings does it, with
//! the same calls and so no more rights than those take.

use std::collections::HashMap;
use std::path::PathBuf;
use std::pin::{Pin, pin};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

use futures_lite::{FutureExt, StreamExt};
use zbus::proxy::{Builder, CacheProperties, SignalStream};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, Proxy};

use crate::codes::{Join, Key};

const MANAGER: &str = "org.freedesktop.NetworkManager";
const ROOT: &str = "/org/freedesktop/NetworkManager";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const ACCESS_POINT: &str = "org.freedesktop.NetworkManager.AccessPoint";
const PROFILES: &str = "org.freedesktop.NetworkManager.Settings";
const PROFILES_PATH: &str = "/org/freedesktop/NetworkManager/Settings";
const PROFILE: &str = "org.freedesktop.NetworkManager.Settings.Connection";

/// NMDeviceType.
const WIFI: u32 = 2;
/// NM80211ApFlags and NM80211ApSecurityFlags bits.
const PRIVACY: u32 = 0x1;
const KEY_PSK: u32 = 0x100;
const KEY_8021X: u32 = 0x200;
const KEY_SAE: u32 = 0x400;
const KEY_OWE: u32 = 0x800;
const KEY_EAP_SUITE_B: u32 = 0x2000;

/// NMDeviceState values.
const DISCONNECTED: u32 = 30;
const PREPARE: u32 = 40;
const ACTIVATED: u32 = 100;
const FAILED: u32 = 120;
/// NMDeviceStateReason: another connection takes the device.
const NEW_ACTIVATION: u32 = 60;

/// Why a network was not joined, in English.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Refused(pub &'static str);

const NO_MANAGER: Refused = Refused("Wi-Fi does not answer");
const OFF: Refused = Refused("Wi-Fi is off");
const OUT_OF_RANGE: Refused = Refused("the network is not in range");
const OTHERWISE: Refused = Refused("the network is not protected as the code says");
const WRONG_PASSWORD: Refused = Refused("the password is wrong");
const NOT_ALLOWED: Refused = Refused("changing Wi-Fi is not allowed");
const SILENT: Refused = Refused("the network does not answer");
const NOT_LET_IN: Refused = Refused("the network did not let the phone in");
const ELSEWHERE: Refused = Refused("another network was joined meanwhile");
pub const NOT_TAKEN: Refused = Refused("the network was not joined");

/// The settings of a connection to be made.
type Made = HashMap<&'static str, HashMap<&'static str, Value<'static>>>;

/// Joining a network is given up after this.
const JOIN_FOR: Duration = Duration::from_secs(45);
/// What a join that was given up may still take to put things back.
const TIDY: Duration = Duration::from_secs(5);

/// Whether a network is being joined, and who waits for that to end.
static JOINING: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

/// Says that a network is being joined for as long as it is there.
struct Joining;

impl Joining {
    fn new() -> Self {
        *JOINING.0.lock().unwrap_or_else(PoisonError::into_inner) = true;
        Self
    }
}

impl Drop for Joining {
    fn drop(&mut self) {
        *JOINING.0.lock().unwrap_or_else(PoisonError::into_inner) = false;
        JOINING.1.notify_all();
    }
}

/// Joins the network `name` over the system's NetworkManager, and says so
/// once the phone is on it, or once `JOIN_FOR` is over: NetworkManager itself
/// gives up after about half a minute. It goes on when no one listens any
/// more, as the network is saved or taken back only at its end.
pub fn join(name: String, password: Option<String>, join: Join) -> async_channel::Receiver<Result<(), Refused>> {
    alone(async move {
        let bus = Connection::system().await.map_err(refused)?;
        let limit = async {
            async_io::Timer::after(JOIN_FOR).await;
        };
        join_on(&bus, &name, password.as_deref(), join, private_address(), limit).await
    })
}

/// Runs `work` on a thread of its own, for which `finish` waits.
fn alone(
    work: impl Future<Output = Result<(), Refused>> + Send + 'static,
) -> async_channel::Receiver<Result<(), Refused>> {
    let (done, joined) = async_channel::bounded(1);
    let joining = Joining::new();
    let thread = std::thread::Builder::new().name("wifi".into()).spawn(move || {
        let _joining = joining;
        let _ = done.try_send(futures_lite::future::block_on(work));
    });
    if let Err(error) = thread {
        eprintln!("camera: no thread to join a network: {error}");
    }
    joined
}

/// Waits until no network is being joined any more, for the time a join has.
pub fn finish() {
    let joining = JOINING.0.lock().unwrap_or_else(PoisonError::into_inner);
    drop(JOINING.1.wait_timeout_while(joining, JOIN_FOR + TIDY, |joining| *joining));
}

async fn join_on(
    bus: &Connection,
    name: &str,
    password: Option<&str>,
    join: Join,
    private: bool,
    limit: impl Future<Output = ()>,
) -> Result<(), Refused> {
    let manager = proxy(bus, ROOT, MANAGER).await?;
    if !manager.get_property("WirelessEnabled").await.map_err(refused)? {
        return Err(OFF);
    }
    let path = wifi_device(bus, &manager).await?;
    let near = access_point(bus, &path, name).await?;
    let key = match &near {
        Some((_, key)) => agreed(join.key, *key).ok_or(OTHERWISE)?,
        None if join.hidden => join.key,
        None => return Err(OUT_OF_RANGE),
    };
    let point = near.map_or_else(|| ObjectPath::from_static_str_unchecked("/").into(), |(point, _)| point);

    // Heard before the call, so nothing is missed.
    let device = proxy(bus, path.as_str(), DEVICE).await?;
    let mut states = device.receive_signal("StateChanged").await.map_err(refused)?;
    let mut limit = pin!(limit);
    // A network the phone knows is joined as it is kept.
    let known = known(bus, name).await?;
    let same = with_password(bus, &known, password).await;
    if let Some(profile) = same.or(known.first()) {
        let joined = match manager.call("ActivateConnection", &(profile, &path, &point)).await {
            Ok(active) => outcome(&device, &mut states, &active, limit.as_mut()).await,
            Err(error) => Err(refused(error)),
        };
        // The code may have a newer password than the one kept, or be of
        // another network of that name. Which one cannot be told, so what is
        // kept stays, and the code's is a network of its own beside it.
        let another = same.is_none() && password.is_some();
        if !another || !matches!(joined, Err(WRONG_PASSWORD | NOT_LET_IN)) {
            return joined;
        }
    }
    // Written down only once it has joined: a wrong password is not.
    let options = HashMap::from([("persist", Value::from("memory"))]);
    let made = made(name, password, key, join.hidden, private);
    let (profile, active, _): (OwnedObjectPath, OwnedObjectPath, HashMap<String, OwnedValue>) = manager
        .call("AddAndActivateConnection2", &(made, &path, &point, options))
        .await
        .map_err(refused)?;
    let joined = outcome(&device, &mut states, &active, limit).await;
    let profile = proxy(bus, profile.as_str(), PROFILE).await?;
    if joined.is_ok() {
        let _: () = profile.call("Save", &()).await.map_err(refused)?;
    } else {
        let _: Result<(), _> = profile.call("Delete", &()).await;
    }
    joined
}

/// What comes of the connection `active` that `device` was just asked for.
async fn outcome(
    device: &Proxy<'_>,
    states: &mut SignalStream<'_>,
    active: &OwnedObjectPath,
    mut limit: Pin<&mut impl Future<Output = ()>>,
) -> Result<(), Refused> {
    let mut started = false;
    loop {
        let over = async {
            limit.as_mut().await;
            None
        };
        let Some(change) = states.next().or(over).await else {
            return Err(SILENT);
        };
        if let Ok((state, _, why)) = change.body().deserialize::<(u32, u32, u32)>()
            && let Some(joined) = judge(&mut started, state, why)
        {
            joined?;
            // NetworkManager may have gone to another network meanwhile.
            let on: OwnedObjectPath = device.get_property("ActiveConnection").await.map_err(refused)?;
            return if on == *active { Ok(()) } else { Err(ELSEWHERE) };
        }
    }
}

async fn proxy<'a>(bus: &Connection, path: &'a str, interface: &'static str) -> Result<Proxy<'a>, Refused> {
    let made = Builder::<Proxy<'_>>::new(bus)
        .destination(MANAGER)
        .and_then(|proxy| proxy.path(path))
        .and_then(|proxy| proxy.interface(interface))
        .map_err(refused)?;
    made.cache_properties(CacheProperties::No).build().await.map_err(refused)
}

async fn wifi_device(bus: &Connection, manager: &Proxy<'_>) -> Result<OwnedObjectPath, Refused> {
    let devices: Vec<OwnedObjectPath> = manager.call("GetDevices", &()).await.map_err(refused)?;
    for path in devices {
        let device = proxy(bus, path.as_str(), DEVICE).await?;
        // One that goes away meanwhile is not the one.
        if let Ok(WIFI) = device.get_property("DeviceType").await {
            drop(device);
            return Ok(path);
        }
    }
    Err(NO_MANAGER)
}

/// The strongest access point in range of the network `name`, and what it
/// asks for.
async fn access_point(
    bus: &Connection,
    device: &OwnedObjectPath,
    name: &str,
) -> Result<Option<(OwnedObjectPath, Key)>, Refused> {
    let wireless = proxy(bus, device.as_str(), WIRELESS).await?;
    let points: Vec<OwnedObjectPath> = wireless.call("GetAllAccessPoints", &()).await.map_err(refused)?;
    let mut best: Option<(u8, OwnedObjectPath, Key)> = None;
    for path in points {
        let point = proxy(bus, path.as_str(), ACCESS_POINT).await?;
        let read = async {
            let ssid: Vec<u8> = point.get_property("Ssid").await?;
            let strength: u8 = point.get_property("Strength").await?;
            let flags: u32 = point.get_property("Flags").await?;
            let wpa: u32 = point.get_property("WpaFlags").await?;
            let rsn: u32 = point.get_property("RsnFlags").await?;
            zbus::Result::Ok((ssid, strength, asks(flags, wpa | rsn)))
        };
        // One may go out of range while it is read.
        let Ok((ssid, strength, key)) = read.await else {
            continue;
        };
        drop(point);
        if ssid == name.as_bytes() && best.as_ref().is_none_or(|(most, ..)| strength > *most) {
            best = Some((strength, path, key));
        }
    }
    Ok(best.map(|(_, path, key)| (path, key)))
}

/// What an access point with these flags asks for.
fn asks(flags: u32, keys: u32) -> Key {
    if keys & (KEY_8021X | KEY_EAP_SUITE_B) != 0 {
        Key::Other
    } else if keys & KEY_PSK != 0 {
        Key::Psk
    } else if keys & KEY_SAE != 0 {
        Key::Sae
    } else if keys & KEY_OWE != 0 {
        Key::Owe
    } else if flags & PRIVACY != 0 {
        Key::Other
    } else {
        Key::Open
    }
}

/// How to join a network that asks for `there` with a code that says `said`:
/// codes say WPA for every password, and none for a network that encrypts
/// without one. A network that is open where the code has a password is
/// another one.
fn agreed(said: Key, there: Key) -> Option<Key> {
    match (said, there) {
        (Key::Psk | Key::Sae, Key::Psk | Key::Sae) | (Key::Open, Key::Open | Key::Owe) => Some(there),
        _ => None,
    }
}

/// The connections kept for networks called `name`.
async fn known(bus: &Connection, name: &str) -> Result<Vec<OwnedObjectPath>, Refused> {
    let profiles = proxy(bus, PROFILES_PATH, PROFILES).await?;
    let paths: Vec<OwnedObjectPath> = profiles.call("ListConnections", &()).await.map_err(refused)?;
    let mut known = Vec::new();
    for path in paths {
        let profile = proxy(bus, path.as_str(), PROFILE).await?;
        let kept: zbus::Result<HashMap<String, HashMap<String, OwnedValue>>> = profile.call("GetSettings", &()).await;
        drop(profile);
        let Ok(kept) = kept else {
            continue;
        };
        let wireless = kept.get("802-11-wireless");
        let ssid = wireless.and_then(|wireless| Vec::<u8>::try_from(wireless.get("ssid")?.clone()).ok());
        let mode = wireless.and_then(|wireless| String::try_from(wireless.get("mode")?.clone()).ok());
        // The phone's own hotspot may have the same name.
        if ssid.as_deref() == Some(name.as_bytes()) && mode.is_none_or(|mode| mode == "infrastructure") {
            known.push(path);
        }
    }
    Ok(known)
}

/// The one of these connections that is kept with `password`.
async fn with_password<'a>(
    bus: &Connection,
    known: &'a [OwnedObjectPath],
    password: Option<&str>,
) -> Option<&'a OwnedObjectPath> {
    const SECURITY: &str = "802-11-wireless-security";
    let password = password?;
    for path in known {
        let profile = proxy(bus, path.as_str(), PROFILE).await.ok()?;
        // One whose secrets are not told is not known to be the same.
        let kept: zbus::Result<HashMap<String, HashMap<String, OwnedValue>>> =
            profile.call("GetSecrets", &(SECURITY,)).await;
        let psk = kept.ok().and_then(|kept| String::try_from(kept.get(SECURITY)?.get("psk")?.clone()).ok());
        if psk.as_deref() == Some(password) {
            return Some(path);
        }
    }
    None
}

/// The settings of a new connection, as Settings makes them; NetworkManager
/// fills in the rest from the access point.
fn made(name: &str, password: Option<&str>, key: Key, hidden: bool, private: bool) -> Made {
    let mut wireless = HashMap::from([
        ("ssid", Value::from(name.as_bytes().to_vec())),
        ("mode", Value::from("infrastructure")),
        ("hidden", Value::from(hidden)),
    ]);
    if private {
        wireless.insert("assigned-mac-address", Value::from("stable"));
    }
    let mut made = HashMap::from([
        (
            "connection",
            HashMap::from([("id", Value::from(name.to_owned())), ("type", Value::from("802-11-wireless"))]),
        ),
        ("802-11-wireless", wireless),
    ]);
    let management = match key {
        Key::Open | Key::Other => None,
        Key::Owe => Some("owe"),
        Key::Psk => Some("wpa-psk"),
        Key::Sae => Some("sae"),
    };
    if let Some(management) = management {
        let mut security = HashMap::from([("key-mgmt", Value::from(management))]);
        if let Some(password) = password.filter(|_| key != Key::Owe) {
            security.insert("psk", Value::from(password.to_owned()));
        }
        made.insert("802-11-wireless-security", security);
    }
    made
}

/// What one state change of the device says about the join, None while it
/// goes on. A device on another network first leaves that; the join has
/// started only once the device prepares, and not yet if it leaves another
/// one after that: NetworkManager may have been quicker to pick one itself.
fn judge(started: &mut bool, state: u32, why: u32) -> Option<Result<(), Refused>> {
    *started |= (PREPARE..=ACTIVATED).contains(&state);
    match state {
        ACTIVATED => Some(Ok(())),
        FAILED => Some(Err(reason(why))),
        DISCONNECTED if why == NEW_ACTIVATION => {
            *started = false;
            None
        }
        DISCONNECTED if *started => Some(Err(reason(why))),
        _ => None,
    }
}

/// Of NMDeviceStateReason.
fn reason(why: u32) -> Refused {
    match why {
        // No secrets, or the access point broke it off.
        7 | 8 => WRONG_PASSWORD,
        // wpa_supplicant failed or timed out, as it may with a password too.
        10 | 11 => NOT_LET_IN,
        53 => OUT_OF_RANGE,
        _ => NOT_TAKEN,
    }
}

/// `error` in words for the window. NetworkManager's own may name what it was
/// given, so only the error's name goes to the log.
fn refused(error: zbus::Error) -> Refused {
    let name = match &error {
        zbus::Error::MethodError(name, ..) => name.as_str(),
        zbus::Error::FDO(error) => match **error {
            zbus::fdo::Error::ServiceUnknown(_) => "ServiceUnknown",
            zbus::fdo::Error::AccessDenied(_) => "AccessDenied",
            _ => "another D-Bus error",
        },
        _ => "no answer over D-Bus",
    };
    eprintln!("camera: NetworkManager: {name}");
    if name.ends_with("PermissionDenied") || name.ends_with("AccessDenied") {
        NOT_ALLOWED
    } else if name.ends_with("ServiceUnknown") || name.starts_with("no answer") {
        NO_MANAGER
    } else {
        NOT_TAKEN
    }
}

/// Whether networks joined from now on see a private address: Settings'
/// switch for that, which Settings keeps.
fn private_address() -> bool {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")))
        .and_then(|state| std::fs::read(state.join("denial/settings/values.json")).ok())
        .is_some_and(|values| private_in(&values))
}

fn private_in(values: &[u8]) -> bool {
    serde_json::from_slice::<serde_json::Value>(values).is_ok_and(|values| values["wifi.privateAddress"] == true)
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixStream;
    use std::sync::{Arc, Mutex};

    use futures_lite::future::{block_on, pending, zip};
    use zbus::interface;
    use zbus::object_server::SignalEmitter;

    use super::*;

    const RADIO: &str = "/org/freedesktop/NetworkManager/Devices/3";
    const POINT: &str = "/org/freedesktop/NetworkManager/AccessPoint/1";
    const NEW: &str = "/org/freedesktop/NetworkManager/Settings/9";
    const HOME: &str = "/org/freedesktop/NetworkManager/Settings/1";
    const SECOND: &str = "/org/freedesktop/NetworkManager/Settings/2";

    type Kept = HashMap<String, HashMap<String, OwnedValue>>;

    /// What NetworkManager was asked for, and what comes of a join.
    #[derive(Default)]
    struct Asked {
        calls: Vec<String>,
        made: Kept,
        /// How joining with what is kept fails, and with a new connection.
        stale: Option<u32>,
        fails: Option<u32>,
        /// Where the phone is once something was joined.
        on: Option<&'static str>,
        /// The phone goes elsewhere whatever is asked.
        away: bool,
    }
    type Log = Arc<Mutex<Asked>>;

    struct Manager(Log, bool);
    struct Radio(Log);
    struct Wireless;
    struct Point;
    struct Profiles;
    /// What a connection is called and its password. It can only be saved and
    /// deleted: a change of one would fail.
    struct Profile(Log, &'static str, Option<&'static str>);

    fn path(path: &'static str) -> OwnedObjectPath {
        ObjectPath::from_static_str_unchecked(path).into()
    }

    /// Leaves the network the phone is on, and then joins as `active`, or not.
    async fn joins(log: &Log, bus: &Connection, active: &'static str, fails: Option<u32>) -> OwnedObjectPath {
        {
            let mut log = log.lock().unwrap();
            log.on = Some(if log.away { "/elsewhere" } else { active });
        }
        let last = fails.map_or((ACTIVATED, 0), |why| (FAILED, why));
        let radio = SignalEmitter::new(bus, RADIO).unwrap();
        for (state, why) in [
            (PREPARE, 0),
            (110, NEW_ACTIVATION),
            (DISCONNECTED, NEW_ACTIVATION),
            (PREPARE, 0),
            last,
        ] {
            Radio::state_changed(&radio, state, 0, why).await.unwrap();
        }
        path(active)
    }

    #[interface(name = "org.freedesktop.NetworkManager")]
    impl Manager {
        #[zbus(property)]
        fn wireless_enabled(&self) -> bool {
            self.1
        }
        fn get_devices(&self) -> Vec<OwnedObjectPath> {
            vec![path(RADIO)]
        }
        async fn activate_connection(
            &self,
            profile: OwnedObjectPath,
            _device: OwnedObjectPath,
            _point: OwnedObjectPath,
            #[zbus(connection)] bus: &Connection,
        ) -> OwnedObjectPath {
            self.0.lock().unwrap().calls.push(format!("activate {}", profile.as_str()));
            let stale = self.0.lock().unwrap().stale;
            joins(&self.0, bus, "/active/kept", stale).await
        }
        async fn add_and_activate_connection2(
            &self,
            made: Kept,
            _device: OwnedObjectPath,
            point: OwnedObjectPath,
            options: HashMap<String, OwnedValue>,
            #[zbus(connection)] bus: &Connection,
        ) -> (OwnedObjectPath, OwnedObjectPath, HashMap<String, OwnedValue>) {
            {
                let mut log = self.0.lock().unwrap();
                let persist = String::try_from(options["persist"].clone()).unwrap();
                log.calls.push(format!("add at {} in {persist}", point.as_str()));
                log.made = made;
            }
            let fails = self.0.lock().unwrap().fails;
            (path(NEW), joins(&self.0, bus, "/active/new", fails).await, HashMap::new())
        }
    }

    #[interface(name = "org.freedesktop.NetworkManager.Device")]
    impl Radio {
        #[zbus(property)]
        fn device_type(&self) -> u32 {
            WIFI
        }
        #[zbus(property)]
        fn active_connection(&self) -> OwnedObjectPath {
            path(self.0.lock().unwrap().on.unwrap_or("/"))
        }
        #[zbus(signal)]
        async fn state_changed(radio: &SignalEmitter<'_>, new: u32, old: u32, why: u32) -> zbus::Result<()>;
    }

    #[interface(name = "org.freedesktop.NetworkManager.Device.Wireless")]
    impl Wireless {
        fn get_all_access_points(&self) -> Vec<OwnedObjectPath> {
            vec![path(POINT)]
        }
    }

    /// WPA3 alone, which no code tells from WPA2.
    #[interface(name = "org.freedesktop.NetworkManager.AccessPoint")]
    impl Point {
        #[zbus(property)]
        fn ssid(&self) -> Vec<u8> {
            b"Guests".to_vec()
        }
        #[zbus(property)]
        fn strength(&self) -> u8 {
            70
        }
        #[zbus(property)]
        fn flags(&self) -> u32 {
            PRIVACY
        }
        #[zbus(property)]
        fn wpa_flags(&self) -> u32 {
            0
        }
        #[zbus(property)]
        fn rsn_flags(&self) -> u32 {
            KEY_SAE
        }
    }

    #[interface(name = "org.freedesktop.NetworkManager.Settings")]
    impl Profiles {
        fn list_connections(&self) -> Vec<OwnedObjectPath> {
            vec![path(HOME), path(SECOND)]
        }
    }

    #[interface(name = "org.freedesktop.NetworkManager.Settings.Connection")]
    impl Profile {
        fn get_settings(&self) -> HashMap<String, HashMap<String, Value<'static>>> {
            let ssid = Value::from(self.1.as_bytes().to_vec());
            HashMap::from([("802-11-wireless".into(), HashMap::from([("ssid".into(), ssid)]))])
        }
        fn get_secrets(&self, section: &str) -> zbus::fdo::Result<HashMap<String, HashMap<String, Value<'static>>>> {
            let psk = self.2.ok_or_else(|| zbus::fdo::Error::AccessDenied("no".into()))?;
            let secrets = HashMap::from([("psk".into(), Value::from(psk))]);
            Ok(HashMap::from([(section.into(), secrets)]))
        }
        fn save(&self) {
            self.0.lock().unwrap().calls.push("save".into());
        }
        fn delete(&self) {
            self.0.lock().unwrap().calls.push("delete".into());
        }
    }

    /// Joins `name` with a NetworkManager that keeps a network `kept`.
    fn joined(name: &str, kept: &'static str, on: bool, fails: Option<u32>) -> (Result<(), Refused>, Asked) {
        let asked = Asked {
            fails,
            ..Default::default()
        };
        joined_with(name, on, asked, [(kept, Some("old word")), ("Second", Some("old word"))])
    }

    /// Joins `name` with a NetworkManager that keeps these networks with
    /// their passwords.
    fn joined_with(
        name: &str,
        on: bool,
        asked: Asked,
        [first, second]: [(&'static str, Option<&'static str>); 2],
    ) -> (Result<(), Refused>, Asked) {
        let log = Arc::new(Mutex::new(asked));
        let result = block_on(async {
            let (server, client) = UnixStream::pair().unwrap();
            let server = zbus::connection::Builder::async_io_unix_stream(server)
                .server(zbus::Guid::generate())
                .unwrap()
                .p2p()
                .serve_at(ROOT, Manager(log.clone(), on))
                .and_then(|bus| bus.serve_at(RADIO, Radio(log.clone())))
                .and_then(|bus| bus.serve_at(RADIO, Wireless))
                .and_then(|bus| bus.serve_at(POINT, Point))
                .and_then(|bus| bus.serve_at(PROFILES_PATH, Profiles))
                .and_then(|bus| bus.serve_at(HOME, Profile(log.clone(), first.0, first.1)))
                .and_then(|bus| bus.serve_at(SECOND, Profile(log.clone(), second.0, second.1)))
                .and_then(|bus| bus.serve_at(NEW, Profile(log.clone(), "", None)))
                .unwrap()
                .build();
            let client = zbus::connection::Builder::async_io_unix_stream(client).p2p().build();
            let (server, client) = zip(server, client).await;
            let (_server, client) = (server.unwrap(), client.unwrap());
            let join = Join {
                key: Key::Psk,
                hidden: false,
            };
            join_on(&client, name, Some("long word"), join, true, pending()).await
        });
        let asked = std::mem::take(&mut *log.lock().unwrap());
        (result, asked)
    }

    #[test]
    fn a_new_network_is_kept_once_it_has_joined() {
        let (result, asked) = joined("Guests", "Home", true, None);
        assert_eq!(result, Ok(()));
        assert_eq!(asked.calls, [format!("add at {POINT} in memory"), "save".into()]);
        let text = |section: &str, key: &str| String::try_from(asked.made[section][key].clone()).unwrap();
        // As the access point asks, not as the code says.
        assert_eq!(text("802-11-wireless-security", "key-mgmt"), "sae");
        assert_eq!(text("802-11-wireless-security", "psk"), "long word");
        assert_eq!(text("802-11-wireless", "assigned-mac-address"), "stable");
    }

    #[test]
    fn a_wrong_password_is_not_kept() {
        let (result, asked) = joined("Guests", "Home", true, Some(7));
        assert_eq!(result, Err(WRONG_PASSWORD));
        assert_eq!(asked.calls.last().unwrap(), "delete");
        assert!(!asked.calls.contains(&"save".into()));
    }

    #[test]
    fn a_network_already_kept_stays_as_it_is() {
        // Also where its password is none of the code's.
        let (result, asked) = joined("Guests", "Guests", true, None);
        assert_eq!(result, Ok(()));
        assert_eq!(asked.calls, [format!("activate {HOME}")]);
        // The code's would be no other; nor is one tried where it is not the
        // password that keeps the phone out.
        for (kept, why, said) in [
            (Some("long word"), 7, WRONG_PASSWORD),
            (Some("old word"), 53, OUT_OF_RANGE),
            (Some("old word"), 39, NOT_TAKEN),
        ] {
            let stale = Asked {
                stale: Some(why),
                ..Default::default()
            };
            let (result, asked) = joined_with("Guests", true, stale, [("Guests", kept), ("Second", None)]);
            assert_eq!(result, Err(said));
            assert_eq!(asked.calls, [format!("activate {HOME}")]);
        }
    }

    #[test]
    fn a_code_with_another_password_leaves_the_one_kept_alone() {
        for (kept, stale) in [(Some("old word"), 7), (Some("old word"), 11), (None, 8)] {
            for fails in [None, Some(7)] {
                let asked = Asked {
                    stale: Some(stale),
                    fails,
                    ..Default::default()
                };
                let (result, asked) = joined_with("Guests", true, asked, [("Guests", kept), ("Second", None)]);
                assert_eq!(result, fails.map_or(Ok(()), |_| Err(WRONG_PASSWORD)));
                let end = if fails.is_none() { "save" } else { "delete" };
                assert_eq!(
                    asked.calls,
                    [format!("activate {HOME}"), format!("add at {POINT} in memory"), end.into()]
                );
                let psk = &asked.made["802-11-wireless-security"]["psk"];
                assert_eq!(String::try_from(psk.clone()).unwrap(), "long word");
            }
        }
    }

    #[test]
    fn of_two_networks_of_a_name_the_one_with_the_password_is_joined() {
        let kept = [("Guests", Some("old word")), ("Guests", Some("long word"))];
        let (result, asked) = joined_with("Guests", true, Asked::default(), kept);
        assert_eq!(result, Ok(()));
        assert_eq!(asked.calls, [format!("activate {SECOND}")]);
    }

    #[test]
    fn a_new_network_is_not_kept_for_another_one_that_was_joined() {
        let away = Asked {
            away: true,
            ..Default::default()
        };
        let (result, asked) = joined_with("Guests", true, away, [("Home", None), ("Second", None)]);
        assert_eq!(result, Err(ELSEWHERE));
        assert_eq!(asked.calls.last().unwrap(), "delete");
    }

    #[test]
    fn a_join_goes_on_without_its_window() {
        // Nothing to wait for.
        finish();
        let done = Arc::new(Mutex::new(false));
        let ended = done.clone();
        drop(alone(async move {
            async_io::Timer::after(Duration::from_millis(300)).await;
            *ended.lock().unwrap() = true;
            Ok(())
        }));
        finish();
        assert!(*done.lock().unwrap());
        assert_eq!(block_on(alone(async { Err(OFF) }).recv()), Ok(Err(OFF)));
    }

    #[test]
    fn nothing_is_made_where_there_is_nothing_to_join() {
        for (name, on, why) in [("Guests", false, OFF), ("Elsewhere", true, OUT_OF_RANGE)] {
            let (result, asked) = joined(name, "Home", on, None);
            assert_eq!(result, Err(why));
            assert!(asked.calls.is_empty());
        }
    }

    #[test]
    fn a_network_that_asks_for_something_else_is_another_one() {
        assert_eq!(asks(0, 0), Key::Open);
        assert_eq!(asks(PRIVACY, KEY_PSK | KEY_SAE), Key::Psk);
        assert_eq!(asks(PRIVACY, KEY_8021X), Key::Other);
        assert_eq!(asks(PRIVACY, 0), Key::Other);
        assert_eq!(agreed(Key::Psk, Key::Sae), Some(Key::Sae));
        assert_eq!(agreed(Key::Open, Key::Owe), Some(Key::Owe));
        for (said, there) in [
            (Key::Psk, Key::Open),
            (Key::Psk, Key::Other),
            (Key::Open, Key::Psk),
        ] {
            assert_eq!(agreed(said, there), None);
        }
    }

    #[test]
    fn the_private_address_is_as_settings_keeps_it() {
        assert!(private_in(br#"{"wifi.privateAddress":true}"#));
        for other in [&br#"{"wifi.privateAddress":false}"#[..], b"{}", b"", b"[1]"] {
            assert!(!private_in(other));
        }
    }

    #[test]
    fn every_refusal_has_its_words() {
        denial_look::words::in_german(
            "wifi::tests::every_refusal_has_its_words",
            crate::words::GERMAN,
            crate::words::GERMAN_ONE,
            || {
                for Refused(why) in [
                    NO_MANAGER, OFF, OUT_OF_RANGE, OTHERWISE, WRONG_PASSWORD, NOT_ALLOWED, SILENT, NOT_LET_IN,
                    ELSEWHERE, NOT_TAKEN,
                ] {
                    assert_ne!(denial_look::words::tr(why), why);
                }
            },
        );
    }
}
