//! P15 checks for `app-library/tables/capabilities.toml`:
//! - Regenerates and compares every committed ABI constant file and the capability matrix page
//!   (run with `EXACT_BLESS=1` to update them).
//! - Verifies that every host test named in the table exists in its source file, and includes a
//!   seeded check (W1) that refuses a missing test name.

use exact_library_build::{capabilities, Host, Language};
use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("app-library/build is two levels under the repository root")
        .to_path_buf()
}

fn check_or_bless(path: &Path, expected: &str, label: &str) {
    if std::env::var_os("EXACT_BLESS").is_some() {
        fs::write(path, expected).unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
        return;
    }
    let committed = fs::read_to_string(path).unwrap_or_default();
    assert!(
        committed == expected,
        "{label} ({}) is out of sync with app-library/tables/capabilities.toml; regenerate with \
         `EXACT_BLESS=1 cargo test -p exact-library-build --test capabilities`",
        path.display()
    );
}

#[test]
fn generated_abi_files_and_matrix_are_current() {
    let root = repo_root();

    check_or_bless(
        &root.join("app-library/abi/src/constants.rs"),
        &capabilities::render_rust_abi_constants(),
        "app-library/abi/src/constants.rs",
    );

    let header_path = root.join("app-library/abi/include/exact_library.h");
    let header_cur = fs::read_to_string(&header_path).unwrap();
    let header_expected = capabilities::replace_generated_block(
        &header_cur,
        "/* BEGIN GENERATED FROM app-library/tables/capabilities.toml (P15) */",
        "/* END GENERATED */",
        &capabilities::render_c_header_constants(),
    )
    .expect("exact_library.h generated block markers");
    check_or_bless(
        &header_path,
        &header_expected,
        "app-library/abi/include/exact_library.h",
    );

    check_or_bless(
        &root.join("app-library/web/abi.mjs"),
        &capabilities::render_js_abi(),
        "app-library/web/abi.mjs",
    );

    check_or_bless(
        &root.join("app-library/kotlin/src/common/Abi.kt"),
        &capabilities::render_kotlin_abi(),
        "app-library/kotlin/src/common/Abi.kt",
    );

    check_or_bless(
        &root.join("app-library/zig/exact_abi.zig"),
        &capabilities::render_zig_abi(),
        "app-library/zig/exact_abi.zig",
    );

    let laser_path = root.join("app-library/laser/exact_app.lsr");
    let laser_cur = fs::read_to_string(&laser_path).unwrap();
    let laser_expected = capabilities::replace_generated_block(
        &laser_cur,
        "// BEGIN GENERATED FROM app-library/tables/capabilities.toml (P15)",
        "// END GENERATED",
        &capabilities::render_laser_abi_constants(),
    )
    .expect("exact_app.lsr generated block markers");
    check_or_bless(
        &laser_path,
        &laser_expected,
        "app-library/laser/exact_app.lsr",
    );

    let blood_path = root.join("app-library/blood/exact_app.blood");
    let blood_cur = fs::read_to_string(&blood_path).unwrap();
    let blood_expected = capabilities::replace_generated_block(
        &blood_cur,
        "// BEGIN GENERATED FROM app-library/tables/capabilities.toml (P15)",
        "// END GENERATED",
        &capabilities::render_blood_abi_constants(),
    )
    .expect("exact_app.blood generated block markers");
    check_or_bless(
        &blood_path,
        &blood_expected,
        "app-library/blood/exact_app.blood",
    );

    check_or_bless(
        &root.join("app-library/alien/exact_abi.aln"),
        &capabilities::render_alien_abi(),
        "app-library/alien/exact_abi.aln",
    );

    check_or_bless(
        &root.join("app-library/CAPABILITIES.md"),
        &capabilities::render_matrix_markdown(),
        "app-library/CAPABILITIES.md",
    );
}

fn verify_test_reference(root: &Path, spec: &str) -> Result<(), String> {
    let Some((rel_path, test_name)) = spec.split_once("::") else {
        return Err(format!(
            "test reference `{spec}` must be `<path>::<test_name>`"
        ));
    };
    let path = root.join(rel_path);
    let text = fs::read_to_string(&path)
        .map_err(|e| format!("test file `{rel_path}` named by `{spec}` cannot be read: {e}"))?;
    let found = match path.extension().and_then(|e| e.to_str()) {
        Some("rs") => {
            let needle = format!("fn {test_name}(");
            text.lines().any(|line| {
                let trimmed = line.trim_start();
                trimmed.starts_with(&needle)
                    || trimmed.starts_with(&format!("async {needle}"))
                    || trimmed.starts_with(&format!("pub {needle}"))
            })
        }
        Some("mjs" | "js" | "ts") => {
            let sq = format!("test('{test_name}'");
            let dq = format!("test(\"{test_name}\"");
            let bt = format!("test(`{test_name}`");
            text.contains(&sq) || text.contains(&dq) || text.contains(&bt)
        }
        Some("py") => text
            .lines()
            .any(|line| line.trim_start().starts_with(&format!("def {test_name}("))),
        other => {
            return Err(format!(
                "unsupported test file extension `{other:?}` in `{spec}`"
            ));
        }
    };
    if !found {
        return Err(format!(
            "test `{test_name}` does not exist in `{rel_path}` (named by `{spec}`)"
        ));
    }
    Ok(())
}

#[test]
fn every_named_host_test_exists_and_works_cells_are_covered() {
    let root = repo_root();
    let mut missing = Vec::new();
    for cap in capabilities::CAPABILITIES {
        for cell in cap.cells {
            for &spec in cell.tests {
                if let Err(err) = verify_test_reference(&root, spec) {
                    missing.push(format!(
                        "{}.{}.{}: {err}",
                        cap.id,
                        cell.language,
                        cell.host.id()
                    ));
                }
            }
            if matches!(cell.status, capabilities::CellStatus::Works) {
                let covered_by_suite = cap.suite
                    && cell.host.suite_runner().is_some()
                    && matches!(
                        cell.language,
                        "ts" | "rust"
                            | "c"
                            | "cpp"
                            | "zig"
                            | "laser"
                            | "blood"
                            | "swift"
                            | "kotlin"
                            | "alien"
                    );
                if !covered_by_suite && cell.tests.is_empty() {
                    missing.push(format!(
                        "{}.{}.{}: `works` cell names no test and is not run by the suite",
                        cap.id,
                        cell.language,
                        cell.host.id()
                    ));
                }
            }
        }
    }
    assert!(
        missing.is_empty(),
        "capability table test coverage errors:\n{}",
        missing.join("\n")
    );
}

#[test]
fn seeded_nonexistent_test_name_is_refused() {
    let root = repo_root();
    let err = verify_test_reference(
        &root,
        "apple/src/mac_calls/library_tests.rs::this_test_does_not_exist_seeded_w1",
    )
    .unwrap_err();
    assert!(err.contains("does not exist"), "{err}");

    let err_file = verify_test_reference(&root, "app-library/no_such_file.rs::x").unwrap_err();
    assert!(err_file.contains("cannot be read"), "{err_file}");
}

#[test]
fn table_drives_host_and_direct_refusals() {
    assert!(Language::Kotlin
        .check_host(Host::Macos)
        .unwrap_err()
        .contains("macOS cannot build app.kt"));
    assert!(Language::Kotlin
        .check_host(Host::Ios)
        .unwrap_err()
        .contains("iOS cannot build app.kt"));
    assert!(Language::Swift
        .check_host(Host::Android)
        .unwrap_err()
        .contains("Android cannot build app.swift"));
    assert!(Language::Swift
        .check_host(Host::Web)
        .unwrap_err()
        .contains("The web cannot build app.swift"));
    assert!(Language::Kotlin.check_host(Host::Hostless).is_ok());
    assert!(Language::Rust.check_host(Host::Hostless).is_ok());
    assert!(Language::C.check_host(Host::Hostless).is_ok());
    assert!(Language::Blood.check_host(Host::Hostless).is_ok());
    assert!(Language::Blood.check_host(Host::Web).is_ok());
    assert!(Language::Blood
        .check_host(Host::Android)
        .unwrap_err()
        .contains("Blood 0.0.28 does not support Android"));
    assert!(Language::Alien.check_host(Host::Hostless).is_ok());
    assert!(Language::Alien.check_host(Host::Macos).is_ok());
    assert!(Language::Alien.check_host(Host::Ios).is_ok());
    assert!(Language::Alien.check_host(Host::Android).is_ok());
    assert!(Language::Alien.check_host(Host::Web).is_ok());
    assert!(Language::Alien.check_host(Host::Linux).is_ok());
    assert!(Language::Alien
        .check_host(Host::Watchos)
        .unwrap_err()
        .contains("watchOS"));
    assert!(Language::Alien
        .check_host(Host::Windows)
        .unwrap_err()
        .contains("Windows"));
    assert!(Language::Swift.check_host(Host::Hostless).is_ok());
    assert!(Language::Rust.check_host(Host::Linux).is_ok());
    assert!(Language::Rust.check_host(Host::Windows).is_ok());
    assert!(Language::C.check_host(Host::Linux).is_ok());
    assert!(Language::C.check_host(Host::Windows).is_ok());
    assert!(Language::Swift
        .check_host(Host::Linux)
        .unwrap_err()
        .contains("Linux cannot build app.swift"));
    assert!(Language::Kotlin
        .check_host(Host::Windows)
        .unwrap_err()
        .contains("Windows cannot build app.kt"));

    let err = capabilities::check_capability("direct", "kotlin", Host::Macos).unwrap_err();
    assert!(err.contains("macOS cannot build app.kt"), "kotlin: {err}");
    assert!(capabilities::check_capability("direct", "kotlin", Host::Hostless).is_ok());
    assert!(capabilities::check_capability("direct", "kotlin", Host::Android).is_ok());
    assert!(capabilities::check_capability("direct", "kotlin", Host::Web).is_ok());
    assert!(capabilities::check_capability("direct", "rust", Host::Macos).is_ok());
    assert!(capabilities::check_capability("direct", "c", Host::Macos).is_ok());
    assert!(capabilities::check_capability("direct", "swift", Host::Macos).is_ok());
    assert!(capabilities::check_capability("direct", "swift", Host::Ios).is_ok());
    assert!(capabilities::minimum_os("swift", Host::Macos)
        .unwrap()
        .refusal
        .contains("macOS 14.0"));
    assert!(capabilities::minimum_os("swift", Host::Ios)
        .unwrap()
        .refusal
        .contains("iOS 16.0"));
    assert!(capabilities::host_refusal("web_local_network").contains("net.fetch local-network"));
}
