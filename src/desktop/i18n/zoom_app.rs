//! Labs › Zoom speaker names strings: the Labs card title and summary.
//!
//! Not yet reviewed by native speakers, like their neighbouring tables.

/// Columns: Polish, Chinese (Simplified), Japanese, German, Spanish, Ukrainian.
#[rustfmt::skip]
pub(super) const TRANSLATIONS: &[(&str, [&str; 6])] = &[
    ("Zoom speaker names", ["Nazwy mówców w Zoom", "Zoom 中的说话人姓名", "Zoom での話者名", "Sprechernamen in Zoom", "Nombres de hablantes en Zoom", "Імена мовців у Zoom"]),
    ("Name remote speakers in Zoom calls from who Zoom marks as speaking", ["Nazywaj zdalnych mówców w rozmowach Zoom na podstawie tego, kogo Zoom oznacza jako mówiącego", "根据 Zoom 标记为正在说话的人，为 Zoom 通话中的远程说话人命名", "Zoom が話している人として示す人から、Zoom 通話のリモートの話者に名前を付けます", "Benennt entfernte Sprecher in Zoom-Anrufen danach, wen Zoom als sprechend markiert", "Pone nombre a los hablantes remotos en las llamadas de Zoom según a quién marca Zoom como hablando", "Називає віддалених мовців у дзвінках Zoom за тим, кого Zoom позначає як мовця"]),
];

pub(super) const FRENCH: &[(&str, &str)] = &[
    ("Zoom speaker names", "Noms des intervenants dans Zoom"),
    (
        "Name remote speakers in Zoom calls from who Zoom marks as speaking",
        "Nommez les intervenants distants des appels Zoom d'après la personne que Zoom signale en train de parler",
    ),
];

pub(super) const PORTUGUESE: &[(&str, &str)] = &[
    ("Zoom speaker names", "Nomes de quem fala no Zoom"),
    (
        "Name remote speakers in Zoom calls from who Zoom marks as speaking",
        "Dê nome a quem fala remotamente nas chamadas do Zoom a partir de quem o Zoom marca como falando",
    ),
];

pub(super) const RUSSIAN: &[(&str, &str)] = &[
    ("Zoom speaker names", "Имена говорящих в Zoom"),
    (
        "Name remote speakers in Zoom calls from who Zoom marks as speaking",
        "Называть удалённых говорящих в звонках Zoom по тому, кого Zoom отмечает говорящим",
    ),
];

pub(super) const HUNGARIAN: &[(&str, &str)] = &[
    ("Zoom speaker names", "Beszélők neve a Zoomban"),
    (
        "Name remote speakers in Zoom calls from who Zoom marks as speaking",
        "Megnevezi a távoli beszélőket a Zoom-hívásokban az alapján, hogy a Zoom kit jelöl beszélőként",
    ),
];

pub(super) const TURKISH: &[(&str, &str)] = &[
    ("Zoom speaker names", "Zoom'da konuşmacı adları"),
    (
        "Name remote speakers in Zoom calls from who Zoom marks as speaking",
        "Zoom görüşmelerinde uzak konuşmacıları, Zoom'un konuşuyor olarak işaretlediği kişiye göre adlandırın",
    ),
];

pub(super) const ITALIAN: &[(&str, &str)] = &[
    ("Zoom speaker names", "Nomi dei relatori in Zoom"),
    (
        "Name remote speakers in Zoom calls from who Zoom marks as speaking",
        "Dà un nome ai relatori remoti nelle chiamate Zoom in base a chi Zoom indica come relatore",
    ),
];

pub(super) const DUTCH: &[(&str, &str)] = &[
    ("Zoom speaker names", "Sprekersnamen in Zoom"),
    (
        "Name remote speakers in Zoom calls from who Zoom marks as speaking",
        "Geeft sprekers op afstand in Zoom-gesprekken een naam op basis van wie Zoom als spreker aanduidt",
    ),
];
