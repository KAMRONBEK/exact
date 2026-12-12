use super::*;
use crate::stdlib::fs::run;
use std::path::PathBuf;

struct Fixture {
    path: PathBuf,
    dirs: AppDirectories,
}
impl Fixture {
    fn new() -> Self {
        let id = crate::stdlib::crypto::random_uuid().unwrap();
        let path = std::env::temp_dir().join(format!("ibex-app-fs-{id}"));
        for root in ["data", "cache", "tmp"] {
            std::fs::create_dir_all(path.join(root)).unwrap();
        }
        let dirs =
            AppDirectories::new(path.join("data"), path.join("cache"), path.join("tmp")).unwrap();
        Self { path, dirs }
    }
    fn call(
        &self,
        op: FsOp,
        path: &str,
        destination: Option<&str>,
        data: Option<&[u8]>,
    ) -> Result<FsResult, HostError> {
        run(
            &GrantSet::parse("fs.read app:/\nfs.write app:/").unwrap(),
            Some(&self.dirs),
            op,
            path,
            destination,
            data,
        )
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[test]
fn app_roots_are_explicit_and_separate_from_native_authority() {
    let f = Fixture::new();
    let logical = GrantSet::parse("fs.read app:/data\nfs.write app:/data").unwrap();
    assert!(run(
        &logical,
        None,
        FsOp::WriteFile,
        "app:/data/file",
        None,
        Some(b"x")
    )
    .is_err());
    assert!(run(
        &logical,
        Some(&f.dirs),
        FsOp::WriteFile,
        "app:/cache/file",
        None,
        Some(b"x")
    )
    .is_err());
    assert!(run(
        &logical,
        Some(&f.dirs),
        FsOp::WriteFile,
        f.path.join("data/file").to_str().unwrap(),
        None,
        Some(b"x")
    )
    .is_err());
    let native = GrantSet::parse(&format!("fs.write {}", f.path.display())).unwrap();
    assert!(run(
        &native,
        Some(&f.dirs),
        FsOp::WriteFile,
        "app:/data/file",
        None,
        Some(b"x")
    )
    .is_err());
    assert!(AppDirectories::new("relative", "relative", "relative").is_err());
    assert!(AppDirectories::new(f.path.join("absent"), &f.path, &f.path).is_err());
}

#[test]
fn all_app_operations_round_trip_without_exposing_native_paths() {
    let f = Fixture::new();
    f.call(FsOp::Mkdir, "app:/data/deep/dir", None, None)
        .unwrap();
    f.call(FsOp::WriteFile, "app:/data/deep/dir/a", None, Some(b"one"))
        .unwrap();
    f.call(FsOp::AppendFile, "app:/data/deep/dir/a", None, Some(b"two"))
        .unwrap();
    assert_eq!(
        f.call(FsOp::ReadFile, "app:/data/deep/dir/a", None, None)
            .unwrap(),
        FsResult::Bytes(b"onetwo".to_vec())
    );
    f.call(
        FsOp::CopyFile,
        "app:/data/deep/dir/a",
        Some("app:/cache/copy"),
        None,
    )
    .unwrap();
    f.call(
        FsOp::Rename,
        "app:/cache/copy",
        Some("app:/tmp/moved"),
        None,
    )
    .unwrap();
    assert_eq!(
        f.call(FsOp::Realpath, "app:/tmp//moved", None, None)
            .unwrap(),
        FsResult::Text("app:/tmp/moved".into())
    );
    assert_eq!(
        f.call(FsOp::ReadDir, "app:/tmp", None, None).unwrap(),
        FsResult::Names(vec!["moved".into()])
    );
    let FsResult::Stat(stat) = f.call(FsOp::Stat, "app:/tmp/moved", None, None).unwrap() else {
        panic!()
    };
    assert_eq!(stat.size, 6);
    assert!(stat.is_file);
    f.call(FsOp::Remove, "app:/data/deep", None, None).unwrap();
    f.call(FsOp::Remove, "app:/data/deep", None, None).unwrap();
    assert_eq!(
        f.call(FsOp::ReadDir, "app:/data", None, None).unwrap(),
        FsResult::Names(vec![])
    );
}

#[test]
fn recursive_remove_drains_multiple_bounded_batches() {
    let f = Fixture::new();
    let large = f.path.join("cache/large");
    std::fs::create_dir(&large).unwrap();
    for index in 0..600 {
        let name = format!("{index:05}{}", "x".repeat(250));
        std::fs::write(large.join(name), b"").unwrap();
    }
    assert_eq!(
        batch_names(&File::open(&large).unwrap()).unwrap().len(),
        256
    );
    assert_eq!(
        f.call(FsOp::Remove, "app:/cache/large", None, None)
            .unwrap(),
        FsResult::Done
    );
    assert!(!large.exists());
}

#[test]
fn recursive_remove_requires_progress_each_pass() {
    let f = Fixture::new();
    let tree = f.path.join("cache/tree");
    std::fs::create_dir(&tree).unwrap();
    std::fs::write(tree.join("file"), b"x").unwrap();
    let child = File::open(tree).unwrap();
    let entries = batch_names(&child).unwrap();
    assert!(!require_progress(&child, &entries, true).unwrap());
    assert_eq!(
        require_progress(&child, &entries, false)
            .unwrap_err()
            .raw_os_error(),
        Some(libc::ENOTEMPTY)
    );
}

#[test]
fn recursive_remove_allows_concurrent_removal_after_listing() {
    let f = Fixture::new();
    let tree = f.path.join("cache/tree");
    std::fs::create_dir(&tree).unwrap();
    std::fs::write(tree.join("file"), b"x").unwrap();
    let child = File::open(&tree).unwrap();
    let entries = batch_names(&child).unwrap();
    assert_eq!(entries.len(), 1);
    std::fs::remove_file(tree.join("file")).unwrap();
    assert!(!remove_raw(&child, &entries[0]).unwrap());
    assert!(require_progress(&child, &entries, false).unwrap());
    std::fs::write(tree.join("replacement"), b"x").unwrap();
    assert!(!require_progress(&child, &entries, false).unwrap());
}

#[cfg(target_os = "linux")]
#[test]
fn recursive_remove_keeps_non_utf8_filename_bytes() {
    use std::os::unix::ffi::OsStrExt;
    let f = Fixture::new();
    let tree = f.path.join("cache/tree");
    std::fs::create_dir(&tree).unwrap();
    std::fs::write(tree.join(std::ffi::OsStr::from_bytes(b"bad\xff")), b"x").unwrap();
    assert_eq!(
        f.call(FsOp::Remove, "app:/cache/tree", None, None).unwrap(),
        FsResult::Done
    );
    assert!(!tree.exists());
}

#[test]
fn traversal_and_symlink_escape_fail_closed_and_root_replacement_stays_pinned() {
    use std::os::unix::fs::symlink;
    let f = Fixture::new();
    std::fs::write(f.path.join("cache/secret"), b"private").unwrap();
    symlink(f.path.join("cache"), f.path.join("data/link")).unwrap();
    symlink(f.path.join("cache/secret"), f.path.join("data/file")).unwrap();
    for path in [
        "app:/data/../cache/secret",
        "app:/data/link/secret",
        "app:/data/file",
        "app:/data/./file",
    ] {
        assert!(f.call(FsOp::ReadFile, path, None, None).is_err(), "{path}");
        assert!(
            f.call(FsOp::WriteFile, path, None, Some(b"wrong")).is_err(),
            "{path}"
        );
    }
    assert_eq!(
        std::fs::read(f.path.join("cache/secret")).unwrap(),
        b"private"
    );
    std::fs::rename(f.path.join("data"), f.path.join("old-data")).unwrap();
    symlink(f.path.join("cache"), f.path.join("data")).unwrap();
    f.call(FsOp::WriteFile, "app:/data/new", None, Some(b"pinned"))
        .unwrap();
    assert!(f.path.join("old-data/new").exists());
    assert!(!f.path.join("cache/new").exists());
    assert!(f.dirs.sqlite_path("app:/data/new.db").is_err());
}

#[test]
fn rename_requires_source_write_and_copy_does_not() {
    let f = Fixture::new();
    f.call(FsOp::WriteFile, "app:/data/a", None, Some(b"keep"))
        .unwrap();
    let grants = GrantSet::parse("fs.read app:/data\nfs.write app:/cache").unwrap();
    assert!(run(
        &grants,
        Some(&f.dirs),
        FsOp::Rename,
        "app:/data/a",
        Some("app:/cache/a"),
        None
    )
    .is_err());
    run(
        &grants,
        Some(&f.dirs),
        FsOp::CopyFile,
        "app:/data/a",
        Some("app:/cache/a"),
        None,
    )
    .unwrap();
    assert_eq!(std::fs::read(f.path.join("data/a")).unwrap(), b"keep");
}

#[test]
fn a_staged_file_replaces_its_target_whole_or_leaves_it() {
    let f = Fixture::new();
    let grants = GrantSet::parse("fs.write app:/cache").unwrap();
    std::fs::write(f.path.join("cache/a"), b"old").unwrap();
    let names = || std::fs::read_dir(f.path.join("cache")).unwrap().count() - 1;
    let mut staged = f.dirs.stage(&grants, "app:/cache/a").unwrap();
    staged.write_all(b"ne").unwrap();
    staged.write_all(b"w").unwrap();
    assert_eq!(std::fs::read(f.path.join("cache/a")).unwrap(), b"old");
    assert_eq!(names(), 1);
    staged.publish().unwrap();
    assert_eq!(std::fs::read(f.path.join("cache/a")).unwrap(), b"new");
    assert_eq!(names(), 1);
    let mut dropped = f.dirs.stage(&grants, "app:/cache/a").unwrap();
    dropped.write_all(b"partial").unwrap();
    drop(dropped);
    assert_eq!(std::fs::read(f.path.join("cache/a")).unwrap(), b"new");
    assert_eq!(names(), 1);
    // Refused before anything is made: no grant, no parent, a folder.
    assert!(f.dirs.stage(&grants, "app:/data/a").is_err());
    assert!(f.dirs.stage(&grants, "app:/cache/none/a").is_err());
    std::fs::create_dir(f.path.join("cache/d")).unwrap();
    assert!(f.dirs.stage(&grants, "app:/cache/d").is_err());
    assert_eq!(names(), 2);
}

#[test]
fn atomic_replace_is_complete_under_concurrency_and_cleans_up_failure() {
    let f = Fixture::new();
    f.call(
        FsOp::AtomicWriteFile,
        "app:/data/value",
        None,
        Some(&vec![0; 8192]),
    )
    .unwrap();
    let dirs = &f.dirs;
    std::thread::scope(|scope| {
        for value in 1..5u8 {
            scope.spawn(move || {
                let grants = GrantSet::parse("fs.write app:/data/value").unwrap();
                for _ in 0..16 {
                    run(
                        &grants,
                        Some(dirs),
                        FsOp::AtomicWriteFile,
                        "app:/data/value",
                        None,
                        Some(&vec![value; 8192]),
                    )
                    .unwrap();
                }
            });
        }
        for _ in 0..128 {
            let bytes = std::fs::read(f.path.join("data/value")).unwrap();
            assert_eq!(bytes.len(), 8192);
            assert!(bytes.iter().all(|b| *b == bytes[0]));
        }
    });
    f.call(FsOp::Mkdir, "app:/data/is-directory", None, None)
        .unwrap();
    assert!(f
        .call(
            FsOp::AtomicWriteFile,
            "app:/data/is-directory",
            None,
            Some(b"failure")
        )
        .is_err());
    assert_eq!(
        f.call(FsOp::ReadDir, "app:/data", None, None).unwrap(),
        FsResult::Names(vec!["is-directory".into(), "value".into()])
    );
    let native = f.path.join("cache/native");
    atomic_native(&native, b"old").unwrap();
    atomic_native(&native, b"new").unwrap();
    assert_eq!(std::fs::read(native).unwrap(), b"new");
}

#[test]
fn sqlite_uses_only_its_own_grant_in_original_namespace() {
    let f = Fixture::new();
    assert!(resolve_sqlite(
        &GrantSet::parse("fs.write app:/data").unwrap(),
        Some(&f.dirs),
        "app:/data/db"
    )
    .is_err());
    let grants = GrantSet::parse("sqlite.open app:/data").unwrap();
    assert_eq!(
        resolve_sqlite(&grants, Some(&f.dirs), "app:/data/db").unwrap(),
        std::fs::canonicalize(f.path.join("data"))
            .unwrap()
            .join("db")
    );
    assert!(resolve_sqlite(&grants, Some(&f.dirs), "app:/cache/db").is_err());
    assert!(resolve_sqlite(&grants, Some(&f.dirs), "app:/data/../cache/db").is_err());
}
