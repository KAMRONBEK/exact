//! Comprehensive tests for typed inherent-method `app.rs` codegen, signature diagnostics,
//! `Cargo.toml`/`Cargo.lock`, platform-conditioned unused methods, and P9 JSON dead-stripping.

use super::*;
use exact_plan::builder::PlanBuilder;
use exact_plan::TypeKind;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .canonicalize()
        .unwrap()
}

fn host_target() -> String {
    format!(
        "{}-{}",
        std::env::consts::ARCH,
        match std::env::consts::OS {
            "macos" => "apple-darwin",
            "linux" => "unknown-linux-gnu",
            "windows" => "pc-windows-msvc",
            _ => "unknown-unknown",
        }
    )
}

fn notes_plans() -> ContractPlans {
    let mut b = PlanBuilder::new(0, 0);
    let string = b.primitive(TypeKind::String);
    let note = b.record("Note", &[("id", string), ("title", string)]);
    let notes_list = b.list(note);
    b.source("notes", &[], notes_list);
    b.source("addNote", &[string], note);
    ContractPlans::from_plan(b.finish().unwrap())
}

#[test]
fn colliding_method_and_variant_names_are_refused_and_enum_values_take_their_own() {
    let err = Language::Rust
        .sources_in("exact_app::export!(App: addNote, add_note);\n")
        .unwrap_err();
    assert!(
        err.contains("addNote") && err.contains("add_note") && err.contains("Rust method"),
        "{err}"
    );

    let mut b = PlanBuilder::new(0, 0);
    let unit = b.primitive(TypeKind::Unit);
    b.source("ping", &[], unit);
    let mut plans = ContractPlans::from_plan(b.finish().unwrap());
    plans.string_enums.push(StringEnumDecl {
        name: "Kind".into(),
        values: ["foo-bar", "foo_bar", "", "Empty"].map(String::from).into(),
        default: None,
    });
    let decl = direct::parse_export_header("exact_app::export!(App: ping);\n").unwrap();
    let types =
        codegen::render_types_crate(&plans, &decl, &direct::AppDirectSurface::default()).unwrap();
    for (variant, value) in [
        ("FooBar", "foo-bar"),
        ("FooBar_", "foo_bar"),
        ("Empty_", ""),
        ("Empty", "Empty"),
    ] {
        let arm = format!("Self::{variant} => {value:?},");
        assert!(types.contains(&arm), "{arm}: {types}");
    }

    let err = rust_naming::check_variants("Draft", ["fooBar", "FooBar"].into_iter()).unwrap_err();
    assert!(err.contains("fooBar") && err.contains("FooBar"), "{err}");

    // Record colliding with generated `{Record}Row` type is refused.
    let mut b2 = PlanBuilder::new(0, 0);
    let num = b2.primitive(TypeKind::Number);
    b2.record("Order", &[("price", num)]);
    b2.record("OrderRow", &[("price", num)]);
    let plans2 = ContractPlans::from_plan(b2.finish().unwrap());
    let err2 = codegen::render_types_crate(&plans2, &decl, &direct::AppDirectSurface::default())
        .unwrap_err();
    assert!(
        err2.contains("OrderRow") && err2.contains("Order"),
        "{err2}"
    );
}

#[test]
fn stream_bytes_requires_string_contract_type_at_build_time() {
    let mut b = PlanBuilder::new(0, 0);
    let num = b.primitive(TypeKind::Number);
    let nums = b.list(num);
    b.source("rawNums", &[], nums);
    let plans = ContractPlans::from_plan(b.finish().unwrap());

    let rs = r#"
use exact_app::{Bytes, Error, Stream};
exact_app::export!(App: rawNums);
#[derive(Default)]
struct App;
impl App {
    async fn raw_nums(&self, out: Stream<Bytes>) -> Result<(), Error> {
        let _ = out;
        Ok(())
    }
}
"#;
    let decl = direct::parse_export_header(rs).unwrap();
    assert!(decl.stream_sources["rawNums"].unwrap().is_bytes);
    let err = ir::build(&plans, &decl, &direct::AppDirectSurface::default())
        .expect_err("Stream<Bytes> backed by number[] must be refused at build time");
    assert!(
        err.contains("rawNums") && err.contains("string"),
        "expected error naming rawNums and string, got: {err}"
    );
}

#[test]
fn compiles_goal_example_and_reports_all_four_signature_errors_with_app_rs_spans() {
    let app = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let root = root();
    let target = host_target();
    let plans = notes_plans();

    let goal = r#"#![deny(warnings)]
use exact_app::{http, Error, State, Table};
use exact_types::Note;

const NOTES: &str = "https://api.example.com/notes";

exact_app::export!(App: notes, addNote);

#[derive(Default)]
struct App {
    count: State<u32>,
}

impl App {
    async fn notes(&self) -> Result<Table<Note>, Error> {
        let _ = self.count.get();
        http::get(NOTES).send().await?.json()
    }

    async fn add_note(&self, title: String) -> Result<Note, Error> {
        self.count.with_mut(|n| *n += 1);
        http::post(NOTES)
            .bearer("..")
            .json(&title)
            .send()
            .await?
            .json()
    }
}
"#;
    fs::write(app.path().join(FILE), goal).unwrap();
    let pkg = Package {
        app: app.path(),
        root: &root,
        work: work.path(),
        target: &target,
        crate_type: CrateType::StaticLib,
        env: &[],
        plans: Some(&plans),
    };
    pkg.check_all(false)
        .expect("goal example must check cleanly");

    // 1. Wrong argument type: `add_note(&self, title: f64)` instead of `String`.
    fs::write(
        app.path().join(FILE),
        goal.replace(
            "async fn add_note(&self, title: String)",
            "async fn add_note(&self, title: f64)",
        ),
    )
    .unwrap();
    let bad_arg = pkg.check_all(false).unwrap_err();
    assert!(
        bad_arg.contains("app.rs:7:") && bad_arg.contains("String") && bad_arg.contains("f64"),
        "wrong arg error should point to app.rs export/method and name String/f64:\n{bad_arg}"
    );

    // 2. Wrong result type: `notes(&self) -> Result<String, Error>` instead of `Result<Table<Note>, Error>`.
    fs::write(
        app.path().join(FILE),
        goal.replace(
            "async fn notes(&self) -> Result<Table<Note>, Error> {\n        let _ = self.count.get();\n        http::get(NOTES).send().await?.json()\n    }",
            "async fn notes(&self) -> Result<String, Error> { Ok(String::new()) }",
        ),
    )
    .unwrap();
    let bad_ret = pkg.check_all(false).unwrap_err();
    assert!(
        bad_ret.contains("app.rs:7:")
            && bad_ret.contains("Table<Note>")
            && bad_ret.contains("String"),
        "wrong result error should point to app.rs export and name Table<Note>/String:\n{bad_ret}"
    );

    // 3. Missing method: remove `add_note`.
    fs::write(
        app.path().join(FILE),
        r#"use exact_app::{Error, State, Table};
use exact_types::Note;

exact_app::export!(App: notes, addNote);

#[derive(Default)]
struct App { count: State<u32> }

impl App {
    async fn notes(&self) -> Result<Table<Note>, Error> {
        let _ = self.count.get();
        Ok(Table::new())
    }
}
"#,
    )
    .unwrap();
    let missing = pkg.check_all(false).unwrap_err();
    assert!(
        missing.contains("add_note") && missing.contains("app.rs:4:"),
        "missing method error should name add_note and point to app.rs:\n{missing}"
    );

    // 4. Non-async method: `fn notes(&self) -> Result<Table<Note>, Error>`.
    fs::write(
        app.path().join(FILE),
        goal.replace(
            "async fn notes(&self) -> Result<Table<Note>, Error> {\n        let _ = self.count.get();\n        http::get(NOTES).send().await?.json()\n    }",
            "fn notes(&self) -> Result<Table<Note>, Error> { Ok(Table::new()) }",
        ),
    )
    .unwrap();
    let non_async = pkg.check_all(false).unwrap_err();
    assert!(
        non_async.contains("app.rs:7:")
            && (non_async.contains("future") || non_async.contains("Future")),
        "non-async error should point to app.rs and mention Future:\n{non_async}"
    );
}

#[test]
fn unused_host_method_compiles_without_warnings_using_whole_contract_types() {
    // Whole Contract has `notes` (Note[]) and `macOnly` (MacInfo); host plan has only `notes`.
    let mut whole = PlanBuilder::new(0, 0);
    let string = whole.primitive(TypeKind::String);
    let num = whole.primitive(TypeKind::Number);
    let note = whole.record("Note", &[("id", string), ("title", string)]);
    let notes_list = whole.list(note);
    let mac_info = whole.record("MacInfo", &[("cores", num)]);
    whole.source("notes", &[], notes_list);
    whole.source("macOnly", &[], mac_info);

    let mut host = PlanBuilder::new(0, 0);
    let h_str = host.primitive(TypeKind::String);
    let h_note = host.record("Note", &[("id", h_str), ("title", h_str)]);
    let h_notes = host.list(h_note);
    host.source("notes", &[], h_notes);

    let plans = ContractPlans {
        whole: whole.finish().unwrap(),
        process_programs: Vec::new(),
        provider_entries: Default::default(),
        app_id: String::new(),
        screenshot_reads: String::new(),
        host: Some(host.finish().unwrap()),
        string_enums: vec![StringEnumDecl {
            name: "Kind".into(),
            values: ["", "Opened", "Empty"].map(String::from).into(),
            default: None,
        }],
        tagged_enums: Vec::new(),
        provider_sources: Default::default(),
        call_records: BTreeSet::new(),
        contract_files: Vec::new(),
        signed_updates: false,
    };

    let app = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join(FILE),
        r#"#![deny(warnings)]
use exact_app::{Error, Table};
use exact_types::{Kind, MacInfo, Note};

const _: () = assert!(Kind::Empty.as_str().len() == 5 && Kind::Empty_.as_str().is_empty());

exact_app::export!(App: notes, macOnly);

#[derive(Default)]
struct App;

impl App {
    async fn notes(&self) -> Result<Table<Note>, Error> {
        Ok(Table::new())
    }

    async fn mac_only(&self) -> Result<MacInfo, Error> {
        Ok(MacInfo { cores: helper_cores() })
    }
}

fn helper_cores() -> f64 {
    8.0
}
"#,
    )
    .unwrap();

    let pkg = Package {
        app: app.path(),
        root: &root(),
        work: work.path(),
        target: "wasm32-unknown-unknown",
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: Some(&plans),
    };
    // Compiles under `#![deny(warnings)]` with zero dead_code warnings on `mac_only` or `helper_cores`.
    let built = pkg.build(false).unwrap();
    assert!(built.library.is_file());
}

#[test]
fn cargo_toml_supports_path_and_cached_crates_io_deps_locks_and_refuses_other_tables() {
    let temp = tempfile::tempdir().unwrap();
    let helper = temp.path().join("helper");
    fs::create_dir_all(helper.join("src")).unwrap();
    fs::write(
        helper.join("Cargo.toml"),
        "[package]\nname = \"tiny-helper\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    fs::write(
        helper.join("src/lib.rs"),
        "pub fn tag(s: &str) -> String { format!(\"helper:{s}\") }\n",
    )
    .unwrap();

    let app = temp.path().join("app");
    fs::create_dir_all(&app).unwrap();
    let work = temp.path().join("work");
    let root = root();
    let target = host_target();
    let plans = notes_plans();

    let app_rs = r#"use exact_app::{Error, Table};
use exact_types::Note;

exact_app::export!(App: notes, addNote);

#[derive(Default)]
struct App;

impl App {
    async fn notes(&self) -> Result<Table<Note>, Error> {
        let mut buf = itoa::Buffer::new();
        let id = buf.format(42u32).to_owned();
        Ok(vec![Note {
            id,
            title: tiny_helper::tag("ok"),
        }].into())
    }

    async fn add_note(&self, title: String) -> Result<Note, Error> {
        Ok(Note {
            id: "1".into(),
            title: tiny_helper::tag(&title),
        })
    }
}
"#;
    fs::write(app.join(FILE), app_rs).unwrap();

    let pkg = Package {
        app: &app,
        root: &root,
        work: &work,
        target: &target,
        crate_type: CrateType::StaticLib,
        env: &[("CARGO_NET_OFFLINE", "true")],
        plans: Some(&plans),
    };

    // 1. Disallowed tables and overriding exact-app / exact-types are each refused with one sentence.
    for (toml_text, needle) in [
        ("[package]\nname = \"bad\"\n", "[package]"),
        ("[lib]\npath = \"x.rs\"\n", "[lib]"),
        ("[profile.release]\nopt-level = 2\n", "[profile]"),
        ("[workspace]\n", "[workspace]"),
        ("[dev-dependencies]\nfoo = \"1\"\n", "[dev-dependencies]"),
        (
            "[target.'cfg(unix)'.dev-dependencies]\nfoo = \"1\"\n",
            "dev-dependencies",
        ),
        (
            "[dependencies]\nexact-app = \"0.1\"\n",
            "cannot override `exact-app`",
        ),
        (
            "[dependencies]\nexact-types = \"0.1\"\n",
            "cannot override `exact-types`",
        ),
    ] {
        fs::write(app.join("Cargo.toml"), toml_text).unwrap();
        let err = pkg.check_all(false).unwrap_err();
        assert!(err.contains(needle), "for {toml_text:?}: {err}");
    }

    // 2. Valid Cargo.toml with path dependency + cached crates.io dependency + target dependency.
    fs::write(
        app.join("Cargo.toml"),
        "[dependencies]\ntiny-helper = { path = \"../helper\" }\nitoa = \"=1.0.19\"\n\n\
         [target.'cfg(target_arch = \"wasm32\")'.dependencies]\nfnv = \"=1.0.7\"\n",
    )
    .unwrap();

    // Release without Cargo.lock is refused.
    let no_lock = pkg.check_all(true).unwrap_err();
    assert!(no_lock.contains("Cargo.lock"), "{no_lock}");

    // Dev check resolves and creates Cargo.lock beside app.rs.
    pkg.check_all(false).expect("check with path + itoa crate");
    let lock_path = app.join("Cargo.lock");
    assert!(
        lock_path.is_file(),
        "check must create Cargo.lock beside app.rs"
    );
    let lock_text = fs::read_to_string(&lock_path).unwrap();
    assert!(lock_text.contains("name = \"tiny-helper\""), "{lock_text}");
    assert!(lock_text.contains("name = \"itoa\""), "{lock_text}");

    // Release check with matching Cargo.lock succeeds under `--locked`.
    pkg.check_all(true)
        .expect("release check with up-to-date Cargo.lock must pass under --locked");

    // Stale Cargo.lock fails release `--locked`, then dev check updates it.
    fs::write(
        app.join("Cargo.toml"),
        "[dependencies]\ntiny-helper = { path = \"../helper\" }\nitoa = \"=1.0.19\"\nhex = \"=0.4.3\"\n",
    )
    .unwrap();
    let stale_err = pkg.check_all(true).unwrap_err();
    assert!(
        stale_err.contains("--locked") || stale_err.contains("lock file"),
        "stale Cargo.lock must fail --locked release:\n{stale_err}"
    );
    pkg.check_all(false)
        .expect("dev check updates stale Cargo.lock");
    assert!(fs::read_to_string(&lock_path)
        .unwrap()
        .contains("name = \"hex\""));
    pkg.check_all(true)
        .expect("release --locked passes after Cargo.lock update");
}

#[test]
fn p9_unused_json_links_zero_json_code_in_release_wasm() {
    let app = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let root = root();
    let plans = notes_plans();

    let no_json = r#"use exact_app::{Error, Table};
use exact_types::Note;

exact_app::export!(App: notes, addNote);

#[derive(Default)]
struct App;

impl App {
    async fn notes(&self) -> Result<Table<Note>, Error> {
        Ok(vec![Note { id: "1".into(), title: "hi".into() }].into())
    }

    async fn add_note(&self, title: String) -> Result<Note, Error> {
        Ok(Note { id: "2".into(), title })
    }
}
"#;
    fs::write(app.path().join(FILE), no_json).unwrap();
    let pkg = Package {
        app: app.path(),
        root: &root,
        work: work.path(),
        target: "wasm32-unknown-unknown",
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: Some(&plans),
    };
    let plain_bytes = fs::read(pkg.build(true).unwrap().library).unwrap();
    let needle = b"JSON nests deeper than 127 levels";
    assert!(
        !plain_bytes.windows(needle.len()).any(|w| w == needle),
        "release wasm without .json() must not link JSON decoder"
    );

    let with_json = r#"use exact_app::{http, Error, Table};
use exact_types::Note;

exact_app::export!(App: notes, addNote);

#[derive(Default)]
struct App;

impl App {
    async fn notes(&self) -> Result<Table<Note>, Error> {
        http::get("https://api.example.com/notes").send().await?.json()
    }

    async fn add_note(&self, title: String) -> Result<Note, Error> {
        http::post("https://api.example.com/notes")
            .json(&title)
            .send()
            .await?
            .json()
    }
}
"#;
    fs::write(app.path().join(FILE), with_json).unwrap();
    let json_bytes = fs::read(pkg.build(true).unwrap().library).unwrap();
    assert!(
        json_bytes.windows(needle.len()).any(|w| w == needle),
        "release wasm using .json() should include the JSON decoder"
    );
}
