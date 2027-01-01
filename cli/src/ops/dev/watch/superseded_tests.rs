use super::*;

/// Builds that read `entry` once and take as long as the saves in `during`.
struct Loop {
    _dir: tempfile::TempDir,
    entry: PathBuf,
    watch: InputWatch,
    built: Vec<String>,
    shown: Vec<String>,
}

impl Loop {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let entry = dir.path().canonicalize().unwrap().join("app.contract");
        fs::write(&entry, "start").unwrap();
        Self {
            watch: InputWatch::new(dir.path()),
            _dir: dir,
            entry,
            built: Vec::new(),
            shown: Vec::new(),
        }
    }

    /// `during` runs in each build after it has read the entry, with the number of the build.
    fn poll(&mut self, manual: bool, mut during: impl FnMut(usize, &mut InputWatch)) {
        let (entry, built, shown) = (&self.entry, &mut self.built, &mut self.shown);
        (*built, *shown) = Default::default();
        self.watch.rebuild(manual, |watch| {
            let text = fs::read_to_string(entry).unwrap();
            built.push(text.clone());
            during(built.len(), watch);
            if !watch.superseded() {
                shown.push(text);
            }
        });
    }

    fn save(&self, text: &str) {
        fs::write(&self.entry, text).unwrap();
    }
}

#[test]
fn seeded_only_the_last_of_the_saves_during_a_build_is_shown() {
    let mut dev = Loop::new();
    let entry = dev.entry.clone();
    let save = |text: &str| fs::write(&entry, text).unwrap();
    dev.save("one");
    dev.poll(false, |build, _| {
        if build == 1 {
            ["two", "three", "four"].into_iter().for_each(save);
        }
    });
    assert_eq!(dev.built, ["one", "four"]);
    assert_eq!(dev.shown, ["four"]);

    // One save is shown by its own build, also when the editor writes it twice.
    dev.save("five");
    dev.poll(false, |_, _| {});
    assert_eq!((dev.built.len(), &dev.shown[..]), (1, &["five".into()][..]));
    dev.save("six");
    dev.poll(false, |build, _| {
        if build == 1 {
            // A new file, because a second write can keep the time of the first.
            let copy = entry.with_file_name(".copy");
            fs::write(&copy, "six").unwrap();
            fs::rename(copy, &entry).unwrap();
        }
    });
    assert_eq!(dev.built, ["six"]);
    assert_eq!(dev.shown, dev.built);

    // A person who asked for a build sees it.
    dev.poll(true, |build, _| {
        if build == 1 {
            save("seven");
        }
    });
    assert_eq!(dev.shown, ["six", "seven"]);
}

#[test]
fn seeded_saves_without_a_pause_are_shown_within_the_limit() {
    let mut dev = Loop::new();
    let entry = dev.entry.clone();
    dev.save("0");
    dev.poll(false, |build, watch| {
        if build < 9 {
            fs::write(&entry, build.to_string()).unwrap();
        }
        // The limit passes during the fourth and the eighth build.
        if build % 4 == 0 {
            watch.held = watch.held.map(|since| since - HOLD);
        }
    });
    assert_eq!(dev.built.len(), 9);
    assert_eq!(dev.shown, ["3", "7", "8"]);
}

#[test]
fn seeded_the_next_build_covers_what_was_not_shown() {
    let mut dev = Loop::new();
    let passing = dev.entry.with_file_name("passing.txt");
    dev.save("one");
    let mut changed = Vec::new();
    dev.poll(false, |build, watch| {
        changed.push(watch.changed().unwrap().clone());
        if build == 1 {
            fs::write(&passing, "").unwrap();
        }
    });
    assert_eq!(
        changed,
        [
            [dev.entry.clone()].into(),
            [dev.entry.clone(), passing.clone()].into()
        ]
    );
    assert_eq!(dev.shown, ["one"]);

    // The newer file can be gone before the next look.
    let newer = dev.entry.with_file_name("newer.txt");
    dev.save("two");
    let mut builds = 0;
    dev.watch.rebuild(false, |watch| {
        builds += 1;
        if builds == 1 {
            fs::write(&newer, "").unwrap();
            assert!(watch.superseded());
            fs::remove_file(&newer).unwrap();
        }
    });
    assert_eq!(builds, 2);
}

/// Seed: with the contents of recent files alone, the first build is not shown.
#[test]
fn seeded_writing_an_older_file_again_holds_nothing_back() {
    let mut dev = Loop::new();
    let generated = dev.entry.with_file_name("words.json");
    fs::write(&generated, "{}").unwrap();
    dev.poll(false, |_, _| {});
    dev.save("one");
    dev.poll(false, |build, watch| {
        if build == 1 {
            // The last write of every file is now longer ago than a step of the clock.
            watch.captured += TIME_STEP * 2;
            watch.remember();
            let copy = generated.with_file_name(".copy");
            fs::write(&copy, "{}").unwrap();
            fs::rename(copy, &generated).unwrap();
        }
    });
    assert_eq!(dev.shown, ["one"]);
    dev.save("two");
    dev.poll(false, |build, watch| {
        if build == 1 {
            watch.captured += TIME_STEP * 2;
            watch.remember();
            fs::write(&generated, "{ }").unwrap();
        }
    });
    assert_eq!((dev.built.len(), &dev.shown[..]), (2, &["two".into()][..]));
}

#[test]
fn an_equal_save_needs_no_build_even_after_the_clock_moves_on() {
    let mut dev = Loop::new();
    for settled in [false, true] {
        if settled {
            dev.watch.captured += 2 * TIME_STEP;
            dev.watch.remember();
        }
        let copy = dev.entry.with_file_name(".copy");
        fs::write(&copy, "start").unwrap();
        fs::rename(copy, &dev.entry).unwrap();
        dev.poll(false, |_, _| {});
        assert!(dev.built.is_empty());
    }
    dev.poll(true, |_, _| {});
    assert_eq!(dev.built, ["start"]);
}

#[test]
fn a_save_during_the_dependency_walk_builds_both_edits_once() {
    let mut dev = Loop::new();
    let data = dev.entry.with_file_name(".data");
    fs::write(&data, "one").unwrap();
    dev.watch.watch_data(|root| {
        let data = root.join(".data");
        if fs::read_to_string(&data).unwrap() == "two" {
            assert_eq!(
                fs::read_to_string(root.join("app.contract")).unwrap(),
                "start",
                "a second dependency walk after the save"
            );
            fs::write(root.join("app.contract"), "during the walk").unwrap();
        }
        Ok([data].into())
    });
    fs::write(&data, "two").unwrap();
    let mut changes = Vec::new();
    dev.poll(false, |_, watch| {
        changes.push(watch.changed().unwrap().clone())
    });
    assert_eq!(dev.built, ["during the walk"]);
    assert_eq!(changes, [[dev.entry, data].into()]);
}

/// Saving app.rs starts discovery. Replace or delete another input inside that walk.
fn during_discovery(name: &str, equal: bool, prepare: impl FnOnce(&Path, &Path)) {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().canonicalize().unwrap();
    let code = app.join("app.rs");
    let source = app.join(name);
    fs::write(&code, "one").unwrap();
    prepare(&source, &app.join(".pending"));
    let mut watch = InputWatch::new(&app);
    watch.watch_data(|app| {
        let save = app.join(".save");
        if let Ok(name) = fs::read_to_string(&save) {
            fs::remove_file(save).unwrap();
            let pending = app.join(".pending");
            if pending.exists() {
                fs::rename(pending, app.join(name)).unwrap();
            } else {
                fs::remove_file(app.join(name)).unwrap();
            }
        }
        Ok([app.join(".external")].into())
    });
    watch.scan_after_timestamp_margin();
    watch.remember();
    if source.metadata().unwrap().len() > SETTLED_SIZE {
        assert!(!watch.contents.contains_key(&source));
    }

    let copy = app.join(".copy");
    fs::write(&copy, if equal { "one" } else { "two" }).unwrap();
    fs::rename(copy, &code).unwrap();
    fs::write(app.join(".save"), name).unwrap();
    let mut builds = Vec::new();
    watch.rebuild(false, |watch| {
        builds.push(watch.changed().unwrap().clone());
        assert!(!watch.superseded());
    });
    let mut expected = BTreeSet::from([source]);
    if !equal {
        expected.insert(code);
    }
    assert_eq!(builds, [expected]);
    watch.rebuild(false, |_| panic!("the same edit built again"));
}

#[test]
fn a_large_save_during_discovery_survives_an_equal_save_or_a_shortcut() {
    let large = SETTLED_SIZE + 1;
    for (name, equal, size) in [
        (".external", true, large + 1),
        ("app.contract", true, large + 1),
        ("app.contract", false, large + 1),
        ("app.contract", true, FRESH_SIZE + 1),
        ("app.contract", false, FRESH_SIZE + 1),
    ] {
        during_discovery(name, equal, |path, replacement| {
            fs::File::create(path).unwrap().set_len(large).unwrap();
            fs::File::create(replacement)
                .unwrap()
                .set_len(size)
                .unwrap();
        });
    }
}

#[test]
fn a_deletion_during_discovery_builds_once() {
    for equal in [true, false] {
        during_discovery("app.contract", equal, |path, _| {
            fs::File::create(path)
                .unwrap()
                .set_len(FRESH_SIZE + 1)
                .unwrap();
        });
    }
}

#[cfg(unix)]
#[test]
fn a_link_change_during_discovery_builds_once_even_with_equal_text() {
    let link = |path: &Path, target: &str| {
        fs::write(path.with_file_name(target), "same").unwrap();
        std::os::unix::fs::symlink(target, path).unwrap();
    };
    during_discovery("app.contract", true, |path, replacement| {
        fs::write(path, "same").unwrap();
        link(replacement, ".target");
    });
    during_discovery("app.contract", true, |path, replacement| {
        link(path, ".target");
        fs::write(replacement, "same").unwrap();
    });
    during_discovery("app.contract", true, |path, replacement| {
        link(path, ".one");
        link(replacement, ".two");
    });
}

#[test]
fn a_settled_replacement_is_checked_before_the_digest_limit() {
    let mut dev = Loop::new();
    let file = fs::File::create(&dev.entry).unwrap();
    file.set_len(SETTLED_SIZE + 1).unwrap();
    dev.watch.scan_after_timestamp_margin();
    let mut edits = BTreeSet::new();
    dev.watch.refresh_contents(Some(&mut edits));
    assert_eq!(edits, [dev.entry].into());
}
