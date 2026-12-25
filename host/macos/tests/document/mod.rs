//! A Swift writer saves a package from an Exact window (LLP 1115.002).
use super::*;
use std::os::unix::fs::MetadataExt;

/// Run one set of steps from `modules/check` and return the text and the identity of the audio
/// in the package `name`.
fn run(executable: &Path, home: &Path, steps: &str, name: &str) -> (String, u64) {
    let lesson = home.join(name);
    let mut cmd = Command::new(executable);
    cmd.env("CFFIXED_USER_HOME", home)
        .env("LESSON_CHECK", steps)
        .env("LESSON_NEXT", home.join("Next.lesson"));
    if lesson.exists() {
        cmd.env("LESSON", &lesson);
    }
    let status = run_probe_command(executable, &mut cmd);
    assert!(status.success(), "{steps}: {status}");
    (
        fs::read_to_string(lesson.join("text.txt")).unwrap(),
        fs::metadata(lesson.join("media/audio.m4a")).unwrap().ino(),
    )
}

#[test]
#[ignore = "opens AppKit windows, types in them and saves packages"]
fn seeded_swift_document_keeps_every_edit() {
    let source = workspace_root().join("host/macos/tests/document");
    for worker in [false, true] {
        let name = if worker { "worker" } else { "main" };
        let out = workspace_root().join("target/macos-document").join(name);
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        copy_dir(&source, &app);
        if worker {
            let file = app.join("app.contract");
            let text = fs::read_to_string(&file).unwrap()
                + "      list virtualized=true width=\"20rem\" height=\"10rem\":\n        for i in range(80) key=i:\n          row height=40:\n            text `Row ${i}`\n";
            fs::write(file, text).unwrap();
        }
        let executable = build_app(&app, &release_in(out)).unwrap().executable;
        let home = temp.path().join("home");
        fs::create_dir(&home).unwrap();
        let (mut before, audio) = run(&executable, &home, "save", "One.lesson");
        assert_eq!(before, "ABCDEFGHI", "{name}");
        let one = home.join("One.lesson");
        copy_dir(&one, &home.join("Next.lesson"));
        fs::write(home.join("Next.lesson/text.txt"), "Next").unwrap();
        // Close and Quit follow a keystroke that Swift has not seen yet.
        for (steps, key) in [("close", "X"), ("quit", "Y")] {
            let (text, same) = run(&executable, &home, steps, "One.lesson");
            assert!(
                text.len() == before.len() + 1 && text.contains(key),
                "{name} {steps}: {text}"
            );
            assert_eq!(same, audio, "{name} {steps} rewrote the audio");
            before = text;
        }
        // Save and Save As join the app's own File command although the app was not active.
        run(&executable, &home, "away", "One.lesson");
        // The window stays open for the second lesson, and the edit goes there.
        run(&executable, &home, "replace", "One.lesson");
        let next = fs::read_to_string(home.join("Next.lesson/text.txt")).unwrap();
        assert!(next.len() == 5 && next.contains('X'), "{name}: {next}");
        // An untitled lesson that is not saved leaves no file.
        let mut untitled = Command::new(&executable);
        untitled
            .env("CFFIXED_USER_HOME", &home)
            .env("LESSON_CHECK", "untitled");
        assert!(run_probe_command(&executable, &mut untitled).success());
        assert_eq!(fs::read_to_string(one.join("text.txt")).unwrap(), before);

        let links = home.join("Links.lesson");
        copy_dir(&one, &links);
        for (link, target) in [
            ("in.txt", links.join("text.txt")),
            ("out.txt", one.join("text.txt")),
            ("out", one.clone()),
        ] {
            std::os::unix::fs::symlink(target, links.join(link)).unwrap();
        }
        run(&executable, &home, "keep", "Links.lesson");
        let kept = links.join("in.txt");
        assert!(fs::symlink_metadata(&kept).unwrap().is_file());
        assert_eq!(fs::read_to_string(kept).unwrap(), before);
    }
}

#[test]
#[ignore = "builds a small app with a document in development and release, with and without a field"]
fn seeded_document_app_builds_with_and_without_a_field() {
    let source = workspace_root().join("host/macos/tests/document");
    let out = workspace_root().join("target/macos-document");
    let mut failed = Vec::new();
    for release in [false, true] {
        for field in [false, true] {
            let temp = tempfile::tempdir().unwrap();
            let app = temp.path().join("app");
            copy_dir(&source, &app);
            // The launch part of the check would stop a development build from reusing its host.
            fs::remove_dir_all(app.join("modules/check")).unwrap();
            for (file, line, keep) in [
                ("app.json", "\"launch\"", false),
                ("app.contract", "      textarea", field),
            ] {
                let text = fs::read_to_string(app.join(file)).unwrap();
                assert!(text.contains(line));
                let lines = text
                    .lines()
                    .filter(|l| keep || !l.trim_start().starts_with(line.trim()));
                fs::write(app.join(file), lines.collect::<Vec<_>>().join("\n") + "\n").unwrap();
            }
            let options = MacosBuildOptions {
                release,
                ..release_in(out.join(format!("{release}-{field}")))
            };
            if let Err(error) = build_app(&app, &options) {
                failed.push(format!("release={release} field={field}: {error:?}"));
            }
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let to = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy_dir(&path, &to);
        } else {
            fs::copy(&path, to).unwrap();
        }
    }
}
