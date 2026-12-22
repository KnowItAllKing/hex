//! Zoom on macOS (Labs › Zoom speaker names). Gallery tiles (`AXTabGroup`,
//! labelled `<name>, <audio>, Video on|off`) give the roster. Zoom moves
//! whoever starts talking to the end of its tiles' Accessibility order, in
//! gallery view too, where nothing moves on screen; speaker view renames its
//! one tile. The tile Zoom last moved ([`TileOrder`]) holds the floor until
//! another one moves.

use std::sync::Mutex;

use super::SpeakerName;
use super::adapter::{AppParticipantId, CallAppAdapter, Observation, ObservedParticipant};
use crate::accessibility::tree::{Node, Snapshot};

pub const BUNDLE_ID: &str = "us.zoom.xos";

pub const ADAPTER: Zoom = Zoom;

/// Zoom moves a tile about 0.3 s after its person starts talking, and a look
/// sees the move up to half a second later, so a look counts from 0.2 s
/// before it was made.
pub(super) const TILES_LATE_MS: u64 = 200;

const ROLES: [&str; 5] = ["me", "host", "co-host", "cohost", "guest"];

const OWN_ID: &str = "\u{0}self";

pub struct Zoom;

impl CallAppAdapter for Zoom {
    fn observe(&self, snapshot: &Snapshot) -> Observation {
        observe(snapshot, None)
    }

    fn fresh(&self) -> Option<Box<dyn CallAppAdapter + Send>> {
        Some(Box::new(Recording {
            tiles: Mutex::default(),
            account: account_name,
        }))
    }
}

struct Recording {
    tiles: Mutex<TileOrder>,
    account: fn() -> Option<String>,
}

impl CallAppAdapter for Recording {
    fn observe(&self, snapshot: &Snapshot) -> Observation {
        let mut tiles = self.tiles.lock().unwrap_or_else(|error| error.into_inner());
        let account = (self.account)();
        observe(snapshot, Some((&mut tiles, account.as_deref())))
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
    let account = account.trim().to_lowercase();
    if account.is_empty() {
        return None;
    }
    let one_word = !account.contains(char::is_whitespace);
    let mut named = tile_names.iter().filter(|name| {
        let name = name.as_str().to_lowercase();
        name == account || (one_word && name.split_whitespace().next() == Some(account.as_str()))
    });
    let user = named.next()?;
    named.next().is_none().then_some(user)
}

#[derive(Default)]
struct TileOrder {
    order: Option<Vec<SpeakerName>>,
    moved: Option<SpeakerName>,
}

impl TileOrder {
    /// Who last moved to the end. Only one tile moving to the end among the
    /// same names counts: people joining, leaving, or a page of the gallery
    /// changing do not.
    fn speaker(&mut self, order: Vec<SpeakerName>) -> Option<&SpeakerName> {
        if let Some(before) = &self.order
            && let Some(mover) = moved_to_the_end(before, &order)
        {
            self.moved = Some(mover.clone());
        }
        self.order = Some(order);
        self.moved.as_ref()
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

fn observe(snapshot: &Snapshot, recording: Option<(&mut TileOrder, Option<&str>)>) -> Observation {
    let tiles: Vec<(SpeakerName, bool)> = snapshot.windows.iter().flat_map(tiles).collect();
    if tiles.is_empty() {
        return Observation::NoCallWindow;
    }
    let local_name = tiles
        .iter()
        .find(|(_, is_local)| *is_local)
        .map(|(name, _)| name.clone());
    let tile_names: Vec<SpeakerName> = tiles.iter().map(|(name, _)| name.clone()).collect();
    let user = match (&local_name, &recording) {
        (None, Some((_, Some(account)))) => tile_named_for(account, &tile_names).cloned(),
        _ => None,
    };
    let mut roster: Vec<ObservedParticipant> = Vec::new();
    for (name, is_local) in tiles {
        let marked = is_local || local_name.as_ref() == Some(&name);
        let is_local = marked || user.as_ref() == Some(&name);
        let Some(id) = AppParticipantId::parse(if marked { OWN_ID } else { name.as_str() }) else {
            continue;
        };
        if !roster.iter().any(|known| known.id == id) {
            roster.push(ObservedParticipant {
                id,
                name: Some(name),
                is_local,
            });
        }
    }
    let floor = recording.and_then(|(order, _)| {
        let name = order.speaker(tile_names)?;
        let person = roster
            .iter()
            .find(|person| person.name.as_ref() == Some(name))?;
        (!person.is_local).then(|| person.id.clone())
    });
    Observation::Active {
        roster,
        floor,
        local_speaking: false,
    }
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
    let text = text.trim();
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
