//! Sensors' words in Simplified Chinese and in German, by their English
//! (`denial_look::words`).

pub static CHINESE: &[(&str, &str)] = &[
    ("Sensors", "传感器"),
    // Orientation.
    ("Orientation", "方向"),
    ("No reading yet", "尚无读数"),
    ("Tilt the device to take one", "倾斜设备以获取读数"),
    ("Upright", "竖直向上"),
    ("Upside down", "上下颠倒"),
    ("Left edge up", "左侧朝上"),
    ("Right edge up", "右侧朝上"),
    ("Not turned", "未旋转"),
    ("Turned 180°", "旋转了 180°"),
    ("Turned 90° clockwise", "顺时针旋转了 90°"),
    ("Turned 90° counterclockwise", "逆时针旋转了 90°"),
    // Compass.
    ("Compass", "指南针"),
    ("Turn the device to take one", "转动设备以获取读数"),
    ("N", "北"),
    ("NE", "东北"),
    ("E", "东"),
    ("SE", "东南"),
    ("S", "南"),
    ("SW", "西南"),
    ("W", "西"),
    ("NW", "西北"),
    (
        "Not calibrated: move the device in a figure 8",
        "未校准：请将设备按 8 字形移动",
    ),
    (
        "Low accuracy: move the device in a figure 8",
        "精度低：请将设备按 8 字形移动",
    ),
    ("Medium accuracy", "精度中等"),
    ("High accuracy", "精度高"),
    // Accelerometer and gyroscope.
    ("Accelerometer", "加速度计"),
    ("Level", "水平"),
    ("Tilted {angle}°", "倾斜 {angle}°"),
    ("Gyroscope", "陀螺仪"),
    ("Still", "静止"),
    ("Turning {speed}°/s", "正在转动 {speed}°/秒"),
    ("Pitch", "俯仰"),
    ("Roll", "横滚"),
    ("Yaw", "偏航"),
    // Ambient light.
    ("Ambient light", "环境光"),
    ("Dark", "黑暗"),
    ("Dim", "昏暗"),
    ("Indoors", "室内"),
    ("Bright indoors", "明亮室内"),
    ("Daylight", "日光"),
    ("Direct sun", "阳光直射"),
    ("1 min ago", "1 分钟前"),
    ("Now", "现在"),
    // Proximity.
    ("Proximity", "接近"),
    ("Near", "有物体靠近"),
    ("Clear", "无遮挡"),
    ("Something covers the sensor", "有物体遮住了传感器"),
    ("Nothing in front of the sensor", "传感器前方没有物体"),
    // When there is nothing to show.
    ("The sensor service is not running", "传感器服务未运行"),
    (
        "Readings show here once steinerd starts.",
        "steinerd 启动后，读数会显示在这里。",
    ),
    ("No sensors found", "未找到传感器"),
    (
        "steinerd reaches no sensor on the sensor core.",
        "steinerd 在传感器核心上未找到任何传感器。",
    ),
];

/// The same words in German, by their English.
pub static GERMAN: &[(&str, &str)] = &[
    ("Sensors", "Sensoren"),
    // Orientation.
    ("Orientation", "Ausrichtung"),
    ("No reading yet", "Noch kein Messwert"),
    (
        "Tilt the device to take one",
        "Neige das Gerät, um einen zu erhalten",
    ),
    ("Upright", "Aufrecht"),
    ("Upside down", "Kopfüber"),
    ("Left edge up", "Linke Kante oben"),
    ("Right edge up", "Rechte Kante oben"),
    ("Not turned", "Nicht gedreht"),
    ("Turned 180°", "Um 180° gedreht"),
    ("Turned 90° clockwise", "Um 90° im Uhrzeigersinn gedreht"),
    (
        "Turned 90° counterclockwise",
        "Um 90° gegen den Uhrzeigersinn gedreht",
    ),
    // Compass.
    ("Compass", "Kompass"),
    (
        "Turn the device to take one",
        "Dreh das Gerät, um einen zu erhalten",
    ),
    ("N", "N"),
    ("NE", "NO"),
    ("E", "O"),
    ("SE", "SO"),
    ("S", "S"),
    ("SW", "SW"),
    ("W", "W"),
    ("NW", "NW"),
    (
        "Not calibrated: move the device in a figure 8",
        "Nicht kalibriert: Beweg das Gerät in Form einer 8",
    ),
    (
        "Low accuracy: move the device in a figure 8",
        "Geringe Genauigkeit: Beweg das Gerät in Form einer 8",
    ),
    ("Medium accuracy", "Mittlere Genauigkeit"),
    ("High accuracy", "Hohe Genauigkeit"),
    // Accelerometer and gyroscope.
    ("Accelerometer", "Beschleunigungssensor"),
    ("Level", "Wasserwaage"),
    ("Tilted {angle}°", "Um {angle}° geneigt"),
    ("Gyroscope", "Gyroskop"),
    ("Still", "Ruhig"),
    ("Turning {speed}°/s", "Dreht sich mit {speed}°/s"),
    ("Pitch", "Nicken"),
    ("Roll", "Rollen"),
    ("Yaw", "Gieren"),
    // Ambient light.
    ("Ambient light", "Umgebungslicht"),
    ("Dark", "Dunkel"),
    ("Dim", "Dämmrig"),
    ("Indoors", "Innenraum"),
    ("Bright indoors", "Heller Innenraum"),
    ("Daylight", "Tageslicht"),
    ("Direct sun", "Direkte Sonne"),
    ("1 min ago", "Vor 1 min"),
    ("Now", "Jetzt"),
    // Proximity.
    ("Proximity", "Annäherung"),
    ("Near", "Nah"),
    ("Clear", "Frei"),
    ("Something covers the sensor", "Etwas verdeckt den Sensor"),
    ("Nothing in front of the sensor", "Nichts vor dem Sensor"),
    // When there is nothing to show.
    (
        "The sensor service is not running",
        "Der Sensordienst läuft nicht",
    ),
    (
        "Readings show here once steinerd starts.",
        "Messwerte erscheinen hier, sobald steinerd läuft.",
    ),
    ("No sensors found", "Keine Sensoren gefunden"),
    (
        "steinerd reaches no sensor on the sensor core.",
        "steinerd erreicht keinen Sensor auf dem Sensorkern.",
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
