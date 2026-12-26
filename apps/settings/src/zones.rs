//! Every time zone there is, to pick the phone's from: tzdata's `zone.tab`,
//! which names a city and a country for each, found by either in any of the
//! app's languages. Without the table the cities of `clock::ZONES` are all.

use std::sync::OnceLock;

use denial_look::words::{self, Language, tr};

use crate::search::Text;
use crate::{clock, country};

const TABLE: &str = "/usr/share/zoneinfo/zone.tab";
/// English names of the countries, for those the Wi-Fi rules do not know.
const COUNTRIES: &str = "/usr/share/zoneinfo/iso3166.tab";
/// More than fit a few screens: another letter finds the rest.
const MOST: usize = 60;

/// What zones are called besides the name the tz database gives them: the
/// German one, or nothing where it is the same, and other places people look
/// for there.
const NAMES: &[(&str, &str, &str)] = &[
    ("Africa/Accra", "Akkra", ""),
    ("Africa/Addis_Ababa", "Addis Abeba", ""),
    ("Africa/Algiers", "Algier", ""),
    (
        "Africa/Casablanca",
        "",
        "Marrakesch, Marrakesh, Rabat, Agadir",
    ),
    ("Africa/Dar_es_Salaam", "Daressalam", "Sansibar, Zanzibar"),
    ("Africa/Djibouti", "Dschibuti", ""),
    ("Africa/Khartoum", "Khartum", ""),
    ("Africa/Lagos", "", "Abuja"),
    ("Africa/Mogadishu", "Mogadischu", ""),
    ("Africa/Ndjamena", "N’Djamena", ""),
    ("Africa/Tripoli", "Tripolis", ""),
    ("Africa/Tunis", "", "Djerba, Hammamet"),
    ("America/Bogota", "Bogotá", "Medellín, Medellin, Cartagena"),
    ("America/Cancun", "Cancún", ""),
    ("America/Guatemala", "Guatemala-Stadt", ""),
    ("America/Havana", "Havanna", ""),
    ("America/Jamaica", "Jamaika", "Kingston"),
    (
        "America/Los_Angeles",
        "",
        "San Francisco, Seattle, Las Vegas, San Diego, Kalifornien, California",
    ),
    ("America/Mexico_City", "Mexiko-Stadt", ""),
    ("America/New_York", "", "Washington, Boston, Miami, Florida"),
    ("America/Panama", "Panama-Stadt", ""),
    ("America/Santo_Domingo", "", "Punta Cana"),
    ("America/Toronto", "", "Ottawa, Montreal"),
    ("Antarctica/McMurdo", "McMurdo", ""),
    ("Asia/Almaty", "", "Astana"),
    ("Asia/Ashgabat", "Aschgabat", ""),
    ("Asia/Baghdad", "Bagdad", ""),
    ("Asia/Bishkek", "Bischkek", ""),
    ("Asia/Damascus", "Damaskus", ""),
    ("Asia/Dhaka", "Dhaka", ""),
    ("Asia/Dubai", "", "Abu Dhabi"),
    ("Asia/Dushanbe", "Duschanbe", ""),
    ("Asia/Ho_Chi_Minh", "Ho-Chi-Minh-Stadt", "Saigon, Hanoi"),
    ("Asia/Jakarta", "", "Java"),
    ("Asia/Jerusalem", "", "Tel Aviv, Haifa"),
    ("Asia/Kamchatka", "Kamtschatka", ""),
    ("Asia/Kathmandu", "Katmandu", "Pokhara"),
    ("Asia/Kolkata", "", "Mumbai, Delhi, Bangalore, Chennai, Goa"),
    ("Asia/Kuwait", "Kuwait", ""),
    ("Asia/Makassar", "", "Bali, Denpasar, Lombok"),
    ("Asia/Muscat", "Maskat", ""),
    ("Asia/Nicosia", "Nikosia", "Larnaka, Paphos"),
    ("Asia/Pyongyang", "Pjöngjang", ""),
    ("Asia/Qatar", "Katar", "Doha"),
    ("Asia/Riyadh", "Riad", "Mekka, Mecca, Dschidda, Jeddah"),
    ("Asia/Shanghai", "", "Peking, Beijing, Shenzhen"),
    ("Asia/Tashkent", "Taschkent", "Samarkand"),
    ("Asia/Tbilisi", "Tiflis", ""),
    ("Asia/Tehran", "Teheran", ""),
    ("Asia/Thimphu", "Thimphu", ""),
    ("Asia/Tokyo", "", "Osaka, Kyoto"),
    ("Asia/Ulaanbaatar", "Ulan-Bator", ""),
    ("Asia/Vientiane", "Vientiane", ""),
    ("Asia/Vladivostok", "Wladiwostok", ""),
    ("Asia/Yangon", "Rangun", "Rangoon"),
    ("Asia/Yerevan", "Eriwan", "Jerewan"),
    ("Atlantic/Azores", "Azoren", "Ponta Delgada"),
    (
        "Atlantic/Canary",
        "Kanaren",
        "Teneriffa, Tenerife, Gran Canaria, Lanzarote, Fuerteventura",
    ),
    ("Atlantic/Cape_Verde", "Kap Verde", "Praia"),
    ("Atlantic/Faroe", "Färöer", ""),
    ("Atlantic/Reykjavik", "Reykjavík", ""),
    ("Atlantic/St_Helena", "St. Helena", ""),
    ("Australia/Sydney", "", "Canberra"),
    ("Europe/Belgrade", "Belgrad", ""),
    ("Europe/Brussels", "Brüssel", ""),
    ("Europe/Bucharest", "Bukarest", ""),
    ("Europe/Chisinau", "Chișinău", ""),
    ("Europe/Copenhagen", "Kopenhagen", ""),
    ("Europe/Kyiv", "Kiew", ""),
    ("Europe/Lisbon", "", "Porto, Algarve"),
    ("Europe/London", "", "Edinburgh"),
    ("Europe/Luxembourg", "Luxemburg", ""),
    ("Europe/Madrid", "", "Barcelona, Mallorca"),
    ("Europe/Paris", "", "Korsika, Corsica"),
    ("Europe/Prague", "Prag", ""),
    ("Europe/Rome", "", "Mailand, Milan, Sizilien, Sardinien"),
    ("Europe/Simferopol", "Simferopol", "Krim, Crimea"),
    ("Europe/Vatican", "Vatikan", ""),
    ("Europe/Vienna", "Wien", ""),
    ("Europe/Vilnius", "Wilna", ""),
    ("Europe/Warsaw", "Warschau", ""),
    ("Europe/Zagreb", "Zagreb", "Split, Dubrovnik"),
    ("Europe/Zurich", "Zürich", "Bern, Genf, Geneva"),
    ("Indian/Maldives", "Malediven", "Malé"),
    ("Indian/Reunion", "Réunion", ""),
    ("Pacific/Easter", "Osterinsel", "Rapa Nui"),
    ("Pacific/Fiji", "Fidschi", "Suva"),
    ("Pacific/Honolulu", "", "Hawaii"),
    ("Pacific/Port_Moresby", "Port Moresby", ""),
];

/// German names of the countries the Wi-Fi rules do not know, where they are
/// not the English ones.
const GERMAN: &[(&str, &str)] = &[
    ("AE", "Vereinigte Arabische Emirate"),
    ("AG", "Antigua und Barbuda"),
    ("AQ", "Antarktis"),
    ("AX", "Åland"),
    ("BA", "Bosnien und Herzegowina"),
    ("BQ", "Karibische Niederlande"),
    ("CC", "Kokosinseln"),
    ("CD", "Demokratische Republik Kongo"),
    ("CF", "Zentralafrikanische Republik"),
    ("CG", "Republik Kongo"),
    ("CK", "Cookinseln"),
    ("CM", "Kamerun"),
    ("CV", "Kap Verde"),
    ("DJ", "Dschibuti"),
    ("DO", "Dominikanische Republik"),
    ("EH", "Westsahara"),
    ("FJ", "Fidschi"),
    ("FK", "Falklandinseln"),
    ("FM", "Mikronesien"),
    ("GA", "Gabun"),
    ("GQ", "Äquatorialguinea"),
    ("GS", "Südgeorgien und die Südlichen Sandwichinseln"),
    ("IO", "Britisches Territorium im Indischen Ozean"),
    ("IQ", "Irak"),
    ("KG", "Kirgisistan"),
    ("KM", "Komoren"),
    ("KN", "St. Kitts und Nevis"),
    ("LY", "Libyen"),
    ("MF", "St. Martin"),
    ("MG", "Madagaskar"),
    ("MM", "Myanmar (Birma)"),
    ("MP", "Nördliche Marianen"),
    ("MZ", "Mosambik"),
    ("NC", "Neukaledonien"),
    ("NF", "Norfolkinsel"),
    ("PF", "Französisch-Polynesien"),
    ("PG", "Papua-Neuguinea"),
    ("PM", "St. Pierre und Miquelon"),
    ("PN", "Pitcairninseln"),
    ("PS", "Palästina"),
    ("SB", "Salomonen"),
    ("SC", "Seychellen"),
    ("SH", "St. Helena"),
    ("SJ", "Spitzbergen und Jan Mayen"),
    ("SS", "Südsudan"),
    ("ST", "São Tomé und Príncipe"),
    ("SX", "Sint Maarten"),
    ("SZ", "Eswatini (Swasiland)"),
    ("TC", "Turks- und Caicosinseln"),
    ("TF", "Französische Südgebiete"),
    ("TJ", "Tadschikistan"),
    ("TL", "Osttimor"),
    ("TT", "Trinidad und Tobago"),
    ("UM", "Kleinere Amerikanische Überseeinseln"),
    ("VA", "Vatikanstadt"),
    ("VC", "St. Vincent und die Grenadinen"),
    ("VG", "Britische Jungferninseln"),
    ("VI", "Amerikanische Jungferninseln"),
    ("WF", "Wallis und Futuna"),
    ("ZM", "Sambia"),
];

struct Zone {
    /// As the tz database names it: "Asia/Kathmandu".
    name: String,
    /// The country's code; empty for UTC.
    country: String,
    /// The country in English, where only the tz database names it.
    english: String,
    city: Text,
    /// Its country, and the other places in it.
    words: Text,
}

fn names(zone: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    NAMES.iter().find(|(each, ..)| *each == zone)
}

impl Zone {
    fn new(name: &str, code: &str, english: &str, about: &str) -> Self {
        let (_, german, others) = names(name).copied().unwrap_or(("", "", ""));
        let shown = clock::ZONES.iter().find(|(_, zone)| *zone == name);
        let shown = shown.map_or("", |(city, _)| city);
        // "Argentina/Buenos_Aires" with its places apart.
        let path = name.replace(['_', '/'], " ");
        let last = name.rsplit('/').next().unwrap_or(name).replace('_', " ");
        let city = [
            last.as_str(),
            german,
            shown,
            tr(shown),
            &others.replace(", ", "\n"),
        ]
        .join("\n");
        let (long, chinese, german) = country::names(code).unwrap_or((english, "", ""));
        let translated = GERMAN.iter().find(|(each, _)| *each == code);
        let translated = translated.map_or(german, |(_, german)| german);
        let words = [path.as_str(), name, long, chinese, translated, about].join("\n");
        Self {
            name: name.to_owned(),
            country: code.to_owned(),
            english: english.to_owned(),
            city: Text::new(&city),
            words: Text::new(&words),
        }
    }

    /// The country in the app's language; nothing for UTC.
    fn country(&self) -> &str {
        let translated = GERMAN.iter().find(|(code, _)| *code == self.country);
        match translated {
            Some((_, german)) if words::language() == Language::German => german,
            _ => Some(country::name(&self.country))
                .filter(|name| !name.is_empty())
                .unwrap_or(&self.english),
        }
    }
}

/// The zones in the text of `zone.tab`, the cities people pick most first.
fn read(table: &str, countries: &str) -> Vec<Zone> {
    let lines = |text: &str| -> Vec<Vec<String>> {
        text.lines()
            .filter(|line| !line.starts_with('#'))
            .map(|line| line.split('\t').map(str::to_owned).collect())
            .collect()
    };
    let countries = lines(countries);
    let english = |code: &str| {
        let line = countries.iter().find(|line| line[0] == code);
        line.and_then(|line| line.get(1)).map_or("", String::as_str)
    };
    let mut zones: Vec<Zone> = lines(table)
        .iter()
        .filter_map(|line| {
            let [code, _, name, rest @ ..] = line.as_slice() else {
                return None;
            };
            let about = rest.first().map_or("", String::as_str);
            Some(Zone::new(name, code, english(code), about))
        })
        .collect();
    for (_, name) in clock::ZONES {
        if !zones.iter().any(|zone| zone.name == name) {
            zones.push(Zone::new(name, "", "", ""));
        }
    }
    let known = |zone: &Zone| clock::ZONES.iter().position(|(_, each)| *each == zone.name);
    zones.sort_by_cached_key(|zone| (known(zone).unwrap_or(usize::MAX), zone.name.clone()));
    zones
}

/// Every zone; reads tzdata the first time.
fn all() -> &'static [Zone] {
    static ZONES: OnceLock<Vec<Zone>> = OnceLock::new();
    ZONES.get_or_init(|| {
        let text = |path| std::fs::read_to_string(path).unwrap_or_default();
        read(&text(TABLE), &text(COUNTRIES))
    })
}

/// Reads tzdata, so that the list does not wait for it.
pub fn prepare() {
    all();
}

/// The zones what was `typed` stands for, those of a city first, then those
/// of a country or a wider area.
pub fn find(typed: &str) -> Vec<&'static str> {
    found(all(), typed)
}

fn found<'a>(zones: &'a [Zone], typed: &str) -> Vec<&'a str> {
    let typed = Text::new(typed.trim());
    let mut found: Vec<(bool, &str)> = zones
        .iter()
        .filter(|zone| zone.city.holds(&typed) || zone.words.holds(&typed))
        .map(|zone| (!zone.city.holds(&typed), zone.name.as_str()))
        .collect();
    found.sort_by_key(|(elsewhere, _)| *elsewhere);
    found.truncate(MOST);
    found.into_iter().map(|(_, name)| name).collect()
}

/// A zone's city in the app's language.
pub fn city(zone: &str) -> String {
    if let Some((city, _)) = clock::ZONES.iter().find(|(_, each)| *each == zone) {
        return tr(city).to_owned();
    }
    match names(zone) {
        Some((_, german, _)) if words::language() == Language::German && !german.is_empty() => {
            (*german).to_owned()
        }
        _ => clock::city(zone),
    }
}

/// The line under a zone's city: its country and its own name.
pub fn place(zone: &str) -> String {
    match all()
        .iter()
        .find(|each| each.name == zone)
        .map(Zone::country)
    {
        Some(country) if !country.is_empty() => format!("{country} · {zone}"),
        _ => zone.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINES: &str = "# comment\n\
        CO\t+0436-07405\tAmerica/Bogota\n\
        DE\t+5230+01322\tEurope/Berlin\tmost of Germany\n\
        IR\t+3540+05126\tAsia/Tehran\n\
        NG\t+0627+00324\tAfrica/Lagos\n\
        NP\t+2743+08519\tAsia/Kathmandu\n\
        PT\t+3843-00908\tEurope/Lisbon\tPortugal (mainland)\n\
        PT\t+3744-02540\tAtlantic/Azores\tAzores\n\
        CM\t+0403+00942\tAfrica/Douala\n\
        broken\n";
    const NAMED: &str = "# comment\nCM\tCameroon\nDE\tGermany\n";

    #[test]
    fn travellers_find_their_zone_by_city_or_country() {
        let zones = read(LINES, NAMED);
        let first = |typed| found(&zones, typed).first().copied();
        for (typed, zone) in [
            ("Nepal", "Asia/Kathmandu"),
            ("kathmandu", "Asia/Kathmandu"),
            ("Katmandu", "Asia/Kathmandu"),
            ("Azoren", "Atlantic/Azores"),
            ("azores", "Atlantic/Azores"),
            ("Iran", "Asia/Tehran"),
            ("Kolumbien", "America/Bogota"),
            ("Nigeria", "Africa/Lagos"),
            ("Kamerun", "Africa/Douala"),
            ("cameroon", "Africa/Douala"),
            ("Berlin", "Europe/Berlin"),
            ("Asia/Kathmandu", "Asia/Kathmandu"),
            ("UTC", "UTC"),
        ] {
            assert_eq!(first(typed), Some(zone), "{typed}");
        }
        assert_eq!(found(&zones, "Portugal").len(), 2);
        assert!(found(&zones, "Atlantis").is_empty());
    }

    #[test]
    fn without_the_table_the_cities_are_left() {
        let zones = read("", "");
        assert_eq!(zones.len(), clock::ZONES.len());
        assert_eq!(found(&zones, "Tokyo"), ["Asia/Tokyo"]);
    }

    #[test]
    fn german_names_the_cities_and_countries_its_way() {
        words::in_german(
            "zones::tests::german_names_the_cities_and_countries_its_way",
            crate::words::GERMAN,
            crate::words::GERMAN_ONE,
            || {
                let zones = read(LINES, NAMED);
                assert_eq!(found(&zones, "Lissabon"), ["Europe/Lisbon"]);
                assert_eq!(city("Atlantic/Azores"), "Azoren");
                assert_eq!(city("Asia/Dili"), "Dili");
                let douala = zones.iter().find(|zone| zone.name == "Africa/Douala");
                assert_eq!(douala.map(Zone::country), Some("Kamerun"));
            },
        );
    }

    #[test]
    fn names_are_given_once() {
        let mut zones: Vec<_> = NAMES.iter().map(|(zone, ..)| *zone).collect();
        zones.dedup();
        assert_eq!(zones.len(), NAMES.len());
        assert!(zones.is_sorted());
        for (zone, german, others) in NAMES {
            assert!(!german.is_empty() || !others.is_empty(), "{zone}");
        }
    }
}
