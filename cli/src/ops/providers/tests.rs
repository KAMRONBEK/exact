use super::*;

#[test]
fn seeded_sdk_replacement_cannot_reuse_the_previous_presenter_build() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let sdk = root.join("linux-sdk");
    fs::create_dir(&sdk).unwrap();
    let source = sdk.join("lib.rs");
    let write = |bytes: &[u8]| {
        fs::write(&source, bytes).unwrap();
        fs::File::options()
            .write(true)
            .open(&source)
            .unwrap()
            .set_modified(std::time::SystemTime::UNIX_EPOCH)
            .unwrap();
        exact_native_cache::workspace(&root.join("builds"), sdk_identity(&sdk).unwrap(), 4)
            .unwrap()
            .0
    };
    let first = write(b"pub const REVISION: u8 = 1;");
    assert_ne!(write(b"pub const REVISION: u8 = 2;"), first);
    assert_eq!(write(b"pub const REVISION: u8 = 1;"), first);
}

#[test]
fn seeded_a_provider_that_reads_another_file_is_refused() {
    let temp = tempfile::tempdir().unwrap();
    let record = temp.path().join("inputs.d");
    let files = ["src/main.rs", "src/provider0/implementation.rs"];
    let stage = Stage {
        files: files.map(|name| (name.into(), Vec::new())).into(),
        ..Stage::default()
    };
    let read = |inputs: &str| {
        fs::write(&record, format!("inputs.d: {inputs}\n\n{inputs}:\n")).unwrap();
        stage.verify_inputs(&record)
    };
    read("src/main.rs src/provider0/implementation.rs").unwrap();
    // The compiler on Windows writes its own separators.
    let windows = r"src\main.rs src\provider0\implementation.rs";
    read(windows).unwrap();
    for other in [
        r"C:\Users\ada\notes.txt",
        r"src\provider0\other.rs",
        "/etc/hosts",
    ] {
        let error = read(&format!("{windows} {other}")).unwrap_err();
        assert!(error.contains("self-contained"), "{error}");
    }
    assert!(read("src/main.rs").unwrap_err().contains("omitted"));
}
