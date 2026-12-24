use super::*;
use crate::{font::Measurer, Host};
use std::fs;
use std::os::unix::fs::MetadataExt;

const APP: &str = "component App:
  state count = 1 persist
  state visits = 1
  state note = \"\" persist
  derive double = count * 2
  action add:
    count = count + 1
    visits = visits + 1
  action edit(value: string):
    note = value
  view:
    column:
      text `${count} ${double} ${visits} ${note.length}` testId=\"shown\"
      button \"Add\" press=add testId=\"add\"
      input value=note input=edit aria-label=\"Note\" testId=\"note\"
";

fn launch(plan: &Plan, data: &std::path::Path) -> Host {
    let store = open(plan, || Ok(data.into())).unwrap();
    let mut host = Host::start_measured(
        plan.clone(),
        (1, "/", |engine| engine.set_root_settings(store)),
        (),
        (),
        (540, 480),
        exact_linux_api::desktop_links(),
        Box::new(Measurer),
    )
    .unwrap();
    host.settle().unwrap();
    host
}

fn press(host: &mut Host, name: &str) {
    host.press(host.find(name).unwrap()).unwrap();
    host.frame().unwrap();
}

fn shown(host: &mut Host) -> String {
    host.frame().unwrap();
    host.text("shown").unwrap()
}

#[test]
fn seeded_a_relaunch_opens_with_the_saved_state() {
    let plan = contract::compile(APP).unwrap();
    let data = tempfile::tempdir().unwrap();
    let mut first = launch(&plan, data.path());
    assert_eq!(shown(&mut first), "1 2 1 0");
    press(&mut first, "add");
    press(&mut first, "add");
    assert_eq!(shown(&mut first), "3 6 3 0");
    drop(first);
    assert_eq!(shown(&mut launch(&plan, data.path())), "3 6 1 0");
    // Only the owner can enter, and a cut-short save is not a value.
    let dir = data.path().join("settings");
    assert_eq!(fs::metadata(&dir).unwrap().mode() & 0o777, 0o700);
    fs::write(dir.join("count.new"), "9").unwrap();
    let mut second = launch(&plan, data.path());
    assert_eq!(shown(&mut second), "3 6 1 0");
    press(&mut second, "add");
    drop(second);
    assert_eq!(shown(&mut launch(&plan, data.path())), "4 8 1 0");
    assert!(!dir.join("count.new").exists());

    let other = tempfile::tempdir().unwrap();
    assert_eq!(shown(&mut launch(&plan, other.path())), "1 2 1 0");
}

#[test]
fn seeded_only_the_first_copy_of_an_app_saves() {
    let plan = contract::compile(APP).unwrap();
    let data = tempfile::tempdir().unwrap();
    let mut first = launch(&plan, data.path());
    press(&mut first, "add");
    let mut second = launch(&plan, data.path());
    press(&mut second, "add");
    press(&mut second, "add");
    assert_eq!(shown(&mut second), "4 8 3 0");
    // The second copy read 2. It must not save over what the first writes later.
    press(&mut first, "add");
    drop(first);
    press(&mut second, "add");
    drop(second);
    assert_eq!(shown(&mut launch(&plan, data.path())), "3 6 1 0");
}

#[test]
fn seeded_an_unusable_saved_value_opens_the_declared_one() {
    let plan = contract::compile(APP).unwrap();
    let data = tempfile::tempdir().unwrap();
    let file = data.path().join("settings/count.json");
    drop(launch(&plan, data.path()));
    let padded = |bytes: usize| " ".repeat(bytes - 1) + "7";
    fs::write(&file, padded(PERSIST_LIMIT)).unwrap();
    assert_eq!(shown(&mut launch(&plan, data.path())), "7 14 1 0");
    for text in ["\"7\"", "[7]", "7 7", "", &padded(PERSIST_LIMIT + 1)] {
        fs::write(&file, text).unwrap();
        assert_eq!(shown(&mut launch(&plan, data.path())), "1 2 1 0");
    }
    press(&mut launch(&plan, data.path()), "add");
    assert_eq!(fs::read_to_string(&file).unwrap(), "2");
    // A directory in the way costs the setting, not the launch.
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    let mut host = launch(&plan, data.path());
    press(&mut host, "add");
    assert_eq!(shown(&mut host), "2 4 2 0");
}

#[test]
fn seeded_a_value_over_the_limit_keeps_the_last_saved_one() {
    let plan = contract::compile(APP).unwrap();
    let data = tempfile::tempdir().unwrap();
    drop(launch(&plan, data.path()));
    fs::write(data.path().join("settings/note.json"), "\"old\"").unwrap();
    let mut host = launch(&plan, data.path());
    host.enter(host.find("note").unwrap(), "x".repeat(300_000))
        .unwrap();
    assert_eq!(shown(&mut host), "1 2 1 300000");
    drop(host);
    assert_eq!(shown(&mut launch(&plan, data.path())), "1 2 1 3");
}

#[test]
fn seeded_only_a_plan_that_persists_root_state_opens_a_store() {
    let plan = contract::compile(&APP.replace(" persist", "")).unwrap();
    assert!(open(&plan, || panic!("resolved an unused settings path")).is_none());
    let plan = contract::compile(APP).unwrap();
    let missing = open(&plan, || Err("no home".into())).unwrap();
    assert!(!missing.writable());
}

#[test]
fn seeded_an_unnamed_app_cannot_save_state() {
    let root = tempfile::tempdir().unwrap();
    let describe = |source: &str| {
        let plan = contract::compile(source).unwrap();
        exact_linux_api::describe(root.path(), &plan, false)
    };
    let error = describe(APP).err().unwrap();
    assert!(error.contains("app.id"), "{error}");
    describe(&APP.replace(" persist", "")).unwrap();
    let id = r#"{"app": {"id": "dev.exact.kept", "name": "Kept"}}"#;
    fs::write(root.path().join("app.json"), id).unwrap();
    let app = describe(APP).unwrap();
    let mut plan = contract::compile(APP).unwrap();
    let name = plan.slots.iter().find(|s| s.persist).unwrap().name;
    for invalid in ["../other", &"x".repeat(251)] {
        plan.strings.set(name.0 as usize, invalid);
        let package = exact_linux_api::encode(&app, &plan).unwrap();
        let error = exact_linux_api::decode(&package).err().unwrap();
        assert!(error.contains("persist"), "{error}");
    }
}

#[test]
fn seeded_the_worker_opens_the_directory_on_first_use() {
    let plan = contract::compile(APP).unwrap();
    let data = tempfile::tempdir().unwrap();
    let store = open(&plan, || Ok(data.path().into())).unwrap();
    let dir = data.path().join("settings");
    assert!(!dir.exists());
    store.load(&plan, SlotsId(0));
    assert!(store.writable());
    assert!(dir.is_dir());
}

#[test]
fn seeded_a_saved_value_and_an_interrupted_save_cannot_alias_another_file() {
    let plan = contract::compile(APP).unwrap();
    let data = tempfile::tempdir().unwrap();
    let dir = data.path().join("settings");
    drop(launch(&plan, data.path()));
    let other = data.path().join("other");
    fs::write(&other, "9").unwrap();
    fs::hard_link(&other, dir.join("count.new")).unwrap();
    std::os::unix::fs::symlink(&other, dir.join("count.json")).unwrap();
    let mut host = launch(&plan, data.path());
    let initial = shown(&mut host);
    press(&mut host, "add");
    assert_eq!(fs::read_to_string(other).unwrap(), "9");
    assert_eq!(initial, "1 2 1 0");
    assert_eq!(fs::read_to_string(dir.join("count.json")).unwrap(), "2");
}

#[test]
fn seeded_a_package_with_settings_requires_a_presenter_that_saves() {
    use sha2::{Digest, Sha256};
    let root = tempfile::tempdir().unwrap();
    let id = r#"{"app": {"id": "dev.exact.kept", "name": "Kept"}}"#;
    fs::write(root.path().join("app.json"), id).unwrap();
    for (source, keeps) in [(APP, true), (&APP.replace(" persist", ""), false)] {
        let plan = contract::compile(source).unwrap();
        let app = exact_linux_api::describe(root.path(), &plan, false).unwrap();
        let bytes = exact_linux_api::encode(&app, &plan).unwrap();
        exact_linux_api::decode(&bytes).unwrap();
        let mut parts = bytes[32..].splitn(2, |b| *b == b'\n');
        let mut header: serde_json::Value = serde_json::from_slice(parts.next().unwrap()).unwrap();
        assert_eq!(
            header.get("settings").map(|v| v.as_bool().unwrap()),
            keeps.then_some(true)
        );
        header["settings"] = (!keeps).into();
        let mut body = serde_json::to_vec(&header).unwrap();
        body.push(b'\n');
        body.extend_from_slice(parts.next().unwrap());
        let mut changed = Sha256::digest(&body).to_vec();
        changed.extend(body);
        let error = exact_linux_api::decode(&changed).err().unwrap();
        assert_eq!(error, "incompatible Linux application");
    }
}
