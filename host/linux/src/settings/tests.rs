use super::*;
use crate::{font::Measurer, Host};
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};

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
    start(plan, 1, |engine| engine.set_root_settings(store))
}

fn start(plan: &Plan, id: u64, attach: impl FnOnce(&mut exact_core_engine::CoreEngine)) -> Host {
    let mut host = Host::start_measured(
        plan.clone(),
        (id, "/", attach),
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

/// Two windows of one process over the store that `data` finds.
fn windows(plan: &Plan, data: Result<PathBuf, String>) -> [Host; 2] {
    let store = open(plan, || data).unwrap();
    let app = crate::host::ExactApp::new(plan.clone());
    [1, 2].map(|id| {
        let attach = |engine: &mut exact_core_engine::CoreEngine| {
            engine.set_root_settings(store.clone());
            engine.attach_app(app.clone(), false, || {});
        };
        start(plan, id, attach)
    })
}

#[test]
fn seeded_windows_share_what_the_app_cannot_save() {
    let plan = contract::compile(APP).unwrap();
    let saved = || {
        let data = tempfile::tempdir().unwrap();
        let mut host = launch(&plan, data.path());
        press(&mut host, "add");
        (data, host)
    };
    let (held, first) = saved();
    let (blocked, _) = saved();
    fs::create_dir(blocked.path().join("settings/count.new")).unwrap();
    // Other people could read this one, so it is neither read nor written.
    let (public, _) = saved();
    let mode = fs::Permissions::from_mode(0o755);
    fs::set_permissions(public.path().join("settings"), mode).unwrap();
    for (data, opens) in [
        (Ok(held.path().into()), 2),
        (Ok(blocked.path().into()), 2),
        (Ok(public.path().into()), 1),
        (Err("no home".into()), 1),
    ] {
        let mut hosts = windows(&plan, data);
        for turn in 0..4 {
            for host in &mut hosts {
                host.settle().unwrap();
                let shown = shown(host);
                let count = shown.split(' ').next().unwrap();
                assert_eq!(count, (opens + turn).to_string());
            }
            press(&mut hosts[turn % 2], "add");
        }
    }
    drop(first);
    let file = |data: &tempfile::TempDir| {
        fs::read_to_string(data.path().join("settings/count.json")).unwrap()
    };
    for data in [&held, &blocked, &public] {
        assert_eq!(file(data), "2");
    }
    // The next save that works replaces the value held in memory.
    let mut hosts = windows(&plan, Ok(blocked.path().into()));
    press(&mut hosts[0], "add");
    fs::remove_dir(blocked.path().join("settings/count.new")).unwrap();
    hosts[1].settle().unwrap();
    press(&mut hosts[1], "add");
    hosts[0].settle().unwrap();
    assert!(shown(&mut hosts[0]).starts_with("4 "));
    assert_eq!(file(&blocked), "4");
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
fn seeded_a_kept_record_returns_only_under_the_same_fields() {
    let source = "type Game = { title: string, by: string }
component App:
  state games: Game[4] = [] persist
  action add:
    games = games.concat([Game(title=\"t\", by=\"b\")]).slice(0, 4)
  view:
    column:
      text `held ${games.map(g => g.title).join(\"\")}` testId=\"shown\"
      button \"Add\" press=add testId=\"add\"
";
    let plan = contract::compile(source).unwrap();
    let data = tempfile::tempdir().unwrap();
    let mut first = launch(&plan, data.path());
    press(&mut first, "add");
    drop(first);
    assert_eq!(shown(&mut launch(&plan, data.path())), "held t");
    // The fields change places, so each would take the other's value.
    let moved = source.replace("title: string, by: string", "by: string, title: string");
    let moved = contract::compile(&moved).unwrap();
    assert_eq!(shown(&mut launch(&moved, data.path())), "held ");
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
fn seeded_only_an_installed_package_marks_its_settings() {
    use sha2::{Digest, Sha256};
    let root = tempfile::tempdir().unwrap();
    let id = r#"{"app": {"id": "dev.exact.kept", "name": "Kept"}}"#;
    fs::write(root.path().join("app.json"), id).unwrap();
    let header = |bytes: &[u8]| -> (serde_json::Value, Vec<u8>) {
        let mut parts = bytes[32..].splitn(2, |b| *b == b'\n');
        let header = serde_json::from_slice(parts.next().unwrap()).unwrap();
        (header, parts.next().unwrap().into())
    };
    for (source, keeps) in [(APP, true), (&APP.replace(" persist", ""), false)] {
        let plan = contract::compile(source).unwrap();
        let app = exact_linux_api::describe(root.path(), &plan, false).unwrap();
        // A presenter without a store refuses the field, so an update leaves it out.
        let update = exact_linux_api::encode_update(&app, &plan).unwrap();
        exact_linux_api::decode(&update).unwrap();
        assert_eq!(header(&update).0.get("settings"), None);
        let package = exact_linux_api::encode(&app, &plan).unwrap();
        exact_linux_api::decode(&package).unwrap();
        let (mut fields, rest) = header(&package);
        let marked = fields.get("settings").map(|v| v.as_bool().unwrap());
        assert_eq!(marked, keeps.then_some(true));
        if !keeps {
            fields["settings"] = true.into();
            let body = [&serde_json::to_vec(&fields).unwrap()[..], b"\n", &rest].concat();
            let changed = [&Sha256::digest(&body)[..], &body].concat();
            let error = exact_linux_api::decode(&changed).err().unwrap();
            assert_eq!(error, "incompatible Linux application");
        }
    }
}
