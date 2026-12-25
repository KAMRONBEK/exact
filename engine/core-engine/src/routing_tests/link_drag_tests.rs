#[cfg(exact_native)]
use super::*;

#[cfg(exact_native)]
#[test]
fn draggable_link_publishes_only_complete_offers() {
    let source = r#"
component App:
  state enabled = true
  state name = "山"
  action change:
    enabled = !enabled
    name = "É"
  view:
    column:
      button "Change" press=change testId="toggle"
      link href="/collection" draggable=enabled dataTransfer=DataTransfer(text=name, html=escapeHtml("A&B"), type="x-exact/landmark", data="42") testId="card":
        text "Collection"
      link href="/detail" draggable=true dataTransfer=DataTransfer(text=name) -exact-lift-background="-exact-secondary-grouped-background" -exact-lift-shape=`inset(-12px round ${enabled ? 27 : 9}px)` testId="plain":
        text "Plain"
"#;
    let plan = contract::compile(source).unwrap();
    for bad in [
        source.replace("inset(-12px", "inset(-12%"),
        source.replace("-exact-secondary-grouped-background", "unknown"),
        source.replace("${enabled ? 27 : 9}", "-9"),
        source.replace("${enabled ? 27 : 9}", "${name}"),
        source.replace("draggable=enabled ", ""),
        source.replace("draggable=enabled", "draggable=1"),
        source.replace("type=\"x-exact/landmark\", ", ""),
        source.replace("text=name)", "text=name, text=name)"),
        source.replace("text=name)", "text=1)"),
        source.replace("text=name)", "text=name, pictures=[1])"),
        source.replace("draggable=true", "draggable=true draggable=false"),
        source.replace("text=name)", "files=[name])"),
        source.replace("link href=\"/detail\"", "view"),
    ] {
        assert!(contract::compile(&bad).is_err(), "{bad}");
    }
    let (mut h, _) = host(&plan);
    for (name, enabled) in [("山", true), ("É", false), ("É", true)] {
        let id = h.node("card");
        let plain = h.node("plain");
        assert_eq!(
            h.scene.row::<exact_scene::Href>(id).unwrap().1,
            "/collection"
        );
        let (row, payload) = h
            .scene
            .row::<exact_scene::DragOffer>(plain)
            .expect("plain offer");
        assert_eq!((row.lift_ground, row.lift_shape), (4, 1));
        assert_eq!(row.has_pictures, 0);
        assert_eq!(row.lift_inset, -12.);
        assert_eq!(row.lift_radius, if enabled { 27. } else { 9. });
        assert_eq!(payload, name);
        assert_eq!(
            (row.plain_end, row.html_end, row.type_end),
            (name.len() as u32, name.len() as u32, name.len() as u32)
        );
        let offer = h.scene.row::<exact_scene::DragOffer>(id);
        assert_eq!(offer.is_some(), enabled);
        if let Some((row, payload)) = offer {
            assert_eq!((row.lift_ground, row.lift_shape), (0, 0));
            let (a, b, c) = (
                row.plain_end as usize,
                row.html_end as usize,
                row.type_end as usize,
            );
            assert_eq!(
                (&payload[..a], &payload[a..b], &payload[b..c], &payload[c..]),
                (name, "A&amp;B", "x-exact/landmark", "42")
            );
        }
        h.apply(&Op::Press("toggle"));
        h.apply(&Op::Take);
        h.apply(&Op::Present);
    }
}

#[cfg(exact_native)]
#[test]
fn draggable_link_preserves_picture_and_named_file_order() {
    let source = r#"
component App:
  state photos: string[] = ["assets/z.jpg", "assets/a b.png"]
  state pictures: string[] = ["assets/z.jpg"]
  state names: string[] = ["山", "A%"]
  action remove:
    photos = ["assets/a b.png"]
  action rename:
    names = ["A%"]
  action clear:
    photos = []
    pictures = []
    names = []
  view:
    column:
      button "Remove" press=remove testId="remove"
      button "Match" press=rename testId="rename"
      button "Clear" press=clear testId="clear"
      link href="/place" draggable=true dataTransfer=DataTransfer(text="Peak", html=`<p>Peak</p><img src="assets/z.jpg">`, pictures=pictures, type="x-exact/place", data="42") testId="place":
        text "Place"
      link href="/album" draggable=true dataTransfer=DataTransfer(files=photos, names=names) testId="album":
        text "Album"
"#;
    let plan = contract::compile(source).unwrap();
    for bad in [
        "files=photos",
        "names=names",
        "pictures=photos, names=names",
        "text=\"Peak\", pictures=photos",
        "files=photos, names=names, text=\"x\"",
        "files=photos, names=[42]",
        "files=\"z.jpg\", names=names",
    ] {
        assert!(
            contract::compile(&source.replace("files=photos, names=names", bad)).is_err(),
            "{bad}"
        );
    }
    let (mut h, _) = host(&plan);
    for (next, files) in [
        (
            "remove",
            Some("assets%2Fz.jpg\nassets%2Fa%20b.png\n%E5%B1%B1\nA%25\n"),
        ),
        ("rename", None),
        ("clear", Some("assets%2Fa%20b.png\nA%25\n")),
        ("", None),
    ] {
        let place = h.node("place");
        let album = h.node("album");
        let (source, card) = h.scene.row::<exact_scene::DragOffer>(place).unwrap();
        assert_eq!(
            &card[source.type_end as usize..source.data_end as usize],
            "42"
        );
        assert_eq!(source.assets_end as usize, card.len());
        assert_eq!(source.has_pictures, 1);
        if let Some((offer, payload)) = h.scene.row::<exact_scene::DragOffer>(album) {
            assert_eq!(offer.data_end, 0);
            assert_eq!(
                &payload[offer.assets_end as usize..],
                if next == "remove" {
                    "%E5%B1%B1\nA%25\n"
                } else {
                    "A%25\n"
                }
            );
        }
        assert_eq!(
            &card[source.data_end as usize..],
            if next.is_empty() {
                ""
            } else {
                "assets%2Fz.jpg\n"
            }
        );
        assert_eq!(
            &card[source.plain_end as usize..source.html_end as usize],
            r#"<p>Peak</p><img src="assets/z.jpg">"#
        );
        assert_eq!(
            h.scene
                .row::<exact_scene::DragOffer>(album)
                .map(|(_, s)| s.as_str()),
            files
        );
        if !next.is_empty() {
            h.apply(&Op::Press(next));
            h.apply(&Op::Take);
            h.apply(&Op::Present);
        }
    }
}

#[cfg(exact_native)]
#[test]
fn draggable_link_keeps_named_fields_when_a_component_shares_its_argument() {
    let plan = contract::compile(r#"
type Place = {
  name: string,
  id: string,
}
component App:
  view:
    Card(place=Place(name="山&", id="42"))
component Card:
  props:
    place: Place
  view:
    link href="/detail" draggable=true dataTransfer=DataTransfer(text=place.name, html=escapeHtml(place.name), type="place", data=place.id) testId="card":
      text place.name
"#).unwrap();
    let (mut h, _) = host(&plan);
    let node = h.node("card");
    let offer = h.scene.row::<exact_scene::DragOffer>(node).unwrap();
    assert_eq!(offer.1, "山&山&amp;place42");
}

#[test]
fn link_drag_actions_require_a_source_offer() {
    let source = r#"
component App:
  state phase = ""
  action record(name: string):
    phase = phase + name
  view:
    column:
      link href="/detail" draggable=true dataTransfer=DataTransfer(text="Peak") dragstart=record("start") dragend=record("end") testId="card":
        text "Peak"
      text phase testId="phase"
"#;
    #[cfg(exact_native)]
    {
        use exact_scene::{DragOffer, NativeEvent, Target};
        for attr in [
            "",
            r#"disabled=(phase == "start")"#,
            r#"inert=(phase == "start")"#,
        ] {
            let app = source.replace("draggable=true", &format!("draggable=true {attr}"));
            let (mut h, _) = host(&contract::compile(&app).unwrap());
            let id = h.node("card");
            let generation = h.scene.item(id).unwrap().node.generation;
            let offer = h.scene.row::<DragOffer>(id).unwrap().0;
            assert_eq!((offer.drag_start, offer.drag_end), (1, 1));
            for (kind, phase) in [
                (NativeEvent::DragStart, "start"),
                (NativeEvent::DragEnd, "startend"),
            ] {
                let revision = h.scene.header.revision;
                assert_eq!(generation, h.scene.item(id).unwrap().node.generation);
                let shown = |generation| Event::Shown {
                    revision,
                    generation,
                    input: Box::new(Event::Native {
                        target: Target::new(revision, id, generation),
                        kind,
                        request: 0,
                        value: String::new(),
                    }),
                };
                assert!(h
                    .engine
                    .admit_shown_input(shown(generation + 1), true)
                    .is_err());
                let event = h.engine.admit_shown_input(shown(generation), true).unwrap();
                assert_eq!(h.engine.post(event), Verdict::Queued);
                h.engine.run();
                h.apply(&Op::Present);
                assert!(
                    h.scene
                        .all_reading_order()
                        .into_iter()
                        .filter_map(|n| h.scene.row::<exact_scene::Text>(n))
                        .any(|(_, s)| s == phase),
                    "{phase}"
                );
            }
        }
        for (without, flags) in [
            ("dragstart=record(\"start\")", (0, 1)),
            ("dragend=record(\"end\")", (1, 0)),
        ] {
            let (mut h, _) = host(&contract::compile(&source.replace(without, "")).unwrap());
            let id = h.node("card");
            let offer = h.scene.row::<DragOffer>(id).unwrap().0;
            assert_eq!((offer.drag_start, offer.drag_end), flags);
        }
    }
    contract::compile(source).unwrap();
    for invalid in [
        source.replace(
            "draggable=true dataTransfer=DataTransfer(text=\"Peak\") ",
            "",
        ),
        source.replace("dragstart=record(\"start\")", "dragstart=record"),
        source.replace("dragend=record(\"end\")", "dragend=record"),
        source.replace("link href=\"/detail\"", "view"),
    ] {
        assert!(contract::compile(&invalid).is_err(), "{invalid}");
    }
}
