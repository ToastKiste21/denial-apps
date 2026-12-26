//! Files' words in Simplified Chinese and in German, by their English
//! (`denial_look::words`).

pub static CHINESE: &[(&str, &str)] = &[
    // App & chrome.
    ("Files", "文件"),
    ("Browse", "浏览"),
    ("Recent", "最近"),
    ("Trash", "回收站"),
    ("Home", "主目录"),
    ("File system", "文件系统"),
    ("Places", "位置"),
    ("Bookmarks", "书签"),
    ("Storage", "存储"),
    ("Desktop", "桌面"),
    ("Documents", "文档"),
    ("Downloads", "下载"),
    ("Pictures", "图片"),
    ("Music", "音乐"),
    ("Videos", "视频"),
    ("Search files", "搜索文件"),
    ("Enter path", "输入路径"),
    ("All", "全选"),
    // File kinds.
    ("Folder", "文件夹"),
    ("Image", "图片"),
    ("Video", "视频"),
    ("Audio", "音频"),
    ("Document", "文档"),
    ("Code", "代码"),
    ("Archive", "压缩包"),
    ("Program", "程序"),
    ("Broken link", "损坏的链接"),
    ("File", "文件"),
    // Dates & sizes.
    ("Yesterday", "昨天"),
    ("{free} free of {total}", "可用 {free}，共 {total}"),
    ("{free} free", "可用 {free}"),
    ("{count} items", "{count} 个项目"),
    ("{count} items · {size}", "{count} 个项目 · {size}"),
    ("{count} selected", "已选 {count} 项"),
    ("{count} selected · {size}", "已选 {count} 项 · {size}"),
    ("{count} items selected", "已选择 {count} 个项目"),
    ("{count} items in Trash", "回收站中有 {count} 个项目"),
    ("{count} to copy", "待复制 {count} 项"),
    ("{count} to move", "待移动 {count} 项"),
    ("{size} · {files} files, {folders} folders", "{size} · {files} 个文件，{folders} 个文件夹"),
    // Empty, loading & error notices.
    ("Cannot open folder", "无法打开文件夹"),
    ("Parent folder", "上级文件夹"),
    ("Searching", "正在搜索"),
    ("Opening folder", "正在打开文件夹"),
    ("Nothing found", "未找到"),
    ("No files matching {query}", "没有与 {query} 匹配的文件"),
    ("Trash is empty", "回收站为空"),
    ("Items you delete appear here until you empty Trash.", "删除的项目会保留在此，直到清空回收站。"),
    ("No recent files", "没有最近的文件"),
    ("Files you open or save will appear here.", "您打开或保存的文件会显示在这里。"),
    ("Only hidden items here", "这里只有隐藏项目"),
    ("{count} hidden items in this folder", "此文件夹中有 {count} 个隐藏项目"),
    ("This folder is empty", "此文件夹为空"),
    ("Create a new folder or paste items here.", "新建文件夹或将项目粘贴到此。"),
    ("Folder does not exist", "文件夹不存在"),
    ("No terminal app found", "未找到终端应用"),
    ("Invalid name", "名称无效"),
    ("{name} already exists", "{name} 已存在"),
    ("Cannot rename this item", "无法重命名此项目"),
    ("No destination folder", "没有目标文件夹"),
    ("Cannot copy a folder into itself", "无法将文件夹复制到自身内部"),
    ("Cannot move a folder into itself", "无法将文件夹移动到自身内部"),
    ("Trash is unavailable", "回收站不可用"),
    ("Could not reserve space in Trash", "无法在回收站中保留位置"),
    ("Original location is unknown", "原始位置未知"),
    ("Another operation is already running", "另一项操作正在进行中"),
    // Actions & options.
    ("Open", "打开"),
    ("Preview", "预览"),
    ("Preview and properties", "预览与属性"),
    ("Properties", "属性"),
    ("Select an item to preview", "选择一个项目以预览"),
    ("Loading preview", "正在加载预览"),
    ("Showing first 32 kB", "仅显示前 32 kB"),
    ("Calculating", "正在计算"),
    ("Type", "类型"),
    ("Size", "大小"),
    ("Modified", "修改时间"),
    ("Permissions", "权限"),
    ("Target", "目标"),
    ("Original location", "原始位置"),
    ("Location", "位置"),
    ("Name", "名称"),
    ("Select items", "选择项目"),
    ("Select all", "全选"),
    ("Copy", "复制"),
    ("Cut", "剪切"),
    ("Move", "移动"),
    ("Paste", "粘贴"),
    ("Paste here", "粘贴到此"),
    ("Move here", "移动到此"),
    ("Move to {name}", "移动到 {name}"),
    ("Rename", "重命名"),
    ("Add to bookmarks", "添加到书签"),
    ("Bookmark this folder", "将此文件夹加入书签"),
    ("Remove bookmark", "移除书签"),
    ("Added to bookmarks", "已添加到书签"),
    ("Removed from bookmarks", "已从书签移除"),
    ("Copy path", "复制路径"),
    ("Path copied", "已复制路径"),
    ("Move to Trash", "移到回收站"),
    ("Restore", "还原"),
    ("Delete", "删除"),
    ("Delete permanently", "永久删除"),
    ("Empty Trash", "清空回收站"),
    ("Options", "选项"),
    ("New folder", "新建文件夹"),
    ("New file", "新建文件"),
    ("Folder name", "文件夹名称"),
    ("File name", "文件名称"),
    ("New name", "新名称"),
    ("Path", "路径"),
    ("Create", "创建"),
    ("Cancel", "取消"),
    ("Cancelling", "正在取消"),
    ("Cancelled", "已取消"),
    ("Grid view", "网格视图"),
    ("List view", "列表视图"),
    ("Sort", "排序"),
    ("Sort by", "排序方式"),
    ("Ascending", "升序"),
    ("Descending", "降序"),
    ("Order: ascending", "顺序：升序"),
    ("Order: descending", "顺序：降序"),
    ("Folders first", "文件夹优先"),
    ("On", "开"),
    ("Off", "关"),
    ("Show hidden files", "显示隐藏文件"),
    ("Hide hidden files", "隐藏隐藏文件"),
    ("Go to folder", "前往文件夹"),
    ("Open in terminal", "在终端中打开"),
    ("Refresh", "刷新"),
    // Confirmations & transfers.
    ("Delete {name}?", "删除 {name}？"),
    ("Delete {count} items?", "删除 {count} 个项目？"),
    ("This cannot be undone. The files are removed permanently.", "此操作无法撤销，文件将被永久删除。"),
    ("Empty Trash?", "清空回收站？"),
    ("Every item in Trash is permanently removed.", "回收站中的所有项目都将被永久删除。"),
    ("Copying", "正在复制"),
    ("Moving", "正在移动"),
    ("Moving to Trash", "正在移到回收站"),
    ("Restoring", "正在还原"),
    ("Deleting", "正在删除"),
    ("Emptying Trash", "正在清空回收站"),
    ("Copied {count} items", "已复制 {count} 个项目"),
    ("Moved {count} items", "已移动 {count} 个项目"),
    ("Ready to move {count} items", "准备移动 {count} 个项目"),
    ("Moved {count} items to Trash", "已将 {count} 个项目移到回收站"),
    ("Restored {count} items", "已还原 {count} 个项目"),
    ("Deleted {count} items", "已删除 {count} 个项目"),
    ("Trash emptied", "已清空回收站"),
    ("{current} of {total}", "第 {current} 个，共 {total} 个"),
    ("Move {name} to Trash?", "将 {name} 移到回收站？"),
    (
        "Move {count} items to Trash?",
        "将 {count} 个项目移到回收站？",
    ),
    (
        "You can bring it back from Trash until you empty it.",
        "清空回收站之前，可以从中还原。",
    ),
    (
        "Only things in Trash are deleted permanently",
        "只能永久删除回收站中的项目",
    ),
    ("No permission", "没有权限"),
    ("It is not there any more", "该项目已不存在"),
    ("The storage is full", "存储空间已满"),
    ("The storage cannot be written to", "无法写入该存储设备"),
    ("No preview for this format", "此格式无法预览"),
    ("{month} {day}", "{month}{day}日"),
    ("{year}-{month}-{day}", "{year}-{month}-{day}"),
    ("{year}-{month}-{day} {time}", "{year}-{month}-{day} {time}"),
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
];

/// Files's words in German.
pub static GERMAN: &[(&str, &str)] = &[
    ("Files", "Dateien"),
    ("Browse", "Orte"),
    ("Recent", "Zuletzt"),
    ("Trash", "Papierkorb"),
    ("Home", "Persönlicher Ordner"),
    ("File system", "Dateisystem"),
    ("Places", "Orte"),
    ("Bookmarks", "Lesezeichen"),
    ("Storage", "Speicher"),
    ("Desktop", "Schreibtisch"),
    ("Documents", "Dokumente"),
    ("Downloads", "Downloads"),
    ("Pictures", "Bilder"),
    ("Music", "Musik"),
    ("Videos", "Videos"),
    ("Search files", "Dateien suchen"),
    ("Enter path", "Pfad eingeben"),
    ("All", "Alle"),
    ("Folder", "Ordner"),
    ("Image", "Bild"),
    ("Video", "Video"),
    ("Audio", "Audio"),
    ("Document", "Dokument"),
    ("Code", "Quelltext"),
    ("Archive", "Archiv"),
    ("Program", "Programm"),
    ("Broken link", "Defekte Verknüpfung"),
    ("File", "Datei"),
    ("Yesterday", "Gestern"),
    ("{free} free of {total}", "{free} von {total} frei"),
    ("{free} free", "{free} frei"),
    ("{count} items", "{count} Objekte"),
    ("{count} items · {size}", "{count} Objekte · {size}"),
    ("{count} selected", "{count} ausgewählt"),
    ("{count} selected · {size}", "{count} ausgewählt · {size}"),
    ("{count} items selected", "{count} Objekte ausgewählt"),
    ("{count} items in Trash", "{count} Objekte im Papierkorb"),
    ("{count} to copy", "{count} zum Kopieren"),
    ("{count} to move", "{count} zum Verschieben"),
    (
        "{size} · {files} files, {folders} folders",
        "{size} · Dateien: {files}, Ordner: {folders}",
    ),
    ("Cannot open folder", "Ordner lässt sich nicht öffnen"),
    ("Parent folder", "Übergeordneter Ordner"),
    ("Searching", "Suche läuft"),
    ("Opening folder", "Ordner wird geöffnet"),
    ("Nothing found", "Nichts gefunden"),
    ("No files matching {query}", "Keine Dateien zu „{query}“"),
    ("Trash is empty", "Der Papierkorb ist leer"),
    (
        "Items you delete appear here until you empty Trash.",
        "Gelöschtes liegt hier, bis du den Papierkorb leerst.",
    ),
    ("No recent files", "Keine zuletzt verwendeten Dateien"),
    (
        "Files you open or save will appear here.",
        "Dateien, die du öffnest oder speicherst, erscheinen hier.",
    ),
    ("Only hidden items here", "Hier ist nur Verstecktes"),
    (
        "{count} hidden items in this folder",
        "{count} versteckte Objekte in diesem Ordner",
    ),
    ("This folder is empty", "Dieser Ordner ist leer"),
    (
        "Create a new folder or paste items here.",
        "Lege einen Ordner an oder füge hier etwas ein.",
    ),
    ("Folder does not exist", "Den Ordner gibt es nicht"),
    ("No terminal app found", "Keine Terminal-App gefunden"),
    ("Invalid name", "Ungültiger Name"),
    ("{name} already exists", "„{name}“ gibt es schon"),
    ("Cannot rename this item", "Das lässt sich nicht umbenennen"),
    ("No destination folder", "Kein Zielordner"),
    (
        "Cannot copy a folder into itself",
        "Ein Ordner lässt sich nicht in sich selbst kopieren",
    ),
    (
        "Cannot move a folder into itself",
        "Ein Ordner lässt sich nicht in sich selbst verschieben",
    ),
    ("Trash is unavailable", "Der Papierkorb ist nicht verfügbar"),
    (
        "Could not reserve space in Trash",
        "Im Papierkorb ist kein Platz für diesen Namen",
    ),
    (
        "Original location is unknown",
        "Der ursprüngliche Ort ist unbekannt",
    ),
    (
        "Another operation is already running",
        "Es läuft schon ein anderer Vorgang",
    ),
    ("Open", "Öffnen"),
    ("Preview", "Vorschau"),
    ("Preview and properties", "Vorschau und Eigenschaften"),
    ("Properties", "Eigenschaften"),
    (
        "Select an item to preview",
        "Wähle etwas für die Vorschau aus",
    ),
    ("Loading preview", "Vorschau wird geladen"),
    ("Showing first 32 kB", "Nur die ersten 32 kB"),
    ("Calculating", "Wird berechnet"),
    ("Type", "Art"),
    ("Size", "Größe"),
    ("Modified", "Geändert"),
    ("Permissions", "Rechte"),
    ("Target", "Ziel"),
    ("Original location", "Ursprünglicher Ort"),
    ("Location", "Ort"),
    ("Name", "Name"),
    ("Select items", "Auswählen"),
    ("Select all", "Alle auswählen"),
    ("Copy", "Kopieren"),
    ("Cut", "Ausschneiden"),
    ("Move", "Verschieben"),
    ("Paste", "Einfügen"),
    ("Paste here", "Hier einfügen"),
    ("Move here", "Hierher verschieben"),
    ("Move to {name}", "Nach „{name}“ verschieben"),
    ("Rename", "Umbenennen"),
    ("Add to bookmarks", "Zu Lesezeichen hinzufügen"),
    ("Bookmark this folder", "Lesezeichen für diesen Ordner"),
    ("Remove bookmark", "Lesezeichen entfernen"),
    ("Added to bookmarks", "Lesezeichen hinzugefügt"),
    ("Removed from bookmarks", "Lesezeichen entfernt"),
    ("Copy path", "Pfad kopieren"),
    ("Path copied", "Pfad kopiert"),
    ("Move to Trash", "In den Papierkorb"),
    ("Restore", "Wiederherstellen"),
    ("Delete", "Löschen"),
    ("Delete permanently", "Endgültig löschen"),
    ("Empty Trash", "Papierkorb leeren"),
    ("Options", "Optionen"),
    ("New folder", "Neuer Ordner"),
    ("New file", "Neue Datei"),
    ("Folder name", "Ordnername"),
    ("File name", "Dateiname"),
    ("New name", "Neuer Name"),
    ("Path", "Pfad"),
    ("Create", "Anlegen"),
    ("Cancel", "Abbrechen"),
    ("Cancelling", "Wird abgebrochen"),
    ("Cancelled", "Abgebrochen"),
    ("Grid view", "Rasteransicht"),
    ("List view", "Listenansicht"),
    ("Sort", "Sortieren"),
    ("Sort by", "Sortieren nach"),
    ("Ascending", "Aufsteigend"),
    ("Descending", "Absteigend"),
    ("Order: ascending", "Reihenfolge: aufsteigend"),
    ("Order: descending", "Reihenfolge: absteigend"),
    ("Folders first", "Ordner zuerst"),
    ("On", "An"),
    ("Off", "Aus"),
    ("Show hidden files", "Versteckte Dateien zeigen"),
    ("Hide hidden files", "Versteckte Dateien ausblenden"),
    ("Go to folder", "Gehe zu Ordner"),
    ("Open in terminal", "Im Terminal öffnen"),
    ("Refresh", "Aktualisieren"),
    ("Delete {name}?", "„{name}“ löschen?"),
    ("Delete {count} items?", "{count} Objekte löschen?"),
    (
        "This cannot be undone. The files are removed permanently.",
        "Das lässt sich nicht rückgängig machen. Die Dateien werden endgültig gelöscht.",
    ),
    ("Empty Trash?", "Papierkorb leeren?"),
    (
        "Every item in Trash is permanently removed.",
        "Alles im Papierkorb wird endgültig gelöscht.",
    ),
    ("Copying", "Wird kopiert"),
    ("Moving", "Wird verschoben"),
    ("Moving to Trash", "Kommt in den Papierkorb"),
    ("Restoring", "Wird wiederhergestellt"),
    ("Deleting", "Wird gelöscht"),
    ("Emptying Trash", "Papierkorb wird geleert"),
    ("Copied {count} items", "{count} Objekte kopiert"),
    ("Moved {count} items", "{count} Objekte verschoben"),
    (
        "Ready to move {count} items",
        "{count} Objekte zum Verschieben bereit",
    ),
    (
        "Moved {count} items to Trash",
        "{count} Objekte in den Papierkorb gelegt",
    ),
    (
        "Restored {count} items",
        "{count} Objekte wiederhergestellt",
    ),
    ("Deleted {count} items", "{count} Objekte gelöscht"),
    ("Trash emptied", "Papierkorb geleert"),
    ("{current} of {total}", "{current} von {total}"),
    ("Move {name} to Trash?", "„{name}“ in den Papierkorb legen?"),
    (
        "Move {count} items to Trash?",
        "{count} Objekte in den Papierkorb legen?",
    ),
    (
        "You can bring it back from Trash until you empty it.",
        "Du kannst es aus dem Papierkorb zurückholen, bis du ihn leerst.",
    ),
    (
        "Only things in Trash are deleted permanently",
        "Endgültig gelöscht wird nur, was im Papierkorb liegt",
    ),
    ("No permission", "Keine Berechtigung"),
    ("It is not there any more", "Es ist nicht mehr da"),
    ("The storage is full", "Der Speicher ist voll"),
    (
        "The storage cannot be written to",
        "Auf diesen Speicher lässt sich nicht schreiben",
    ),
    (
        "No preview for this format",
        "Keine Vorschau für dieses Format",
    ),
    ("{month} {day}", "{day}. {month}"),
    ("{year}-{month}-{day}", "{day}.{month}.{year}"),
    ("{year}-{month}-{day} {time}", "{day}.{month}.{year} {time}"),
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
];

/// German sentences in the form they take when a value is 1, for
/// `denial_look::words::fill`.
pub static GERMAN_ONE: &[(&str, &str)] = &[
    ("{count} items", "{count} Objekt"),
    ("{count} items · {size}", "{count} Objekt · {size}"),
    ("{count} items selected", "{count} Objekt ausgewählt"),
    ("{count} items in Trash", "{count} Objekt im Papierkorb"),
    (
        "{count} hidden items in this folder",
        "{count} verstecktes Objekt in diesem Ordner",
    ),
    ("Delete {count} items?", "{count} Objekt löschen?"),
    ("Copied {count} items", "{count} Objekt kopiert"),
    ("Moved {count} items", "{count} Objekt verschoben"),
    (
        "Ready to move {count} items",
        "{count} Objekt zum Verschieben bereit",
    ),
    (
        "Moved {count} items to Trash",
        "{count} Objekt in den Papierkorb gelegt",
    ),
    ("Restored {count} items", "{count} Objekt wiederhergestellt"),
    ("Deleted {count} items", "{count} Objekt gelöscht"),
    (
        "Move {count} items to Trash?",
        "{count} Objekt in den Papierkorb legen?",
    ),
];

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{CHINESE, GERMAN, GERMAN_ONE};

    fn has(table: &[(&str, &str)], english: &str) -> bool {
        table.iter().any(|(each, _)| *each == english)
    }

    #[test]
    fn tables_are_sound() {
        for table in [CHINESE, GERMAN, GERMAN_ONE] {
            assert_eq!(denial_look::words::faults(table), Vec::<String>::new());
        }
        for (english, _) in CHINESE {
            assert!(has(GERMAN, english), "no German for {english:?}");
        }
        for (english, _) in GERMAN_ONE {
            assert!(has(GERMAN, english), "German for one only: {english:?}");
        }
    }

    /// Every sentence the sources hand to `tr` or `fill` has its German.
    #[test]
    fn every_sentence_shown_has_german() {
        fn look(folder: &Path, missing: &mut Vec<String>) {
            for entry in std::fs::read_dir(folder).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    look(&path, missing);
                } else if path.extension().is_some_and(|end| end == "rs")
                    && !path.ends_with("words.rs")
                {
                    let text = std::fs::read_to_string(&path).unwrap();
                    for call in ["tr(", "fill(", "say("] {
                        for (at, _) in text.match_indices(call) {
                            let rest = text[at + call.len()..].trim_start();
                            let Some(rest) = rest.strip_prefix('"') else {
                                continue;
                            };
                            let english = &rest[..rest.find('"').unwrap()];
                            if !has(GERMAN, english) {
                                missing.push(format!("{}: {english:?}", path.display()));
                            }
                        }
                    }
                }
            }
        }
        let mut missing = Vec::new();
        look(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut missing,
        );
        assert_eq!(missing, Vec::<String>::new());
    }
}
