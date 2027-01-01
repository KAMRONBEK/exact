use super::*;
use exact_kept::{Effect, Input, Machine, Record};
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

fn record() -> Record {
    Record::new(
        crate::uuid(1_800_000_000_000, [3; 16]),
        "bought".into(),
        "".into(),
        1_800_000_000_000,
        1_800_000_300_000,
        "saved request".into(),
    )
}
#[test]
fn records_lock_and_unreadable_files() {
    let dir = tempfile::tempdir().unwrap();
    let mut first = Store::open(dir.path().join("operations")).unwrap();
    let mut second = Store::open(dir.path().join("operations")).unwrap();
    let record = record();
    let text = exact_kept::encode(&record);
    first.save(&record.id, &text).unwrap();
    assert!(second.save(&record.id, &text).is_err());
    assert!(second.remove(&record.id).is_err());
    assert!(second.load().is_err());
    drop(first);
    let mut reopened = Store::open(dir.path().join("operations")).unwrap();
    assert_eq!(reopened.load().unwrap(), [(record.id.clone(), text)]);
    reopened.remove(&record.id).unwrap();
    assert!(reopened.load().unwrap().is_empty());
    for damaged in ["kept:2:future\n", "damaged"] {
        fs::write(dir.path().join("operations").join(&record.id), damaged).unwrap();
        assert!(reopened
            .save(&record.id, &exact_kept::encode(&record))
            .is_err());
        assert!(reopened.remove(&record.id).is_err());
        assert_eq!(
            fs::read_to_string(dir.path().join("operations").join(&record.id)).unwrap(),
            damaged
        );
    }
}
#[test]
fn lock_ignored_seed_is_caught() {
    let dir = tempfile::tempdir().unwrap();
    let _first = Store::open(dir.path().join("operations")).unwrap();
    let mut bad = Store::open(dir.path().join("operations")).unwrap();
    bad.locked = true;
    let r = record();
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| assert!(bad
            .save(&r.id, &exact_kept::encode(&r))
            .is_err())))
        .is_err()
    );
}
#[test]
fn saved_child() {
    let Some(folder) = std::env::var_os("EXACT_KEPT_CRASH_FOLDER") else {
        return;
    };
    let mut store = Store::open(folder).unwrap();
    let r = record();
    store.save(&r.id, &exact_kept::encode(&r)).unwrap();
    println!("saved");
    std::io::stdout().flush().unwrap();
    loop {
        std::thread::park();
    }
}
#[test]
fn killed_after_save_before_send_relaunches_the_same_id() {
    let dir = tempfile::tempdir().unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "file::tests::saved_child", "--nocapture"])
        .env("EXACT_KEPT_CRASH_FOLDER", dir.path().join("operations"))
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let (ready, wait) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            if matches!(line.as_deref(), Ok("saved")) {
                let _ = ready.send(());
                break;
            }
        }
    });
    let saved = wait.recv_timeout(std::time::Duration::from_secs(10));
    let killed = child.kill();
    let ended = child.wait();
    reader.join().unwrap();
    saved.expect("the child did not finish its save");
    killed.unwrap();
    assert!(!ended.unwrap().success());
    let mut store = Store::open(dir.path().join("operations")).unwrap();
    let records = store.load().unwrap();
    assert_eq!(records.len(), 1);
    let mut machine = Machine::default();
    let effects = machine.step(
        Input::Launch {
            records,
            owner: "".into(),
            now: 1_800_000_000_001,
        },
        0.5,
    );
    let mark = effects
        .iter()
        .find_map(|e| match e {
            Effect::Save(r) => Some(r),
            _ => None,
        })
        .unwrap();
    assert!(mark.may_have);
    assert!(!effects.iter().any(|e| matches!(e, Effect::Start { .. })));
    store.save(&mark.id, &exact_kept::encode(mark)).unwrap();
    let effects = machine.step(
        Input::Stored {
            id: mark.id.clone(),
            succeeded: true,
            now: 1_800_000_000_002,
        },
        0.5,
    );
    assert!(effects.iter().any(|e|matches!(e,Effect::Start { id,request,.. } if id==&record().id && request=="saved request")));
}

#[test]
fn failed_rename_and_failed_folder_sync_have_different_removals() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(dir.path().join("operations")).unwrap();
    let r = record();
    let text = exact_kept::encode(&r);
    let fail = |_: &Store| Err(io::ErrorKind::StorageFull.into());
    let stage = store.folder.join(format!("{}.stage", r.id));
    fs::create_dir(&stage).unwrap();
    assert!(store.save(&r.id, &text).is_err());
    assert!(
        store.remove_synced(&r.id, fail).is_ok(),
        "a write that never renamed needs no folder sync"
    );
    fs::remove_dir(stage).unwrap();
    assert!(store.save_synced(&r.id, &text, fail).is_err());
    assert!(store.folder.join(&r.id).exists());
    assert!(store.remove_synced(&r.id, fail).is_err());
    assert!(!store.folder.join(&r.id).exists());
    assert!(
        store.remove_synced(&r.id, fail).is_err(),
        "an absent but unsynced removal is not durable"
    );
    assert!(
        store.load_synced(fail).is_err(),
        "a launch must sync before reading"
    );
    assert!(store.load().unwrap().is_empty());
    assert!(store.remove(&r.id).is_ok());
}

#[test]
fn unreadable_inode_is_not_an_empty_store_and_damaged_text_is_retained() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(dir.path().join("operations")).unwrap();
    let r = record();
    let path = store.folder.join(&r.id);
    fs::create_dir(&path).unwrap();
    assert!(store.load().is_err());
    fs::remove_dir(&path).unwrap();
    fs::write(&path, [255, 254]).unwrap();
    let loaded = store.load().unwrap();
    assert_eq!(loaded.len(), 1);
    assert!(exact_kept::decode(&loaded[0].1).is_none());
    assert_eq!(fs::read(path).unwrap(), [255, 254]);
}

#[test]
fn a_blocked_reader_retries_the_lease_after_the_holder_exits() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("operations");
    let mut holder = Store::open(&folder).unwrap();
    let r = record();
    let text = exact_kept::encode(&r);
    holder.save(&r.id, &text).unwrap();
    let mut blocked = Store::open(&folder).unwrap();
    assert!(blocked.load().is_err());
    drop(holder);
    assert_eq!(blocked.load().unwrap(), [(r.id, text)]);
}
