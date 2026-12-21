//! What an 802.1X network takes to sign in: the method, the check of the
//! server's certificate and who signs in, as the sign-in form asks for
//! them and NetworkManager keeps them, and the checks the form makes
//! before anything goes to NetworkManager.
//!
//! Secrets travel apart from the rest, in `EapSecrets`, which can be
//! neither printed nor copied, and lives only from the form's Connect to
//! the call that hands it to NetworkManager.

use std::io::Read;
use std::path::Path;

/// The system's certificate authorities, in one file: "Use system
/// certificates" points NetworkManager there.
pub const SYSTEM_CERTIFICATES: &str = "/etc/ssl/certs/ca-certificates.crt";

/// Where systems keep the certificate authorities they trust: the same
/// public ones as the bundle, so a file or folder from here checks no more
/// than "Use system certificates" does, and needs the domain as it does.
const SYSTEM_STORES: [&str; 8] = [
    "/etc/ssl",
    "/etc/pki",
    "/etc/ca-certificates",
    "/usr/share/ca-certificates",
    "/usr/local/share/ca-certificates",
    "/usr/share/pki",
    "/usr/lib/ssl",
    "/var/lib/ca-certificates",
];

/// The page other programs open the sign-in of a network on, followed by
/// the network's name as bytes in hex: `wifi-enterprise:4669726d61`.
pub const PAGE: &str = "wifi-enterprise:";

/// A certificate file is read this far, to see that it holds one.
const LOOK: u64 = 8192;
/// No certificate file is larger.
const LARGEST: u64 = 1 << 20;

/// How the phone and the network's sign-in server talk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// Protected EAP: a password inside a tunnel to the server.
    Peap,
    /// Tunneled TLS: as PEAP, with more ways inside.
    Ttls,
    /// A certificate of the user's own, no password.
    Tls,
    /// Another way, set up elsewhere: the form shows it and leaves it.
    Other,
}

impl Method {
    /// The methods the form offers.
    pub const OFFERED: [Method; 3] = [Method::Peap, Method::Ttls, Method::Tls];

    /// Its name, the same in every language.
    pub fn label(self) -> &'static str {
        match self {
            Method::Peap => "PEAP",
            Method::Ttls => "TTLS",
            Method::Tls => "TLS",
            Method::Other => "EAP",
        }
    }

    /// NetworkManager's name for it.
    pub(super) fn nm(self) -> Option<&'static str> {
        match self {
            Method::Peap => Some("peap"),
            Method::Ttls => Some("ttls"),
            Method::Tls => Some("tls"),
            Method::Other => None,
        }
    }

    pub(super) fn of_nm(name: &str) -> Method {
        match name {
            "peap" => Method::Peap,
            "ttls" => Method::Ttls,
            "tls" => Method::Tls,
            _ => Method::Other,
        }
    }

    /// A password goes inside a tunnel, after the second phase.
    pub fn tunnel(self) -> bool {
        matches!(self, Method::Peap | Method::Ttls)
    }

    /// The second phases it offers, as Android lists them.
    pub fn inners(self) -> &'static [Inner] {
        match self {
            Method::Peap => &[Inner::Mschapv2, Inner::Gtc],
            Method::Ttls => &[Inner::Pap, Inner::Mschap, Inner::Mschapv2, Inner::Gtc],
            Method::Tls | Method::Other => &[],
        }
    }
}

/// How the password goes to the server inside the tunnel: phase 2.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inner {
    Mschapv2,
    Mschap,
    Pap,
    Gtc,
}

impl Inner {
    /// Its name, the same in every language.
    pub fn label(self) -> &'static str {
        match self {
            Inner::Mschapv2 => "MSCHAPv2",
            Inner::Mschap => "MSCHAP",
            Inner::Pap => "PAP",
            Inner::Gtc => "GTC",
        }
    }

    pub(super) fn nm(self) -> &'static str {
        match self {
            Inner::Mschapv2 => "mschapv2",
            Inner::Mschap => "mschap",
            Inner::Pap => "pap",
            Inner::Gtc => "gtc",
        }
    }

    pub(super) fn of_nm(name: &str) -> Option<Inner> {
        match name {
            "mschapv2" => Some(Inner::Mschapv2),
            "mschap" => Some(Inner::Mschap),
            "pap" => Some(Inner::Pap),
            "gtc" => Some(Inner::Gtc),
            _ => None,
        }
    }
}

/// What the phone checks the server's certificate against.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Authority {
    /// The system's certificate authorities, with the server's domain.
    System,
    /// One certificate file, by its absolute path.
    File(String),
    /// A certificate NetworkManager keeps in the profile itself, or a folder
    /// of them, set up elsewhere: kept as it is.
    Embedded,
    /// None: any server with the network's name is taken.
    Unchecked,
}

/// A certificate or key of the user's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cert {
    /// A file, by its absolute path; it has to stay there.
    Path(String),
    /// Kept in the profile itself, set up elsewhere: kept as it is.
    Embedded,
}

/// What an 802.1X network takes, without its secrets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Eap {
    pub method: Method,
    /// Phase 2, for PEAP and TTLS.
    pub inner: Inner,
    pub authority: Authority,
    /// What the server's name has to end in, several apart by semicolons;
    /// empty for none.
    pub domain: String,
    pub identity: String,
    /// What the network sees before the tunnel, for PEAP and TTLS; empty
    /// for none.
    pub anonymous: String,
    /// The user's certificate, for TLS.
    pub certificate: Option<Cert>,
    /// Its private key, for TLS: the same file for PKCS#12.
    pub key: Option<Cert>,
    /// For TTLS: MSCHAPv2 goes inside the tunnel as an EAP method, as a
    /// profile set up elsewhere has it, and stays so.
    pub inner_eap: bool,
    /// The saved profile keeps the password with NetworkManager; one an
    /// agent keeps, or none, has to be typed again.
    pub password_kept: bool,
    /// The saved private key takes a password, kept with the profile.
    pub key_locked: bool,
    /// WPA3 Enterprise 192-bit only.
    pub suite_b: bool,
}

impl Default for Eap {
    /// What the form starts with, as Android's: PEAP, MSCHAPv2 and the
    /// system's certificates.
    fn default() -> Self {
        Self {
            method: Method::Peap,
            inner: Inner::Mschapv2,
            authority: Authority::System,
            domain: String::new(),
            identity: String::new(),
            anonymous: String::new(),
            certificate: None,
            key: None,
            inner_eap: false,
            password_kept: false,
            key_locked: false,
            suite_b: false,
        }
    }
}

impl Eap {
    /// The name of second phase `inner`, as this sign-in sends it.
    pub fn inner_label(&self, inner: Inner) -> &'static str {
        if self.method == Method::Ttls && self.inner_eap && inner == Inner::Mschapv2 {
            "EAP-MSCHAPv2"
        } else {
            inner.label()
        }
    }

    /// The server's certificate is checked, but not the name in it: any
    /// server with a certificate from the authority is taken.
    pub fn name_unchecked(&self) -> bool {
        self.authority != Authority::Unchecked && self.domain.trim().is_empty()
    }

    /// The domain cannot be left out: the server is checked against the
    /// public authorities of the system, which sign for anyone's name.
    pub fn domain_required(&self) -> bool {
        match &self.authority {
            Authority::System => true,
            Authority::File(path) => system_store(path),
            Authority::Embedded | Authority::Unchecked => false,
        }
    }

    /// The user's certificate file holds its private key too: PKCS#12.
    pub fn bundled(&self) -> bool {
        matches!((&self.certificate, &self.key), (Some(Cert::Path(a)), Some(Cert::Path(b))) if a == b)
    }

    /// Takes `method`, keeping the second phase where it offers it.
    pub fn set_method(&mut self, method: Method) {
        self.method = method;
        if !method.inners().contains(&self.inner) {
            self.inner = Inner::Mschapv2;
        }
    }

    /// Takes 192-bit only, which signs in with TLS and always checks the
    /// server.
    pub fn set_suite_b(&mut self, suite_b: bool) {
        self.suite_b = suite_b;
        if suite_b {
            self.set_method(Method::Tls);
            if self.authority == Authority::Unchecked {
                self.authority = Authority::System;
            }
        }
    }
}

/// The secrets of a sign-in, apart from the rest: no `Debug`, no `Clone`.
/// None leaves the one saved as it is.
#[derive(Default)]
pub struct EapSecrets {
    pub password: Option<String>,
    pub key_password: Option<String>,
}

/// What a certificate file holds, as far as its start tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holds {
    Pem,
    Der,
    /// A certificate with its private key: .p12 or .pfx.
    Pkcs12,
}

/// Looks at the start of the file at `path`, reading at most 8 KiB, and
/// says what it holds, or why it cannot be taken.
pub fn certificate_file(path: &Path) -> Result<Holds, &'static str> {
    const UNREADABLE: &str = "The file cannot be read";
    const NO_CERTIFICATE: &str = "This file holds no certificate";
    // NetworkManager takes an absolute path in UTF-8.
    if !path.is_absolute() || path.to_str().is_none() {
        return Err(UNREADABLE);
    }
    let about = std::fs::metadata(path).map_err(|_| UNREADABLE)?;
    if !about.is_file() {
        return Err(UNREADABLE);
    }
    if about.len() == 0 || about.len() > LARGEST {
        return Err(NO_CERTIFICATE);
    }
    let mut start = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(LOOK).read_to_end(&mut start))
        .map_err(|_| UNREADABLE)?;
    let pkcs12 = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| matches!(extension.to_ascii_lowercase().as_str(), "p12" | "pfx"));
    // PEM may have lines before its first block, as openssl writes them.
    if start.windows(11).any(|window| window == b"-----BEGIN ") {
        Ok(Holds::Pem)
    } else if start.len() >= 4 && start[0] == 0x30 && (0x80..=0x84).contains(&start[1]) {
        Ok(if pkcs12 { Holds::Pkcs12 } else { Holds::Der })
    } else {
        Err(NO_CERTIFICATE)
    }
}

/// The path is the system's bundle, or a file or folder where the system
/// keeps its certificate authorities.
pub fn system_store(path: &str) -> bool {
    path == SYSTEM_CERTIFICATES
        || SYSTEM_STORES.iter().any(|store| {
            path.strip_prefix(store)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
}

/// What a CA certificate file at `path` checks the server against, once a
/// look at its start finds a certificate: the system's bundle, wherever a
/// link to it lies, is "Use system certificates"; a link into the system's
/// certificates is taken where it leads, so the domain is asked for.
pub fn authority_file(path: &Path) -> Result<Authority, &'static str> {
    certificate_file(path)?;
    let named = path.to_str().ok_or("The file cannot be read")?;
    let real = std::fs::canonicalize(path).map_err(|_| "The file cannot be read")?;
    let bundle = std::fs::canonicalize(SYSTEM_CERTIFICATES).ok();
    if named == SYSTEM_CERTIFICATES || bundle.as_deref() == Some(real.as_path()) {
        return Ok(Authority::System);
    }
    Ok(match real.to_str() {
        Some(real) if system_store(real) && !system_store(named) => {
            Authority::File(real.to_owned())
        }
        _ => Authority::File(named.to_owned()),
    })
}

/// A path as NetworkManager takes a certificate: `file://`, the path and a
/// NUL.
pub(super) fn file_value(path: &str) -> Vec<u8> {
    let mut value = format!("file://{path}").into_bytes();
    value.push(0);
    value
}

/// The path a certificate value names, if it names one.
pub(super) fn path_of(value: &[u8]) -> Option<String> {
    let path = value.strip_prefix(b"file://")?.strip_suffix(b"\0")?;
    String::from_utf8(path.to_vec())
        .ok()
        .filter(|path| path.starts_with('/'))
}

/// The domain as typed, trimmed: one, or several apart by semicolons, of
/// two or more labels of the letters a to z, digits and hyphens, apart by
/// dots. A name in other letters is written as the certificate has it:
/// xn--, as its punycode. Empty when nothing is typed.
pub fn domain(typed: &str) -> Result<String, &'static str> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Ok(String::new());
    }
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == ';';
    if !typed.chars().all(plain) {
        return Err("A domain has only the letters a to z, digits, dots and hyphens");
    }
    let label = |label: &str| {
        (1..=63).contains(&label.len()) && !label.starts_with('-') && !label.ends_with('-')
    };
    let name = |name: &str| name.split('.').count() >= 2 && name.split('.').all(label);
    if typed.split(';').all(name) {
        Ok(typed.to_owned())
    } else {
        Err("Enter the whole domain, such as example.org")
    }
}

/// A network name a network can send: 1 to 32 bytes.
pub fn network_name(typed: &str) -> bool {
    (1..=32).contains(&typed.len())
}

/// An identity as typed, trimmed, when there is one.
pub fn identity(typed: &str) -> Option<String> {
    let typed = typed.trim();
    (!typed.is_empty() && !typed.chars().any(char::is_control)).then(|| typed.to_owned())
}

/// The network a `wifi-enterprise:` page names: its name's bytes, written
/// as 2 to 64 hex digits in small letters.
pub fn page_ssid(hex: &str) -> Option<Vec<u8>> {
    if !(2..=64).contains(&hex.len()) || !hex.len().is_multiple_of(2) {
        return None;
    }
    if !hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).ok())
        .collect()
}

/// What the form still needs before it can sign in, the first of it; None
/// once it has all. `password` says a password is typed, `password_kept`
/// that the saved profile has one, `name` is the typed name of a hidden
/// network.
pub fn missing(
    eap: &Eap,
    password: bool,
    password_kept: bool,
    name: Option<&str>,
) -> Option<&'static str> {
    if name.is_some_and(|name| !network_name(name.trim())) {
        return Some("A network name has 1 to 32 bytes");
    }
    if eap.method == Method::Other {
        return Some("This sign-in method cannot be edited here");
    }
    if let Err(why) = domain(&eap.domain) {
        return Some(why);
    }
    if eap.domain_required() && eap.domain.trim().is_empty() {
        return Some("Enter the domain of the sign-in server");
    }
    if identity(&eap.identity).is_none() {
        return Some("Enter your identity");
    }
    if eap.method.tunnel() && !password && !password_kept {
        return Some("Enter the password");
    }
    if eap.method == Method::Tls
        && (eap.certificate.is_none() || (eap.key.is_none() && !eap.bundled()))
    {
        return Some("Choose a user certificate and its private key");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domains_are_names_or_lists_of_them() {
        assert_eq!(
            domain("  radius.example.org "),
            Ok("radius.example.org".into())
        );
        assert_eq!(
            domain("a.example.org;b-2.example.net"),
            Ok("a.example.org;b-2.example.net".into())
        );
        // A name in other letters as its certificate has it.
        assert_eq!(domain("xn--mnchen-3ya.de"), Ok("xn--mnchen-3ya.de".into()));
        assert_eq!(domain(""), Ok(String::new()));
        let letters = Err("A domain has only the letters a to z, digits, dots and hyphens");
        let whole = Err("Enter the whole domain, such as example.org");
        for (wrong, why) in [
            ("*.example.org", letters),
            ("example .org", letters),
            ("a/b", letters),
            ("a,b", letters),
            ("münchen.de", letters),
            // A Cyrillic a.
            ("ex\u{430}mple.org", letters),
            ("a;;b", whole),
            ("example.org;", whole),
            // A label alone matches every name under it.
            ("org", whole),
            ("de;com", whole),
            (".", whole),
            (".example.org", whole),
            ("example..org", whole),
            ("-a.example.org", whole),
            ("a-.example.org", whole),
        ] {
            assert_eq!(domain(wrong), why.map(str::to_owned), "{wrong}");
        }
        assert!(domain(&format!("{}.org", "a".repeat(63))).is_ok());
        assert_eq!(
            domain(&format!("{}.org", "a".repeat(64))),
            whole.map(str::to_owned)
        );
    }

    #[test]
    fn the_system_stores_are_known_by_their_paths() {
        for store in [
            SYSTEM_CERTIFICATES,
            "/etc/ssl/certs",
            "/etc/ssl/certs/T-TeleSec_GlobalRoot_Class_2.pem",
            "/etc/ca-certificates/extracted/tls-ca-bundle.pem",
            "/usr/share/ca-certificates/trust-source/mozilla.trust.p11-kit",
            "/etc/pki/tls/certs/ca-bundle.crt",
        ] {
            assert!(system_store(store), "{store}");
        }
        for own in [
            "/home/ich/uni-ca.pem",
            "/etc/ssl-uni/ca.pem",
            "/etc",
            "/usr/share/ca.pem",
        ] {
            assert!(!system_store(own), "{own}");
        }
    }

    #[test]
    fn the_domain_is_required_where_public_authorities_check() {
        let mut eap = Eap::default();
        assert!(eap.domain_required());
        eap.authority = Authority::File(SYSTEM_CERTIFICATES.into());
        assert!(eap.domain_required());
        eap.authority = Authority::File("/etc/ssl/certs/ISRG_Root_X1.pem".into());
        assert!(eap.domain_required());
        eap.authority = Authority::File("/home/ich/uni-ca.pem".into());
        assert!(!eap.domain_required());
        assert!(eap.name_unchecked());
        eap.domain = "example.org".into();
        assert!(!eap.name_unchecked());
        eap.domain.clear();
        eap.authority = Authority::Embedded;
        assert!(!eap.domain_required());
        assert!(eap.name_unchecked());
        eap.authority = Authority::Unchecked;
        assert!(!eap.name_unchecked());
    }

    #[test]
    fn network_names_have_1_to_32_bytes() {
        assert!(!network_name(""));
        assert!(network_name("a"));
        assert!(network_name(&"a".repeat(32)));
        assert!(!network_name(&"a".repeat(33)));
        // 11 × 3 bytes: 33.
        assert!(!network_name(&"ü€".repeat(11)));
    }

    #[test]
    fn identities_are_trimmed_and_plain() {
        assert_eq!(
            identity(" ich@example.org "),
            Some("ich@example.org".into())
        );
        assert_eq!(identity("   "), None);
        assert_eq!(identity("ich\n@example.org"), None);
    }

    #[test]
    fn pages_name_networks_in_small_hex() {
        assert_eq!(page_ssid("4669726d61"), Some(b"Firma".to_vec()));
        assert_eq!(page_ssid("ff00"), Some(vec![0xff, 0x00]));
        assert_eq!(page_ssid(&"61".repeat(32)), Some(vec![b'a'; 32]));
        for wrong in ["", "4", "466", "4669726D61", "zz", &"61".repeat(33)] {
            assert_eq!(page_ssid(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn certificates_go_as_file_addresses() {
        let value = file_value("/home/ich/ca.pem");
        assert!(value.starts_with(b"file://"));
        assert_eq!(value.last(), Some(&0));
        assert_eq!(path_of(&value).as_deref(), Some("/home/ich/ca.pem"));
        assert_eq!(path_of(b"-----BEGIN CERTIFICATE-----"), None);
        assert_eq!(path_of(b"file://relative\0"), None);
    }

    /// A folder of its own under the system's temporary one.
    fn folder(name: &str) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("eap-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn certificate_files_are_looked_at() {
        use std::os::unix::fs::PermissionsExt;
        let at = folder("dateien");
        let write = |name: &str, bytes: &[u8]| {
            let path = at.join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        };
        let der = [0x30, 0x82, 0x03, 0x10, 0x30, 0x82];
        assert_eq!(
            certificate_file(&write("ca.pem", b"-----BEGIN CERTIFICATE-----\nMIIB\n")),
            Ok(Holds::Pem)
        );
        assert_eq!(
            certificate_file(&write(
                "bag.pem",
                b"Bag Attributes\n    localKeyID: 01\n-----BEGIN PRIVATE KEY-----\n"
            )),
            Ok(Holds::Pem)
        );
        assert_eq!(certificate_file(&write("ca.der", &der)), Ok(Holds::Der));
        assert_eq!(certificate_file(&write("ich.p12", &der)), Ok(Holds::Pkcs12));
        assert_eq!(certificate_file(&write("ich.PFX", &der)), Ok(Holds::Pkcs12));
        assert_eq!(
            certificate_file(&write("muell.txt", b"hello")),
            Err("This file holds no certificate")
        );
        assert_eq!(
            certificate_file(&write("leer.pem", b"")),
            Err("This file holds no certificate")
        );
        let large = write("gross.pem", &vec![b'-'; (LARGEST + 1) as usize]);
        assert_eq!(
            certificate_file(&large),
            Err("This file holds no certificate")
        );
        assert_eq!(certificate_file(&at), Err("The file cannot be read"));
        assert_eq!(
            certificate_file(&at.join("fehlt.pem")),
            Err("The file cannot be read")
        );
        assert_eq!(
            certificate_file(Path::new("ca.pem")),
            Err("The file cannot be read")
        );
        let locked = write("gesperrt.pem", b"-----BEGIN CERTIFICATE-----\n");
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        // root reads it anyway; the check is for a user.
        if std::fs::read(&locked).is_err() {
            assert_eq!(certificate_file(&locked), Err("The file cannot be read"));
        }
        let _ = std::fs::remove_dir_all(&at);
    }

    #[test]
    fn the_form_says_what_it_still_needs() {
        let mut eap = Eap::default();
        assert_eq!(
            missing(&eap, true, false, None),
            Some("Enter the domain of the sign-in server")
        );
        eap.domain = "*.example.org".into();
        assert_eq!(
            missing(&eap, true, false, None),
            Some("A domain has only the letters a to z, digits, dots and hyphens")
        );
        eap.domain = "org".into();
        assert_eq!(
            missing(&eap, true, false, None),
            Some("Enter the whole domain, such as example.org")
        );
        eap.domain = "example.org".into();
        assert_eq!(
            missing(&eap, true, false, None),
            Some("Enter your identity")
        );
        eap.identity = "ich@example.org".into();
        assert_eq!(
            missing(&eap, false, false, None),
            Some("Enter the password")
        );
        assert_eq!(missing(&eap, false, true, None), None);
        assert_eq!(missing(&eap, true, false, None), None);
        assert_eq!(
            missing(&eap, true, false, Some(" ")),
            Some("A network name has 1 to 32 bytes")
        );
        assert_eq!(missing(&eap, true, false, Some("Labor")), None);
        // A file of its own makes the domain a choice; the system's
        // bundle or a root of the system's, chosen as a file, does not.
        eap.authority = Authority::File("/ca.pem".into());
        eap.domain.clear();
        assert_eq!(missing(&eap, true, false, None), None);
        for public in [SYSTEM_CERTIFICATES, "/etc/ssl/certs/ISRG_Root_X1.pem"] {
            eap.authority = Authority::File(public.into());
            assert_eq!(
                missing(&eap, true, false, None),
                Some("Enter the domain of the sign-in server")
            );
        }
        eap.authority = Authority::Unchecked;
        assert_eq!(missing(&eap, true, false, None), None);
        eap.set_method(Method::Tls);
        assert_eq!(
            missing(&eap, false, false, None),
            Some("Choose a user certificate and its private key")
        );
        eap.certificate = Some(Cert::Path("/ich.pem".into()));
        assert_eq!(
            missing(&eap, false, false, None),
            Some("Choose a user certificate and its private key")
        );
        eap.key = Some(Cert::Path("/ich.key".into()));
        assert_eq!(missing(&eap, false, false, None), None);
        eap.key = eap.certificate.clone();
        assert!(eap.bundled());
        assert_eq!(missing(&eap, false, false, None), None);
        eap.method = Method::Other;
        assert_eq!(
            missing(&eap, true, true, None),
            Some("This sign-in method cannot be edited here")
        );
    }

    #[test]
    fn a_ca_file_from_the_system_is_taken_as_what_it_is() {
        use std::os::unix::fs::symlink;
        let at = folder("ca");
        let own = at.join("uni-ca.pem");
        std::fs::write(&own, b"-----BEGIN CERTIFICATE-----\nMIIB\n").unwrap();
        assert_eq!(
            authority_file(&own),
            Ok(Authority::File(own.to_str().unwrap().into()))
        );
        // The bundle itself, and a link to it, are the system's.
        if Path::new(SYSTEM_CERTIFICATES).is_file() {
            assert_eq!(
                authority_file(Path::new(SYSTEM_CERTIFICATES)),
                Ok(Authority::System)
            );
            let link = at.join("bundle.pem");
            symlink(SYSTEM_CERTIFICATES, &link).unwrap();
            assert_eq!(authority_file(&link), Ok(Authority::System));
        }
        // A link to a root of the system's leads there, so the domain is
        // asked for.
        let root = std::fs::read_dir("/etc/ssl/certs")
            .ok()
            .and_then(|entries| {
                entries
                    .flatten()
                    .map(|entry| entry.path())
                    .find(|path| path.extension().is_some_and(|e| e == "pem"))
            });
        if let Some(root) = root {
            let link = at.join("root.pem");
            symlink(&root, &link).unwrap();
            match authority_file(&link) {
                Ok(Authority::File(path)) => assert!(system_store(&path), "{path}"),
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(
            authority_file(&at.join("fehlt.pem")),
            Err("The file cannot be read")
        );
        let _ = std::fs::remove_dir_all(&at);
    }

    #[test]
    fn ttls_names_mschapv2_as_it_goes() {
        let mut eap = Eap::default();
        eap.set_method(Method::Ttls);
        assert_eq!(eap.inner_label(Inner::Mschapv2), "MSCHAPv2");
        eap.inner_eap = true;
        assert_eq!(eap.inner_label(Inner::Mschapv2), "EAP-MSCHAPv2");
        assert_eq!(eap.inner_label(Inner::Pap), "PAP");
        eap.set_method(Method::Peap);
        assert_eq!(eap.inner_label(Inner::Mschapv2), "MSCHAPv2");
    }

    #[test]
    fn changing_the_method_keeps_what_fits() {
        let mut eap = Eap::default();
        eap.set_method(Method::Ttls);
        eap.inner = Inner::Pap;
        eap.set_method(Method::Peap);
        assert_eq!(eap.inner, Inner::Mschapv2);
        eap.inner = Inner::Gtc;
        eap.set_method(Method::Ttls);
        assert_eq!(eap.inner, Inner::Gtc);
        eap.authority = Authority::Unchecked;
        eap.set_suite_b(true);
        assert_eq!(
            (eap.method, eap.authority.clone()),
            (Method::Tls, Authority::System)
        );
    }
}
