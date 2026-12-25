//! The checkout the compiler reads exact3's files from is the one it runs
//! for, never the one that compiled it (LLP 1174 D1).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const APP: &str =
    "use probe from \"@exact/root-probe\"\n\ncomponent App\n  action go\n    probe()\n  view\n    text \"hi\"\n";

struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("exact-sdk-root-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }
    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// An app that imports a standard module, and the one checkout that has it.
fn probe(name: &str) -> (Dir, Dir) {
    let app = Dir::new(&format!("{name}-app"));
    app.write("app.contract", APP);
    app.write(
        "app.json",
        r#"{"app":{"id":"example.probe","name":"Probe"},"packages":["@exact/root-probe"]}"#,
    );
    let root = Dir::new(&format!("{name}-checkout"));
    root.write("contract/cli/Cargo.toml", "");
    root.write(
        "modules/registry/declarations/root-probe.json",
        r#"{"kind":"module-schema","schemaVersion":1,"name":"@exact/root-probe","operations":[{"name":"probe","slice":"core","answers":null,"grants":[]}],"slices":{"core":{"linkUnit":"probe","grants":[]}},"targetRefusals":{}}"#,
    );
    (app, root)
}

/// The compiler as a program in the build folder of `dir`. Cargo's own can lie outside
/// every checkout.
fn binary_in(dir: &Dir) -> PathBuf {
    let built = Path::new(env!("CARGO_BIN_EXE_contract"));
    let folder = dir.0.join("target/debug");
    let binary = folder.join(built.file_name().unwrap());
    std::fs::create_dir_all(folder).unwrap();
    if std::fs::hard_link(built, &binary).is_err() {
        std::fs::copy(built, &binary).unwrap();
    }
    binary
}

/// `contract build` of `app` with neither of the variables that name a
/// checkout, then whatever `env` sets.
fn build(binary: &Path, app: &Path, env: &[(&str, &Path)]) -> Output {
    let mut command = Command::new(binary);
    command
        .args(["build", "app.contract", "-o", "app.plan"])
        .current_dir(app)
        .env_remove("CARGO_MANIFEST_DIR")
        .env_remove("EXACT_TOOLCHAIN_ROOT")
        .env_remove("EXACT_ROOT");
    for (key, value) in env {
        command.env(key, value);
    }
    command.output().unwrap()
}

#[test]
fn under_exact_root_a_standard_module_is_that_checkouts() {
    let (app, root) = probe("root");
    let binary = Path::new(env!("CARGO_BIN_EXE_contract"));

    let theirs = build(binary, &app.0, &[("EXACT_ROOT", &root.0)]);
    assert!(theirs.status.success(), "{theirs:?}");
    let plan = exact_plan::Plan::decode(&std::fs::read(app.0.join("app.plan")).unwrap()).unwrap();
    assert_eq!(
        contract::reached_module_slices(&plan),
        vec![("@exact/root-probe".into(), "core".into())]
    );

    // An installed core supplies declarations and contains no Cargo checkout.
    std::fs::remove_file(root.0.join("contract/cli/Cargo.toml")).unwrap();
    let installed = build(binary, &app.0, &[("EXACT_TOOLCHAIN_ROOT", &root.0)]);
    assert!(installed.status.success(), "{installed:?}");
    std::fs::remove_dir_all(root.0.join("modules")).unwrap();
    let missing = build(binary, &app.0, &[("EXACT_TOOLCHAIN_ROOT", &root.0)]);
    assert_eq!(missing.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("declarations"));

    // With nothing named, a checkout is found from the binary's own directory.
    let (app, own) = probe("own");
    let built = build(&binary_in(&own), &app.0, &[]);
    assert!(built.status.success(), "{built:?}");
}

#[test]
fn a_binary_outside_a_checkout_needs_exact_root() {
    let app = Dir::new("outside");
    app.write("app.contract", APP);
    // As the machine's cache holds a kept binary: a copy, under no checkout.
    let binary = binary_in(&app);

    let refused = build(&binary, &app.0, &[]);
    assert_eq!(refused.status.code(), Some(2), "{refused:?}");
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("set EXACT_ROOT"),
        "{refused:?}"
    );

    let checkout = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let named = build(&binary, &app.0, &[("EXACT_ROOT", &checkout)]);
    let said = String::from_utf8_lossy(&named.stderr);
    assert!(
        said.contains("[contract-use-standard-unavailable]")
            && said.contains("standard module `@exact/root-probe` is not available in this tree")
            && said.contains("remove its import and uses"),
        "{said}"
    );
}

#[test]
fn a_program_whose_checkout_is_gone_refuses_and_reads_no_other() {
    // A program names its checkout once, for the whole process.
    const CHILD: &str = "EXACT_SDK_ROOT_TEST_APP";
    if let Some(app) = std::env::var_os(CHILD) {
        contract::root::built_in("/no/such/checkout/cli", 1);
        let app = Path::new(&app).join("app.contract");
        let said = contract::compile_path(&app).unwrap_err().to_string();
        // With an installed toolchain named, the message says nothing about this checkout.
        let expected = if std::env::var_os("EXACT_TOOLCHAIN_ROOT").is_some() {
            "standard module `@exact/root-probe` is not available in this tree"
        } else {
            "no exact3 checkout at /no/such/checkout,"
        };
        assert!(said.contains(expected), "{said}");
        return;
    }
    let (app, root) = probe("gone");
    for toolchain in [None, Some("/no/such/toolchain"), Some("")] {
        let mut child = Command::new(std::env::current_exe().unwrap());
        child
            .args([
                "--exact",
                "sdk_root::a_program_whose_checkout_is_gone_refuses_and_reads_no_other",
            ])
            .env(CHILD, &app.0)
            .env("EXACT_ROOT", &root.0)
            .env("CARGO_MANIFEST_DIR", root.0.join("contract/cli"))
            .env_remove("EXACT_TOOLCHAIN_ROOT");
        if let Some(toolchain) = toolchain {
            child.env("EXACT_TOOLCHAIN_ROOT", toolchain);
        }
        let child = child.output().unwrap();
        let ran = String::from_utf8_lossy(&child.stdout).contains("1 passed");
        assert!(child.status.success() && ran, "{toolchain:?} {child:?}");
    }
}

/// Cargo decides how a package outside the workspace names its own source, so this
/// runs real builds for an app inside another checkout. They compile only the lookup.
#[test]
fn a_build_script_reads_the_checkout_its_dependency_is_in() {
    let dir = Dir::new("build-script");
    let around = dir.0.join("around");
    for checkout in ["theirs", "around", "around/app/exact"] {
        let package = "[package]\nname = \"contract\"\nversion = \"0.0.0\"\nedition = \"2021\"\n";
        dir.write(&format!("{checkout}/contract/cli/Cargo.toml"), package);
        dir.write(
            &format!("{checkout}/contract/cli/src/lib.rs"),
            "pub mod root;",
        );
        dir.write(
            &format!("{checkout}/contract/cli/src/root.rs"),
            include_str!("../../src/root.rs"),
        );
        dir.write(
            &format!("{checkout}/contract/cli/build.rs"),
            include_str!("../../build.rs"),
        );
    }
    dir.write("around/app/src/lib.rs", "");
    dir.write("around/app/build.rs", "fn main() { std::fs::write(\"found\", contract::root::checkout().to_str().unwrap()).unwrap() }");
    let found = |checkout: &str, flags: &str| {
        dir.write("around/app/Cargo.toml", &format!("[package]\nname = \"app\"\nversion = \"0.0.0\"\nedition = \"2021\"\n[build-dependencies]\ncontract = {{ path = \"{checkout}/contract/cli\" }}\n"));
        let built = Command::new(std::env::var_os("CARGO").unwrap_or("cargo".into()))
            .args(["check", "--offline"])
            .current_dir(around.join("app"))
            .env("CARGO_TARGET_DIR", around.join("target"))
            .env("EXACT_ROOT", &around)
            .env("CARGO_ENCODED_RUSTFLAGS", flags)
            .output()
            .unwrap();
        assert!(built.status.success(), "{built:?}");
        PathBuf::from(std::fs::read_to_string(around.join("app/found")).unwrap())
    };
    for checkout in ["../../theirs", "exact"] {
        let theirs = around.join("app").join(checkout).canonicalize().unwrap();
        assert_eq!(found(checkout, "").canonicalize().unwrap(), theirs);
    }
    // Flags can rewrite the path the compiler records for a source.
    for rewritten in ["/hidden", "."] {
        let theirs = dir.0.join("theirs");
        let flags = format!("--remap-path-prefix={}={rewritten}", theirs.display());
        assert_eq!(
            found("../../theirs", &flags).canonicalize().unwrap(),
            theirs.canonicalize().unwrap()
        );
    }
    // A build cache reads the inputs of a library here. Without the path among
    // them, it could answer with the library of another checkout.
    let mut declared = Vec::new();
    let mut unread = vec![around.join("target")];
    while let Some(dir) = unread.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                unread.push(path);
            } else if path.extension().is_some_and(|kind| kind == "d") {
                let inputs = std::fs::read_to_string(path).unwrap();
                let named = inputs
                    .lines()
                    .filter_map(|line| line.strip_prefix("# env-dep:CARGO_MANIFEST_DIR="));
                declared.extend(named.map(|path| Path::new(path).canonicalize().unwrap()));
            }
        }
    }
    for checkout in ["../../theirs", "exact"] {
        let package = around.join("app").join(checkout).join("contract/cli");
        assert!(
            declared.contains(&package.canonicalize().unwrap()),
            "{declared:?}"
        );
    }
}
