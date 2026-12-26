//! Wi-Fi through NetworkManager's D-Bus API. One `GetManagedObjects` holds
//! the device, the access points, the active connection and its addresses;
//! each saved Wi-Fi connection adds a `GetSettings`. The phone's session is
//! allowed every Wi-Fi action by NetworkManager's polkit rules, so nothing
//! here asks for a password.

use std::collections::HashMap;
use std::time::Duration;

use futures_lite::{FutureExt, StreamExt};
use serde::Serialize;
use serde::de::DeserializeOwned;
use zbus::zvariant::{DynamicType, ObjectPath, OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, MatchRule, MessageStream};

use super::eap::{self, Authority, Cert, Eap, EapSecrets, Inner, Method};
use super::{
    Address, Connectivity, Current, Device, Failure, Metered, Network, Phase, Saved, Security,
    State, strongest,
};
use crate::hotspot;
use crate::props::{self, Objects, Props, get, owned, path};

const SERVICE: &str = "org.freedesktop.NetworkManager";
const ROOT: &str = "/org/freedesktop/NetworkManager";
const MANAGER: &str = "org.freedesktop.NetworkManager";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const ACCESS_POINT: &str = "org.freedesktop.NetworkManager.AccessPoint";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const IP4: &str = "org.freedesktop.NetworkManager.IP4Config";
const IP6: &str = "org.freedesktop.NetworkManager.IP6Config";
const CONNECTION: &str = "org.freedesktop.NetworkManager.Settings.Connection";
const PROFILES: &str = "org.freedesktop.NetworkManager.Settings";
const PROFILES_PATH: &str = "/org/freedesktop/NetworkManager/Settings";

/// Where a Wi-Fi connection keeps the hardware address its network sees, and
/// the word for one made up from the connection, the same every time.
const ADDRESS: &str = "assigned-mac-address";
const PRIVATE: &str = "stable";

/// NMDeviceWifiCapabilities bits: the hardware can be an access point, and
/// has 5 GHz.
const CAN_HOST: u32 = 0x40;
const HAS_5_GHZ: u32 = 0x400;

/// A connection's settings, by setting, then by property.
type Settings = HashMap<String, HashMap<String, OwnedValue>>;

/// NMDeviceState values.
mod device_state {
    pub const DISCONNECTED: u32 = 30;
    pub const PREPARE: u32 = 40;
    pub const NEED_AUTH: u32 = 60;
    pub const IP_CONFIG: u32 = 70;
    pub const SECONDARIES: u32 = 90;
    pub const ACTIVATED: u32 = 100;
    pub const DEACTIVATING: u32 = 110;
    pub const FAILED: u32 = 120;
}

/// NMDeviceStateReason values that say why joining failed.
mod reason {
    pub const IP_CONFIG_UNAVAILABLE: u32 = 5;
    pub const NO_SECRETS: u32 = 7;
    pub const SUPPLICANT_DISCONNECT: u32 = 8;
    pub const SUPPLICANT_CONFIG_FAILED: u32 = 9;
    pub const SUPPLICANT_FAILED: u32 = 10;
    pub const SUPPLICANT_TIMEOUT: u32 = 11;
    pub const SHARED_START_FAILED: u32 = 18;
    pub const SHARED_FAILED: u32 = 19;
    pub const SSID_NOT_FOUND: u32 = 53;
}

/// NM80211ApFlags and NM80211ApSecurityFlags bits.
const AP_PRIVACY: u32 = 0x1;
const KEY_PSK: u32 = 0x100;
const KEY_8021X: u32 = 0x200;
const KEY_SAE: u32 = 0x400;
const KEY_OWE: u32 = 0x800;
const KEY_EAP_SUITE_B: u32 = 0x2000;

/// Joining gives up after this long without NetworkManager saying how it
/// went; it says within about half a minute.
const JOIN_LIMIT: Duration = Duration::from_secs(45);
/// How long Wi-Fi may take to come up before a hotspot starts on it.
const RADIO_LIMIT: Duration = Duration::from_secs(15);

#[derive(Clone)]
pub struct Nm {
    bus: Connection,
    /// What a network sees that has no address set, read once: a change
    /// takes NetworkManager's own restart.
    default_address: Option<Address>,
    /// Networks saved from now on see a private address.
    pub(super) private: bool,
}

impl Nm {
    pub fn new(bus: Connection) -> Self {
        Self {
            bus,
            default_address: super::defaults::address(),
            private: false,
        }
    }

    async fn call<B, R>(
        &self,
        path: &str,
        interface: &str,
        method: &str,
        body: &B,
    ) -> zbus::Result<R>
    where
        B: Serialize + DynamicType,
        R: DeserializeOwned + zbus::zvariant::Type,
    {
        let reply = self
            .bus
            .call_method(Some(SERVICE), path, Some(interface), method, body)
            .await?;
        reply.body().deserialize()
    }

    async fn set_property(
        &self,
        path: &str,
        interface: &str,
        name: &str,
        value: Value<'_>,
    ) -> zbus::Result<()> {
        self.call(
            path,
            "org.freedesktop.DBus.Properties",
            "Set",
            &(interface, name, value),
        )
        .await
    }

    pub async fn read(&self) -> zbus::Result<State> {
        let objects = props::objects(&self.bus, SERVICE, "/org/freedesktop").await?;
        let manager = objects.get(ROOT).and_then(|object| object.get(MANAGER));
        let mut saved = Vec::new();
        // The phone's own networks, the hotspot among them: none to join.
        let mut own = Vec::new();
        let mut hotspot = hotspot::State::default();
        for (path, interfaces) in &objects {
            if !interfaces.contains_key(CONNECTION) {
                continue;
            }
            // A connection removed since the list was read is simply left out.
            if let Ok(settings) = self
                .call::<_, Settings>(path, CONNECTION, "GetSettings", &())
                .await
            {
                if hosts(&settings) {
                    own.push(path.clone());
                    hotspot.saved = hotspot.saved.or(own_hotspot(path, &settings));
                } else {
                    saved.extend(saved_network(path, &settings));
                }
            }
        }
        // The first Wi-Fi interface; a phone has one.
        let device = objects
            .iter()
            .find(|(_, interfaces)| interfaces.contains_key(WIRELESS));
        let mut state = State {
            enabled: get(manager, "WirelessEnabled").unwrap_or(false),
            blocked: !get(manager, "WirelessHardwareEnabled").unwrap_or(true),
            default_address: self.default_address,
            saved,
            ..Default::default()
        };
        let Some((device_path, interfaces)) = device else {
            return Ok(state);
        };
        let (device, wireless) = (interfaces.get(DEVICE), interfaces.get(WIRELESS));
        state.device = Some(Device {
            path: device_path.clone(),
            address: get(wireless, "HwAddress").unwrap_or_default(),
        });
        let active = path(device, "ActiveConnection");
        let profile = active
            .as_ref()
            .and_then(|active| objects.get(active)?.get(ACTIVE))
            .and_then(|active| path(Some(active), "Connection"));
        state.hosting = profile.is_some_and(|profile| own.contains(&profile));
        let capabilities: u32 = get(wireless, "WirelessCapabilities").unwrap_or(0);
        if capabilities & CAN_HOST != 0 {
            hotspot.five = capabilities & HAS_5_GHZ != 0;
            hotspot.interface = get(device, "Interface").unwrap_or_default();
            (hotspot.active, hotspot.phase) = running(&objects, hotspot::UUID).unzip();
            state.hotspot = Some(hotspot);
        }
        // While it is an access point itself the device joins none, and the
        // one network it lists is its own.
        if state.hosting {
            return Ok(state);
        }
        if state.enabled {
            state.networks = strongest(objects.iter().filter_map(|(path, interfaces)| {
                access_point(path, interfaces.get(ACCESS_POINT)?)
            }));
        }
        state.current = current(&objects, device, wireless, &state.saved);
        let primary = path(manager, "PrimaryConnection");
        let global = (primary.is_some() && primary == active)
            .then(|| get::<u32>(manager, "Connectivity"))
            .flatten();
        state.connectivity = connectivity(
            get(device, "State").unwrap_or_default(),
            [
                get(device, "Ip4Connectivity"),
                get(device, "Ip6Connectivity"),
                global,
            ],
        );
        // The portal answers NetworkManager's plain HTTP check address with
        // its own page, so that address leads to the sign-in form.
        if state.connectivity == Connectivity::CaptivePortal {
            state.sign_in = get::<String>(manager, "ConnectivityCheckUri")
                .filter(|address| !address.is_empty());
        }
        Ok(state)
    }

    pub async fn set_enabled(&self, on: bool) -> zbus::Result<()> {
        self.set_property(ROOT, MANAGER, "WirelessEnabled", Value::from(on))
            .await
    }

    pub async fn scan(&self, device: &Device) -> zbus::Result<()> {
        let options: HashMap<&str, Value> = HashMap::new();
        self.call(&device.path, WIRELESS, "RequestScan", &(options,))
            .await
    }

    pub async fn connect(
        &self,
        device: &Device,
        network: &Network,
        password: Option<String>,
    ) -> Result<(), Failure> {
        let states = self.device_states(device).await.map_err(failed)?;
        match &network.saved {
            Some(id) => {
                if let Some(password) = password {
                    let security = network.security;
                    self.change(id, |settings| set_password(settings, security, password))
                        .await
                        .map_err(failed)?;
                }
                self.activate(id, device, &network.path)
                    .await
                    .map_err(failed)?;
                outcome(states, network.security).await
            }
            None => {
                let mut settings = new_connection(
                    &network.name,
                    &network.ssid,
                    network.security,
                    password,
                    false,
                );
                if self.private {
                    make_private(settings.entry("802-11-wireless").or_default());
                }
                self.add_and_join(settings, device, &network.path, network.security, states)
                    .await
            }
        }
    }

    /// Saves a new 802.1X network and joins it; one that does not join is
    /// deleted again. `network` is the network in range, None for one that
    /// is not seen: hidden, or out of range.
    pub async fn join_enterprise(
        &self,
        device: &Device,
        network: Option<&Network>,
        ssid: &[u8],
        hidden: bool,
        eap: &Eap,
        secrets: EapSecrets,
    ) -> Result<(), Failure> {
        let states = self.device_states(device).await.map_err(failed)?;
        let mut settings = enterprise_connection(ssid, hidden, eap, secrets);
        if self.private {
            section(&mut settings, "802-11-wireless").insert(ADDRESS.into(), owned(PRIVATE));
        }
        let point = network.map_or("/", |network| network.path.as_str());
        self.add_and_join(settings, device, point, Security::Enterprise, states)
            .await
    }

    /// Changes how saved 802.1X network `id` signs in, and joins it again
    /// at access point `point` ("/" for any) when there is one. A failed
    /// join keeps the change.
    pub async fn edit_enterprise(
        &self,
        id: &str,
        device: &Device,
        point: Option<&str>,
        eap: &Eap,
        secrets: EapSecrets,
    ) -> Result<(), Failure> {
        let states = self.device_states(device).await.map_err(failed)?;
        self.change(id, |settings| apply_enterprise(settings, eap, secrets))
            .await
            .map_err(failed)?;
        let Some(point) = point else {
            return Ok(());
        };
        self.activate(id, device, point).await.map_err(failed)?;
        outcome(states, Security::Enterprise).await
    }

    pub async fn connect_hidden(
        &self,
        device: &Device,
        name: &str,
        password: Option<String>,
    ) -> Result<(), Failure> {
        let states = self.device_states(device).await.map_err(failed)?;
        let security = if password.is_some() {
            Security::Personal
        } else {
            Security::Open
        };
        let mut settings = new_connection(name, name.as_bytes(), security, password, true);
        if self.private {
            make_private(settings.entry("802-11-wireless").or_default());
        }
        self.add_and_join(settings, device, "/", security, states)
            .await
    }

    /// Saves a new connection and joins with it; one that does not join is
    /// deleted again, so a wrong password is never kept. An 802.1X one is
    /// kept in memory until it has joined, and only then written to disk,
    /// so a mistyped password never gets there. Nor does it when the user
    /// went on to another network meanwhile.
    async fn add_and_join(
        &self,
        settings: impl Serialize + zbus::zvariant::Type,
        device: &Device,
        point: &str,
        security: Security,
        states: MessageStream,
    ) -> Result<(), Failure> {
        let joined_first = security == Security::Enterprise;
        let persist = if joined_first { "memory" } else { "disk" };
        let options: HashMap<&str, Value> = HashMap::from([("persist", Value::from(persist))]);
        let (connection, active, _): (
            OwnedObjectPath,
            OwnedObjectPath,
            HashMap<String, OwnedValue>,
        ) = self
            .call(
                ROOT,
                MANAGER,
                "AddAndActivateConnection2",
                &(settings, object(&device.path), object(point), options),
            )
            .await
            .map_err(failed)?;
        let joined = match outcome(states, security).await {
            Ok(()) if joined_first && !self.is_on(device, &active).await => {
                Err(Failure::Other("Could not connect"))
            }
            Ok(()) if joined_first => {
                let saved: zbus::Result<()> = self
                    .call(connection.as_str(), CONNECTION, "Save", &())
                    .await;
                saved.map_err(|error| {
                    failed(error);
                    Failure::Other("NetworkManager could not save it")
                })
            }
            joined => joined,
        };
        if joined.is_err() {
            let _ = self.forget(connection.as_str()).await;
        }
        joined
    }

    /// Whether `device` is on `active` and no other connection, as far as
    /// NetworkManager says.
    async fn is_on(&self, device: &Device, active: &OwnedObjectPath) -> bool {
        let now: zbus::Result<OwnedValue> = self
            .call(
                &device.path,
                "org.freedesktop.DBus.Properties",
                "Get",
                &(DEVICE, "ActiveConnection"),
            )
            .await;
        let now = now.ok().and_then(|now| OwnedObjectPath::try_from(now).ok());
        now.is_none_or(|now| now == *active)
    }

    async fn activate(&self, id: &str, device: &Device, point: &str) -> zbus::Result<()> {
        let _: OwnedObjectPath = self
            .call(
                ROOT,
                MANAGER,
                "ActivateConnection",
                &(object(id), object(&device.path), object(point)),
            )
            .await?;
        Ok(())
    }

    /// The device's state changes from now on.
    async fn device_states(&self, device: &Device) -> zbus::Result<MessageStream> {
        let rule = MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender(SERVICE)?
            .path(device.path.as_str())?
            .interface(DEVICE)?
            .member("StateChanged")?
            .build();
        MessageStream::for_match_rule(rule, &self.bus, Some(64)).await
    }

    pub async fn disconnect(&self, device: &Device) -> zbus::Result<()> {
        self.call(&device.path, DEVICE, "Disconnect", &()).await
    }

    /// The hotspot NetworkManager keeps now; None when there is none. What
    /// the page last read can be older.
    pub async fn kept_hotspot(&self) -> zbus::Result<Option<String>> {
        let kept: zbus::Result<OwnedObjectPath> = self
            .call(
                PROFILES_PATH,
                PROFILES,
                "GetConnectionByUuid",
                &(hotspot::UUID,),
            )
            .await;
        match kept {
            Ok(kept) => Ok(Some(kept.to_string())),
            Err(error) if no_such_connection(&error) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Keeps a new hotspot, off; its object.
    pub async fn add_hotspot(&self, setup: &hotspot::Setup) -> zbus::Result<String> {
        let kept: OwnedObjectPath = self
            .call(
                PROFILES_PATH,
                PROFILES,
                "AddConnection",
                &(hotspot_connection(setup),),
            )
            .await?;
        Ok(kept.to_string())
    }

    /// Changes hotspot `id` to `setup`, and leaves what `setup` does not
    /// name as it is.
    pub async fn change_hotspot(&self, id: &str, setup: &hotspot::Setup) -> zbus::Result<()> {
        self.change(id, |settings| apply_hotspot(settings, setup))
            .await
    }

    /// Starts hotspot `id`, switching Wi-Fi on first when it is off. Ends
    /// when guests can join it, or it did not start.
    pub async fn start_hotspot(&self, id: &str, device: &Device) -> Result<(), Failure> {
        let mut states = self.device_states(device).await.map_err(failed)?;
        if !self.radio(device).await.map_err(failed)? {
            self.set_enabled(true).await.map_err(failed)?;
            let ready = async {
                while let Some(Ok(message)) = states.next().await {
                    if let Ok((new, _, _)) = message.body().deserialize::<(u32, u32, u32)>()
                        && new >= device_state::DISCONNECTED
                    {
                        return Ok(());
                    }
                }
                Err(Failure::Other("NetworkManager stopped"))
            };
            ready
                .or(async {
                    async_io::Timer::after(RADIO_LIMIT).await;
                    Err(Failure::Other("Wi-Fi did not come on"))
                })
                .await?;
        }
        self.activate(id, device, "/").await.map_err(failed)?;
        outcome(states, Security::Personal)
            .await
            .map_err(|failure| match failure {
                // What a joining phone would call a wrong password or a
                // missing network says nothing about one's own.
                Failure::Other(why) => Failure::Other(why),
                _ => Failure::Other("Wi-Fi could not start it"),
            })
    }

    /// Whether the Wi-Fi device can take a connection now.
    async fn radio(&self, device: &Device) -> zbus::Result<bool> {
        let state: OwnedValue = self
            .call(
                &device.path,
                "org.freedesktop.DBus.Properties",
                "Get",
                &(DEVICE, "State"),
            )
            .await?;
        Ok(u32::try_from(state).unwrap_or(0) >= device_state::DISCONNECTED)
    }

    /// Stops the hotspot that runs as `active`. NetworkManager then joins a
    /// saved network by itself.
    pub async fn stop_hotspot(&self, active: &str) -> zbus::Result<()> {
        self.call(ROOT, MANAGER, "DeactivateConnection", &(object(active),))
            .await
    }

    /// The password of saved connection `id`; None when NetworkManager keeps
    /// none for it.
    pub async fn password(&self, id: &str) -> zbus::Result<Option<String>> {
        let security = "802-11-wireless-security";
        let secrets: Settings = self
            .call(id, CONNECTION, "GetSecrets", &(security,))
            .await?;
        Ok(get::<String>(secrets.get(security), "psk").filter(|psk| !psk.is_empty()))
    }

    pub async fn forget(&self, id: &str) -> zbus::Result<()> {
        self.call(id, CONNECTION, "Delete", &()).await
    }

    pub async fn set_autoconnect(&self, id: &str, on: bool) -> zbus::Result<()> {
        self.change(id, |settings| {
            section(settings, "connection").insert("autoconnect".into(), owned(on));
        })
        .await
    }

    pub async fn set_metered(&self, id: &str, metered: Metered) -> zbus::Result<()> {
        // NMMetered: unknown, yes, no.
        let value: i32 = match metered {
            Metered::Auto => 0,
            Metered::Yes => 1,
            Metered::No => 2,
        };
        self.change(id, |settings| {
            section(settings, "connection").insert("metered".into(), owned(value));
        })
        .await
    }

    pub async fn set_address(&self, id: &str, address: Address) -> zbus::Result<()> {
        self.change(id, |settings| {
            let wireless = section(settings, "802-11-wireless");
            // The old byte form would win over the string.
            wireless.remove("cloned-mac-address");
            match address {
                Address::Default => wireless.remove(ADDRESS),
                Address::Random => wireless.insert(ADDRESS.into(), owned(PRIVATE)),
                Address::Device => wireless.insert(ADDRESS.into(), owned("permanent")),
            };
        })
        .await
    }

    /// Rewrites saved connection `id` with `edit` made to its settings, its
    /// secrets in them, so none is lost in the rewrite: an update that
    /// carries one secret replaces them all.
    async fn change(&self, id: &str, edit: impl FnOnce(&mut Settings)) -> zbus::Result<()> {
        let mut settings: Settings = self.call(id, CONNECTION, "GetSettings", &()).await?;
        for kept in ["802-11-wireless-security", "802-1x"] {
            if !settings.contains_key(kept) {
                continue;
            }
            let secrets: zbus::Result<Settings> =
                self.call(id, CONNECTION, "GetSecrets", &(kept,)).await;
            // Without the saved sign-in secrets the rewrite would lose or
            // unset them: it stops here.
            let secrets = match secrets {
                Err(error) if kept == "802-1x" => return Err(error),
                secrets => secrets.unwrap_or_default(),
            };
            for (name, values) in secrets {
                section(&mut settings, &name).extend(values);
            }
        }
        edit(&mut settings);
        self.call(id, CONNECTION, "Update", &(settings,)).await
    }
}

/// Settings section `name`, made when missing.
fn section<'a>(settings: &'a mut Settings, name: &str) -> &'a mut HashMap<String, OwnedValue> {
    settings.entry(name.to_owned()).or_default()
}

fn set_password(settings: &mut Settings, security: Security, password: String) {
    let section = section(settings, "802-11-wireless-security");
    match security {
        Security::Wep => {
            section.insert("wep-key0".into(), owned(password));
        }
        _ => {
            section.insert("psk".into(), owned(password));
        }
    }
    section.insert("psk-flags".into(), owned(0u32));
}

fn object(path: &str) -> ObjectPath<'_> {
    ObjectPath::try_from(path).unwrap_or_else(|_| ObjectPath::from_static_str_unchecked("/"))
}

fn failed(error: zbus::Error) -> Failure {
    match &error {
        // NetworkManager names the property it takes for wrong, then says
        // why, sometimes with the value: only the name goes to the log.
        zbus::Error::MethodError(name, said, _) => {
            let property = said
                .as_deref()
                .unwrap_or("")
                .split(':')
                .next()
                .unwrap_or("");
            eprintln!("settings: NetworkManager: {name}: {property}");
        }
        error => eprintln!("settings: NetworkManager: {error}"),
    }
    match error {
        zbus::Error::MethodError(name, ..) if name.as_str().ends_with("PermissionDenied") => {
            Failure::Other("Not allowed to change Wi-Fi")
        }
        zbus::Error::MethodError(name, ..) if refused_settings(name.as_str()) => {
            Failure::Other("NetworkManager rejected these settings")
        }
        _ => Failure::Other("NetworkManager could not join it"),
    }
}

/// NetworkManager's answer for a UUID it keeps nothing under.
fn no_such_connection(error: &zbus::Error) -> bool {
    matches!(error, zbus::Error::MethodError(name, ..)
        if name.as_str().ends_with(".Settings.InvalidConnection"))
}

/// NetworkManager's errors for settings it does not take.
fn refused_settings(name: &str) -> bool {
    [
        "InvalidProperty",
        "InvalidSetting",
        "MissingProperty",
        "MissingSetting",
    ]
    .iter()
    .any(|refusal| name.ends_with(refusal))
}

/// Waits for the device to finish joining: on the network, or failed and
/// why.
async fn outcome(mut states: MessageStream, security: Security) -> Result<(), Failure> {
    let wait = async {
        let mut started = false;
        while let Some(Ok(message)) = states.next().await {
            let Ok((new, _, why)) = message.body().deserialize::<(u32, u32, u32)>() else {
                continue;
            };
            if let Some(joined) = judge(&mut started, new, why, security) {
                return joined;
            }
        }
        Err(Failure::Other("NetworkManager stopped"))
    };
    wait.or(async {
        async_io::Timer::after(JOIN_LIMIT).await;
        Err(Failure::Other("The network did not answer"))
    })
    .await
}

/// What one device state change says about a join, None while it goes on.
/// A device on another network first leaves it (deactivating, then
/// disconnected); the join has started only once the device prepares, so
/// leaving the old network is not taken for the new one failing.
fn judge(
    started: &mut bool,
    new: u32,
    why: u32,
    security: Security,
) -> Option<Result<(), Failure>> {
    *started |= (device_state::PREPARE..=device_state::ACTIVATED).contains(&new);
    match new {
        device_state::ACTIVATED => Some(Ok(())),
        device_state::FAILED => Some(Err(failure(why, security))),
        device_state::DISCONNECTED if *started => Some(Err(failure(why, security))),
        _ => None,
    }
}

fn failure(why: u32, security: Security) -> Failure {
    // 802.1X does not tell a wrong password from a refused certificate:
    // NetworkManager asks for new secrets, has no one to ask and gives up.
    if security == Security::Enterprise {
        match why {
            reason::NO_SECRETS | reason::SUPPLICANT_DISCONNECT | reason::SUPPLICANT_FAILED => {
                return Failure::SignInRejected;
            }
            reason::SUPPLICANT_CONFIG_FAILED => return Failure::SignInSettings,
            reason::SUPPLICANT_TIMEOUT => return Failure::ServerSilent,
            _ => {}
        }
    }
    match why {
        reason::NO_SECRETS | reason::SUPPLICANT_DISCONNECT if security.password() => {
            Failure::WrongPassword
        }
        reason::SUPPLICANT_TIMEOUT => Failure::Other("The network did not answer"),
        reason::SHARED_START_FAILED | reason::SHARED_FAILED => {
            Failure::Other("dnsmasq did not start")
        }
        reason::IP_CONFIG_UNAVAILABLE => Failure::Other("The network gave no address"),
        reason::SSID_NOT_FOUND => Failure::NotInRange,
        _ => Failure::Other("Could not connect"),
    }
}

/// A new connection's settings; NetworkManager fills in the rest from the
/// access point.
fn new_connection(
    name: &str,
    ssid: &[u8],
    security: Security,
    password: Option<String>,
    hidden: bool,
) -> HashMap<&'static str, HashMap<&'static str, Value<'static>>> {
    let mut settings = HashMap::from([
        (
            "connection",
            HashMap::from([
                ("id", Value::from(name.to_owned())),
                ("type", Value::from("802-11-wireless")),
            ]),
        ),
        (
            "802-11-wireless",
            HashMap::from([
                ("ssid", Value::from(ssid.to_vec())),
                ("mode", Value::from("infrastructure")),
                ("hidden", Value::from(hidden)),
            ]),
        ),
    ]);
    // An 802.1X network is made by `enterprise_connection`, never without
    // its sign-in.
    let key = match security {
        Security::Open | Security::Enterprise => None,
        Security::Owe => Some("owe"),
        Security::Wep => Some("none"),
        Security::Personal => Some("wpa-psk"),
        Security::Sae => Some("sae"),
    };
    if let Some(key) = key {
        let mut section = HashMap::from([("key-mgmt", Value::from(key))]);
        if let Some(password) = password {
            if security == Security::Wep {
                // A key of 5 or 13 characters, or 10 or 26 hex digits, is the
                // key itself; anything else a passphrase to make one from.
                let key_type: u32 = if matches!(password.len(), 5 | 10 | 13 | 26) {
                    1
                } else {
                    2
                };
                section.insert("wep-key0", Value::from(password));
                section.insert("wep-key-type", Value::from(key_type));
            } else {
                section.insert("psk", Value::from(password));
            }
        }
        settings.insert("802-11-wireless-security", section);
    }
    settings
}

/// Gives a new connection's Wi-Fi part a private address.
fn make_private(wireless: &mut HashMap<&'static str, Value<'static>>) {
    wireless.insert(ADDRESS, Value::from(PRIVATE));
}

/// A new 802.1X connection's settings; NetworkManager fills in the rest.
/// Its secrets are the system's: no agent would answer for them.
fn enterprise_connection(ssid: &[u8], hidden: bool, eap: &Eap, secrets: EapSecrets) -> Settings {
    let mut settings = Settings::new();
    section(&mut settings, "connection").extend([
        (
            "id".into(),
            owned(String::from_utf8_lossy(ssid).into_owned()),
        ),
        ("type".into(), owned("802-11-wireless")),
    ]);
    section(&mut settings, "802-11-wireless").extend([
        ("ssid".into(), owned(ssid.to_vec())),
        ("mode".into(), owned("infrastructure")),
        ("hidden".into(), owned(hidden)),
    ]);
    apply_enterprise(&mut settings, eap, secrets);
    settings
}

/// Writes `eap` into a connection's settings, new or saved, and `secrets`
/// where typed. Only what the sign-in form handles changes: the keys of
/// another method go, everything else stays.
fn apply_enterprise(settings: &mut Settings, eap: &Eap, secrets: EapSecrets) {
    let Some(method) = eap.method.nm() else {
        return;
    };
    let security = section(settings, "802-11-wireless-security");
    let before = get::<String>(Some(security), "key-mgmt");
    // Dynamic WEP, set up elsewhere, stays what it is.
    if before.as_deref() != Some("ieee8021x") {
        let key = if eap.suite_b {
            "wpa-eap-suite-b-192"
        } else {
            "wpa-eap"
        };
        security.insert("key-mgmt".into(), owned(key));
    }
    if eap.suite_b {
        // NM_SETTING_WIRELESS_SECURITY_PMF_REQUIRED.
        security.insert("pmf".into(), owned(3i32));
    } else if before.as_deref() == Some("wpa-eap-suite-b-192") {
        security.remove("pmf");
    }

    let x = section(settings, "802-1x");
    let put = |x: &mut HashMap<String, OwnedValue>, name: &str, value: OwnedValue| {
        x.insert(name.into(), value);
    };
    let file = |path: &str| owned(eap::file_value(path));
    put(x, "eap", owned(vec![method.to_owned()]));
    put(x, "identity", owned(eap.identity.clone()));
    if eap.method.tunnel() {
        if eap.anonymous.is_empty() {
            x.remove("anonymous-identity");
        } else {
            put(x, "anonymous-identity", owned(eap.anonymous.clone()));
        }
        // wpa_supplicant takes GTC inside TTLS only as an EAP method;
        // MSCHAPv2 goes as one where the profile had it so.
        let as_eap = eap.inner == Inner::Gtc || (eap.inner_eap && eap.inner == Inner::Mschapv2);
        if eap.method == Method::Ttls && as_eap {
            x.remove("phase2-auth");
            put(x, "phase2-autheap", owned(eap.inner.nm()));
        } else {
            x.remove("phase2-autheap");
            put(x, "phase2-auth", owned(eap.inner.nm()));
        }
        if let Some(password) = secrets.password {
            put(x, "password", owned(password));
            put(x, "password-flags", owned(0u32));
        } else if !x.contains_key("password-flags") {
            put(x, "password-flags", owned(0u32));
        }
        for gone in [
            "client-cert",
            "private-key",
            "private-key-password",
            "private-key-password-flags",
        ] {
            x.remove(gone);
        }
    } else {
        for gone in [
            "anonymous-identity",
            "phase2-auth",
            "phase2-autheap",
            "password",
            "password-flags",
        ] {
            x.remove(gone);
        }
        for (name, cert) in [("client-cert", &eap.certificate), ("private-key", &eap.key)] {
            match cert {
                Some(Cert::Path(path)) => put(x, name, file(path)),
                Some(Cert::Embedded) => {}
                None => {
                    x.remove(name);
                }
            }
        }
        if let Some(password) = secrets.key_password {
            put(x, "private-key-password", owned(password));
            put(x, "private-key-password-flags", owned(0u32));
        } else if !x.contains_key("private-key-password") {
            // NM_SETTING_SECRET_FLAG_NOT_REQUIRED: a key without a password.
            // One an agent kept would be asked for, and no agent answers.
            put(x, "private-key-password-flags", owned(4u32));
        }
    }
    // A folder of certificates is trusted beside the file: it goes, so the
    // check is the one the form shows.
    match &eap.authority {
        Authority::System => {
            x.remove("ca-path");
            put(x, "ca-cert", file(eap::SYSTEM_CERTIFICATES));
            put(x, "system-ca-certs", owned(false));
        }
        Authority::File(path) => {
            x.remove("ca-path");
            put(x, "ca-cert", file(path));
            put(x, "system-ca-certs", owned(false));
        }
        Authority::Embedded => {}
        Authority::Unchecked => {
            for gone in [
                "ca-cert",
                "ca-path",
                "domain-suffix-match",
                "domain-match",
                "subject-match",
                "altsubject-matches",
            ] {
                x.remove(gone);
            }
            put(x, "system-ca-certs", owned(false));
        }
    }
    if eap.authority != Authority::Unchecked {
        if eap.domain.is_empty() {
            x.remove("domain-suffix-match");
        } else {
            put(x, "domain-suffix-match", owned(eap.domain.clone()));
        }
    }
}

/// How a saved 802.1X connection signs in, from the settings NetworkManager
/// gives without secrets.
fn read_eap(settings: &Settings) -> Eap {
    let x = settings.get("802-1x");
    let text = |name: &str| get::<String>(x, name).filter(|text| !text.is_empty());
    let methods: Vec<String> = get(x, "eap").unwrap_or_default();
    let mut method = methods
        .first()
        .map_or(Method::Other, |method| Method::of_nm(method));
    let inner = match (text("phase2-autheap"), text("phase2-auth")) {
        (Some(inner), _) | (None, Some(inner)) => Inner::of_nm(&inner),
        (None, None) => Some(Inner::Mschapv2),
    };
    let inner = match inner {
        Some(inner) if !method.tunnel() || method.inners().contains(&inner) => inner,
        // A second phase the form does not offer: shown, not changed.
        _ => {
            method = Method::Other;
            Inner::Mschapv2
        }
    };
    let ca: Option<Vec<u8>> = get::<Vec<u8>>(x, "ca-cert").filter(|ca| !ca.is_empty());
    let folder = text("ca-path");
    // What the server is checked against, as wide as it is: the system's
    // certificates, beside a file or not, count as them.
    let authority = match (ca.as_deref().map(eap::path_of), folder) {
        _ if get(x, "system-ca-certs").unwrap_or(false) => Authority::System,
        (_, Some(folder)) if eap::system_store(&folder) => Authority::System,
        (Some(Some(path)), None) if path == eap::SYSTEM_CERTIFICATES => Authority::System,
        (Some(Some(path)), None) => Authority::File(path),
        (Some(_), _) | (None, Some(_)) => Authority::Embedded,
        (None, None) => Authority::Unchecked,
    };
    let cert = |name: &str| {
        get::<Vec<u8>>(x, name)
            .filter(|value| !value.is_empty())
            .map(|value| eap::path_of(&value).map_or(Cert::Embedded, Cert::Path))
    };
    let key_mgmt = get::<String>(settings.get("802-11-wireless-security"), "key-mgmt");
    // Flags 0: NetworkManager keeps the secret; 1 and 2 leave it to an
    // agent or nobody, 4 says there is none.
    let kept = |flags: &str| get::<u32>(x, flags).unwrap_or(0) == 0;
    Eap {
        method,
        inner,
        authority,
        domain: text("domain-suffix-match").unwrap_or_default(),
        identity: text("identity").unwrap_or_default(),
        anonymous: text("anonymous-identity").unwrap_or_default(),
        certificate: cert("client-cert"),
        key: cert("private-key"),
        inner_eap: method == Method::Ttls
            && text("phase2-autheap").as_deref() == Some(Inner::Mschapv2.nm()),
        password_kept: method.tunnel() && kept("password-flags"),
        key_locked: method == Method::Tls && kept("private-key-password-flags"),
        suite_b: key_mgmt.as_deref() == Some("wpa-eap-suite-b-192"),
    }
}

/// A new hotspot's settings. It never starts by itself, and its password is
/// the system's: no agent would answer for it.
fn hotspot_connection(setup: &hotspot::Setup) -> Settings {
    let mut settings = Settings::new();
    section(&mut settings, "connection").extend([
        ("id".into(), owned("Hotspot")),
        ("uuid".into(), owned(hotspot::UUID)),
        ("type".into(), owned("802-11-wireless")),
        ("autoconnect".into(), owned(false)),
    ]);
    section(&mut settings, "802-11-wireless").insert("mode".into(), owned("ap"));
    section(&mut settings, "802-11-wireless-security").extend([
        ("key-mgmt".into(), owned("wpa-psk")),
        ("proto".into(), owned(vec!["rsn".to_owned()])),
        ("pairwise".into(), owned(vec!["ccmp".to_owned()])),
        ("group".into(), owned(vec!["ccmp".to_owned()])),
        ("psk-flags".into(), owned(0u32)),
    ]);
    section(&mut settings, "ipv4").insert("method".into(), owned("shared"));
    section(&mut settings, "ipv6").insert("method".into(), owned("ignore"));
    apply_hotspot(&mut settings, setup);
    settings
}

/// Writes what the page sets into a hotspot's settings, new or kept.
fn apply_hotspot(settings: &mut Settings, setup: &hotspot::Setup) {
    let wireless = section(settings, "802-11-wireless");
    wireless.insert("ssid".into(), owned(setup.name.as_bytes().to_vec()));
    if get::<String>(Some(wireless), "band").as_deref() != Some(setup.band.nm()) {
        wireless.insert("band".into(), owned(setup.band.nm()));
        // A channel is of one band.
        wireless.remove("channel");
    }
    section(settings, "802-11-wireless-security")
        .insert("psk".into(), owned(setup.password.clone()));
}

/// Whether a saved connection is a network of the phone's own: an access
/// point.
fn hosts(settings: &Settings) -> bool {
    get::<String>(settings.get("802-11-wireless"), "mode").as_deref() == Some("ap")
}

/// The hotspot, when the access point saved as `path` is it.
fn own_hotspot(path: &str, settings: &Settings) -> Option<hotspot::Saved> {
    let uuid: String = get(settings.get("connection"), "uuid")?;
    let wireless = settings.get("802-11-wireless");
    (uuid == hotspot::UUID).then(|| hotspot::Saved {
        id: path.to_owned(),
        ssid: get(wireless, "ssid").unwrap_or_default(),
        band: hotspot::Band::of_nm(get::<String>(wireless, "band").as_deref()),
    })
}

/// Connection `uuid` where it runs, starts or stops: its object, and how far
/// it is.
fn running(objects: &Objects, uuid: &str) -> Option<(String, hotspot::Phase)> {
    objects.iter().find_map(|(path, interfaces)| {
        let active = interfaces.get(ACTIVE);
        let named: String = get(active, "Uuid")?;
        let phase = hotspot::Phase::of_nm(get(active, "State")?)?;
        (named == uuid).then(|| (path.clone(), phase))
    })
}

/// What a saved connection is, when it is a Wi-Fi one.
fn saved_network(path: &str, settings: &Settings) -> Option<Saved> {
    let connection = settings.get("connection");
    if get::<String>(connection, "type").as_deref() != Some("802-11-wireless") {
        return None;
    }
    let wireless = settings.get("802-11-wireless");
    let ssid: Vec<u8> = get(wireless, "ssid").unwrap_or_default();
    let security = match settings.get("802-11-wireless-security") {
        None => Security::Open,
        Some(section) => match get::<String>(Some(section), "key-mgmt").as_deref() {
            Some("wpa-psk") => Security::Personal,
            Some("sae") => Security::Sae,
            Some("owe") => Security::Owe,
            Some("none") => Security::Wep,
            _ => Security::Enterprise,
        },
    };
    let metered = match get::<i32>(connection, "metered") {
        Some(1) => Metered::Yes,
        Some(2) => Metered::No,
        _ => Metered::Auto,
    };
    let address = match get::<String>(wireless, ADDRESS).as_deref() {
        Some("stable" | "random" | "stable-ssid") => Address::Random,
        Some("permanent") => Address::Device,
        _ => Address::Default,
    };
    Some(Saved {
        id: path.to_owned(),
        name: get(connection, "id").unwrap_or_else(|| String::from_utf8_lossy(&ssid).into_owned()),
        ssid,
        security,
        autoconnect: get(connection, "autoconnect").unwrap_or(true),
        hidden: get(wireless, "hidden").unwrap_or(false),
        metered: Some(metered),
        address: Some(address),
        eap: (security == Security::Enterprise).then(|| read_eap(settings)),
    })
}

fn access_point(path: &str, point: &Props) -> Option<Network> {
    let point = Some(point);
    let ssid: Vec<u8> = get(point, "Ssid")?;
    let keys =
        get::<u32>(point, "WpaFlags").unwrap_or(0) | get::<u32>(point, "RsnFlags").unwrap_or(0);
    Some(Network {
        name: String::from_utf8_lossy(&ssid).into_owned(),
        ssid,
        security: point_security(point),
        suite_b_only: keys & KEY_EAP_SUITE_B != 0 && keys & KEY_8021X == 0,
        strength: get(point, "Strength").unwrap_or(0),
        saved: None,
        path: path.to_owned(),
    })
}

fn point_security(point: Option<&Props>) -> Security {
    let flags: u32 = get(point, "Flags").unwrap_or(0);
    let keys =
        get::<u32>(point, "WpaFlags").unwrap_or(0) | get::<u32>(point, "RsnFlags").unwrap_or(0);
    if keys & (KEY_8021X | KEY_EAP_SUITE_B) != 0 {
        Security::Enterprise
    } else if keys & KEY_PSK != 0 {
        Security::Personal
    } else if keys & KEY_SAE != 0 {
        Security::Sae
    } else if keys & KEY_OWE != 0 {
        Security::Owe
    } else if flags & AP_PRIVACY != 0 {
        Security::Wep
    } else {
        Security::Open
    }
}

/// The network the device is on or joining, with its addresses.
fn connectivity(state: u32, checks: [Option<u32>; 3]) -> Connectivity {
    match state {
        device_state::PREPARE..=device_state::SECONDARIES => Connectivity::Connecting,
        device_state::ACTIVATED if checks.contains(&Some(4)) => Connectivity::Online,
        device_state::ACTIVATED if checks.contains(&Some(2)) => Connectivity::CaptivePortal,
        device_state::ACTIVATED if checks.contains(&Some(3)) => Connectivity::Limited,
        device_state::ACTIVATED => Connectivity::Local,
        _ => Connectivity::Disconnected,
    }
}

fn current(
    objects: &Objects,
    device: Option<&Props>,
    wireless: Option<&Props>,
    saved: &[Saved],
) -> Option<Current> {
    let state: u32 = get(device, "State").unwrap_or(0);
    let phase = match state {
        device_state::PREPARE..device_state::NEED_AUTH => Phase::Connecting,
        device_state::NEED_AUTH..device_state::IP_CONFIG => Phase::Authenticating,
        device_state::IP_CONFIG..device_state::ACTIVATED => Phase::Addressing,
        device_state::ACTIVATED => Phase::Connected,
        _ => return None,
    };
    let lookup = |path: Option<String>, interface: &str| {
        path.and_then(|path| objects.get(&path))
            .and_then(|object| object.get(interface))
    };
    let active = lookup(path(device, "ActiveConnection"), ACTIVE);
    let id = path(active, "Connection");
    let known = id
        .as_deref()
        .and_then(|id| saved.iter().find(|saved| saved.id == id));
    let point = lookup(path(wireless, "ActiveAccessPoint"), ACCESS_POINT);
    let ssid = known
        .map(|saved| saved.ssid.clone())
        .or_else(|| get(point, "Ssid"))
        .unwrap_or_default();
    let mut current = Current {
        name: known
            .map(|saved| saved.name.clone())
            .unwrap_or_else(|| String::from_utf8_lossy(&ssid).into_owned()),
        ssid,
        saved: known.map(|saved| saved.id.clone()),
        phase: Some(phase),
        security: point
            .map(|point| point_security(Some(point)))
            .or(known.map(|saved| saved.security)),
        strength: get(point, "Strength"),
        frequency: get(point, "Frequency"),
        bitrate: get::<u32>(wireless, "Bitrate").map(|kbits| kbits / 1000),
        ..Default::default()
    };
    if phase == Phase::Connected {
        let ip4 = lookup(path(device, "Ip4Config"), IP4);
        current.ipv4 = addresses(ip4).into_iter().next();
        current.gateway = get::<String>(ip4, "Gateway").filter(|gateway| !gateway.is_empty());
        current.dns = get::<Vec<HashMap<String, OwnedValue>>>(ip4, "NameserverData")
            .unwrap_or_default()
            .iter()
            .filter_map(|server| get(Some(server), "address"))
            .collect();
        current.ipv6 = addresses(lookup(path(device, "Ip6Config"), IP6));
    }
    Some(current)
}

/// An IP config's addresses, as address/prefix.
fn addresses(config: Option<&Props>) -> Vec<String> {
    get::<Vec<HashMap<String, OwnedValue>>>(config, "AddressData")
        .unwrap_or_default()
        .iter()
        .filter_map(|data| {
            let address: String = get(Some(data), "address")?;
            let prefix: u32 = get(Some(data), "prefix")?;
            Some(format!("{address}/{prefix}"))
        })
        .collect()
}

#[cfg(test)]
mod connectivity_tests {
    use super::*;

    /// The outcome of a join, given the device states that follow its call.
    fn joined(states: &[(u32, u32)]) -> Option<Result<(), Failure>> {
        let mut started = false;
        states
            .iter()
            .find_map(|&(new, why)| judge(&mut started, new, why, Security::Personal))
    }

    #[test]
    fn leaving_another_network_is_not_a_failed_join() {
        use device_state::*;
        // NM_DEVICE_STATE_REASON_NEW_ACTIVATION
        let new_activation = 60;
        assert_eq!(
            joined(&[
                (DEACTIVATING, new_activation),
                (DISCONNECTED, new_activation),
                (PREPARE, 0),
                (NEED_AUTH, 0),
                (IP_CONFIG, 0),
                (ACTIVATED, 0),
            ]),
            Some(Ok(()))
        );
        assert_eq!(
            joined(&[
                (DEACTIVATING, new_activation),
                (DISCONNECTED, new_activation),
                (PREPARE, 0),
                (NEED_AUTH, 0),
                (FAILED, reason::NO_SECRETS),
            ]),
            Some(Err(Failure::WrongPassword))
        );
        assert_eq!(
            joined(&[(PREPARE, 0), (DISCONNECTED, reason::SSID_NOT_FOUND)]),
            Some(Err(Failure::NotInRange))
        );
        assert_eq!(joined(&[(DEACTIVATING, 0), (DISCONNECTED, 0)]), None);
    }

    #[test]
    fn connectivity_checks_only_describe_an_activated_wifi_device() {
        assert_eq!(
            connectivity(device_state::IP_CONFIG, [Some(4), None, None]),
            Connectivity::Connecting
        );
        assert_eq!(
            connectivity(device_state::DISCONNECTED, [Some(4), None, None]),
            Connectivity::Disconnected
        );
        assert_eq!(
            connectivity(device_state::ACTIVATED, [Some(2), Some(3), None]),
            Connectivity::CaptivePortal
        );
        assert_eq!(
            connectivity(device_state::ACTIVATED, [None, Some(3), None]),
            Connectivity::Limited
        );
        assert_eq!(
            connectivity(device_state::ACTIVATED, [Some(2), Some(4), None]),
            Connectivity::Online
        );
        assert_eq!(
            connectivity(device_state::ACTIVATED, [None, None, None]),
            Connectivity::Local
        );
    }
}

#[cfg(test)]
mod hotspot_tests {
    use super::*;
    use crate::hotspot::{Band, Phase as Hosting, Setup, UUID};

    fn setup() -> Setup {
        Setup {
            name: "Mein Handy".into(),
            password: "abcd-efgh-jkmn".into(),
            band: Band::Two,
        }
    }

    fn text(settings: &Settings, name: &str, key: &str) -> Option<String> {
        get(settings.get(name), key)
    }

    #[test]
    fn a_new_hotspot_is_what_the_shells_tile_looks_for() {
        let made = hotspot_connection(&setup());
        assert_eq!(text(&made, "connection", "uuid").as_deref(), Some(UUID));
        assert_eq!(
            get(made.get("connection"), "autoconnect"),
            Some(false),
            "it never starts by itself"
        );
        assert!(!made["connection"].contains_key("permissions"));
        assert_eq!(
            text(&made, "802-11-wireless", "mode").as_deref(),
            Some("ap")
        );
        assert_eq!(
            text(&made, "802-11-wireless", "band").as_deref(),
            Some("bg")
        );
        assert_eq!(
            get::<Vec<u8>>(made.get("802-11-wireless"), "ssid").as_deref(),
            Some("Mein Handy".as_bytes())
        );
        let security = "802-11-wireless-security";
        assert_eq!(
            text(&made, security, "key-mgmt").as_deref(),
            Some("wpa-psk")
        );
        for (key, value) in [("proto", "rsn"), ("pairwise", "ccmp"), ("group", "ccmp")] {
            assert_eq!(
                get::<Vec<String>>(made.get(security), key),
                Some(vec![value.to_owned()])
            );
        }
        assert_eq!(
            text(&made, security, "psk").as_deref(),
            Some("abcd-efgh-jkmn")
        );
        assert_eq!(get::<u32>(made.get(security), "psk-flags"), Some(0));
        assert_eq!(text(&made, "ipv4", "method").as_deref(), Some("shared"));
        assert_eq!(text(&made, "ipv6", "method").as_deref(), Some("ignore"));
    }

    #[test]
    fn it_is_known_by_its_uuid_and_never_a_network_to_join() {
        let mut made = hotspot_connection(&setup());
        assert!(hosts(&made));
        let saved = own_hotspot("/1", &made).unwrap();
        assert_eq!(
            (saved.name().as_str(), saved.band),
            ("Mein Handy", Band::Two)
        );
        // Another access point, made by hand, is none to join either.
        section(&mut made, "connection").insert("uuid".into(), owned("something-else"));
        assert!(hosts(&made));
        assert_eq!(own_hotspot("/1", &made), None);
        section(&mut made, "802-11-wireless").insert("mode".into(), owned("infrastructure"));
        assert!(!hosts(&made));
    }

    #[test]
    fn a_change_leaves_the_rest_and_drops_the_other_bands_channel() {
        let mut kept = hotspot_connection(&setup());
        section(&mut kept, "802-11-wireless").insert("channel".into(), owned(6u32));
        section(&mut kept, "802-11-wireless-security").insert("key-mgmt".into(), owned("sae"));
        let mut changed = Setup {
            name: "Neu".into(),
            ..setup()
        };
        apply_hotspot(&mut kept, &changed);
        assert_eq!(get(kept.get("802-11-wireless"), "channel"), Some(6u32));
        assert_eq!(
            text(&kept, "802-11-wireless-security", "key-mgmt").as_deref(),
            Some("sae")
        );
        changed.band = Band::Five;
        apply_hotspot(&mut kept, &changed);
        assert!(!kept["802-11-wireless"].contains_key("channel"));
        assert_eq!(text(&kept, "802-11-wireless", "band").as_deref(), Some("a"));
    }

    #[test]
    fn how_far_it_is_comes_from_its_active_connection() {
        let active = |uuid: &str, state: u32| {
            let props = Props::from([
                ("Uuid".to_owned(), owned(uuid)),
                ("State".to_owned(), owned(state)),
            ]);
            Objects::from([(
                "/active/1".to_owned(),
                HashMap::from([(ACTIVE.to_owned(), props)]),
            )])
        };
        for (state, phase) in [
            (1, Some(Hosting::Starting)),
            (2, Some(Hosting::On)),
            (3, Some(Hosting::Stopping)),
            (4, None),
        ] {
            assert_eq!(
                running(&active(UUID, state), UUID).map(|(_, phase)| phase),
                phase
            );
        }
        assert_eq!(running(&active("other", 2), UUID), None);
        assert_eq!(running(&Objects::new(), UUID), None);
    }
}

#[cfg(test)]
mod enterprise_tests {
    use std::os::unix::net::UnixStream;
    use std::sync::{Arc, Mutex};

    use futures_lite::future::{block_on, zip};
    use zbus::object_server::SignalEmitter;

    use super::*;

    const RADIO: &str = "/org/freedesktop/NetworkManager/Devices/1";
    const PROFILE: &str = "/org/freedesktop/NetworkManager/Settings/1";

    /// What a made-up NetworkManager was asked.
    type Asked = Arc<Mutex<Vec<String>>>;

    struct Manager(Asked);

    #[zbus::interface(name = "org.freedesktop.NetworkManager")]
    impl Manager {
        async fn add_and_activate_connection2(
            &self,
            _settings: Settings,
            _device: OwnedObjectPath,
            _point: OwnedObjectPath,
            options: HashMap<String, OwnedValue>,
        ) -> (
            OwnedObjectPath,
            OwnedObjectPath,
            HashMap<String, OwnedValue>,
        ) {
            let persist: String = get(Some(&options), "persist").unwrap();
            self.0.lock().unwrap().push(format!("add {persist}"));
            let active = OwnedObjectPath::try_from("/active/1").unwrap();
            (PROFILE.try_into().unwrap(), active, HashMap::new())
        }
    }

    struct Radio(&'static str);

    #[zbus::interface(name = "org.freedesktop.NetworkManager.Device")]
    impl Radio {
        #[zbus(property)]
        fn active_connection(&self) -> OwnedObjectPath {
            self.0.try_into().unwrap()
        }

        #[zbus(signal)]
        async fn state_changed(
            emitter: &SignalEmitter<'_>,
            new: u32,
            old: u32,
            why: u32,
        ) -> zbus::Result<()>;
    }

    struct Profile(Asked);

    #[zbus::interface(name = "org.freedesktop.NetworkManager.Settings.Connection")]
    impl Profile {
        fn save(&self) {
            self.0.lock().unwrap().push("save".into());
        }

        fn delete(&self) {
            self.0.lock().unwrap().push("delete".into());
        }
    }

    /// Joins a new network, closes the window at once and lets the device
    /// come to `end` with `active` on it: what NetworkManager was asked.
    fn asked_without_a_window(end: (u32, u32), active: &'static str) -> Vec<String> {
        let asked = Asked::default();
        let (server, client) = UnixStream::pair().unwrap();
        let (server, client) = block_on(zip(
            zbus::connection::Builder::async_io_unix_stream(server)
                .server(zbus::Guid::generate())
                .unwrap()
                .p2p()
                .serve_at(ROOT, Manager(asked.clone()))
                .unwrap()
                .serve_at(RADIO, Radio(active))
                .unwrap()
                .serve_at(PROFILE, Profile(asked.clone()))
                .unwrap()
                .build(),
            zbus::connection::Builder::async_io_unix_stream(client)
                .p2p()
                .build(),
        ));
        let (server, nm) = (server.unwrap(), Nm::new(client.unwrap()));
        let told = crate::wifi::to_its_end(async move {
            let device = Device {
                path: RADIO.into(),
                address: String::new(),
            };
            let ssid = b"eduroam";
            nm.join_enterprise(&device, None, ssid, false, &peap(), secrets(None, None))
                .await
        });
        drop(told);
        let wait = |count| {
            for _ in 0..1000 {
                if asked.lock().unwrap().len() >= count {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        wait(1);
        block_on(async {
            let emitter = SignalEmitter::new(&server, RADIO).unwrap();
            for (new, why) in [(device_state::PREPARE, 0), end] {
                Radio::state_changed(&emitter, new, 0, why).await.unwrap();
            }
        });
        wait(2);
        let asked = asked.lock().unwrap();
        asked.clone()
    }

    #[test]
    fn a_new_network_is_saved_or_deleted_without_a_window() {
        let joined = (device_state::ACTIVATED, 0);
        assert_eq!(
            asked_without_a_window(joined, "/active/1"),
            ["add memory", "save"]
        );
        let refused = (device_state::FAILED, reason::NO_SECRETS);
        assert_eq!(
            asked_without_a_window(refused, "/active/1"),
            ["add memory", "delete"]
        );
        // The phone is on a network chosen after it.
        assert_eq!(
            asked_without_a_window(joined, "/active/2"),
            ["add memory", "delete"]
        );
    }

    const DOMAIN: &str = "radius.example.org";

    fn peap() -> Eap {
        Eap {
            domain: DOMAIN.into(),
            identity: "ich@example.org".into(),
            anonymous: "anonymous@example.org".into(),
            ..Eap::default()
        }
    }

    fn tls(certificate: &str, key: &str) -> Eap {
        let mut eap = peap();
        eap.set_method(Method::Tls);
        eap.anonymous.clear();
        eap.certificate = Some(Cert::Path(certificate.into()));
        eap.key = Some(Cert::Path(key.into()));
        eap
    }

    fn secrets(password: Option<&str>, key_password: Option<&str>) -> EapSecrets {
        EapSecrets {
            password: password.map(str::to_owned),
            key_password: key_password.map(str::to_owned),
        }
    }

    /// A section's keys with the D-Bus type of each, in order.
    fn keys(settings: &Settings, name: &str) -> Vec<(String, String)> {
        let mut keys: Vec<(String, String)> = settings
            .get(name)
            .map(|section| {
                section
                    .iter()
                    .map(|(key, value)| (key.clone(), value.value_signature().to_string()))
                    .collect()
            })
            .unwrap_or_default();
        keys.sort();
        keys
    }

    fn typed(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(key, kind)| (key.to_string(), kind.to_string()))
            .collect()
    }

    fn text(settings: &Settings, name: &str, key: &str) -> Option<String> {
        get(settings.get(name), key)
    }

    fn bytes(settings: &Settings, name: &str, key: &str) -> Option<Vec<u8>> {
        get(settings.get(name), key)
    }

    /// What every 802.1X connection Settings makes has: certificates as
    /// file addresses, no system folder of NetworkManager's own, no
    /// owner, and its secrets kept by the system.
    fn sound(settings: &Settings) {
        assert!(!settings["connection"].contains_key("permissions"));
        let x = settings.get("802-1x");
        for name in ["ca-cert", "client-cert", "private-key"] {
            if let Some(value) = bytes(settings, "802-1x", name) {
                assert!(value.starts_with(b"file://"), "{name}");
                assert_eq!(value.last(), Some(&0), "{name}");
            }
        }
        assert_eq!(get::<bool>(x, "system-ca-certs"), Some(false));
        if x.unwrap().contains_key("password") {
            assert_eq!(get::<u32>(x, "password-flags"), Some(0));
        }
        let wanted = text(settings, "802-11-wireless-security", "key-mgmt");
        assert!(matches!(
            wanted.as_deref(),
            Some("wpa-eap" | "wpa-eap-suite-b-192")
        ));
    }

    fn made(eap: &Eap, password: Option<&str>, key_password: Option<&str>) -> Settings {
        let settings = enterprise_connection(b"Firma", false, eap, secrets(password, key_password));
        sound(&settings);
        settings
    }

    #[test]
    fn peap_with_the_system_certificates_and_a_domain() {
        let settings = made(&peap(), Some("geheim"), None);
        assert_eq!(
            keys(&settings, "connection"),
            typed(&[("id", "s"), ("type", "s")])
        );
        assert_eq!(
            keys(&settings, "802-11-wireless"),
            typed(&[("hidden", "b"), ("mode", "s"), ("ssid", "ay")])
        );
        assert_eq!(
            keys(&settings, "802-11-wireless-security"),
            typed(&[("key-mgmt", "s")])
        );
        assert_eq!(
            keys(&settings, "802-1x"),
            typed(&[
                ("anonymous-identity", "s"),
                ("ca-cert", "ay"),
                ("domain-suffix-match", "s"),
                ("eap", "as"),
                ("identity", "s"),
                ("password", "s"),
                ("password-flags", "u"),
                ("phase2-auth", "s"),
                ("system-ca-certs", "b"),
            ])
        );
        let x = settings.get("802-1x");
        assert_eq!(get::<Vec<String>>(x, "eap"), Some(vec!["peap".to_owned()]));
        assert_eq!(
            text(&settings, "802-1x", "phase2-auth").as_deref(),
            Some("mschapv2")
        );
        assert_eq!(
            bytes(&settings, "802-1x", "ca-cert").as_deref(),
            Some(&b"file:///etc/ssl/certs/ca-certificates.crt\0"[..])
        );
        assert_eq!(
            text(&settings, "802-1x", "domain-suffix-match").as_deref(),
            Some(DOMAIN)
        );
        assert_eq!(
            text(&settings, "802-1x", "password").as_deref(),
            Some("geheim")
        );
        assert_eq!(
            text(&settings, "802-11-wireless-security", "key-mgmt").as_deref(),
            Some("wpa-eap")
        );
        assert_eq!(
            get::<bool>(settings.get("802-11-wireless"), "hidden"),
            Some(false)
        );
    }

    #[test]
    fn second_phases_go_where_wpa_supplicant_takes_them() {
        for (method, inner, auth, autheap) in [
            (Method::Peap, Inner::Gtc, Some("gtc"), None),
            (Method::Ttls, Inner::Pap, Some("pap"), None),
            (Method::Ttls, Inner::Mschap, Some("mschap"), None),
            (Method::Ttls, Inner::Mschapv2, Some("mschapv2"), None),
            (Method::Ttls, Inner::Gtc, None, Some("gtc")),
        ] {
            let mut eap = peap();
            eap.set_method(method);
            eap.inner = inner;
            let settings = made(&eap, Some("geheim"), None);
            assert_eq!(
                text(&settings, "802-1x", "phase2-auth").as_deref(),
                auth,
                "{method:?} {inner:?}"
            );
            assert_eq!(
                text(&settings, "802-1x", "phase2-autheap").as_deref(),
                autheap,
                "{method:?} {inner:?}"
            );
            assert_eq!(
                get::<Vec<String>>(settings.get("802-1x"), "eap"),
                Some(vec![method.nm().unwrap().to_owned()])
            );
        }
    }

    #[test]
    fn tls_with_a_key_without_a_password() {
        let settings = made(&tls("/home/ich/ich.pem", "/home/ich/ich.key"), None, None);
        assert_eq!(
            keys(&settings, "802-1x"),
            typed(&[
                ("ca-cert", "ay"),
                ("client-cert", "ay"),
                ("domain-suffix-match", "s"),
                ("eap", "as"),
                ("identity", "s"),
                ("private-key", "ay"),
                ("private-key-password-flags", "u"),
                ("system-ca-certs", "b"),
            ])
        );
        assert_eq!(
            get::<u32>(settings.get("802-1x"), "private-key-password-flags"),
            Some(4)
        );
        assert_eq!(
            bytes(&settings, "802-1x", "private-key").as_deref(),
            Some(&b"file:///home/ich/ich.key\0"[..])
        );
    }

    #[test]
    fn tls_with_pkcs12_names_one_file_twice() {
        let settings = made(
            &tls("/home/ich/ich.p12", "/home/ich/ich.p12"),
            None,
            Some("schluessel"),
        );
        let x = settings.get("802-1x");
        assert_eq!(
            bytes(&settings, "802-1x", "client-cert"),
            bytes(&settings, "802-1x", "private-key")
        );
        assert_eq!(
            text(&settings, "802-1x", "private-key-password").as_deref(),
            Some("schluessel")
        );
        assert_eq!(get::<u32>(x, "private-key-password-flags"), Some(0));
        assert!(!x.unwrap().contains_key("password"));
    }

    #[test]
    fn wpa3_192_bit_takes_tls_and_protected_frames() {
        let mut eap = tls("/ich.pem", "/ich.key");
        eap.set_suite_b(true);
        let settings = made(&eap, None, None);
        assert_eq!(
            text(&settings, "802-11-wireless-security", "key-mgmt").as_deref(),
            Some("wpa-eap-suite-b-192")
        );
        assert_eq!(
            get::<i32>(settings.get("802-11-wireless-security"), "pmf"),
            Some(3)
        );
        assert_eq!(
            get::<Vec<String>>(settings.get("802-1x"), "eap"),
            Some(vec!["tls".to_owned()])
        );
    }

    #[test]
    fn not_validating_leaves_out_certificate_and_domain() {
        let mut eap = peap();
        eap.authority = Authority::Unchecked;
        let settings = made(&eap, Some("geheim"), None);
        let x = settings["802-1x"].clone();
        assert!(!x.contains_key("ca-cert"));
        assert!(!x.contains_key("domain-suffix-match"));
        assert_eq!(get::<bool>(Some(&x), "system-ca-certs"), Some(false));
    }

    #[test]
    fn a_certificate_file_of_its_own() {
        let mut eap = peap();
        eap.authority = Authority::File("/home/ich/uni-ca.pem".into());
        eap.domain.clear();
        let settings = made(&eap, Some("geheim"), None);
        assert_eq!(
            bytes(&settings, "802-1x", "ca-cert").as_deref(),
            Some(&b"file:///home/ich/uni-ca.pem\0"[..])
        );
        assert!(!settings["802-1x"].contains_key("domain-suffix-match"));
    }

    #[test]
    fn a_hidden_network_says_so() {
        let settings =
            enterprise_connection(b"Labor", true, &peap(), secrets(Some("geheim"), None));
        sound(&settings);
        assert_eq!(
            get::<bool>(settings.get("802-11-wireless"), "hidden"),
            Some(true)
        );
        assert_eq!(
            bytes(&settings, "802-11-wireless", "ssid").as_deref(),
            Some(&b"Labor"[..])
        );
    }

    /// Settings as GetSettings gives them: without secrets.
    fn without_secrets(mut settings: Settings) -> Settings {
        if let Some(x) = settings.get_mut("802-1x") {
            x.remove("password");
            x.remove("private-key-password");
        }
        settings
    }

    fn read_back(settings: &Settings) -> Eap {
        let saved = saved_network("/org/freedesktop/NetworkManager/Settings/9", settings).unwrap();
        assert_eq!(saved.security, Security::Enterprise);
        saved.eap.unwrap()
    }

    #[test]
    fn what_is_saved_reads_back_as_it_was_made() {
        let mut ttls = peap();
        ttls.set_method(Method::Ttls);
        ttls.inner = Inner::Gtc;
        let mut file = peap();
        file.authority = Authority::File("/home/ich/uni-ca.pem".into());
        let mut unchecked = peap();
        unchecked.authority = Authority::Unchecked;
        unchecked.domain.clear();
        let mut suite_b = tls("/ich.pem", "/ich.key");
        suite_b.set_suite_b(true);
        let mut locked = tls("/ich.p12", "/ich.p12");
        locked.key_locked = true;
        let mut eap_mschapv2 = peap();
        eap_mschapv2.set_method(Method::Ttls);
        eap_mschapv2.inner_eap = true;
        for (eap, key_password) in [
            (peap(), None),
            (ttls, None),
            (eap_mschapv2, None),
            (file, None),
            (unchecked, None),
            (tls("/ich.pem", "/ich.key"), None),
            (suite_b, None),
            (locked, Some("schluessel")),
        ] {
            let settings =
                enterprise_connection(b"Uni", false, &eap, secrets(Some("geheim"), key_password));
            // A password typed is kept by NetworkManager.
            let mut kept = eap.clone();
            kept.password_kept = eap.method.tunnel();
            assert_eq!(read_back(&without_secrets(settings)), kept);
        }
    }

    /// A section from pairs of a key and its value.
    fn part(pairs: Vec<(&str, OwnedValue)>) -> HashMap<String, OwnedValue> {
        pairs
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect()
    }

    /// An 802.1X profile as nmcli or another program saves it.
    fn foreign(x: Vec<(&str, OwnedValue)>) -> Settings {
        Settings::from([
            (
                "connection".to_owned(),
                part(vec![
                    ("id", owned("Uni")),
                    ("type", owned("802-11-wireless")),
                ]),
            ),
            (
                "802-11-wireless".to_owned(),
                part(vec![("ssid", owned(b"Uni".to_vec()))]),
            ),
            (
                "802-11-wireless-security".to_owned(),
                part(vec![("key-mgmt", owned("wpa-eap"))]),
            ),
            ("802-1x".to_owned(), part(x)),
        ])
    }

    #[test]
    fn profiles_made_elsewhere_read_as_far_as_the_form_goes() {
        let eap =
            |values: Vec<&str>| owned(values.into_iter().map(str::to_owned).collect::<Vec<_>>());
        // nmcli: system-ca-certs instead of the bundle.
        let read = read_back(&foreign(vec![
            ("eap", eap(vec!["peap"])),
            ("identity", owned("ich")),
            ("phase2-auth", owned("mschapv2")),
            ("system-ca-certs", owned(true)),
            ("domain-suffix-match", owned(DOMAIN)),
        ]));
        assert_eq!(read.authority, Authority::System);
        assert_eq!((read.method, read.inner), (Method::Peap, Inner::Mschapv2));
        assert_eq!(read.domain, DOMAIN);
        // A method the form does not offer.
        let read = read_back(&foreign(vec![
            ("eap", eap(vec!["leap"])),
            ("identity", owned("ich")),
        ]));
        assert_eq!(read.method, Method::Other);
        // A second phase it does not offer.
        let read = read_back(&foreign(vec![
            ("eap", eap(vec!["ttls"])),
            ("phase2-autheap", owned("md5")),
        ]));
        assert_eq!(read.method, Method::Other);
        // A certificate kept in the profile itself.
        let read = read_back(&foreign(vec![
            ("eap", eap(vec!["peap"])),
            ("ca-cert", owned(b"0\x82\x03\x10".to_vec())),
        ]));
        assert_eq!(read.authority, Authority::Embedded);
        // No certificate and no folder: not validated.
        let read = read_back(&foreign(vec![
            ("eap", eap(vec!["peap"])),
            ("system-ca-certs", owned(false)),
        ]));
        assert_eq!(read.authority, Authority::Unchecked);
        // The system's folder of certificates is the system's certificates;
        // a folder of its own stays as it is.
        let read = read_back(&foreign(vec![
            ("eap", eap(vec!["peap"])),
            ("ca-path", owned("/etc/ssl/certs")),
        ]));
        assert_eq!(read.authority, Authority::System);
        let read = read_back(&foreign(vec![
            ("eap", eap(vec!["peap"])),
            ("ca-path", owned("/home/ich/cas")),
        ]));
        assert_eq!(read.authority, Authority::Embedded);
        // A file beside a folder checks against both: kept as it is.
        let read = read_back(&foreign(vec![
            ("eap", eap(vec!["peap"])),
            ("ca-cert", owned(eap::file_value("/home/ich/uni-ca.pem"))),
            ("ca-path", owned("/home/ich/cas")),
        ]));
        assert_eq!(read.authority, Authority::Embedded);
        // The system's certificates beside a file are the system's.
        let read = read_back(&foreign(vec![
            ("eap", eap(vec!["peap"])),
            ("ca-cert", owned(eap::file_value("/home/ich/uni-ca.pem"))),
            ("system-ca-certs", owned(true)),
        ]));
        assert_eq!(read.authority, Authority::System);
        // TLS with a key that needs no password.
        let read = read_back(&foreign(vec![
            ("eap", eap(vec!["tls"])),
            ("client-cert", owned(eap::file_value("/ich.pem"))),
            ("private-key", owned(eap::file_value("/ich.key"))),
            ("private-key-password-flags", owned(4u32)),
        ]));
        assert_eq!(read.certificate, Some(Cert::Path("/ich.pem".into())));
        assert!(!read.key_locked);
        // A saved Personal network has no sign-in.
        let mut personal = foreign(vec![]);
        personal.remove("802-1x");
        personal
            .get_mut("802-11-wireless-security")
            .unwrap()
            .insert("key-mgmt".into(), owned("wpa-psk"));
        assert!(saved_network("/x", &personal).unwrap().eap.is_none());
    }

    /// A saved PEAP profile with its secrets, as `change` reads it, and
    /// keys the form leaves alone.
    fn saved_with_secrets() -> Settings {
        let mut settings = enterprise_connection(
            b"Uni",
            false,
            &tls("/ich.p12", "/ich.p12"),
            secrets(None, Some("schluessel")),
        );
        settings.get_mut("802-1x").unwrap().insert(
            "altsubject-matches".into(),
            owned(vec!["DNS:radius.example.org".to_owned()]),
        );
        settings
            .get_mut("connection")
            .unwrap()
            .insert("metered".into(), owned(1i32));
        settings.insert("ipv4".into(), part(vec![("method", owned("auto"))]));
        settings
    }

    #[test]
    fn editing_keeps_secrets_nobody_typed_again() {
        let mut settings = saved_with_secrets();
        let mut eap = read_back(&without_secrets(settings.clone()));
        eap.identity = "neu@example.org".into();
        apply_enterprise(&mut settings, &eap, secrets(None, None));
        sound(&settings);
        assert_eq!(
            text(&settings, "802-1x", "private-key-password").as_deref(),
            Some("schluessel")
        );
        assert_eq!(
            get::<u32>(settings.get("802-1x"), "private-key-password-flags"),
            Some(0)
        );
        assert_eq!(
            text(&settings, "802-1x", "identity").as_deref(),
            Some("neu@example.org")
        );
    }

    #[test]
    fn a_new_method_takes_the_old_ones_keys_away_and_leaves_the_rest() {
        let mut settings = saved_with_secrets();
        let mut eap = peap();
        eap.set_method(Method::Ttls);
        eap.inner = Inner::Gtc;
        apply_enterprise(&mut settings, &eap, secrets(Some("neu"), None));
        sound(&settings);
        let x = &settings["802-1x"];
        for gone in [
            "client-cert",
            "private-key",
            "private-key-password",
            "private-key-password-flags",
            "phase2-auth",
        ] {
            assert!(!x.contains_key(gone), "{gone}");
        }
        assert_eq!(
            text(&settings, "802-1x", "password").as_deref(),
            Some("neu")
        );
        assert!(x.contains_key("altsubject-matches"));
        assert_eq!(get::<i32>(settings.get("connection"), "metered"), Some(1));
        assert_eq!(text(&settings, "ipv4", "method").as_deref(), Some("auto"));
        // And back to TLS: the password goes.
        apply_enterprise(
            &mut settings,
            &tls("/ich.pem", "/ich.key"),
            secrets(None, None),
        );
        let x = &settings["802-1x"];
        for gone in [
            "password",
            "password-flags",
            "phase2-autheap",
            "anonymous-identity",
        ] {
            assert!(!x.contains_key(gone), "{gone}");
        }
        assert_eq!(
            get::<u32>(settings.get("802-1x"), "private-key-password-flags"),
            Some(4)
        );
    }

    #[test]
    fn leaving_192_bit_takes_protected_frames_away() {
        let mut eap = tls("/ich.pem", "/ich.key");
        eap.set_suite_b(true);
        let mut settings = enterprise_connection(b"Labor", false, &eap, secrets(None, None));
        eap.suite_b = false;
        apply_enterprise(&mut settings, &eap, secrets(None, None));
        assert_eq!(
            text(&settings, "802-11-wireless-security", "key-mgmt").as_deref(),
            Some("wpa-eap")
        );
        assert!(!settings["802-11-wireless-security"].contains_key("pmf"));
    }

    #[test]
    fn an_embedded_certificate_stays_as_it_is() {
        let mut settings = foreign(vec![
            ("eap", owned(vec!["peap".to_owned()])),
            ("ca-cert", owned(b"0\x82\x03\x10".to_vec())),
            ("system-ca-certs", owned(false)),
        ]);
        let mut eap = read_back(&settings);
        eap.identity = "ich".into();
        apply_enterprise(&mut settings, &eap, secrets(Some("geheim"), None));
        assert_eq!(
            bytes(&settings, "802-1x", "ca-cert").as_deref(),
            Some(&b"0\x82\x03\x10"[..])
        );
    }

    #[test]
    fn a_failed_sign_in_says_what_to_check() {
        let enterprise = |why| failure(why, Security::Enterprise);
        for why in [
            reason::NO_SECRETS,
            reason::SUPPLICANT_DISCONNECT,
            reason::SUPPLICANT_FAILED,
        ] {
            assert_eq!(enterprise(why), Failure::SignInRejected, "{why}");
        }
        assert_eq!(
            enterprise(reason::SUPPLICANT_CONFIG_FAILED),
            Failure::SignInSettings
        );
        assert_eq!(
            enterprise(reason::SUPPLICANT_TIMEOUT),
            Failure::ServerSilent
        );
        assert_eq!(enterprise(reason::SSID_NOT_FOUND), Failure::NotInRange);
        assert_eq!(
            enterprise(reason::IP_CONFIG_UNAVAILABLE),
            Failure::Other("The network gave no address")
        );
        // Personal stays as it was.
        assert_eq!(
            failure(reason::NO_SECRETS, Security::Personal),
            Failure::WrongPassword
        );
        assert_eq!(
            failure(reason::SUPPLICANT_FAILED, Security::Personal),
            Failure::Other("Could not connect")
        );
        assert_eq!(
            failure(reason::SUPPLICANT_TIMEOUT, Security::Personal),
            Failure::Other("The network did not answer")
        );
        let mut started = false;
        assert_eq!(
            judge(
                &mut started,
                device_state::FAILED,
                reason::SUPPLICANT_CONFIG_FAILED,
                Security::Enterprise
            ),
            Some(Err(Failure::SignInSettings))
        );
    }

    #[test]
    fn refused_settings_are_named() {
        let refused = |name: &str| refused_settings(name);
        assert!(refused(
            "org.freedesktop.NetworkManager.Settings.Connection.InvalidProperty"
        ));
        assert!(refused(
            "org.freedesktop.NetworkManager.Settings.Connection.MissingSetting"
        ));
        assert!(!refused("org.freedesktop.NetworkManager.PermissionDenied"));
    }

    #[test]
    fn a_point_that_offers_only_192_bit_says_so() {
        let point = |keys: u32| -> Props {
            Props::from([
                ("Ssid".to_owned(), owned(b"Labor".to_vec())),
                ("Flags".to_owned(), owned(1u32)),
                ("RsnFlags".to_owned(), owned(keys)),
            ])
        };
        let only = access_point("/ap/1", &point(KEY_EAP_SUITE_B)).unwrap();
        assert!(only.suite_b_only);
        assert_eq!(only.security, Security::Enterprise);
        assert!(
            !access_point("/ap/2", &point(KEY_EAP_SUITE_B | KEY_8021X))
                .unwrap()
                .suite_b_only
        );
        assert!(
            !access_point("/ap/3", &point(KEY_8021X))
                .unwrap()
                .suite_b_only
        );
    }

    #[test]
    fn ttls_keeps_eap_mschapv2_where_it_was_set_up() {
        let eap =
            |values: Vec<&str>| owned(values.into_iter().map(str::to_owned).collect::<Vec<_>>());
        let mut settings = foreign(vec![
            ("eap", eap(vec!["ttls"])),
            ("identity", owned("ich@example.org")),
            ("phase2-autheap", owned("mschapv2")),
            ("system-ca-certs", owned(true)),
            ("domain-suffix-match", owned(DOMAIN)),
            ("password-flags", owned(0u32)),
        ]);
        let read = read_back(&settings);
        assert_eq!((read.method, read.inner), (Method::Ttls, Inner::Mschapv2));
        assert!(read.inner_eap);
        assert_eq!(read.inner_label(read.inner), "EAP-MSCHAPv2");
        // Only the password changes: the second phase stays an EAP method.
        apply_enterprise(&mut settings, &read, secrets(Some("neu"), None));
        sound(&settings);
        assert_eq!(
            text(&settings, "802-1x", "phase2-autheap").as_deref(),
            Some("mschapv2")
        );
        assert!(!settings["802-1x"].contains_key("phase2-auth"));
        // MSCHAPv2 without EAP, as nmcli writes it, stays without.
        let mut settings = foreign(vec![
            ("eap", eap(vec!["ttls"])),
            ("identity", owned("ich@example.org")),
            ("phase2-auth", owned("mschapv2")),
            ("system-ca-certs", owned(true)),
            ("domain-suffix-match", owned(DOMAIN)),
        ]);
        let read = read_back(&settings);
        assert!(!read.inner_eap);
        apply_enterprise(&mut settings, &read, secrets(Some("neu"), None));
        assert_eq!(
            text(&settings, "802-1x", "phase2-auth").as_deref(),
            Some("mschapv2")
        );
        assert!(!settings["802-1x"].contains_key("phase2-autheap"));
        // PAP picked instead goes without EAP, as it only can.
        let mut pap = read_back(&foreign(vec![
            ("eap", eap(vec!["ttls"])),
            ("phase2-autheap", owned("mschapv2")),
        ]));
        pap.inner = Inner::Pap;
        let mut settings = foreign(vec![("phase2-autheap", owned("mschapv2"))]);
        apply_enterprise(&mut settings, &pap, secrets(Some("neu"), None));
        assert_eq!(
            text(&settings, "802-1x", "phase2-auth").as_deref(),
            Some("pap")
        );
        assert!(!settings["802-1x"].contains_key("phase2-autheap"));
    }

    #[test]
    fn a_file_or_the_system_takes_a_folder_of_certificates_away() {
        for authority in [
            Authority::File("/home/ich/uni-ca.pem".into()),
            Authority::System,
        ] {
            let mut settings = foreign(vec![
                ("eap", owned(vec!["peap".to_owned()])),
                ("ca-path", owned("/home/ich/cas")),
            ]);
            let mut eap = peap();
            eap.authority = authority.clone();
            apply_enterprise(&mut settings, &eap, secrets(Some("geheim"), None));
            sound(&settings);
            assert!(!settings["802-1x"].contains_key("ca-path"), "{authority:?}");
            assert_eq!(read_back(&without_secrets(settings)).authority, authority);
        }
        // An embedded check stays whole.
        let mut settings = foreign(vec![
            ("eap", owned(vec!["peap".to_owned()])),
            ("ca-path", owned("/home/ich/cas")),
        ]);
        let mut eap = read_back(&settings);
        eap.identity = "ich".into();
        apply_enterprise(&mut settings, &eap, secrets(Some("geheim"), None));
        assert_eq!(
            text(&settings, "802-1x", "ca-path").as_deref(),
            Some("/home/ich/cas")
        );
    }

    #[test]
    fn not_validating_takes_every_check_of_the_name_away() {
        let mut settings = foreign(vec![
            ("eap", owned(vec!["peap".to_owned()])),
            ("ca-cert", owned(eap::file_value(eap::SYSTEM_CERTIFICATES))),
            ("domain-suffix-match", owned(DOMAIN)),
            ("domain-match", owned(DOMAIN)),
            ("subject-match", owned("CN=radius")),
            ("altsubject-matches", owned(vec![format!("DNS:{DOMAIN}")])),
        ]);
        let mut eap = peap();
        eap.authority = Authority::Unchecked;
        eap.domain.clear();
        apply_enterprise(&mut settings, &eap, secrets(Some("geheim"), None));
        sound(&settings);
        for gone in [
            "ca-cert",
            "ca-path",
            "domain-suffix-match",
            "domain-match",
            "subject-match",
            "altsubject-matches",
        ] {
            assert!(!settings["802-1x"].contains_key(gone), "{gone}");
        }
    }

    #[test]
    fn the_system_without_a_domain_shows_and_asks_for_one() {
        // nmcli: the system's certificates and no domain.
        let read = read_back(&foreign(vec![
            ("eap", owned(vec!["peap".to_owned()])),
            ("identity", owned("ich@example.org")),
            ("system-ca-certs", owned(true)),
        ]));
        assert_eq!(read.authority, Authority::System);
        assert!(read.name_unchecked());
        assert_eq!(
            eap::missing(&read, true, true, None),
            Some("Enter the domain of the sign-in server")
        );
        // The system's bundle, or a root of the system's, as a file.
        for public in [eap::SYSTEM_CERTIFICATES, "/etc/ssl/certs/ISRG_Root_X1.pem"] {
            let mut eap = peap();
            eap.authority = Authority::File(public.into());
            eap.domain.clear();
            assert_eq!(
                eap::missing(&eap, true, false, None),
                Some("Enter the domain of the sign-in server"),
                "{public}"
            );
        }
        // Made with the bundle and a domain, it reads back as the system's.
        let mut eap = peap();
        eap.authority = Authority::File(eap::SYSTEM_CERTIFICATES.into());
        let settings = enterprise_connection(b"Uni", false, &eap, secrets(Some("geheim"), None));
        let read = read_back(&without_secrets(settings));
        assert_eq!(
            (read.authority, read.domain.as_str()),
            (Authority::System, DOMAIN)
        );
    }

    #[test]
    fn secrets_nobody_keeps_are_asked_for_again() {
        // A password an agent keeps: the form asks for it, and Save keeps it
        // with NetworkManager.
        for flags in [1u32, 2] {
            let mut settings = foreign(vec![
                ("eap", owned(vec!["peap".to_owned()])),
                ("identity", owned("ich@example.org")),
                ("system-ca-certs", owned(true)),
                ("domain-suffix-match", owned(DOMAIN)),
                ("password-flags", owned(flags)),
            ]);
            let read = read_back(&settings);
            assert!(!read.password_kept, "{flags}");
            assert_eq!(
                eap::missing(&read, false, read.password_kept, None),
                Some("Enter the password")
            );
            apply_enterprise(&mut settings, &read, secrets(Some("neu"), None));
            sound(&settings);
            assert_eq!(
                get::<u32>(settings.get("802-1x"), "password-flags"),
                Some(0)
            );
        }
        // A key password an agent keeps: none typed, none needed.
        let mut settings = foreign(vec![
            ("eap", owned(vec!["tls".to_owned()])),
            ("identity", owned("ich")),
            ("client-cert", owned(eap::file_value("/ich.pem"))),
            ("private-key", owned(eap::file_value("/ich.key"))),
            ("private-key-password-flags", owned(1u32)),
        ]);
        let read = read_back(&settings);
        assert!(!read.key_locked);
        apply_enterprise(&mut settings, &read, secrets(None, None));
        assert_eq!(
            get::<u32>(settings.get("802-1x"), "private-key-password-flags"),
            Some(4)
        );
        // One NetworkManager keeps reads as kept.
        let read = read_back(&foreign(vec![
            ("eap", owned(vec!["tls".to_owned()])),
            ("client-cert", owned(eap::file_value("/ich.p12"))),
            ("private-key", owned(eap::file_value("/ich.p12"))),
            ("private-key-password-flags", owned(0u32)),
        ]));
        assert!(read.key_locked);
    }
}
