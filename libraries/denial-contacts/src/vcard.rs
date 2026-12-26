//! vCard 3.0 (RFC 2426) and 4.0 (RFC 6350), as far as names, numbers and
//! photos go, and the 2.1 that Android exports. Everything else in a card is
//! skipped, and kept when the card is rewritten.

use std::borrow::Cow;
use std::ffi::OsString;
use std::fs::File;
use std::io::Read;
use std::ops::Range;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::alphabet::STANDARD;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};

use crate::{Contact, Draft, Kind, Phone};

/// Cards in the wild pad base64 or leave it unpadded.
const BASE64: GeneralPurpose = GeneralPurpose::new(
    &STANDARD,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

/// The cards in a file's text that have a name.
pub fn parse(text: &str) -> Vec<Contact> {
    let blocks = blocks(text).into_iter();
    blocks.filter_map(|block| block.contact).collect()
}

/// One card of a file.
pub struct Block {
    /// Where it is in the file's text, from BEGIN to the line after END.
    pub range: Range<usize>,
    /// The file's text there.
    pub text: String,
    /// None for a card without a name.
    pub contact: Option<Contact>,
}

/// The whole cards in a file's text.
pub fn blocks(text: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut open: Option<(usize, Card)> = None;
    for line in lines(text) {
        let Some(property) = Property::parse(&line.text) else {
            continue;
        };
        match property.name.as_str() {
            "BEGIN" if property.vcard() => open = Some((line.range.start, Card::default())),
            "END" if property.vcard() => blocks.extend(open.take().map(|(start, card)| {
                let range = start..line.range.end;
                Block {
                    text: text[range.clone()].to_owned(),
                    range,
                    contact: card.finish(),
                }
            })),
            _ => {
                if let Some((_, card)) = &mut open {
                    card.take(property);
                }
            }
        }
    }
    blocks
}

/// How many cards a file's text begins, whole or not.
pub fn begun(text: &str) -> usize {
    lines(text)
        .iter()
        .filter_map(|line| Property::parse(&line.text))
        .filter(|property| property.name == "BEGIN" && property.vcard())
        .count()
}

/// `card` with `uid`, which it had none of.
pub fn with_uid(card: &str, uid: &str) -> String {
    let mut out = String::with_capacity(card.len() + uid.len() + 8);
    for line in lines(card) {
        if line.ends_card() {
            out.push_str(&format!("UID:{}\r\n", escape(uid)));
        }
        out.push_str(&card[line.range]);
    }
    out
}

/// A new card.
pub fn write(uid: &str, draft: &Draft) -> String {
    let mut card = format!("BEGIN:VCARD\r\nVERSION:3.0\r\nUID:{}\r\n", escape(uid));
    card.push_str(&name_lines(&draft.name));
    draft
        .phones
        .iter()
        .for_each(|phone| card.push_str(&phone_line(phone)));
    card + "END:VCARD\r\n"
}

/// `card`, which holds `was`, changed to `draft`. Lines that say nothing
/// else than before stay to the byte, and so do those of anything a draft
/// does not have. REV goes: it told when the card was as before.
pub fn rewrite(card: &str, was: &Contact, draft: &Draft) -> String {
    let lines = lines(card);
    // The numbers in the draft's order: the first is the one that is called.
    let mut before: Vec<(Phone, &str)> = lines
        .iter()
        .filter_map(|line| {
            let phone = Property::parse(&line.text)?.phone()?;
            Some((phone, &card[line.range.clone()]))
        })
        .collect();
    let mut phones = String::new();
    for phone in &draft.phones {
        match before.iter().position(|(old, _)| old == phone) {
            Some(at) => phones.push_str(before.remove(at).1),
            None => phones.push_str(&phone_line(phone)),
        }
    }
    let mut name = if was.name == draft.name {
        String::new()
    } else {
        name_lines(&draft.name)
    };
    let renamed = !name.is_empty();
    let mut out = String::with_capacity(card.len() + phones.len() + name.len());
    for line in &lines {
        if line.ends_card() {
            out.push_str(&std::mem::take(&mut name));
            out.push_str(&std::mem::take(&mut phones));
        } else if let Some(property) = Property::parse(&line.text) {
            match property.name.as_str() {
                "FN" | "N" if renamed => {
                    out.push_str(&std::mem::take(&mut name));
                    continue;
                }
                "TEL" if property.phone().is_some() => {
                    out.push_str(&std::mem::take(&mut phones));
                    continue;
                }
                "REV" => continue,
                _ => {}
            }
        }
        out.push_str(&card[line.range.clone()]);
    }
    out
}

/// FN, and the N that 3.0 asks for beside it: the last word is the family's.
fn name_lines(name: &str) -> String {
    let (given, family) = name.rsplit_once(' ').unwrap_or((name, ""));
    format!(
        "FN:{}\r\nN:{};{};;;\r\n",
        escape(name),
        escape(family),
        escape(given.trim())
    )
}

fn phone_line(phone: &Phone) -> String {
    let kind = match phone.kind {
        Kind::Mobile => "CELL",
        Kind::Home => "HOME",
        Kind::Work => "WORK",
        Kind::Main => "MAIN",
        Kind::Fax => "FAX",
        Kind::Pager => "PAGER",
        Kind::Other => "VOICE",
    };
    format!("TEL;TYPE={kind}:{}\r\n", escape(&phone.number))
}

/// A logical line: a line break followed by a space or a tab continues the
/// line before it, and so does an equals sign at the end of a line in
/// quoted-printable.
pub struct Line {
    /// The line as folded in the text, with its line breaks.
    pub range: Range<usize>,
    pub text: String,
}

impl Line {
    fn ends_card(&self) -> bool {
        Property::parse(&self.text).is_some_and(|line| line.name == "END" && line.vcard())
    }
}

pub fn lines(text: &str) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    let mut soft = false;
    let mut start = 0;
    for whole in text.split_inclusive('\n') {
        let range = start..start + whole.len();
        start = range.end;
        let raw = whole.strip_suffix('\n').unwrap_or(whole);
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        let folded = raw.strip_prefix([' ', '\t']);
        let continued = if soft { Some(raw) } else { folded };
        match (continued, lines.last_mut()) {
            (Some(rest), Some(line)) => {
                line.text.push_str(rest);
                line.range.end = range.end;
            }
            _ => {
                // A file from Windows starts with a byte order mark.
                let mark = if range.start == 0 {
                    raw.len() - raw.trim_start_matches('\u{feff}').len()
                } else {
                    0
                };
                lines.push(Line {
                    range: range.start + mark..range.end,
                    text: raw[mark..].to_owned(),
                });
            }
        }
        soft = lines.last_mut().is_some_and(|line| {
            let soft = line.text.ends_with('=')
                && Property::parse(&line.text).is_some_and(|line| line.quoted_printable());
            if soft {
                line.text.pop();
            }
            soft
        });
    }
    lines
}

/// One content line: `group.NAME;PARAM=a,b;PARAM="c":value`.
struct Property<'a> {
    /// Upper case, without its group.
    name: String,
    /// Each parameter value with its upper-case name. A bare value, as in
    /// `TEL;CELL:`, is a TYPE.
    params: Vec<(String, String)>,
    value: Cow<'a, str>,
}

impl<'a> Property<'a> {
    fn parse(line: &'a str) -> Option<Self> {
        let colon = split_unquoted(line, ':').next()?.len();
        let value = line.get(colon + 1..)?;
        let mut head = split_unquoted(&line[..colon], ';');
        let name = head.next()?;
        let name = name.rsplit('.').next().unwrap_or(name).to_ascii_uppercase();
        let mut params = Vec::new();
        for param in head {
            let (key, values) = param.split_once('=').unwrap_or(("TYPE", param));
            // 4.0 quotes lists: TYPE="voice,cell".
            for value in values.trim_matches('"').split(',') {
                params.push((key.to_ascii_uppercase(), value.to_owned()));
            }
        }
        let mut property = Self {
            name,
            params,
            value: value.into(),
        };
        if property.quoted_printable() {
            let bytes = decode(value, b'=');
            property.value = String::from_utf8_lossy(&bytes).into_owned().into();
        }
        Some(property)
    }

    /// 2.1 writes what is not ASCII so.
    fn quoted_printable(&self) -> bool {
        self.params
            .iter()
            .any(|(_, value)| value.eq_ignore_ascii_case("QUOTED-PRINTABLE"))
    }

    /// The value of a card's BEGIN and END.
    fn vcard(&self) -> bool {
        self.value.trim_end().eq_ignore_ascii_case("VCARD")
    }

    /// The number of a TEL that has one.
    fn phone(&self) -> Option<Phone> {
        if self.name != "TEL" {
            return None;
        }
        // 4.0 writes a tel: URI, maybe with ;ext= after the number.
        let value = self.value.trim();
        let number = value
            .get(..4)
            .filter(|scheme| scheme.eq_ignore_ascii_case("tel:"))
            .map_or(value, |_| &value[4..]);
        let number = number.split(';').next().unwrap_or(number).trim();
        (!number.is_empty()).then(|| Phone {
            number: number.to_owned(),
            kind: kind(self.param("TYPE")),
        })
    }

    fn param(&self, key: &str) -> impl Iterator<Item = &str> {
        self.params
            .iter()
            .filter(move |(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
}

/// Splits `text` at each `separator` outside double quotes.
fn split_unquoted(text: &str, separator: char) -> impl Iterator<Item = &str> {
    let mut quoted = false;
    text.split(move |c| {
        if c == '"' {
            quoted = !quoted;
        }
        c == separator && !quoted
    })
}

/// Splits a text value at each unescaped `separator`, keeping the escapes.
fn split_escaped(text: &str, separator: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut start, mut escaped) = (0, false);
    for (at, c) in text.char_indices() {
        if c == separator && !escaped {
            parts.push(&text[start..at]);
            start = at + c.len_utf8();
        }
        escaped = c == '\\' && !escaped;
    }
    parts.push(&text[start..]);
    parts
}

/// A text value with `\n`, `\,`, `\;` and `\\` turned back into what they
/// stand for.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(c) => out.push(c),
            None => {}
        }
    }
    out
}

/// `text` as a text value; what `unescape` undoes.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\\' | ',' | ';' => out.extend(['\\', c]),
            c => out.push(c),
        }
    }
    out
}

#[derive(Default)]
struct Card {
    uid: Option<String>,
    full_name: String,
    /// N's five parts: family, given, additional, prefixes, suffixes.
    name: Vec<String>,
    phones: Vec<Phone>,
    photo: Option<Vec<u8>>,
}

impl Card {
    fn take(&mut self, property: Property) {
        match property.name.as_str() {
            "UID" => {
                let uid = unescape(&property.value).trim().to_owned();
                self.uid = (!uid.is_empty()).then_some(uid);
            }
            "FN" => self.full_name = unescape(&property.value).trim().to_owned(),
            "N" => {
                self.name = split_escaped(&property.value, ';')
                    .into_iter()
                    .map(|part| {
                        let values = split_escaped(part, ',').into_iter().map(unescape);
                        values.collect::<Vec<_>>().join(" ").trim().to_owned()
                    })
                    .collect()
            }
            "TEL" => self.phones.extend(property.phone()),
            "PHOTO" if self.photo.is_none() => self.photo = photo(&property),
            _ => {}
        }
    }

    fn finish(self) -> Option<Contact> {
        let name = if self.full_name.is_empty() {
            // Prefixes, given, additional, family, suffixes.
            [3, 1, 2, 0, 4]
                .iter()
                .filter_map(|&i| self.name.get(i).filter(|part| !part.is_empty()))
                .cloned()
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            self.full_name
        };
        (!name.is_empty()).then_some(Contact {
            uid: self.uid,
            name,
            phones: self.phones,
            photo: self.photo,
            file: None,
        })
    }
}

/// A number's kind from its TYPE values; voice, text, pref and the like say
/// nothing about it.
fn kind<'a>(types: impl Iterator<Item = &'a str>) -> Kind {
    let types: Vec<String> = types.map(str::to_ascii_lowercase).collect();
    let has = |names: &[&str]| types.iter().any(|t| names.contains(&t.as_str()));
    if has(&["fax"]) {
        Kind::Fax
    } else if has(&["pager"]) {
        Kind::Pager
    } else if has(&["cell", "mobile", "iphone"]) {
        Kind::Mobile
    } else if has(&["work"]) {
        Kind::Work
    } else if has(&["home"]) {
        Kind::Home
    } else if has(&["main"]) {
        Kind::Main
    } else {
        Kind::Other
    }
}

/// The largest file a PHOTO names that is read.
const LARGEST_PHOTO: u64 = 8 * 1024 * 1024;

/// A PHOTO's bytes: base64 in the card (3.0's ENCODING=b, 4.0's data: URI),
/// or the file a file: URI names. Web URIs are not fetched.
fn photo(property: &Property) -> Option<Vec<u8>> {
    let value = property.value.trim();
    let encoded = if let Some(data) = value.strip_prefix("data:") {
        Some(data.split_once(',')?.1)
    } else if property
        .param("ENCODING")
        .any(|e| e.eq_ignore_ascii_case("b") || e.eq_ignore_ascii_case("base64"))
    {
        Some(value)
    } else {
        None
    };
    if let Some(encoded) = encoded {
        let encoded: String = encoded.split_ascii_whitespace().collect();
        return BASE64.decode(encoded).ok();
    }
    let path = value.strip_prefix("file://")?;
    let path = path.strip_prefix("localhost").unwrap_or(path);
    photo_file(&PathBuf::from(OsString::from_vec(percent_decode(path))))
}

/// The bytes of the file `path`, which a card from anywhere may name: only
/// a plain one, and not beyond `LARGEST_PHOTO`.
fn photo_file(path: &Path) -> Option<Vec<u8>> {
    // A pipe or a device may never end.
    if !std::fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(LARGEST_PHOTO + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= LARGEST_PHOTO).then_some(bytes)
}

/// A URI path with its `%XX` escapes decoded.
pub fn percent_decode(path: &str) -> Vec<u8> {
    decode(path, b'%')
}

/// `text` with the bytes written as `mark` and two hex digits decoded.
fn decode(text: &str, mark: u8) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|hex| u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok());
        match (bytes[i], hex) {
            (found, Some(byte)) if found == mark => {
                out.push(byte);
                i += 3;
            }
            (byte, _) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_three_card_with_folded_lines_and_escapes() {
        let cards = parse(
            "BEGIN:VCARD\r\n\
             VERSION:3.0\r\n\
             FN:Mario Rossi\\, jr.\r\n\
             N:Rossi;Mario;;;jr.\r\n\
             item1.TEL;TYPE=CELL,VOICE:+39 351\r\n \
             851 3652\r\n\
             TEL;TYPE=HOME;TYPE=VOICE:02 1234 5678\r\n\
             TEL;WORK:02 8765 4321\r\n\
             TEL;TYPE=WORK,FAX:02 0000 0000\r\n\
             NOTE:first\\nsecond\\; third\r\n\
             END:VCARD\r\n",
        );
        assert_eq!(cards.len(), 1);
        let card = &cards[0];
        assert_eq!(card.name, "Mario Rossi, jr.");
        let phones: Vec<(&str, Kind)> = card
            .phones
            .iter()
            .map(|p| (p.number.as_str(), p.kind))
            .collect();
        assert_eq!(
            phones,
            [
                ("+39 351851 3652", Kind::Mobile),
                ("02 1234 5678", Kind::Home),
                ("02 8765 4321", Kind::Work),
                ("02 0000 0000", Kind::Fax),
            ]
        );
        assert_eq!(card.photo, None);
    }

    #[test]
    fn reads_a_four_card_with_tel_uris() {
        let cards = parse(
            "BEGIN:VCARD\n\
             VERSION:4.0\n\
             FN:Ada Lovelace\n\
             TEL;VALUE=uri;PREF=1;TYPE=\"voice,cell\":tel:+44-20-7946-0958\n\
             TEL;VALUE=uri;TYPE=work:tel:+44-20-7946-0000;ext=12\n\
             TEL:tel:4040\n\
             END:VCARD\n",
        );
        let numbers: Vec<(&str, Kind)> = cards[0]
            .phones
            .iter()
            .map(|p| (p.number.as_str(), p.kind))
            .collect();
        assert_eq!(
            numbers,
            [
                ("+44-20-7946-0958", Kind::Mobile),
                ("+44-20-7946-0000", Kind::Work),
                ("4040", Kind::Other),
            ]
        );
    }

    #[test]
    fn names_from_n_when_fn_is_missing_and_skips_nameless_cards() {
        let cards = parse(
            "BEGIN:VCARD\nVERSION:3.0\nN:Hopper;Grace;Brewster\\, M.;Dr.;\nEND:VCARD\n\
             BEGIN:VCARD\nVERSION:3.0\nTEL:123\nEND:VCARD\n\
             BEGIN:VCARD\nVERSION:3.0\nFN:  \nN:;;;;\nEND:VCARD\n",
        );
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].name, "Dr. Grace Brewster, M. Hopper");
    }

    #[test]
    fn reads_photos_inline_and_from_files() {
        // "PNG!" in base64, folded the way a writer wraps at 75 characters.
        let cards = parse(
            "BEGIN:VCARD\nVERSION:3.0\nFN:Three\nPHOTO;ENCODING=b;TYPE=PNG:UE5\n HIQ==\nEND:VCARD\n\
             BEGIN:VCARD\nVERSION:4.0\nFN:Four\nPHOTO:data:image/png;base64,UE5HIQ==\nEND:VCARD\n\
             BEGIN:VCARD\nVERSION:4.0\nFN:Web\nPHOTO:https://example.org/a.jpg\nEND:VCARD\n",
        );
        assert_eq!(cards[0].photo.as_deref(), Some(&b"PNG!"[..]));
        assert_eq!(cards[1].photo.as_deref(), Some(&b"PNG!"[..]));
        assert_eq!(cards[2].photo, None);

        let dir = std::env::temp_dir().join(format!("denial-contacts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a photo.jpg");
        std::fs::write(&file, b"JPEG").unwrap();
        let uri = format!("file://{}", dir.display()).replace(' ', "%20") + "/a%20photo.jpg";
        let cards = parse(&format!(
            "BEGIN:VCARD\nVERSION:3.0\nFN:File\nPHOTO;VALUE=uri:{uri}\nEND:VCARD\n"
        ));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(cards[0].photo.as_deref(), Some(&b"JPEG"[..]));
    }

    /// A card from anywhere may name anything as its photo.
    #[test]
    fn a_photo_is_a_plain_file_of_a_size() {
        let dir = std::env::temp_dir().join(format!("denial-photo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (most, more, pipe) = (dir.join("most"), dir.join("more"), dir.join("pipe"));
        let sized = |path: &Path, size| File::create(path).unwrap().set_len(size).unwrap();
        sized(&most, LARGEST_PHOTO);
        sized(&more, LARGEST_PHOTO + 1);
        let name = std::ffi::CString::new(pipe.to_str().unwrap()).unwrap();
        // SAFETY: `name` is a string with its end, and lives through the call.
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        let photo = |path: &Path| {
            let card = format!(
                "BEGIN:VCARD\nVERSION:4.0\nFN:File\nPHOTO:file://{}\nEND:VCARD\n",
                path.display()
            );
            // On its own thread: reading the pipe would never end.
            let (said, hears) = std::sync::mpsc::channel();
            std::thread::spawn(move || said.send(parse(&card).remove(0).photo));
            let wait = std::time::Duration::from_secs(20);
            hears.recv_timeout(wait).expect("reading it ends")
        };
        assert_eq!(photo(&most).unwrap().len() as u64, LARGEST_PHOTO);
        assert!(photo(&more).is_none());
        assert_eq!(photo(Path::new("/dev/null")), None);
        assert_eq!(photo(&dir), None);
        assert_eq!(photo(&pipe), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn takes_every_card_in_a_file() {
        let text = "BEGIN:VCARD\nFN:A\nEND:VCARD\nBEGIN:vcard\nFN:B\nEND:vcard\n";
        let names: Vec<String> = parse(text).into_iter().map(|c| c.name).collect();
        assert_eq!(names, ["A", "B"]);
    }
}
