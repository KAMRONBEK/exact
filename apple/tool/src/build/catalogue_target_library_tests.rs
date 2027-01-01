use super::*;

#[test]
fn catalogue_target_libraries_change_the_key_and_break_the_snapshot() {
    let directory = root()
        .join("target")
        .join(format!("catalogue-target-libraries-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    let _cleanup = prebuilt::Building(directory.clone());
    let library = directory.join("libstd.rlib");
    fs::write(&library, b"before").unwrap();
    let mut snapshot = inputs::Snapshot::default();
    let before = inputs::target_libraries(&directory, &mut snapshot).unwrap();
    fs::write(&library, b"different library").unwrap();
    let after = inputs::target_libraries(&directory, &mut inputs::Snapshot::default()).unwrap();
    assert_ne!(before, after, "replaced library retained the target key");
    assert!(snapshot
        .verify()
        .unwrap_err()
        .to_string()
        .contains("libstd.rlib changed"));
}

fn check_target_library_membership(edit: &str, change: impl FnOnce(&Path, &Path)) {
    let fixture = root()
        .join("target")
        .join(format!("catalogue-library-{edit}-{}", std::process::id()));
    let _cleanup = prebuilt::Building(fixture.clone());
    let directory = fixture.join("lib");
    fs::create_dir_all(&directory).unwrap();
    let library = directory.join("libstd.rlib");
    let staged = fixture.join("libextra.rlib");
    let library_time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(86_400);
    for path in [&library, &staged] {
        fs::write(path, b"library").unwrap();
        fs::File::open(path)
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(library_time))
            .unwrap();
    }
    let handle = fs::File::open(&directory).unwrap();
    let directory_time = handle.metadata().unwrap().modified().unwrap();
    let mut snapshot = inputs::Snapshot::default();
    let before = inputs::target_libraries(&directory, &mut snapshot).unwrap();
    snapshot.verify().unwrap();

    change(&library, &staged);
    handle
        .set_times(fs::FileTimes::new().set_modified(directory_time))
        .unwrap();
    assert_eq!(
        handle.metadata().unwrap().modified().unwrap(),
        directory_time
    );
    for entry in fs::read_dir(&directory).unwrap() {
        let meta = entry.unwrap().metadata().unwrap();
        assert_eq!(meta.len(), 7);
        assert_eq!(meta.modified().unwrap(), library_time);
    }
    let after = inputs::target_libraries(&directory, &mut inputs::Snapshot::default()).unwrap();
    assert_ne!(before, after, "{edit} retained the target key");
    let error = snapshot.verify().expect_err("retained the snapshot");
    assert_eq!(
        error.to_string(),
        format!(
            "Rust library directory {} changed; rerun its publisher",
            directory.display()
        )
    );
}

#[test]
fn catalogue_target_libraries_detect_an_addition_with_restored_directory_mtime() {
    check_target_library_membership("addition", |library, staged| {
        fs::rename(staged, library.with_file_name("libextra.rlib")).unwrap();
    });
}

#[test]
fn catalogue_target_libraries_detect_a_removal_with_restored_directory_mtime() {
    check_target_library_membership("removal", |library, _| {
        fs::remove_file(library).unwrap();
    });
}

#[test]
fn catalogue_target_libraries_detect_a_rename_with_restored_directory_mtime() {
    check_target_library_membership("rename", |library, _| {
        fs::rename(library, library.with_file_name("librenamed.rlib")).unwrap();
    });
}

#[test]
fn catalogue_target_libraries_refuse_a_directory_that_cannot_be_listed() {
    let directory = root()
        .join("target")
        .join(format!("catalogue-library-unlisted-{}", std::process::id()));
    let _cleanup = prebuilt::Building(directory.clone());
    fs::create_dir_all(directory.join("lib")).unwrap();
    let library_directory = directory.join("lib");
    let mut snapshot = inputs::Snapshot::default();
    inputs::target_libraries(&library_directory, &mut snapshot).unwrap();
    snapshot.verify().unwrap();

    fs::remove_dir(&library_directory).unwrap();
    fs::write(&library_directory, b"not a directory").unwrap();
    let error = snapshot.verify().unwrap_err().to_string();
    assert!(error.starts_with(&format!(
        "list Rust library directory {}: ",
        library_directory.display()
    )));
    assert!(error.ends_with("rerun its publisher"));
}

#[test]
fn catalogue_keys_replaced_target_library_bytes_with_the_same_size_and_mtime() {
    let directory = root()
        .join("target")
        .join(format!("catalogue-library-identity-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let _cleanup = prebuilt::Building(directory.clone());
    let nested = directory.join("self-contained");
    fs::create_dir(&nested).unwrap();
    let library = nested.join("libstd.rlib");
    fs::write(&library, b"before").unwrap();
    let mtime = fs::metadata(&library).unwrap().modified().unwrap();
    let mut snapshot = inputs::Snapshot::default();
    let before = inputs::target_libraries(&directory, &mut snapshot).unwrap();
    fs::write(&library, b"second").unwrap();
    fs::File::open(&library)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(mtime))
        .unwrap();
    assert!(snapshot.verify().is_err());
    let after = inputs::target_libraries(&directory, &mut inputs::Snapshot::default()).unwrap();
    assert_ne!(
        before, after,
        "changed target library bytes retained the archive key"
    );
}
