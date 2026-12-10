//! Zoom on macOS (Labs › Zoom speaker names). Gallery tiles (`AXTabGroup`,
//! labelled `<name>, <audio>, Video on|off`) give the roster. Captions stay on
//! screen after someone stops, so the floor is whoever's caption changed in
//! the last [`HOLD_LOOKS`] looks, or, while no caption moves, whoever's
//! moved last for up to [`PAUSE_LOOKS`]. Captions are kept only as hashes.
//!
//! Zoom versions that leave the caption window empty to Accessibility get
//! it read as an image ([`with_caption_text`]): a line that is a tile's name
//! starts that person's caption.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, VecDeque};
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

/// Zoom never marks the user's own tile, so the user is the caption speaker
/// whose turns come with the microphone loud and louder than Zoom's audio
/// over the last [`VOICE_LOOKS`] looks (captions trail the voice), for
/// [`USER_SHARE`] of at least [`USER_LOOKS`] looks, clear of anyone else by
/// [`USER_MARGIN`]. A microphone that hears the room or the speakers stays
/// under Zoom's own audio. The guess is dropped once its share falls below
/// `USER_SHARE - USER_MARGIN`.
const VOICE_LOOKS: usize = 5;
const USER_LOOKS: u32 = 8;
const USER_SHARE: f32 = 0.8;
const USER_MARGIN: f32 = 0.3;
/// About -40 dBFS: quieter than speech into a close microphone.
const VOICE_RMS: f32 = 0.01;

pub struct Zoom;

impl CallAppAdapter for Zoom {
    fn observe(&self, snapshot: &Snapshot) -> Observation {
        observe(snapshot, None)
    }

    fn fresh(&self) -> Option<Box<dyn CallAppAdapter + Send>> {
        Some(Box::new(Recording {
            captions: Mutex::default(),
            levels: microphone_and_zoom_levels,
        }))
    }
}

struct Recording {
    captions: Mutex<Captions>,
    levels: fn() -> [f32; 2],
}

impl CallAppAdapter for Recording {
    fn observe(&self, snapshot: &Snapshot) -> Observation {
        let mut captions = self
            .captions
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        observe(snapshot, Some((&mut captions, (self.levels)())))
    }
}

fn microphone_and_zoom_levels() -> [f32; 2] {
    crate::meeting::track_activity().map(|track| if track.stale { 0.0 } else { track.rms })
}

#[derive(Default)]
pub(super) struct Captions {
    look: u64,
    last: Option<HashMap<u64, usize>>,
    changed_at: HashMap<AppParticipantId, u64>,
    levels: VecDeque<[f32; 2]>,
    heard: HashMap<SpeakerName, (u32, u32)>,
    user: Option<SpeakerName>,
}

impl Captions {
    fn speaking(&mut self, rows: &[(AppParticipantId, u64)]) -> Vec<AppParticipantId> {
        self.look += 1;
        let mut now: HashMap<u64, usize> = HashMap::new();
        for (_, hash) in rows {
            *now.entry(*hash).or_default() += 1;
        }
        if let Some(last) = &self.last {
            let mut counted: HashMap<u64, usize> = HashMap::new();
            for (id, hash) in rows {
                let seen = counted.entry(*hash).or_default();
                *seen += 1;
                if *seen > last.get(hash).copied().unwrap_or(0) {
                    self.changed_at.insert(id.clone(), self.look);
                }
            }
        }
        self.last = Some(now);
        let look = self.look;
        self.changed_at
            .retain(|_, at| look.saturating_sub(*at) < PAUSE_LOOKS);
        let newest = self.changed_at.values().max().copied();
        let held = |at: &u64| look.saturating_sub(*at) < HOLD_LOOKS || Some(*at) == newest;
        let mut speaking: Vec<AppParticipantId> = Vec::new();
        for (id, _) in rows {
            if self.changed_at.get(id).is_some_and(held) && !speaking.contains(id) {
                speaking.push(id.clone());
            }
        }
        speaking
    }

    fn forget(&mut self) {
        self.last = None;
        self.changed_at.clear();
    }

    fn learn_user(&mut self, speaking: &[SpeakerName], levels: [f32; 2]) {
        self.levels.push_back(levels);
        if self.levels.len() > VOICE_LOOKS {
            self.levels.pop_front();
        }
        let mean = |track: usize| {
            self.levels.iter().map(|look| look[track]).sum::<f32>() / self.levels.len() as f32
        };
        let voiced = mean(0) >= VOICE_RMS && mean(0) > mean(1);
        for name in speaking {
            let (looks, with_voice) = self.heard.entry(name.clone()).or_default();
            *looks += 1;
            *with_voice += u32::from(voiced);
        }
        let mut judged: Vec<(&SpeakerName, f32)> = self
            .heard
            .iter()
            .filter(|(_, (looks, _))| *looks >= USER_LOOKS)
            .map(|(name, (looks, with_voice))| (name, *with_voice as f32 / *looks as f32))
            .collect();
        if let Some(user) = &self.user {
            if judged
                .iter()
                .any(|(name, share)| *name == user && *share < USER_SHARE - USER_MARGIN)
            {
                self.user = None;
                tracing::info!("dropped the Zoom caption speaker taken for the user");
            }
            return;
        }
        judged.sort_by(|a, b| b.1.total_cmp(&a.1));
        if let [(best, share), rest @ ..] = judged.as_slice()
            && *share >= USER_SHARE
            && rest.iter().all(|(_, other)| *other <= share - USER_MARGIN)
        {
            self.user = Some((*best).clone());
            tracing::info!("worked out which Zoom caption speaker is the user");
        }
    }
}

fn observe(snapshot: &Snapshot, captions: Option<(&mut Captions, [f32; 2])>) -> Observation {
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
    let user = captions
        .as_ref()
        .and_then(|(captions, _)| captions.user.clone());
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
    let rows: Vec<(AppParticipantId, u64)> = shown_captions
        .into_iter()
        .filter_map(|((name, is_local), said)| {
            let hash = caption_hash(name.as_str(), &said);
            Some((add(name, is_local)?, hash))
        })
        .collect();

    let speaking = match captions {
        Some((captions, levels)) if table.is_some() => {
            let speaking = captions.speaking(&rows);
            if local_name.is_none() {
                let names: Vec<SpeakerName> = speaking
                    .iter()
                    .filter_map(|id| roster.iter().find(|person| &person.id == id)?.name.clone())
                    .collect();
                captions.learn_user(&names, levels);
            }
            speaking
        }
        Some((captions, _)) => {
            captions.forget();
            Vec::new()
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
    let floor = match remote.as_slice() {
        [only] => Some((*only).clone()),
        [] if local_speaking => speaking.iter().find(|id| is_local(id)).cloned(),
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
