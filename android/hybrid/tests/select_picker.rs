use exact_android::{FixedMeasure, Session};
use exact_engine_api::{SafeAreaInsets, DEFAULT_VIEWPORT};

#[cfg(all(exact_native, exact_select_control))]
mod wire;

const SIZES: &str = r#"component App:
  state size = "s"
  state large = "Large"
  state seen = ""
  action preview(next: string):
    size = next
    seen = "input " + next
  action choose(next: string):
    seen = seen + " change " + next
  action rename:
    large = "Huge"
  action lose:
    size = "gone"
  view:
    column:
      select value=size input=preview change=choose aria-label="Size" testId="size":
        option "Small" value="s"
        option large value="l"
        option "None" value=""
        option "Other"
        option "Sold out" value="x" disabled=true
        option "Twice" value="w" disabled=true
        option "Twice" value="w"
        option "Tall" value="t" text-transform="uppercase"
      button "Rename" press=rename testId="rename"
      button "Lose" press=lose testId="lose"
      text seen testId="seen"
"#;

fn boot(source: &str) -> Result<Session, String> {
    let plan = contract::compile(source).unwrap();
    Session::boot(
        &plan.encode(),
        1,
        DEFAULT_VIEWPORT,
        SafeAreaInsets::default(),
        FixedMeasure,
    )
}

#[cfg(not(all(exact_native, exact_select_control)))]
#[test]
fn an_unlinked_select_is_refused_before_mount() {
    let error = boot(SIZES).err().expect("unlinked select");
    assert!(error.contains("exact_select_control"), "{error}");
}

#[cfg(all(exact_native, exact_select_control))]
#[test]
fn a_select_carries_its_options_and_accepts_only_one_that_is_still_offered() {
    let mut session = boot(SIZES).unwrap();
    let mut scene = wire::Mirror::default();
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    let id = scene.by_test_id("size").unwrap();
    let generation = scene.nodes[&id].generation;
    let row = |title: &str, value: &str, enabled| (title.to_owned(), value.to_owned(), enabled);
    let mut options = vec![
        row("Small", "s", true),
        row("Large", "l", true),
        row("None", "", true),
        row("Other", "Other", true),
        row("Sold out", "x", false),
        row("Twice", "w", false),
        row("Twice", "w", true),
        row("TALL", "t", true),
    ];
    let shown = |scene: &wire::Mirror| {
        let node = &scene.nodes[&id];
        (node.text.clone(), node.choices.clone().unwrap())
    };
    let select = &scene.nodes[&id];
    assert_eq!((select.kind, select.label.as_str()), (3, "Size"));
    assert_ne!(select.flags & wire::PRESSABLE, 0);
    assert_eq!(shown(&scene), ("Small".into(), (0, options.clone())));

    let mut now = 0;
    let mut send = |scene: &mut wire::Mirror, target: &str, choice: Option<(&str, &str)>| {
        now += 1;
        let node = scene.by_test_id(target).unwrap();
        let generation = scene.nodes[&node].generation;
        let taken = match choice {
            Some((title, value)) => {
                let text = format!("{title}\0{value}");
                session.text(scene.revision, node, generation, text, now)
            }
            None => session.press(scene.revision, node, generation, now),
        };
        while let Some(delta) = session.take_and_acknowledge_delta() {
            scene.apply(&delta);
        }
        taken
    };
    assert!(send(&mut scene, "rename", None));
    options[1] = row("Huge", "l", true);
    assert_eq!(shown(&scene), ("Small".into(), (0, options.clone())));
    for (title, value) in [
        ("Large", "l"),
        ("Sold out", "x"),
        ("Medium", "m"),
        ("", "l"),
    ] {
        assert!(!send(&mut scene, "size", Some((title, value))), "{title}");
    }
    let seen = scene.by_test_id("seen").unwrap();
    assert_eq!(scene.nodes[&seen].text, "");
    for (index, title, value) in [(1, "Huge", "l"), (2, "None", ""), (3, "Other", "Other")] {
        assert!(send(&mut scene, "size", Some((title, value))), "{title}");
        assert_eq!(shown(&scene), (title.into(), (index, options.clone())));
        assert_eq!(
            scene.nodes[&seen].text,
            format!("input {value} change {value}")
        );
    }
    assert!(send(&mut scene, "size", Some(("TALL", "t"))));
    assert_eq!(shown(&scene), ("TALL".into(), (7, options.clone())));
    assert!(send(&mut scene, "size", Some(("Twice", "w"))));
    assert_eq!(scene.nodes[&seen].text, "input w change w");
    // Core names the first enabled option when the value matches none.
    assert!(send(&mut scene, "lose", None));
    assert_eq!(shown(&scene), ("Small".into(), (0, options.clone())));
    assert!(!session.text(scene.revision, id, generation + 1, "Small\0s".into(), 100));
}

#[cfg(all(exact_native, exact_select_control))]
#[test]
fn a_choice_opens_a_window_without_another_input() {
    let source = r##"routes nav:
  home "/" Home
  notfound Missing

component App:
  view:
    main:
      outlet

component Missing:
  view:
    text "Missing"

component Home:
  action go(next: string):
    openWindow("/")
  view:
    select change=go aria-label="Go" testId="go":
      option "Next" value="n"
"##;
    let mut session = boot(source).unwrap();
    let mut scene = wire::Mirror::default();
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    let go = scene.by_test_id("go").unwrap();
    let generation = scene.nodes[&go].generation;
    assert!(session.text(scene.revision, go, generation, "Next\0n".into(), 1));
    assert_eq!(session.take_window_intents().len(), 1);
}
