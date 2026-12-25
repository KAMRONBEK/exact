use exact_android::{FixedMeasure, Session};
use exact_engine_api::{SafeAreaInsets, DEFAULT_VIEWPORT};

#[cfg(all(exact_native, exact_android_toggles))]
mod wire;

const SETTINGS: &str = r#"component App:
  state wifi = true
  state sync = false
  state heard = ""
  action setWifi(on: bool):
    wifi = on
    heard = heard + (on ? " wifi on" : " wifi off")
  action setSync(on: bool):
    sync = on
    heard = heard + (on ? " sync on" : " sync off")
  action refuse(on: bool):
    heard = heard + (on ? " asked on" : " asked off")
  view:
    column align-items="flex-start":
      input type="checkbox" switch checked=wifi change=setWifi aria-label="Wi-Fi" testId="wifi"
      label testId="row":
        text "Sync"
        input type="checkbox" checked=sync change=setSync testId="sync"
      input type="checkbox" switch checked=false change=refuse aria-label="Locked" testId="locked"
      input type="checkbox" checked=true disabled=true change=refuse aria-label="Off" testId="off"
      text heard testId="heard"
"#;

fn boot(source: &str) -> Result<Session, String> {
    let app = tempfile::tempdir().unwrap();
    let entry = app.path().join("app.contract");
    std::fs::write(&entry, source).unwrap();
    let checked = contract::compile_path_for_build(&entry, Default::default(), Some("android"));
    let (plan, _) = checked.unwrap().compiled.0.unwrap();
    Session::boot(
        &plan.encode(),
        1,
        DEFAULT_VIEWPORT,
        SafeAreaInsets::default(),
        FixedMeasure,
    )
}

#[cfg(not(all(exact_native, exact_android_toggles)))]
#[test]
fn an_unlinked_toggle_is_refused_before_mount() {
    let error = boot(SETTINGS).err().expect("unlinked toggle");
    assert!(error.contains("exact_android_toggles"), "{error}");
}

#[cfg(all(exact_native, exact_android_toggles))]
#[test]
fn a_press_changes_a_toggle_once_and_the_action_decides_its_state() {
    let mut session = boot(SETTINGS).unwrap();
    let mut scene = wire::Mirror::default();
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    let checked = |scene: &wire::Mirror, name: &str| {
        let id = scene.by_test_id(name).unwrap();
        scene.nodes[&id].flags & exact_android::FLAG_AX_CHECKED != 0
    };
    let mut now = 0;
    let mut press = |scene: &mut wire::Mirror, name: &str| {
        now += 1;
        let id = scene.by_test_id(name).unwrap();
        let generation = scene.nodes[&id].generation;
        let taken = session.press(scene.revision, id, generation, now);
        while let Some(delta) = session.take_and_acknowledge_delta() {
            scene.apply(&delta);
        }
        let heard = scene.by_test_id("heard").unwrap();
        (
            taken,
            checked(scene, name),
            scene.nodes[&heard].text.clone(),
        )
    };
    let heard = |text: &str| text.to_owned();
    assert!(checked(&scene, "wifi") && !checked(&scene, "sync"));
    assert_eq!(press(&mut scene, "wifi"), (true, false, heard(" wifi off")));
    assert_eq!(
        press(&mut scene, "wifi"),
        (true, true, heard(" wifi off wifi on"))
    );
    assert_eq!(
        press(&mut scene, "sync"),
        (true, true, heard(" wifi off wifi on sync on"))
    );
    // An action that keeps the state leaves the switch off, and the next press asks again.
    for times in 1..=2 {
        let asked = " wifi off wifi on sync on".to_owned() + &" asked on".repeat(times);
        assert_eq!(press(&mut scene, "locked"), (true, false, asked));
    }
    let (taken, on, _) = press(&mut scene, "off");
    assert!(!taken && on);
}

#[cfg(all(exact_native, exact_android_toggles))]
#[test]
fn a_toggle_has_the_platforms_size_and_the_colour_of_its_state() {
    let mut session = boot(
        r##"component App:
  state on = false
  state heard = ""
  action set(next: bool):
    on = next
    heard = heard + " change"
  action count:
    heard = heard + " press"
  view:
    column align-items="flex-start" accent-color="#aa3300":
      label testId="row":
        text "Sync"
        input type="checkbox" checked=on change=set press=count testId="box"
      input type="checkbox" switch checked=on change=set aria-label="Wi-Fi" testId="switch"
      box direction="rtl":
        input type="checkbox" switch checked=on change=set aria-label="Mirrored" testId="rtl"
      input type="checkbox" checked=on change=set disabled=true aria-label="Off" testId="off"
      text heard testId="heard"
"##,
    )
    .unwrap();
    let mut scene = wire::Mirror::default();
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    let node = |scene: &wire::Mirror, name: &str| {
        let id = scene.by_test_id(name).unwrap();
        (id, scene.nodes[&id].clone())
    };
    let look = |scene: &wire::Mirror, name: &str| {
        let (_, node) = node(scene, name);
        (node.kind, [node.frame[2], node.frame[3]], node.text_color)
    };
    let quiet = look(&scene, "box").2;
    let grey = look(&scene, "off").2;
    assert_eq!(look(&scene, "box"), (12, [18., 18.], quiet));
    assert_eq!(look(&scene, "switch"), (13, [52., 32.], quiet));
    assert_ne!(quiet, grey);
    assert_eq!(node(&scene, "box").1.label, "Sync");
    assert_ne!(
        node(&scene, "row").1.flags & exact_android::FLAG_TOGGLE_LABEL,
        0
    );
    assert_eq!(node(&scene, "row").1.flags & wire::PRESSABLE, 0);
    let mirrored = |name| node(&scene, name).1.flags & exact_scene::flag::LAYOUTRTL != 0;
    assert_eq!(["switch", "rtl"].map(mirrored), [false, true]);

    let (id, before) = node(&scene, "box");
    assert!(session.press(scene.revision, id, before.generation, 1));
    while let Some(delta) = session.take_and_acknowledge_delta() {
        scene.apply(&delta);
    }
    assert_eq!(node(&scene, "heard").1.text, " change press");
    for (name, ink) in [("box", 0xFFAA_3300), ("switch", 0xFFAA_3300), ("off", grey)] {
        let (_, node) = node(&scene, name);
        assert_ne!(node.flags & exact_android::FLAG_AX_CHECKED, 0, "{name}");
        assert_eq!(node.text_color, ink, "{name}");
    }
}
