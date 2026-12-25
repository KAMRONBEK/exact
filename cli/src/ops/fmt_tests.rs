use std::fs;
use std::path::Path;

const OLD: &str = "component App:\n  view:\n      text   \"Hi\"\n";
const NEW: &str = "component App:\n  view:\n    text \"Hi\"\n";

fn fmt(cwd: &Path, args: &[&str]) -> exact_op::Envelope {
    let args: Vec<_> = ["fmt"].iter().chain(args).map(|a| a.to_string()).collect();
    crate::run(&args, cwd)
}

#[test]
fn a_formatted_file_leaves_no_temporary_file() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("app.contract");
    fs::write(&target, OLD).unwrap();
    assert_eq!(fmt(dir.path(), &[]).exit_code, 0);
    assert_eq!(fs::read_to_string(&target).unwrap(), NEW);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn a_symbolic_link_stays_and_its_target_is_formatted() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("shared.contract");
    let link = dir.path().join("app.contract");
    fs::write(&target, OLD).unwrap();
    std::os::unix::fs::symlink("shared.contract", &link).unwrap();
    assert_eq!(fmt(dir.path(), &[]).exit_code, 0);
    assert_eq!(fs::read_to_string(&target).unwrap(), NEW);
    assert_eq!(fs::read_link(&link).unwrap(), Path::new("shared.contract"));
}

/// Two names of one file stay names of one file: the command refuses rather
/// than leave the second name with the old text.
#[cfg(unix)]
#[test]
fn a_file_with_a_second_hard_link_is_refused_and_stays_linked() {
    use std::os::unix::fs::MetadataExt;
    let dir = tempfile::tempdir().unwrap();
    let names = ["app.contract", "other.contract"].map(|name| dir.path().join(name));
    fs::write(&names[0], OLD).unwrap();
    fs::hard_link(&names[0], &names[1]).unwrap();
    let refused = fmt(dir.path(), &[]);
    let [first, second] = names.map(|p| {
        let inode = fs::metadata(&p).unwrap().ino();
        (inode, fs::read_to_string(p).unwrap())
    });
    assert_eq!(first, second);
    assert_eq!(first.1, OLD);
    assert_eq!(refused.exit_code, 1);
    assert_eq!(refused.findings[0].id, "fix.io-failed");
    assert!(refused.findings[0].message.contains("2 hard links"));
}

#[test]
fn a_missing_file_a_folder_and_other_bytes_are_wrong_arguments() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("folder")).unwrap();
    fs::write(dir.path().join("bytes.contract"), b"\xff\xfe").unwrap();
    // The range is the target's word, or the verb's when the target is left out.
    for (args, path, word) in [
        (&["none.contract"][..], "none.contract", "none.contract"),
        (
            &["none.contract", "--check"],
            "none.contract",
            "none.contract",
        ),
        (&["folder"], "folder", "folder"),
        (&["bytes.contract"], "bytes.contract", "bytes.contract"),
        (&[], "app.contract", "fmt"),
        (&["--check"], "app.contract", "fmt"),
    ] {
        let out = fmt(dir.path(), args);
        assert_eq!(out.exit_code, 2, "{out:?}");
        let finding = &out.findings[0];
        assert_eq!(finding.id, "cli.argument-malformed");
        assert!(finding.message.contains(path), "{out:?}");
        let line = format!("exact fmt {}", args.join(" "));
        let range = finding.range.as_ref().unwrap();
        assert_eq!(&line[range.start..range.end], word, "{out:?}");
    }
}

/// The argument is right, and the file system refuses the read.
#[cfg(unix)]
#[test]
fn a_refused_read_is_an_io_failure() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let dir = tempfile::tempdir().unwrap();
    let closed = dir.path().join("closed.contract");
    fs::write(&closed, OLD).unwrap();
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
    symlink("loop.contract", dir.path().join("loop.contract")).unwrap();
    // The superuser reads a file of any mode.
    let refused = fs::read(&closed).is_err().then_some("closed.contract");
    for file in refused.into_iter().chain(["loop.contract"]) {
        let out = fmt(dir.path(), &[file, "--check"]);
        assert_eq!(out.exit_code, 1, "{out:?}");
        assert_eq!(out.findings[0].id, "fix.io-failed");
        assert!(out.findings[0].message.contains(file), "{out:?}");
    }
}
