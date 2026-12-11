//! Zoom on macOS (Labs › Zoom speaker names). Gallery tiles (`AXTabGroup`,
//! labelled `<name>, <audio>, Video on|off`) give the roster. Captions stay on
//! screen after someone stops, so the floor is whoever's caption at the
//! bottom changed in the last [`HOLD_LOOKS`] looks, or, while it sits still,
//! for up to [`PAUSE_LOOKS`]. An older caption counts only when it gains
//! words (Zoom adds to it when two people talk over each other): scrolling
//! cuts its top off and a new read can spell it differently. Captions are
//! kept only as hashes and word counts. The tile Zoom last moved to the end
//! ([`TileOrder`]) settles two captions moving at once, starts a turn before
//! its caption shows, and is the floor when there are no captions.
//!
//! Zoom versions that leave the caption window empty to Accessibility get
//! it read as an image ([`with_caption_text`]): a line that is a tile's name
//! starts that person's caption.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Mutex;

use super::SpeakerName;
use super::adapter::{AppParticipantId, CallAppAdapter, Observation, ObservedParticipant};
use super::evidence::Untrusted;
use crate::accessibility::tree::{Node, Snapshot};

pub const BUNDLE_ID: &str = "us.zoom.xos";

pub const ADAPTER: Zoom = Zoom;

/// Zoom writes captions a few words at a time; one quiet look is a pause.
const HOLD_LOOKS: u64 = 2;

/// Zoom's captions can sit still for 2 s inside steady speech.
const PAUSE_LOOKS: u64 = 5;

/// Zoom shows a caption's first words about 1.7 s after they are spoken
/// (measured against Hex's own lines on a live call), where the speaking
/// marks naming assumes come on in about 0.5 s.
pub(super) const CAPTIONS_LATE_MS: u64 = 1_200;

const ROLES: [&str; 5] = ["me", "host", "co-host", "cohost", "guest"];

const OWN_ID: &str = "\u{0}self";

/// What Zoom's caption window is labelled with.
pub(super) const CAPTION_LABEL: &str = "caption";

/// Marks a caption table Hex filled from an image of the window.
const READ_FROM_IMAGE: &str = "hex-caption-image";

pub struct Zoom;

impl CallAppAdapter for Zoom {
    fn observe(&self, snapshot: &Snapshot) -> Observation {
        observe(snapshot, None)
    }

    fn fresh(&self) -> Option<Box<dyn CallAppAdapter + Send>> {
        Some(Box::new(Recording {
            captions: Mutex::default(),
            account: account_name,
        }))
    }
}

struct Recording {
    captions: Mutex<Captions>,
    account: fn() -> Option<String>,
}

impl CallAppAdapter for Recording {
    fn observe(&self, snapshot: &Snapshot) -> Observation {
        let mut captions = self
            .captions
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let account = (self.account)();
        observe(snapshot, Some((&mut captions, account.as_deref())))
    }
}

#[cfg(target_os = "macos")]
fn account_name() -> Option<String> {
    Some(objc2_foundation::NSFullUserName().to_string())
}

#[cfg(not(target_os = "macos"))]
fn account_name() -> Option<String> {
    None
}

/// Zoom never marks the user's own tile, so the user is the one tile named
/// after this Mac's account, by full name or, for a one-word account name,
/// by first name.
fn tile_named_for<'a>(account: &str, tile_names: &'a [SpeakerName]) -> Option<&'a SpeakerName> {
    let account = folded(account.trim());
    if account.is_empty() {
        return None;
    }
    let one_word = !account.contains(char::is_whitespace);
    let mut named = tile_names.iter().filter(|name| {
        let name = folded(name.as_str());
        name == account || (one_word && name.split_whitespace().next() == Some(account.as_str()))
    });
    let user = named.next()?;
    named.next().is_none().then_some(user)
}

/// Zoom moves whoever starts talking to the end of its tiles' Accessibility
/// order, in gallery view too, where nothing moves on screen; speaker view
/// renames its one tile. That comes about 0.3 s after they start, before
/// their caption, so it counts from two looks later, to line up with
/// [`CAPTIONS_LATE_MS`].
const TILE_LATE_LOOKS: u64 = 2;

#[derive(Default)]
struct TileOrder {
    look: u64,
    order: Option<Vec<SpeakerName>>,
    moved: Option<(SpeakerName, u64)>,
}

impl TileOrder {
    /// Who last moved to the end and how many looks ago that counts from.
    /// Only one tile moving to the end among the same names counts: people
    /// joining, leaving, or a page of the gallery changing do not.
    fn speaker(&mut self, order: Vec<SpeakerName>) -> Option<(&SpeakerName, u64)> {
        self.look += 1;
        if let Some(before) = &self.order
            && let Some(mover) = moved_to_the_end(before, &order)
        {
            self.moved = Some((mover.clone(), self.look + TILE_LATE_LOOKS));
        }
        self.order = Some(order);
        let (name, from) = self.moved.as_ref()?;
        Some((name, self.look.checked_sub(*from)?))
    }
}

fn moved_to_the_end<'a>(before: &[SpeakerName], now: &'a [SpeakerName]) -> Option<&'a SpeakerName> {
    let (mover, rest) = now.split_last()?;
    if before.len() != now.len() || before.last() == Some(mover) {
        return None;
    }
    let mut others = before.iter().filter(|name| *name != mover);
    let same_others =
        rest.iter().all(|name| others.next() == Some(name)) && others.next().is_none();
    (same_others && before.contains(mover) || before.len() == 1).then_some(mover)
}

#[derive(Default)]
pub(super) struct Captions {
    tiles: TileOrder,
    look: u64,
    last: Option<HashMap<u64, usize>>,
    last_words: Vec<(AppParticipantId, usize)>,
    changed_at: HashMap<AppParticipantId, u64>,
}

impl Captions {
    fn speaking(&mut self, rows: &[(AppParticipantId, u64, usize)]) -> Vec<AppParticipantId> {
        self.look += 1;
        let mut now: HashMap<u64, usize> = HashMap::new();
        for (_, hash, _) in rows {
            *now.entry(*hash).or_default() += 1;
        }
        if let Some(last) = &self.last {
            let mut counted: HashMap<u64, usize> = HashMap::new();
            for (index, (id, hash, words)) in rows.iter().enumerate() {
                let seen = counted.entry(*hash).or_default();
                *seen += 1;
                let grew = || {
                    self.last_words
                        .iter()
                        .any(|(before, had)| before == id && had < words)
                };
                if *seen > last.get(hash).copied().unwrap_or(0)
                    && (index + 1 == rows.len() || grew())
                {
                    self.changed_at.insert(id.clone(), self.look);
                }
            }
        }
        self.last = Some(now);
        self.last_words = rows
            .iter()
            .map(|(id, _, words)| (id.clone(), *words))
            .collect();
        let look = self.look;
        self.changed_at
            .retain(|_, at| look.saturating_sub(*at) < PAUSE_LOOKS);
        let newest = self.changed_at.values().max().copied();
        let held = |at: &u64| look.saturating_sub(*at) < HOLD_LOOKS || Some(*at) == newest;
        let mut speaking: Vec<AppParticipantId> = Vec::new();
        for (id, _, _) in rows {
            if self.changed_at.get(id).is_some_and(held) && !speaking.contains(id) {
                speaking.push(id.clone());
            }
        }
        speaking
    }

    fn forget(&mut self) {
        self.last = None;
        self.last_words.clear();
        self.changed_at.clear();
    }
}

fn observe(snapshot: &Snapshot, captions: Option<(&mut Captions, Option<&str>)>) -> Observation {
    let tiles: Vec<(SpeakerName, bool)> = snapshot.windows.iter().flat_map(tiles).collect();
    let mut tables = snapshot.windows.iter().flat_map(caption_tables);
    let table = tables.next();
    if tables.next().is_some() {
        return Observation::Untrusted(Untrusted::TwoWindows);
    }
    if tiles.is_empty() && table.is_none() {
        if let Some((captions, _)) = captions {
            captions.forget();
        }
        return Observation::NoCallWindow;
    }

    let local_name = tiles
        .iter()
        .find(|(_, is_local)| *is_local)
        .map(|(name, _)| name.clone());
    let tile_names: Vec<SpeakerName> = tiles.iter().map(|(name, _)| name.clone()).collect();
    let user = match (&local_name, &captions) {
        (None, Some((_, Some(account)))) => tile_named_for(account, &tile_names).cloned(),
        _ => None,
    };
    let mut roster: Vec<ObservedParticipant> = Vec::new();
    let mut add = |name: SpeakerName, is_local: bool| -> Option<AppParticipantId> {
        let learned = user.as_ref() == Some(&name);
        let marked = is_local || local_name.as_ref() == Some(&name);
        let is_local = marked || learned;
        let id = AppParticipantId::parse(if marked { OWN_ID } else { name.as_str() })?;
        if !roster.iter().any(|known| known.id == id) {
            roster.push(ObservedParticipant {
                id: id.clone(),
                name: Some(name),
                is_local,
            });
        }
        Some(id)
    };
    for (name, is_local) in tiles {
        add(name, is_local);
    }
    let shown_captions = match table {
        Some(table) if table.dom_id.as_deref() == Some(READ_FROM_IMAGE) => {
            image_rows(table, &tile_names)
        }
        Some(table) => caption_rows(table)
            .into_iter()
            .filter_map(|(speaker, said)| Some((shown(speaker)?, said)))
            .collect(),
        None => Vec::new(),
    };
    let rows: Vec<(AppParticipantId, u64, usize)> = shown_captions
        .into_iter()
        .filter_map(|((name, is_local), said)| {
            let hash = caption_hash(name.as_str(), &said);
            let words = said.iter().flat_map(|text| text.split_whitespace()).count();
            Some((add(name, is_local)?, hash, words))
        })
        .collect();

    let mut tile_speaker = None;
    let speaking = match captions {
        Some((captions, _)) => {
            tile_speaker = captions
                .tiles
                .speaker(tile_names.clone())
                .and_then(|(name, age)| {
                    let person = roster
                        .iter()
                        .find(|person| person.name.as_ref() == Some(name))?;
                    (!person.is_local).then(|| (person.id.clone(), age))
                });
            if table.is_some() {
                captions.speaking(&rows)
            } else {
                captions.forget();
                Vec::new()
            }
        }
        None => Vec::new(),
    };
    let is_local = |id: &AppParticipantId| {
        roster
            .iter()
            .any(|person| person.is_local && &person.id == id)
    };
    let local_speaking = speaking.iter().any(is_local);
    let remote: Vec<&AppParticipantId> = speaking.iter().filter(|id| !is_local(id)).collect();
    let floor = match (remote.as_slice(), tile_speaker) {
        ([only], _) => Some((*only).clone()),
        ([], _) if local_speaking => speaking.iter().find(|id| is_local(id)).cloned(),
        ([], Some((id, age))) if table.is_none() || age < PAUSE_LOOKS => Some(id),
        (several, Some((id, _))) if several.contains(&&id) => Some(id),
        _ => None,
    };
    Observation::Active {
        roster,
        floor,
        local_speaking,
    }
}

fn caption_hash(name: &str, said: &[&str]) -> u64 {
    let mut hasher = DefaultHasher::new();
    name.hash(&mut hasher);
    for word in said.iter().flat_map(|text| text.split_whitespace()) {
        word.hash(&mut hasher);
    }
    hasher.finish()
}

/// Captions read from an image: a line that is a tile's name starts that
/// person's caption, and the lines after it are what they said. Only the
/// two newest count (two people can talk at once), as reading an image can
/// shift older ones.
fn image_rows<'a>(
    table: &'a Node,
    tile_names: &[SpeakerName],
) -> Vec<((SpeakerName, bool), Vec<&'a str>)> {
    let mut rows: Vec<((SpeakerName, bool), Vec<&'a str>)> = Vec::new();
    for text in texts(table) {
        let header = shown(text).and_then(|(read, is_local)| {
            Some((tile_read_as(read.as_str(), tile_names)?.clone(), is_local))
        });
        match (header, rows.last_mut()) {
            (Some(speaker), _) => rows.push((speaker, Vec::new())),
            (None, Some((_, said))) => said.push(text),
            (None, None) => {}
        }
    }
    rows.retain(|(_, said)| !said.is_empty());
    let newest = rows.len().saturating_sub(2);
    rows.split_off(newest)
}

/// The tile a header read from an image names. Text recognition misreads
/// some name headers by a letter (a doubled `l`, a Cyrillic `а`), so a
/// name of six or more letters also matches within one edit in six, when no
/// other tile is as close.
fn tile_read_as<'a>(read: &str, tile_names: &'a [SpeakerName]) -> Option<&'a SpeakerName> {
    let read = folded(read);
    let mut best: Option<(usize, &SpeakerName)> = None;
    let mut tied = false;
    for name in tile_names {
        let name_folded = folded(name.as_str());
        let allowed = if name_folded.chars().count() >= 6 {
            name_folded.chars().count() / 6
        } else {
            0
        };
        let distance = crate::dictation::short_terms::edit_distance(&read, &name_folded);
        if distance > allowed {
            continue;
        }
        match best {
            Some((closest, _)) if distance > closest => {}
            Some((closest, _)) if distance == closest => tied = true,
            _ => {
                best = Some((distance, name));
                tied = false;
            }
        }
    }
    best.filter(|_| !tied).map(|(_, name)| name)
}

fn folded(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|letter| match letter {
            'а' => 'a',
            'е' => 'e',
            'о' => 'o',
            'р' => 'p',
            'с' => 'c',
            'у' => 'y',
            'х' => 'x',
            'і' => 'i',
            'ј' => 'j',
            'к' => 'k',
            other => other,
        })
        .collect()
}

/// Whether `snapshot` holds Zoom's caption window with nothing readable in
/// it.
pub(super) fn caption_window_is_empty(snapshot: &Snapshot) -> bool {
    snapshot
        .windows
        .iter()
        .any(|window| is_caption_window(window) && caption_tables(window).is_empty())
}

/// `snapshot` with `lines`, read from an image of Zoom's caption window,
/// as that window's caption table.
pub(super) fn with_caption_text(snapshot: &mut Snapshot, lines: Vec<String>) {
    let Some(window) = snapshot
        .windows
        .iter_mut()
        .find(|window| is_caption_window(window))
    else {
        return;
    };
    let texts = lines
        .into_iter()
        .map(|text| Node {
            role: Some("AXStaticText".into()),
            value: Some(text),
            ..Default::default()
        })
        .collect();
    window.children.push(Node {
        role: Some("AXTable".into()),
        title: Some("Closed caption subtitles".into()),
        dom_id: Some(READ_FROM_IMAGE.into()),
        children: texts,
        ..Default::default()
    });
}

fn is_caption_window(window: &Node) -> bool {
    window.role.as_deref() == Some("AXWindow")
        && labels(window).any(|label| label.to_ascii_lowercase().contains(CAPTION_LABEL))
}

fn tiles(window: &Node) -> Vec<(SpeakerName, bool)> {
    below(window)
        .filter(|node| node.role.as_deref() == Some("AXTabGroup"))
        .filter_map(|node| labels(node).find_map(tile_name))
        .collect()
}

fn tile_name(label: &str) -> Option<(SpeakerName, bool)> {
    let mut parts = label.trim().rsplitn(3, ", ");
    let video = parts.next()?;
    let audio = parts.next()?;
    let name = parts.next()?;
    let is_video = video.trim().to_ascii_lowercase().starts_with("video ");
    let is_audio = audio.to_ascii_lowercase().contains("audio");
    if !(is_video && is_audio) {
        return None;
    }
    shown(name)
}

fn shown(text: &str) -> Option<(SpeakerName, bool)> {
    let text = text.trim().trim_end_matches(':').trim_end();
    let roles = text
        .strip_suffix(')')
        .and_then(|open| open.rsplit_once(" ("))
        .filter(|(_, roles)| {
            roles.split(',').all(|role| {
                let role = role.trim();
                ROLES.iter().any(|known| role.eq_ignore_ascii_case(known))
            })
        });
    let (name, is_local) = match roles {
        Some((name, roles)) => (
            name,
            roles
                .split(',')
                .any(|role| role.trim().eq_ignore_ascii_case("me")),
        ),
        None => (text, false),
    };
    Some((SpeakerName::parse(name)?, is_local))
}

fn caption_tables(window: &Node) -> Vec<&Node> {
    below(window)
        .filter(|node| node.role.as_deref() == Some("AXTable"))
        .filter(|node| labels(node).any(|label| label.to_ascii_lowercase().contains(CAPTION_LABEL)))
        .collect()
}

fn caption_rows(table: &Node) -> Vec<(&str, Vec<&str>)> {
    let rows: Vec<&Node> = below(table)
        .filter(|node| node.role.as_deref() == Some("AXRow"))
        .collect();
    if rows.is_empty() {
        return texts(table)
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[name, said]| (*name, vec![*said]))
            .collect();
    }
    rows.into_iter()
        .filter_map(|row| match texts(row).as_slice() {
            [name, said @ ..] if !said.is_empty() => Some((*name, said.to_vec())),
            _ => None,
        })
        .collect()
}

fn texts(node: &Node) -> Vec<&str> {
    below(node)
        .filter(|node| node.role.as_deref() == Some("AXStaticText"))
        .filter_map(|node| {
            [&node.value, &node.title, &node.description]
                .into_iter()
                .find_map(|text| text.as_deref().filter(|text| !text.trim().is_empty()))
        })
        .collect()
}

fn labels(node: &Node) -> impl Iterator<Item = &str> {
    [&node.title, &node.description, &node.value]
        .into_iter()
        .filter_map(|label| label.as_deref())
}

fn below(node: &Node) -> impl Iterator<Item = &Node> {
    let mut stack = vec![node];
    std::iter::from_fn(move || {
        let node = stack.pop()?;
        stack.extend(node.children.iter().rev());
        Some(node)
    })
}

#[cfg(test)]
mod tests;
