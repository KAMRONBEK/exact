use super::*;
use crate::{sha256_hex, ProcessOutput};
use std::cell::Cell;
use std::os::unix::process::ExitStatusExt;
use std::time::Duration;

/// A later time, at which a file that a test has just written counts as settled.
fn later() -> SystemTime {
    SystemTime::now() + Duration::from_secs(60)
}

/// Identify `binary`, whose version is its contents, and count the starts.
fn identified(name: &str, binary: &Path, cache: &Cache, now: SystemTime) -> (ToolDigest, usize) {
    let starts = Cell::new(0);
    let output = |command: &mut Command| {
        starts.set(starts.get() + 1);
        Ok(ProcessOutput {
            status: std::process::ExitStatus::from_raw(0),
            stdout: fs::read(command.get_program())?,
            stderr: Vec::new(),
        })
    };
    let found = identify(name, binary, Some(cache), now, &output).unwrap();
    (found, starts.get())
}

#[test]
fn a_tool_is_asked_again_only_after_its_file_changed() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::new(dir.path().join("cache"), 1 << 20);
    let tool = dir.path().join("tsc");
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    let write = |path: &Path, text: &str| {
        fs::write(path, text).unwrap();
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_modified(old).unwrap();
    };
    let check = |text: &str, starts: usize| {
        let (found, started) = identified("tsc", &tool, &cache, later());
        assert_eq!(found.version, text);
        assert_eq!(found.sha256, sha256_hex(text.as_bytes()));
        assert_eq!(started, starts, "{text}");
    };
    write(&tool, "7.0.1");
    check("7.0.1", 1);
    check("7.0.1", 0);

    // In place, with the size and the write time it had. The clock of a file system moves in
    // steps, so one write can come too soon.
    let stamp = || exact_filesystem::Stamp::settled(&tool, later()).unwrap();
    let before = stamp();
    let moved = (0..10_000).any(|_| {
        write(&tool, "7.0.2");
        stamp() != before
    });
    assert!(moved);
    check("7.0.2", 1);
    check("7.0.2", 0);

    // Another file under the same name.
    let other = dir.path().join("other");
    write(&other, "7.0.3");
    fs::rename(&other, &tool).unwrap();
    check("7.0.3", 1);
    check("7.0.3", 0);

    fs::write(dir.path().join("cache/files.json"), "{").unwrap();
    check("7.0.3", 1);
}

#[test]
fn a_tool_written_a_moment_ago_is_read_each_time() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::new(dir.path().join("cache"), 1 << 20);
    let tool = dir.path().join("tsc");
    fs::write(&tool, "7.0.1").unwrap();
    for _ in 0..2 {
        assert_eq!(identified("tsc", &tool, &cache, SystemTime::now()).1, 1);
    }
}

#[test]
fn a_launcher_is_asked_for_its_version_each_time() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::new(dir.path().join("cache"), 1 << 20);
    for (name, file, text) in [
        ("bun", "bun", "1.4.5"),
        ("tsc", "tsc", "#!/bin/sh"),
        ("tsc", "tsc.CMD", "@node tsc.js"),
    ] {
        let tool = dir.path().join(file);
        fs::write(&tool, text).unwrap();
        for _ in 0..2 {
            assert_eq!(identified(name, &tool, &cache, later()).1, 1, "{file}");
        }
    }
}

#[test]
fn a_release_has_no_record() {
    assert!(record(BuildMode::Release).is_none());
    let development = record(BuildMode::Development {
        skip_typecheck: false,
    });
    assert_eq!(development.is_some(), Cache::local().is_some());
}

/// The record answers for a file that did not change, so an answer put there shows who takes it.
#[test]
fn only_a_build_with_a_record_takes_a_digest_from_it() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::new(dir.path().join("cache"), 1 << 20);
    let tool = dir.path().join("tsc");
    fs::write(&tool, "7.0.2").unwrap();
    let recorded = || Ok::<_, io::Error>("recorded".to_owned());
    cache.fact(&tool, "sha256", later(), recorded).unwrap();
    assert_eq!(sha256(&tool, Some(&cache), later()).unwrap(), "recorded");
    let found = identified("tsc", &tool, &cache, later()).0;
    assert_eq!(found.sha256, "recorded");
    let read = sha256_hex(b"7.0.2");
    assert_eq!(sha256(&tool, None, later()).unwrap(), read);
}
