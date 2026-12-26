//! Gallery's words in Simplified Chinese and in German, by their English
//! (`denial_look::words`).

pub const CHINESE: &[(&str, &str)] = &[
    ("Gallery", "图库"),
    ("Photos", "照片"),
    ("Albums", "相册"),
    ("Favorites", "收藏"),
    ("Videos", "视频"),
    ("Search photos and albums", "搜索照片和相册"),
    ("Search", "搜索"),
    ("All photos", "所有照片"),
    ("Today", "今天"),
    ("Yesterday", "昨天"),
    ("January", "一月"),
    ("February", "二月"),
    ("March", "三月"),
    ("April", "四月"),
    ("May", "五月"),
    ("June", "六月"),
    ("July", "七月"),
    ("August", "八月"),
    ("September", "九月"),
    ("October", "十月"),
    ("November", "十一月"),
    ("December", "十二月"),
    ("{day} {month}", "{month}{day}日"),
    ("{day} {month} {year}", "{year}年{month}{day}日"),
    ("{day} {month} {year}, {time}", "{year}年{month}{day}日 {time}"),
    ("1 item", "1 项"),
    ("{count} items", "{count} 项"),
    ("1 photo", "1 张照片"),
    ("{count} photos", "{count} 张照片"),
    ("1 video", "1 个视频"),
    ("{count} videos", "{count} 个视频"),
    ("{index} of {count}", "第 {index} / {count} 项"),
    ("No photos yet", "还没有照片"),
    (
        "Photos and videos from Pictures and Videos appear here.",
        "图片和视频文件夹中的内容会显示在这里。",
    ),
    ("No favorites yet", "还没有收藏"),
    (
        "Mark photos or videos with the heart button to find them quickly.",
        "点击心形按钮收藏照片或视频，以便快速查找。",
    ),
    ("No videos yet", "还没有视频"),
    ("No albums yet", "还没有相册"),
    ("No matching photos", "没有找到匹配的照片"),
    ("Try another filename, folder or date.", "请尝试其他文件名、文件夹或日期。"),
    ("Newest first", "最新优先"),
    ("Oldest first", "最早优先"),
    ("Info", "详情"),
    ("Edit", "编辑"),
    ("Favorite", "收藏"),
    ("Unfavorite", "取消收藏"),
    ("Delete", "删除"),
    ("Cancel", "取消"),
    ("Close", "关闭"),
    ("Done", "完成"),
    ("Save", "保存"),
    ("Save copy", "另存副本"),
    ("Replace", "覆盖原图"),
    ("Reset", "重置"),
    ("More", "更多"),
    ("Set as wallpaper", "设为壁纸"),
    ("Open in external editor", "在外部编辑器中打开"),
    ("External editor", "外部编辑器"),
    ("Open with system app", "使用系统应用打开"),
    ("Could not play this video: {error}", "无法播放此视频：{error}"),
    ("Copy path", "复制路径"),
    ("Path copied", "已复制路径"),
    ("Wallpaper updated", "壁纸已更新"),
    ("Could not set wallpaper: {error}", "无法设置壁纸：{error}"),
    ("Added to favorites", "已添加到收藏"),
    ("Removed from favorites", "已从收藏中移除"),
    ("Not deleted: {error}", "删除失败：{error}"),
    ("Delete this photo?", "要删除这张照片吗？"),
    ("Delete this video?", "要删除这个视频吗？"),
    ("Taken", "拍摄时间"),
    ("Dimensions", "尺寸"),
    ("File", "文件"),
    ("Folder", "文件夹"),
    ("Camera", "相机"),
    ("Lens", "镜头"),
    ("Exposure", "曝光"),
    ("{sensor} · {speed} · gain {gain}×", "{sensor} · {speed} · 增益 {gain}×"),
    (" · digital {digital}×", " · 数码 {digital}×"),
    ("Rotate left", "向左旋转"),
    ("Rotate right", "向右旋转"),
    ("Flip horizontal", "水平翻转"),
    ("Flip vertical", "垂直翻转"),
    ("Crop", "裁剪"),
    ("Free", "自由"),
    ("Original", "原比例"),
    ("Saving...", "正在保存..."),
    ("Saved copy", "已保存副本"),
    ("Saved changes", "已保存更改"),
    ("Save failed: {error}", "保存失败：{error}"),
    ("Replace the original photo?", "要覆盖原照片吗？"),
    (
        "The original file will be overwritten with your edits.",
        "原始文件将被编辑后的版本覆盖。",
    ),
    ("Discard edits?", "要放弃编辑吗？"),
    ("Your unsaved crop or rotation changes will be lost.", "未保存的裁剪或旋转更改将会丢失。"),
    ("Discard", "放弃"),
    ("Keep editing", "继续编辑"),
    ("Choose an external editor", "选择外部编辑器"),
    (
        "No image editors were found in your applications. You can still open the file with the system default handler.",
        "未找到已安装的图像编辑器。你仍可以使用系统默认应用打开此文件。",
    ),
    ("Could not open app: {error}", "无法打开应用：{error}"),
    ("Refresh", "刷新"),
    ("Zoom in", "放大"),
    ("Zoom out", "缩小"),
    ("Fit to window", "适应窗口"),
    ("Library", "媒体库"),
    (
        "It goes to Trash. Files can bring it back until you empty Trash.",
        "它会移到回收站。清空回收站之前，可以在“文件”中还原。",
    ),
    ("Moved to Trash", "已移到回收站"),
    (
        "Gallery cannot show {format} pictures",
        "图库无法显示 {format} 图片",
    ),
    ("This picture cannot be read", "无法读取此图片"),
    (
        "Another app may open it: see More.",
        "其他应用也许可以打开：见“更多”。",
    ),
    ("Screenshots", "截图"),
    ("Pictures", "图片"),
    ("Wallpapers", "壁纸"),
    ("No permission", "没有权限"),
    ("It is not there any more", "该项目已不存在"),
    ("The storage is full", "存储空间已满"),
    ("The storage cannot be written to", "无法写入该存储设备"),
];

/// Gallery's words in German.
pub static GERMAN: &[(&str, &str)] = &[
    ("Gallery", "Galerie"),
    ("Photos", "Fotos"),
    ("Albums", "Alben"),
    ("Favorites", "Favoriten"),
    ("Videos", "Videos"),
    ("Search photos and albums", "Fotos und Alben suchen"),
    ("Search", "Suche"),
    ("All photos", "Alle Fotos"),
    ("Today", "Heute"),
    ("Yesterday", "Gestern"),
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
    ("1 item", "1 Objekt"),
    ("{count} items", "{count} Objekte"),
    ("1 photo", "1 Foto"),
    ("{count} photos", "{count} Fotos"),
    ("1 video", "1 Video"),
    ("{count} videos", "{count} Videos"),
    ("{index} of {count}", "{index} von {count}"),
    ("No photos yet", "Noch keine Fotos"),
    (
        "Photos and videos from Pictures and Videos appear here.",
        "Fotos und Videos aus den Ordnern „Pictures“ und „Videos“ erscheinen hier.",
    ),
    ("No favorites yet", "Noch keine Favoriten"),
    (
        "Mark photos or videos with the heart button to find them quickly.",
        "Markiere Fotos oder Videos mit dem Herz, dann findest du sie schnell wieder.",
    ),
    ("No videos yet", "Noch keine Videos"),
    ("No albums yet", "Noch keine Alben"),
    ("No matching photos", "Keine passenden Fotos"),
    (
        "Try another filename, folder or date.",
        "Versuche einen anderen Dateinamen, Ordner oder ein anderes Datum.",
    ),
    ("Newest first", "Neueste zuerst"),
    ("Oldest first", "Älteste zuerst"),
    ("Info", "Info"),
    ("Edit", "Bearbeiten"),
    ("Favorite", "Favorit"),
    ("Unfavorite", "Kein Favorit mehr"),
    ("Delete", "Löschen"),
    ("Cancel", "Abbrechen"),
    ("Close", "Schließen"),
    ("Done", "Fertig"),
    ("Save", "Speichern"),
    ("Save copy", "Kopie speichern"),
    ("Replace", "Ersetzen"),
    ("Reset", "Zurücksetzen"),
    ("More", "Mehr"),
    ("Set as wallpaper", "Als Hintergrundbild"),
    ("Open in external editor", "In anderem Editor öffnen"),
    ("External editor", "Anderer Editor"),
    ("Open with system app", "Mit anderer App öffnen"),
    (
        "Could not play this video: {error}",
        "Video lässt sich nicht abspielen: {error}",
    ),
    ("Copy path", "Pfad kopieren"),
    ("Path copied", "Pfad kopiert"),
    ("Wallpaper updated", "Hintergrundbild geändert"),
    (
        "Could not set wallpaper: {error}",
        "Hintergrundbild nicht geändert: {error}",
    ),
    ("Added to favorites", "Zu Favoriten hinzugefügt"),
    ("Removed from favorites", "Aus Favoriten entfernt"),
    ("Not deleted: {error}", "Nicht gelöscht: {error}"),
    ("Delete this photo?", "Dieses Foto löschen?"),
    ("Delete this video?", "Dieses Video löschen?"),
    ("Taken", "Aufgenommen"),
    ("Dimensions", "Größe"),
    ("File", "Datei"),
    ("Folder", "Ordner"),
    ("Camera", "Kamera"),
    ("Lens", "Objektiv"),
    ("Exposure", "Belichtung"),
    (
        "{sensor} · {speed} · gain {gain}×",
        "{sensor} · {speed} · Verstärkung {gain}×",
    ),
    (" · digital {digital}×", " · digital {digital}×"),
    ("Rotate left", "Nach links drehen"),
    ("Rotate right", "Nach rechts drehen"),
    ("Flip horizontal", "Waagerecht spiegeln"),
    ("Flip vertical", "Senkrecht spiegeln"),
    ("Crop", "Zuschneiden"),
    ("Free", "Frei"),
    ("Original", "Original"),
    ("Saving...", "Wird gespeichert …"),
    ("Saved copy", "Kopie gespeichert"),
    ("Saved changes", "Änderungen gespeichert"),
    ("Save failed: {error}", "Nicht gespeichert: {error}"),
    ("Replace the original photo?", "Originalfoto ersetzen?"),
    (
        "The original file will be overwritten with your edits.",
        "Die Originaldatei wird mit deinen Änderungen überschrieben.",
    ),
    ("Discard edits?", "Änderungen verwerfen?"),
    (
        "Your unsaved crop or rotation changes will be lost.",
        "Nicht gespeicherte Änderungen gehen verloren.",
    ),
    ("Discard", "Verwerfen"),
    ("Keep editing", "Weiter bearbeiten"),
    ("Choose an external editor", "Anderen Editor wählen"),
    (
        "No image editors were found in your applications. You can still open the file with the system default handler.",
        "Unter deinen Apps ist kein Bildeditor. Du kannst die Datei trotzdem mit der dafür eingestellten App öffnen.",
    ),
    (
        "Could not open app: {error}",
        "App lässt sich nicht öffnen: {error}",
    ),
    ("Refresh", "Aktualisieren"),
    ("Zoom in", "Vergrößern"),
    ("Zoom out", "Verkleinern"),
    ("Fit to window", "An Fenster anpassen"),
    ("Library", "Mediathek"),
    (
        "It goes to Trash. Files can bring it back until you empty Trash.",
        "Es kommt in den Papierkorb. Mit „Dateien“ kannst du es zurückholen, bis du ihn leerst.",
    ),
    ("Moved to Trash", "In den Papierkorb gelegt"),
    (
        "Gallery cannot show {format} pictures",
        "Die Galerie kann keine {format}-Bilder zeigen",
    ),
    (
        "This picture cannot be read",
        "Dieses Bild lässt sich nicht lesen",
    ),
    (
        "Another app may open it: see More.",
        "Vielleicht kann es eine andere App: siehe „Mehr“.",
    ),
    ("Screenshots", "Bildschirmfotos"),
    ("Pictures", "Bilder"),
    ("Wallpapers", "Hintergrundbilder"),
    ("No permission", "Keine Berechtigung"),
    ("It is not there any more", "Es ist nicht mehr da"),
    ("The storage is full", "Der Speicher ist voll"),
    (
        "The storage cannot be written to",
        "Auf diesen Speicher lässt sich nicht schreiben",
    ),
];

/// German sentences in the form they take when a value is 1, for
/// `denial_look::words::fill`.
pub static GERMAN_ONE: &[(&str, &str)] = &[];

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
