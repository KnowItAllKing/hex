//! Labs › Zoom speaker names strings: the Labs card title and summary.
//!
//! Not yet reviewed by native speakers, like their neighbouring tables.

/// Columns: Polish, Chinese (Simplified), Japanese, German, Spanish, Ukrainian.
#[rustfmt::skip]
pub(super) const TRANSLATIONS: &[(&str, [&str; 6])] = &[
    ("Zoom speaker names", ["Nazwy mówców w Zoom", "Zoom 中的说话人姓名", "Zoom での話者名", "Sprechernamen in Zoom", "Nombres de hablantes en Zoom", "Імена мовців у Zoom"]),
    ("Name remote speakers in Zoom calls from who Zoom's captions show speaking", ["Nazywaj zdalnych mówców w rozmowach Zoom na podstawie tego, kogo napisy Zoom pokazują jako mówiącego", "根据 Zoom 字幕显示的发言者，为 Zoom 通话中的远程说话人命名", "Zoom の字幕に話している人として表示された人から、Zoom 通話のリモートの話者に名前を付けます", "Benennt entfernte Sprecher in Zoom-Anrufen danach, wen die Untertitel von Zoom als sprechend zeigen", "Pone nombre a los hablantes remotos en las llamadas de Zoom según a quién muestran hablando los subtítulos de Zoom", "Називає віддалених мовців у дзвінках Zoom за тим, кого субтитри Zoom показують як мовця"]),
];

pub(super) const FRENCH: &[(&str, &str)] = &[
    ("Zoom speaker names", "Noms des intervenants dans Zoom"),
    (
        "Name remote speakers in Zoom calls from who Zoom's captions show speaking",
        "Nommez les intervenants distants des appels Zoom d'après la personne que les sous-titres de Zoom montrent en train de parler",
    ),
];

pub(super) const PORTUGUESE: &[(&str, &str)] = &[
    ("Zoom speaker names", "Nomes de quem fala no Zoom"),
    (
        "Name remote speakers in Zoom calls from who Zoom's captions show speaking",
        "Dê nome a quem fala remotamente nas chamadas do Zoom a partir de quem as legendas do Zoom mostram falando",
    ),
];

pub(super) const RUSSIAN: &[(&str, &str)] = &[
    ("Zoom speaker names", "Имена говорящих в Zoom"),
    (
        "Name remote speakers in Zoom calls from who Zoom's captions show speaking",
        "Называть удалённых говорящих в звонках Zoom по тому, кого субтитры Zoom показывают говорящим",
    ),
];

pub(super) const HUNGARIAN: &[(&str, &str)] = &[
    ("Zoom speaker names", "Beszélők neve a Zoomban"),
    (
        "Name remote speakers in Zoom calls from who Zoom's captions show speaking",
        "Megnevezi a távoli beszélőket a Zoom-hívásokban az alapján, hogy a Zoom feliratai kit mutatnak beszélőként",
    ),
];

pub(super) const TURKISH: &[(&str, &str)] = &[
    ("Zoom speaker names", "Zoom'da konuşmacı adları"),
    (
        "Name remote speakers in Zoom calls from who Zoom's captions show speaking",
        "Zoom görüşmelerinde uzak konuşmacıları, Zoom altyazılarının konuşuyor gösterdiği kişiye göre adlandırın",
    ),
];
