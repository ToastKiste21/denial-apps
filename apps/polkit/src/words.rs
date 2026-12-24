//! The dialogs' words in Simplified Chinese, as the Flutter dialog had
//! them, and in German, by their English (`denial_look::words`).

pub static CHINESE: &[(&str, &str)] = &[
    (
        "Administrator authentication required.",
        "需要管理员身份验证。",
    ),
    (
        "Authentication is required to run this command as {user}.",
        "以 {user} 身份运行此命令需要进行身份验证。",
    ),
    ("Authentication is required.", "需要进行身份验证。"),
    ("Authentication is unavailable.", "身份验证不可用。"),
    ("Authentication failed.", "身份验证失败。"),
    (
        "Authentication failed. Please try again.",
        "身份验证失败，请重试。",
    ),
    ("Too many failed attempts.", "失败次数过多。"),
    (
        "No account can authorize this action.",
        "没有可授权此操作的账户。",
    ),
    ("Password", "密码"),
    ("Authentication", "身份验证"),
    ("Enter your password", "输入密码"),
    ("Choose an account", "选择账户"),
    ("Verifying…", "正在验证…"),
    ("Preparing…", "正在准备…"),
    ("Caps Lock", "大写锁定"),
    ("Confirm", "确认"),
    ("Continue", "继续"),
    ("Close", "关闭"),
    ("Cancel", "取消"),
    ("Temporarily locked", "已暂时锁定"),
    ("Administrator", "管理员"),
    ("Allow", "允许"),
    ("Allow once", "仅允许这一次"),
    ("Always allow", "始终允许"),
    ("Decline", "拒绝"),
    ("Never allow", "始终拒绝"),
    ("Decline once", "仅拒绝这一次"),
    ("An app", "某个应用"),
    ("Open with", "打开方式"),
    ("Search apps", "搜索应用"),
    ("Always", "始终"),
    ("Just once", "仅此一次"),
    (
        "No app on this device opens this.",
        "此设备上没有可打开它的应用。",
    ),
    ("Files", "文件"),
    ("Home", "主目录"),
    ("Name", "名称"),
    ("Open", "打开"),
    ("Save", "保存"),
    ("Choose", "选择"),
    ("Replace", "替换"),
    ("Open file", "打开文件"),
    ("Save file", "保存文件"),
    ("Save files", "保存多个文件"),
    ("Choose a folder", "选择文件夹"),
    (
        "{name} is already here. Replace it?",
        "此处已有 {name}，要替换吗？",
    ),
    ("This folder cannot be opened.", "无法打开此文件夹。"),
    ("This folder is empty.", "此文件夹为空。"),
    ("Nothing here to show.", "此处没有可显示的项目。"),
];

/// The same words in German, by their English.
pub static GERMAN: &[(&str, &str)] = &[
    (
        "Administrator authentication required.",
        "Administratorrechte erforderlich.",
    ),
    (
        "Authentication is required to run this command as {user}.",
        "Um diesen Befehl als {user} auszuführen, ist eine Authentifizierung erforderlich.",
    ),
    (
        "Authentication is required.",
        "Authentifizierung ist erforderlich.",
    ),
    (
        "Authentication is unavailable.",
        "Authentifizierung ist nicht verfügbar.",
    ),
    (
        "Authentication failed.",
        "Authentifizierung fehlgeschlagen.",
    ),
    (
        "Authentication failed. Please try again.",
        "Authentifizierung fehlgeschlagen. Versuche es erneut.",
    ),
    ("Too many failed attempts.", "Zu viele Fehlversuche."),
    (
        "No account can authorize this action.",
        "Kein Konto darf diese Aktion genehmigen.",
    ),
    ("Password", "Passwort"),
    ("Authentication", "Authentifizierung"),
    ("Enter your password", "Passwort eingeben"),
    ("Choose an account", "Konto wählen"),
    ("Verifying…", "Wird geprüft\u{a0}…"),
    ("Preparing…", "Wird vorbereitet\u{a0}…"),
    ("Caps Lock", "Feststelltaste"),
    ("Confirm", "Bestätigen"),
    ("Continue", "Weiter"),
    ("Close", "Schließen"),
    ("Cancel", "Abbrechen"),
    ("Temporarily locked", "Vorübergehend gesperrt"),
    ("Administrator", "Administrator"),
    ("Allow", "Erlauben"),
    ("Allow once", "Einmal erlauben"),
    ("Always allow", "Immer erlauben"),
    ("Decline", "Ablehnen"),
    ("Never allow", "Nie erlauben"),
    ("Decline once", "Einmal ablehnen"),
    ("An app", "Eine App"),
    ("Open with", "Öffnen mit"),
    ("Search apps", "Apps suchen"),
    ("Always", "Immer"),
    ("Just once", "Nur einmal"),
    (
        "No app on this device opens this.",
        "Keine App auf diesem Gerät kann das öffnen.",
    ),
    ("Files", "Dateien"),
    ("Home", "Persönlicher Ordner"),
    ("Name", "Name"),
    ("Open", "Öffnen"),
    ("Save", "Speichern"),
    ("Choose", "Auswählen"),
    ("Replace", "Ersetzen"),
    ("Open file", "Datei öffnen"),
    ("Save file", "Datei speichern"),
    ("Save files", "Dateien speichern"),
    ("Choose a folder", "Ordner auswählen"),
    (
        "{name} is already here. Replace it?",
        "{name} ist hier schon vorhanden. Ersetzen?",
    ),
    (
        "This folder cannot be opened.",
        "Dieser Ordner kann nicht geöffnet werden.",
    ),
    ("This folder is empty.", "Dieser Ordner ist leer."),
    ("Nothing here to show.", "Hier gibt es nichts anzuzeigen."),
    // As the agent has said them on opal since 21 December: denial-portal's questions
    ("Permission", "Berechtigung"),
    ("Deny", "Ablehnen"),
    (
        "Let {name} use your location?",
        "Darf {name} deinen Standort verwenden?",
    ),
    (
        "It learns where this device is, as exactly as its GPS can tell.",
        "Die App erfährt, wo dieses Gerät ist, so genau das GPS es bestimmen kann.",
    ),
    ("Remember this answer", "Antwort merken"),
    (
        "Let {name} use all keyboard shortcuts?",
        "Darf {name} alle Tastenkürzel verwenden?",
    ),
    ("this app", "diese App"),
    (
        "While it has focus, it receives the keys Denial uses for its own shortcuts, such as Super.",
        "Solange sie den Fokus hat, erhält sie auch Tasten, die Denial für eigene Tastenkürzel nutzt, zum Beispiel Super.",
    ),
    (
        "Press {name} to use Denial's shortcuts again.",
        "Mit {name} gelten wieder Denials Tastenkürzel.",
    ),
    ("Allow remote control?", "Fernsteuerung erlauben?"),
    (
        "{name} wants to use your keyboard.",
        "{name} möchte deine Tastatur verwenden.",
    ),
    (
        "{name} wants to use your mouse.",
        "{name} möchte deine Maus verwenden.",
    ),
    (
        "{name} wants to use your keyboard and mouse.",
        "{name} möchte deine Tastatur und Maus verwenden.",
    ),
    (
        "It can type and click in every app until it stops.",
        "Bis zum Beenden kann sie in jeder App tippen und klicken.",
    ),
];

#[cfg(test)]
mod tests {
    #[test]
    fn table_is_sound() {
        for table in [super::CHINESE, super::GERMAN] {
            assert_eq!(denial_look::words::faults(table), Vec::<String>::new());
        }
    }
}
