//! Camera's words in Simplified Chinese and in German, by their English
//! (`denial_look::words`).

pub static CHINESE: &[(&str, &str)] = &[
    // Taking photos.
    ("Timer off", "定时关闭"),
    ("Timer {seconds} s", "定时 {seconds} 秒"),
    ("{seconds} s", "{seconds} 秒"),
    ("Developing", "正在处理"),
    ("Developing {count} photos", "正在处理 {count} 张照片"),
    ("Saved to Pictures", "已保存到图片"),
    ("Video", "视频"),
    ("Saved to Videos", "已保存到视频"),
    ("saving the video: {error}", "保存视频：{error}"),
    ("the video ended early: {error}", "视频提前结束：{error}"),
    ("not enough room for a video", "空间不足，无法录制视频"),
    ("{minutes} min left", "还可录制 {minutes} 分钟"),
    ("Flash on", "闪光灯开启"),
    ("Flash off", "闪光灯关闭"),
    ("Flash automatic", "闪光灯自动"),
    ("Light on", "补光灯开启"),
    ("Light off", "补光灯关闭"),
    ("Macro on", "微距开启"),
    ("Macro off", "微距关闭"),
    ("Try again", "重试"),
    ("QR code", "二维码"),
    ("Open link", "打开链接"),
    ("Wi-Fi network", "Wi-Fi 网络"),
    ("Network: {name}", "网络：{name}"),
    ("Password: {password}", "密码：{password}"),
    ("No password", "无密码"),
    ("Copy", "复制"),
    ("Copy password", "复制密码"),
    ("Copied", "已复制"),
    ("Password copied", "密码已复制"),
    ("Not copied", "未复制"),
    ("Connect", "连接"),
    ("Connect to {name}?", "连接到 {name}？"),
    ("Connecting to {name}", "正在连接 {name}"),
    ("Connected to {name}", "已连接到 {name}"),
    ("Not connected: {error}", "未连接：{error}"),
    ("Wi-Fi does not answer", "Wi-Fi 没有响应"),
    ("Wi-Fi is off", "Wi-Fi 已关闭"),
    ("the network is not in range", "网络不在范围内"),
    ("the network is not protected as the code says", "网络的加密方式与二维码不符"),
    ("the password is wrong", "密码错误"),
    ("changing Wi-Fi is not allowed", "不允许更改 Wi-Fi"),
    ("the network does not answer", "网络没有响应"),
    ("the network did not let the phone in", "网络拒绝了手机接入"),
    ("another network was joined meanwhile", "期间已加入其他网络"),
    ("the network was not joined", "未能加入网络"),
    // The gallery.
    ("Photos", "照片"),
    ("Photo", "照片"),
    ("1 photo", "1 张照片"),
    ("{count} photos", "{count} 张照片"),
    ("{index} of {count}", "第 {index} 张，共 {count} 张"),
    (
        "No photos yet. The ones you take appear here.",
        "还没有照片。拍摄的照片会显示在这里。",
    ),
    ("Taken", "拍摄时间"),
    ("Size", "尺寸"),
    ("File", "文件"),
    ("Exposure", "曝光"),
    (
        "{sensor} · {speed} · gain {gain}×",
        "{sensor} · {speed} · 增益 {gain}×",
    ),
    (" · digital {digital}×", " · 数字 {digital}×"),
    ("Delete", "删除"),
    ("Cancel", "取消"),
    ("Delete this photo?", "删除这张照片？"),
    (
        "It is removed from Pictures/Camera. This cannot be undone.",
        "它会从 Pictures/Camera 中移除，且无法撤销。",
    ),
    ("Photo deleted", "照片已删除"),
    ("{count} selected", "已选择 {count} 张"),
    ("Delete {count} photos?", "删除这 {count} 张照片？"),
    (
        "They are removed from Pictures/Camera. This cannot be undone.",
        "它们会从 Pictures/Camera 中移除，且无法撤销。",
    ),
    ("{count} photos deleted", "已删除 {count} 张照片"),
    ("Not deleted: {error}", "未删除：{error}"),
    // Dates.
    ("Today", "今天"),
    ("Yesterday", "昨天"),
    ("Earlier", "更早"),
    ("January", "1月"),
    ("February", "2月"),
    ("March", "3月"),
    ("April", "4月"),
    ("May", "5月"),
    ("June", "6月"),
    ("July", "7月"),
    ("August", "8月"),
    ("September", "9月"),
    ("October", "10月"),
    ("November", "11月"),
    ("December", "12月"),
    ("{day} {month}", "{month}{day}日"),
    ("{day} {month} {year}", "{year}年{month}{day}日"),
    (
        "{day} {month} {year}, {time}",
        "{year}年{month}{day}日 {time}",
    ),
];

/// The same words in German, by their English.
pub static GERMAN: &[(&str, &str)] = &[
    // Taking photos.
    ("Timer off", "Timer aus"),
    ("Timer {seconds} s", "Timer {seconds} s"),
    ("{seconds} s", "{seconds} s"),
    ("Developing", "Foto wird verarbeitet"),
    (
        "Developing {count} photos",
        "{count} Fotos werden verarbeitet",
    ),
    ("Saved to Pictures", "In Pictures gespeichert"),
    ("Video", "Video"),
    ("Saved to Videos", "In Videos gespeichert"),
    ("{minutes} min left", "noch {minutes} min"),
    ("Flash on", "Blitz an"),
    ("Flash off", "Blitz aus"),
    ("Flash automatic", "Blitz automatisch"),
    ("Light on", "Licht an"),
    ("Light off", "Licht aus"),
    ("Macro on", "Makro an"),
    ("Macro off", "Makro aus"),
    ("Try again", "Erneut versuchen"),
    ("QR code", "QR-Code"),
    ("Open link", "Link öffnen"),
    ("Wi-Fi network", "WLAN"),
    ("Network: {name}", "Netz: {name}"),
    ("Password: {password}", "Passwort: {password}"),
    ("No password", "Ohne Passwort"),
    ("Copy", "Kopieren"),
    ("Copy password", "Passwort kopieren"),
    ("Copied", "Kopiert"),
    ("Password copied", "Passwort kopiert"),
    ("Not copied", "Nicht kopiert"),
    ("Connect", "Verbinden"),
    ("Connect to {name}?", "Mit {name} verbinden?"),
    ("Connecting to {name}", "Verbinde mit {name}"),
    ("Connected to {name}", "Mit {name} verbunden"),
    ("Not connected: {error}", "Nicht verbunden: {error}"),
    ("Wi-Fi does not answer", "Das WLAN antwortet nicht"),
    ("Wi-Fi is off", "WLAN ist aus"),
    ("the network is not in range", "Das Netz ist nicht in Reichweite"),
    ("the network is not protected as the code says", "Das Netz ist anders gesichert, als der Code sagt"),
    ("the password is wrong", "Das Passwort ist falsch"),
    ("changing Wi-Fi is not allowed", "Das WLAN darf hier nicht geändert werden"),
    ("the network does not answer", "Das Netz antwortet nicht"),
    ("the network did not let the phone in", "Das Netz hat das Handy nicht zugelassen"),
    ("another network was joined meanwhile", "Inzwischen wurde ein anderes Netz verbunden"),
    ("the network was not joined", "Dem Netz konnte nicht beigetreten werden"),
    // The gallery.
    ("Photos", "Fotos"),
    ("Photo", "Foto"),
    ("1 photo", "1 Foto"),
    ("{count} photos", "{count} Fotos"),
    ("{index} of {count}", "{index} von {count}"),
    (
        "No photos yet. The ones you take appear here.",
        "Noch keine Fotos. Deine Aufnahmen erscheinen hier.",
    ),
    ("Taken", "Aufgenommen"),
    ("Size", "Auflösung"),
    ("File", "Datei"),
    ("Exposure", "Belichtung"),
    (
        "{sensor} · {speed} · gain {gain}×",
        "{sensor} · {speed} · Verstärkung {gain}×",
    ),
    (" · digital {digital}×", " · digital {digital}×"),
    ("Delete", "Löschen"),
    ("Cancel", "Abbrechen"),
    ("Delete this photo?", "Dieses Foto löschen?"),
    (
        "It is removed from Pictures/Camera. This cannot be undone.",
        "Es wird aus Pictures/Camera entfernt. Das lässt sich nicht rückgängig machen.",
    ),
    ("Photo deleted", "Foto gelöscht"),
    ("{count} selected", "{count} ausgewählt"),
    ("Delete {count} photos?", "{count} Fotos löschen?"),
    (
        "They are removed from Pictures/Camera. This cannot be undone.",
        "Sie werden aus Pictures/Camera entfernt. Das lässt sich nicht rückgängig machen.",
    ),
    ("{count} photos deleted", "{count} Fotos gelöscht"),
    ("Not deleted: {error}", "Nicht gelöscht: {error}"),
    // Dates.
    ("Today", "Heute"),
    ("Yesterday", "Gestern"),
    ("Earlier", "Früher"),
    ("January", "Januar"),
    ("February", "Februar"),
    ("March", "März"),
    ("April", "April"),
    ("May", "Mai"),
    ("June", "Juni"),
    ("July", "Juli"),
    ("August", "August"),
    ("September", "September"),
    ("October", "Oktober"),
    ("November", "November"),
    ("December", "Dezember"),
    ("{day} {month}", "{day}. {month}"),
    ("{day} {month} {year}", "{day}. {month} {year}"),
    (
        "{day} {month} {year}, {time}",
        "{day}. {month} {year}, {time}",
    ),
    // The window's title; what the camera service and braun say.
    ("Camera", "Kamera"),
    ("no camera", "Keine Kamera gefunden"),
    (
        "the camera service stopped",
        "Der Kameradienst wurde beendet",
    ),
    ("camera service: {error}", "Kameradienst: {error}"),
    (
        "saving the photo: {error}",
        "Foto nicht gespeichert: {error}",
    ),
    ("no home folder", "kein persönlicher Ordner"),
    ("no camera is open", "Es ist keine Kamera geöffnet"),
    (
        "another app took the camera",
        "Eine andere App verwendet die Kamera",
    ),
    ("no file for the photo", "keine Datei für das Foto"),
    (
        "saving the video: {error}",
        "Video nicht gespeichert: {error}",
    ),
    (
        "the video ended early: {error}",
        "Video vorzeitig beendet: {error}",
    ),
    (
        "not enough room for a video",
        "zu wenig Speicherplatz für ein Video",
    ),
    (
        "Videos/Camera cannot be made",
        "der Ordner Videos/Camera lässt sich nicht anlegen",
    ),
    ("the camera sent no video", "die Kamera hat kein Video geliefert"),
    (
        "no GPU to render the video",
        "der Grafikchip steht dafür nicht bereit",
    ),
    ("no frame from the sensor", "der Sensor liefert kein Bild"),
    ("the camera closed", "die Kamera wurde geschlossen"),
    ("a photo is being taken", "gerade wird ein Foto aufgenommen"),
    ("a video is being recorded", "gerade läuft eine Videoaufnahme"),
];

/// German sentences in the form they take when a value is 1, for
/// `denial_look::words::fill`.
pub static GERMAN_ONE: &[(&str, &str)] = &[
    ("{count} photos", "{count} Foto"),
    ("Developing {count} photos", "{count} Foto wird verarbeitet"),
];

#[cfg(test)]
mod tests {
    #[test]
    fn table_is_sound() {
        for table in [super::CHINESE, super::GERMAN, super::GERMAN_ONE] {
            assert_eq!(denial_look::words::faults(table), Vec::<String>::new());
        }
    }

    #[test]
    fn german_for_one_has_german_for_many() {
        for (english, _) in super::GERMAN_ONE {
            assert!(
                super::GERMAN.iter().any(|(each, _)| each == english),
                "{english:?}"
            );
        }
    }
}
