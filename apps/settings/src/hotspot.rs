//! The phone's own Wi-Fi network, its hotspot: one saved connection of
//! NetworkManager's, known by a UUID of its own, so that the quick settings
//! tile in Denial's shell finds the same one. Its password is kept by
//! NetworkManager alone. NetworkManager gives guests their addresses through
//! dnsmasq; without that program a hotspot does not start.

use std::path::Path;

/// The connection's UUID, the same on every phone. The shell's tile looks
/// for it, so it never changes.
pub const UUID: &str = "9be0f6ac-9b3e-4512-a1ef-4696351a993e";

/// NMActiveConnectionState values.
const ACTIVATING: u32 = 1;
const ACTIVATED: u32 = 2;
const DEACTIVATING: u32 = 3;

/// The letters and digits a suggested password is made of, 32 of them: none
/// that is taken for another when read out.
const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
/// A suggested password: this many groups of four, 60 bits in all.
const GROUPS: usize = 3;

/// The band the hotspot sends on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Band {
    /// 2.4 GHz: every device has it, and it reaches further.
    #[default]
    Two,
    /// 5 GHz: faster, nearby.
    Five,
}

impl Band {
    /// NetworkManager's name for it.
    pub fn nm(self) -> &'static str {
        match self {
            Band::Two => "bg",
            Band::Five => "a",
        }
    }

    pub fn of_nm(name: Option<&str>) -> Self {
        match name {
            Some("a") => Band::Five,
            _ => Band::Two,
        }
    }
}

/// What a hotspot is made with.
#[derive(Clone, PartialEq, Eq)]
pub struct Setup {
    pub name: String,
    pub password: String,
    pub band: Band,
}

/// The hotspot as NetworkManager keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    /// NetworkManager's object for it.
    pub id: String,
    pub ssid: Vec<u8>,
    pub band: Band,
}

impl Saved {
    /// Its name, as guests see it.
    pub fn name(&self) -> String {
        String::from_utf8_lossy(&self.ssid).into_owned()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Starting,
    On,
    Stopping,
}

impl Phase {
    /// From an active connection's state; None once it is over.
    pub fn of_nm(state: u32) -> Option<Self> {
        match state {
            ACTIVATING => Some(Phase::Starting),
            ACTIVATED => Some(Phase::On),
            DEACTIVATING => Some(Phase::Stopping),
            _ => None,
        }
    }
}

/// The hotspot at one moment, on a phone whose Wi-Fi can be one.
#[derive(Clone, Debug, Default)]
pub struct State {
    /// The Wi-Fi hardware has 5 GHz.
    pub five: bool,
    /// None until it is set up.
    pub saved: Option<Saved>,
    /// None while it is off.
    pub phase: Option<Phase>,
    /// NetworkManager's object for it while it runs.
    pub active: Option<String>,
    /// The Wi-Fi interface it runs on.
    pub interface: String,
}

/// Whether `name` can name a network: up to 32 bytes, and not only spaces.
pub fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= 32
}

/// Whether WPA2 takes `password`: 8 to 63 printable ASCII characters.
pub fn valid_password(password: &str) -> bool {
    (8..=63).contains(&password.len()) && password.bytes().all(|b| (0x20..0x7f).contains(&b))
}

/// The name suggested for a phone called `phone`.
pub fn suggested_name(phone: Option<&str>) -> String {
    phone
        .map(str::trim)
        .filter(|name| valid_name(name))
        .unwrap_or("Hotspot")
        .to_owned()
}

/// A password made up on the phone, to read out or scan: "k7mq-x2pd-9fhw".
/// None when the kernel gives no random bytes.
pub fn suggested_password() -> Option<String> {
    let mut random = [0u8; GROUPS * 4];
    // SAFETY: getrandom writes at most the buffer's length into it.
    let got = unsafe { libc::getrandom(random.as_mut_ptr().cast(), random.len(), 0) };
    (got == random.len() as isize).then(|| spelled(&random))
}

/// `random` as a password: a letter from the low five bits of each byte.
fn spelled(random: &[u8]) -> String {
    let mut password = String::new();
    for (ix, byte) in random.iter().enumerate() {
        if ix > 0 && ix % 4 == 0 {
            password.push('-');
        }
        password.push(char::from(LETTERS[usize::from(byte & 31)]));
    }
    password
}

/// Whether dnsmasq is where NetworkManager looks for it.
pub fn dnsmasq() -> bool {
    [
        "/usr/bin",
        "/usr/sbin",
        "/sbin",
        "/usr/local/bin",
        "/usr/local/sbin",
    ]
    .iter()
    .any(|folder| Path::new(folder).join("dnsmasq").exists())
}

/// How many devices are on the hotspot, as the driver tells `iw`; None when
/// either does not say. Blocks.
pub fn guests(interface: &str) -> Option<usize> {
    if interface.is_empty() {
        return None;
    }
    let output = std::process::Command::new("iw")
        .args(["dev", interface, "station", "dump"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    (output.status.success()).then(|| stations(&String::from_utf8_lossy(&output.stdout)))
}

/// The stations in what `iw dev … station dump` prints.
fn stations(dump: &str) -> usize {
    dump.lines()
        .filter(|line| line.starts_with("Station "))
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_suggested_password_is_one_wpa2_takes() {
        let password = suggested_password().unwrap();
        assert!(valid_password(&password), "{password}");
        assert_eq!(password.len(), 14);
        assert_ne!(Some(password), suggested_password());
        assert_eq!(spelled(&[0, 31, 32, 255, 1, 2, 3, 4]), "a9a9-bcde");
    }

    #[test]
    fn no_letter_stands_twice_or_for_another() {
        let mut letters = LETTERS.to_vec();
        letters.sort();
        letters.dedup();
        assert_eq!(letters.len(), 32);
        for unclear in b"lo01" {
            assert!(!letters.contains(unclear));
        }
    }

    #[test]
    fn names_and_passwords_have_their_limits() {
        assert!(valid_name("Mein Handy"));
        assert!(!valid_name("  "));
        assert!(valid_name(&"a".repeat(32)));
        assert!(!valid_name(&"ä".repeat(17)), "34 bytes");
        assert!(!valid_password("1234567"));
        assert!(valid_password("12345678"));
        assert!(valid_password(&"a".repeat(63)));
        assert!(!valid_password(&"a".repeat(64)));
        assert!(!valid_password("schlüssel"), "not ASCII");
    }

    #[test]
    fn the_phones_name_is_suggested_when_it_fits() {
        assert_eq!(suggested_name(Some("Anna's phone")), "Anna's phone");
        assert_eq!(suggested_name(Some(" ")), "Hotspot");
        assert_eq!(suggested_name(Some(&"ä".repeat(17))), "Hotspot");
        assert_eq!(suggested_name(None), "Hotspot");
    }

    #[test]
    fn stations_are_counted_from_iw() {
        let dump = "Station 02:00:00:00:00:01 (on wlan0)\n\tinactive time:\t30 ms\n\
                    Station 02:00:00:00:00:02 (on wlan0)\n\trx bytes:\t1\n";
        assert_eq!(stations(dump), 2);
        assert_eq!(stations(""), 0);
    }
}
