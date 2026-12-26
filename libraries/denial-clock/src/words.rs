//! Clock's words in Simplified Chinese and in German, by their English
//! (`denial_look::words`): one table for the app and for `denial-clockd`,
//! whose notifications carry the same words.

use denial_look::words;

/// Gives `denial_look::words` the tables; once, at start.
pub fn register() {
    words::register_chinese(CHINESE);
    words::register_german(GERMAN, GERMAN_ONE);
}

pub const CHINESE: &[(&str, &str)] = &[
    ("Clock", "时钟"),
    ("Alarms", "闹钟"),
    ("World", "世界"),
    ("World Clock", "世界时钟"),
    ("Timers", "计时器"),
    ("Stopwatch", "秒表"),
    ("Alarm", "闹钟"),
    ("New alarm", "新建闹钟"),
    ("Edit alarm", "编辑闹钟"),
    ("No alarms yet", "还没有闹钟"),
    (
        "Add an alarm to wake up on time.",
        "添加一个闹钟，按时唤醒。",
    ),
    ("No upcoming alarms", "没有即将响起的闹钟"),
    ("Next alarm {when}", "下一个闹钟 {when}"),
    ("Wakes from sleep", "支持休眠唤醒"),
    ("While awake", "仅唤醒时可用"),
    ("Once", "仅一次"),
    ("Every day", "每天"),
    ("Weekdays", "工作日"),
    ("Weekends", "周末"),
    ("Snoozed until {time}", "已小睡至 {time}"),
    ("Dismiss snooze", "取消小睡"),
    ("Repeat", "重复"),
    ("Label", "标签"),
    ("Alarm label", "闹钟标签"),
    ("Sound", "铃声"),
    ("Preview", "试听"),
    ("Stop", "停止"),
    ("Snooze", "小睡"),
    ("Snooze ({min} min)", "小睡 ({min} 分钟)"),
    ("Vibrate", "振动"),
    ("Gradual volume", "音量渐强"),
    ("Save", "保存"),
    ("Cancel", "取消"),
    ("Delete", "删除"),
    ("Delete alarm", "删除闹钟"),
    ("Dismiss", "关闭"),
    ("Dismiss all", "全部关闭"),
    ("Dawn", "晨曦"),
    ("Chime", "风铃"),
    ("Bells", "钟声"),
    ("Pulse", "脉冲"),
    ("Classic", "经典"),
    ("Add city", "添加城市"),
    ("Search cities", "搜索城市"),
    ("No matching cities", "没有匹配的城市"),
    ("Local time", "本地时间"),
    ("Today", "今天"),
    ("Tomorrow", "明天"),
    ("Yesterday", "昨天"),
    ("Same time", "相同时间"),
    ("New timer", "新建计时器"),
    ("Timer label (optional)", "计时器标签（可选）"),
    ("Timer finished", "计时结束"),
    ("Start", "开始"),
    ("Pause", "暂停"),
    ("Resume", "继续"),
    ("Reset", "重置"),
    ("Lap", "计次"),
    ("Lap {n}", "第 {n} 圈"),
    ("Fastest", "最快"),
    ("Slowest", "最慢"),
    ("+1 min", "+1 分钟"),
    ("Hours", "小时"),
    ("Minutes", "分钟"),
    ("Seconds", "秒"),
    ("Ends at {time}", "将于 {time} 结束"),
    // The alarm service, while the app cannot reach it.
    ("The alarm service is not running", "闹钟服务未运行"),
    (
        "Nothing rings until it does. Clock keeps trying.",
        "在它启动之前不会响铃。时钟会继续尝试。",
    ),
    // An alarm deleted, and what the service refused.
    ("Alarm deleted", "闹钟已删除"),
    ("Undo", "撤销"),
    ("The alarm was not deleted", "闹钟未删除"),
    ("The alarm was not saved", "闹钟未保存"),
    ("The alarm was not brought back", "闹钟未恢复"),
    // Notifications.
    ("Alarm snoozed", "闹钟已小睡"),
    ("Missed alarm", "错过的闹钟"),
    ("Missed timer", "错过的计时器"),
    ("Open", "打开"),
    // Times.
    ("Paused", "已暂停"),
    ("{min} min", "{min} 分钟"),
    ("now", "现在"),
    ("in less than a minute", "不到一分钟后"),
    ("in {min} min", "{min} 分钟后"),
    ("in {hours}h", "{hours} 小时后"),
    ("in {hours}h {min}m", "{hours} 小时 {min} 分钟后"),
    ("in {days}d", "{days} 天后"),
    ("in 1d {hours}h", "1 天 {hours} 小时后"),
    ("in {days}d {hours}h", "{days} 天 {hours} 小时后"),
    ("{day}, {hours}h", "{day}，{hours} 小时"),
    ("{day}, {hours}h {min}m", "{day}，{hours} 小时 {min} 分钟"),
    // Days and dates.
    ("Monday", "星期一"),
    ("Tuesday", "星期二"),
    ("Wednesday", "星期三"),
    ("Thursday", "星期四"),
    ("Friday", "星期五"),
    ("Saturday", "星期六"),
    ("Sunday", "星期日"),
    ("Mon", "周一"),
    ("Tue", "周二"),
    ("Wed", "周三"),
    ("Thu", "周四"),
    ("Fri", "周五"),
    ("Sat", "周六"),
    ("Sun", "周日"),
    ("Jan", "1月"),
    ("Feb", "2月"),
    ("Mar", "3月"),
    ("Apr", "4月"),
    ("May", "5月"),
    ("Jun", "6月"),
    ("Jul", "7月"),
    ("Aug", "8月"),
    ("Sep", "9月"),
    ("Oct", "10月"),
    ("Nov", "11月"),
    ("Dec", "12月"),
    ("{weekday}, {month} {day}", "{month}{day}日 {weekday}"),
    (
        "{weekday}, {month} {day} {year}",
        "{year}年{month}{day}日 {weekday}",
    ),
];

/// The same words in German, by their English.
pub const GERMAN: &[(&str, &str)] = &[
    ("Clock", "Uhr"),
    ("Alarms", "Wecker"),
    ("World", "Weltuhr"),
    ("World Clock", "Weltuhr"),
    ("Timers", "Timer"),
    ("Stopwatch", "Stoppuhr"),
    ("Alarm", "Wecker"),
    ("New alarm", "Neuer Wecker"),
    ("Edit alarm", "Wecker bearbeiten"),
    ("No alarms yet", "Noch kein Wecker"),
    (
        "Add an alarm to wake up on time.",
        "Tippe auf das Plus, um einen Wecker zu stellen.",
    ),
    ("No upcoming alarms", "Kein Wecker gestellt"),
    ("Next alarm {when}", "Nächster Wecker {when}"),
    ("Wakes from sleep", "Weckt aus dem Schlaf"),
    ("While awake", "Nur im wachen Zustand"),
    ("Once", "Einmal"),
    ("Every day", "Täglich"),
    ("Weekdays", "Mo–Fr"),
    ("Weekends", "Sa, So"),
    ("Snoozed until {time}", "Schlummert bis {time}"),
    ("Dismiss snooze", "Ausschalten"),
    ("Repeat", "Wiederholen"),
    ("Label", "Name"),
    ("Alarm label", "Name des Weckers"),
    ("Sound", "Ton"),
    ("Preview", "Anhören"),
    ("Stop", "Stopp"),
    ("Snooze", "Schlummern"),
    ("Snooze ({min} min)", "Schlummern ({min} min)"),
    ("Vibrate", "Vibrieren"),
    ("Gradual volume", "Langsam lauter werden"),
    ("Save", "Speichern"),
    ("Cancel", "Abbrechen"),
    ("Delete", "Löschen"),
    ("Delete alarm", "Wecker löschen"),
    ("Dismiss", "Ausschalten"),
    ("Dismiss all", "Alle ausschalten"),
    ("Dawn", "Dämmerung"),
    ("Chime", "Windspiel"),
    ("Bells", "Glocken"),
    ("Pulse", "Puls"),
    ("Classic", "Klassisch"),
    ("Add city", "Stadt hinzufügen"),
    ("Search cities", "Stadt suchen"),
    ("No matching cities", "Keine passende Stadt"),
    ("Local time", "Ortszeit"),
    ("Today", "Heute"),
    ("Tomorrow", "Morgen"),
    ("Yesterday", "Gestern"),
    ("Same time", "Gleiche Zeit"),
    ("New timer", "Neuer Timer"),
    ("Timer label (optional)", "Name (freiwillig)"),
    ("Timer finished", "Timer abgelaufen"),
    ("Start", "Start"),
    ("Pause", "Pause"),
    ("Resume", "Weiter"),
    ("Reset", "Zurücksetzen"),
    ("Lap", "Runde"),
    ("Lap {n}", "Runde {n}"),
    ("Fastest", "Schnellste"),
    ("Slowest", "Langsamste"),
    ("+1 min", "+1 min"),
    ("Hours", "Stunden"),
    ("Minutes", "Minuten"),
    ("Seconds", "Sekunden"),
    ("Ends at {time}", "Endet um {time}"),
    // The alarm service, while the app cannot reach it.
    (
        "The alarm service is not running",
        "Der Weckdienst läuft nicht",
    ),
    (
        "Nothing rings until it does. Clock keeps trying.",
        "So lange klingelt nichts. Die Uhr versucht es weiter.",
    ),
    // An alarm deleted, and what the service refused.
    ("Alarm deleted", "Wecker gelöscht"),
    ("Undo", "Rückgängig"),
    (
        "The alarm was not deleted",
        "Der Wecker wurde nicht gelöscht",
    ),
    (
        "The alarm was not saved",
        "Der Wecker wurde nicht gespeichert",
    ),
    (
        "The alarm was not brought back",
        "Der Wecker kam nicht zurück",
    ),
    // Notifications.
    ("Alarm snoozed", "Wecker schlummert"),
    ("Missed alarm", "Verpasster Wecker"),
    ("Missed timer", "Verpasster Timer"),
    ("Open", "Öffnen"),
    // Times.
    ("Paused", "Angehalten"),
    ("{min} min", "{min} min"),
    ("now", "jetzt"),
    ("in less than a minute", "in weniger als 1 Minute"),
    ("in {min} min", "in {min} min"),
    ("in {hours}h", "in {hours} Std."),
    ("in {hours}h {min}m", "in {hours} Std. {min} min"),
    ("in {days}d", "in {days} Tagen"),
    ("in 1d {hours}h", "in 1 Tag {hours} Std."),
    ("in {days}d {hours}h", "in {days} Tagen {hours} Std."),
    ("{day}, {hours}h", "{day}, {hours} Std."),
    ("{day}, {hours}h {min}m", "{day}, {hours} Std. {min} min"),
    // Days and dates.
    ("Monday", "Montag"),
    ("Tuesday", "Dienstag"),
    ("Wednesday", "Mittwoch"),
    ("Thursday", "Donnerstag"),
    ("Friday", "Freitag"),
    ("Saturday", "Samstag"),
    ("Sunday", "Sonntag"),
    ("Mon", "Mo"),
    ("Tue", "Di"),
    ("Wed", "Mi"),
    ("Thu", "Do"),
    ("Fri", "Fr"),
    ("Sat", "Sa"),
    ("Sun", "So"),
    ("Jan", "Jan."),
    ("Feb", "Feb."),
    ("Mar", "März"),
    ("Apr", "Apr."),
    ("May", "Mai"),
    ("Jun", "Juni"),
    ("Jul", "Juli"),
    ("Aug", "Aug."),
    ("Sep", "Sept."),
    ("Oct", "Okt."),
    ("Nov", "Nov."),
    ("Dec", "Dez."),
    ("{weekday}, {month} {day}", "{weekday}, {day}. {month}"),
    (
        "{weekday}, {month} {day} {year}",
        "{weekday}, {day}. {month} {year}",
    ),
    // Cities and countries whose German name is another.
    ("Mexico City", "Mexiko-Stadt"),
    ("Bogota", "Bogotá"),
    ("Sao Paulo", "São Paulo"),
    ("Lisbon", "Lissabon"),
    ("Zurich", "Zürich"),
    ("Rome", "Rom"),
    ("Warsaw", "Warschau"),
    ("Vienna", "Wien"),
    ("Prague", "Prag"),
    ("Cairo", "Kairo"),
    ("Athens", "Athen"),
    ("Kyiv", "Kiew"),
    ("Riyadh", "Riad"),
    ("Moscow", "Moskau"),
    ("Karachi", "Karatschi"),
    ("New Delhi", "Neu-Delhi"),
    ("Ho Chi Minh City", "Ho-Chi-Minh-Stadt"),
    ("Singapore", "Singapur"),
    ("Hong Kong", "Hongkong"),
    ("Beijing", "Peking"),
    ("Taipei", "Taipeh"),
    ("Tokyo", "Tokio"),
    ("United States", "USA"),
    ("Canada", "Kanada"),
    ("Mexico", "Mexiko"),
    ("Colombia", "Kolumbien"),
    ("Argentina", "Argentinien"),
    ("Brazil", "Brasilien"),
    ("Iceland", "Island"),
    ("Universal Time", "Weltzeit"),
    ("Ireland", "Irland"),
    ("United Kingdom", "Vereinigtes Königreich"),
    ("Morocco", "Marokko"),
    ("Spain", "Spanien"),
    ("France", "Frankreich"),
    ("Netherlands", "Niederlande"),
    ("Switzerland", "Schweiz"),
    ("Germany", "Deutschland"),
    ("Italy", "Italien"),
    ("Sweden", "Schweden"),
    ("Poland", "Polen"),
    ("Austria", "Österreich"),
    ("Czechia", "Tschechien"),
    ("Egypt", "Ägypten"),
    ("South Africa", "Südafrika"),
    ("Greece", "Griechenland"),
    ("Finland", "Finnland"),
    ("Turkey", "Türkei"),
    ("Kenya", "Kenia"),
    ("Saudi Arabia", "Saudi-Arabien"),
    ("Russia", "Russland"),
    ("United Arab Emirates", "Vereinigte Arabische Emirate"),
    ("India", "Indien"),
    ("Bangladesh", "Bangladesch"),
    ("Indonesia", "Indonesien"),
    ("Philippines", "Philippinen"),
    ("Australia", "Australien"),
    ("South Korea", "Südkorea"),
    ("New Zealand", "Neuseeland"),
];

/// German sentences in the form they take when a value is 1.
pub const GERMAN_ONE: &[(&str, &str)] = &[("in {days}d", "in {days} Tag")];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AlarmTone, WeekdaySet};
    use crate::schedule::{format_countdown, format_stopwatch_ms};
    use crate::tz::{WORLD_CITIES, datetime_with_offset};

    #[test]
    fn translations_have_no_faults() {
        for table in [CHINESE, GERMAN, GERMAN_ONE] {
            assert_eq!(words::faults(table), Vec::<String>::new());
        }
    }

    /// A word one language has and the other lacks would show in English
    /// there; the names of cities and countries are German only.
    #[test]
    fn german_has_what_chinese_has() {
        let missing: Vec<_> = CHINESE
            .iter()
            .filter(|(english, _)| !GERMAN.iter().any(|(german, _)| german == english))
            .collect();
        assert_eq!(missing, Vec::<&(&str, &str)>::new());
        let places: Vec<&str> = WORLD_CITIES
            .iter()
            .flat_map(|(city, region, _)| [*city, *region])
            .collect();
        let unknown: Vec<_> = GERMAN
            .iter()
            .filter(|(english, _)| {
                !places.contains(english) && !CHINESE.iter().any(|(chinese, _)| chinese == english)
            })
            .collect();
        assert_eq!(unknown, Vec::<&(&str, &str)>::new());
    }

    #[test]
    fn times_and_dates_read_in_german() {
        words::in_german(
            "words::tests::times_and_dates_read_in_german",
            GERMAN,
            GERMAN_ONE,
            || {
                assert_eq!(format_countdown(30), "in weniger als 1 Minute");
                assert_eq!(format_countdown(60), "in 1 min");
                assert_eq!(format_countdown(7 * 3600 + 14 * 60), "in 7 Std. 14 min");
                assert_eq!(format_countdown(3600), "in 1 Std.");
                assert_eq!(format_countdown(24 * 3600), "in 1 Tag");
                assert_eq!(format_countdown(25 * 3600), "in 1 Tag 1 Std.");
                assert_eq!(format_countdown(49 * 3600), "in 2 Tagen 1 Std.");
                assert_eq!(format_countdown(72 * 3600), "in 3 Tagen");
                assert_eq!(format_stopwatch_ms(83_450), "01:23,45");
                assert_eq!(WeekdaySet::WEEKDAYS.summary(), "Mo–Fr");
                assert_eq!(WeekdaySet::new(0b001_0101).summary(), "Mo, Mi, Fr");
                assert_eq!(WeekdaySet::NONE.summary(), "Einmal");
                let days: Vec<String> = (0..7).map(WeekdaySet::initial).collect();
                assert_eq!(days, ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"]);
                // 2026-12-25 07:00 UTC, a Friday.
                let day = datetime_with_offset(1_798_182_000, 0, false);
                assert_eq!(day.weekday_name(), "Freitag");
                assert_eq!(day.date_text(), "Freitag, 25. Dez.");
                assert_eq!(day.date_text_with_year(), "Freitag, 25. Dez. 2026");
            },
        );
    }

    #[test]
    fn every_tone_and_place_has_a_german_name() {
        words::in_german(
            "words::tests::every_tone_and_place_has_a_german_name",
            GERMAN,
            GERMAN_ONE,
            || {
                for tone in AlarmTone::ALL {
                    assert!(words::translate(tone.label()).is_some(), "{tone:?}");
                }
                assert_eq!(words::tr("Vienna"), "Wien");
                assert_eq!(words::tr("Austria"), "Österreich");
            },
        );
    }
}
