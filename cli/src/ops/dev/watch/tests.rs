use super::*;
use crate::ops::dev::server::DevServer;

#[test]
fn dev_watch_pauses_launches_but_allows_quit() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    let start = Instant::now();
    let mut missing = None;
    let mut next = |input: Input, seconds| {
        input.for_app(&app, &mut missing, start + Duration::from_secs(seconds))
    };
    for key in b"wmiIr" {
        assert_eq!(next(Input::Key(*key), 0), None);
    }
    assert_eq!(next(Input::Key(b'q'), 1), Some(Input::Key(b'q')));
}

#[test]
fn seeded_macos_dev_watch_tracks_only_reachable_package_inputs() {
    let root = tempfile::tempdir().unwrap();
    let app = root.path().join("apps/notes");
    let modules = root.path().join("node_modules");
    let package = modules.join("@shared/notes");
    fs::create_dir_all(&app).unwrap();
    fs::create_dir_all(&package).unwrap();
    fs::write(app.join("app.ts"), "export { answer } from './helper';").unwrap();
    let helper = app.join("helper.ts");
    fs::write(&helper, "export { answer } from '@shared/notes';").unwrap();
    let manifest = package.join("package.json");
    fs::write(&manifest, r#"{"main":"index.ts"}"#).unwrap();
    let entry = package.join("index.ts");
    fs::write(&entry, "export { answer } from './value';").unwrap();
    let value = package.join("value.ts");
    fs::write(&value, "export const answer = 1;").unwrap();
    for (host, watches) in [(None, false), (Some("macos"), true), (Some("ios"), true)] {
        fs::write(&value, "export const answer = 1;").unwrap();
        let mut inputs = InputWatch::new(&app);
        inputs.opens(host);
        fs::write(&value, "export const answer = 10;").unwrap();
        let mut built = false;
        inputs.rebuild(false, |_| built = true);
        assert_eq!(built, watches, "{host:?}");
    }
    fs::rename(app.join("app.ts"), app.join("watchos.ts")).unwrap();
    let mut watch = InputWatch::new(&app);
    watch.opens(Some("ios"));
    for next in [11, 123] {
        fs::write(&value, format!("export const answer = {next};")).unwrap();
        let mut rebuilt = false;
        watch.rebuild(false, |_| rebuilt = true);
        assert!(rebuilt, "watchos.ts dependency changed to {next}");
    }
    fs::rename(app.join("watchos.ts"), app.join("app.ts")).unwrap();
    let mut inputs = InputWatch::new(&app);
    inputs.watch_typescript();
    fs::write(package.join("unused.ts"), "unreachable").unwrap();
    fs::create_dir_all(modules.join("unrelated")).unwrap();
    fs::create_dir_all(app.join("node_modules/@shared/unrelated")).unwrap();
    inputs.rebuild(false, |_| panic!("unrelated dependency triggered a reload"));

    let mut builds = 0;
    fs::write(&value, "export const answer = 100;").unwrap();
    inputs.rebuild(false, |_| builds += 1);
    assert_eq!(builds, 1);
    fs::write(&manifest, r#"{"main":"next.ts"}"#).unwrap();
    inputs.rebuild(false, |_| builds += 1);
    assert_eq!(builds, 2);
    fs::write(&value, "retired").unwrap();
    inputs.rebuild(false, |_| panic!("retired transitive dependency"));
    let next = package.join("next.ts");
    fs::write(&next, "export const answer = 2;").unwrap();
    inputs.rebuild(false, |_| {
        builds += 1;
        if builds == 3 {
            fs::write(&next, "export const answer = 30;").unwrap();
        }
    });
    assert_eq!(builds, 4);
    fs::remove_file(&next).unwrap();
    inputs.rebuild(false, |_| builds += 1);
    assert_eq!(builds, 5);
    let local = app.join("node_modules/@shared/notes");
    fs::create_dir_all(&local).unwrap();
    fs::write(local.join("index.ts"), "export const answer = 6;").unwrap();
    inputs.rebuild(false, |_| builds += 1);
    assert_eq!(builds, 6);
    fs::write(&next, "export const answer = 60;").unwrap();
    inputs.rebuild(false, |_| panic!("shadowed hoisted dependency"));
    fs::remove_dir_all(&local).unwrap();
    inputs.rebuild(false, |_| builds += 1);
    assert_eq!(builds, 7);
    fs::write(&helper, "export const answer = 4;").unwrap();
    inputs.rebuild(false, |_| builds += 1);
    fs::write(&next, "export const answer = 500;").unwrap();
    inputs.rebuild(false, |_| panic!("dependency is no longer imported"));
}
#[test]
fn discovered_imports_follow_edits_refusals_and_removed_edges() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().canonicalize().unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"name":"Watcher","lang":"en","app":{"id":"org.example.watch","name":"Watcher"}}"#,
    )
    .unwrap();
    let entry = app.join("app.contract");
    let first = app.join(".parts/first.contract");
    let next = app.join(".parts/next.contract");
    fs::create_dir(first.parent().unwrap()).unwrap();
    let use_card = |file: &str| {
        format!("use {{ Card }} from \"./.parts/{file}.contract\"\ncomponent App:\n  view:\n    Card()\n")
    };
    let card = |text: &str| format!("component Card:\n  view:\n    text \"{text}\"\n");
    fs::write(&entry, use_card("first")).unwrap();
    #[cfg(target_os = "macos")]
    {
        let mut paths = Vec::new();
        let native = exact_macos::build::build_dev_generation_observing(
            &app,
            temp.path(),
            Some(1),
            Some(&mut paths),
        );
        assert!(
            native.is_err() && paths.contains(&first),
            "the native refusal must report the missing import"
        );
    }
    let mut inputs = InputWatch::new(&app);
    let mut server = DevServer::bind(app.clone(), Some(0), false, false).unwrap();
    let publish = |watch: &mut InputWatch, server: &mut DevServer| {
        let outcome = server.rebuild();
        // As if every input changed after the build began.
        watch.captured = SystemTime::UNIX_EPOCH;
        watch.observe(SourceTarget::Web, outcome.source_paths, outcome.passed);
        outcome.passed
    };
    let mut results = Vec::new();
    inputs.rebuild(true, |watch| results.push(publish(watch, &mut server)));
    assert_eq!(
        results,
        [false, false],
        "reconcile the newly discovered missing import once"
    );
    inputs.rebuild(false, |_| panic!("unchanged refusal rebuilt"));

    fs::write(&first, card("First")).unwrap();
    results.clear();
    inputs.rebuild(false, |watch| results.push(publish(watch, &mut server)));
    assert_eq!(
        results,
        [true],
        "creating the missing import repairs the preview"
    );
    let staged = first.with_file_name("replacement");
    fs::write(&staged, card("Other")).unwrap();
    crate::ops::dev::dev_tests::replace_preserving_time(&staged, &first);
    results.clear();
    inputs.rebuild(false, |watch| results.push(publish(watch, &mut server)));
    assert_eq!(
        results,
        [true],
        "a replacement can keep the size and write time"
    );
    let (_, _, html) = crate::ops::dev::dev_tests::http_get(server.port(), "/");
    assert!(html.contains("Other"));

    fs::remove_file(&first).unwrap();
    results.clear();
    inputs.rebuild(false, |watch| results.push(publish(watch, &mut server)));
    assert_eq!(results, [false]);

    fs::write(&next, card("Discovered")).unwrap();
    fs::write(&entry, use_card("next")).unwrap();
    results.clear();
    inputs.rebuild(false, |watch| {
        results.push(publish(watch, &mut server));
        if results.len() == 1 {
            fs::write(&next, card("Saved during discovery")).unwrap();
        }
    });
    assert_eq!(
        results,
        [true, true],
        "reconcile a save before the new import was watched"
    );
    let (status, _, html) = crate::ops::dev::dev_tests::http_get(server.port(), "/");
    assert_eq!(status, 200);
    assert!(html.contains("Saved during discovery"));

    fs::write(&first, card("Retired")).unwrap();
    inputs.rebuild(false, |_| panic!("removed dependency rebuilt"));
    fs::write(&entry, "component App:\n  view:\n    text \"Standalone\"\n").unwrap();
    results.clear();
    inputs.rebuild(false, |watch| results.push(publish(watch, &mut server)));
    assert_eq!(
        results,
        [true],
        "retiring the final imported edge needs no follow-up"
    );
    fs::remove_file(&next).unwrap();
    inputs.rebuild(false, |_| panic!("retired import removal rebuilt"));
}
#[test]
fn unavailable_inputs_remain_watched_until_each_target_retires_them() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let hidden = root.join(".shared.contract");
    let mut inputs = InputWatch::new(&root);
    inputs.observe(SourceTarget::Web, vec![hidden.clone()], false);
    inputs.observe(SourceTarget::Macos, vec![hidden.clone()], true);
    inputs.rebuild(false, |_| {});
    inputs.observe(SourceTarget::Web, Vec::new(), false);
    inputs.observe(SourceTarget::Macos, Vec::new(), true);
    fs::write(&hidden, "repaired").unwrap();
    let mut builds = 0;
    inputs.rebuild(false, |_| builds += 1);
    assert_eq!(builds, 1);
    inputs.observe(SourceTarget::Web, Vec::new(), true);
    fs::remove_file(hidden).unwrap();
    inputs.rebuild(false, |_| panic!("both targets retired this path"));
}

#[cfg(unix)]
#[test]
fn new_imports_on_both_targets_respect_the_timestamp_margin() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().canonicalize().unwrap();
    let native = app.join(".native");
    let web = app.join(".web");
    fs::write(&web, "web").unwrap();
    fs::hard_link(&web, &native).unwrap();
    let cutoff = changed(&web.metadata().unwrap()).unwrap() + Duration::from_secs(2);
    for (start, expected) in [(cutoff, 1), (cutoff + Duration::from_nanos(1), 0)] {
        let mut watch = InputWatch::new(&app);
        watch.captured = start;
        watch.observe(SourceTarget::Web, vec![web.clone()], true);
        watch.observe(SourceTarget::Macos, vec![native.clone(), web.clone()], true);
        let mut follow_ups = 0;
        watch.rebuild(false, |_| follow_ups += 1);
        assert_eq!(follow_ups, expected);
    }
}

#[cfg(unix)]
#[test]
fn every_file_of_a_linked_module_is_watched() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let module = root.join("shared/meter");
    fs::create_dir_all(module.join("web")).unwrap();
    fs::write(module.join("module.contract"), "module:\n").unwrap();
    fs::write(root.join("package.json"), r#"{"workspaces":["app"]}"#).unwrap();
    fs::create_dir_all(root.join("app/modules")).unwrap();
    std::os::unix::fs::symlink(&module, root.join("app/modules/meter")).unwrap();
    // The names of other links say nothing about a module.
    std::os::unix::fs::symlink(&root, root.join("app/modules/all")).unwrap();
    let mut watch = InputWatch::new(&root.join("app"));
    watch.rebuild(false, |_| panic!("nothing changed"));
    let mut builds = 0;
    fs::write(root.join("shared/notes.txt"), "").unwrap();
    watch.rebuild(false, |_| builds += 1);
    assert_eq!(builds, 0);
    fs::write(module.join("web/helper.mjs"), "").unwrap();
    assert!(files(&root.join("app")).contains(&root.join("app/modules/meter/web/helper.mjs")));
    watch.rebuild(false, |_| builds += 1);
    assert_eq!(builds, 1);
}

#[cfg(unix)]
#[test]
fn a_new_input_that_changed_during_the_build_needs_another() {
    use std::{os::unix::fs::symlink, time::Instant};
    type Change = fn(&Path) -> std::io::Result<()>;
    const SWAP: &str = "a replacement workspace";
    let cases: [(&str, usize, Change); 10] = [
        ("nothing", 1, |_| Ok(())),
        ("a file outside the package", 1, |root| {
            fs::write(root.join("notes.txt"), "")
        }),
        ("a saved file", 2, |root| {
            fs::write(root.join("packages/card/card.contract"), "two")
        }),
        ("an older file in its place", 2, |root| {
            let card = root.join("packages/card/card.contract");
            fs::rename(root.join("packages/older"), card)
        }),
        ("a new file", 2, |root| {
            fs::write(root.join("packages/card/card.forma"), "")
        }),
        ("a removed file", 2, |root| {
            fs::remove_file(root.join("packages/card/card.contract"))
        }),
        ("a link to another folder", 2, |root| {
            symlink("../packages/other", root.join("next"))?;
            fs::rename(root.join("next"), root.join("node_modules/card"))
        }),
        ("a link behind the first one", 2, |root| {
            symlink("../packages/other", root.join("next"))?;
            fs::rename(root.join("next"), root.join("links/card"))
        }),
        ("an older folder above the package", 2, |root| {
            fs::rename(root.join("packages"), root.join("last"))?;
            fs::rename(root.join("before"), root.join("packages"))
        }),
        (SWAP, 2, |root| {
            fs::rename(root, root.with_file_name("previous"))?;
            fs::rename(root.with_file_name("replacement"), root)
        }),
    ];
    let temp = tempfile::tempdir().unwrap();
    let temp = temp.path().canonicalize().unwrap();
    for (name, ..) in cases {
        let root = temp.join(name);
        for folder in ["app", "links", "node_modules", "packages/other"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        fs::write(root.join("packages/older"), "one").unwrap();
        fs::write(root.join("packages/other/card.contract"), "one").unwrap();
        for folder in ["packages/card", "before/card"] {
            fs::create_dir_all(root.join(folder)).unwrap();
            fs::write(root.join(folder).join("card.contract"), "one").unwrap();
        }
        symlink("../packages/card", root.join("links/card")).unwrap();
        symlink("../links/card", root.join("node_modules/card")).unwrap();
    }
    // Keep the visible app file identical across the swap. Only the package differs.
    let entry = temp.join(SWAP).join("app/app.contract");
    fs::write(&entry, "use Card from \"card\"").unwrap();
    let replacement = temp.join("replacement");
    fs::create_dir_all(replacement.join("app")).unwrap();
    fs::hard_link(entry, replacement.join("app/app.contract")).unwrap();
    fs::create_dir_all(replacement.join("node_modules/card")).unwrap();
    fs::write(replacement.join("node_modules/card/card.contract"), "two").unwrap();
    // The builds begin once the clock of the file system has moved on.
    let start = SystemTime::now();
    let (clock, limit) = (temp.join("clock"), Instant::now() + Duration::from_secs(20));
    loop {
        fs::write(&clock, "").unwrap();
        if changed(&clock.metadata().unwrap()) > Some(start) {
            break;
        }
        assert!(Instant::now() < limit, "the file system's clock stands");
        std::thread::sleep(Duration::from_millis(50));
    }
    for (name, expected, change) in cases {
        let root = temp.join(name);
        let card = root.join("node_modules/card");
        let paths = ["card.contract", "card.forma"].map(|file| card.join(file));
        let mut watch = InputWatch::new(&root.join("app"));
        let mut builds = 0;
        watch.rebuild(true, |watch| {
            builds += 1;
            if builds == 1 {
                change(&root).unwrap();
                watch.captured = start + TIME_STEP;
            }
            watch.observe(SourceTarget::Web, paths.to_vec(), true);
        });
        assert_eq!(builds, expected, "{name}");
        fs::write(card.join("card.forma"), "later").unwrap();
        watch.rebuild(false, |_| builds += 1);
        assert_eq!(builds, expected + 1, "{name}, then a new file");
    }
}

/// An app beside a data crate whose files the watch follows.
#[cfg(unix)]
fn beside_a_crate() -> (tempfile::TempDir, PathBuf, InputWatch) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let source = root.join("crate");
    fs::create_dir_all(root.join("app")).unwrap();
    fs::create_dir(&source).unwrap();
    fs::write(source.join("lib.rs"), "mod tides;").unwrap();
    fs::write(source.join("tides.rs"), "").unwrap();
    std::os::unix::fs::symlink("missing.rs", source.join("a.rs")).unwrap();
    let mut watch = InputWatch::new(&root.join("app"));
    watch.watch_data(|app| Ok([app.with_file_name("crate")].into()));
    (temp, source, watch)
}

#[cfg(unix)]
#[test]
fn a_file_of_a_crate_deleted_during_the_build_needs_another() {
    let (_temp, source, mut watch) = beside_a_crate();
    let recorded = source.with_file_name("depth.txt");
    fs::write(&recorded, "10").unwrap();
    let mut builds = 0;
    watch.rebuild(true, |watch| {
        builds += 1;
        if builds == 1 {
            fs::remove_file(source.join("tides.rs")).unwrap();
        }
        // As if every input was old when the build began.
        watch.captured = SystemTime::now() + 2 * TIME_STEP;
        watch.built([recorded.clone()].into());
    });
    assert_eq!(builds, 2);

    // A build that no longer reads a file outside the crate retires it.
    watch.rebuild(true, |watch| {
        builds += 1;
        fs::remove_file(&recorded).unwrap();
        watch.built(BTreeSet::new());
    });
    assert_eq!(builds, 3);
}

#[cfg(unix)]
#[test]
fn a_broken_link_in_a_crate_hides_no_file() {
    let (_temp, source, mut watch) = beside_a_crate();
    watch.rebuild(false, |_| panic!("nothing changed"));
    let mut builds = 0;
    for file in ["lib.rs", "missing.rs"] {
        fs::write(source.join(file), "// saved").unwrap();
        watch.rebuild(false, |_| builds += 1);
    }
    fs::remove_file(source.join("missing.rs")).unwrap();
    watch.rebuild(false, |_| builds += 1);
    fs::remove_file(source.join("a.rs")).unwrap();
    watch.rebuild(false, |_| builds += 1);
    assert_eq!(builds, 4);
}

#[test]
fn a_log_in_the_apps_folder_starts_no_build() {
    let app = tempfile::tempdir().unwrap();
    let mut inputs = InputWatch::new(app.path());
    fs::write(app.path().join("server.log"), "GET /").unwrap();
    inputs.rebuild(false, |_| panic!("a log started a build"));
    fs::write(app.path().join("words.json"), "[]").unwrap();
    let mut builds = 0;
    inputs.rebuild(false, |_| builds += 1);
    assert_eq!(builds, 1);
}

#[test]
fn contents_are_compared_only_until_the_clock_has_moved_on() {
    let app = tempfile::tempdir().unwrap();
    let words = app.path().join("words.json");
    fs::write(&words, "[]").unwrap();
    let mut inputs = InputWatch::new(app.path());
    inputs.rebuild(false, |_| panic!("nothing changed"));
    assert_eq!(inputs.fresh.files.len(), 1);
    inputs.fresh.since -= 2 * TIME_STEP;
    inputs.rebuild(false, |_| panic!("nothing changed"));
    assert!(inputs.fresh.files.is_empty());
}

#[test]
fn dev_watch_keeps_the_stamp_of_a_save_during_a_scan() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().canonicalize().unwrap().join("app.ts");
    fs::write(&source, "old").unwrap();
    let mut inputs = InputWatch::new(dir.path());
    inputs.capture();

    // The last walk still describes the old file when the contents check sees the save.
    fs::write(&source, "changed").unwrap();
    assert!(!inputs.confirm_unchanged());
    assert_eq!(inputs.scratch.files[0].1, probe(&source).unwrap());
}

#[test]
fn a_large_file_is_known_by_its_stamp_alone() {
    let app = tempfile::tempdir().unwrap();
    let words = app.path().canonicalize().unwrap().join("words.json");
    fs::write(&words, "[]").unwrap();
    let film = fs::File::create(app.path().join("film.mp4")).unwrap();
    film.set_len(FRESH_SIZE + 1).unwrap();
    let mut inputs = InputWatch::new(app.path());
    let compared: Vec<_> = inputs.fresh.files.iter().map(|(path, _)| path).collect();
    assert_eq!(compared, [&words]);
    film.set_len(FRESH_SIZE + 2).unwrap();
    let mut builds = 0;
    inputs.rebuild(false, |_| builds += 1);
    assert_eq!(builds, 1);
}

#[test]
fn a_dependency_added_after_an_idle_poll_keeps_its_contents_for_one_clock_step() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    fs::create_dir(&app).unwrap();
    let input = temp.path().join("color.rs");
    fs::write(&input, "red").unwrap();
    let time = input.metadata().unwrap().modified().unwrap();
    let mut watch = InputWatch::new(&app);
    watch.captured -= TIME_STEP * 2;
    watch.watch_data(|app| Ok([app.with_file_name("color.rs")].into()));
    watch.rebuild(false, |_| panic!("unchanged"));
    fs::write(&input, "tan").unwrap();
    fs::File::options()
        .write(true)
        .open(input)
        .unwrap()
        .set_modified(time)
        .unwrap();
    let mut builds = 0;
    watch.rebuild(false, |_| builds += 1);
    assert_eq!(builds, 1);
}

#[cfg(target_os = "macos")]
#[test]
fn dev_watch_wakes_for_a_save_among_two_thousand_files() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().canonicalize().unwrap();
    fs::write(app.join("app.json"), r#"{"modules":["app-sources"]}"#).unwrap();
    fs::write(
        app.join("app.contract"),
        "component App:\n  resource title = load() as shape string\n  view:\n    text title\n",
    )
    .unwrap();
    fs::write(
        app.join("app.ts"),
        "import {value} from './src/m0'; export function load() { return value; }",
    )
    .unwrap();
    fs::create_dir(app.join("src")).unwrap();
    for i in 0..1997 {
        fs::write(
            app.join(format!("src/m{i}.ts")),
            "export const value = 'old'",
        )
        .unwrap();
    }
    let mut inputs = InputWatch::new(&app);
    let wait = input(&app, false, None);
    let interval = super::super::poll_interval(true, false, Duration::from_millis(2));
    let source = app.join("src/m0.ts");
    let start = Instant::now();
    fs::write(&source, "export const value = 'changed'").unwrap();
    let wake = wait(interval);
    let waited = start.elapsed();
    assert!(wake.scan_due(start, interval));
    let mut builds = Vec::new();
    inputs.rebuild(false, |inputs| {
        builds.push(start.elapsed());
        assert_eq!(inputs.changed().unwrap(), &[source.clone()].into());
    });
    eprintln!("2,000 files, {wake:?} after {waited:?}, save to build {builds:?}");
    assert_eq!(builds.len(), 1);
    // A busy system can deliver the event after the timer has already started the build.
    if wake == Input::Timeout {
        assert_eq!(wait(Duration::from_secs(45)), Input::Saved);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn dev_watch_builds_without_a_stream() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().canonicalize().unwrap().join("app");
    // The root is absent when the watcher tries to open its stream.
    let wait = input(&app, false, None);
    fs::create_dir_all(app.join("src")).unwrap();
    fs::write(app.join("src/old.ts"), "old").unwrap();
    let mut inputs = InputWatch::new(&app);
    let interval = super::super::poll_interval(true, false, Duration::ZERO);
    let last = Instant::now();
    fs::rename(app.join("src"), app.join("lib")).unwrap();
    let wake = wait(interval);
    assert_eq!(wake, Input::Timeout);
    assert!(wake.scan_due(last, interval));
    let mut builds = 0;
    inputs.rebuild(false, |_| builds += 1);
    assert_eq!(builds, 1);
}

#[cfg(target_os = "macos")]
#[test]
fn dev_watch_wakes_for_a_replacement_in_a_renamed_folder() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::create_dir(app.join("src")).unwrap();
    fs::write(app.join("src/item.ts"), "old").unwrap();
    let mut inputs = InputWatch::new(app);
    let wait = idle(app);
    let mut builds = 0;
    fs::rename(app.join("src"), app.join("lib")).unwrap();
    assert!(wait(Duration::from_secs(45)));
    inputs.rebuild(false, |_| builds += 1);
    assert_eq!(builds, 1);
    let source = app.join("lib/item.ts");
    let staged = app.join(".saving");
    let time = source.metadata().unwrap().modified().unwrap();
    fs::write(&staged, "new").unwrap();
    fs::File::open(&staged).unwrap().set_modified(time).unwrap();
    fs::rename(staged, source).unwrap();
    assert!(wait(Duration::from_secs(45)));
    inputs.rebuild(false, |_| builds += 1);
    assert_eq!(builds, 2);
}

#[cfg(target_os = "linux")]
#[test]
fn dev_watch_wakes_for_atomic_and_in_place_saves() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("app.contract");
    let staged = dir.path().join(".tmp");
    fs::write(&staged, "new").unwrap();
    let wait = idle(dir.path());
    let log = dir.path().join("activity.log");
    fs::write(&log, "ignored").unwrap();
    assert!(!wait(Duration::ZERO));
    fs::write(&log, "before a save").unwrap();
    fs::write(&source, "old").unwrap();
    assert!(wait(Duration::ZERO));
    fs::rename(staged, &source).unwrap();
    assert!(wait(Duration::ZERO));
    let backup = dir.path().join("app.contract~");
    fs::rename(&source, &backup).unwrap();
    assert!(!wait(Duration::ZERO), "the source is away during the save");
    fs::write(&source, "newer").unwrap();
    assert!(wait(Duration::ZERO));
    fs::remove_file(backup).unwrap();
    assert!(!wait(Duration::ZERO));
}

#[cfg(target_os = "linux")]
#[test]
fn dev_watch_wakes_for_a_save_in_any_folder_of_sources() {
    let dir = tempfile::tempdir().unwrap();
    let write = |path: &str| fs::write(dir.path().join(path), "new").unwrap();
    for folder in ["src/view", "node_modules/pkg", ".exact/dev-web"] {
        fs::create_dir_all(dir.path().join(folder)).unwrap();
    }
    let wait = idle(dir.path());
    write("src/view/row.ts");
    assert!(wait(Duration::ZERO));
    for path in ["node_modules/pkg/index.ts", ".exact/dev-web/index.html"] {
        write(path);
    }
    assert!(!wait(Duration::ZERO), "no source changed");
    // A new folder can have files before it is watched.
    fs::create_dir_all(dir.path().join("lib/deep")).unwrap();
    assert!(wait(Duration::ZERO));
    while wait(Duration::ZERO) {}
    write("lib/deep/new.ts");
    assert!(wait(Duration::ZERO));
    // A save and a new folder can arrive together.
    write("src/view/row.ts");
    fs::create_dir(dir.path().join("late")).unwrap();
    while wait(Duration::ZERO) {}
    write("late/new.ts");
    assert!(wait(Duration::ZERO));
}

#[cfg(unix)]
#[test]
fn dev_watch_notices_a_link_where_a_build_found_no_file() {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().canonicalize().unwrap().join("app");
    let shared = temp.path().join("shared");
    for folder in [&app, &shared] {
        fs::create_dir(folder).unwrap();
    }
    fs::write(shared.join("word.ts"), "one").unwrap();
    let lookups = || ["word.ts", "lib/word.ts"].map(|path| app.join(path));
    let mut inputs = InputWatch::new(&app);
    let mut builds = |manual| {
        let mut builds = 0;
        inputs.rebuild(manual, |inputs| {
            builds += 1;
            inputs.observe(SourceTarget::Web, lookups().to_vec(), true);
        });
        builds
    };
    assert_eq!(builds(true), 1);
    for (to, link) in [("../shared/word.ts", "word.ts"), ("../shared", "lib")] {
        symlink(to, app.join(link)).unwrap();
        // A link that is this new can cost a second build.
        assert_ne!(builds(false), 0, "{link}");
        assert_eq!(builds(false), 0, "{link}");
    }
    fs::write(shared.join("word.ts"), "three").unwrap();
    assert_ne!(builds(false), 0, "the file behind the links");
}

#[test]
fn the_walk_covers_only_what_it_would_report() {
    let temp = tempfile::tempdir().unwrap();
    let temp = temp.path().canonicalize().unwrap();
    let app = temp.join("app");
    for folder in ["app/src", "app/node_modules", "app/data", "shared"] {
        fs::create_dir_all(temp.join(folder)).unwrap();
    }
    for file in ["src/row.ts", "src/file"] {
        fs::write(app.join(file), "").unwrap();
    }
    let covered = [
        "src/row.ts",
        "src/row.js",
        "new/index.ts",
        "app.d.ts",
        "v1.0",
        "v1.0/index.ts",
    ];
    let mut missed = vec![
        "src/row",
        "src/.hidden.ts",
        "node_modules/pkg/index.ts",
        "data/words.json",
        "src/file/index.ts",
        "../shared/row.ts",
    ];
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink("../shared", app.join("linked")).unwrap();
        symlink("row.ts", app.join("src/alias.ts")).unwrap();
        missed.extend(["linked/row.ts", "src/alias.ts"]);
    }
    let paths = covered.iter().chain(&missed).map(|path| app.join(path));
    let missed: Vec<_> = missed.iter().map(|path| app.join(path)).collect();
    assert_eq!(unwalked(&app, Some(&app.join("data")), paths), missed);
}

#[test]
fn dev_watch_finds_walked_inputs_without_extensions() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().canonicalize().unwrap();
    fs::create_dir(app.join("src")).unwrap();
    let files = [app.join("src/file"), app.join("src-file")];
    for path in &files {
        fs::write(path, "value").unwrap();
    }
    let mut inputs = InputWatch::new(&app);
    inputs.observe(SourceTarget::Web, files.to_vec(), true);
    assert!(inputs.readers.is_empty());
}

#[test]
fn a_build_learns_which_inputs_changed() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path().canonicalize().unwrap();
    let app = root.join("app");
    fs::create_dir_all(&app).unwrap();
    let (code, shared, env) = (app.join("app.rs"), root.join("shared.rs"), app.join(".env"));
    for file in [&code, &shared, &env] {
        fs::write(file, "one").unwrap();
    }
    let mut watch = InputWatch::new(&app);
    let outside = vec![shared.clone(), env.clone()];
    // A build follows for the new inputs, because they were written so recently.
    let mut builds = Vec::new();
    watch.rebuild(true, |watch| {
        builds.push(watch.changed().cloned());
        watch.observe(SourceTarget::Ios, outside.clone(), true);
    });
    assert_eq!(builds[0], None);
    for files in [vec![&code], vec![&shared], vec![&env, &code]] {
        for file in &files {
            let text = fs::read_to_string(file).unwrap() + "more";
            fs::write(file, text).unwrap();
        }
        let mut seen = None;
        watch.rebuild(false, |watch| seen = watch.changed().cloned());
        assert_eq!(seen, Some(files.into_iter().cloned().collect()));
    }
    // The same length in the same step of the clock.
    let time = fs::metadata(&code).unwrap().modified().unwrap();
    let text = fs::read_to_string(&code).unwrap().replace('m', "n");
    fs::write(&code, text).unwrap();
    let file = fs::File::options().write(true).open(&code).unwrap();
    file.set_modified(time).unwrap();
    let mut seen = None;
    watch.rebuild(false, |watch| seen = watch.changed().cloned());
    assert_eq!(seen, Some(BTreeSet::from([code])));
}

#[cfg(unix)]
#[test]
fn dev_watch_leaves_out_a_cost_file_in_a_linked_module() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let (app, shared) = (root.join("app"), root.join("shared"));
    fs::create_dir_all(app.join("modules")).unwrap();
    fs::create_dir(&shared).unwrap();
    std::os::unix::fs::symlink(&shared, app.join("modules/shared")).unwrap();
    for file in ["app/costs.jsonl", "shared/costs.jsonl", "shared/main.ts"] {
        fs::write(root.join(file), "{}").unwrap();
    }
    let mut entries = Vec::new();
    walk(&app, &mut entries, None);
    walk(&app.join("modules/shared"), &mut entries, None);
    drop_output(&mut entries, &shared.join("costs.jsonl"));
    let kept: BTreeSet<_> = entries.into_iter().map(|(path, _)| path).collect();
    assert!(!kept.contains(&app.join("modules/shared/costs.jsonl")));
    // The same name elsewhere is an input.
    assert!(kept.contains(&app.join("costs.jsonl")));
    assert!(kept.contains(&app.join("modules/shared/main.ts")));
}

#[test]
fn dev_watch_matches_the_report_by_directory_and_file_name() {
    let report = CostWatch::new("app/costs.jsonl".into());
    report.watch(Path::new("app"), 7);
    report.watch(Path::new("app/src"), 8);
    assert!(report.matches(7, "costs.jsonl"));
    assert!(!report.matches(7, "app.contract"));
    assert!(!report.matches(8, "costs.jsonl"));
    report.watch(Path::new("app"), 9);
    assert!(!report.matches(7, "costs.jsonl"));
    assert!(report.matches(9, "costs.jsonl"));
}
