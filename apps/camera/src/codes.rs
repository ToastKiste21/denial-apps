//! What a QR code before the camera says, for the window to show. A code is
//! someone else's words: nothing here acts on them, and only a plain web
//! address is offered to be opened.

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
    /// A Wi-Fi network; no password for an open one.
    Wifi { name: String, password: Option<String> },
    Text(String),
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
            None => Code::Text(shown(said)),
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
        found.filter(|value| !value.is_empty()).map(shown)
    };
    Some(Code::Wifi {
        name: value("S")?,
        password: value("P"),
    })
}

/// `said` for the screen: without what cannot be seen or turns the reading
/// direction, and not endless.
fn shown(said: &str) -> String {
    let unseen = |letter: char| {
        matches!(letter, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    let mut letters = said
        .chars()
        .filter(|letter| *letter == '\n' || !(letter.is_control() || unseen(*letter)));
    let mut text: String = letters.by_ref().take(LONGEST).collect();
    if letters.next().is_some() {
        text.push('…');
    }
    text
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
        let wifi = |name: &str, password: Option<&str>| Code::Wifi {
            name: name.into(),
            password: password.map(Into::into),
        };
        assert_eq!(Code::of("WIFI:T:WPA;S:Guests;P:long word;;"), wifi("Guests", Some("long word")));
        assert_eq!(Code::of(r"WIFI:S:a\;b\\c;T:WPA;P:P\:x\,y;H:true;;"), wifi(r"a;b\c", Some("P:x,y")));
        assert_eq!(Code::of("wifi:T:nopass;S:Café;;"), wifi("Café", None));
        assert_eq!(Code::of("WIFI:T:WPA;P:x;;"), Code::Text("WIFI:T:WPA;P:x;;".into()));
        assert_eq!(Code::of("WIFI:S:x\\"), wifi("x", None));
    }

    #[test]
    fn text_is_shown_without_what_cannot_be_seen() {
        assert_eq!(Code::of("a\u{202e}b\u{0}c\nd\u{200b}"), Code::Text("abc\nd".into()));
        let Code::Text(long) = Code::of(&"é".repeat(5000)) else {
            panic!("no text");
        };
        assert_eq!(long.chars().count(), LONGEST + 1);
        assert_eq!(Code::of("\u{fc}\u{fc}\u{fc}"), Code::Text("üüü".into()));
    }
}
