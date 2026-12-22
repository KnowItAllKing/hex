use super::*;
use crate::meeting::speakers::registry::{CallApp, adapter_for};

fn node(role: &str, children: Vec<Node>) -> Node {
    Node {
        role: Some(role.into()),
        children,
        ..Default::default()
    }
}

fn tile(label: &str) -> Node {
    let button = Node {
        description: label.split(", ").next().map(str::to_owned),
        ..node("AXButton", Vec::new())
    };
    Node {
        description: Some(label.into()),
        ..node("AXTabGroup", vec![button])
    }
}

fn window(children: Vec<Node>) -> Node {
    Node {
        title: Some("Zoom Meeting".into()),
        ..node("AXWindow", vec![node("AXGroup", children)])
    }
}

fn snapshot(windows: Vec<Node>) -> Snapshot {
    Snapshot {
        windows,
        ..Default::default()
    }
}

fn id(shown: &str) -> AppParticipantId {
    AppParticipantId::parse(shown).unwrap()
}

fn own_id() -> AppParticipantId {
    id(OWN_ID)
}

fn everyone() -> Vec<ObservedParticipant> {
    let person = |id, name, is_local| ObservedParticipant {
        id,
        name: SpeakerName::parse(name),
        is_local,
    };
    vec![
        person(id("Alice"), "Alice", false),
        person(id("Bob"), "Bob", false),
        person(own_id(), "Carol", true),
    ]
}

fn floor(observation: &Observation) -> Option<AppParticipantId> {
    match observation {
        Observation::Active { floor, .. } => floor.clone(),
        other => panic!("no call was read: {other:?}"),
    }
}

fn a_call(order: &[&str]) -> Snapshot {
    let tiles = order
        .iter()
        .map(|name| tile(&format!("{name}, Computer audio unmuted, Video on")))
        .collect();
    snapshot(vec![window(tiles)])
}

fn recording(account: fn() -> Option<String>) -> Box<dyn CallAppAdapter + Send> {
    Box::new(Recording {
        tiles: Mutex::default(),
        account,
    })
}

#[test]
fn the_gallery_is_everyone_on_the_call_and_one_look_names_no_speaker() {
    assert_eq!(
        ADAPTER.observe(&a_call(&["Alice", "Bob", "Carol (me)"])),
        Observation::Active {
            roster: everyone(),
            floor: None,
            local_speaking: false,
        }
    );
}

#[test]
fn the_tile_zoom_moves_to_the_end_holds_the_floor_until_another_moves() {
    let zoom = recording(|| None);
    let look = |order: &[&str]| floor(&Observation::of(&a_call(order), &*zoom));
    assert_eq!(look(&["Alice", "Bob", "Carol (me)"]), None);
    assert_eq!(look(&["Bob", "Carol (me)", "Alice"]), Some(id("Alice")));
    assert_eq!(look(&["Bob", "Carol (me)", "Alice"]), Some(id("Alice")));
    assert_eq!(look(&["Carol (me)", "Alice", "Bob"]), Some(id("Bob")));
    assert_eq!(
        look(&["Carol (me)", "Alice", "Bob", "Dana"]),
        Some(id("Bob")),
        "someone joining is not someone talking"
    );
    assert_eq!(
        look(&["Alice", "Bob", "Dana", "Carol (me)"]),
        None,
        "the user talking ends the remote floor"
    );
}

#[test]
fn the_tile_named_for_this_macs_account_is_the_user() {
    let zoom = recording(|| Some("Carol".to_owned()));
    let look = |order: &[&str]| Observation::of(&a_call(order), &*zoom);
    look(&["Alice", "Carol"]);
    let seen = look(&["Carol", "Alice"]);
    match &seen {
        Observation::Active { roster, .. } => {
            let named = |shown| {
                roster
                    .iter()
                    .find(|person| person.name == SpeakerName::parse(shown))
                    .unwrap()
            };
            assert!(named("Carol").is_local, "{roster:?}");
            assert_eq!(named("Carol").id, id("Carol"));
            assert!(!named("Alice").is_local, "{roster:?}");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(floor(&seen), Some(id("Alice")));
    assert_eq!(floor(&look(&["Alice", "Carol"])), None);
}

#[test]
fn a_window_without_tiles_is_no_call() {
    let home = window(vec![node("AXButton", Vec::new())]);
    assert_eq!(
        ADAPTER.observe(&snapshot(vec![home])),
        Observation::NoCallWindow
    );
}

#[test]
fn a_tile_label_gives_the_name_before_the_audio_and_video() {
    let name =
        |label| tile_name(label).map(|(name, is_local)| (name.as_str().to_owned(), is_local));
    let plain = |shown: &str, is_local| Some((shown.to_owned(), is_local));
    assert_eq!(
        name("Alice, Computer audio muted, Video on"),
        plain("Alice", false)
    );
    assert_eq!(
        name("Doe, Jane, Telephone audio unmuted, Video off"),
        plain("Doe, Jane", false)
    );
    assert_eq!(
        name("Carol (me), Computer audio muted, Video on"),
        plain("Carol", true)
    );
    assert_eq!(
        name("Carol (Host, me), Computer audio muted, Video on"),
        plain("Carol", true)
    );
    assert_eq!(
        name("Dana (Co-host), Computer audio muted, Video on"),
        plain("Dana", false)
    );
    assert_eq!(
        name("Robert (Bob), Computer audio muted, Video on"),
        plain("Robert (Bob)", false)
    );
    for other in [
        "Alice",
        "Alice, Video on",
        "Alice, Computer audio muted",
        "Mute audio, Start video",
        ", Computer audio muted, Video on",
        "",
    ] {
        assert_eq!(name(other), None, "{other:?}");
    }
}

#[test]
fn zoom_is_read_by_this_adapter_under_its_bundle_id() {
    let adapter = adapter_for(CallApp::Bundle(BUNDLE_ID)).unwrap();
    let call = a_call(&["Alice", "Bob"]);
    assert_eq!(Observation::of(&call, adapter), ADAPTER.observe(&call));
    assert!(adapter_for(CallApp::Site(BUNDLE_ID)).is_none());
}

#[test]
fn an_account_name_matches_one_tile_by_full_or_first_name() {
    let names = ["Dana Reyes", "Dan Ortiz", "Sam", "Ann Lee", "Ann Ross"]
        .map(|name| SpeakerName::parse(name).unwrap());
    let user = |account: &str| tile_named_for(account, &names).map(|name| name.as_str().to_owned());
    assert_eq!(user("Dana").as_deref(), Some("Dana Reyes"));
    assert_eq!(user("dana reyes").as_deref(), Some("Dana Reyes"));
    assert_eq!(user("Dan").as_deref(), Some("Dan Ortiz"));
    assert_eq!(user("Sam").as_deref(), Some("Sam"));
    assert_eq!(user("Dana Smith"), None);
    assert_eq!(user("Ann"), None, "two tiles share the first name");
    assert_eq!(user("  "), None);
}

#[test]
fn only_one_tile_moving_to_the_end_among_the_same_names_is_a_speaker() {
    let names = |list: &[&str]| -> Vec<SpeakerName> {
        list.iter()
            .map(|name| SpeakerName::parse(name).unwrap())
            .collect()
    };
    let mover = |before: &[&str], now: &[&str]| {
        moved_to_the_end(&names(before), &names(now)).map(|name| name.as_str().to_owned())
    };
    assert_eq!(
        mover(&["A", "B", "C"], &["A", "C", "B"]).as_deref(),
        Some("B")
    );
    assert_eq!(
        mover(&["A", "B", "C"], &["B", "C", "A"]).as_deref(),
        Some("A")
    );
    assert_eq!(mover(&["A"], &["B"]).as_deref(), Some("B"), "speaker view");
    assert_eq!(mover(&["A", "B", "C"], &["A", "B", "C"]), None);
    assert_eq!(mover(&["A", "B", "C"], &["B", "A", "C"]), None);
    assert_eq!(mover(&["A", "B", "C"], &["C", "A", "B"]), None);
    assert_eq!(mover(&["A", "B"], &["A", "B", "D"]), None, "someone joined");
    assert_eq!(
        mover(&["A", "B", "C"], &["A", "B", "D"]),
        None,
        "a new page"
    );
}
