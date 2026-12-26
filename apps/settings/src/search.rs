//! What search finds: the pages, the settings on them, the rows a page draws
//! itself, and what people look for here that is somewhere else, with where
//! that is. Beside their names all of these are found by the words people
//! use for them, in English and German, which are written here and shown
//! nowhere.
//!
//! A row added to a page that draws its own goes into `ROWS`, and the words
//! for anything new into `WORDS` or beside it. The tests search for every
//! one.

use std::path::Path;

use denial_look::words::{Language, fill, language, translate};
use denial_look_gpui::Icon;
use gpui::SharedString;

use crate::catalog::{self, Item, Page, Section, Source};

/// A row of a page that draws its rows itself: the catalogue's sections do
/// not have it.
pub struct Row {
    /// The page's id.
    pub page: &'static str,
    pub title: &'static str,
    words: &'static str,
}

/// Something that is not in Settings.
pub struct Place {
    pub title: &'static str,
    pub icon: Icon,
    /// Where it is, or that it is nowhere yet.
    place: &'static str,
    /// The page that leads there, by its id.
    pub opens: Option<&'static str>,
    words: &'static str,
    needs: Needs,
}

/// What a `Place` needs to be where it says.
#[derive(Clone, Copy)]
enum Needs {
    Nothing,
    /// Denial's phone shell, with quick settings to swipe down.
    Phone,
    /// The phone's shell, and a lamp beside its camera.
    Lamp,
    /// The phone's shell, and a sensor that says how it is held.
    Turning,
    /// The phone's shell, and a modem.
    Modem,
    /// The phone's shell, and this program.
    Program(&'static str),
    /// The app with this desktop entry.
    App(&'static str),
    /// Android.
    Android,
}

impl Needs {
    /// Whether it is here: then the name of the app it is, else nothing.
    fn met(self) -> Option<String> {
        let phone = crate::denial::phone_shell;
        if let Needs::App(id) = self {
            return crate::apps::find(id).map(|app| app.name);
        }
        let here = match self {
            Needs::Nothing => true,
            Needs::Phone => phone(),
            Needs::Lamp => phone() && lamp(Path::new("/sys/class/leds")),
            Needs::Turning => phone() && crate::light_sensor::turns(),
            Needs::Modem => phone() && catalog::page("mobile").is_some(),
            Needs::Program(name) => phone() && installed(name),
            Needs::App(_) => false,
            Needs::Android => crate::droidloom::installed(),
        };
        here.then(String::new)
    }
}

/// Whether one of `leds` is a flashlight, by what Denial knows one by.
fn lamp(leds: &Path) -> bool {
    std::fs::read_dir(leds).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            let path = entry.path();
            if path.join("multi_intensity").exists() {
                return false;
            }
            let name = entry.file_name().to_string_lossy().to_lowercase();
            let does = name.rsplit(':').next().unwrap_or(&name);
            path.join("flash_strobe").exists()
                || does.starts_with("flash")
                || does.starts_with("torch")
        })
    })
}

fn installed(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|folder| folder.join(program).is_file())
    })
}

/// Everyday words for a page, by its id, or a setting, by its key; a comma
/// between each two.
const WORDS: &[(&str, &str)] = &[
    // Connections.
    (
        "wifi",
        "wifi, wlan, internet, router, drahtlos, wireless, passwort",
    ),
    (
        "mobile",
        "mobilfunk, sim-karte, sim card, sim-pin, handynetz, 4g, 5g, lte, cellular, mobiles internet",
    ),
    (
        "bluetooth",
        "kopfhörer, headphones, headset, lautsprecher, speaker, freisprechanlage, smartwatch",
    ),
    (
        "nfc",
        "kontaktlos, contactless, bezahlen, payment, karte lesen, kartenleser, ausweis, wallet",
    ),
    (
        "hotspot",
        "tethering, internet teilen, wlan teilen, share internet",
    ),
    // Device.
    ("display", "bildschirm, anzeige, screen, lesbarkeit"),
    (
        "displays",
        "externer bildschirm, zweiter bildschirm, external monitor, hdmi, beamer",
    ),
    (
        "color",
        "farben, farbstich, blass, grell, bunt, colors, vivid",
    ),
    ("shortcuts", "tastenkombination, hotkey, shortcut"),
    (
        "input",
        "maus, trackpad, externe tastatur, usb-tastatur, external keyboard",
    ),
    (
        "layout",
        "taskleiste, taskbar, fenster anordnen, virtuelle desktops",
    ),
    ("overlays", "startmenü, start menu, dashboard"),
    ("monitor", "externer bildschirm, tv, fernseher"),
    ("sound", "ton, klang, laut, leise, volume, audio, haptik"),
    (
        "sound.media",
        "lauter, leiser, louder, quieter, musik, lautstärke, stumm, mute",
    ),
    (
        "sound.call",
        "gesprächslautstärke, anruf lauter, call volume",
    ),
    (
        "sound.vibration",
        "vibrieren, vibrationsalarm, brummen, haptik, haptics",
    ),
    (
        "sound.keys",
        "tasten vibrieren, tastenton, keyboard haptics",
    ),
    (
        "notifications",
        "mitteilungen, meldungen, hinweise, banner, popup, alerts",
    ),
    (
        "notifications.dnd",
        "ruhe, ruhemodus, stummschalten, lautlos, mond, nachts, silent, quiet, moon, at night",
    ),
    (
        "notifications.quiet",
        "nachtruhe, nachts, schlafen, ruhezeiten, zeitplan, bedtime, sleep",
    ),
    (
        "notifications.sound",
        "benachrichtigungston, sms-ton, nachrichtenton, meldungston, message tone, notification sound",
    ),
    (
        "notifications.vibrate",
        "vibration bei sms, vibrationsalarm",
    ),
    (
        "notifications.lock",
        "vorschau, inhalt verbergen, mitlesen, hide content, preview",
    ),
    (
        "notifications.wake",
        "bildschirm geht an, aufleuchten, light up",
    ),
    ("notifications.pushEnabled", "unifiedpush, ntfy"),
    ("power", "strom, stromsparen, energie, power saving"),
    ("power.displayTimeout", "bildschirm geht aus, display aus"),
    (
        "power.press",
        "einschaltknopf, ausschaltknopf, einschalttaste, power key",
    ),
    ("power.suspend", "standby, schlafmodus, sleep mode"),
    (
        "battery",
        "batterie, laden, ladestand, aufladen, charging, akkustand",
    ),
    ("lights", "led, benachrichtigungslicht, beleuchtung"),
    (
        "storage",
        "speicherplatz, speicher voll, freier platz, disk space, festplatte",
    ),
    // Personal.
    (
        "you",
        "konto, profil, profilbild, avatar, benutzer, account, user",
    ),
    (
        "accessibility",
        "barrierefrei, barrierefreiheit, eingabehilfe, bedienungshilfe, a11y",
    ),
    (
        "accessibility.motion",
        "animationen aus, weniger bewegung, schwindel, übelkeit, animations off, motion sickness",
    ),
    (
        "accessibility.hints",
        "hinweise länger, meldungen länger, lautstärkeleiste, verschwindet zu schnell, longer notices, toast",
    ),
    ("style", "design, theme, thema, aussehen, farbschema, look"),
    (
        "style.wallpaper",
        "hintergrund, hintergrundbild, foto als hintergrund, background",
    ),
    (
        "style.accent",
        "akzent, farbe der oberfläche, accent color, lila",
    ),
    ("style.font", "schrift, schriftart, typeface"),
    ("style.material", "durchsichtig, transparent, milchglas"),
    (
        "style.animationSpeed",
        "animationen, bewegungen, schneller, langsamer, slow",
    ),
    ("style.corners", "ecken, abgerundet, round corners"),
    (
        "style.clockStyle",
        "uhr am sperrbildschirm, lock screen clock",
    ),
    (
        "security",
        "sicherheit, sperre, entsperren, unlock, code, displaysperre",
    ),
    (
        "security.lock",
        "bildschirmsperre, displaysperre, pin, screen lock, code",
    ),
    ("security.pin", "pin ändern, neue pin, change code"),
    (
        "security.shufflePin",
        "pin, pin-feld, tastenfeld, ziffernblock, ziffern, zahlen, nummern, mischen, gemischt, zufall, zufällig, reihenfolge, sperre, abschauen, pin pad, keypad, digits, scramble, random",
    ),
    (
        "security.leftShortcut",
        "verknüpfung, verknüpfungen, sperrbildschirm, taschenlampe, kamera, app, ecke, links, shortcut, lock screen, flashlight, torch, camera",
    ),
    (
        "security.rightShortcut",
        "verknüpfung, verknüpfungen, sperrbildschirm, taschenlampe, kamera, app, ecke, rechts, shortcut, lock screen, flashlight, torch, camera",
    ),
    (
        "security.fingerprint",
        "finger, touch id, fingerabdrucksensor",
    ),
    (
        "security.after",
        "sperrzeit, automatisch sperren, sperren nach, auto lock",
    ),
    ("privacy", "privatsphäre, private"),
    (
        "privacy.reveal",
        "passwort anzeigen, sternchen, punkte, password dots",
    ),
    ("location", "gps, ortung, navigation, position"),
    // System.
    ("environment", "umgebungsvariablen, environment variables"),
    (
        "permissions",
        "rechte, app-rechte, erlauben, erlaubnis, allow",
    ),
    (
        "permissions.android",
        "kamera, mikrofon, kontakte, zugriff verbieten, camera access, deny",
    ),
    (
        "remote-control",
        "fernwartung, remote desktop, automatisierung",
    ),
    ("apps", "programme, anwendungen, programs, software"),
    (
        "apps.clearDefaults",
        "standardbrowser, standard-app, öffnen mit, default browser, open with",
    ),
    ("android", "apk, android neu starten"),
    (
        "android.run",
        "android ausschalten, android einschalten, turn off android",
    ),
    ("language", "sprache, tastatur, keyboard"),
    ("language.system", "deutsch, englisch, german, english"),
    (
        "language.layout",
        "qwertz, qwerty, umlaute, deutsche tastatur",
    ),
    (
        "language.suggestions",
        "wortvorschläge, wörterbuch, vervollständigen, predictions, dictionary",
    ),
    (
        "language.correct",
        "rechtschreibung, autokorrektur, spelling",
    ),
    ("language.popup", "tastenvorschau, key preview"),
    (
        "language.height",
        "tastatur größer, tastatur kleiner, bigger keyboard",
    ),
    ("time", "uhr, uhrzeit, datum, kalender, clock"),
    (
        "time.auto",
        "uhr geht falsch, uhr stellen, internetzeit, wrong time",
    ),
    (
        "time.zone",
        "sommerzeit, winterzeit, reise, daylight saving",
    ),
    ("time.24", "am pm, uhrformat, 12 stunden"),
    ("time.weatherMode", "wettervorhersage, temperatur, forecast"),
    ("plugins", "erweiterungen, extensions, addons"),
    ("developer", "entwickler, programmieren"),
    ("about-denial", "spenden, donate, sponsor, lizenz, credits"),
    (
        "about",
        "modell, softwareversion, gerät, geräteinfo, device info",
    ),
    (
        "display.autoBrightness",
        "adaptive helligkeit, umgebungslicht, lichtsensor, auto brightness, light sensor",
    ),
    (
        "display.nightLight",
        "blaulicht, blaulichtfilter, nachtmodus, augen schonen, blue light, night mode",
    ),
    (
        "display.homeLabels",
        "schrift am startbildschirm, icon text",
    ),
    (
        "display.hidePills",
        "strich unten, navigationsleiste, navigation bar",
    ),
    ("display.aod", "uhr immer anzeigen, always on"),
];

const fn row(page: &'static str, title: &'static str, words: &'static str) -> Row {
    Row { page, title, words }
}

/// The rows pages draw themselves, in the order of the pages; without words
/// of their own where the name says it all.
pub static ROWS: &[Row] = &[
    row(
        "wifi",
        "Saved networks",
        "netz vergessen, wlan vergessen, forget network",
    ),
    row(
        "wifi",
        "Add a hidden network",
        "verstecktes wlan, unsichtbares netz, hidden ssid",
    ),
    row(
        "wifi",
        "Enterprise sign-in",
        "zertifikat, certificate, eduroam, firmen-wlan, uni-wlan, 802.1x, radius",
    ),
    row(
        "wifi",
        "Join by itself",
        "auto connect, automatisch einwählen",
    ),
    row("wifi", "Metered", "datensparen, data saver"),
    row(
        "wifi",
        "Private address",
        "mac-adresse, zufällige adresse, mac address, random address",
    ),
    row(
        "wifi",
        "Private address for new networks",
        "mac-adresse, tracking, mac address, random address",
    ),
    row(
        "wifi",
        "Show as a QR code",
        "wlan-passwort zeigen, wlan teilen, passwort teilen, qr-code, share wifi, show password",
    ),
    row(
        "wifi",
        "Sign in to the network",
        "anmeldeseite, hotel-wlan, captive portal, login page",
    ),
    row("wifi", "IP address", "ip-adresse, gateway, dns"),
    row("wifi", "Link speed", "wlan langsam, slow wifi"),
    row(
        "mobile",
        "Mobile data",
        "internet unterwegs, datenverbindung, mobile internet",
    ),
    row(
        "mobile",
        "Calls do not work on this phone yet",
        "telefonieren, anrufen, anruf, telefon, call, phone",
    ),
    row(
        "mobile",
        "Emergency calls: never tested",
        "notruf, 112, 110, emergency",
    ),
    row(
        "mobile",
        "SIM used",
        "zweite sim, dual sim, sim wechseln, sim 2",
    ),
    row(
        "mobile",
        "Data used",
        "datenverbrauch, datenvolumen, verbrauchte daten, data usage",
    ),
    row(
        "mobile",
        "First day of the month",
        "abrechnungsmonat, tarif, billing cycle",
    ),
    row("mobile", "Warn at", "datenwarnung, data warning"),
    row(
        "mobile",
        "Switch off at",
        "datenlimit, datengrenze, data limit",
    ),
    row("mobile", "Network type", "netztyp, 3g, 4g, 5g, lte"),
    row(
        "mobile",
        "Signal",
        "empfang, kein netz, balken, reception, no service",
    ),
    row("mobile", "Roaming", "ausland, abroad, datenroaming"),
    row("mobile", "VoLTE", "telefonieren über lte, voice over lte"),
    row("mobile", "APN", "zugangspunkt, access point name"),
    row("mobile", "Address", ""),
    row("mobile", "DNS", ""),
    row("mobile", "MTU", ""),
    row("mobile", "Data link", ""),
    row("mobile", "Connected for", ""),
    row("mobile", "Drops since dmail started", ""),
    row("mobile", "Last drop", ""),
    row("mobile", "Packet service", ""),
    row("mobile", "Last refusal", ""),
    row(
        "mobile",
        "Reconnect mobile data",
        "kein internet, no internet",
    ),
    row("mobile", "Restart the radio", "netz neu suchen, kein netz"),
    row(
        "mobile",
        "Start the modem over",
        "modem neu starten, restart modem",
    ),
    row(
        "mobile",
        "Modem lock",
        "schutzsperre, modem gesperrt, kein mobilfunk, modem blocked",
    ),
    row("bluetooth", "Phone name", "bluetooth-name, gerätename"),
    row(
        "bluetooth",
        "Visible to others",
        "sichtbarkeit, auto koppeln, discoverable, visibility",
    ),
    row(
        "bluetooth",
        "Paired devices",
        "gekoppelt, gerät entfernen, unpair",
    ),
    row(
        "bluetooth",
        "Devices nearby",
        "koppeln, kopfhörer koppeln, auto verbinden, neues gerät, pairing, pair",
    ),
    row(
        "hotspot",
        "Use the hotspot",
        "hotspot einschalten, hotspot ausschalten, turn on hotspot",
    ),
    row("hotspot", "Network name", "hotspot-name, ssid"),
    row("hotspot", "Password", "hotspot-passwort, hotspot password"),
    row("hotspot", "Band", "2,4 ghz, 5 ghz"),
    row(
        "hotspot",
        "Turn off without guests",
        "hotspot automatisch aus, hotspot timeout, auto off",
    ),
    row(
        "hotspot",
        "Show as a QR code",
        "hotspot-passwort zeigen, gäste ins internet, qr-code",
    ),
    row(
        "display",
        "Brightness",
        "heller, dunkler, zu dunkel, zu hell, brighter, dimmer",
    ),
    row(
        "display",
        "Appearance",
        "dunkelmodus, dunkles design, helles design, dark mode, light mode, dark theme, nachtmodus, schwarz",
    ),
    row(
        "display",
        "Screen timeout",
        "bildschirm geht aus, bildschirm bleibt an, display aus, timeout, keep screen on",
    ),
    row(
        "display",
        "Refresh rate",
        "hertz, 90 hz, 120 hz, ruckelt, flüssig, bildwiederholfrequenz, smooth",
    ),
    row(
        "display",
        "Everything larger",
        "schriftgröße, schrift größer, große schrift, text größer, größer, alles größer, vergrößern, sehschwäche, schlecht sehen, lupe, font size, text size, bigger text, larger",
    ),
    row(
        "display",
        "App size",
        "schriftgröße, schrift größer, große schrift, kleine schrift, text größer, zoom, font size, text size, bigger text",
    ),
    row(
        "display",
        "Shell size",
        "schriftgröße, kacheln größer, font size, ui scale",
    ),
    row("displays", "Resolution", "pixel, auflösung"),
    row("displays", "Scale", "skalierung, dpi"),
    row(
        "displays",
        "Rotation",
        "querformat, hochformat, landscape, bildschirm drehen, rotate",
    ),
    row("displays", "Primary display", "hauptbildschirm"),
    row("displays", "Display position", "bildschirme anordnen"),
    row("displays", "Enable display", ""),
    row(
        "color",
        "Saturation",
        "knallige farben, schwarzweiß, vivid colors, grayscale",
    ),
    row("color", "Contrast", "kontrast"),
    row("color", "Exposure", "belichtung"),
    row("color", "Tint", ""),
    row("color", "Vibrance", ""),
    row("color", "Shadows", ""),
    row("color", "Midtones", ""),
    row("color", "Highlights", ""),
    row(
        "color",
        "Temperature",
        "weißabgleich, farbtemperatur, white balance, wärmer, warmer",
    ),
    row("color", "Base look", "lut, filter"),
    row("input", "Active keyboard layout", "tastaturlayout"),
    row("input", "Key repeat delay", "tastenwiederholung"),
    row("input", "Key repeat rate", ""),
    row(
        "input",
        "Mouse acceleration",
        "mausgeschwindigkeit, mouse speed",
    ),
    row("input", "Tap to click", "antippen statt klicken"),
    row(
        "input",
        "Natural scrolling",
        "scrollrichtung, scroll direction",
    ),
    row(
        "sound",
        "Application audio",
        "lautstärke einzelner apps, app lauter, mixer",
    ),
    row(
        "battery",
        "Charging at",
        "watt, lädt langsam, schnellladen, schnell laden, charging speed",
    ),
    row(
        "battery",
        "Using",
        "stromverbrauch, akkuverbrauch, watt, akku schnell leer, battery drain",
    ),
    row(
        "battery",
        "Plugged into",
        "netzteil, ladegerät, ladekabel, usb, charger",
    ),
    row(
        "battery",
        "Health",
        "akkuzustand, verschleiß, battery health",
    ),
    row("battery", "Charge cycles", "ladezyklen"),
    row(
        "battery",
        "Temperature",
        "akku heiß, akkutemperatur, hot battery",
    ),
    row(
        "battery",
        "Charging options",
        "ladegrenze, 80 prozent, akku schonen, charge limit",
    ),
    row("shortcuts", "Add shortcut", "tastenkürzel anlegen"),
    row("storage", "Your files", "eigene dateien, home folder"),
    row("you", "Display name", "mein name, anzeigename"),
    row("you", "Choose profile photo", "profilbild, avatar"),
    row("you", "Account name", "benutzername, user name"),
    row("you", "Restore default photo", ""),
    row(
        "location",
        "Locate this device",
        "wo bin ich, gps testen, where am i",
    ),
    row("location", "Wi-Fi location", "ungenauer standort, indoor"),
    row("permissions", "Keyboard shortcut access", "super-taste"),
    row(
        "apps",
        "Installed apps",
        "app löschen, app entfernen, deinstallieren, uninstall, cache leeren, app-info",
    ),
    row("android", "Display size", "android größer, android schrift"),
    row("android", "Graphics driver", "spiele, games, angle, opengl"),
    row(
        "about-denial",
        "Report what breaks",
        "fehler melden, problem, bug",
    ),
    row(
        "about",
        "Device name",
        "handyname, gerätename, rename phone",
    ),
    row(
        "about",
        "Phone number",
        "meine nummer, eigene nummer, rufnummer, my number",
    ),
    row("about", "Wi-Fi address", "mac-adresse, mac address"),
    row("about", "Bluetooth address", "mac-adresse, mac address"),
    row("about", "Processor", "cpu, prozessor"),
    row("about", "System", "betriebssystem, operating system"),
    row("about", "Memory", "ram, arbeitsspeicher"),
    row("about", "Kernel", "linux"),
    row("about", "Up time", "laufzeit, uptime, seit wann an"),
];

const QUICK: &str = "A tile in quick settings: swipe down from the top";
const NOWHERE: &str = "Denial has no setting for this yet";
/// With the app's own name, as the launcher has it.
const IN_APP: &str = "In the app {name}";

/// What people look for in Settings that is not there.
static PLACES: &[Place] = &[
    Place {
        title: "Airplane mode",
        icon: Icon::Airplane,
        place: QUICK,
        opens: None,
        words: "flugmodus, flugzeugmodus, flight mode, offline",
        needs: Needs::Phone,
    },
    Place {
        title: "Flashlight",
        icon: Icon::Sun,
        place: QUICK,
        opens: None,
        words: "taschenlampe, licht, torch, lampe",
        needs: Needs::Lamp,
    },
    Place {
        title: "Auto-rotate",
        icon: Icon::Flip,
        place: QUICK,
        opens: None,
        words: "automatisch drehen, bildschirm drehen, querformat, drehsperre, rotation lock",
        needs: Needs::Turning,
    },
    Place {
        title: "Screen recording",
        icon: Icon::Video,
        place: QUICK,
        opens: None,
        words: "bildschirmvideo, bildschirm aufnehmen, bildschirmaufnahme, record screen",
        needs: Needs::Program("screen-record"),
    },
    Place {
        title: "Desktop view",
        icon: Icon::Computer,
        place: QUICK,
        opens: None,
        words: "desktopansicht, pc-modus, desktop mode",
        needs: Needs::Phone,
    },
    Place {
        title: "Where sound plays",
        icon: Icon::Speaker,
        place: "Hold the volume slider in quick settings",
        opens: None,
        words: "ausgabegerät, tonausgabe, ton über kopfhörer, lautsprecher auswählen, sound output, output device",
        needs: Needs::Phone,
    },
    Place {
        title: "Arrange quick settings",
        icon: Icon::Apps,
        place: "The pencil at the top of quick settings",
        opens: None,
        words: "schnellleiste, schnelleinstellungen, kacheln anordnen, kachel ausblenden, tiles",
        needs: Needs::Phone,
    },
    Place {
        title: "Screenshot",
        icon: Icon::Image,
        place: "Press the power button and volume down together",
        opens: None,
        words: "bildschirmfoto, screenshot, bildschirm fotografieren",
        needs: Needs::Phone,
    },
    Place {
        title: "Power off and restart",
        icon: Icon::Power,
        place: "Hold the power button",
        opens: None,
        words: "ausschalten, herunterfahren, neustart, neu starten, reboot, shut down",
        needs: Needs::Phone,
    },
    Place {
        title: "Emergency call",
        icon: Icon::Phone,
        place: "On the lock screen, or hold the power button. Never tried out",
        opens: None,
        words: "notruf, 112, 110, sos, notfall",
        needs: Needs::Modem,
    },
    Place {
        title: "Notifications of one Android app",
        icon: Icon::Bell,
        place: "On the page Android (Droidloom): the app, then In Android's settings",
        opens: Some("android"),
        words: "app stummschalten, benachrichtigungen einer app, mute app, app notifications",
        needs: Needs::Android,
    },
    Place {
        title: "Alarm and timer",
        icon: Icon::Timer,
        place: IN_APP,
        opens: None,
        words: "wecker, stoppuhr, kurzzeitwecker, stopwatch, alarm",
        needs: Needs::App("org.denialwm.Clock.desktop"),
    },
    Place {
        title: "Contacts and call history",
        icon: Icon::Person,
        place: IN_APP,
        opens: None,
        words: "kontakte, telefonbuch, anrufliste, phone book",
        needs: Needs::App("org.denialwm.Calls.desktop"),
    },
    Place {
        title: "Blocked numbers and delivery reports",
        icon: Icon::Message,
        place: IN_APP,
        opens: None,
        words: "nummer blockieren, blockierte nummern, zustellbericht, spam, block number, sms",
        needs: Needs::App("org.denialwm.Messages.desktop"),
    },
    Place {
        title: "Photo timer and grid",
        icon: Icon::Photos,
        place: IN_APP,
        opens: None,
        words: "selbstauslöser, raster, kameraeinstellungen, self-timer",
        needs: Needs::App("org.denialwm.Camera.desktop"),
    },
    Place {
        title: "Compass and level",
        icon: Icon::Location,
        place: IN_APP,
        opens: None,
        words: "kompass, wasserwaage, sensoren, sensor",
        needs: Needs::App("org.denialwm.Sensors.desktop"),
    },
    Place {
        title: "Ringtone",
        icon: Icon::Bell,
        place: NOWHERE,
        opens: None,
        words: "klingelton, klingeln, anrufton, ringer",
        needs: Needs::Modem,
    },
    Place {
        title: "VPN",
        icon: Icon::Shield,
        place: NOWHERE,
        opens: None,
        words: "wireguard, openvpn, tunnel",
        needs: Needs::Nothing,
    },
    Place {
        title: "Printing",
        icon: Icon::Document,
        place: NOWHERE,
        opens: None,
        words: "drucker, drucken, printer",
        needs: Needs::Nothing,
    },
];

/// One thing search found.
#[derive(Clone)]
pub enum Hit {
    Page(&'static Page),
    Setting(&'static Page, &'static Section, &'static Item),
    Row(&'static Page, &'static Row),
    /// Something that is not in Settings, and the line that says where it is.
    Place(&'static Place, SharedString),
}

/// Text to look in, or for, written three ways: as it is, with umlauts as
/// two letters and with them as the plain one, so "groesse" and "grosse"
/// find "Größe" too. All in small letters and without hyphens: "wifi" is
/// "Wi-Fi".
pub struct Text {
    joined: [String; 3],
    /// The same with a space for a hyphen: "SIM-PIN" has the word "pin".
    apart: [String; 3],
}

impl Text {
    pub fn new(text: &str) -> Self {
        let small = text.to_lowercase();
        let spelled = |hyphen: &str| {
            let small = small.replace('-', hyphen);
            let umlauts = |[a, o, u]: [&str; 3]| {
                small
                    .replace('ä', a)
                    .replace('ö', o)
                    .replace('ü', u)
                    .replace('ß', "ss")
            };
            let two = umlauts(["ae", "oe", "ue"]);
            let plain = umlauts(["a", "o", "u"]);
            [small, two, plain]
        };
        Self {
            joined: spelled(""),
            apart: spelled(" "),
        }
    }

    /// `texts` in English and in the language shown, each on a line.
    fn said<'a>(texts: impl IntoIterator<Item = &'a str>) -> Self {
        let mut lines = String::new();
        for text in texts {
            for line in [Some(text), translate(text)].into_iter().flatten() {
                lines.push_str(line);
                lines.push('\n');
            }
        }
        Self::new(&lines)
    }

    /// So few letters are in the middle of many words, as "uhr" is in
    /// "ausführen": a query this short has to begin one. Chinese writes
    /// whole words with them, and no spaces.
    fn is_short(&self) -> bool {
        let [query, ..] = &self.joined;
        query.chars().count() <= 3 && query.chars().all(|c| c < '\u{250}')
    }

    pub fn holds(&self, query: &Text) -> bool {
        let short = query.is_short();
        let holds = |texts: &[String; 3]| {
            texts.iter().zip(&query.joined).any(|(text, query)| {
                if short {
                    begins_a_word(text, query)
                } else {
                    text.contains(query.as_str())
                }
            })
        };
        holds(&self.joined) || short && holds(&self.apart)
    }
}

fn begins_a_word(text: &str, query: &str) -> bool {
    text.match_indices(query).any(|(at, _)| {
        !text[..at]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric)
    })
}

struct Entry {
    hit: Hit,
    title: Text,
    words: Text,
    /// The line under it, and the names of what it is in.
    rest: Text,
    /// The page it is on: finds it only together with another word.
    page: Text,
}

impl Entry {
    fn new(
        hit: Hit,
        title: &'static str,
        words: &str,
        rest: &[&'static str],
        page: Option<&'static str>,
    ) -> Self {
        Self {
            hit,
            title: Text::said([title]),
            words: Text::new(&words.replace(", ", "\n")),
            rest: Text::said(rest.iter().copied()),
            page: Text::said(page),
        }
    }

    /// How well the query fits, the best first: its name, a word for it, what
    /// is said about it, or each of the query's words somewhere of these.
    fn rank(&self, query: &Text, words: &[Text]) -> Option<u8> {
        let own = [&self.title, &self.words, &self.rest];
        if let Some(rank) = own.iter().position(|text| text.holds(query)) {
            return Some(rank as u8);
        }
        let of_its_own = |word: &Text| own.iter().any(|text| text.holds(word));
        (words.len() > 1
            && words.iter().any(of_its_own)
            && words
                .iter()
                .all(|word| of_its_own(word) || self.page.holds(word)))
        .then_some(own.len() as u8)
    }
}

/// Everything there is to find, ready to look through.
pub struct Index {
    language: Language,
    entries: Vec<Entry>,
}

fn words(of: &str) -> &'static str {
    WORDS
        .iter()
        .find(|(each, _)| *each == of)
        .map_or("", |(_, words)| words)
}

impl Index {
    /// What is on this machine.
    pub fn new() -> Self {
        Self::of(catalog::listed(), Needs::met)
    }

    fn of(
        pages: impl Iterator<Item = &'static Page>,
        met: impl Fn(Needs) -> Option<String>,
    ) -> Self {
        let mut entries = Vec::new();
        for page in pages {
            entries.push(Entry::new(
                Hit::Page(page),
                page.title,
                words(page.id),
                &[catalog::summary(page)],
                None,
            ));
            for (_, section, item) in catalog::settings_on(page) {
                // A row that only leads to another page's setting would find
                // that setting twice, as would the Privacy page's own row for
                // Android's permissions.
                if matches!(item.source, Source::At(_)) || item.key == "privacy.android" {
                    continue;
                }
                let mut rest: Vec<&'static str> = Vec::new();
                rest.extend(item.detail);
                rest.extend(section.title);
                rest.extend(section.disclosure);
                entries.push(Entry::new(
                    Hit::Setting(page, section, item),
                    item.title,
                    words(item.key),
                    &rest,
                    Some(page.title),
                ));
            }
            for row in ROWS.iter().filter(|row| row.page == page.id) {
                entries.push(Entry::new(
                    Hit::Row(page, row),
                    row.title,
                    row.words,
                    &[],
                    Some(page.title),
                ));
            }
        }
        for place in PLACES {
            let Some(name) = met(place.needs) else {
                continue;
            };
            let said = fill(place.place, &[("name", &name)]);
            entries.push(Entry::new(
                Hit::Place(place, said.into()),
                place.title,
                place.words,
                &[],
                None,
            ));
        }
        Self {
            language: language(),
            entries,
        }
    }

    /// Whether it was made for the language shown now.
    pub fn stands(&self) -> bool {
        self.language == language()
    }

    /// What `query` finds, the best fit first, else in the pages' order.
    pub fn find(&self, query: &str) -> Vec<Hit> {
        let query = query.trim();
        if query.is_empty() {
            return Vec::new();
        }
        let words: Vec<Text> = query.split_whitespace().map(Text::new).collect();
        let query = Text::new(query);
        let mut found: Vec<(u8, Hit)> = self
            .entries
            .iter()
            .filter_map(|entry| Some((entry.rank(&query, &words)?, entry.hit.clone())))
            .collect();
        found.sort_by_key(|(rank, _)| *rank);
        found.into_iter().map(|(_, hit)| hit).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{Content, GROUPS};

    /// Every page that is written, on a machine that has everything.
    fn pages() -> impl Iterator<Item = &'static Page> {
        GROUPS
            .iter()
            .flat_map(|group| group.pages)
            .filter(|page| !matches!(page.content, Content::Hidden(_)))
    }

    fn everything() -> Index {
        Index::of(pages(), |_| Some("Clock".to_owned()))
    }

    /// What names a hit in these tests: a page's id, a setting's key, or a
    /// title.
    fn name(hit: &Hit) -> &'static str {
        match hit {
            Hit::Page(page) => page.id,
            Hit::Setting(_, _, item) => item.key,
            Hit::Row(_, row) => row.title,
            Hit::Place(place, _) => place.title,
        }
    }

    fn found(index: &Index, query: &str) -> Vec<&'static str> {
        index.find(query).iter().map(name).collect()
    }

    #[test]
    fn every_word_finds_what_it_stands_for() {
        let index = everything();
        let check = |target: &'static str, words: &'static str| {
            for word in words.split(", ").filter(|_| !words.is_empty()) {
                assert!(!word.trim().is_empty(), "{target}: an empty word");
                assert_eq!(word, word.to_lowercase(), "{target}");
                assert!(
                    found(&index, word).contains(&target),
                    "{word:?} does not find {target}"
                );
            }
        };
        for (target, words) in WORDS {
            check(target, words);
        }
        for row in ROWS {
            check(row.title, row.words);
        }
        for place in PLACES {
            check(place.title, place.words);
        }
    }

    #[test]
    fn words_are_for_what_there_is() {
        let settings: Vec<&str> = pages()
            .flat_map(catalog::settings_on)
            .map(|(_, _, item)| item.key)
            .collect();
        let mut seen = std::collections::HashSet::new();
        for (target, _) in WORDS {
            assert!(seen.insert(target), "{target} twice");
            assert!(
                settings.contains(target) || pages().any(|page| page.id == *target),
                "{target}"
            );
        }
        for row in ROWS {
            assert!(pages().any(|page| page.id == row.page), "{}", row.page);
        }
        for page in PLACES.iter().filter_map(|place| place.opens) {
            assert!(pages().any(|each| each.id == page), "{page}");
        }
    }

    /// What people type, and what has to be among what it finds.
    const TYPED: &[(&str, &str)] = &[
        ("Dunkelmodus", "Appearance"),
        ("dark mode", "Appearance"),
        ("Schriftgröße", "Everything larger"),
        ("Alles größer", "Everything larger"),
        ("Animationen aus", "accessibility.motion"),
        ("Barrierefreiheit", "accessibility"),
        ("Schriftgröße", "App size"),
        ("schriftgroesse", "App size"),
        ("Schrift größer", "App size"),
        ("lauter", "sound.media"),
        ("NFC", "nfc"),
        ("Roaming", "Roaming"),
        ("APN", "APN"),
        ("Zertifikat", "Enterprise sign-in"),
        ("eduroam", "Enterprise sign-in"),
        ("Flugmodus", "Airplane mode"),
        ("Taschenlampe", "Flashlight"),
        ("Tonausgabe", "Where sound plays"),
        ("Bildschirmfoto", "Screenshot"),
        ("Wecker", "Alarm and timer"),
        ("Notruf", "Emergency call"),
        ("Klingelton", "Ringtone"),
        ("Drucker", "Printing"),
        ("GPS", "location"),
        ("Kopfhörer koppeln", "Devices nearby"),
        ("Kopfhoerer", "bluetooth"),
        ("Blaulichtfilter", "display.nightLight"),
        ("Kamera", "permissions.android"),
        ("PIN ändern", "security.pin"),
        ("Datenverbrauch", "Data used"),
        ("Datenvolumen", "Data used"),
        ("WLAN Passwort zeigen", "Show as a QR code"),
        ("QR-Code", "Show as a QR code"),
        ("Telefonieren", "Calls do not work on this phone yet"),
        ("Notruf", "Emergency calls: never tested"),
        ("Auto koppeln", "Visible to others"),
        ("Internet teilen", "hotspot"),
        ("Hotspot Passwort", "Password"),
        ("schnell laden", "Charging at"),
        ("Ladegerät", "Plugged into"),
        ("Schutzsperre", "Modem lock"),
        ("Neustart", "Power off and restart"),
        ("Nachtruhe", "notifications.quiet"),
        ("Mond", "notifications.dnd"),
        ("nachts", "notifications.dnd"),
        ("Uhr", "time"),
        ("PIN", "security.lock"),
        ("PIN", "security.shufflePin"),
        ("Ziffern", "security.shufflePin"),
        ("mischen", "security.shufflePin"),
        ("Zufall", "security.shufflePin"),
        ("Sperre", "security.shufflePin"),
        ("Tastenfeld", "security.shufflePin"),
        ("Nummern", "security.shufflePin"),
        ("pin", "mobile"),
        ("Umgebungslicht", "display.autoBrightness"),
        ("app löschen", "Installed apps"),
        ("bluetooth name", "Phone name"),
        ("wifi address", "Wi-Fi address"),
        ("SIM Karte", "mobile"),
        ("simkarte", "mobile"),
    ];

    #[test]
    fn what_people_type_finds_it() {
        let index = everything();
        for (typed, target) in TYPED {
            let found = found(&index, typed);
            assert!(found.contains(target), "{typed:?} finds {found:?}");
        }
    }

    #[test]
    fn every_name_finds_itself_in_german_too() {
        denial_look::words::in_german(
            "search::tests::every_name_finds_itself_in_german_too",
            crate::words::GERMAN,
            crate::words::GERMAN_ONE,
            || {
                let index = everything();
                assert!(index.language == Language::German);
                for entry in &index.entries {
                    let title = match &entry.hit {
                        Hit::Page(page) => page.title,
                        Hit::Setting(_, _, item) => item.title,
                        Hit::Row(_, row) => row.title,
                        Hit::Place(place, _) => place.title,
                    };
                    if title.is_empty() {
                        continue;
                    }
                    for shown in [Some(title), translate(title)].into_iter().flatten() {
                        assert!(
                            found(&index, shown).contains(&name(&entry.hit)),
                            "{shown:?}"
                        );
                    }
                }
                for (typed, target) in TYPED {
                    assert!(found(&index, typed).contains(target), "{typed:?}");
                }
                // "Android-Apps ausführen" says nothing of a clock.
                assert!(!found(&index, "uhr").contains(&"android.run"));
                assert!(found(&index, "ausführ").contains(&"android.run"));
                // A section's name finds what is in it.
                assert!(found(&index, "Always-On-Display").contains(&"display.aod"));
            },
        );
    }

    #[test]
    fn what_search_shows_is_translated() {
        let shown = ROWS
            .iter()
            .map(|row| row.title)
            .chain(PLACES.iter().flat_map(|place| [place.title, place.place]))
            // Names such as DNS are the same everywhere.
            .filter(|text| text.chars().any(|c| c.is_ascii_lowercase()));
        for text in shown {
            for table in [crate::words::GERMAN, crate::words::CHINESE] {
                assert!(table.iter().any(|(each, _)| *each == text), "{text:?}");
            }
        }
    }

    #[test]
    fn the_best_fit_comes_first() {
        let index = everything();
        assert_eq!(found(&index, "roaming")[0], "Roaming");
        assert_eq!(found(&index, "bluetooth")[0], "bluetooth");
        assert!(found(&index, "").is_empty());
        assert!(found(&index, "xyzzy").is_empty());
        // Three letters are in many words, and begin few.
        let pin = found(&index, "pin");
        assert!(!pin.contains(&"sound.swipe") && !pin.contains(&"Installed apps"));
        assert!(found(&index, "wif").contains(&"wifi"));
        // Each word on its own is somewhere, but not in one place.
        assert!(!found(&index, "roaming drucker").contains(&"Roaming"));
    }

    #[test]
    fn what_is_not_here_is_not_found() {
        let index = Index::of(pages(), |needs| {
            matches!(needs, Needs::Nothing).then(String::new)
        });
        assert!(!found(&index, "taschenlampe").contains(&"Flashlight"));
        assert!(found(&index, "vpn").contains(&"VPN"));
    }

    #[test]
    fn an_app_is_named_as_the_launcher_has_it() {
        let hits = everything().find("wecker");
        assert!(
            hits.iter()
                .any(|hit| matches!(hit, Hit::Place(_, said) if said == "In the app Clock"))
        );
    }

    #[test]
    fn a_flashlight_is_known_by_its_name() {
        let leds =
            std::env::temp_dir().join(format!("denial-settings-leds-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&leds);
        std::fs::create_dir_all(leds.join("input3::capslock")).unwrap();
        assert!(!lamp(&leds));
        for name in ["white:flash-0", "mt6360_flash_ch1/flash_strobe"] {
            std::fs::create_dir_all(leds.join(name)).unwrap();
            assert!(lamp(&leds), "{name}");
            let made = name.split('/').next().unwrap();
            std::fs::remove_dir_all(leds.join(made)).unwrap();
            assert!(!lamp(&leds));
        }
        std::fs::remove_dir_all(&leds).unwrap();
        assert!(!lamp(&leds));
    }
}
