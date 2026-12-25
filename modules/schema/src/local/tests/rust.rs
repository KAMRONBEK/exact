use super::*;
use crate::local::rust::{inputs, left_out, named, selected, staged_manifest};

const ID: &str = "local/barcode";
const PROVIDER: &str = "apps/shop/modules/barcode/rust";

/// A repository whose app answers `local/barcode` in Rust. The provider uses the `reader`
/// crate of the repository, which finds `words` through its workspace, and replaces `lines`.
fn repository() -> App {
    let repository = App::new();
    for (path, text) in [
        ("app.json", r#"{"packages":["local/barcode"]}"#),
        (
            "modules/barcode/module.contract",
            "module:\n  async decode(text: string) -> string\n",
        ),
        ("modules/barcode/rust/lib.rs", "mod digits;"),
        ("modules/barcode/rust/digits.rs", ""),
        ("modules/barcode/rust/vendor/bars/Cargo.toml", ""),
        ("modules/barcode/rust/vendor/bars/src/lib.rs", ""),
        (
            ".cargo/config.toml",
            "include = [\"../../../settings/ios.toml\"]",
        ),
        ("rust-toolchain.toml", ""),
        ("modules/barcode/rust/Cargo.lock", "version = 4\n"),
        (
            "modules/barcode/rust/Cargo.toml",
            r#"[package]
name = "barcode"
version = "1.0.0"
[[bin]]
name = "try"
path = "try.rs"
[dependencies]
reader = { path = "../../../../../crates/reader" }
[dev-dependencies]
kit = { path = "../../../../../crates/kit" }
[patch.crates-io]
lines = { path = "../../../../../crates/lines" }
[workspace.dependencies]
absent = { path = "../../../../../crates/absent" }
[profile.release]
opt-level = "s"
"#,
        ),
    ] {
        repository.file(&format!("apps/shop/{path}"), text);
    }
    for (path, text) in [
        (
            "Cargo.toml",
            "[workspace]\nmembers = [\"crates/*\"]\n[workspace.dependencies]\nwords = { path = \"crates/words\" }\nabsent = { path = \"crates/absent\" }\n",
        ),
        (
            "crates/reader/Cargo.toml",
            "[package]\nname = \"reader\"\n[dependencies]\nwords = { workspace = true, optional = true }\nabsent = { workspace = true, optional = true }\n[dev-dependencies]\nsamples = { path = \"../samples\" }\n[target.'cfg(unix)'.dev-dependencies]\nsamples = { path = \"../samples\" }\n",
        ),
        (".cargo/config.toml", ""),
        ("rust-toolchain.toml", ""),
        (
            "settings/ios.toml",
            "include = [{ path = \"size.toml\" }, { path = \"absent.toml\", optional = true }]",
        ),
        ("settings/size.toml", ""),
        (
            "crates/lines/Cargo.toml",
            "[package]\nname = \"lines\"\n[workspace.dependencies]\nsamples = { path = \"../samples\" }\n",
        ),
        ("crates/lines/src/lib.rs", ""),
        ("crates/reader/src/lib.rs", ""),
        ("crates/words/Cargo.toml", "[package]\nname = \"words\"\n"),
        ("crates/words/src/words.txt", ""),
        ("crates/samples/Cargo.toml", "[package]\nname = \"samples\"\n"),
        ("crates/kit/Cargo.toml", "[package]\nname = \"kit\"\n"),
    ] {
        repository.file(path, text);
    }
    repository
}

fn record(repository: &Path) -> Release {
    release_for(&repository.join("apps/shop"), Target::Ios, "shop", &[ID]).unwrap()
}

#[test]
fn ios_builds_rust_when_the_package_has_no_swift() {
    let repository = repository();
    let app = repository.0.join("apps/shop");
    let load = |target| load(&app, ID, target);
    assert!(selected(&load(Target::Ios).unwrap(), Target::Ios));
    for target in [
        Target::Macos,
        Target::Android,
        Target::Linux,
        Target::Windows,
    ] {
        let error = load(target).unwrap_err();
        let expected = format!("needs a {} implementation", target.as_str());
        assert!(error.contains(&expected), "{error}");
    }
    repository.file("apps/shop/modules/barcode/ios/Barcode.swift", "");
    let error = load(Target::Ios).unwrap_err();
    let expected = "select one iOS provider, ios/Barcode.swift or rust/lib.rs";
    assert!(error.contains(expected), "{error}");
    // Without the entry, the folder is the author's own.
    fs::remove_file(app.join("modules/barcode/rust/lib.rs")).unwrap();
    assert!(!selected(&load(Target::Ios).unwrap(), Target::Ios));
    fs::remove_dir_all(app.join("modules/barcode/ios")).unwrap();
    let error = load(Target::Ios).unwrap_err();
    let expected = "under modules/barcode/ios/ or modules/barcode/rust/lib.rs";
    assert!(error.contains(expected), "{error}");
}

#[test]
fn a_release_covers_the_rust_provider_and_the_crates_it_reaches() {
    let repository = repository();
    let first = record(&repository.0);
    for file in [
        "apps/shop/modules/barcode/rust/digits.rs",
        "apps/shop/modules/barcode/rust/Cargo.lock",
        "apps/shop/.cargo/config.toml",
        "apps/shop/rust-toolchain.toml",
        ".cargo/config.toml",
        "rust-toolchain.toml",
        "settings/ios.toml",
        "settings/size.toml",
        "crates/lines/src/lib.rs",
        "crates/reader/src/lib.rs",
        "crates/words/src/words.txt",
        "crates/kit/Cargo.toml",
        "Cargo.toml",
    ] {
        let text = fs::read_to_string(repository.0.join(file)).unwrap();
        repository.file(file, &format!("{text}\n# changed"));
        assert!(first.check(&record(&repository.0)).is_err(), "{file}");
        repository.file(file, &text);
    }
    for file in [
        "apps/shop/modules/barcode/rust/target/debug/out",
        "apps/shop/modules/barcode/rust/vendor/bars/src/lib.rs",
        "apps/shop/modules/barcode/web/index.mjs",
        "crates/reader/Cargo.lock",
        "crates/reader/tests/read.rs",
        "crates/samples/src/lib.rs",
    ] {
        repository.file(file, "// unrelated");
        assert_eq!(first, record(&repository.0), "{file}");
    }
    let moved = repository.0.with_extension("moved");
    fs::rename(&repository.0, &moved).unwrap();
    let copy = record(&moved);
    fs::rename(&moved, &repository.0).unwrap();
    assert_eq!(first, copy);

    // Without a crate outside the app, a configuration above the app is the computer's.
    let manifest = repository.0.join(PROVIDER).join("Cargo.toml");
    fs::write(manifest, "[package]\nname = \"barcode\"\n").unwrap();
    let alone = record(&repository.0);
    repository.file(".cargo/config.toml", "# changed");
    assert_eq!(alone, record(&repository.0));
    repository.file("apps/shop/.cargo/config.toml", "# changed");
    assert!(alone.check(&record(&repository.0)).is_err());
}

#[test]
fn a_release_covers_what_a_build_script_can_read() {
    let repository = repository();
    let reader = repository.0.join("crates/reader");
    repository.file("crates/reader/build.rs", "");
    for (file, covered, checked) in [
        ("tests/words.txt", true, true),
        (".words", true, true),
        ("Cargo.lock", true, true),
        ("out/", true, true),
        ("out/.exact/words.txt", false, true),
        ("macros/Cargo.toml", true, true),
        ("target/debug/out", false, false),
        (".git/HEAD", false, false),
        (".exact/ios-cache/words.d", false, false),
    ] {
        let before = record(&repository.0);
        if file.ends_with('/') {
            fs::create_dir(reader.join(file)).unwrap();
        } else {
            repository.file(&format!("crates/reader/{file}"), "");
        }
        assert_eq!(before != record(&repository.0), covered, "{file}");
        let named = named(&reader, |path| path.starts_with(reader.join("out"))).unwrap();
        assert_eq!(named.contains(&reader.join(file)), checked, "{file}");
    }
    // The build asks this about a file that a script names before it exists.
    for (file, out) in [
        ("absent/target/flag", false),
        ("target/flag", true),
        (".Exact/flag", true),
        (".ds_store", true),
    ] {
        let path = repository.0.join("crates/words").join(file);
        assert_eq!(left_out(&path), out, "{file}");
    }
    // Each link moves between two equal files, two equal folders or two names of nothing.
    repository.file("crates/words/one/a", "");
    repository.file("crates/words/two/a", "");
    #[cfg(unix)]
    for (from, to) in [
        ("reader/link", ".words"),
        ("reader/link", "Cargo.lock"),
        ("reader/link", "one"),
        ("reader/link", "two"),
        ("words/link", "one"),
        ("words/link", "two"),
    ] {
        let before = record(&repository.0);
        let link = repository.0.join("crates").join(from);
        let _ = fs::remove_file(&link);
        std::os::unix::fs::symlink(to, link).unwrap();
        assert_ne!(before, record(&repository.0), "{from} {to}");
    }
    // Any new file counts in the folders of this crate, but not in those of `words`.
    let inputs = inputs(repository.0.join(PROVIDER).parent().unwrap()).unwrap();
    let folders = inputs.iter().filter(|path| path.is_dir());
    let folders: Vec<_> = folders.filter(|path| !path.is_symlink()).collect();
    let counts = |dir: &Path| {
        let dir = dir.canonicalize().unwrap();
        folders.iter().any(|folder| folder.starts_with(&dir))
    };
    assert!(counts(&reader) && !counts(&repository.0.join("crates/words")));
}

#[test]
fn a_release_covers_each_crate_whose_code_runs_in_the_build() {
    let repository = repository();
    let changes = |file: &str, text: &str| {
        let before = record(&repository.0);
        repository.file(file, text);
        before != record(&repository.0)
    };
    let library = "[dependencies]\nwords.workspace = true\n";
    let script = "[build-dependencies]\nwords.workspace = true\n";
    let macros = "[lib]\nproc-macro = true\n";
    for (reader, words, covered) in [
        (library, "", false),
        (library, macros, true),
        (library, "[lib]\nproc_macro = true\n", true),
        (library, "[lib]\ncrate-type = [\"proc-macro\"]\n", true),
        (script, "", true),
        (&script.replace('-', "_"), "", true),
        (&format!("{library}{macros}"), "", true),
    ] {
        for (name, rest) in [("reader", reader), ("words", words)] {
            let text = format!("[package]\nname = \"{name}\"\n{rest}");
            repository.file(&format!("crates/{name}/Cargo.toml"), &text);
        }
        let case = format!("{reader}{words}");
        assert_eq!(
            changes("crates/words/tests/a.txt", &case),
            covered,
            "{case}"
        );
    }
    // This one replaces a crate that Cargo downloads.
    assert!(changes("crates/lines/tests/a.txt", ""));
}

#[test]
fn a_rust_provider_brings_its_lock_and_every_value_of_its_manifest() {
    let repository = repository();
    let refuses = |file: &str, text: Option<&str>, expected: &str| {
        let path = repository.0.join(PROVIDER).join(file);
        let old = fs::read(&path).ok();
        match text {
            Some(text) => fs::write(&path, text).unwrap(),
            None => fs::remove_file(&path).unwrap(),
        }
        let error = inputs(path.ancestors().nth(2).unwrap()).unwrap_err();
        assert!(error.contains(expected), "{error}");
        match old {
            Some(old) => fs::write(&path, old).unwrap(),
            None => fs::remove_file(&path).unwrap(),
        }
    };
    refuses("Cargo.lock", None, "cargo generate-lockfile");
    refuses("build.rs", Some(""), "cannot run a build script");
    for (manifest, expected) in [
        ("[workspace]", "needs a [package]"),
        ("[package]\nedition.workspace = true", "cannot inherit"),
        (
            "[package]\n[dependencies]\nwords.workspace = true",
            "cannot inherit",
        ),
        (
            "[package]\nbuild = \"make.rs\"",
            "cannot run a build script",
        ),
    ] {
        refuses("Cargo.toml", Some(manifest), expected);
    }
    for (file, text) in [("build.rs", ""), ("Cargo.toml", "[package]\nbuild = false")] {
        repository.file(&format!("{PROVIDER}/{file}"), text);
    }
    inputs(repository.0.join(PROVIDER).parent().unwrap()).unwrap();
}

#[test]
fn the_build_moves_a_provider_with_its_dependencies_and_profile() {
    let repository = repository();
    let dir = repository.0.join(PROVIDER);
    let staged = || -> toml::Table {
        toml::from_str(&staged_manifest(&dir, "exact_barcode").unwrap()).unwrap()
    };
    let manifest = staged();
    assert_eq!(manifest["package"]["name"].as_str(), Some("barcode"));
    assert_eq!(manifest["lib"]["name"].as_str(), Some("exact_barcode"));
    assert_eq!(manifest["lib"]["path"].as_str(), Some("entry.rs"));
    assert_eq!(
        manifest["profile"]["release"]["opt-level"].as_str(),
        Some("s")
    );
    assert!(!manifest.contains_key("bin"));
    let reader = Path::new(manifest["dependencies"]["reader"]["path"].as_str().unwrap());
    assert_eq!(
        reader,
        repository.0.join("crates/reader").canonicalize().unwrap()
    );

    fs::remove_file(dir.join("Cargo.toml")).unwrap();
    assert_eq!(staged()["package"]["name"].as_str(), Some("provider"));
}

#[test]
fn a_rust_provider_answers_async_and_read_operations_only() {
    let repository = repository();
    let app = repository.0.join("apps/shop");
    let generate = |declaration: &str| {
        let text = format!(
            "type Line = {{ id: string, note: string? }}\n\
             type Codes = {{ lines: Line[], best: Line? }}\n\
             type Image = {{ data: bytes }}\nmodule:\n{declaration}"
        );
        repository.file("apps/shop/modules/barcode/module.contract", &text);
        crate::codegen::generate_ios_rust(&interface(&app, ID).unwrap())
    };
    let api = generate("  async decode(text: string) -> string\n  read last() -> Codes\n").unwrap();
    assert!(api.contains("use super::worker::{Fields, Json, Service};"));
    assert!(api.contains("pub trait Operations"));
    assert!(api.contains("fn decode(") && api.contains("fn last("));
    for result in ["Line", "Codes"] {
        assert_eq!(api.matches(&format!("From<{result}> for Json")).count(), 1);
    }
    for (declaration, expected) in [
        (
            "  present decode(text: string) -> bool\n",
            "Change `present decode`",
        ),
        ("  stream codes: string latest-value\n", "no streams"),
        ("  value ready: boolean\n", "no streams or published values"),
        (
            "  view barcode-view:\n    prop paused: boolean = false\n",
            "native views",
        ),
        ("  async decode(image: bytes) -> string\n", "decode"),
        ("  read image() -> Image\n", "field Image.data for image"),
        ("  read image() -> bytes\n", "also optional or in a list"),
    ] {
        let error = generate(declaration).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}
