use super::*;
use crate::{host_target, ContractPlans, CrateType, Package};
use exact_plan::builder::PlanBuilder;

fn check_build(lang: Language) {
    if !crate::test_compiler(lang) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    let target = host_target();
    let page = app.join("app.contract");
    fs::write(&page, "component App:\n  view:\n    text \"Hello\"\n").unwrap();
    let source = app.join(lang.file_name());
    let example = root
        .join("app-library/suite/resource")
        .join(lang.file_name());
    let mut text = fs::read_to_string(example).unwrap();
    if lang == Language::Rust {
        text.push_str("\nconst _: &str = include_str!(concat!(\"la\", \"bel.txt\"));\n");
        fs::write(app.join("label.txt"), "one").unwrap();
    }
    fs::write(&source, &text).unwrap();
    let mut b = PlanBuilder::new(0, 0);
    let string = b.primitive(TypeKind::String);
    b.source("greet", &[string], string);
    let mut plans = ContractPlans::from_plan(b.finish().unwrap());
    plans.contract_files.push(page.clone());
    let mut manifest = serde_json::json!({"app":{"id":"dev.exact.greet","name":"Greeting"}});
    if lang == Language::Rust {
        manifest["code"] = serde_json::json!({"inputs":["label.txt"]});
    }
    fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    let digest = || {
        delivery_digest(app, Host::from_triple(&target), &plans.whole, &manifest)
            .unwrap()
            .unwrap()
    };
    let before = digest();
    let package = Package {
        app,
        root,
        work: &app.join(".exact/build"),
        target: &target,
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: Some(&plans),
    };
    if lang == Language::Rust {
        fs::write(app.join("app.json"), "{}").unwrap();
        package.build_all(true).unwrap();
        package.check_all(false).unwrap();
        let mut signed = plans.clone();
        signed.signed_updates = true;
        let package = Package {
            plans: Some(&signed),
            ..package
        };
        package.build_all(false).unwrap();
        for why in [
            package.build_all(true).err().expect("signed release"),
            package.check_all(false).unwrap_err(),
        ] {
            assert!(
                why.contains(r#"{"code":{"inputs":["label.txt"]}}"#) && why.contains("app.json"),
                "{why}"
            );
        }
        fs::write(app.join("app.json"), manifest.to_string()).unwrap();
        package.build_all(true).unwrap();
    }
    package.build_all(false).unwrap();
    let built = digest();
    fs::write(app.join("README.md"), "example").unwrap();
    fs::create_dir_all(app.join("assets")).unwrap();
    fs::write(app.join("assets/picture.png"), [1, 2, 3]).unwrap();
    assert_eq!(before, digest(), "{lang:?} documentation and assets");
    fs::write(page, "component App:\n  view:\n    text \"Hi\"\n").unwrap();
    let edited = digest();
    fs::write(source, text.replace("hello:", "welcome:")).unwrap();
    assert_ne!(edited, digest(), "{lang:?} code edit");
    assert_eq!(
        (&before, &before),
        (&built, &edited),
        "{lang:?} build or page edit"
    );
}

macro_rules! delivery_test {
    ($test:ident, $lang:ident) => {
        #[test]
        fn $test() {
            check_build(Language::$lang);
        }
    };
}

delivery_test!(rust, Rust);
delivery_test!(c, C);
delivery_test!(cpp, Cpp);
delivery_test!(zig, Zig);
delivery_test!(laser, Laser);
delivery_test!(blood, Blood);
delivery_test!(swift, Swift);
delivery_test!(kotlin, Kotlin);

#[test]
fn a_computed_system_include_in_the_repository_needs_a_declaration() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir_all(&app).unwrap();
    let header = dir.path().join("number.h");
    fs::create_dir(dir.path().join(".git")).unwrap();
    let mut declaration = serde_json::json!({"code":{"c":{"flags":["-isystem",dir.path()]}}});
    fs::write(app.join("app.json"), declaration.to_string()).unwrap();
    fs::write(&header, "#define N 31\n").unwrap();
    fs::write(
        app.join("app.c"),
        r#"#include "exact_types.h"
#define HEADER <number.h>
#include HEADER
typedef struct { int unused; } App;
static void number(App *app, exact_call *call) {
    exact_answer_number(call, N);
}
EXACT_EXPORT(App, number);
"#,
    )
    .unwrap();
    let mut b = PlanBuilder::new(0, 0);
    let number = b.primitive(TypeKind::Number);
    b.source("number", &[], number);
    let mut plans = ContractPlans::from_plan(b.finish().unwrap());
    plans.signed_updates = true;
    let target = host_target();
    let package = Package {
        app: &app,
        root: Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap(),
        work: &dir.path().join("work"),
        target: &target,
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: Some(&plans),
    };
    let err = package.build(true).err().expect("undeclared header");
    let line = serde_json::json!({"code":{"inputs":["../number.h"]}});
    declaration["code"]["inputs"] = line["code"]["inputs"].clone();
    assert!(
        err.contains(&line.to_string()) && err.contains("app.json"),
        "{err}"
    );
    fs::write(app.join("app.json"), declaration.to_string()).unwrap();
    package.build(true).unwrap();
    let digest = || {
        delivery_digest(&app, Host::from_triple(&target), &plans.whole, &declaration)
            .unwrap()
            .unwrap()
    };
    let first = digest();
    fs::write(header, "#define N 42\n").unwrap();
    assert_ne!(first, digest());
}

#[test]
fn only_listed_inputs_can_extend_the_source_set() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("deck");
    let entry = app.join("linux/app.rs");
    fs::create_dir_all(entry.parent().unwrap()).unwrap();
    fs::write(
        app.join("module.contract"),
        "module:\n  read score() -> number\n",
    )
    .unwrap();
    fs::write(&entry, "exact_app::export!(App: score);").unwrap();
    let work = temp.path().join("build");
    fs::create_dir(&work).unwrap();
    let pkg = Package {
        app: &app,
        root: Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap(),
        work: &work,
        target: "x86_64-unknown-linux-gnu",
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: None,
    };

    let names = [
        "target/mod.rs",
        "word.js",
        "word.contract",
        "modules/note/n.txt",
        "windows/shared.rs",
    ];
    for name in names {
        let file = app.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "one").unwrap();
        let err = check(&pkg, &entry, Language::Rust, &[file]).unwrap_err();
        assert!(err.contains(name) && err.contains("module.json"), "{err}");
    }
    let config = serde_json::json!({"code":{"inputs":names}});
    fs::write(app.join("module.json"), config.to_string()).unwrap();
    let paths = names.map(|name| app.join(name));
    check(&pkg, &entry, Language::Rust, &paths).unwrap();
    let files = inputs::files(
        entry.parent().unwrap(),
        Language::Rust,
        Host::Linux,
        &config,
    )
    .unwrap();
    for name in names {
        assert!(files.contains_key(name), "{name}");
    }
    assert!(crate::is_system_path(Path::new(
        "/opt/homebrew/Cellar/ada/include/ada.h"
    )));
}

// Compile once per language. Change one input at a time so that a missed edge
// cannot hide behind an edit to another file in the same build.
#[test]
fn source_and_package_inputs() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    let target = host_target();
    let mut b = PlanBuilder::new(0, 0);
    let string = b.primitive(TypeKind::String);
    b.source("greet", &[string], string);
    let mut plans = ContractPlans::from_plan(b.finish().unwrap());
    plans.signed_updates = true;
    let mut missed = Vec::new();
    for lang in [Language::Rust, Language::C, Language::Cpp, Language::Zig] {
        if !crate::test_compiler(lang) {
            continue;
        }
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        let write = |name: &str, data: &str| {
            let path = app.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, data).unwrap();
        };
        let mut manifest = serde_json::json!({});
        let mut code = fs::read_to_string(
            root.join("app-library/suite/resource")
                .join(lang.file_name()),
        )
        .unwrap();
        let inputs: &[(&str, &str)] = match lang {
            Language::Rust => {
                code.push_str(
                    r#"
mod views;
mod screens;
#[path = "sub/x.rs"] mod x;
include!("gen/item.rs");
const _: &str = include_str!("words.txt");
const _: &[u8] = include_bytes!("d.bin");
const _: &str = deck::CARD;
"#,
                );
                write("Cargo.toml", "[dependencies]\ndeck = {path='deck'}\n");
                write("deck/Cargo.toml", "[workspace]\n[package]\nname='deck'\nversion='1.0.0'\nedition='2021'\n[dependencies]\ninner={path='../inner'}\n");
                write(
                    "inner/Cargo.toml",
                    "[workspace]\n[package]\nname='inner'\nversion='1.0.0'\n",
                );
                write(
                    "deck/src/lib.rs",
                    "#![doc = include_str!(\"../README.md\")]\npub use inner::CARD;",
                );
                write(
                    "deck/build.rs",
                    r#"fn main() {
    println!("cargo:rerun-if-changed=watched.txt");
}"#,
                );
                write(
                    "inner/build.rs",
                    r#"fn main() {
    std::fs::read("data.txt").unwrap();
    assert!(std::process::Command::new("cc").args(["-c", "src/v.c", "-o"])
        .arg(std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("v.o"))
        .status().unwrap().success());
}"#,
                );
                &[
                    ("views/mod.rs", "mod detail;"),
                    ("views/detail.rs", ""),
                    ("screens.rs", "mod home;"),
                    ("screens/home.rs", ""),
                    ("sub/x.rs", ""),
                    ("gen/item.rs", ""),
                    ("words.txt", "one"),
                    ("d.bin", "xyz"),
                    ("deck/README.md", "crate"),
                    ("deck/watched.txt", "1"),
                    ("inner/src/lib.rs", "pub const CARD: &str = \"card\";"),
                    ("inner/src/v.c", "int v;"),
                    ("inner/data.txt", "2"),
                ]
            }
            Language::C => {
                manifest = serde_json::json!({"code":{"c":{"sources":["src/two.c"],
                    "flags":["-isystem",app.join("sdk")]}}});
                code.push_str("\n#include \"lib/x.h\"\n#include <vend.h>\nstatic unsigned char data[] = {\n#embed \"d.bin\"\n};\n");
                &[
                    ("lib/x.h", ""),
                    ("src/two.c", "#include \"two.h\"\n"),
                    ("src/two.h", ""),
                    ("d.bin", "1"),
                    ("sdk/vend.h", "#define V 42\n"),
                ]
            }
            Language::Cpp => {
                code.push_str("\n#include \"lib/x.hpp\"\n#include \"h.tpp\"\n");
                &[("lib/x.hpp", ""), ("h.tpp", "")]
            }
            Language::Zig => {
                code = code.replace("if (std.mem.eql", "if (@import(\"sub/helper.zig\").n == @embedFile(\"d.txt\").len) unreachable;\n        if (std.mem.eql");
                &[("sub/helper.zig", "pub const n = 0;"), ("d.txt", "1")]
            }
            _ => unreachable!(),
        };
        for (name, data) in inputs {
            write(name, data);
        }
        write(lang.file_name(), &code);
        write("app.json", &manifest.to_string());
        let pkg = Package {
            app,
            root,
            work: &app.join(".exact/work"),
            target: &target,
            crate_type: CrateType::Cdylib,
            env: &[],
            plans: Some(&plans),
        };
        if lang == Language::Rust {
            if let Err(e) = pkg.build(false) {
                missed.push(e);
            }
        }
        let digest = || {
            delivery_digest(app, Host::from_triple(&target), &plans.whole, &manifest)
                .unwrap()
                .unwrap()
        };
        let before = digest();
        if let Err(e) = pkg.build(true) {
            missed.push(format!("{lang:?}: {e}"));
        }
        assert_eq!(before, digest(), "{lang:?} build");
        for (name, data) in inputs {
            write(name, &format!("{data}\n"));
            if before == digest() {
                missed.push(format!("{lang:?}: {name}"));
            }
            write(name, data);
        }
        for name in [
            "README.md",
            ".env",
            "dist/index.js",
            "picture.png",
            "app.ts",
        ] {
            write(name, "// edit");
            assert_eq!(before, digest(), "{lang:?}: {name}");
        }
    }
    assert!(missed.is_empty(), "{missed:#?}");
}

fn digest_of(app: &Path) -> String {
    let mut b = PlanBuilder::new(0, 0);
    let string = b.primitive(TypeKind::String);
    b.source("greet", &[string], string);
    let plan = b.finish().unwrap();
    let digest = delivery_digest(app, Host::Macos, &plan, &serde_json::json!({}));
    format!("{:?}", digest.unwrap().unwrap())
}

fn git(dir: &Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(["-c", "protocol.file.allow=always"])
        .args(args)
        .output()
        .unwrap();
    assert!(status.status.success(), "git {args:?}: {status:?}");
}

/// The crate `kit` holds the app, a submodule, a linked folder and a crate that its workspace
/// names. Each clone of the commit has one digest, and only code changes it.
#[test]
fn a_repository_gives_one_digest_for_its_commit() {
    let dir = tempfile::tempdir().unwrap();
    let (kit, lib) = (dir.path().join("kit"), dir.path().join("lib"));
    let write = |path: PathBuf, text: &str| {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write(lib.join("v.c"), "int v;");
    git(&lib, &["init", "-q"]);
    git(&lib, &["add", "."]);
    git(&lib, &["commit", "-qm", "one"]);
    write(
        kit.join("Cargo.toml"),
        "[workspace]\nmembers=['part']\nexclude=['app']\n[workspace.dependencies]\npart={path='part'}\nother={path='other'}\n[package]\nname='kit'\nversion='1.0.0'\n[dependencies]\npart.workspace=true\n",
    );
    for (name, text) in [
        ("src/lib.rs", ""),
        ("part/Cargo.toml", "[package]\nname='part'\nversion='1.0.0'\n"),
        ("part/src/lib.rs", ""),
        ("part/Cargo.lock", ""),
        ("shared/w.c", "int w;"),
        ("app/Cargo.toml", "[dependencies]\nkit={path='..'}\n"),
        ("app/Cargo.lock", ""),
        ("app/app.contract", "component App:\n  view:\n    text \"Hi\"\n"),
        ("app/app.json", "{}"),
        ("app/app.rs", "exact_app::export!(App: greet);\n#[cfg_attr(windows, path = \"pc.rs\")] #[cfg_attr(unix, path = \"sys/un.rs\")] mod os;\ncfg_if! { if #[cfg(unix)] { mod posix; } else { mod nt; } }"),
        ("app/sys/un.rs", ""),
        ("app/posix/mod.rs", ""),
        ("admin/app.contract", ""),
    ] {
        write(kit.join(name), text);
    }
    git(&kit, &["init", "-q"]);
    git(
        &kit,
        &[
            "submodule",
            "-q",
            "add",
            lib.to_str().unwrap(),
            "vendor/lib",
        ],
    );
    #[cfg(unix)]
    for (target, link) in [("../shared", "src/shared"), ("../..", "src/up")] {
        std::os::unix::fs::symlink(target, kit.join(link)).unwrap();
    }
    git(&kit, &["add", "."]);
    git(&kit, &["commit", "-qm", "one"]);
    let clone = dir.path().join("deeper/clone");
    git(
        dir.path(),
        &[
            "clone",
            "-q",
            "--recurse-submodules",
            kit.to_str().unwrap(),
            clone.to_str().unwrap(),
        ],
    );
    let app = kit.join("app");
    let first = digest_of(&app);
    assert_eq!(first, digest_of(&clone.join("app")));
    for name in [
        ".DS_Store",
        "part/Cargo.lock",
        "notes.txt",
        "app/app.ts",
        "app/README.md",
        "app/.exact/build/x",
        "app/app.contract",
        "admin/app.contract",
    ] {
        write(kit.join(name), "// edit");
        assert_eq!(first, digest_of(&app), "{name}");
    }
    let mut code = vec![
        "src/lib.rs",
        "part/src/lib.rs",
        "vendor/lib/v.c",
        "app/sys/un.rs",
        "app/posix/mod.rs",
    ];
    if cfg!(unix) {
        code.push("shared/w.c");
    }
    for name in code {
        let before = fs::read(kit.join(name)).unwrap();
        write(kit.join(name), "// edit");
        assert_ne!(first, digest_of(&app), "{name}");
        fs::write(kit.join(name), before).unwrap();
    }
    assert_eq!(first, digest_of(&app));

    // The digest of an incomplete clone would differ without a word.
    let error = |app: &Path| {
        std::panic::catch_unwind(|| digest_of(app))
            .unwrap_err()
            .downcast::<String>()
            .unwrap()
    };
    let bare = dir.path().join("bare");
    git(
        dir.path(),
        &["clone", "-q", kit.to_str().unwrap(), bare.to_str().unwrap()],
    );
    assert!(error(&bare.join("app")).contains("git submodule update"));
    fs::remove_file(kit.join("src/lib.rs")).unwrap();
    assert!(error(&app).contains("src/lib.rs is in Git and not on disk"));
}

/// A package manifest is read as text, so that publishing an update needs no Swift.
#[test]
fn a_swift_package_counts_with_the_packages_it_names_by_path() {
    let dir = tempfile::tempdir().unwrap();
    let mut files = BTreeSet::new();
    for (name, text) in [
        (
            "kit/Package.swift",
            ".package(path: \"../inner\"), .target(name: \"Kit\", path: \"Code\")",
        ),
        ("kit/Code/kit.swift", ""),
        ("inner/Package.swift", ""),
        ("inner/inner.swift", ""),
    ] {
        let path = dir.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    inputs::packages(vec![dir.path().join("kit")], Language::Swift, &mut files).unwrap();
    assert_eq!(files.len(), 4, "{files:?}");
}

#[test]
fn a_crate_counts_with_the_crates_its_workspace_names_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut files = BTreeSet::new();
    for (name, text) in [
        (
            "Cargo.toml",
            "[workspace.dependencies]\nb = {path='b'}\nunused = {path='unused'}\n",
        ),
        (
            "a/Cargo.toml",
            "[dependencies]\nb.workspace = true\n[dev-dependencies]\ntools = {path='../tools'}",
        ),
        (
            "b/Cargo.toml",
            "[target.'cfg(unix)'.dependencies]\nc = {path='../c'}",
        ),
        ("b/src/lib.rs", ""),
        ("c/Cargo.toml", ""),
    ] {
        let path = dir.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    inputs::packages(vec![dir.path().join("a")], Language::Rust, &mut files).unwrap();
    assert_eq!(files.len(), 5, "{files:?}");
}

#[test]
fn a_crate_in_the_folder_of_an_app_leaves_out_its_screens() {
    let dir = tempfile::tempdir().unwrap();
    for name in [
        "Cargo.toml",
        "src/lib.rs",
        "app.contract",
        "app.ts",
        "modules/deck/app.rs",
    ] {
        let path = dir.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "").unwrap();
    }
    let mut files = BTreeSet::new();
    inputs::packages(vec![dir.path().to_owned()], Language::Rust, &mut files).unwrap();
    assert_eq!(files.len(), 2, "{files:?}");
}
