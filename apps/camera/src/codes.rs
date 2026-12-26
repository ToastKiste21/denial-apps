//! What a QR code before the camera says, for the window to show. A code is
//! someone else's words: nothing here acts on them, only a plain web address
//! is offered to be opened, and only a network whose name and password are
//! shown whole to be joined.

use std::time::{Duration, Instant};

use crate::qr;

/// Previews looked at: about two a second.
const EVERY: Duration = Duration::from_millis(400);
/// The longest text shown, in characters.
const LONGEST: usize = 400;

#[derive(Clone, Debug, PartialEq)]
pub enum Code {
    /// A web address, whole, and the host in it.
    Link { url: String, host: String },
    /// A Wi-Fi network; no password for an open one, and how to join it if
    /// that can be offered.
    Wifi { name: String, password: Option<String>, join: Option<Join> },
    /// All of it but what cannot be seen.
    Text(String),
}

/// What a network asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    Open,
    /// Encrypted without a password.
    Owe,
    /// WPA2, or WPA2 and WPA3.
    Psk,
    /// WPA3 alone.
    Sae,
    /// A sign-in of one's own, or a WEP key.
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Join {
    /// What the code says it asks for.
    pub key: Key,
    /// It does not say its name.
    pub hidden: bool,
}

impl Code {
    pub fn of(said: &str) -> Self {
        let said = said.trim();
        if let Some(wifi) = wifi(said) {
            return wifi;
        }
        match host(said) {
            Some(host) => Code::Link {
                url: said.to_owned(),
                host,
            },
            None => Code::Text(seen(said)),
        }
    }
}

/// The host of a web address that is just that. One with a user in it, which
/// is made to be misread, or with anything but plain characters is text.
fn host(said: &str) -> Option<String> {
    let scheme = ["https://", "http://"]
        .into_iter()
        .find(|scheme| said.get(..scheme.len()).is_some_and(|start| start.eq_ignore_ascii_case(scheme)))?;
    if said.len() > 2000 || !said.bytes().all(|byte| byte.is_ascii_graphic()) {
        return None;
    }
    let rest = &said[scheme.len()..];
    let place = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b':' | b'[' | b']');
    (place.bytes().any(|byte| byte.is_ascii_alphanumeric()) && place.bytes().all(plain))
        .then(|| place.to_ascii_lowercase())
}

/// A network as phones write it: `WIFI:T:WPA;S:name;P:password;;`, a
/// backslash before each `;`, `,`, `:`, `"` and `\` that is meant.
fn wifi(said: &str) -> Option<Code> {
    let rest = said.get(..5).filter(|start| start.eq_ignore_ascii_case("WIFI:")).map(|_| &said[5..])?;
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut letters = rest.chars();
    while let Some(letter) = letters.next() {
        match letter {
            '\\' => field.extend(letters.next()),
            ';' => fields.push(std::mem::take(&mut field)),
            _ => field.push(letter),
        }
    }
    fields.push(field);
    let value = |key: &str| {
        let found = fields.iter().find_map(|field| field.strip_prefix(key)?.strip_prefix(':'));
        found.filter(|value| !value.is_empty())
    };
    let (name, password) = (value("S")?, value("P"));
    let hidden = value("H").is_some_and(|hidden| hidden.eq_ignore_ascii_case("true"));
    let key = key(value("T").unwrap_or(""), password);
    // What is joined is what the card shows.
    let plain = |said: &str| shown(said) == said;
    let join = key.filter(|_| name.len() <= 32 && plain(name) && password.is_none_or(plain));
    Some(Code::Wifi {
        name: shown(name),
        password: password.map(shown),
        join: join.map(|key| Join { key, hidden }),
    })
}

/// What a network of the `kind` a code gives asks for; None for one that
/// cannot be joined with a password alone, or never with this one.
fn key(kind: &str, password: Option<&str>) -> Option<Key> {
    let kind = kind.to_ascii_uppercase();
    match (kind.as_str(), password) {
        ("" | "NOPASS", None) => Some(Key::Open),
        ("SAE" | "WPA3", Some(_)) => Some(Key::Sae),
        ("" | "WPA" | "WPA2" | "WPA/WPA2" | "WPA2/WPA3", Some(password)) => {
            let hex = password.len() == 64 && password.bytes().all(|byte| byte.is_ascii_hexdigit());
            ((8..=63).contains(&password.len()) || hex).then_some(Key::Psk)
        }
        _ => None,
    }
}

/// `said` for the screen: what can be seen of it, and not endless.
pub fn shown(said: &str) -> String {
    let seen = seen(said);
    match seen.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}…", &seen[..end]),
        None => seen,
    }
}

/// `said` without what cannot be seen or turns the reading direction.
fn seen(said: &str) -> String {
    let unseen = |letter: char| {
        matches!(letter, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    said.chars()
        .filter(|letter| *letter == '\n' || !(letter.is_control() || unseen(*letter)))
        .collect()
}

/// A preview in grey.
struct Picture {
    grey: Vec<u8>,
    width: usize,
    height: usize,
}

/// The camera thread's side: hands a preview over now and then.
pub struct Reader {
    pictures: async_channel::Sender<Picture>,
    last: Option<Instant>,
}

impl Reader {
    /// Looks for codes on a thread of its own; `found` hears of each one in
    /// each picture, and says whether it still listens.
    pub fn new(found: impl Fn(Code) -> bool + Send + 'static) -> std::io::Result<Self> {
        let (pictures, taken) = async_channel::bounded::<Picture>(1);
        std::thread::Builder::new().name("codes".into()).spawn(move || {
            while let Ok(picture) = taken.recv_blocking() {
                if let Some(said) = qr::read(&picture.grey, picture.width, picture.height)
                    && !found(Code::of(&said))
                {
                    return;
                }
            }
        })?;
        Ok(Self { pictures, last: None })
    }

    /// A preview, BGRA, rows packed.
    pub fn look(&mut self, bgra: &[u8], width: u32, height: u32) {
        if self.last.is_some_and(|last| last.elapsed() < EVERY) || self.pictures.is_full() {
            return;
        }
        self.last = Some(Instant::now());
        let grey = bgra
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&[blue, green, red, _]| ((u16::from(red) + 2 * u16::from(green) + u16::from(blue)) / 4) as u8)
            .collect();
        let _ = self.pictures.try_send(Picture {
            grey,
            width: width as usize,
            height: height as usize,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(url: &str) -> Option<String> {
        match Code::of(url) {
            Code::Link { host, url: whole } => {
                assert_eq!(whole, url.trim());
                Some(host)
            }
            _ => None,
        }
    }

    #[test]
    fn only_a_plain_web_address_is_a_link() {
        assert_eq!(link("https://example.org/menu?table=12"), Some("example.org".into()));
        assert_eq!(link(" HTTP://EXAMPLE.ORG:8080 "), Some("example.org:8080".into()));
        assert_eq!(link("http://[2001:db8::1]/"), Some("[2001:db8::1]".into()));
        for text in [
            "https://",
            "https:///etc/passwd",
            "https://example.org@evil.example/",
            "https://example.org\\@evil.example/",
            "https://example.org/a b",
            "https://ex\u{430}mple.org/",
            "https://example.org/\u{202e}gpj.exe",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "tel:112",
            "sms:123",
            "intent://x#Intent;scheme=https;end",
            "see https://example.org",
        ] {
            assert_eq!(link(text), None, "{text}");
        }
    }

    #[test]
    fn a_network_says_its_name_and_password() {
        let wifi = |said: &str| match Code::of(said) {
            Code::Wifi { name, password, .. } => (name, password),
            other => panic!("{other:?}"),
        };
        let said = |name: &str, password: Option<&str>| (name.to_owned(), password.map(str::to_owned));
        assert_eq!(wifi("WIFI:T:WPA;S:Guests;P:long word;;"), said("Guests", Some("long word")));
        assert_eq!(wifi(r"WIFI:S:a\;b\\c;T:WPA;P:P\:x\,y;H:true;;"), said(r"a;b\c", Some("P:x,y")));
        assert_eq!(wifi("wifi:T:nopass;S:Café;;"), said("Café", None));
        assert_eq!(Code::of("WIFI:T:WPA;P:x;;"), Code::Text("WIFI:T:WPA;P:x;;".into()));
        assert_eq!(wifi("WIFI:S:x\\"), said("x", None));
    }

    #[test]
    fn only_a_network_shown_whole_is_offered_to_be_joined() {
        let join = |said: &str| match Code::of(said) {
            Code::Wifi { join, .. } => join.map(|join| (join.key, join.hidden)),
            other => panic!("{other:?}"),
        };
        assert_eq!(join("WIFI:T:WPA;S:Guests;P:long word;;"), Some((Key::Psk, false)));
        assert_eq!(join("WIFI:S:Guests;P:long word;H:TRUE;;"), Some((Key::Psk, true)));
        assert_eq!(join("WIFI:T:SAE;S:Guests;P:short;;"), Some((Key::Sae, false)));
        assert_eq!(join("WIFI:T:nopass;S:Guests;;"), Some((Key::Open, false)));
        let hex = "0123456789abcdef".repeat(4);
        assert_eq!(join(&format!("WIFI:T:WPA;S:Guests;P:{hex};;")), Some((Key::Psk, false)));
        for never in [
            "WIFI:T:WEP;S:Guests;P:12345;;",
            "WIFI:T:WPA2-EAP;S:Guests;P:long word;;",
            "WIFI:T:WPA;S:Guests;;",
            "WIFI:T:nopass;S:Guests;P:long word;;",
            "WIFI:T:WPA;S:Guests;P:short;;",
            "WIFI:T:WPA;S:Gue\u{200b}sts;P:long word;;",
            "WIFI:T:WPA;S:Guests;P:long\u{202e} word;;",
            "WIFI:T:WPA;S:a name that is longer than any can be;P:long word;;",
        ] {
            assert_eq!(join(never), None, "{never}");
        }
    }

    #[test]
    fn text_is_shown_without_what_cannot_be_seen() {
        assert_eq!(Code::of("a\u{202e}b\u{0}c\nd\u{200b}"), Code::Text("abc\nd".into()));
        // The card shows the start of a long one; all of it can be copied.
        let Code::Text(long) = Code::of(&"é".repeat(2000)) else {
            panic!("no text");
        };
        assert_eq!(long.chars().count(), 2000);
        assert_eq!(shown(&long).chars().count(), LONGEST + 1);
        assert_eq!(shown("short"), "short");
        assert_eq!(Code::of("\u{fc}\u{fc}\u{fc}"), Code::Text("üüü".into()));
    }
}
