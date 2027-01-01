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
fn a_relaunch_opens_in_the_chosen_language() {
    let tables = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../semantics/corpus/localized/texts.contract"
    );
    let source = r#"component App:
  state first = t("plain")
  action french:
    setLocale("fr-CA")
  action system:
    setLocale("")
  view:
    column:
      text `${first} / ${t("plain")} / ${formatNumber(1.5, "decimal")}` testId="shown"
      button "French" press=french testId="french"
      button "System" press=system testId="system"
"#;
    let plan = contract::compile_path_source(tables.as_ref(), source).unwrap();
    let data = tempfile::tempdir().unwrap();
    for (press_on, opens, then) in [
        (
            "french",
            "No placeholders / No placeholders / 1.5",
            "No placeholders / Sans paramètres / 1,5",
        ),
        (
            "system",
            "Sans paramètres / Sans paramètres / 1,5",
            "Sans paramètres / No placeholders / 1.5",
        ),
        (
            "system",
            "No placeholders / No placeholders / 1.5",
            "No placeholders / No placeholders / 1.5",
        ),
    ] {
        let mut host = launch(&plan, data.path());
        assert_eq!(shown(&mut host), opens);
        press(&mut host, press_on);
        assert_eq!(shown(&mut host), then);
    }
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
fn a_forgotten_setting_opens_with_the_initial_value_of_the_app_that_opens() {
    let source = |initial: &str| {
        format!(
            r#"component App:
  state units = "{initial}" persist
  action choose:
    units = "F"
  action reset:
    forget units
  view:
    column:
      text units testId="shown"
      button "F" press=choose testId="choose"
      button "Reset" press=reset testId="reset"
"#
        )
    };
    let [plan, next] = ["C", "K"].map(|initial| contract::compile(&source(initial)).unwrap());
    let data = tempfile::tempdir().unwrap();
    let file = data.path().join("settings/units.json");
    press(&mut launch(&plan, data.path()), "choose");
    let mut hosts = windows(&plan, Ok(data.path().into()));
    assert_eq!(hosts.each_mut().map(shown), ["F", "F"]);
    press(&mut hosts[0], "reset");
    hosts[1].settle().unwrap();
    assert_eq!(hosts.each_mut().map(shown), ["C", "C"]);
    assert!(!file.exists());
    drop(hosts);
    assert_eq!(shown(&mut launch(&plan, data.path())), "C");
    assert_eq!(shown(&mut launch(&next, data.path())), "K");
    assert!(!file.exists());

    // Without a folder, the windows still share the initial value.
    let mut hosts = windows(&plan, Err("no home".into()));
    press(&mut hosts[0], "choose");
    hosts[1].settle().unwrap();
    assert_eq!(shown(&mut hosts[1]), "F");
    press(&mut hosts[1], "reset");
    hosts[0].settle().unwrap();
    assert_eq!(hosts.each_mut().map(shown), ["C", "C"]);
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
fn seeded_a_kept_record_returns_by_field_name() {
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
    let moved = source.replace("title: string, by: string", "by: string, title: string");
    let moved = contract::compile(&moved).unwrap();
    assert_eq!(shown(&mut launch(&moved, data.path())), "held t");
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

const KEPT: &str = r#"api shop:
  url "https://shop.example"
  source buy() -> string:
    post "/orders"
    header "Idempotency-Key" "{operation}"
component App:
  state failure = ""
  mutation bought as shape string keep 5m
    on failed(e):
      failure = e.code
  action buy:
    send bought = shop.buy()
  view:
    column:
      button "Buy" testId="buy" press=buy
      text bought ?? "" testId="order"
      text failure testId="failure"
"#;
struct KeptHttp {
    folder: PathBuf,
    sent: Arc<std::sync::atomic::AtomicUsize>,
}
impl crate::host::Http for KeptHttp {
    fn submit(
        &mut self,
        work: &exact_engine_api::Work<exact_core_engine::Capability>,
        answer: crate::HttpAnswer,
    ) {
        let id = &work
            .headers
            .iter()
            .find(|(name, _)| name == "Idempotency-Key")
            .unwrap()
            .1;
        assert!(
            self.folder.join("operations").join(id).is_file(),
            "the request left before its record"
        );
        self.sent.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        answer.give(exact_engine_api::Reply::Response {
            status: 200,
            headers: vec![],
            body: br#""order""#.to_vec(),
        });
    }
}
fn kept_window(
    plan: &Plan,
    data: &std::path::Path,
    sent: Arc<std::sync::atomic::AtomicUsize>,
) -> (crate::Host<(), KeptHttp>, std::sync::mpsc::Receiver<()>) {
    let store = open(plan, || Ok(data.into())).unwrap();
    let app = store.kept.as_ref().unwrap().clone();
    let (wake, wakes) = std::sync::mpsc::channel();
    app.register_window(1, None, move || {
        let _ = wake.send(());
    });
    let host = crate::Host::start_measured(
        plan.clone(),
        (1, "/", move |engine: &mut exact_core_engine::CoreEngine| {
            engine.set_root_settings(store);
            engine.share_kept(app);
        }),
        (),
        KeptHttp {
            folder: data.into(),
            sent,
        },
        (540, 480),
        exact_linux_api::desktop_links(),
        Box::new(Measurer),
    )
    .unwrap();
    (host, wakes)
}
#[track_caller]
fn kept_until(
    host: &mut crate::Host<(), KeptHttp>,
    wakes: &std::sync::mpsc::Receiver<()>,
    id: &str,
    text: &str,
) {
    let bound = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        host.settle().unwrap();
        host.frame().unwrap();
        if host.text(id).as_deref().unwrap_or("") == text && !host.engine.kept_storage_waits() {
            return;
        }
        assert!(
            std::time::Instant::now() < bound,
            "kept Linux window did not settle: {id} expected {text}, saw {:?}, storage waiting {}",
            host.text(id),
            host.engine.kept_storage_waits()
        );
        wakes
            .recv_timeout(std::time::Duration::from_millis(100))
            .ok();
    }
}
#[test]
fn kept_folder_survives_relaunch_and_refuses_another_writer() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let mut plan = contract::compile(KEPT).unwrap();
    let data = tempfile::tempdir().unwrap();
    let unnamed = exact_linux_api::describe(data.path(), &plan, false);
    assert!(unnamed.err().unwrap().contains("app.id"));
    fs::write(
        data.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.purchase","name":"Purchase"}}"#,
    )
    .unwrap();
    plan.app_id = "dev.exact.purchase".into();
    exact_linux_api::describe(data.path(), &plan, false).unwrap();
    let sent = Arc::new(AtomicUsize::new(0));
    let (mut first, wakes) = kept_window(&plan, data.path(), sent.clone());
    first.settle().unwrap();
    first.frame().unwrap();
    kept_until(&mut first, &wakes, "order", "");
    first.press(first.find("buy").unwrap()).unwrap();
    kept_until(&mut first, &wakes, "order", "order");
    let (mut second, wakes2) = kept_window(&plan, data.path(), sent.clone());
    second.settle().unwrap();
    second.frame().unwrap();
    second.press(second.find("buy").unwrap()).unwrap();
    kept_until(&mut second, &wakes2, "failure", "storage");
    assert_eq!(sent.load(Ordering::SeqCst), 1);
    drop(second);
    drop(first);
    let (mut next, wakes3) = kept_window(&plan, data.path(), sent.clone());
    kept_until(&mut next, &wakes3, "order", "order");
    assert_eq!(sent.load(Ordering::SeqCst), 1);
}

#[test]
fn kept_without_settings_does_not_open_the_settings_folder() {
    let plan = contract::compile(KEPT).unwrap();
    let data = tempfile::tempdir().unwrap();
    let store = open(&plan, || Ok(data.path().into())).unwrap();
    assert!(store.writable());
    assert!(
        !data.path().join("settings").exists(),
        "the window opened an unused settings folder"
    );
    let missing = open(&plan, || Err("no data folder".into())).unwrap();
    assert!(
        missing.writable(),
        "kept storage must not produce a settings title"
    );
}
