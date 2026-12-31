use super::{host, VIEWPORT};
#[cfg(all(exact_native, exact_inline_atoms))]
use super::{received, Engine, Snapshot, Text, Verdict};
use exact_core_plan::{native_tables::NativeTables, StyleColumn};

const SOURCE: &str = r##"atom rank link="rank:" padding-inline="0" border="1px solid #112233" -exact-icon-size="0.9em" gap="0"
  background-color="transparent"
atom quote prefix=">"
component App:
  state rank = "1"
  state name = "Rank one"
  derive faces = [AtomFace(source="[1](rank:key)", label=rank, icon="symbol:checkmark", title="", color="#445566", backgroundColor="no colour", direction="", ariaLabel=name)]
  derive marks = [AtomFace(source="[1](rank:key)", label=rank, icon="symbol:checkmark", title="", color="#445566", backgroundColor="no colour", direction="", ariaLabel=name), AtomFace(source=">sam", label="Sam", icon="", title="", color="#445566", backgroundColor="", direction="", ariaLabel=""), AtomFace(source=">`x`", label="X", icon="", title="", color="#445566", backgroundColor="", direction="", ariaLabel="")]
  action promote:
    rank = "12"
  action rename:
    name = "First"
  view:
    column:
      text "Food [1](rank:key)" markup="markdown" atoms="rank" atomFaces=faces testId="food"
      text "Tea [2](rank:other)" markup="markdown" atoms="rank" atomFaces=faces testId="tea"
      text "Nap [1](rank:key)" markup="markdown" atoms="rank" testId="nap"
      text "Swim [1](rank:key)" markup="markdown" atoms="rank" atomFaces=faces aria-label="Swim, first" testId="swim"
      text "un**do** l’**orange**[Sam](rank:me)" markup="markdown" atoms="rank" atomFaces=[AtomFace(source="[Sam](rank:me)", label="sam lee", icon="", title="", color="", backgroundColor="light-dark(#010203, #040506)", direction="rtl", ariaLabel="")] text-transform="capitalize" testId="caps"
      textarea value="Buy [1](rank:key)" markup="markdown" atoms="rank quote" atomFaces=marks font-size=20 aria-label="List" testId="field"
      textarea value="[1](rank:key)" markup="markdown" atoms="" atomFaces=[] aria-label="None" testId="none"
      button "Promote" press=promote testId="promote"
      button "Rename" press=rename testId="rename"
"##;

#[cfg(not(all(exact_native, exact_inline_atoms)))]
#[test]
fn atom_faces_need_a_reader_in_the_running_session() {
    let mut links = exact_core_link::dynamic(StyleColumn::Ios);
    links.native = Some(&NativeTables::UIKIT_TEST);
    let mut inputs = host(VIEWPORT);
    inputs.column = StyleColumn::Ios;
    let plan = contract::compile(SOURCE).unwrap();
    let error = exact_core_engine::CoreEngine::selected(plan, 1, inputs, links)
        .err()
        .expect("missing face reader");
    assert!(error.contains("prop.atomFaces"), "{error}");
}

#[cfg(all(exact_native, exact_inline_atoms))]
mod reader {
    use super::*;
    use exact_core_plan::{AtomLink, AtomPaint, AtomRoom, ColumnLink};
    use exact_scene::{Label, MarkdownRuns};
    use std::{cell::RefCell, rc::Rc};

    /// Counts a line's characters, and keeps the runs it was asked for.
    struct Recorded(Rc<RefCell<Vec<Vec<String>>>>);
    impl exact_engine_api::StyledPlatform for Recorded {
        fn measure(&self, r: &exact_scene::text::Measurement<'_>) -> exact_engine_api::Metrics {
            let runs = Vec::from_iter(r.runs.iter().map(|run| run.text.to_string()));
            let count = runs.iter().map(|run| run.chars().count()).sum::<usize>();
            self.0.borrow_mut().push(runs);
            exact_engine_api::Metrics::new(8. * count as f32, 20., 15.)
        }
    }

    const LINK: ColumnLink = ColumnLink {
        atoms: AtomLink {
            room: |table, name| {
                (table.contains("rank:") && name == "rank").then_some(AtomRoom {
                    padding: Some([0., 0.]),
                    icon: Some([0., 0.5]),
                    gap: Some([2., 0.]),
                    border: 1.,
                })
            },
            paint: |_, _, name| {
                (name == "rank").then_some(AtomPaint {
                    ink: Some([1, 2]),
                    fill: Some([0, 0]),
                    border: Some([3, 3]),
                    radius: Some(4.),
                    underline: false,
                })
            },
            colour: |_, text| exact_core_plan::colour_text(text),
        },
        ..exact_core_plan::COLUMNS
    };

    #[test]
    fn prefix_atoms_keep_their_source_and_leave_sentence_punctuation_in_the_line() {
        use std::fmt::Write;
        let cases: Vec<(String, String)> =
            serde_json::from_str(include_str!("../fixtures/prefix-atoms.json")).unwrap();
        let mut app = String::from(
            r#"atom mention prefix="@"
component App:
  state faces = [AtomFace(source="@ada", label="Ada", icon="", title="", color="", backgroundColor="", direction="", ariaLabel="")]
  view:
    column:
"#,
        );
        for (i, (source, _)) in cases.iter().enumerate() {
            writeln!(app, r#"      text {source:?} markup="markdown" atoms="mention" atomFaces=faces testId="line{i}""#).unwrap();
        }
        let mut links = exact_core_link::dynamic(StyleColumn::Ios);
        links.native = Some(&NativeTables::UIKIT_TEST);
        links.columns = Some(&LINK);
        let mut inputs = host(VIEWPORT);
        inputs.column = StyleColumn::Ios;
        let plan = contract::compile(&app).unwrap();
        let mut engine = exact_core_engine::CoreEngine::selected(plan, 1, inputs, links).unwrap();
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        crate::contract::present(&mut engine, &mut scene);
        for (i, (source, shown)) in cases.iter().enumerate() {
            let node = crate::contract::find(&mut engine, &format!("line{i}")).unwrap();
            assert_eq!(&scene.row::<Text>(node).unwrap().1, shown, "{source:?}");
            let wire = &scene.row::<MarkdownRuns>(node).unwrap().1;
            let (_, rows) = wire.split_once('\n').unwrap();
            let [pill]: [serde_json::Value; 1] = serde_json::from_str(rows).unwrap();
            let start = source.split_once("@ada").unwrap().0.encode_utf16().count();
            assert_eq!(pill[0], start);
            assert_eq!(pill[1], 3);
            assert_eq!(pill[5], "@ada");
        }
    }

    #[test]
    fn a_face_measures_paints_and_names_one_item_of_its_line() {
        use exact_engine_api::Event;
        let mut links = exact_core_link::dynamic(StyleColumn::Ios);
        links.native = Some(&NativeTables::UIKIT_TEST);
        links.columns = Some(&LINK);
        let measured = Rc::new(RefCell::new(Vec::new()));
        let mut inputs = host(VIEWPORT);
        inputs.column = StyleColumn::Ios;
        inputs.platform = Box::new(Recorded(measured.clone()));
        let plan = contract::compile(SOURCE).unwrap();
        let mut engine = exact_core_engine::CoreEngine::selected(plan, 1, inputs, links).unwrap();
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        let mut ack = received(&mut engine, &mut scene);

        let ids = ["food", "tea", "nap", "swim"]
            .map(|id| crate::contract::find(&mut engine, id).unwrap());
        let [food, tea, nap, swim] = ids;
        let text = |scene: &Snapshot, id| scene.row::<Text>(id).unwrap().1.clone();
        let name = |scene: &Snapshot, id| scene.row::<Label>(id).map(|row| row.1.clone());
        let atoms = |scene: &Snapshot, id| {
            let wire = &scene.row::<MarkdownRuns>(id).unwrap().1;
            wire.split_once('\n').map(|(_, rows)| rows.to_owned())
        };
        assert_eq!(text(&scene, food), "Food 1");
        assert_eq!(name(&scene, food).as_deref(), Some("Food Rank one"));
        // The face's own colour, then its kind's where the face's is no colour.
        assert_eq!(
            atoms(&scene, food).as_deref(),
            Some(
                r#"[[5,1,"1 8 2 ",2,"checkmark","[1](rank:key)",1,4,[1146447615,1146447615],[0,0],[3,3],0,0,"Rank one"]]"#
            )
        );
        // An atom without a face is a pill with the link's own text.
        assert_eq!(name(&scene, tea).as_deref(), Some("Tea 2"));
        assert!(atoms(&scene, tea)
            .unwrap()
            .starts_with(r#"[[4,1,"1 0 0 ",3,"","[2](rank:other)","#));
        // A text without `atomFaces` keeps the link's text.
        assert_eq!(
            (text(&scene, nap).as_str(), atoms(&scene, nap)),
            ("Nap 1", None)
        );
        assert_eq!(name(&scene, nap), None);
        assert_eq!(name(&scene, swim).as_deref(), Some("Swim, first"));
        // The transform changes the words and leaves the source that a face matches.
        let caps = crate::contract::find(&mut engine, "caps").unwrap();
        assert_eq!(text(&scene, caps), "Undo L’orangeSam Lee");
        let row = atoms(&scene, caps).unwrap();
        assert!(
            row.starts_with(r#"[[13,7,"1 0 0 ",3,"","[Sam](rank:me)","#),
            "{row}"
        );
        // The face's fill replaces its kind's.
        assert!(
            row.ends_with(r#",[1,2],[16909311,67438335],[3,3],0,2,""]]"#),
            "{row}"
        );
        let asked = |run: &str| {
            measured
                .borrow()
                .iter()
                .any(|runs: &Vec<String>| runs.iter().any(|text| text == run))
        };
        for run in ["\u{fffc}1 8 2 1", "do", "\u{fffc}1 0 0 Sam Lee"] {
            assert!(asked(run), "{run}: {:?}", measured.borrow());
        }

        // A field finds its atoms itself, so it is given each kind's look and then each face's,
        // also of a token that would open a quote at the start of a line, and of one with code
        // in it. A field without a kind has no pills.
        let none = crate::contract::find(&mut engine, "none").unwrap();
        assert!(scene.row::<MarkdownRuns>(none).is_none());
        let field = crate::contract::find(&mut engine, "field").unwrap();
        let faces = |scene: &Snapshot| {
            let wire = &scene.row::<MarkdownRuns>(field).unwrap().1;
            let row: (String, String, serde_json::Value) = serde_json::from_str(wire).unwrap();
            assert!(row.0.contains(r#""link":"rank:""#), "{}", row.0);
            assert!(row.1.contains(r#""source":"[1](rank:key)""#), "{}", row.1);
            row.2.to_string()
        };
        assert_eq!(
            faces(&scene),
            r#"[[0,0,"1 0 0 ",3,"","",1,4,[1,2],[0,0],[3,3],0,0,"1 0 0 "],[0,0,"0 0 0 ",3,"","",0,-1,null,null,null,0,0,"0.3 0 0 "],[0,0,"0 0 0 ",3,"",">`x`",0,-1,[1146447615,1146447615],null,null,0,0,"0.3 0 0 "],[0,0,"0 0 0 ",3,"",">sam",0,-1,[1146447615,1146447615],null,null,0,0,"0.3 0 0 "],[0,0,"1 0 2 ",2,"checkmark","[1](rank:key)",1,4,[1146447615,1146447615],[0,0],[3,3],0,0,"1 0.5 2 "]]"#
        );

        // A longer label and a new name reach the mounted text and no other row.
        let tea_before = atoms(&scene, tea);
        for (button, shown, label, run) in [
            ("promote", "Food 12", "Food Rank one", "\u{fffc}1 8 2 12"),
            ("rename", "Food 12", "Food First", ""),
        ] {
            assert_eq!(engine.acknowledge(ack), Verdict::Accepted);
            measured.borrow_mut().clear();
            let node = crate::contract::find(&mut engine, button).unwrap();
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            ack = received(&mut engine, &mut scene);
            assert_eq!(crate::contract::find(&mut engine, "food"), Some(food));
            assert_eq!(text(&scene, food), shown);
            assert_eq!(name(&scene, food).as_deref(), Some(label));
            assert_eq!(atoms(&scene, tea), tea_before);
            let asked = measured.borrow().iter().flatten().any(|text| text == run);
            assert_eq!(asked, !run.is_empty(), "{button}: {:?}", measured.borrow());
        }
    }
    /// Only a pill whose kind has a role, in a text or field with the action, can be pressed.
    #[cfg(exact_atom_press)]
    #[test]
    fn a_press_gives_the_action_the_pill_and_the_keys() {
        use exact_engine_api::Event;
        let source = r##"atom who link="who:"
atom page link="page:" role="link"
atom tag link="tag:" role="none"
atom at prefix="@"
component App:
  state said = ""
  action pressed(e: AtomEvent):
    said = `${e.kind}|${e.source}|${e.href}|${e.start.toString()}|${e.end.toString()}|${e.shiftKey ? "shift" : ""}${e.ctrlKey ? "ctrl" : ""}${e.altKey ? "alt" : ""}${e.metaKey ? "meta" : ""}`
  view:
    column:
      text "H&#233; [Sam](who:1), [guide](page:a)[new](tag:n)" markup="markdown" atoms="who page tag" atomFaces=[] atompress=pressed testId="read"
      text "Hi [Sam](who:1)" markup="markdown" atoms="who" atomFaces=[] testId="quiet"
      textarea value="[Sam](who:1)" markup="markdown" atoms="who tag" atomFaces=[] atompress=pressed aria-label="To" testId="field"
      textarea value="@ann" atoms="at" atomFaces=[AtomFace(source="@ann", label="Ann", icon="", title="", color="", backgroundColor="", direction="", ariaLabel="")] atompress=pressed aria-label="Plain" testId="plain"
      text said
"##;
        let mut links = exact_core_link::dynamic(StyleColumn::Ios);
        links.native = Some(&NativeTables::UIKIT_TEST);
        links.columns = Some(&LINK);
        let mut inputs = host(VIEWPORT);
        inputs.column = StyleColumn::Ios;
        let plan = contract::compile(source).unwrap();
        let mut engine = exact_core_engine::CoreEngine::selected(plan, 1, inputs, links).unwrap();
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        crate::contract::present(&mut engine, &mut scene);
        let mut ends = |scene: &Snapshot, id| {
            let node = crate::contract::find(&mut engine, id).unwrap();
            let wire = scene.row::<MarkdownRuns>(node).unwrap().1.clone();
            let rows = wire
                .split_once('\n')
                .map_or(wire.as_str(), |(_, rows)| rows);
            let mut rows: serde_json::Value = serde_json::from_str(rows).unwrap();
            if rows[0].is_string() {
                rows = rows[2].take();
            }
            let rows = rows.as_array().unwrap().iter();
            Vec::from_iter(rows.map(|row| row.get(14).map(|end| end.to_string())))
        };
        let end = |place: &str| Some(place.to_owned());
        assert_eq!(
            ends(&scene, "read"),
            [end("[1,8,20]"), end("[2,22,37]"), None]
        );
        assert_eq!(ends(&scene, "quiet"), [None]);
        assert_eq!(ends(&scene, "field"), [end("[1,0,0]"), None]);
        assert_eq!(ends(&scene, "plain"), [end("[1,0,0]"), end("[1,0,0]")]);

        for (id, value, said) in [
            (
                "read",
                "8 20 0\n[Sam](who:1)",
                "who|[Sam](who:1)|who:1|8|20|",
            ),
            (
                "read",
                "22 37 15\n[guide](page:a)",
                "page|[guide](page:a)|page:a|22|37|shiftctrlaltmeta",
            ),
            (
                "field",
                "0 12 4\n[Sam](who:1)",
                "who|[Sam](who:1)|who:1|0|12|alt",
            ),
            ("plain", "0 4 8\n@ann", "at|@ann||0|4|meta"),
            // A kind without a role, a source that is no atom, a text without the action.
            ("read", "37 49 0\n[new](tag:n)", ""),
            ("read", "0 2 0\nHé", ""),
            ("quiet", "3 15 0\n[Sam](who:1)", ""),
        ] {
            let node = crate::contract::find(&mut engine, id).unwrap();
            let target = exact_scene::Target {
                revision: scene.header.revision,
                node,
                generation: scene.item(node).unwrap().node.generation,
            };
            let kind = exact_scene::NativeEvent::AtomPress;
            let value = value.to_owned();
            let event = Event::Native {
                target,
                kind,
                request: 0,
                value,
            };
            assert_eq!(engine.post(event), Verdict::Queued);
            let before = engine.slot_by_name("said").cloned();
            let verdict = engine.run();
            if said.is_empty() {
                assert_eq!(verdict, Verdict::Dropped, "{id}");
                assert_eq!(engine.slot_by_name("said").cloned(), before);
            } else {
                assert_eq!(verdict, Verdict::Accepted, "{id}");
                let now = engine.slot_by_name("said").cloned();
                assert_eq!(now, Some(exact_plan::Value::str(said)));
                crate::contract::present(&mut engine, &mut scene);
            }
        }
    }
}
