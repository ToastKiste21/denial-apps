//! Writing the contacts folder: a file of cards taken in, a contact made,
//! and one changed in the card it is in. What this library does not know of
//! a card stays as its writer left it.

use std::collections::HashSet;
use std::fs::{DirBuilder, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::vcard::{self, Block};
use crate::{Contact, Phone, cards, dialable, hidden, is_card};

/// Files taken in are kept here, one level under the contacts folder.
const IMPORTED: &str = "import";
/// In there, which of those taken in the user deleted: a hash of the UID a
/// line. Hidden, so no reader takes it for a card.
const DELETED: &str = ".deleted";
/// More than any address book with its pictures; a larger file is no such.
const LARGEST: u64 = 32 << 20;
/// Files offered, the newest.
const OFFERED: usize = 20;

/// Why the contacts were left as they were.
#[derive(Debug)]
pub enum Failure {
    /// The file holds more than an address book does.
    TooLarge,
    /// The file holds no contact.
    NoContacts,
    /// A contact needs a name.
    NoName,
    /// This is no phone number.
    Number,
    /// The card is not as it was read: another program wrote it since.
    Changed,
    Io(io::Error),
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Failure::Io(error)
    }
}

/// What a contact is to be: the part of a card the apps let one edit.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub name: String,
    pub phones: Vec<Phone>,
}

/// What `import` took in.
#[derive(Debug, PartialEq)]
pub struct Imported {
    pub contacts: usize,
    /// Cards without a name or without an end.
    pub left_out: usize,
    /// Cards of contacts that were deleted here before.
    pub deleted: usize,
}

/// A file that can be taken in.
#[derive(Clone, Debug, PartialEq)]
pub struct Offered {
    pub path: PathBuf,
    pub modified: SystemTime,
}

/// The vCard files in the user's Downloads and Documents, newest first.
pub fn offered() -> Vec<Offered> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return Vec::new();
    };
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|path| !path.is_empty())
        .map_or_else(|| home.join(".config"), PathBuf::from);
    let dirs = std::fs::read_to_string(config.join("user-dirs.dirs")).unwrap_or_default();
    offered_in(&[
        user_dir(&dirs, "XDG_DOWNLOAD_DIR", "Downloads", &home),
        user_dir(&dirs, "XDG_DOCUMENTS_DIR", "Documents", &home),
    ])
}

/// The folder `key` names in the text of `user-dirs.dirs`, else `fallback`
/// in `home`.
fn user_dir(dirs: &str, key: &str, fallback: &str, home: &Path) -> PathBuf {
    dirs.lines()
        .filter_map(|line| line.trim().split_once('='))
        .filter(|(name, _)| *name == key)
        .find_map(|(_, value)| {
            let value = value.trim().trim_matches('"');
            match value.strip_prefix("$HOME") {
                Some(rest) => Some(home.join(rest.trim_start_matches('/'))),
                None => value.starts_with('/').then(|| PathBuf::from(value)),
            }
        })
        .unwrap_or_else(|| home.join(fallback))
}

fn offered_in(folders: &[PathBuf]) -> Vec<Offered> {
    let mut files: Vec<Offered> = folders
        .iter()
        .flat_map(|folder| std::fs::read_dir(folder).into_iter().flatten().flatten())
        .filter(|entry| !hidden(&entry.file_name()) && is_card(&entry.path()))
        .filter_map(|entry| {
            let path = entry.path();
            // Through a link, too; never a folder or a pipe.
            let about = std::fs::metadata(&path).ok()?;
            about.is_file().then(|| Offered {
                modified: about.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                path,
            })
        })
        .collect();
    files.sort_by(|a, b| b.modified.cmp(&a.modified).then(a.path.cmp(&b.path)));
    // Both names can be the same folder.
    files.dedup_by(|a, b| a.path == b.path);
    files.truncate(OFFERED);
    files
}

/// Takes the contacts in `file` into `folder`. A card without a UID gets one
/// made from what is in it, so a contact in two files is still one. A file of
/// the same name taken in again brings its contacts up to date; those only
/// the earlier one had stay, as many an address book is named contacts.vcf.
/// A contact deleted here stays away, unless all in the file were: then it is
/// them the user wants back.
pub fn import(file: &Path, folder: &Path) -> Result<Imported, Failure> {
    let text = read(file)?;
    let begun = vcard::begun(&text);
    let found: Vec<(String, String)> = vcard::blocks(&text)
        .into_iter()
        .filter_map(|block| {
            Some(match block.contact.as_ref()?.uid.clone() {
                Some(uid) => (uid, block.text),
                None => {
                    let uid = made_uid(&block);
                    let card = vcard::with_uid(&block.text, &uid);
                    (uid, card)
                }
            })
        })
        .collect();
    if found.is_empty() {
        return Err(Failure::NoContacts);
    }
    let imported = folder.join(IMPORTED);
    let marks = imported.join(DELETED);
    let mut gone = deleted_before(&marks)?;
    let wanted_back = found.iter().all(|(uid, _)| gone.contains(&mark(uid)));
    let mut cards = String::new();
    let mut contacts = 0;
    let mut uids = HashSet::new();
    for (uid, card) in &found {
        if !wanted_back && gone.contains(&mark(uid)) {
            continue;
        }
        contacts += 1;
        push_card(&mut cards, card);
        uids.insert(uid.clone());
    }
    let name = file.file_name().ok_or(Failure::NoContacts)?;
    make_folder(&imported)?;
    let target = imported.join(name);
    // What cannot be read is not written over.
    let earlier = match std::fs::read(&target) {
        Ok(bytes) => decoded(bytes),
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error.into()),
    };
    for block in vcard::blocks(&earlier) {
        let uid = block.contact.as_ref().and_then(|c| c.uid.as_ref());
        if uid.is_none_or(|uid| !uids.contains(uid)) {
            push_card(&mut cards, &block.text);
        }
    }
    write(&target, &cards)?;
    if wanted_back {
        gone.retain(|gone| !found.iter().any(|(uid, _)| mark(uid) == *gone));
        write(&marks, &gone.concat())?;
    }
    Ok(Imported {
        contacts,
        left_out: begun.saturating_sub(found.len()),
        deleted: found.len() - contacts,
    })
}

/// The line that says the contact `uid` was deleted.
fn mark(uid: &str) -> String {
    format!("{:016x}\n", hash([uid]))
}

fn deleted_before(marks: &Path) -> Result<Vec<String>, Failure> {
    match std::fs::read_to_string(marks) {
        Ok(text) => Ok(text.lines().map(|line| format!("{line}\n")).collect()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error.into()),
    }
}

/// Deletes `was`, as it was read from `folder`: its card in every file there,
/// for the one another card hid would show in its place. Every other card
/// stays as it is; a file without any goes.
pub fn delete(folder: &Path, was: &Contact) -> Result<(), Failure> {
    let shown = was.file.as_ref().ok_or(Failure::Changed)?;
    // The shown one last: should a write fail, the contact is still there.
    let mut files = cards(folder);
    files.retain(|file| file != shown && was.uid.is_some());
    files.push(shown.clone());
    let mut rest = Vec::new();
    let mut taken_in = false;
    for file in files {
        let bytes = match std::fs::read(&file) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound && file == *shown => {
                return Err(Failure::Changed);
            }
            Err(error) => return Err(error.into()),
        };
        let text = match String::from_utf8(bytes) {
            Ok(text) => text,
            // Written back as it was read, or not at all.
            Err(_) if file == *shown => return Err(Failure::Changed),
            Err(error) => {
                let lossy = String::from_utf8_lossy(error.as_bytes()).into_owned();
                let mut there = vcard::parse(&lossy).into_iter();
                if there.any(|contact| contact.uid == was.uid) {
                    return Err(Failure::Changed);
                }
                continue;
            }
        };
        let mut blocks = vcard::blocks(&text);
        blocks.retain(|block| {
            block.contact.as_ref().is_some_and(|contact| {
                if was.uid.is_some() {
                    contact.uid == was.uid
                } else {
                    (&contact.uid, &contact.name, &contact.phones)
                        == (&None, &was.name, &was.phones)
                }
            })
        });
        if was.uid.is_none() {
            blocks.truncate(1);
        }
        if blocks.is_empty() {
            if file == *shown {
                return Err(Failure::Changed);
            }
            continue;
        }
        let mut left = String::with_capacity(text.len());
        let mut at = 0;
        for block in &blocks {
            left.push_str(&text[at..block.range.start]);
            at = block.range.end;
        }
        left.push_str(&text[at..]);
        taken_in |= file.parent() == Some(&folder.join(IMPORTED));
        rest.push((file, left));
    }
    if taken_in && let Some(uid) = &was.uid {
        let marks = folder.join(IMPORTED).join(DELETED);
        let mut gone = deleted_before(&marks)?;
        if !gone.contains(&mark(uid)) {
            gone.push(mark(uid));
            write(&marks, &gone.concat())?;
        }
    }
    for (file, left) in rest {
        if left
            .trim_matches(['\u{feff}', '\r', '\n', ' ', '\t'])
            .is_empty()
        {
            std::fs::remove_file(&file)?;
        } else {
            // The file itself, not a link to it.
            write(&std::fs::canonicalize(&file)?, &left)?;
        }
    }
    Ok(())
}

/// Adds `card` to `cards`, on lines of its own.
fn push_card(cards: &mut String, card: &str) {
    cards.push_str(card);
    if !cards.ends_with('\n') {
        cards.push_str("\r\n");
    }
}

/// Makes a contact in `folder`; its UID.
pub fn create(folder: &Path, draft: &Draft) -> Result<String, Failure> {
    let draft = checked(draft, &[])?;
    let uid = std::fs::read_to_string("/proc/sys/kernel/random/uuid")?;
    let uid = uid.trim();
    make_folder(folder)?;
    write(
        &folder.join(format!("{uid}.vcf")),
        &vcard::write(uid, &draft),
    )?;
    Ok(uid.to_owned())
}

/// Changes `was`, as it was read from `folder`, to `draft`. It changes in
/// its own file, where a sync looks for it; one that was taken in moves to a
/// file of its own instead, so taking its file in again does not undo this.
pub fn change(folder: &Path, was: &Contact, draft: &Draft) -> Result<(), Failure> {
    let draft = checked(draft, &was.phones)?;
    let file = was.file.as_ref().ok_or(Failure::Changed)?;
    let text = std::fs::read(file).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => Failure::Changed,
        _ => Failure::Io(error),
    })?;
    // Written back as it was read, or not at all.
    let text = String::from_utf8(text).map_err(|_| Failure::Changed)?;
    let blocks = vcard::blocks(&text);
    let block = blocks
        .iter()
        .find(|block| {
            block.contact.as_ref().is_some_and(|contact| {
                (&contact.uid, &contact.name, &contact.phones) == (&was.uid, &was.name, &was.phones)
            })
        })
        .ok_or(Failure::Changed)?;
    let card = vcard::rewrite(&block.text, was, &draft);
    if let Some(uid) = &was.uid
        && file.parent() == Some(&folder.join(IMPORTED))
    {
        let own = folder.join(format!("{:016x}.vcf", hash([uid.as_str()])));
        if own.exists() {
            return Err(Failure::Changed);
        }
        return Ok(write(&own, &card)?);
    }
    let mut changed = String::with_capacity(text.len() + card.len());
    changed.push_str(&text[..block.range.start]);
    changed.push_str(&card);
    changed.push_str(&text[block.range.end..]);
    // The file itself, not a link to it.
    Ok(write(&std::fs::canonicalize(file)?, &changed)?)
}

/// `draft` as it is written: trimmed, without empty numbers. A number is one
/// that can be called, or was in the card before.
fn checked(draft: &Draft, before: &[Phone]) -> Result<Draft, Failure> {
    let plain = |text: &str| {
        let text: String = text
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        text.trim().to_owned()
    };
    let name = plain(&draft.name);
    if name.is_empty() {
        return Err(Failure::NoName);
    }
    let mut phones = Vec::new();
    for phone in &draft.phones {
        let number = plain(&phone.number);
        if number.is_empty() {
            continue;
        }
        if dialable(&number).is_none() && !before.iter().any(|phone| phone.number == number) {
            return Err(Failure::Number);
        }
        phones.push(Phone {
            number,
            kind: phone.kind,
        });
    }
    Ok(Draft { name, phones })
}

/// The text of a file to take in, which another system may have written.
fn read(file: &Path) -> Result<String, Failure> {
    // A pipe with such a name would never end.
    if !std::fs::metadata(file)?.is_file() {
        return Err(Failure::NoContacts);
    }
    let mut bytes = Vec::new();
    File::open(file)?
        .take(LARGEST + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LARGEST {
        return Err(Failure::TooLarge);
    }
    Ok(decoded(bytes))
}

fn decoded(bytes: Vec<u8>) -> String {
    match String::from_utf8(bytes) {
        Ok(text) => text,
        // Old phones write Latin-1, whose bytes are the first characters.
        Err(error) => error.as_bytes().iter().copied().map(char::from).collect(),
    }
}

/// The UID of a card that came without: the same for the same card.
fn made_uid(block: &Block) -> String {
    let lines = vcard::lines(&block.text);
    let lasting = lines
        .iter()
        .map(|line| line.text.trim_end())
        .filter(|line| !line.to_ascii_uppercase().starts_with("REV"));
    format!("denial-{:016x}", hash(lasting))
}

/// FNV-1a, which gives the same on every system and in every version.
fn hash<'a>(parts: impl IntoIterator<Item = &'a str>) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for part in parts {
        for byte in part.bytes().chain(*b"\n") {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

/// Contacts are the user's alone.
fn make_folder(folder: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(folder)
}

/// Writes `path` whole or not at all, for the user alone. The file it is
/// written to first is hidden, so no reader takes it for a card.
fn write(path: &Path, text: &str) -> io::Result<()> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let temporary = path.with_file_name(format!(".{name}.{}", std::process::id()));
    // Left by one that was killed.
    let _ = std::fs::remove_file(&temporary);
    let written = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temporary)
        .and_then(|mut file| {
            file.write_all(text.as_bytes())?;
            file.sync_all()
        })
        .and_then(|()| std::fs::rename(&temporary, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    written
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::{Contacts, Kind};

    struct Place(PathBuf);

    impl Place {
        fn new(name: &str) -> Self {
            let place =
                std::env::temp_dir().join(format!("contacts-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&place);
            std::fs::create_dir_all(&place).unwrap();
            Self(place)
        }

        fn file(&self, name: &str, text: impl AsRef<[u8]>) -> PathBuf {
            let path = self.0.join(name);
            std::fs::write(&path, text).unwrap();
            path
        }

        fn folder(&self) -> PathBuf {
            self.0.join("share/contacts")
        }

        fn names(&self) -> Vec<String> {
            let contacts = Contacts::load(&self.folder());
            contacts.all().iter().map(|c| c.name.clone()).collect()
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn phone(number: &str, kind: Kind) -> Phone {
        Phone {
            number: number.into(),
            kind,
        }
    }

    fn mode(path: &Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    const TWO: &str = "\u{feff}BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Jörg Müßig\r\n\
        TEL;TYPE=CELL:030 23125123\r\nEND:VCARD\r\n\
        BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Zoë\r\nUID:zoe\r\nEND:VCARD\r\n";

    #[test]
    fn a_file_is_taken_in_once_however_often() {
        let place = Place::new("import");
        let file = place.file("alle.vcf", TWO);
        let both = Imported {
            contacts: 2,
            left_out: 0,
            deleted: 0,
        };
        assert_eq!(import(&file, &place.folder()).unwrap(), both);
        assert_eq!(import(&file, &place.folder()).unwrap(), both);
        assert_eq!(place.names(), ["Jörg Müßig", "Zoë"]);
        // As a browser names the second download, and with another REV.
        let again = TWO.replace("FN:J", "REV:2026\r\nFN:J");
        import(&place.file("alle(1).vcf", again), &place.folder()).unwrap();
        assert_eq!(place.names(), ["Jörg Müßig", "Zoë"]);

        let imported = place.folder().join(IMPORTED);
        assert_eq!(mode(&imported), 0o700);
        assert_eq!(mode(&place.folder()), 0o700);
        assert_eq!(mode(&imported.join("alle.vcf")), 0o600);
        // Nothing half written stays behind.
        assert_eq!(std::fs::read_dir(&imported).unwrap().count(), 2);
    }

    #[test]
    fn another_file_of_the_same_name_takes_no_contact_away() {
        let place = Place::new("same-name");
        let folder = place.folder();
        let card = |rest: &str| format!("BEGIN:VCARD\r\nVERSION:3.0\r\n{rest}\r\nEND:VCARD\r\n");
        let take = |text: &str| {
            let taken = import(&place.file("contacts.vcf", text), &folder).unwrap();
            assert_eq!(taken.left_out, 0);
            taken.contacts
        };
        // Without a UID, as Android writes them, and with one; the last line
        // without its end.
        let first = card("FN:Anna") + card("UID:b\r\nFN:Bea").trim_end();
        let second = card("UID:c\r\nFN:Ben");
        assert_eq!(take(&first), 2);
        assert_eq!(take(&second), 1);
        assert_eq!(place.names(), ["Anna", "Bea", "Ben"]);

        // Either again adds nothing.
        let kept = folder.join(IMPORTED).join("contacts.vcf");
        let size = std::fs::metadata(&kept).unwrap().len();
        take(&first);
        take(&second);
        assert_eq!(place.names(), ["Anna", "Bea", "Ben"]);
        assert_eq!(std::fs::metadata(&kept).unwrap().len(), size);

        // A later export brings its contacts up to date.
        take(&card("UID:b\r\nFN:Bea Neu"));
        assert_eq!(place.names(), ["Anna", "Bea Neu", "Ben"]);
        assert_eq!(std::fs::read_dir(folder.join(IMPORTED)).unwrap().count(), 1);
    }

    #[test]
    fn broken_files_bring_what_is_whole_or_nothing() {
        let place = Place::new("broken");
        let cut = TWO.trim_end().trim_end_matches("END:VCARD");
        let taken = import(&place.file("cut.vcf", cut), &place.folder()).unwrap();
        assert_eq!((taken.contacts, taken.left_out), (1, 1));
        assert_eq!(place.names(), ["Jörg Müßig"]);

        for (name, text) in [("page.vcf", "<html>"), ("empty.vcf", "")] {
            let taken = import(&place.file(name, text), &place.folder());
            assert!(matches!(taken, Err(Failure::NoContacts)));
        }
        let large = place.file("large.vcf", "");
        let file = File::options().write(true).open(&large).unwrap();
        file.set_len(LARGEST + 1).unwrap();
        assert!(matches!(
            import(&large, &place.folder()),
            Err(Failure::TooLarge)
        ));
        assert_eq!(place.names(), ["Jörg Müßig"]);
    }

    #[test]
    fn old_phones_umlauts_come_through() {
        let place = Place::new("old");
        let quoted = "BEGIN:VCARD\r\nVERSION:2.1\r\n\
            N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:M=C3=BCller;J=C3=B6rg;;;\r\n\
            FN;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:J=C3=B6rg=20=\r\nM=C3=BCller\r\n\
            TEL;CELL:03023125123\r\nEND:VCARD\r\n";
        import(&place.file("android.vcf", quoted), &place.folder()).unwrap();
        let latin = b"BEGIN:VCARD\r\nFN:Bj\xf6rn\r\nEND:VCARD\r\n";
        import(&place.file("latin.vcf", latin), &place.folder()).unwrap();
        assert_eq!(place.names(), ["Björn", "Jörg Müller"]);
    }

    #[test]
    fn a_contact_is_made_and_changed() {
        let place = Place::new("make");
        let folder = place.folder();
        let mut draft = Draft {
            name: " Ada; Countess, of \\ Lovelace ".into(),
            phones: vec![
                phone("+44 20 7946 0958", Kind::Mobile),
                phone("", Kind::Home),
                phone("4040", Kind::Other),
            ],
        };
        let uid = create(&folder, &draft).unwrap();
        assert_eq!(mode(&folder.join(format!("{uid}.vcf"))), 0o600);
        let contacts = Contacts::load(&folder);
        let made = &contacts.all()[0];
        assert_eq!(made.uid.as_deref(), Some(uid.as_str()));
        assert_eq!(made.name, "Ada; Countess, of \\ Lovelace");
        draft.phones.remove(1);
        assert_eq!(made.phones, draft.phones);

        for kind in Kind::ALL {
            draft.phones = vec![phone("4040", kind)];
            let was = &Contacts::load(&folder).all()[0].clone();
            change(&folder, was, &draft).unwrap();
            assert_eq!(Contacts::load(&folder).all()[0].phones, draft.phones);
        }
        draft.phones = vec![phone("*21#", Kind::Mobile)];
        assert!(matches!(create(&folder, &draft), Err(Failure::Number)));
        draft.name = " ".into();
        assert!(matches!(create(&folder, &draft), Err(Failure::NoName)));
    }

    #[test]
    fn a_change_keeps_the_rest_of_the_card_and_the_file() {
        let place = Place::new("change");
        let folder = place.folder();
        std::fs::create_dir_all(folder.join("cloud")).unwrap();
        let file = folder.join("cloud/all.vcf");
        let before = "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:First\r\nEND:VCARD\r\n\
            BEGIN:VCARD\r\nVERSION:3.0\r\nUID:x\r\nFN:Second One\r\nN:One;Second;;;\r\n\
            TEL;TYPE=CELL;PREF=1:0351 1\r\nitem1.TEL;TYPE=HOME:0351\r\n  2\r\n\
            EMAIL:a@example.org\r\nREV:2020\r\nNOTE:long\r\n  text\r\nEND:VCARD\r\n\r\n";
        std::fs::write(&file, before).unwrap();
        let contacts = Contacts::load(&folder);
        let was = &contacts.all()[1];
        let draft = Draft {
            name: was.name.clone(),
            phones: vec![was.phones[0].clone(), phone("0351 3", Kind::Work)],
        };
        change(&folder, was, &draft).unwrap();
        let after = before
            .replace(
                "item1.TEL;TYPE=HOME:0351\r\n  2\r\n",
                "TEL;TYPE=WORK:0351 3\r\n",
            )
            .replace("REV:2020\r\n", "");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), after);

        // What was read is no longer what is there.
        assert!(matches!(
            change(&folder, was, &draft),
            Err(Failure::Changed)
        ));

        let was = &Contacts::load(&folder).all()[1].clone();
        let draft = Draft {
            name: "Second Two".into(),
            phones: Vec::new(),
        };
        change(&folder, was, &draft).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("FN:Second Two\r\nN:Two;Second;;;\r\n"));
        assert!(!text.contains("One") && !text.contains("TEL"));
        assert!(text.contains("EMAIL:a@example.org\r\n"));
    }

    #[test]
    fn taking_a_file_in_again_does_not_undo_a_change() {
        let place = Place::new("again");
        let folder = place.folder();
        let file = place.file("alle.vcf", TWO);
        import(&file, &folder).unwrap();
        let was = &Contacts::load(&folder).all()[0].clone();
        let draft = Draft {
            name: "Jörg Neu".into(),
            phones: was.phones.clone(),
        };
        change(&folder, was, &draft).unwrap();
        assert_eq!(place.names(), ["Jörg Neu", "Zoë"]);
        import(&file, &folder).unwrap();
        assert_eq!(place.names(), ["Jörg Neu", "Zoë"]);
        // And its own file takes the next change.
        let was = &Contacts::load(&folder).all()[0].clone();
        let draft = Draft {
            name: "Jörg Alt".into(),
            phones: Vec::new(),
        };
        change(&folder, was, &draft).unwrap();
        assert_eq!(place.names(), ["Jörg Alt", "Zoë"]);
    }

    #[test]
    fn one_contact_goes_and_the_others_stay_byte_for_byte() {
        let place = Place::new("delete");
        let folder = place.folder();
        std::fs::create_dir_all(folder.join("cloud")).unwrap();
        let file = folder.join("cloud/all.vcf");
        let card = |name: &str, more: &str| {
            format!("BEGIN:VCARD\r\nVERSION:3.0\r\nFN:{name}\r\n{more}END:VCARD\r\n")
        };
        let first = card("Ada", "UID:a\r\nNOTE:long\r\n  text\r\n") + "\r\n";
        let last = card("Cleo", "X-OWN:1\r\n");
        std::fs::write(&file, format!("{first}{}{last}", card("Bea", ""))).unwrap();
        let contacts = Contacts::load(&folder);
        let was = &contacts.all()[1];
        assert_eq!(was.name, "Bea");
        delete(&folder, was).unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            first.clone() + &last
        );
        // Gone already.
        assert!(matches!(delete(&folder, was), Err(Failure::Changed)));
        delete(&folder, &contacts.all()[0]).unwrap();
        delete(&folder, &contacts.all()[2]).unwrap();
        assert!(!file.exists());
    }

    #[test]
    fn a_deleted_contact_does_not_come_back_by_itself() {
        let place = Place::new("gone");
        let folder = place.folder();
        let file = place.file("alle.vcf", TWO);
        import(&file, &folder).unwrap();
        // Changed, it is in a file of its own and still in the one taken in.
        let was = Contacts::load(&folder).all()[0].clone();
        let draft = Draft {
            name: "Jörg Neu".into(),
            phones: was.phones.clone(),
        };
        change(&folder, &was, &draft).unwrap();
        delete(&folder, &Contacts::load(&folder).all()[0]).unwrap();
        assert_eq!(place.names(), ["Zoë"]);
        let again = import(&file, &folder).unwrap();
        assert_eq!((again.contacts, again.left_out, again.deleted), (1, 0, 1));
        assert_eq!(place.names(), ["Zoë"]);
        // Taken in alone, it is wanted.
        let alone = &TWO[..TWO.find("BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Zoë").unwrap()];
        let alone = place.file("joerg.vcf", alone);
        assert_eq!(import(&alone, &folder).unwrap().contacts, 1);
        assert_eq!(place.names(), ["Jörg Müßig", "Zoë"]);
        import(&file, &folder).unwrap();
        assert_eq!(place.names(), ["Jörg Müßig", "Zoë"]);
    }

    #[test]
    fn offers_the_vcard_files_newest_first() {
        let place = Place::new("offer");
        for (name, age) in [("old.vcf", 100), ("new.VCF", 1), (".hidden.vcf", 1)] {
            let path = place.file(name, TWO);
            let then = SystemTime::now() - std::time::Duration::from_secs(age);
            File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(then)
                .unwrap();
        }
        place.file("other.pdf", "");
        std::fs::create_dir(place.0.join("folder.vcf")).unwrap();
        let files = offered_in(&[place.0.clone(), place.0.clone(), place.0.join("none")]);
        let names: Vec<_> = files
            .iter()
            .map(|file| file.path.file_name().unwrap().to_str().unwrap())
            .collect();
        assert_eq!(names, ["new.VCF", "old.vcf"]);
    }

    #[test]
    fn finds_the_users_folders() {
        let dirs = "# made\nXDG_DOWNLOAD_DIR=\"$HOME/Geladen\"\nXDG_DOCUMENTS_DIR=\"/srv/d\"\n";
        let home = Path::new("/h");
        let dir = |key| user_dir(dirs, key, "Else", home);
        assert_eq!(dir("XDG_DOWNLOAD_DIR"), Path::new("/h/Geladen"));
        assert_eq!(dir("XDG_DOCUMENTS_DIR"), Path::new("/srv/d"));
        assert_eq!(dir("XDG_MUSIC_DIR"), Path::new("/h/Else"));
    }
}
