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
    assert_eq!(dev.built, ["six", "six"]);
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
    assert_eq!(dev.shown, ["one", "one"]);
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
