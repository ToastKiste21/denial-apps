//! What NetworkManager is set to do for every connection that does not say
//! otherwise, from its configuration files: it does not say so over D-Bus.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::Address;

/// The hardware address networks see by default. None where the files
/// cannot be read, or say it for some devices only.
pub fn address() -> Option<Address> {
    let etc = Path::new("/etc/NetworkManager");
    address_in(&files(
        &[
            Path::new("/usr/lib/NetworkManager/conf.d"),
            Path::new("/run/NetworkManager/conf.d"),
            &etc.join("conf.d"),
        ],
        &etc.join("NetworkManager.conf"),
    )?)
}

/// The configuration in the order it is read: the main file, then the
/// folders' files by name, a later folder's in place of an earlier one's of
/// the same name.
fn files(folders: &[&Path], main: &Path) -> Option<Vec<String>> {
    let mut named: BTreeMap<String, PathBuf> = BTreeMap::new();
    for folder in folders {
        let entries = match std::fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return None,
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.ends_with(".conf") {
                named.insert(name, entry.path());
            }
        }
    }
    let mut texts = Vec::new();
    for file in std::iter::once(main.to_owned()).chain(named.into_values()) {
        match std::fs::read_to_string(&file) {
            Ok(text) => texts.push(text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return None,
        }
    }
    Some(texts)
}

fn address_in(texts: &[String]) -> Option<Address> {
    // Each `[connection…]` section, put together over the files.
    let mut sections: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for text in texts {
        let mut section = String::new();
        for line in text.lines().map(str::trim) {
            if let Some(name) = line
                .strip_prefix('[')
                .and_then(|rest| rest.strip_suffix(']'))
            {
                section = name.to_owned();
            } else if section.starts_with("connection")
                && !line.starts_with(['#', ';'])
                && let Some((key, value)) = line.split_once('=')
            {
                sections
                    .entry(section.clone())
                    .or_default()
                    .insert(key.trim().to_owned(), value.trim().to_owned());
            }
        }
    }
    let mut found = Some(Address::Device);
    for section in sections.values() {
        let named = section.get("wifi.cloned-mac-address").map(String::as_str);
        // The older key, which NetworkManager still reads: 2 is always.
        let old = section.get("wifi.mac-address-randomization");
        let address = match (named, old.map(String::as_str)) {
            (Some("stable" | "random" | "stable-ssid"), _) => Some(Address::Random),
            (Some("preserve" | "permanent"), _) => Some(Address::Device),
            // An address someone typed.
            (Some(_), _) => None,
            (None, Some("2")) => Some(Address::Random),
            (None, _) => continue,
        };
        // For some devices only: which, NetworkManager knows.
        if section.contains_key("match-device") {
            return None;
        }
        found = address;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default(texts: &[&str]) -> Option<Address> {
        let texts: Vec<String> = texts.iter().map(|text| text.to_string()).collect();
        address_in(&texts)
    }

    #[test]
    fn nothing_said_is_the_devices_own() {
        assert_eq!(default(&[]), Some(Address::Device));
        assert_eq!(
            default(&["[main]\nplugins=keyfile\n[device]\nwifi.scan-rand-mac-address=no\n"]),
            Some(Address::Device)
        );
        assert_eq!(
            default(&["[connection]\n#wifi.cloned-mac-address=random\n"]),
            Some(Address::Device)
        );
    }

    #[test]
    fn a_later_file_wins() {
        let private = "[connection]\nwifi.cloned-mac-address = stable\n";
        assert_eq!(default(&[private]), Some(Address::Random));
        assert_eq!(
            default(&[private, "[connection]\nwifi.cloned-mac-address=permanent\n"]),
            Some(Address::Device)
        );
        assert_eq!(
            default(&["[connection]\nwifi.mac-address-randomization=2\n"]),
            Some(Address::Random)
        );
    }

    #[test]
    fn what_holds_for_some_devices_is_not_claimed() {
        assert_eq!(
            default(&[
                "[connection-wlan]\nmatch-device=interface-name:wlan1\nwifi.cloned-mac-address=stable\n"
            ]),
            None
        );
        assert_eq!(
            default(&["[connection]\nwifi.cloned-mac-address=02:00:00:00:00:01\n"]),
            None
        );
    }

    #[test]
    fn a_folder_nearer_the_user_shadows_a_file() {
        let root = std::env::temp_dir().join(format!("denial-settings-nm-{}", std::process::id()));
        let (usr, etc) = (root.join("usr"), root.join("etc"));
        std::fs::create_dir_all(&usr).unwrap();
        std::fs::create_dir_all(&etc).unwrap();
        std::fs::write(usr.join("10-a.conf"), "usr a").unwrap();
        std::fs::write(usr.join("20-b.conf"), "usr b").unwrap();
        std::fs::write(etc.join("10-a.conf"), "etc a").unwrap();
        std::fs::write(etc.join("notes.txt"), "no").unwrap();
        let read = files(&[&usr, &root.join("none"), &etc], &root.join("main.conf"));
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(read.unwrap(), ["etc a", "usr b"]);
    }
}
