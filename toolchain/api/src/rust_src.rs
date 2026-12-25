//! The sources of the pinned Rust standard library. A shipping mobile or Mac build compiles them.

use std::{fs, io, path::Path};

/// Refuses a toolchain without them and names the command that installs them.
pub fn check(library: &Path, toolchain: &str) -> Result<(), String> {
    check_with(library, toolchain, |file| fs::File::open(file))
}

fn check_with(
    library: &Path,
    toolchain: &str,
    mut open: impl FnMut(&Path) -> io::Result<fs::File>,
) -> Result<(), String> {
    let mut readable = |name| {
        let file = library.join(name);
        file.is_file() && open(&file).is_ok()
    };
    if !readable("Cargo.lock") || !readable("std/Cargo.toml") {
        return Err(format!(
            "rust-src is missing for {toolchain}; run rustup component add rust-src --toolchain {toolchain}"
        ));
    }
    Ok(())
}

#[test]
fn both_files_have_to_open_for_reading() {
    let directory = tempfile::tempdir().unwrap();
    let library = directory.path();
    fs::create_dir(library.join("std")).unwrap();
    let files = [library.join("Cargo.lock"), library.join("std/Cargo.toml")];
    for file in &files {
        fs::write(file, "").unwrap();
    }
    check(library, "pinned").unwrap();
    for denied in files {
        let mut denied_opens = 0;
        let error = check_with(library, "pinned", |file| {
            if file == denied {
                denied_opens += 1;
                Err(io::ErrorKind::PermissionDenied.into())
            } else {
                fs::File::open(file)
            }
        });
        assert_eq!(denied_opens, 1, "{}", denied.display());
        assert_eq!(
            error.unwrap_err(),
            "rust-src is missing for pinned; run rustup component add rust-src --toolchain pinned"
        );
    }
}
