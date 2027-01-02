use super::*;

const APP: &str = r#"use exact_app::Error;

#[derive(Default)]
struct Notes;

exact_app::export!(Notes: notes, addNote);

impl Notes {
    async fn notes(&self) -> Result<(), Error> {
        Ok(())
    }

    async fn add_note(&self) -> Result<(), Error> {
        Ok(())
    }
}
"#;

fn app_plans() -> ContractPlans {
    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let unit = b.primitive(exact_plan::TypeKind::Unit);
    b.source("notes", &[], unit);
    b.source("addNote", &[], unit);
    ContractPlans::from_plan(b.finish().unwrap())
}

const APP_C: &str = r#"#include "exact_types.h"

typedef struct { int unused; } Notes;

static void notes(Notes *app, exact_call *call) {
    (void)app;
    exact_answer_notes(call);
}

static void addNote(Notes *app, exact_call *call) {
    (void)app;
    exact_answer_addNote(call);
}

EXACT_EXPORT(Notes, notes, addNote);
"#;

#[cfg(target_os = "macos")]
const APP_SWIFT: &str = r#"import ExactApp
import ExactTypes

final class Notes {
  func notes() async throws {}
  func addNote() async throws {}
}

let exactApp = exactExport(Notes.self, "notes", "addNote")
"#;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .canonicalize()
        .unwrap()
}

#[test]
fn the_export_line_names_the_sources_of_app_rs() {
    let sources_in = |text: &str| Language::Rust.sources_in(text);
    assert_eq!(sources_in(APP).unwrap(), ["notes", "addNote"]);
    let wrapped = APP.replace("notes, addNote", "\n    notes,\n    addNote,\n");
    assert_eq!(sources_in(&wrapped).unwrap(), ["notes", "addNote"]);
    let noted = APP.replace(
        "notes, addNote",
        "\n    notes, // first, of two\n    addNote,\n",
    );
    assert_eq!(sources_in(&noted).unwrap(), ["notes", "addNote"]);
    let indented = APP.replace("\nexact_app::export!", "\n    exact_app::export!");
    assert!(sources_in(&indented)
        .unwrap_err()
        .contains("exact_app::export!"));
    let first = "exact_app::export!(crate::Notes: notes);";
    assert_eq!(sources_in(first).unwrap(), ["notes"]);
    let twice = sources_in(&APP.replace("addNote", "notes")).unwrap_err();
    assert!(twice.contains("`notes` twice"), "{twice}");
    let second_line = format!("{APP}\nexact_app::export!(Notes: extra);\n");
    assert!(sources_in(&second_line)
        .unwrap_err()
        .contains("more than one"));
    let empty_slot = sources_in("exact_app::export!(Notes: notes, , addNote);").unwrap_err();
    assert!(empty_slot.contains("empty slot"), "{empty_slot}");
    let leading_comma = sources_in("exact_app::export!(Notes: , notes);").unwrap_err();
    assert!(leading_comma.contains("empty slot"), "{leading_comma}");
    let commented = APP.replace("\nexact_app::export!", "\n// exact_app::export!");
    let refusal = sources_in(&commented).unwrap_err();
    assert!(refusal.contains("exact_app::export!(Notes: notes, addNote);"));
    let empty = tempfile::tempdir().unwrap();
    assert!(sources(empty.path(), crate::Host::Hostless)
        .unwrap()
        .is_empty());
}

#[test]
fn export_lines_parse_and_validate_c_swift_and_kotlin() {
    // C
    assert_eq!(Language::C.sources_in(APP_C).unwrap(), ["notes", "addNote"]);
    let wrapped = APP_C.replace("notes, addNote", "\n    notes, /* first */\n    addNote,\n");
    assert_eq!(
        Language::C.sources_in(&wrapped).unwrap(),
        ["notes", "addNote"]
    );
    assert!(Language::C
        .sources_in(&APP_C.replace("addNote);", "notes);"))
        .unwrap_err()
        .contains("`notes` twice"));
    assert!(Language::C
        .sources_in(&APP_C.replace(", notes, addNote", ""))
        .unwrap_err()
        .contains("EXACT_EXPORT("));
    assert!(Language::C
        .sources_in(&APP_C.replace("EXACT_EXPORT(", "// EXACT_EXPORT("))
        .unwrap_err()
        .contains("EXACT_EXPORT("));
    assert!(Language::C
        .sources_in(&APP_C.replace("EXACT_EXPORT(", "  EXACT_EXPORT("))
        .unwrap_err()
        .contains("EXACT_EXPORT("));
    assert!(Language::C
        .sources_in(&format!("{APP_C}\nEXACT_EXPORT(Notes, extra);\n"))
        .unwrap_err()
        .contains("more than one"));
    assert!(Language::C
        .sources_in("EXACT_EXPORT(Notes, notes, , addNote);\n")
        .unwrap_err()
        .contains("empty slot"));

    // Swift
    let swift = "import ExactApp\nlet exactApp = exactExport(Notes.self, \"notes\", \"addNote\")\n";
    assert_eq!(
        Language::Swift.sources_in(swift).unwrap(),
        ["notes", "addNote"]
    );
    assert!(Language::Swift
        .sources_in(&swift.replace("\"addNote\"", "\"notes\""))
        .unwrap_err()
        .contains("`notes` twice"));
    assert!(Language::Swift
        .sources_in("let exactApp = exactExport(Notes.self)\n")
        .unwrap_err()
        .contains("exports no source"));
    assert!(Language::Swift
        .sources_in("// let exactApp = exactExport(Notes.self, \"notes\")\n")
        .unwrap_err()
        .contains("exactExport(Notes.self"));
    assert!(Language::Swift
        .sources_in("  let exactApp = exactExport(Notes.self, \"notes\")\n")
        .unwrap_err()
        .contains("exactExport(Notes.self"));
    assert!(Language::Swift
        .sources_in(&format!(
            "{swift}let exactApp = exactExport(Notes.self, \"extra\")\n"
        ))
        .unwrap_err()
        .contains("more than one"));
    assert!(Language::Swift
        .sources_in("let exactApp = exactExport(Notes.self, \"notes\", , \"addNote\")\n")
        .unwrap_err()
        .contains("empty slot"));

    // Kotlin
    let kotlin =
        "import exact.app.*\nval exactApp = exactExport(::Notes, \"notes\", \"addNote\")\n";
    assert_eq!(
        Language::Kotlin.sources_in(kotlin).unwrap(),
        ["notes", "addNote"]
    );
    assert!(Language::Kotlin
        .sources_in(&kotlin.replace("\"addNote\"", "\"notes\""))
        .unwrap_err()
        .contains("`notes` twice"));
    assert!(Language::Kotlin
        .sources_in("val exactApp = exactExport(::Notes)\n")
        .unwrap_err()
        .contains("exports no source"));
    assert!(Language::Kotlin
        .sources_in("// val exactApp = exactExport(::Notes, \"notes\")\n")
        .unwrap_err()
        .contains("exactExport(::Notes"));
    assert!(Language::Kotlin
        .sources_in("  val exactApp = exactExport(::Notes, \"notes\")\n")
        .unwrap_err()
        .contains("exactExport(::Notes"));
    assert!(Language::Kotlin
        .sources_in(&format!(
            "{kotlin}val exactApp = exactExport(::Notes, \"extra\")\n"
        ))
        .unwrap_err()
        .contains("more than one"));
    assert!(Language::Kotlin
        .sources_in("val exactApp = exactExport(::Notes, \"notes\", , \"addNote\")\n")
        .unwrap_err()
        .contains("empty slot"));
}

#[test]
fn kotlin_refuses_package_line_and_keeps_file_annotations() {
    let with_pkg = "@file:Suppress(\"UNUSED_PARAMETER\")\n\
                    package demo.notes\n\
                    import exact.app.*\n\
                    val exactApp = exactExport(::Notes, \"notes\")\n";
    let err = Language::Kotlin.sources_in(with_pkg).unwrap_err();
    assert!(err.contains("package"), "{err}");

    let annotated = "\u{feff}@file:Suppress(\"UNUSED_PARAMETER\")\n\
                     import exact.app.*\n\
                     val exactApp = exactExport(::Notes, \"notes\")\n";
    assert_eq!(Language::Kotlin.sources_in(annotated).unwrap(), ["notes"]);
}

#[test]
fn check_sources_allows_extra_sources_and_refuses_overlap_or_siblings() {
    let dir = tempfile::tempdir().unwrap();
    let declared = vec!["greeting".to_owned(), "other".to_owned()];

    // Extra sources exported for another host, preview, or widget are allowed.
    fs::write(
        dir.path().join("app.c"),
        "EXACT_EXPORT(App, greeting, iosOnly);\n",
    )
    .unwrap();
    assert_eq!(
        check_all_sources(dir.path(), Host::Hostless, &declared).unwrap(),
        vec![(Language::C, vec!["greeting".into(), "iosOnly".into()])]
    );

    // Overlap with app.ts on a plan source is refused, including through `export *`.
    fs::write(
        dir.path().join("helpers.ts"),
        "export function greeting() { return 'ts'; }\n",
    )
    .unwrap();
    fs::write(dir.path().join("app.ts"), "export * from './helpers';\n").unwrap();
    let star_overlap = check_all_sources(dir.path(), Host::Hostless, &declared).unwrap_err();
    assert_eq!(
        star_overlap,
        "app.c and app.ts both answer `greeting`. Remove it from one of them."
    );
    fs::remove_file(dir.path().join("helpers.ts")).unwrap();

    fs::write(
        dir.path().join("app.ts"),
        "export type greeting = string;\nexport function other() { return 'ts'; }\n",
    )
    .unwrap();
    assert_eq!(
        check_all_sources(dir.path(), Host::Hostless, &declared).unwrap(),
        vec![(Language::C, vec!["greeting".into(), "iosOnly".into()])]
    );

    // Sibling `.swift` or `.kt` file directly beside `app.swift` / `app.kt` is refused in one sentence.
    fs::remove_file(dir.path().join("app.c")).unwrap();
    fs::remove_file(dir.path().join("app.ts")).unwrap();
    fs::write(
        dir.path().join("app.swift"),
        "let exactApp = exactExport(Notes.self, \"greeting\")\n",
    )
    .unwrap();
    fs::write(dir.path().join("Helper.swift"), "struct Helper {}\n").unwrap();
    assert_eq!(
        check_all_sources(dir.path(), Host::Hostless, &declared).unwrap(),
        vec![(Language::Swift, vec!["greeting".into()])]
    );
    fs::remove_file(dir.path().join("Helper.swift")).unwrap();

    fs::remove_file(dir.path().join("app.swift")).unwrap();
    fs::write(
        dir.path().join("app.kt"),
        "val exactApp = exactExport(::Notes, \"greeting\")\n",
    )
    .unwrap();
    fs::write(dir.path().join("Extra.kt"), "class Extra\n").unwrap();
    assert_eq!(
        check_all_sources(dir.path(), Host::Hostless, &declared).unwrap(),
        vec![(Language::Kotlin, vec!["greeting".into()])]
    );
    fs::remove_file(dir.path().join("Extra.kt")).unwrap();

    // `c_headers` asks clang (`-MM -MG`), returning existing, missing, and symlinked headers even
    // when app.c has a syntax error, while ignoring commented-out `#include` lines.
    #[cfg(target_os = "macos")]
    {
        let outer = tempfile::tempdir().unwrap();
        let shared = outer.path().join("shared");
        let app_dir = outer.path().join("app");
        fs::create_dir_all(&shared).unwrap();
        fs::create_dir_all(&app_dir).unwrap();
        let real = shared.join("real.h");
        fs::write(&real, "#define OK 1\n").unwrap();
        let link = shared.join("link.h");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let ignored = shared.join("ignored.h");
        fs::write(&ignored, "#define IGNORED 1\n").unwrap();
        fs::write(
            app_dir.join("app.c"),
            "/* #include \"../shared/ignored.h\" */\n\
             #include /* comment */ \"../shared/link.h\"\n\
             #include \"../shared/missing.h\"\n\
             int broken( { ;;;\n\
             EXACT_EXPORT(App, greeting);\n",
        )
        .unwrap();
        let target = format!("{}-apple-darwin", std::env::consts::ARCH);
        let watched = c_headers(
            &app_dir,
            &root(),
            &target,
            &[("MACOSX_DEPLOYMENT_TARGET", "14.0")],
        );
        let canon_real = real.canonicalize().unwrap();
        let canon_ignored = ignored.canonicalize().unwrap();
        let canon_shared = shared.canonicalize().unwrap();
        assert!(watched.contains(&canon_real), "missing target: {watched:?}");
        assert!(
            watched.contains(&canon_shared.join("link.h")) || watched.contains(&link),
            "missing symlink path: {watched:?}"
        );
        assert!(
            watched.contains(&canon_shared.join("missing.h"))
                || watched.contains(&shared.join("missing.h")),
            "missing nonexistent header: {watched:?}"
        );
        assert!(
            !watched.contains(&canon_ignored),
            "commented #include should be ignored: {watched:?}"
        );
    }
}

#[test]
fn fingerprint_tracks_tool_metadata_and_wasm_clang_probe_is_concurrent_safe() {
    let dir = tempfile::tempdir().unwrap();
    let tool = dir.path().join("compiler.jar");
    let src = dir.path().join("src.kt");
    fs::write(&tool, b"v1").unwrap();
    fs::write(&src, b"class A").unwrap();

    let s1 = fingerprint(&["jvm"], &[&tool], &[src.clone()]).unwrap();
    fs::write(&tool, b"v1-longer").unwrap();
    let s2 = fingerprint(&["jvm"], &[&tool], &[src.clone()]).unwrap();
    assert_ne!(s1, s2, "tool size change must invalidate stamp");

    // Concurrent find_wasm_clang calls in the same scratch directory must not race on probe files.
    let scratch = dir.path().join("shared-scratch");
    if c::find_wasm_clang(&scratch).is_ok() {
        let handles: Vec<_> = (0..6)
            .map(|_| {
                let scratch = scratch.clone();
                std::thread::spawn(move || c::find_wasm_clang(&scratch))
            })
            .collect();
        for h in handles {
            assert!(h.join().unwrap().is_ok());
        }
    }

    // Two concurrent Package::build calls sharing one work folder serialize cleanly via lock_work.
    #[cfg(target_os = "macos")]
    {
        let app = tempfile::tempdir().unwrap();
        fs::write(app.path().join("app.c"), APP_C).unwrap();
        let shared_work = tempfile::tempdir().unwrap();
        let root_dir = root();
        let target = format!("{}-apple-darwin", std::env::consts::ARCH);
        let handles: Vec<_> = (0..4)
            .map(|_| {
                let app_path = app.path().to_path_buf();
                let work_path = shared_work.path().to_path_buf();
                let root_path = root_dir.clone();
                let target = target.clone();
                std::thread::spawn(move || {
                    let plans = app_plans();
                    let pkg = Package {
                        app: &app_path,
                        root: &root_path,
                        work: &work_path,
                        target: &target,
                        crate_type: CrateType::StaticLib,
                        env: &[("MACOSX_DEPLOYMENT_TARGET", "14.0")],
                        plans: Some(&plans),
                    };
                    pkg.build(false)
                })
            })
            .collect();
        for h in handles {
            let built = h.join().unwrap().unwrap();
            assert!(built.library.is_file());
        }
    }
}

#[test]
fn detect_all_allows_multiple_compiled_files_and_refuses_duplicate_sources() {
    let dir = tempfile::tempdir().unwrap();
    assert!(providers::detect(dir.path(), Host::Hostless)
        .unwrap()
        .is_empty());

    fs::write(dir.path().join("app.c"), "EXACT_EXPORT(App, cOnly);\n").unwrap();
    assert_eq!(
        providers::detect(dir.path(), Host::Hostless).unwrap()[0].0,
        Language::C
    );

    fs::write(dir.path().join("app.rs"), APP).unwrap();
    let found = providers::detect(dir.path(), Host::Hostless).unwrap();
    assert_eq!(
        found.iter().map(|(l, _)| *l).collect::<Vec<_>>(),
        vec![Language::Rust, Language::C]
    );
    assert_eq!(
        sources(dir.path(), crate::Host::Hostless).unwrap(),
        vec!["notes", "addNote", "cOnly"]
    );

    // Two compiled files answering the same source are refused naming both files.
    fs::write(dir.path().join("app.c"), APP_C).unwrap();
    let dup = sources(dir.path(), crate::Host::Hostless).unwrap_err();
    assert!(
        dup.contains("app.rs") && dup.contains("app.c") && dup.contains("notes"),
        "{dup}"
    );

    fs::remove_file(dir.path().join("app.rs")).unwrap();
    fs::remove_file(dir.path().join("app.c")).unwrap();

    fs::write(
        dir.path().join("app.swift"),
        "let exactApp = exactExport(Notes.self, \"notes\")\n",
    )
    .unwrap();
    let hosts = [
        Host::Macos,
        Host::Watchos,
        Host::Ios,
        Host::Android,
        Host::Web,
        Host::Linux,
        Host::Windows,
    ];
    for host in hosts {
        assert_eq!(
            detect_all_for(dir.path(), host).unwrap()[0].0,
            Language::Swift
        );
    }

    fs::remove_file(dir.path().join("app.swift")).unwrap();
    fs::write(
        dir.path().join("app.kt"),
        "val exactApp = exactExport(::Notes, \"notes\")\n",
    )
    .unwrap();
    for host in hosts {
        assert_eq!(
            detect_all_for(dir.path(), host).unwrap()[0].0,
            Language::Kotlin
        );
    }
    let swift = dir.path().join("app.swift");
    fs::write(
        &swift,
        "let exactApp = exactExport(Other.self, \"other\")\n",
    )
    .unwrap();
    let pair = detect_all_for(dir.path(), Host::Windows).unwrap_err();
    assert!(
        pair.contains("app.swift") && pair.contains("MinGW"),
        "{pair}"
    );
    assert_eq!(detect_all_for(dir.path(), Host::Linux).unwrap().len(), 2);
    assert_eq!(
        CrateType::StaticLib.artifact("x86_64-pc-windows-msvc"),
        "exact_app_code.lib"
    );
    assert_eq!(
        CrateType::StaticLib.artifact("x86_64-unknown-linux-gnu"),
        "libexact_app_code.a"
    );
}

#[test]
fn app_code_combines_on_the_desktop_and_a_source_without_an_owner_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let sources = vec!["notes".to_owned(), "addNote".to_owned()];
    let empty_manifest = serde_json::json!({"app":{"id":"dev.exact.notes","name":"Notes"}});
    fs::write(app.join("app.rs"), APP).unwrap();

    for host in [Host::Linux, Host::Windows] {
        let info = check_desktop(app, host, &empty_manifest, &sources)
            .unwrap()
            .unwrap();
        assert!(info.used);
        assert_eq!(info.owned, ["notes", "addNote"]);
        assert!(info.script_sources.is_empty());

        fs::write(app.join("delivery.json"), "{}").unwrap();
        for manifest in [
            empty_manifest.clone(),
            serde_json::json!({"rust":{"module":{"package":"notes-logic"}}}),
            serde_json::json!({"dataActor":{"sources":["notes"]}}),
        ] {
            let beside = check_desktop(app, host, &manifest, &sources)
                .unwrap()
                .unwrap();
            assert_eq!(beside.owned, ["notes", "addNote"], "{manifest}");
        }
        fs::remove_file(app.join("delivery.json")).unwrap();

        let missing = check_desktop(
            app,
            host,
            &empty_manifest,
            &["notes".to_owned(), "other".to_owned()],
        )
        .unwrap_err();
        assert!(
            missing.contains("other") && missing.contains("app.rs"),
            "{missing}"
        );
    }

    // Linux document store (`host.linux.store`) is admitted when store and app.rs own disjoint
    // sources, and refused when both claim the same source.
    let store = serde_json::json!({
        "host": { "linux": { "store": { "adapter": "fieldbook", "version": 1, "sources": ["listNotes"] } } }
    });
    let split_sources = vec!["listNotes".to_owned(), "notes".to_owned()];
    let store_ok = check_desktop(app, Host::Linux, &store, &split_sources)
        .unwrap()
        .unwrap();
    assert_eq!(store_ok.owned, vec!["notes".to_owned()]);
    assert!(store_ok.script_sources.is_empty());

    let overlap_store = serde_json::json!({
        "host": { "linux": { "store": { "adapter": "fieldbook", "version": 1, "sources": ["notes"] } } }
    });
    let overlap_err = check_desktop(app, Host::Linux, &overlap_store, &sources).unwrap_err();
    assert!(
        overlap_err.contains("app.rs")
            && overlap_err.contains("host.linux.store")
            && overlap_err.contains("notes"),
        "{overlap_err}"
    );

    let updates = serde_json::json!({"host":{"linux":{"updates":{"url":"https://a.test"}}}});
    assert!(check_desktop(app, Host::Linux, &updates, &sources)
        .unwrap()
        .is_some());
}

#[test]
fn a_grant_tells_whether_the_code_sends_and_whether_in_plain_text() {
    let app = |grant: &str| serde_json::json!({"grants": ["fs.read app:/data", grant]});
    for (grant, sends_any, plain) in [
        ("net.fetch http://127.0.0.1:4799", true, true),
        ("  net.fetch\tlocal-network", true, true),
        ("net.fetch https://notes.example", true, false),
        ("net.fetch http://notes.example", true, false),
        ("net.websocket local-network", false, false),
    ] {
        assert_eq!(sends(&app(grant)), sends_any, "{grant}");
        assert_eq!(
            plain_http(&app(grant)).map(|at| at != exact_grants::PlainHttp::NONE),
            Ok(plain),
            "{grant}"
        );
    }
    for wrong in ["net.fetch local-network development", "net.fetch nowhere"] {
        assert!(grants(&app(wrong)).unwrap_err().starts_with("app.json: "));
    }
}

#[test]
fn compiles_app_rs_to_wasm32_cdylib_and_reports_errors() {
    let app = tempfile::tempdir().unwrap();
    fs::write(app.path().join(FILE), APP).unwrap();
    let work = tempfile::tempdir().unwrap();
    let root = root();
    let plans = app_plans();
    let pkg = Package {
        app: app.path(),
        root: &root,
        work: work.path(),
        target: "wasm32-unknown-unknown",
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: Some(&plans),
    };
    let wasm = pkg.build(false).unwrap();
    assert!(fs::read(&wasm.library).unwrap().starts_with(b"\0asm"));
    let app_rs = app.path().canonicalize().unwrap().join(FILE);
    let files = wasm.files.iter().map(|file| file.canonicalize().unwrap());
    assert!(files.into_iter().any(|file| file == app_rs));

    fs::write(app.path().join(FILE), APP.replace("Ok(())", "missing")).unwrap();
    let error = pkg.build(false).err().unwrap();
    assert!(
        error.starts_with("compile app.rs:\nerror[E0425]"),
        "{error}"
    );
    assert!(error.contains("app.rs:10:"), "{error}");
}

#[cfg(target_os = "macos")]
#[test]
fn compiles_app_c_for_macos_and_wasm32_and_reports_errors() {
    let app = tempfile::tempdir().unwrap();
    fs::write(app.path().join("app.c"), APP_C).unwrap();
    let work = tempfile::tempdir().unwrap();
    let root = root();
    let plans = app_plans();
    let target = format!("{}-apple-darwin", std::env::consts::ARCH);
    let pkg = Package {
        app: app.path(),
        root: &root,
        work: work.path(),
        target: &target,
        crate_type: CrateType::StaticLib,
        env: &[("MACOSX_DEPLOYMENT_TARGET", "14.0")],
        plans: Some(&plans),
    };
    let native = pkg.build(false).unwrap();
    assert!(native.library.is_file());
    let app_c = app.path().canonicalize().unwrap().join("app.c");
    assert!(native
        .files
        .iter()
        .filter_map(|p| p.canonicalize().ok())
        .any(|p| p == app_c));

    let wasm_pkg = Package {
        app: app.path(),
        root: &root,
        work: work.path(),
        target: "wasm32-unknown-unknown",
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: Some(&plans),
    };
    let wasm = wasm_pkg.build(false).unwrap();
    assert!(fs::read(&wasm.library).unwrap().starts_with(b"\0asm"));

    // Verify exact_app.h wasm32 invariants: exact_view_read rejects NULL dst/view, double free
    // traps, host->wake calls exact.wake, and memmove handles overlapping copies under -nostdlib.
    let probe_c = r#"#include "exact_types.h"

typedef struct { int unused; } Probe;

static void on_open(Probe *app, exact_runtime *rt) {
    (void)app;
    rt->shared->host.wake(rt->shared->host.context, rt->shared->host.opening);
}

static void notes(Probe *app, exact_call *call) {
    (void)app;
    exact_view dummy = {1, {NULL, 4}};
    uint8_t buf[8] = {0};
    if (exact_view_read(NULL, 0, 0, buf)) { exact_fail(call, "E_PROBE", "null view"); return; }
    if (exact_view_read(&dummy, 0, 4, NULL)) { exact_fail(call, "E_PROBE", "null dst"); return; }
    char s[12] = "abcdef";
    memmove(s + 2, s, 4);
    if (memcmp(s, "ababcd", 6) != 0) { exact_fail(call, "E_PROBE", "memmove fwd"); return; }
    memmove(s, s + 2, 4);
    if (memcmp(s, "abcdcd", 6) != 0) { exact_fail(call, "E_PROBE", "memmove bwd"); return; }
    exact_answer_notes(call);
}

static void addNote(Probe *app, exact_call *call) {
    (void)app; (void)call;
    void *x = malloc(32);
    free(x);
    free(x);
}

EXACT_EXPORT_APP(Probe, on_open, NULL, notes, addNote);
"#;
    fs::write(app.path().join("app.c"), probe_c).unwrap();
    let probe_wasm = wasm_pkg.build(false).unwrap();
    let node_script = format!(
        r#"
import {{ readFileSync }} from 'node:fs';
const bytes = readFileSync({wasm});
let wakes = [];
let reads = 0;
const mod = new WebAssembly.Module(bytes);
const inst = new WebAssembly.Instance(mod, {{
  exact: {{
    wake(opening) {{ wakes.push(opening); }},
    read() {{ reads++; return 0; }},
  }},
}});
const mem = new Uint8Array(inst.exports.memory.buffer);
mem.set([0xAA, 0xBB, 0xCC, 0xDD], 0);
const hostPtr = inst.exports.exact_reserve(16) >>> 0;
const dv = new DataView(inst.exports.memory.buffer);
dv.setBigUint64(hostPtr, 42n, true);
dv.setUint32(hostPtr + 8, 0, true);
dv.setUint32(hostPtr + 12, 0, true);
const openPtr = inst.exports.exact_open(hostPtr) >>> 0;
if (!openPtr) throw new Error('open returned null');

function encodeTurn(recs) {{
  const out = [];
  const u32 = (n) => out.push(n & 255, (n >> 8) & 255, (n >> 16) & 255, (n >> 24) & 255);
  const f64 = (n) => {{ const b = new ArrayBuffer(8); new DataView(b).setFloat64(0, n, true); out.push(...new Uint8Array(b)); }};
  const str = (s) => {{ const u = new TextEncoder().encode(s); out.push(2); u32(u.length); out.push(...u); }};
  out.push(6); u32(recs.length);
  for (const r of recs) {{
    out.push(6); u32(r.length);
    for (const v of r) {{
      if (typeof v === 'number') {{ out.push(0); f64(v); }}
      else if (typeof v === 'boolean') {{ out.push(1, v ? 1 : 0); }}
      else if (typeof v === 'string') {{ str(v); }}
      else if (Array.isArray(v)) {{ out.push(6); u32(v.length); }}
    }}
  }}
  return new Uint8Array(out);
}}

function runTurn(recs) {{
  const enc = encodeTurn(recs);
  const base = inst.exports.exact_reserve(32 + enc.length) >>> 0;
  const mem2 = new Uint8Array(inst.exports.memory.buffer);
  const dv2 = new DataView(inst.exports.memory.buffer);
  mem2.set(enc, base + 32);
  dv2.setUint32(base, base + 32, true);
  dv2.setUint32(base + 4, enc.length, true);
  dv2.setUint32(base + 8, 0, true);
  dv2.setUint32(base + 12, 0, true);
  return inst.exports.exact_turn(openPtr, base, base + 16);
}}

if (runTurn([[1, false], [2, 1, 'notes', [], []]]) !== 0) throw new Error('probe turn failed');
if (wakes.length !== 1 || wakes[0] !== 42n) throw new Error('expected wake(42n), got ' + wakes);
if (reads !== 0) throw new Error('exact_view_read called import with NULL dst');
const head = Array.from(new Uint8Array(inst.exports.memory.buffer, 0, 4));
if (head.join(',') !== '170,187,204,221') throw new Error('address 0 overwritten: ' + head);

let trapped = false;
try {{
  runTurn([[2, 2, 'addNote', [], []]]);
}} catch (e) {{
  trapped = true;
}}
if (!trapped) throw new Error('double free did not trap');
console.log('EXACT_APP_H_OK');
"#,
        wasm = serde_json::to_string(&probe_wasm.library.to_string_lossy().as_ref()).unwrap()
    );
    let node_out = Command::new("bun")
        .args(["-e", &node_script])
        .output()
        .expect("run bun probe for exact_app.h");
    assert!(
        node_out.status.success(),
        "exact_app.h wasm probe failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&node_out.stdout),
        String::from_utf8_lossy(&node_out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&node_out.stdout).trim(),
        "EXACT_APP_H_OK"
    );

    fs::write(
        app.path().join("app.c"),
        APP_C.replace("exact_answer_notes(call);", "int x = missing; (void)x;"),
    )
    .unwrap();
    let error = pkg.build(false).err().unwrap();
    assert!(error.starts_with("compile app.c:\n"), "{error}");
    assert!(error.contains("app.c:"), "{error}");
}

#[cfg(target_os = "macos")]
#[test]
fn compiles_app_swift_reusing_exact_app_module_and_reports_errors() {
    let app = tempfile::tempdir().unwrap();
    fs::write(app.path().join("app.swift"), APP_SWIFT).unwrap();
    let work = tempfile::tempdir().unwrap();
    let root = root();
    let plans = app_plans();
    let target = format!("{}-apple-darwin", std::env::consts::ARCH);
    let pkg_old = Package {
        app: app.path(),
        root: &root,
        work: work.path(),
        target: &target,
        crate_type: CrateType::StaticLib,
        env: &[("MACOSX_DEPLOYMENT_TARGET", "13.0")],
        plans: Some(&plans),
    };
    let old_err = pkg_old.build(false).err().unwrap();
    assert!(
        old_err.contains("host.macos.minimumOS") && old_err.contains("14.0"),
        "{old_err}"
    );

    let pkg = Package {
        app: app.path(),
        root: &root,
        work: work.path(),
        target: &target,
        crate_type: CrateType::StaticLib,
        env: &[("MACOSX_DEPLOYMENT_TARGET", "14.0")],
        plans: Some(&plans),
    };
    let first = pkg.build(false).unwrap();
    assert!(first.library.is_file());
    let app_swift = app.path().canonicalize().unwrap().join("app.swift");
    assert!(first
        .files
        .iter()
        .filter_map(|p| p.canonicalize().ok())
        .any(|p| p == app_swift));

    // Verify ExactApp is reused without recompiling on an app.swift edit.
    let arch = std::env::consts::ARCH.replace("aarch64", "arm64");
    let sdk_dir = work
        .path()
        .join("swift-sdk")
        .join(format!("{arch}-apple-macos14.0"))
        .join("debug");
    let sdk_lib = sdk_dir.join("libExactApp.a");
    let sdk_stamp = sdk_dir.join("stamp");
    let before_lib = fs::metadata(&sdk_lib).unwrap().modified().unwrap();
    let before_stamp = fs::metadata(&sdk_stamp).unwrap().modified().unwrap();
    fs::write(
        app.path().join("app.swift"),
        APP_SWIFT.replace(
            "func notes() async throws {}",
            "func notes() async throws { _ = 1 }",
        ),
    )
    .unwrap();
    let second = pkg.build(false).unwrap();
    assert!(second.library.is_file());
    let after_lib = fs::metadata(&sdk_lib).unwrap().modified().unwrap();
    let after_stamp = fs::metadata(&sdk_stamp).unwrap().modified().unwrap();
    assert_eq!(
        before_lib, after_lib,
        "libExactApp.a should be reused on edit"
    );
    assert_eq!(
        before_stamp, after_stamp,
        "swift.stamp should not be rewritten on edit"
    );

    // Compile error reports app.swift location.
    fs::write(
        app.path().join("app.swift"),
        APP_SWIFT.replace(
            "func notes() async throws {}",
            "func notes() async throws { _ = missing }",
        ),
    )
    .unwrap();
    let error = pkg.build(false).err().unwrap();
    assert!(error.starts_with("compile app.swift:\n"), "{error}");
    assert!(error.contains("app.swift:"), "{error}");
}

#[test]
fn compiles_app_kt_for_jvm_reusing_exact_app_jar_and_reports_errors() {
    if check_kotlin_tools().is_err() {
        return;
    }
    let app_kt = r#"import exact.app.*

class Notes {
    fun notes() {}
    fun addNote() {}
}

val exactApp = exactExport(::Notes, "notes", "addNote")
"#;
    let app = tempfile::tempdir().unwrap();
    fs::write(app.path().join("app.kt"), app_kt).unwrap();
    let work = tempfile::tempdir().unwrap();
    let root = root();
    let plans = app_plans();
    let target = format!("{}-apple-darwin", std::env::consts::ARCH);
    let pkg = Package {
        app: app.path(),
        root: &root,
        work: work.path(),
        target: &target,
        crate_type: CrateType::StaticLib,
        env: &[],
        plans: Some(&plans),
    };
    let build = || {
        pkg.build_kotlin_jvm(
            false,
            &app.path().join("app.kt"),
            Language::Kotlin.entry_symbol(),
        )
    };
    let first = build().unwrap();
    assert!(first.library.is_file());
    assert!(work.path().join("kotlin/exact-app.jar").is_file());
    assert!(work.path().join("kotlin/exact-types.jar").is_file());
    assert!(work.path().join("kotlin/app.jar").is_file());

    // Editing app.kt reuses exact-app.jar without recompiling exact.app.
    let sdk_jar = work.path().join("kotlin-sdk/exact-app.jar");
    let before = fs::metadata(&sdk_jar).unwrap().modified().unwrap();
    fs::write(
        app.path().join("app.kt"),
        app_kt.replace("fun notes() {}", "fun notes() { val x = 1; val _ = x }"),
    )
    .unwrap();
    let second = build().unwrap();
    assert!(second.library.is_file());
    let after = fs::metadata(&sdk_jar).unwrap().modified().unwrap();
    assert_eq!(before, after, "exact-app.jar should be reused on edit");

    // `@file:` annotations compile cleanly in the default package (`ExactAppEntry`), while a
    // `package` line is refused with one sentence.
    let annotated_kt = format!("@file:Suppress(\"UNUSED_PARAMETER\")\n{app_kt}");
    fs::write(app.path().join("app.kt"), &annotated_kt).unwrap();
    let annotated = build().unwrap();
    assert!(annotated.library.is_file());
    fs::write(
        app.path().join("app.kt"),
        format!("package demo.notes\n{app_kt}"),
    )
    .unwrap();
    let pkg_err = build().err().unwrap();
    assert!(pkg_err.contains("package"), "{pkg_err}");

    // Production `exact_library_kotlin` takes the first class loader, encodes exports once, and
    // refuses any different loader or NULL loader afterwards.
    #[cfg(target_os = "macos")]
    {
        let tools = kotlin::find_kotlin_tools().unwrap();
        let harness_c = work.path().join("loader_harness.c");
        fs::write(
            &harness_c,
            r#"#include "exact_library.h"
#include <jni.h>
#include <stdio.h>
#include <string.h>
extern const exact_library *exact_library_kotlin(const exact_platform *);
static jobject make_loader(JNIEnv *env, const char *jar_a, const char *jar_b, const char *jar_c, const char *jar_d) {
    jclass file_cls = (*env)->FindClass(env, "java/io/File");
    jmethodID file_init = (*env)->GetMethodID(env, file_cls, "<init>", "(Ljava/lang/String;)V");
    jmethodID to_uri = (*env)->GetMethodID(env, file_cls, "toURI", "()Ljava/net/URI;");
    jclass uri_cls = (*env)->FindClass(env, "java/net/URI");
    jmethodID to_url = (*env)->GetMethodID(env, uri_cls, "toURL", "()Ljava/net/URL;");
    jclass url_cls = (*env)->FindClass(env, "java/net/URL");
    jobjectArray urls = (*env)->NewObjectArray(env, 4, url_cls, NULL);
    const char *jars[4] = {jar_a, jar_b, jar_c, jar_d};
    for (int i = 0; i < 4; i++) {
        jobject f = (*env)->NewObject(env, file_cls, file_init, (*env)->NewStringUTF(env, jars[i]));
        if ((*env)->ExceptionCheck(env)) return NULL;
        jobject uri = (*env)->CallObjectMethod(env, f, to_uri);
        if ((*env)->ExceptionCheck(env)) return NULL;
        jobject u = (*env)->CallObjectMethod(env, uri, to_url);
        if ((*env)->ExceptionCheck(env)) return NULL;
        (*env)->SetObjectArrayElement(env, urls, i, u);
        if ((*env)->ExceptionCheck(env)) return NULL;
    }
    jclass ucl = (*env)->FindClass(env, "java/net/URLClassLoader");
    jmethodID ucl_init = (*env)->GetMethodID(env, ucl, "<init>", "([Ljava/net/URL;Ljava/lang/ClassLoader;)V");
    jobject res = (*env)->NewObject(env, ucl, ucl_init, urls, NULL);
    return (*env)->ExceptionCheck(env) ? NULL : res;
}
int main(int argc, char **argv) {
    if (argc < 5) return 10;
    JavaVM *vm = NULL; JNIEnv *env = NULL;
    JavaVMOption opts[1] = { {"-Xcheck:jni", NULL} };
    JavaVMInitArgs args = { JNI_VERSION_1_6, 1, opts, JNI_FALSE };
    if (JNI_CreateJavaVM(&vm, (void **)&env, &args) != JNI_OK) return 11;
    jobject l1 = make_loader(env, argv[1], argv[2], argv[3], argv[4]);
    jobject l2 = make_loader(env, argv[1], argv[2], argv[3], argv[4]);
    if (!l1 || !l2) return 12;
    exact_platform p1 = { vm, l1 };
    exact_platform p2 = { vm, l2 };
    exact_platform pnull = { vm, NULL };
    const exact_library *lib1 = exact_library_kotlin(&p1);
    if (!lib1 || lib1->exports.length <= 5) return 13;
    const uint8_t *exp_ptr = lib1->exports.data;
    const exact_library *lib1_again = exact_library_kotlin(&p1);
    if (lib1_again != lib1 || lib1_again->exports.data != exp_ptr) return 14;
    if (exact_library_kotlin(&p2) != NULL) return 15;
    if (exact_library_kotlin(&pnull) != NULL) return 16;
    printf("EXACT_LIBRARY_APP_OK\n");
    return 0;
}
"#,
        )
        .unwrap();
        let harness_bin = work.path().join("loader_harness");
        let jvm_lib_dir = tools.java_home.join("lib/server");
        let mut cc = Command::new("xcrun");
        cc.args(["clang", "-std=c11", "-I"])
            .arg(root.join("app-library/abi/include"))
            .arg("-I")
            .arg(tools.java_home.join("include"))
            .arg("-I")
            .arg(tools.java_home.join("include/darwin"))
            .arg(&harness_c)
            .arg(&annotated.library)
            .arg(format!("-L{}", jvm_lib_dir.display()))
            .arg(format!("-Wl,-rpath,{}", jvm_lib_dir.display()))
            .args(["-ljvm", "-o"])
            .arg(&harness_bin);
        run(cc, "link exact_library_app loader harness").unwrap();
        let out = Command::new(&harness_bin)
            .arg(work.path().join("kotlin/exact-app.jar"))
            .arg(work.path().join("kotlin/exact-types.jar"))
            .arg(work.path().join("kotlin/app.jar"))
            .arg(&tools.stdlib_jar)
            .output()
            .unwrap();
        assert!(
            out.status.success()
                && String::from_utf8_lossy(&out.stdout).trim() == "EXACT_LIBRARY_APP_OK",
            "loader harness failed: status={:?} stdout={} stderr={}",
            out.status,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    // Compile error reports app.kt.
    fs::write(
        app.path().join("app.kt"),
        app_kt.replace("fun notes() {}", "fun notes() { missing() }"),
    )
    .unwrap();
    let error = build().err().unwrap();
    assert!(error.starts_with("compile app.kt:\n"), "{error}");
    assert!(error.contains("app.kt:"), "{error}");
}

#[test]
fn compiles_app_kt_for_wasm_reusing_exact_app_klib_and_reports_errors() {
    if kotlin::check_kotlin_wasm_tools().is_err() {
        return;
    }
    let app_kt = r#"import exact.app.*

class Notes {
    fun notes() {}
    fun addNote() {}
}

val exactApp = exactExport(::Notes, "notes", "addNote")
"#;
    let app = tempfile::tempdir().unwrap();
    fs::write(app.path().join("app.kt"), app_kt).unwrap();
    let work = tempfile::tempdir().unwrap();
    let root = root();
    let plans = app_plans();
    let pkg = Package {
        app: app.path(),
        root: &root,
        work: work.path(),
        target: "wasm32-unknown-unknown",
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: Some(&plans),
    };
    let first = pkg.build(false).unwrap();
    assert!(fs::read(&first.library).unwrap().starts_with(b"\0asm"));
    let out_dir = first.library.parent().unwrap();
    assert!(out_dir.join("exact_app_code.import-object.mjs").is_file());
    assert!(out_dir.join("exact_app_code.js-builtins.mjs").is_file());

    let stamp = work.path().join("kotlin-sdk/wasm.stamp");
    let before = fs::metadata(&stamp).unwrap().modified().unwrap();
    fs::write(
        app.path().join("app.kt"),
        app_kt.replace("fun notes() {}", "fun notes() { val x = 1; val _ = x }"),
    )
    .unwrap();
    let second = pkg.build(false).unwrap();
    assert!(fs::read(&second.library).unwrap().starts_with(b"\0asm"));
    let after = fs::metadata(&stamp).unwrap().modified().unwrap();
    assert_eq!(
        before, after,
        "exact_app_wasm klib should be reused on edit"
    );

    fs::write(
        app.path().join("app.kt"),
        app_kt.replace("fun notes() {}", "fun notes() { missing() }"),
    )
    .unwrap();
    let error = pkg.build(false).err().unwrap();
    assert!(error.starts_with("compile app.kt:\n"), "{error}");
    assert!(error.contains("app.kt:"), "{error}");
}

#[test]
fn kotlin_dev_worker_desugars_templates_and_lambdas_reports_d8_errors_and_restarts_after_death() {
    if check_kotlin_tools().is_err() {
        return;
    }
    let sdk = std::env::var_os("ANDROID_HOME")
        .or_else(|| std::env::var_os("ANDROID_SDK_ROOT"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Android/sdk")));
    let Some(sdk) = sdk.filter(|p| p.is_dir()) else {
        return;
    };
    let mut d8_jars: Vec<PathBuf> = fs::read_dir(sdk.join("build-tools"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join("lib/d8.jar"))
        .filter(|p| p.is_file())
        .collect();
    d8_jars.sort();
    let Some(d8_jar) = d8_jars.pop() else {
        return;
    };
    let dexdump = d8_jar.parent().unwrap().parent().unwrap().join("dexdump");
    let mut android_jars: Vec<PathBuf> = fs::read_dir(sdk.join("platforms"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join("android.jar"))
        .filter(|p| p.is_file())
        .collect();
    android_jars.sort();
    let Some(android_jar) = android_jars.pop() else {
        return;
    };

    // Exercises string templates (`"Hello, $who!"`), SAM lambda (`Runnable`), and Kotlin lambda
    // (`.map { ... }`) in the default package (`ExactAppEntry`).
    let app_kt = r#"import exact.app.*

class UserHelper {
    fun format(who: String): String {
        var tag = ""
        val run = Runnable { tag = "ok" }
        run.run()
        val parts = listOf(who, tag).map { it.uppercase() }
        return "Hello, ${parts.joinToString(":")}!"
    }
}

class Notes {
    fun greeting(): String = UserHelper().format("greeting")
}

val exactApp = exactExport(::Notes, "greeting")
"#;
    let app = tempfile::tempdir().unwrap();
    fs::write(app.path().join("app.kt"), app_kt).unwrap();
    let work = tempfile::tempdir().unwrap();
    let root = root();
    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let str_ty = b.primitive(exact_plan::TypeKind::String);
    b.source("greeting", &[], str_ty);
    let plans = ContractPlans::from_plan(b.finish().unwrap());
    let mut worker = KotlinDevCompiler::start(&root, work.path(), &d8_jar, &android_jar).unwrap();

    // 1. Compile at Exact's lowest Android API level (29) and prove D8 desugared both string
    // templates and lambdas (zero invoke-custom / StringConcatFactory / LambdaMetafactory).
    let dex_dir = work.path().join("dex-out");
    let (dex, _) = worker
        .compile_dex(app.path(), &plans, 29, &dex_dir)
        .unwrap();
    assert!(dex.is_file());
    if dexdump.is_file() {
        let dump = Command::new(&dexdump)
            .args(["-d"])
            .arg(&dex)
            .output()
            .unwrap();
        assert!(dump.status.success());
        let disasm = String::from_utf8_lossy(&dump.stdout);
        assert!(
            !disasm.contains("invoke-custom"),
            "classes.dex must not contain un-desugared invoke-custom:\n{disasm}"
        );
        assert!(
            !disasm.contains("StringConcatFactory"),
            "classes.dex must not reference StringConcatFactory:\n{disasm}"
        );
        assert!(
            !disasm.contains("LambdaMetafactory"),
            "classes.dex must not reference LambdaMetafactory:\n{disasm}"
        );
        assert!(
            disasm.contains("UserHelper") && disasm.contains("ExactAppEntry"),
            "expected compiled classes in classes.dex"
        );
    }

    // 2. Verify AppCodeKotlinDev.kt compiles against android.jar with ChildFirstDexLoader
    // subclassing PathClassLoader and overriding loadClass(String, Boolean).
    let tools = kotlin::find_kotlin_tools().unwrap();
    let loader_dir = work.path().join("loader-test");
    fs::create_dir_all(&loader_dir).unwrap();
    let stubs_kt = loader_dir.join("Stubs.kt");
    fs::write(
        &stubs_kt,
        r#"package exact.android
import android.content.Context
class AuthFenceWaker
object AppCodeNative { fun install(h: Long, p: String?, cl: ClassLoader, w: AuthFenceWaker, t: Long) = true }
fun editedAppCode(context: Context): String? = null
"#,
    )
    .unwrap();
    let loader_jar = loader_dir.join("loader.jar");
    let kt_dev =
        root.join("android/hybrid/app/src/main/java/exact/android/appcode/AppCodeKotlinDev.kt");
    let sep = if cfg!(windows) { ";" } else { ":" };
    let mut kc = Command::new(&tools.java);
    kc.args(["-cp"])
        .arg(&tools.compiler_jar)
        .args([
            "org.jetbrains.kotlin.cli.jvm.K2JVMCompiler",
            "-no-stdlib",
            "-no-reflect",
            "-cp",
            &format!(
                "{}{sep}{}",
                tools.stdlib_jar.display(),
                android_jar.display()
            ),
        ])
        .arg("-d")
        .arg(&loader_jar)
        .arg(&kt_dev)
        .arg(&stubs_kt);
    run(kc, "compile AppCodeKotlinDev against android.jar").unwrap();
    let javap = tools.java_home.join("bin/javap");
    let inspect = Command::new(&javap)
        .args(["-p", "-cp"])
        .arg(format!(
            "{}{sep}{}",
            loader_jar.display(),
            android_jar.display()
        ))
        .arg("exact.android.ChildFirstDexLoader")
        .output()
        .unwrap();
    let sig = String::from_utf8_lossy(&inspect.stdout);
    assert!(
        inspect.status.success()
            && sig.contains("extends dalvik.system.PathClassLoader")
            && sig.contains("loadClass(java.lang.String, boolean)"),
        "unexpected ChildFirstDexLoader signature:\nstdout={sig}\nstderr={}",
        String::from_utf8_lossy(&inspect.stderr)
    );

    // 3. D8's own diagnostic reaches the caller (min_api = 0 triggers D8's DiagnosticsHandler).
    let d8_err = worker
        .compile_dex(app.path(), &plans, 0, &dex_dir)
        .unwrap_err();
    assert!(
        d8_err.contains("compile app.kt:") && d8_err.to_lowercase().contains("api"),
        "expected D8 diagnostic in error, got: {d8_err}"
    );

    // 4. Killing the worker process transparently restarts it on the next edit.
    worker.kill_for_test();
    fs::write(
        app.path().join("app.kt"),
        app_kt.replace("Hello,", "Restarted,"),
    )
    .unwrap();
    let (dex2, _) = worker
        .compile_dex(app.path(), &plans, 29, &dex_dir)
        .unwrap();
    assert!(dex2.is_file());
}

#[test]
fn services_need_is_empty_when_compiled_code_uses_no_service() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("Cargo.toml"),
        "[dependencies]\nitoa = \"1\"\n",
    )
    .unwrap();
    fs::create_dir_all(app.path().join("assets")).unwrap();
    fs::write(app.path().join("assets/logo.txt"), "hello").unwrap();
    fs::write(
        app.path().join("app.ts"),
        "export function tsRefresh() { return 'ok'; }\n",
    )
    .unwrap();
    // Comments and string literals mentioning services must not pull any host service in.
    fs::write(
        app.path().join("app.rs"),
        r##"use exact_app::Error;

// secrets::read("tok") files::dirs() sleep(1) background::register("x") life::state()
/* exact_app::life() EXACT_SECRET_READ */
exact_app::export!(PureApp: greet);

#[derive(Default)]
struct PureApp;

impl PureApp {
    async fn greet(&self) -> Result<String, Error> {
        let _note = "secrets::read files::dirs sleep(1) background::register life::state";
        let _raw = r#"exact_app::secrets exact_app::background"#;
        Ok("plain".into())
    }
}
"##,
    )
    .unwrap();
    let manifest = serde_json::json!({
        "app": { "id": "dev.exact.pure", "name": "Pure" },
        "grants": ["secret.keep ts_token", "background.sync"],
        "background_tasks": [{ "id": "sync", "kind": "refresh", "handler": "tsRefresh" }]
    });
    assert_eq!(
        services_need(app.path(), &manifest, crate::Host::Hostless),
        ServicesNeed::default()
    );
    check_service_grants(app.path(), &serde_json::Value::Null, Host::Ios).unwrap();
    check_service_grants(app.path(), &serde_json::Value::Null, Host::Android).unwrap();
    check_service_grants(app.path(), &serde_json::Value::Null, Host::Web).unwrap();
}

#[test]
fn services_need_detects_each_service_precisely_across_languages() {
    let manifest = serde_json::json!({});

    // Rust helper module under src/ activates only the service it calls.
    let rs = tempfile::tempdir().unwrap();
    fs::write(
        rs.path().join("app.rs"),
        "mod helper;\nexact_app::export!(A: ping);\n#[derive(Default)] struct A;\n",
    )
    .unwrap();
    fs::create_dir_all(rs.path().join("src")).unwrap();
    fs::write(
        rs.path().join("src/helper.rs"),
        "pub async fn go() { let _ = exact_app::files::dirs().await; }\n",
    )
    .unwrap();
    assert_eq!(
        services_need(rs.path(), &manifest, crate::Host::Hostless),
        ServicesNeed {
            files: true,
            ..Default::default()
        }
    );

    // Exported background_tasks handler activates background even without calling background::*.
    let bg_manifest = serde_json::json!({
        "background_tasks": [{ "id": "sync", "kind": "refresh", "handler": "ping" }]
    });
    assert!(services_need(rs.path(), &bg_manifest, crate::Host::Hostless).background);

    // C, Swift, and Kotlin each activate only the service they use.
    let c = tempfile::tempdir().unwrap();
    fs::write(
        c.path().join("app.c"),
        "/* EXACT_SECRET_READ */\nEXACT_EXPORT(a, b, c, d, \"t\")\nint f() { return EXACT_TIMER_SET; }\n",
    )
    .unwrap();
    assert_eq!(
        services_need(c.path(), &manifest, crate::Host::Hostless),
        ServicesNeed {
            timers: true,
            ..Default::default()
        }
    );

    let swift = tempfile::tempdir().unwrap();
    fs::write(
        swift.path().join("app.swift"),
        "let exactApp = exactExport(A.self, \"s\")\nfunc f() async throws { _ = try await Secrets.read(\"k\") }\n",
    )
    .unwrap();
    assert_eq!(
        services_need(swift.path(), &manifest, crate::Host::Hostless),
        ServicesNeed {
            secrets: true,
            ..Default::default()
        }
    );

    let kt = tempfile::tempdir().unwrap();
    fs::write(
        kt.path().join("app.kt"),
        "val exactApp = exactExport(::A, \"l\")\nsuspend fun f() { Life.state() }\n",
    )
    .unwrap();
    assert_eq!(
        services_need(kt.path(), &manifest, crate::Host::Hostless),
        ServicesNeed {
            life: true,
            ..Default::default()
        }
    );
}

#[test]
fn each_provider_exports_only_its_own_deal() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(
        root.join("app.json"),
        r#"{"packages":["local/deck","local/hand"]}"#,
    )
    .unwrap();
    for name in ["deck", "hand"] {
        let folder = root.join("modules").join(name);
        fs::create_dir_all(&folder).unwrap();
        fs::write(
            folder.join("module.contract"),
            "module:\n  read deal() -> number\n",
        )
        .unwrap();
        fs::write(folder.join("app.rs"), "exact_app::export!(Deck: deal);\n").unwrap();
    }
    assert_eq!(
        sources(root, crate::Host::Hostless).unwrap(),
        ["local/deck.deal", "local/hand.deal"]
    );
}

#[test]
fn stream_descriptors_are_exported_by_each_low_level_binding() {
    let mut plans = app_plans();
    plans
        .provider_sources
        .insert("notes".into(), codegen::ProviderSource::Recent(2));
    let export = direct::ExportDecl {
        app_type: Some("Notes".into()),
        sources: vec!["notes".into()],
        ..Default::default()
    };
    let surface = Default::default();
    let ir = ir::build(&plans, &export, &surface).unwrap();
    for (lang, code) in [
        ("C", codegen_c::render_c(&ir).unwrap()),
        ("C++", codegen_cpp::render_cpp(&ir, &export)),
        (
            "Zig",
            codegen_zig::generate_zig_files(&plans, &export, &surface)
                .unwrap()
                .1,
        ),
        (
            "Laser S",
            codegen_laser::generate_laser_files(&plans, &export, &surface, Default::default(), "")
                .unwrap()
                .bridge_c,
        ),
        (
            "Blood",
            codegen_blood::generate_blood_files(&plans, &export, &surface, &Default::default(), "")
                .unwrap()
                .bridge_c,
        ),
    ] {
        assert!(code.contains("recent/2"), "{lang}");
    }
}
