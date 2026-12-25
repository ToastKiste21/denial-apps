//! Whether a D-Bus service is there at all, for rows that have nothing
//! behind them without it.

use zbus::Connection;
use zbus::fdo::DBusProxy;

/// Whether `name` runs on `bus` or would start when asked. Does not start
/// it.
pub async fn there(bus: &Connection, name: &'static str) -> bool {
    let (Ok(dbus), Ok(bus_name)) = (
        DBusProxy::new(bus).await,
        zbus::names::BusName::try_from(name),
    ) else {
        return false;
    };
    if dbus.name_has_owner(bus_name).await.unwrap_or(false) {
        return true;
    }
    dbus.list_activatable_names()
        .await
        .is_ok_and(|names| names.iter().any(|each| each.as_str() == name))
}
