use super::*;
use std::{sync::mpsc::channel, time::Duration};

#[test]
fn seeded_a_refused_edit_keeps_the_last_value_waiting_for_disk() {
    while_busy(None);
}

#[test]
fn seeded_a_later_edit_does_not_hide_the_refusal() {
    while_busy(Some(Value::from("short")));
}

fn pause_first_write(
    folder: &Folder,
    report: impl FnOnce(String) + Send + 'static,
    plan: &Plan,
    id: SlotsId,
) -> (Settings, std::sync::mpsc::Sender<()>) {
    let (started, busy) = channel();
    let (resume, paused) = channel();
    let limit = Duration::from_secs(20);
    let mut first = true;
    let settings = Settings::with_writer(folder, report, move |path, bytes| {
        if first {
            first = false;
            started.send(()).unwrap();
            paused.recv_timeout(limit).unwrap();
        }
        write(path, bytes)
    })
    .unwrap();
    settings.save(plan, id, &Value::from("A"));
    busy.recv_timeout(limit).unwrap();
    (settings, resume)
}

fn while_busy(later: Option<Value>) {
    let source = "component App:\n  state label = \"\" persist\n  view:\n    text label\n";
    let plan = contract::compile(source).unwrap();
    let id = SlotsId(0);
    let dir = tempfile::tempdir().unwrap();
    let folder = Folder::open(dir.path().into()).unwrap().unwrap();
    let (tell, told) = channel();
    let (settings, resume) = pause_first_write(&folder, move |e| tell.send(e).unwrap(), &plan, id);
    let writing = settings.load(&plan, id);

    // A string has a one-byte tag and a four-byte length.
    let full = Value::from("b".repeat(262_139));
    settings.save(&plan, id, &Value::from("AB"));
    settings.save(&plan, id, &full);
    settings.save(&plan, id, &Value::from("b".repeat(262_140)));
    if let Some(value) = &later {
        settings.save(&plan, id, value);
    }
    let waiting = settings.load(&plan, id);
    resume.send(()).unwrap();
    drop(settings);

    assert_eq!(writing, Some(Value::str("A")));
    let reopened = Settings::open(&folder, |_| {}).unwrap();
    assert_eq!(
        told.try_iter().collect::<Vec<_>>(),
        ["the value is larger than 256 KiB"]
    );
    let expected = later.unwrap_or(full);
    assert!(reopened.load(&plan, id).as_ref() == Some(&expected));
    assert!(waiting.as_ref() == Some(&expected));
}

#[test]
fn forget_removes_the_file_after_pending_writes() {
    let plan = contract::compile(
        "component App:\n  state label = \"C\" persist\n  view:\n    text label\n",
    )
    .unwrap();
    let id = SlotsId(0);
    let dir = tempfile::tempdir().unwrap();
    let folder = Folder::open(dir.path().into()).unwrap().unwrap();
    let open = || Settings::open(&folder, |_| {}).unwrap();
    open().save(&plan, id, &Value::str("F"));
    let (store, resume) = pause_first_write(&folder, |_| {}, &plan, id);
    let path = store.path(&plan, id);
    assert!(path.exists());
    store.forget(&plan, id, &Value::str("C"));
    let pending = store.load(&plan, id);
    resume.send(()).unwrap();
    drop(store);
    assert_eq!(pending, None);
    assert!(!path.exists());
    assert_eq!(open().load(&plan, id), None);
}

#[cfg(unix)]
#[test]
fn a_descriptor_inherited_at_fork_does_not_extend_a_claim() {
    let dir = tempfile::tempdir().unwrap();
    let claim = || Folder::open(dir.path().into()).unwrap();
    let owner = claim().unwrap();
    let _inherited = owner._lock.try_clone().unwrap();
    assert!(claim().is_none());
    drop(owner);
    assert!(claim().is_some());
}
