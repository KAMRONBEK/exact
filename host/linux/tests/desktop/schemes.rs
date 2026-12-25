use super::*;

#[test]
fn seeded_scheme_command_alone_repaints_the_retained_controls() {
    let plan = contract::compile(
        r##"component App:
  action night:
    setScheme("dark")
  action day:
    setScheme("light")
  action auto:
    setScheme("system")
  view:
    column:
      button testId="night" appearance="none" background-color="light-dark(#ffffff, #223344)" press=night:
        text "Night" color="light-dark(#102030, #fedcba)"
      button "Day" testId="day" press=day
      button "System" testId="auto" press=auto
"##,
    ).unwrap();
    #[cfg(feature = "reader-trial")]
    let provider = reader::Documents::default();
    #[cfg(not(feature = "reader-trial"))]
    let provider = ();
    let host: Host<(), _> = Host::boot(plan, "/", (), provider, (240, 96)).unwrap();
    let target = |name| {
        let node = host.find(name).unwrap();
        Target {
            visit: 1,
            node,
            generation: host
                .surface()
                .view
                .snapshot
                .item(node)
                .unwrap()
                .node
                .generation,
        }
    };
    let night = target("night");
    let day = target("day");
    let auto = target("auto");
    let frames = replies(
        host,
        [
            Action::Presented(1),
            Action::Press(night),
            Action::Press(day),
            Action::Presented(1),
            Action::Presented(2),
            Action::Appearance(appearance::System {
                dark: true,
                ..Default::default()
            }),
            Action::Presented(3),
            Action::Press(auto),
            Action::Presented(4),
            Action::Appearance(Default::default()),
            Action::End,
        ],
    );
    let colors: Vec<_> = frames
        .iter()
        .map(|f| {
            let button = f.controls.iter().find(|c| c.target == night).unwrap();
            (button.background.unwrap().background_light, button.ink)
        })
        .collect();
    let light = (0xffffffff, Some(0x102030ff));
    let dark = (0x223344ff, Some(0xfedcbaff));
    assert_eq!(colors, [light, dark, light, dark, light]);
}

#[test]
fn seeded_local_scheme_repaints_a_passive_parent_and_resets_for_siblings() {
    let plan = contract::compile(
        r##"component App:
  state scheme = "dark"
  action toggle:
    scheme = (scheme == "dark" ? "light" : "dark")
  view:
    column:
      view color-scheme=scheme:
        button testId="local" appearance="none" background-color="light-dark(#fefefe, #123456)" press=toggle:
          text "Local" color="light-dark(#030405, #edcba9)"
        view color-scheme="light":
          button "Pinned" testId="pinned" appearance="none" background-color="light-dark(#fefefe, #123456)" press=toggle
      button "Outside" testId="outside" appearance="none" background-color="light-dark(#fefefe, #123456)" press=toggle
"##,
    ).unwrap();
    #[cfg(feature = "reader-trial")]
    let provider = reader::Documents::default();
    #[cfg(not(feature = "reader-trial"))]
    let provider = ();
    let host: Host<(), _> = Host::boot(plan, "/", (), provider, (300, 220)).unwrap();
    let local = host.find("local").unwrap();
    let pinned = host.find("pinned").unwrap();
    let outside = host.find("outside").unwrap();
    let target = Target {
        visit: 1,
        node: local,
        generation: host
            .surface()
            .view
            .snapshot
            .item(local)
            .unwrap()
            .node
            .generation,
    };
    let frames = replies(
        host,
        [
            Action::Presented(1),
            Action::Press(target),
            Action::Presented(2),
            Action::Appearance(appearance::System {
                dark: true,
                ..Default::default()
            }),
            Action::Presented(3),
            Action::Press(target),
            Action::End,
        ],
    );
    let colors: Vec<_> = frames
        .iter()
        .map(|frame| {
            let control = |node| {
                frame
                    .controls
                    .iter()
                    .find(|c| c.target.node == node)
                    .unwrap()
            };
            let bg = |node| control(node).background.unwrap().background_light;
            (bg(local), control(local).ink, bg(pinned), bg(outside))
        })
        .collect();
    let (light, dark) = (0xfefefeff, 0x123456ff);
    let (day, night) = (Some(0x030405ff), Some(0xedcba9ff));
    assert_eq!(
        colors,
        [
            (dark, night, light, light),
            (light, day, light, light),
            (light, day, light, dark),
            (dark, night, light, dark)
        ]
    );
}

#[test]
fn seeded_local_accent_resolves_in_the_readers_scheme_and_auto_stops_inheritance() {
    let plan = contract::compile(
        r##"component App:
  view:
    column accent-color="light-dark(#a92d21, #ff9b90)":
      text "Day" color="AccentColor" testId="day"
      view color-scheme="dark":
        text "Night" color="AccentColor" testId="night"
        view accent-color="auto":
          text "System" color="AccentColor" testId="system"
        text "Again" color="AccentColor" testId="again"
        text "Dark ink" color="AccentColorText" testId="contrast"
        view caret-color="light-dark(#123456, #6789ab)":
          input aria-label="Search stations" testId="editor"
"##,
    )
    .unwrap();
    let mut host: Host =
        Host::boot_product(plan, "/", (), (), (300, 200), api::desktop_links()).unwrap();
    host.frame().unwrap();
    let (_, controls, _) = project::<false>(
        &mut Vec::new(),
        &host.surface(),
        None,
        &Visits::default(),
        false,
        &HashMap::new(),
        Pictures {
            palette: paint::Palette {
                system_accent: Some(0x5384d1ff),
                ..Default::default()
            },
            ..Default::default()
        },
        #[cfg(feature = "world-trial")]
        &mut Receipt::default(),
    )
    .unwrap();
    let ink = |id| {
        controls
            .iter()
            .find(|c| c.target.node == host.find(id).unwrap())
            .unwrap()
            .ink
            .unwrap()
    };
    assert_eq!(ink("day"), 0xa92d21ff);
    assert_eq!(ink("night"), 0xff9b90ff);
    assert_eq!(ink("system"), 0x5384d1ff);
    assert_eq!(ink("contrast"), 0x000000ff);
    let editor = controls
        .iter()
        .find(|c| c.target.node == host.find("editor").unwrap())
        .unwrap();
    assert_eq!(
        editor.palette.pick(editor.palette.caret.unwrap()),
        0x6789abff
    );
    assert_eq!(ink("again"), 0xff9b90ff);
}

#[test]
fn seeded_local_scheme_and_accent_survive_desktop_packaging() {
    let source = r##"component App:
  view:
    column color-scheme="dark" accent-color="light-dark(#a92d21, #ff9b90)":
      text "Tint" color="AccentColor"
      input aria-label="Search stations" caret-color="light-dark(#123456, #6789ab)"
"##;
    let plan = contract::compile(source).unwrap();
    let root = tempfile::tempdir().unwrap();
    std::fs::write(
        root.path().join("app.json"),
        r#"{"app":{"id":"test.colors","name":"Colors"}}"#,
    )
    .unwrap();
    let app = api::describe(root.path(), &plan, false).unwrap();
    let bytes = api::encode(&app, &plan).unwrap();
    api::decode(&bytes).unwrap();
}
