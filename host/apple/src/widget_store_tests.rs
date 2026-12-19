use crate::store::{endow_for, snapshot_of, Prefs, KEPT, WATCH_SCOPE, WIDGET_GENERATION};
use ibex2::kv::KvStore;
use std::{env, fs, path::PathBuf};

#[test]
fn first_widget_launch_keeps_the_installed_store() {
    if !crate::own_process() {
        return;
    }
    let app = "org.example.product";
    let install = format!("org.example.widget-upgrade.{}", std::process::id());
    let group = PathBuf::from(env::var_os("HOME").unwrap()).join("group");
    fs::create_dir(&group).unwrap();
    env::remove_var("EXACT_APP_GROUP_APP");
    env::remove_var("EXACT_WIDGET_WRITER");
    crate::with_bundle_install_id(Some(&install), || {
        let launch = || endow_for("storage.kv notes", app).unwrap();
        let data = || crate::picker::app_dirs(app).unwrap().unwrap().0[0].clone();
        let private = launch();
        private.kv.set(KEPT, "recent", &[0, 255]).unwrap();
        private.kv.set_text("notes", "draft", "unsent").unwrap();
        private.kv.set_text(WATCH_SCOPE, "floor", "phone").unwrap();
        let old = data();
        fs::create_dir_all(old.join("outbox")).unwrap();
        fs::write(old.join("outbox/take"), [1, 2, 3]).unwrap();
        let prefs = Prefs::resolve(app, true);
        prefs
            .write(&private.kv, "appearance", Some(r#""Dark""#))
            .unwrap();

        env::set_var("EXACT_APP_GROUP_APP", &install);
        env::set_var("EXACT_APP_GROUP_ROOT", &group);
        let extension = launch();
        assert!(snapshot_of(Some(&extension)).is_empty());
        assert!(!data().join("outbox/take").exists());
        env::set_var("EXACT_WIDGET_WRITER", &install);
        let first = launch();
        let snapshot = snapshot_of(Some(&first));
        prefs.write(&private.kv, "appearance", None).unwrap();
        assert_eq!(
            snapshot,
            [
                ("exact.kept.recent".into(), vec![0, 255]),
                ("exact.state.appearance".into(), br#""Dark""#.to_vec()),
            ]
        );
        assert_eq!(first.kv.get("notes", "draft").unwrap().unwrap(), b"unsent");
        assert_eq!(fs::read(data().join("outbox/take")).unwrap(), [1, 2, 3]);
        assert_eq!(
            private.kv.get(WATCH_SCOPE, "floor").unwrap().unwrap(),
            b"phone"
        );
        assert_eq!(first.kv.get(WATCH_SCOPE, "floor").unwrap(), None);
    });
}

#[test]
fn retry_keeps_group_writes_and_deletions_and_never_follows_links() {
    if !crate::own_process() {
        return;
    }
    let app = "org.example.retry";
    let home = PathBuf::from(env::var_os("HOME").unwrap());
    let group = home.join("group");
    env::remove_var("EXACT_APP_GROUP_APP");
    let launch = || endow_for("", app);
    let data = || crate::picker::app_dirs(app).unwrap().unwrap().0[0].clone();
    let private = launch().unwrap();
    private.kv.set_text(KEPT, "older", "old").unwrap();
    private.kv.set_text(KEPT, "discard", "answer").unwrap();
    let old = data();
    fs::create_dir_all(old.join("outbox")).unwrap();
    fs::write(old.join("outbox/take"), "voice").unwrap();
    fs::write(old.join("note"), "old").unwrap();

    env::set_var("EXACT_APP_GROUP_APP", app);
    env::set_var("EXACT_APP_GROUP_ROOT", &group);
    env::set_var("EXACT_WIDGET_WRITER", app);
    let new = data();
    fs::create_dir_all(&new).unwrap();
    fs::write(new.join("note"), "new").unwrap();
    std::os::unix::fs::symlink(&home, new.join("outbox")).unwrap();
    env::set_var("EXACT_STORE", "memory");
    assert!(snapshot_of(Some(&launch().unwrap())).is_empty());
    assert!(old.join("outbox/take").exists());
    env::remove_var("EXACT_STORE");

    let shared = ibex2::kv::FileStore::new(group.join("kv"));
    shared.set(KEPT, "older", b"new").unwrap();
    assert!(launch().is_err());
    assert!(!home.join("take").exists());
    assert_eq!(shared.get(KEPT, "discard").unwrap().unwrap(), b"answer");
    shared.delete(KEPT, "discard").unwrap();
    fs::remove_file(new.join("outbox")).unwrap();

    // Lose the notification after the transfer. A retry must still expire
    // timelines, even when every private value has already moved.
    let counter = group.join(WIDGET_GENERATION);
    fs::create_dir(&counter).unwrap();
    assert!(launch().is_err());
    fs::remove_dir(&counter).unwrap();
    assert_eq!(fs::read(new.join("note")).unwrap(), b"new");
    assert_eq!(fs::read(new.join("outbox/take")).unwrap(), b"voice");
    assert!(!old.join("outbox/take").exists());
    fs::remove_file(new.join("outbox/take")).unwrap();
    let start = std::sync::Barrier::new(2);
    let open = || {
        start.wait();
        let retry = launch().unwrap();
        assert_eq!(retry.kv.get(KEPT, "discard").unwrap(), None);
        assert_eq!(retry.kv.get(KEPT, "older").unwrap().unwrap(), b"new");
    };
    std::thread::scope(|s| {
        s.spawn(open);
        open();
    });
    assert_eq!(fs::read(&counter).unwrap(), b"1");
    fs::write(old.join("note"), "stale").unwrap();
    fs::remove_file(new.join("note")).unwrap();
    launch().unwrap();
    assert!(!new.join("note").exists());
    assert!(!new.join("outbox/take").exists());
}
