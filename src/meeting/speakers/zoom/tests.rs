use super::*;
use crate::meeting::speakers::reader::PollState;
use crate::meeting::speakers::registry::{CallApp, adapter_for};

fn node(role: &str, children: Vec<Node>) -> Node {
    Node {
        role: Some(role.into()),
        children,
        ..Default::default()
    }
}

fn text(value: &str) -> Node {
    Node {
        value: Some(value.into()),
        ..node("AXStaticText", Vec::new())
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

fn captions(said: &[(&str, &str)]) -> Node {
    let texts = said
        .iter()
        .flat_map(|(who, what)| [text(who), text(what)])
        .collect();
    Node {
        description: Some("Closed caption subtitles".into()),
        ..node("AXTable", texts)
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

fn a_call(said: Option<&[(&str, &str)]>) -> Snapshot {
    let mut children = vec![
        tile("Alice, Computer audio unmuted, Video on"),
        tile("Bob, Computer audio muted, Video off"),
        tile("Carol (me), Computer audio unmuted, Video on"),
    ];
    children.extend(said.map(captions));
    snapshot(vec![window(children)])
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

fn recording() -> Box<dyn CallAppAdapter + Send> {
    Box::new(Recording {
        captions: Mutex::default(),
        account: || None,
    })
}

fn floor(observation: &Observation) -> Option<AppParticipantId> {
    match observation {
        Observation::Active { floor, .. } => floor.clone(),
        other => panic!("no call was read: {other:?}"),
    }
}

fn local_speaking(observation: &Observation) -> bool {
    match observation {
        Observation::Active { local_speaking, .. } => *local_speaking,
        other => panic!("no call was read: {other:?}"),
    }
}

fn floors(looks: &[Option<&[(&str, &str)]>]) -> Vec<Option<AppParticipantId>> {
    let zoom = recording();
    looks
        .iter()
        .map(|said| floor(&Observation::of(&a_call(*said), &*zoom)))
        .collect()
}

#[test]
fn the_gallery_is_everyone_on_the_call_and_one_look_names_no_speaker() {
    let said: &[(&str, &str)] = &[("Alice", "hello there")];
    for look in [a_call(None), a_call(Some(said))] {
        assert_eq!(
            ADAPTER.observe(&look),
            Observation::Active {
                roster: everyone(),
                floor: None,
                local_speaking: false,
            }
        );
    }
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
fn a_caption_still_being_written_is_who_is_speaking() {
    let a1: &[(&str, &str)] = &[("Alice", "so the plan")];
    let a2: &[(&str, &str)] = &[("Alice", "so the plan is")];
    let a3: &[(&str, &str)] = &[("Alice", "so the plan is to ship")];
    let b1: &[(&str, &str)] = &[("Alice", "so the plan is to ship"), ("Bob", "sounds")];
    let b2: &[(&str, &str)] = &[("Alice", "so the plan is to ship"), ("Bob", "sounds good")];
    let alice = Some(id("Alice"));
    let bob = Some(id("Bob"));
    assert_eq!(
        floors(&[
            Some(a1),
            Some(a2),
            Some(a3),
            Some(a3),
            Some(a3),
            Some(b1),
            Some(b2),
            Some(b2),
            Some(b2)
        ]),
        [
            None,
            alice.clone(),
            alice.clone(),
            alice.clone(),
            alice,
            bob.clone(),
            bob.clone(),
            bob.clone(),
            bob,
        ]
    );
}

#[test]
fn a_caption_that_sits_still_holds_the_floor_until_someone_else_moves_or_the_pause_runs_out() {
    let a1: &[(&str, &str)] = &[("Alice", "so")];
    let a2: &[(&str, &str)] = &[("Alice", "so the plan")];
    let b1: &[(&str, &str)] = &[("Alice", "so the plan"), ("Bob", "wait")];
    let alice = Some(id("Alice"));
    let still = vec![Some(a2); PAUSE_LOOKS as usize];
    let mut looks = vec![Some(a1), Some(a2)];
    looks.extend(still);
    let mut expected = vec![None];
    expected.extend(vec![alice.clone(); PAUSE_LOOKS as usize]);
    expected.push(None);
    assert_eq!(floors(&looks), expected);
    assert_eq!(
        floors(&[Some(a1), Some(a2), Some(a2), Some(a2), Some(b1)]),
        [None, alice.clone(), alice.clone(), alice, Some(id("Bob"))]
    );
}

#[test]
fn a_misread_name_header_still_finds_its_tile() {
    let names =
        ["Alice Morgan", "Robert Hale", "Bo", "Al"].map(|name| SpeakerName::parse(name).unwrap());
    let read = |text: &str| tile_read_as(text, &names).map(|name| name.as_str().to_owned());
    assert_eq!(read("Alice Morgann").as_deref(), Some("Alice Morgan"));
    assert_eq!(read("Alic\u{435} Morgan").as_deref(), Some("Alice Morgan"));
    assert_eq!(read("ROBERT HALE").as_deref(), Some("Robert Hale"));
    assert_eq!(read("Robert Hal").as_deref(), Some("Robert Hale"));
    assert_eq!(read("Alicia Mason"), None);
    assert_eq!(read("Bo").as_deref(), Some("Bo"));
    assert_eq!(read("Bob"), None, "a short name is matched exactly");
    let twins = ["Ann Smith", "Ann Smyth"].map(|name| SpeakerName::parse(name).unwrap());
    assert_eq!(tile_read_as("Ann Smoth", &twins), None);
}

#[test]
fn a_new_caption_the_same_as_one_on_screen_is_still_new() {
    let once: &[(&str, &str)] = &[("Alice", "yeah")];
    let twice: &[(&str, &str)] = &[("Alice", "yeah"), ("Bob", "right"), ("Alice", "yeah")];
    let before: &[(&str, &str)] = &[("Alice", "yeah"), ("Bob", "right")];
    assert_eq!(
        floors(&[Some(before), Some(twice)]),
        [None, Some(id("Alice"))]
    );
    assert_eq!(floors(&[Some(twice), Some(once)]), [None, None]);
}

#[test]
fn an_older_caption_scrolling_or_misread_is_not_someone_speaking() {
    let before: &[(&str, &str)] = &[("Alice", "one two three"), ("Bob", "four")];
    let scrolled: &[(&str, &str)] = &[("Alice", "two three"), ("Bob", "four")];
    let misread: &[(&str, &str)] = &[("Alice", "two thee"), ("Bob", "four")];
    let bob: &[(&str, &str)] = &[("Alice", "two thee"), ("Bob", "four five")];
    assert_eq!(
        floors(&[Some(before), Some(scrolled), Some(misread), Some(bob)]),
        [None, None, None, Some(id("Bob"))]
    );
}

#[test]
fn an_older_caption_that_gains_words_is_someone_talking_over() {
    let before: &[(&str, &str)] = &[("Alice", "one"), ("Bob", "two")];
    let over: &[(&str, &str)] = &[("Alice", "one more"), ("Bob", "two")];
    let both: &[(&str, &str)] = &[("Alice", "one more"), ("Bob", "two more")];
    assert_eq!(
        floors(&[Some(before), Some(over), Some(both)]),
        [None, Some(id("Alice")), None]
    );
}

#[test]
fn the_users_own_caption_is_theirs_and_leaves_a_lone_remote_speaker_the_floor() {
    let zoom = recording();
    let look = |said: &[(&str, &str)]| Observation::of(&a_call(Some(said)), &*zoom);
    look(&[("Alice", "we"), ("Carol", "I")]);
    let own = look(&[("Alice", "we"), ("Carol", "I think")]);
    assert_eq!(floor(&own), Some(own_id()));
    assert!(local_speaking(&own));
    let both = look(&[("Alice", "we"), ("Carol", "I think"), ("Alice", "we could")]);
    assert_eq!(floor(&both), Some(id("Alice")));
    assert!(local_speaking(&both), "the user is still held");
}

#[test]
fn turning_captions_off_and_on_again_starts_afresh() {
    let said: &[(&str, &str)] = &[("Alice", "hello")];
    let more: &[(&str, &str)] = &[("Alice", "hello there")];
    assert_eq!(
        floors(&[Some(said), None, Some(more), Some(more)]),
        [None, None, None, None]
    );
}

#[test]
fn someone_only_the_captions_show_is_on_the_call() {
    let zoom = recording();
    let before: &[(&str, &str)] = &[("Dana", "hi")];
    let after: &[(&str, &str)] = &[("Dana", "hi all")];
    Observation::of(&a_call(Some(before)), &*zoom);
    match Observation::of(&a_call(Some(after)), &*zoom) {
        Observation::Active { roster, floor, .. } => {
            assert_eq!(roster.len(), 4);
            assert_eq!(roster[3].id, id("Dana"));
            assert_eq!(floor, Some(id("Dana")));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn captions_in_rows_are_read_row_by_row() {
    let row = |who: &str, what: &[&str]| {
        let mut cells = vec![node("AXCell", vec![text(who)])];
        cells.extend(what.iter().map(|said| node("AXCell", vec![text(said)])));
        node("AXRow", cells)
    };
    let table = |rows| Node {
        title: Some("Closed caption subtitles".into()),
        ..node("AXTable", rows)
    };
    let look = |rows| {
        snapshot(vec![window(vec![
            tile("Alice, Computer audio unmuted, Video on"),
            table(rows),
        ])])
    };
    let zoom = recording();
    Observation::of(&look(vec![row("Alice", &["so", "the"])]), &*zoom);
    let seen = Observation::of(&look(vec![row("Alice", &["so", "the plan"])]), &*zoom);
    assert_eq!(floor(&seen), Some(id("Alice")));
    assert!(caption_rows(&table(vec![row("Alice", &[])])).is_empty());
}

#[test]
fn a_window_with_neither_tiles_nor_captions_is_no_call() {
    let home = window(vec![node("AXButton", Vec::new()), text("Zoom Workplace")]);
    assert_eq!(
        ADAPTER.observe(&snapshot(vec![home])),
        Observation::NoCallWindow
    );
}

#[test]
fn two_caption_tables_are_not_believed() {
    let said: &[(&str, &str)] = &[("Alice", "hello")];
    let one = a_call(Some(said)).windows.remove(0);
    let seen = ADAPTER.observe(&snapshot(vec![one.clone(), one]));
    assert_eq!(seen, Observation::Untrusted(Untrusted::TwoWindows));
}

#[test]
fn zoom_is_read_by_this_adapter_under_its_bundle_id() {
    let adapter = adapter_for(CallApp::Bundle(BUNDLE_ID)).unwrap();
    let call = a_call(None);
    assert_eq!(Observation::of(&call, adapter), ADAPTER.observe(&call));
    assert!(adapter_for(CallApp::Site(BUNDLE_ID)).is_none());
}

#[test]
fn what_the_reader_saves_holds_names_and_nothing_said() {
    let zoom = recording();
    let mut reader = PollState::continuing(&[]);
    let mut saved = Vec::new();
    let looks: [&[(&str, &str)]; 3] = [
        &[("Alice", "secret plan")],
        &[("Alice", "secret plan alpha")],
        &[("Alice", "secret plan alpha"), ("Bob", "secret reply")],
    ];
    for (at_ms, said) in [0, 500, 1_000].into_iter().zip(looks) {
        let seen = Observation::of(&a_call(Some(said)), &*zoom);
        let printed = format!("{seen:?}");
        assert!(
            !printed.contains("Alice") && !printed.contains("secret"),
            "{printed}"
        );
        saved.extend(reader.observe(at_ms, seen).evidence);
    }
    let lines = saved
        .iter()
        .map(|line| serde_json::to_string(line).unwrap())
        .collect::<Vec<_>>();
    assert!(
        lines.iter().all(|line| !line.contains("secret")),
        "{lines:?}"
    );
    assert_eq!(
        &lines[..3],
        [
            r#"{"kind":"participant","key":"p1","name":"Alice","is_local":false,"at_ms":0}"#,
            r#"{"kind":"participant","key":"p2","name":"Bob","is_local":false,"at_ms":0}"#,
            r#"{"kind":"participant","key":"p3","name":"Carol","is_local":true,"at_ms":0}"#,
        ]
    );
}

fn a_call_with_a_caption_image(lines: &[&str]) -> Snapshot {
    let caption_window = Node {
        description: Some("Closed caption subtitles, 606 pixels from bottom edge".into()),
        ..node("AXWindow", Vec::new())
    };
    let mut call = a_call(None);
    call.windows.push(caption_window);
    assert!(caption_window_is_empty(&call));
    with_caption_text(
        &mut call,
        lines.iter().map(|line| (*line).to_owned()).collect(),
    );
    assert!(!caption_window_is_empty(&call));
    call
}

#[test]
fn a_caption_window_read_as_an_image_names_whoever_is_still_being_written() {
    let zoom = recording();
    let look = |lines: &[&str]| {
        floor(&Observation::of(
            &a_call_with_a_caption_image(lines),
            &*zoom,
        ))
    };
    let quiet = ["cut off", "Bob", "one", "Alice", "two", "Bob", "three"];
    assert_eq!(look(&quiet), None);
    assert_eq!(
        look(&["cut off", "Bob", "one more", "Alice", "two", "Bob", "three"]),
        None,
        "an older caption shifting is not someone speaking"
    );
    let bob = ["Bob", "one more", "Alice", "two", "Bob", "three four"];
    assert_eq!(look(&bob), Some(id("Bob")));
    let both = ["Alice", "two", "Bob", "three four", "ALICE", "and then"];
    assert_eq!(look(&both), None, "Bob is still held while Alice starts");
    assert_eq!(
        look(&both),
        Some(id("Alice")),
        "a header is matched to its tile however its case reads"
    );
}

#[test]
fn a_caption_read_as_an_image_is_the_same_however_its_lines_wrap() {
    let zoom = recording();
    let look = |lines: &[&str]| {
        floor(&Observation::of(
            &a_call_with_a_caption_image(lines),
            &*zoom,
        ))
    };
    look(&["Bob", "sounds good to", "me"]);
    assert_eq!(look(&["Bob", "sounds good", "to me"]), None);
}

#[test]
fn lines_that_name_no_tile_start_no_caption() {
    let zoom = recording();
    let look = |lines: &[&str]| {
        floor(&Observation::of(
            &a_call_with_a_caption_image(lines),
            &*zoom,
        ))
    };
    look(&["Dana", "hello"]);
    assert_eq!(look(&["Dana", "hello there"]), None);
}

fn a_call_zoom_never_marks_the_user_in(lines: &[&str]) -> Snapshot {
    let caption_window = Node {
        description: Some("Closed caption subtitles".into()),
        ..node("AXWindow", Vec::new())
    };
    let mut call = snapshot(vec![
        window(vec![
            tile("Alice, Computer audio unmuted, Video on"),
            tile("Carol, Computer audio unmuted, Video on"),
        ]),
        caption_window,
    ]);
    with_caption_text(
        &mut call,
        lines.iter().map(|line| (*line).to_owned()).collect(),
    );
    call
}

fn carol_on_this_mac() -> Option<String> {
    Some("Carol".to_owned())
}

#[test]
fn the_tile_named_for_this_macs_account_is_the_user() {
    let zoom = Recording {
        captions: Mutex::default(),
        account: carol_on_this_mac,
    };
    let mut said = String::from("hi");
    let mut look = |who: &str| {
        said.push_str(" more");
        let other = if who == "Alice" { "Carol" } else { "Alice" };
        Observation::of(
            &a_call_zoom_never_marks_the_user_in(&[other, "earlier", who, &said]),
            &zoom,
        )
    };
    look("Alice");
    let seen = look("Alice");
    match &seen {
        Observation::Active { roster, .. } => {
            let carol = roster
                .iter()
                .find(|person| person.name == SpeakerName::parse("Carol"));
            assert!(carol.is_some_and(|person| person.is_local), "{roster:?}");
            assert!(carol.is_some_and(|person| person.id == id("Carol")));
            let alice = roster
                .iter()
                .find(|person| person.name == SpeakerName::parse("Alice"));
            assert!(alice.is_some_and(|person| !person.is_local), "{roster:?}");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(floor(&seen), Some(id("Alice")));
    look("Carol");
    assert!(local_speaking(&look("Carol")));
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
fn a_long_turn_zoom_splits_into_rows_keeps_its_speaker() {
    let a1: &[(&str, &str)] = &[("Bob", "ok"), ("Alice", "one two")];
    let a2: &[(&str, &str)] = &[("Bob", "ok"), ("Alice", "one two three")];
    let split: &[(&str, &str)] = &[("Alice", "one two three"), ("Alice", "four")];
    let scrolled: &[(&str, &str)] = &[("Alice", "three"), ("Alice", "four five")];
    let alice = Some(id("Alice"));
    assert_eq!(
        floors(&[Some(a1), Some(a2), Some(split), Some(scrolled)]),
        [None, alice.clone(), alice.clone(), alice]
    );
}

fn a_call_in_order(order: &[&str], said: Option<&[(&str, &str)]>) -> Snapshot {
    let mut children: Vec<Node> = order
        .iter()
        .map(|name| tile(&format!("{name}, Computer audio unmuted, Video on")))
        .collect();
    children.extend(said.map(captions));
    snapshot(vec![window(children)])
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

#[test]
fn without_captions_the_tile_zoom_moves_to_the_end_holds_the_floor() {
    let zoom = recording();
    let look = |order: &[&str]| floor(&Observation::of(&a_call_in_order(order, None), &*zoom));
    assert_eq!(look(&["Alice", "Bob", "Carol (me)"]), None);
    assert_eq!(
        look(&["Bob", "Carol (me)", "Alice"]),
        None,
        "two looks later"
    );
    assert_eq!(look(&["Bob", "Carol (me)", "Alice"]), None);
    assert_eq!(look(&["Bob", "Carol (me)", "Alice"]), Some(id("Alice")));
    assert_eq!(look(&["Bob", "Carol (me)", "Alice"]), Some(id("Alice")));
    look(&["Carol (me)", "Alice", "Bob"]);
    look(&["Carol (me)", "Alice", "Bob"]);
    assert_eq!(look(&["Carol (me)", "Alice", "Bob"]), Some(id("Bob")));
    look(&["Alice", "Bob", "Carol (me)"]);
    look(&["Alice", "Bob", "Carol (me)"]);
    assert_eq!(
        look(&["Alice", "Bob", "Carol (me)"]),
        None,
        "the user talking ends the remote floor"
    );
}

#[test]
fn the_tile_zoom_moved_settles_two_captions_moving_at_once() {
    let zoom = recording();
    let look = |order: &[&str], said: &[(&str, &str)]| {
        floor(&Observation::of(
            &a_call_in_order(order, Some(said)),
            &*zoom,
        ))
    };
    let first = ["Alice", "Bob", "Carol (me)"];
    let moved = ["Alice", "Carol (me)", "Bob"];
    look(&first, &[("Alice", "one"), ("Bob", "two")]);
    look(&moved, &[("Alice", "one"), ("Bob", "two")]);
    look(&moved, &[("Alice", "one"), ("Bob", "two")]);
    assert_eq!(
        look(&moved, &[("Alice", "one more"), ("Bob", "two more")]),
        Some(id("Bob"))
    );
}

#[test]
fn the_moved_tile_gives_the_floor_before_its_caption_shows() {
    let zoom = recording();
    let look = |order: &[&str], said: &[(&str, &str)]| {
        floor(&Observation::of(
            &a_call_in_order(order, Some(said)),
            &*zoom,
        ))
    };
    let first = ["Alice", "Bob", "Carol (me)"];
    let moved = ["Alice", "Carol (me)", "Bob"];
    let still: &[(&str, &str)] = &[("Alice", "done")];
    look(&first, still);
    look(&moved, still);
    look(&moved, still);
    assert_eq!(look(&moved, still), Some(id("Bob")));
    for _ in 0..PAUSE_LOOKS {
        look(&moved, still);
    }
    assert_eq!(
        look(&moved, still),
        None,
        "captions say nobody for long enough"
    );
}
