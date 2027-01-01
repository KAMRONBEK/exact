use super::*;
use exact_plan::collection::{Admission, CollectionPlan};

const OPTIONS: Options = Options {
    simulator: true,
    development: false,
    reference: false,
};

const ACCOUNT_REQUIRED: &str =
    "Sign-in on iOS requires an account partition for origin collections. \
    Keep the same id, fields and order. Add `partition account keep-sealed` after `order`. \
    Declare an `exactAccount()` resource in the root component and configure `oauth2-pkce` in the `auth` block of `app.json`.";

const ORIGIN: &str = r#"type Note = {
  id: string,
  title: string,
}
collection notes: Note key id origin:
  order (id)
component App:
  view:
    column:
      list virtualized=true height=384 estimated-item-height=48:
        for n in notes:
          row height=48:
            text n.title
"#;

const SERVED: &str = r#"type Product = {
  id: number,
  title: string,
}
source products() -> Product[]:
  url "https://products.example/items"
collection items: Product key id from products():
  order (id)
component App:
  view:
    list virtualized=true height=384 estimated-item-height=48:
      for item in items:
        row height=48:
          text item.title
"#;

struct App(PathBuf);

impl App {
    fn new(name: &str, text: &str) -> Self {
        let target = std::env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| "target".into());
        Self::in_directory(&root().join(target), name, text)
    }

    fn in_directory(parent: &Path, name: &str, text: &str) -> Self {
        fs::create_dir_all(parent).unwrap();
        let dir = parent.join(format!("origin-test-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        fs::write(dir.join("app.contract"), text).unwrap();
        Self(dir)
    }

    fn with_sign_in(self) -> Self {
        fs::copy(
            root().join("contract/tests/fixtures/account/app.json"),
            self.0.join("app.json"),
        )
        .unwrap();
        self
    }

    fn source(&self) -> PathBuf {
        self.0.join("app.contract")
    }
}

impl Drop for App {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn refuse(error: Failure, path: &Path, (line, column): (usize, usize), expected: &str) {
    assert_eq!(
        error.to_string(),
        format!("{}:{line}:{column}: {expected}", path.display())
    );
    let Failure::Findings(findings) = error else {
        panic!("{error}");
    };
    let [finding] = findings.as_slice() else {
        panic!("{findings:?}");
    };
    assert_eq!(finding.message, expected);
    let range = finding.range.as_ref().unwrap();
    assert_eq!(Path::new(&range.file), path);
    assert_eq!((range.line, range.column), (line, column));
    let text = fs::read_to_string(path).unwrap();
    assert_eq!(&text[range.start..range.end], "collection");
}

fn no_catalogue(_: bool) -> Result<PathBuf> {
    panic!("a refused publication must not prepare a catalogue");
}

fn refuse_publication(source: &Path, declaration: &Path, at: (usize, usize), expected: &str) {
    for development in [false, true] {
        let options = Options {
            development,
            ..OPTIONS
        };
        let error = build_preparing(options, source, no_catalogue).unwrap_err();
        refuse(error, declaration, at, expected);
    }
}

#[test]
fn notebook_admits_its_origin_envelope_for_apple_selection() {
    let app = root().join("apps/notes/fixtures/local");
    let source = app.join("app.contract");
    let (_, selected) = origin::compile_for_build(
        None,
        &source,
        origin::Target::Standalone(&app, false),
        false,
        |errors| contract::format_compile_errors(&errors).into(),
    )
    .unwrap();
    let selected = selected.unwrap();
    let decoded = CollectionPlan::decode(&selected.envelope, Admission::Open).unwrap();
    assert!(selected.check_view(false, true).is_err());
    selected.check_view(true, true).unwrap();
    assert_eq!(decoded.declaration().name, "notes");
    assert!(!selected.archive.code.shared_derives);
    assert_eq!(
        decoded.plan().app_id,
        contract::Manifest::read(&app).unwrap().id
    );
}

fn health_app(name: &str, source: &str, mut manifest: serde_json::Value) -> App {
    let app = App::new(name, source);
    if manifest["app"].is_null() {
        manifest["app"] = serde_json::json!({"id":"org.exact.health","name":"Health"});
    }
    manifest["host"] = serde_json::json!({"ios":{"minimumOS":"18.0"}});
    manifest["frame_health"] = serde_json::json!({"mode":"core"});
    fs::write(app.0.join("app.json"), manifest.to_string()).unwrap();
    app
}

#[test]
fn frame_health_refuses_shared_and_reference_hosts_before_compiling() {
    let app = health_app(
        "shared-health",
        "component App:\n  view:\n    text \"Hello\"\n",
        serde_json::json!({}),
    );
    for (action, reference) in [
        (BuildAction::Link, true),
        (BuildAction::LinkOwn(core_product::Own::DynamicCore), false),
        (BuildAction::ModuleHost(&app.0, false), false),
    ] {
        let err = Options {
            reference,
            ..OPTIONS
        }
        .link_standalone("shared-health", &app.source(), action)
        .unwrap_err();
        assert!(err.to_string().contains("frame_health"), "{err}");
    }
}

#[test]
fn frame_health_requires_the_app_window_delegate() {
    let fixture = root().join("contract/tests/fixtures/account");
    let account = fs::read_to_string(fixture.join("app.contract")).unwrap();
    let manifest = serde_json::from_slice(&fs::read(fixture.join("app.json")).unwrap()).unwrap();
    for app in [
        health_app("local-health", ORIGIN, serde_json::json!({})),
        health_app("account-health", &account, manifest),
    ] {
        let result = origin::compile_for_build(
            None,
            &app.source(),
            origin::Target::Standalone(&app.0, false),
            true,
            |errors| contract::format_compile_errors(&errors).into(),
        );
        let err = result.err().expect("collection admitted frame_health");
        let message = err.to_string();
        assert!(
            message.contains("frame_health") && message.contains("off"),
            "{message}"
        );
    }
}

#[test]
fn an_account_collection_links_the_text_fallback_without_the_file_reader() {
    let source = include_str!("../../../../contract/tests/fixtures/account/app.contract")
        .replace(
            "type Note",
            "type Page = { canShareFiles: bool }\ntype Note",
        )
        .replace(
            "  view:",
            r#"  resource page = exactPage() as shape Page
  action send:
    if page.canShareFiles:
      share(files=["app:/data/words.csv"])
    else:
      share(text="Words")
  view:"#,
        )
        .replace(
            "    column:",
            "    column:\n      button \"Share\" press=send",
        );
    let app = App::new("account-share", &source).with_sign_in();
    let compiled = contract::compile_path_collection_mapped(&app.source()).unwrap();
    let plan = compiled.plan.plan();
    let commands = sharing::select(plan, false, true, false).unwrap();
    assert!(commands.share);
    assert!(!commands.share_files);
    assert!(!delivery::ios_needs(plan).contains("host.ios.v1.share_files"));
}

#[test]
fn standalone_ios_selects_local_rows_without_account_links() {
    use crate::selection::OriginCollection::{Flat, Projected};
    let source = include_str!("../../tests/origin/outbox.contract");
    for (order, archive) in [("id desc", Projected), ("id", Flat)] {
        let app = App::new("outbox", &source.replace("id desc", order));
        fs::write(
            app.0.join("app.json"),
            r#"{"app":{"id":"com.example.sample","name":"Sample"},"host":{"ios":{}}}"#,
        )
        .unwrap();
        let manifest = contract::Manifest::read(&app.0).unwrap();
        for options in [Options::development(true), Options::release(false)] {
            let (own, product) = account_origin::tests::admit_origin(
                &app.0,
                &manifest,
                BuildAction::LinkPath {
                    core: true,
                    out: None,
                },
                options,
                false,
            )
            .unwrap();
            assert!(!own.is_core());
            let origin = product.origin.unwrap();
            assert!(origin.account.is_none());
            assert_eq!(origin.archive.collection, archive);
            let opened = CollectionPlan::decode(&origin.envelope, Admission::Open).unwrap();
            assert_eq!(opened.plan().app_id, "com.example.sample");
            assert!(opened.account_partition().is_none());
        }
    }
}

#[test]
fn sign_in_requires_a_partition_even_with_no_account_calls() {
    let app = App::new("other-origin", &ORIGIN.replace("notes", "journal")).with_sign_in();
    let source = app.source();
    refuse_publication(&source, &source, (5, 1), ACCOUNT_REQUIRED);
}

/// `source` with a column that reports its size.
fn sized(source: &str) -> String {
    source
        .replace("  view:", "  state wide = 0\n  action sized(width: number, height: number):\n    wide = width\n  view:")
        .replace("    column:", "    column resize=sized:")
}

#[test]
fn local_origin_refuses_what_its_archive_lacks_at_the_collection() {
    let child = |node: &str| ORIGIN.replace("    column:", &format!("    column:\n      {node}"));
    let editor = |attributes: &str, call: &str| {
        let field = format!(r#"input id="note" bind=draft aria-label="Note"{attributes}"#);
        child(&format!("{field}\n      button \"Show\" press=show")).replace(
            "  view:",
            &format!("  state draft = \"\"\n  action show:\n    {call}\n  view:"),
        )
    };
    let routed = ORIGIN.replace(
        "component App:",
        "routes nav:\n  home \"/\"\n  detail \"/detail\"\ncomponent App:",
    );
    let guard = routed.replace("    column:", "    column navigationBack=\"back\":");
    let dialogs = "alerts, dialogs or Back guards";
    for (name, text, lacks) in [
        (
            "dialog",
            child(r#"dialog id="review" aria-label="Review""#),
            dialogs,
        ),
        (
            "alert",
            child(r#"view role="alertdialog" aria-label="Confirm""#),
            dialogs,
        ),
        ("command", editor("", r#"showModal("review")"#), dialogs),
        (
            "focus",
            editor("", r#"focus("note")"#),
            "`focus` or `blur` commands",
        ),
        ("blur", editor("", "blur()"), "`focus` or `blur` commands"),
        (
            "autofocus",
            editor(" autofocus=true", "draft = \"\""),
            "`autofocus`",
        ),
        (
            "submit",
            editor(" submit=show", "draft = \"\""),
            "a field's `submit` handler",
        ),
        (
            "switch",
            child(r#"input type="checkbox" role="switch" aria-label="Done""#),
            "a checkbox with `switch` or `role=\"switch\"`",
        ),
        (
            "shortcut",
            child(r#"button "Save" aria-keyshortcuts="Meta+S""#),
            "`aria-keyshortcuts`",
        ),
        (
            "remote",
            ORIGIN
                .replace(
                    "component App:",
                    "source remote() -> Note:\n  url \"https://example.org/note\"\ncomponent App:",
                )
                .replace("  view:", "  resource item = remote()\n  view:"),
            "HTTP requests",
        ),
        (
            "image",
            child(r#"image "https://example.org/picture.png" alt="Cover" width=22 height=22"#),
            "images or vector drawings",
        ),
        (
            "frames",
            child("text `${frames.late}`").replace(
                "component App:",
                "type Frames = { late: number }\ncomponent App:\n  resource frames = exactFrames() as shape Frames",
            ),
            "`exactFrames()`",
        ),
        (
            "page",
            ORIGIN
                .replace(
                    "component App:",
                    "type Page = { visibilityState: string }\ncomponent App:",
                )
                .replace(
                    "  view:",
                    "  resource page = exactPage() as shape Page\n  view:",
                ),
            "`exactPage()`",
        ),
        ("guard", guard, dialogs),
        (
            "sized",
            sized(ORIGIN),
            "`resize`, `intersect` or `truncationchange`",
        ),
    ] {
        let app = App::new(name, &text);
        let source = app.source();
        let compiled = contract::compile_path_collection_mapped(&source).unwrap();
        let error = origin::admit_ios_collection(&source, compiled)
            .err()
            .expect(name);
        let expected = format!("A local iOS collection does not support {lacks}. Remove the unsupported feature or build without the collection.");
        refuse(error, &source, (5, 1), &expected);
        refuse_publication(&source, &source, (5, 1), &expected);
    }
}

#[test]
fn the_origin_registry_selects_geometry_used_only_by_a_write_argument() -> Result<()> {
    let app = App::new(
        "write-geometry",
        include_str!("../../tests/origin/write-geometry.contract"),
    );
    let source = app.source();
    let ((plan, _), selected) = origin::compile_for_build(
        None,
        &source,
        origin::Target::Standalone(&app.0, false),
        true,
        |errors| contract::format_compile_errors(&errors).into(),
    )?;
    let selected = selected.ok_or("the fixture must admit the origin collection")?;
    let inner = plan.encode();
    assert!(
        crate::selection::required_links(&inner)?.geometry.is_none(),
        "the ordinary plan must not need geometry"
    );
    let ((header, swift), _) = crate::selection::swift_origin_registry(&selected.envelope)?;
    assert!(
        header.contains("void exact_links_geometry(void *);"),
        "{header}"
    );
    assert!(swift.contains("exact_links_geometry(links)"), "{swift}");
    Ok(())
}

#[test]
fn the_origin_registry_selects_a_clock_used_only_by_a_write_argument() -> Result<()> {
    let original = include_str!("../../tests/origin/default-order/app.contract");
    let add = "notes.add(Note(title=draft))";
    assert_eq!(original.matches(add).count(), 1);
    let changed = original.replace(add, "notes.add(Note(title=performanceNow().toString()))");
    for (name, source, uses_clock) in [
        ("flat-clock-free", original, false),
        ("flat-clock", &changed, true),
    ] {
        let app = App::new(name, source);
        let (_, selected) = origin::compile_for_build(
            None,
            &app.source(),
            origin::Target::Standalone(&app.0, false),
            true,
            |errors| contract::format_compile_errors(&errors).into(),
        )?;
        let selected = selected.ok_or("the fixture must admit the origin collection")?;
        let ((header, _), _) = crate::selection::swift_origin_registry(&selected.envelope)?;
        assert_eq!(
            header.contains("exact_origin_view_open_monotonic"),
            uses_clock
        );
        assert!(!header.contains("exact_origin_view_open_clocked"));
    }
    Ok(())
}

#[test]
fn an_origin_fixture_creates_its_missing_build_directory() {
    let parent = App::new("fixture-parent", "");
    let build = parent.0.join("fresh/build");
    assert!(!build.exists());
    let app = App::in_directory(&build, "fixture", ORIGIN);
    assert_eq!(fs::read_to_string(app.source()).unwrap(), ORIGIN);
}

#[test]
fn an_origin_refusal_keeps_its_sentence_when_the_location_compile_fails() {
    let app = App::new("missing-location", ORIGIN);
    let source = app.source();
    let contract::PortCompiled::Collection(compiled) =
        contract::compile_path_ported(&source).unwrap()
    else {
        panic!("the fixture must select a collection envelope");
    };
    let (_, selected) = origin::Origin::select(
        &source,
        origin::Target::Standalone(&app.0, false),
        compiled,
        |_| None,
    )
    .unwrap();
    let error = selected.account_required(&source);
    assert_eq!(
        error.to_string(),
        format!("{}: {ACCOUNT_REQUIRED}", source.display())
    );
    let Failure::Findings(findings) = error else {
        panic!("{error}");
    };
    assert_eq!(findings.len(), 1);
    assert!(findings[0].range.is_none());
}

#[test]
fn an_origin_refusal_prints_the_compilers_byte_column_after_a_bom() {
    let (shape, declaration) = ORIGIN.split_at(ORIGIN.find("collection").unwrap());
    let (collection, component) = declaration.split_at(declaration.find("component").unwrap());
    let app = App::new(
        "byte-column",
        &format!("\u{feff}{collection}{shape}{component}"),
    )
    .with_sign_in();
    let source = app.source();
    let Err(diagnostic) = contract::compile_path_mapped(&source) else {
        panic!("the unported compiler must locate the collection");
    };
    assert_eq!(diagnostic.id, "lower-collection-port");
    assert_eq!((diagnostic.span.line, diagnostic.span.col), (1, 4));
    assert!(diagnostic
        .to_string()
        .starts_with(&format!("{}:1:4", source.display())));
    refuse_publication(&source, &source, (1, 4), ACCOUNT_REQUIRED);
}

#[test]
fn a_collection_declaration_in_a_string_leaves_the_plan_ordinary() {
    let app = App::new(
        "literal",
        "component App\n  view\n    text \"collection notes: Note key id origin\"\n",
    );
    let source = app.source();
    let (ordinary, ordinary_map) = contract::compile_path_mapped(&source).unwrap();
    let (selected, selected_map) = origin::compile(
        &source,
        origin::Target::Standalone(&app.0, false),
        |errors| contract::format_compile_errors(&errors).into(),
    )
    .unwrap();
    let bytes = ordinary.encode();
    assert_eq!(selected.encode(), bytes);
    assert_eq!(selected_map.json(&bytes), ordinary_map.json(&bytes));
}

#[test]
fn a_served_collection_names_the_missing_apple_carrier() {
    let app = App::new("served", SERVED);
    let source = app.source();
    refuse_publication(
        &source,
        &source,
        (7, 1),
        "Apple builds do not yet carry the served collection `items`.",
    );
}

#[test]
fn a_collection_refusal_points_to_its_imported_declaration() {
    let app = App::new(
        "imported",
        "use App from \"./rows.contract\"\ncomponent Root\n  view\n    App()\n",
    )
    .with_sign_in();
    let declaration = app.0.join("rows.contract");
    fs::write(&declaration, ORIGIN).unwrap();
    refuse_publication(&app.source(), &declaration, (5, 1), ACCOUNT_REQUIRED);
}

#[test]
fn a_resident_app_source_refuses_its_collection_before_publication() {
    let app = App::new("resident", ORIGIN);
    let source = app.source();
    let out = app.0.join("out");
    let expected = "Apple's resident host does not yet carry the collection `notes`. Run `exact build ios --sdk simulator` and install its bundle with `xcrun simctl install booted <bundle>`.";
    refuse(
        resident::Resident::preflight("origin", &app.0).unwrap_err(),
        &source,
        (5, 1),
        expected,
    );
    let error = build_resident_from("origin", &out, &source).err().unwrap();
    refuse(error, &source, (5, 1), expected);
    assert!(!out.exists());
}

fn canvas_source() -> String {
    ORIGIN.replace(
        "    column:\n",
        "    column:\n      canvas surface=rectangle(36, \"#d02020\") width=160 height=32\n",
    )
}

#[test]
fn a_canvas_control_without_a_data_crate_admits_its_origin_collection() {
    let app = App::new("canvas-control", &canvas_source());
    let source = app.source();
    let compiled = contract::compile_path_collection_mapped(&source).unwrap();
    origin::admit_ios_collection(&source, compiled).unwrap();
}

#[test]
fn a_canvas_product_refuses_its_collection_before_drawing() {
    let app = App::new("canvas", &canvas_source());
    let data = app.0.join("data");
    fs::create_dir(&data).unwrap();
    // Drawer discovery would refuse this manifest before it could build.
    fs::write(data.join("Cargo.toml"), "not a Cargo package").unwrap();
    let source = app.source();
    refuse_publication(
        &source,
        &source,
        (5, 1),
        "Apple Canvas products do not yet carry the collection `notes`.",
    );
}

#[test]
fn the_incremental_core_product_refuses_its_collection_before_linking() {
    let app = App::new("core", ORIGIN);
    let source = app.source();
    for development in [false, true] {
        let options = Options {
            development,
            ..OPTIONS
        };
        let error = app_product_at(
            options,
            ("origin", &source),
            true,
            false,
            None,
            BuildAction::LinkOwn(core_product::Own::Core),
            None,
        )
        .unwrap_err();
        refuse(
            error,
            &source,
            (5, 1),
            "The Apple incremental-core product does not yet carry the collection `notes`.",
        );
    }
}

#[test]
fn the_compiler_refuses_a_second_collection_before_apple_selection() {
    let app = App::new(
        "multiple",
        &ORIGIN.replace(
            "component App:",
            "collection archived: Note key id origin:\n  order (id)\ncomponent App:",
        ),
    );
    let source = app.source();
    let Err(errors) = contract::compile_path_ported(&source) else {
        panic!("the compiler must refuse a second collection");
    };
    let error = &errors[0];
    assert_eq!(error.id, "type-collection-count");
    assert_eq!(error.file.as_deref(), Some(source.as_path()));
    assert_eq!((error.span.line, error.span.col), (7, 1));
    assert!(error.message.contains("`notes`") && error.message.contains("`archived`"));
    let actual = build_preparing(OPTIONS, &source, no_catalogue)
        .unwrap_err()
        .to_string();
    assert!(
        actual.contains("type-collection-count") && actual.contains("`archived`"),
        "{actual}"
    );
}

#[test]
fn an_ios_build_refuses_the_reached_package_where_it_is_used() {
    let app = App::new(
        "module-target",
        include_str!(
            "../../../../contract/cli/tests/fixtures/standard_modules/desktop-shell.contract"
        ),
    );
    let declaration =
        include_str!("../../../../contract/cli/tests/fixtures/standard_modules/desktop-shell.json");
    let declared: serde_json::Value = serde_json::from_str(declaration).unwrap();
    let name = declared["name"].as_str().unwrap();
    let pkg_dir = app.0.join("library");
    fs::create_dir_all(&pkg_dir).unwrap();
    fs::write(
        app.0.join("package.json"),
        serde_json::json!({"workspaces": ["library"], "dependencies": {name: "workspace:*"}})
            .to_string(),
    )
    .unwrap();
    fs::write(
        pkg_dir.join("package.json"),
        serde_json::json!({"name": name, "version": "1.0.0", "exports": "./exact.json"})
            .to_string(),
    )
    .unwrap();
    fs::write(pkg_dir.join("exact.json"), declaration).unwrap();
    let link = app.0.join("node_modules").join(name);
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    crate::tests::link_directory(&pkg_dir, &link).unwrap();
    let source = app.source();
    let plan = contract::compile_path(&source).unwrap();
    let packages: Vec<_> = plan.package_extensions().into_values().collect();
    fs::write(
        app.0.join("app.json"),
        serde_json::json!({
            "app": {"id": "example.desktop", "name": "Desktop"},
            "host": {"linux": {}},
            "packages": packages,
            "grants": ["desktop.shell"],
        })
        .to_string(),
    )
    .unwrap();
    assert!(matches!(
        contract::compile_path_ported(&source),
        Ok(contract::PortCompiled::Ordinary(..))
    ));
    for development in [false, true] {
        let error = build_preparing(
            Options {
                development,
                ..OPTIONS
            },
            &source,
            no_catalogue,
        )
        .unwrap_err()
        .to_string();
        assert!(
            error.contains("app.contract:")
                && !error.contains("app.contract:0")
                && error.contains("contract-module-target-unsupported")
                && error.contains("/desktop-shell`"),
            "{error}"
        );
    }
}

fn ordered(name: &str, order: &str) -> (App, contract::CompiledCollection) {
    assert_eq!(ORIGIN.matches("  order (id)\n").count(), 1);
    let app = App::new(name, &ORIGIN.replacen("  order (id)\n", order, 1));
    let compiled = contract::compile_path_collection_mapped(&app.source()).unwrap();
    (app, compiled)
}

#[test]
fn local_archives_with_and_without_native_controls_build_separately() -> Result<()> {
    let (app, compiled) = ordered("local-controls", "  order (id desc)\n");
    let archive = crate::selection::OriginArchive::for_envelope(&compiled.envelope)?;
    let command = |catalogue, app_modules| {
        let (_, args) = origin_product::command(
            &app.0,
            (catalogue::target(true), true),
            (catalogue, "shown"),
            (
                false,
                archive,
                &swift_hooks::SwiftHooks {
                    app_modules,
                    ..Default::default()
                },
            ),
        )
        .unwrap();
        args
    };
    let plain = command("rust", false);
    let fields = command("rust-native", false);
    let directory =
        |args: &[String]| args.windows(2).find(|a| a[0] == "--target-dir").unwrap()[1].clone();
    assert_ne!(directory(&plain), directory(&fields));
    assert_ne!(directory(&plain), directory(&command("rust", true)));
    for flag in ["exact_native", "exact_typography"] {
        assert!(!plain.iter().any(|s| s.contains(flag)));
        assert!(fields.iter().any(|s| s.contains(flag)));
    }
    Ok(())
}

#[test]
fn the_origin_archive_selects_only_the_evaluator_features_the_plan_uses() -> Result<()> {
    for (text, expected) in [
        (ORIGIN.to_owned(), "flat"),
        (
            ORIGIN.replace("      list virtualized", "      let ids = range(5)\n      text `${ids.length}`\n      text `${ids.length}!`\n      list virtualized"),
            "flat+shared",
        ),
        (
            ORIGIN.replace("text n.title", "text Array.from(n.title).length.toString()"),
            "flat+scalars",
        ),
        (
            ORIGIN.replace("text n.title", r#"text formatDate(0, 0, "weekday-short")"#),
            "flat+dates",
        ),
        (
            ORIGIN.replace("title: string,", r#"title: string = "New","#),
            "flat+defaults",
        ),
    ] {
        let app = App::new("field-default", &text);
        let compiled = contract::compile_path_collection_mapped(&app.source()).unwrap();
        let selected = crate::selection::OriginArchive::for_envelope(&compiled.envelope)?;
        let mut cargo = std::process::Command::new("cargo");
        super::origin_product::select_code(&mut cargo, selected);
        assert!(cargo
            .get_envs()
            .any(|(key, value)| key == "EXACT_ORIGIN_CODE"
                && value == Some(std::ffi::OsStr::new(expected))));
    }
    Ok(())
}

#[test]
fn the_apple_origin_selection_is_the_one_the_native_hosts_emit() -> Result<()> {
    use crate::selection::OriginCollection;
    let orders = [
        ("key", "  order (id)\n", false),
        ("key-asc", "  order (id asc)\n", false),
        ("key-desc", "  order (id desc)\n", true),
        ("title", "  order (title)\n", true),
        ("title-desc", "  order (title desc)\n", true),
    ];
    let mut compared = 0;
    for (name, order, declared) in orders {
        let (_app, compiled) = ordered(name, order);
        let selected = crate::selection::OriginArchive::for_envelope(&compiled.envelope)?;
        let apple = selected.collection;
        assert!(!selected.code.paged);
        assert!(!selected.code.rereads && !selected.bundle_version);
        assert!(!selected.code.code_shapes);
        let updated = selected.with_updates(true);
        assert!(updated.code.paged);
        assert!(updated.code.rereads && updated.code.shared_answers);
        assert!(updated.code.code_shapes);
        assert!(updated.bundle_version);
        let mut large = compiled.plan.plan().clone();
        large
            .code_mut()
            .resize(64 * 1024, exact_plan::Opcode::Return as u8);
        let envelope =
            CollectionPlan::encode(&large, std::slice::from_ref(compiled.plan.declaration()))
                .unwrap();
        let large = crate::selection::OriginArchive::for_envelope(&envelope)?;
        assert_eq!(large.collection, apple);
        assert!(large.with_updates(false).code.paged);
        let emitted = exact_core_link::emit_collection(&compiled.plan);
        let expected = match apple {
            OriginCollection::Flat => "exact_engine_origin::CollectionLinks::FLAT",
            OriginCollection::Projected => {
                "exact_engine_origin::CollectionLinks::FLAT.with_projected_order()"
            }
            OriginCollection::Notebook => panic!("this fixture has no timestamp writes"),
        };
        assert_eq!(emitted, expected, "{order:?}");
        assert_eq!(apple == OriginCollection::Projected, declared, "{order:?}");
        compared += 1;
    }
    assert_eq!(compared, orders.len());
    let notebook = root().join("apps/notes/fixtures/local/app.contract");
    let compiled = contract::compile_path_collection_mapped(&notebook).unwrap();
    assert_eq!(
        crate::selection::OriginArchive::for_envelope(&compiled.envelope)?.collection,
        OriginCollection::Notebook,
    );
    assert_eq!(
        exact_core_link::emit_collection(&compiled.plan),
        "exact_engine_origin::CollectionLinks::NOTEBOOK",
    );
    let ((header, swift), _) = crate::selection::swift_origin_registry(&compiled.envelope)?;
    // Notebook binds the wall and elapsed openers and no wake. Its only resource is the
    // runner's clock, which the runner answers itself, so it selects no request part.
    assert!(header.contains("void *exact_origin_links_create_notebook(uint8_t);"));
    assert!(swift.contains("let links = exact_origin_links_create_notebook(3)!"));
    assert!(swift.contains("let exact_session_open = exact_origin_view_open_clocked"));
    assert!(!header.contains("requests") && !swift.contains("requests"));
    Ok(())
}

#[test]
fn a_selection_that_disagrees_with_the_plan_is_refused_by_name_before_linking() {
    use crate::selection::OriginCollection;
    let opened = |compiled: &contract::CompiledCollection| {
        CollectionPlan::decode(&compiled.envelope, Admission::Open).unwrap()
    };
    let (_key, ascending) = ordered("seed-key", "  order (id)\n");
    let (_desc, descending) = ordered("seed-desc", "  order (id desc)\n");
    let notebook = contract::compile_path_collection_mapped(
        &root().join("apps/notes/fixtures/local/app.contract"),
    )
    .unwrap();
    let expected = "collection \"notes\": regenerate its product links from the admitted plan; \
                    an Apple origin product carries the flat or the projected entries";
    // Seeds: a registry that always selects flat, and one that always selects projected.
    for (seeded, plan) in [
        (OriginCollection::Flat, &descending),
        (OriginCollection::Projected, &ascending),
        (OriginCollection::Projected, &notebook),
        (OriginCollection::Notebook, &descending),
    ] {
        let refused = seeded.check(opened(plan)).unwrap_err().to_string();
        eprintln!("Seed {seeded:?} refused: {refused}");
        assert_eq!(refused, expected);
    }
    for (selected, plan) in [
        (OriginCollection::Flat, &ascending),
        (OriginCollection::Projected, &descending),
    ] {
        assert_eq!(selected.check(opened(plan)).unwrap(), selected);
        assert_eq!(
            crate::selection::OriginArchive::for_envelope(&plan.envelope)
                .unwrap()
                .collection,
            selected
        );
    }
    assert_eq!(OriginCollection::Flat.features(), [] as [&str; 0]);
    assert_eq!(
        OriginCollection::Projected.features(),
        ["--features", "projected-order"]
    );
}

#[test]
fn a_timer_without_an_elapsed_read_selects_the_clocked_opener() -> Result<()> {
    use exact_engine_origin::{reads_elapsed_clock, ClockEntries};
    let notebook = root().join("apps/notes/fixtures/local/app.contract");
    let source = fs::read_to_string(&notebook).unwrap();
    let (read, view) = (" + performanceNow()", "  view:\n");
    assert_eq!(source.matches(read).count(), 2);
    assert_eq!(source.matches(view).count(), 1);
    let timer = "  task closeSoon when opened != \"\" key=opened:\n    after(250, done)\n  view:\n";
    let app = App::new("timer-only", &source.replace(read, "").replace(view, timer));
    fs::copy(notebook.with_file_name("app.json"), app.0.join("app.json")).unwrap();
    let compiled = contract::compile_path_collection_mapped(&app.source()).unwrap();
    assert!(!reads_elapsed_clock(&compiled.plan));
    let opener =
        crate::selection::opener(exact_engine_origin::ClockEntries::for_plan(&compiled.plan));
    assert_eq!(opener, "exact_origin_view_open_clocked");
    let ((_, swift), _) = crate::selection::swift_origin_registry(&compiled.envelope)?;
    assert!(swift.contains("let links = exact_origin_links_create_notebook(7)!"));
    // Seed: the rule without its scheduled-work condition picks the wall opener, which would
    // boot the timer on the seek clock.
    let seeded = ClockEntries {
        elapsed: reads_elapsed_clock(&compiled.plan),
        ..ClockEntries::for_plan(&compiled.plan)
    };
    assert_eq!(
        crate::selection::opener(seeded),
        "exact_origin_view_open_wall"
    );
    Ok(())
}

#[test]
fn an_ios_build_requires_microphone_usage_even_with_a_web_only_manifest() {
    let app = App::new(
        "web-microphone",
        include_str!("../../../../contract/cli/tests/fixtures/preflight/recorder.contract"),
    );
    let source = app.source();
    let plan = contract::compile_path(&source).unwrap();
    let packages: Vec<_> = plan.package_extensions().into_values().collect();
    let manifest = serde_json::json!({
        "app": {"id": "example.audio", "name": "Audio"},
        "host": {"web": {}},
        "packages": packages,
        "grants": ["media.microphone"],
    });
    fs::write(app.0.join("app.json"), manifest.to_string()).unwrap();
    let error = build_preparing(OPTIONS, &source, no_catalogue)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("manifest-usage-description-missing")
            && error.contains("/apple/permissions/NSMicrophoneUsageDescription"),
        "{error}"
    );
}

#[test]
fn origin_registry_selects_only_the_envelope_and_order_the_product_uses() -> Result<()> {
    let fixture = include_str!("../../../../contract/tests/fixtures/account/app.contract");
    let manifest = include_str!("../../../../contract/tests/fixtures/account/app.json");
    assert_eq!(fixture.matches("order (id)").count(), 1);
    for (source, account, projected) in [
        (ORIGIN.into(), false, false),
        (fixture.into(), true, false),
        (
            fixture.replace("order (id)", "order (title desc)"),
            true,
            true,
        ),
    ] {
        let app = App::new("origin-links", &source);
        if account {
            fs::write(app.0.join("app.json"), manifest).unwrap();
        }
        let compiled = contract::compile_path_collection_mapped(&app.source()).unwrap();
        let ((header, swift), _) = crate::selection::swift_origin_registry(&compiled.envelope)?;
        for (needed, link) in [
            (projected, "projected"),
            (account && !projected, "account"),
            (account && projected, "account_projected"),
        ] {
            assert_eq!(
                header.contains(&format!("void exact_origin_links_{link}(void *);")),
                needed,
                "{header}"
            );
            assert_eq!(
                swift.contains(&format!("exact_origin_links_{link}(links)")),
                needed,
                "{swift}"
            );
        }
    }
    Ok(())
}

#[test]
fn arrangement_controllers_only_link_for_the_routed_panes_hatch() {
    use crate::build::swift_hooks::{owner_policy, SwiftHooks};
    for name in ["hello", "shop", "notes", "caltrain", "duo-lab"] {
        let dir = root().join("apps").join(name);
        let (plan, _) = origin::compile(
            &dir.join("app.contract"),
            origin::Target::Standalone(&dir, false),
            |errors| contract::format_compile_errors(&errors).into(),
        )
        .unwrap();
        let mut links = String::new();
        SwiftHooks {
            owner: owner_policy(&plan),
            viewport: true,
            fold_env: true,
            window_host: true,
            scroll: true,
            ..Default::default()
        }
        .emit(&mut links);
        assert_eq!(
            links.contains("UIArrangementViewController"),
            name == "duo-lab",
            "{name}"
        );
        assert_eq!(
            links.contains("func arrangementCapability("),
            name == "duo-lab",
            "{name}"
        );
    }
}

#[test]
fn toolbar_search_selects_the_uikit_editor_only_at_the_bottom() {
    let routes = "routes nav:\n  home \"/\"\n";
    let bar = r#"role="toolbar" toolbarPlacement="bottom""#;
    let authored = r#"role="toolbar" toolbarPlacement="bottom" appearance="none""#;
    let window = r#"role="toolbar" toolbarPlacement="window""#;
    let search = r#"input type="search" aria-label="Find""#;
    let text = r#"input type="text" aria-label="Find""#;
    let nested = format!("row:\n          {search}");
    let definition = format!("component Find:\n  view:\n    {search}\n");
    for (routes, row, field, selected) in [
        (routes, bar, search, true),
        (routes, bar, "Find()", true),
        (routes, bar, &nested, false),
        (routes, bar, text, false),
        (routes, authored, search, false),
        (routes, window, search, false),
        (routes, r#"toolbarPlacement="bottom""#, search, false),
        ("", bar, search, false),
    ] {
        let plan = contract::compile(&format!(
            "{routes}component App:\n  view:\n    main navigationBack=\"back\":\n      row {row}:\n        {field}\n{definition}"
        ))
        .unwrap();
        assert!(!crate::selection::header_search(&plan));
        let mut sources = vec![];
        let mut hooks = super::swift_hooks::SwiftHooks {
            field: true,
            window_host: true,
            ..Default::default()
        };
        hooks.select_editors(crate::selection::uikit_search(&plan), true, &mut sources);
        for file in ["HeaderSearch.swift", "SearchFont.swift"] {
            let linked = sources.iter().any(|p| p.ends_with(file));
            assert_eq!(linked, selected, "{file}: {row}: {field}");
        }
        let keyboard = super::swift_hooks::owner_policy(&plan).owner_keyboard;
        assert_eq!(keyboard, selected, "{row}: {field}");
    }
}

#[test]
fn search_and_arrangement_share_one_pane_controller_when_needed() {
    for search in [false, true] {
        for arranged in [false, true] {
            let mut hooks = super::swift_hooks::SwiftHooks {
                window_host: true,
                scroll: true,
                header_search: search,
                ..Default::default()
            };
            hooks.owner.search_detail = true;
            hooks.owner.arrangement = arranged;
            hooks.owner.route_bar = true;
            let mut links = String::new();
            hooks.emit(&mut links);
            assert_eq!(
                links.contains("class SecondaryPaneView:"),
                arranged,
                "search={search}, arranged={arranged}"
            );
            assert_eq!(
                links.matches("class ContentPane:").count(),
                usize::from(search || arranged),
                "search={search}, arranged={arranged}"
            );
        }
    }
}

#[test]
fn a_hidden_checkbox_still_needs_a_uikit_presenter() {
    let plan = contract::compile(
        r#"component App:
  state shown = false
  action show:
    shown = true
  view:
    column:
      button "Show" press=show
      Panel(shown=shown)
component Panel(shown: bool):
  view:
    if shown:
      input type="checkbox" aria-label="Agree"
    else:
      text "Ready"
"#,
    )
    .unwrap();
    crate::admit_ios_plan(&plan, &root().join("apps/hello"), false).unwrap();
    assert!(exact_core_plan::needs_checkbox(&plan));
}

#[test]
fn origin_archives_select_their_readers_and_spacing_from_the_envelope() -> Result<()> {
    let app = App::new(
        "languages",
        &ORIGIN.replace("    column:", "    column:\n      text t(\"title\")"),
    );
    let strings = app.0.join("strings");
    fs::create_dir(&strings)?;
    for (tag, text) in [("en", "Notes"), ("ja", "メモ")] {
        fs::write(
            strings.join(format!("{tag}.json")),
            format!(r#"{{"title":"{text}"}}"#),
        )?;
    }
    let spaced = |source: &str| source.replace("    column:", "    column gap=\"-exact-system\":");
    let cards = ORIGIN
        .replace("  view:", "  state selected: string[]? = none\n  view:")
        .replace("list virtualized", "list bind=selected virtualized");
    let page = format!("type Page = {{ visibilityState: string }}\n{ORIGIN}")
        .replace(
            "  view:",
            "  resource page = exactPage() as shape Page\n  view:",
        )
        .replace(
            "    column:",
            "    column:\n      text page.visibilityState",
        );
    let kept = ORIGIN.replace("  view:", "  state choice = true persist\n  view:");
    let pan = cards
        .replace(
            "  view:",
            "  state x = 0\n  action move(dx: number, dy: number):\n    x = x + dx\n  view:",
        )
        .replace("    column:", "    column pan=(x > 0 ? none : move):");
    let limited = cards.replace(
        "    column:",
        "    column:\n      input type=\"range\" -exact-enabled-max=40 aria-label=\"Level\"",
    );
    let weekly = ORIGIN
        .replace("  view:", "  resource clock = exactTime()\n  view:")
        .replace(
            "    column:",
            "    column:\n      text `${clock.firstDayOfWeek}`",
        );
    let clock = format!("type Clock = {{ epochAtZero: number }}\n{weekly}")
        .replace("clock.firstDayOfWeek", "clock.epochAtZero")
        .replace("exactTime()", "exactTime() as shape Clock");
    let versioned = format!("type Build = {{ version: string }}\n{ORIGIN}")
        .replace(
            "  view:",
            "  resource release = exactDelivery() as shape Build\n  view:",
        )
        .replace("    column:", "    column:\n      text release.version");
    let extend = |s: &str| s.replace("    column", "    column -exact-safe-area-extend=\"start\"");
    let capped = |source: &str| {
        source.replace(
            "    column",
            "    column -exact-max-text-size=\"xxx-large\"",
        )
    };
    let labels = ORIGIN.replace(
        "    column:",
        "    column:\n      text \"Find\" sharedElement=\"label\" -exact-layout-transition=\"300ms ease\"",
    );
    let tagged = ORIGIN.replace("    column:", "    column lang=\"ja\":");
    for (app, selects) in [
        (App::new("plain-origin", ORIGIN), &[][..]),
        (App::new("labels-origin", &labels), &["-shared-labels"]),
        (App::new("edge-origin", &extend(ORIGIN)), &["-box-edges"]),
        (
            App::new("edge-language", &extend(&tagged)),
            &["-box-edges", "-language"],
        ),
        (
            App::new("edge-cards", &extend(&cards)),
            &["-box-edges", "-list-selection"],
        ),
        // The table in use also gives the texts their language.
        (app, &["-localized", "-clock", "-language"]),
        (App::new("page-origin", &page), &["-page"]),
        (App::new("secret-account", ORIGIN), &["-secrets"]),
        (App::new("kept-origin", &kept), &["-settings"]),
        (
            App::new("weekly-origin", &weekly),
            &["-localized", "-clock"],
        ),
        (App::new("clock-origin", &clock), &["-clock"]),
        (App::new("versioned-origin", &versioned), &["-version"]),
        (App::new("spaced-origin", &spaced(ORIGIN)), &["-spacing"]),
        (App::new("tagged-origin", &tagged), &["-language"]),
        (App::new("capped-origin", &capped(ORIGIN)), &["-text-size"]),
        (
            App::new("capped-language", &capped(&tagged)),
            &["-language", "-text-size"],
        ),
        (
            App::new("capped-cards", &capped(&cards)),
            &["-list-selection", "-text-size"],
        ),
        (
            App::new("pan-cards", &pan),
            &["-list-selection", "-conditional-pan"],
        ),
        (App::new("cards", &cards), &["-list-selection"]),
        (
            App::new("limited-cards", &limited),
            &["-list-selection", "-slider-limits"],
        ),
        (
            App::new("spaced-cards", &spaced(&cards)),
            &["-list-selection", "-spacing"],
        ),
        (App::new("sized-origin", &sized(ORIGIN)), &["-geometry"]),
        (
            App::new("sized-cards", &sized(&cards)),
            &["-list-selection", "-geometry"],
        ),
    ] {
        let compiled = contract::compile_path_collection_mapped(&app.source()).unwrap();
        let ((plan, _), mut selected) = origin::Origin::select(
            &app.source(),
            origin::Target::Standalone(&app.0, false),
            compiled,
            origin::collection_declaration_range,
        )?;
        let geometry = selects.contains(&"-geometry");
        let bound = selects.contains(&"-list-selection") || geometry;
        account_origin::assert_wall_clock_links(
            &plan,
            selects.contains(&"-clock"),
            selects.contains(&"-localized"),
        );
        selected.account_images = bound;
        selected.account_secrets = selects.contains(&"-secrets");
        let target = catalogue::target(true);
        let typography = crate::selection::typography(&plan);
        let catalogue = swift_hooks::scene_catalogue(bound, bound, false, typography, bound);
        let services = exact_library_build::ServicesNeed {
            timers: true,
            life: true,
            secrets: true,
            files: true,
            background: true,
            packages: true,
            platform: true,
            streams: true,
            refresh: true,
            sockets: true,
            ..Default::default()
        };
        let hooks = swift_hooks::SwiftHooks {
            hover_pointer: bound,
            link_moves: bound,
            drag_results: bound,
            access_focus: bound,
            focus_pairs: bound,
            control_events: bound,
            access_disabled: bound,
            images: bound,
            app_code: true,
            app_services: services,
            ..Default::default()
        };
        let account = delivery::AccountArchive {
            pointer_events: true,
            pointer_samples: true,
            context_events: true,
            ..origin_product::account_archive(&catalogue, selected.archive, &selected, &hooks)
        };
        let (_, account) =
            delivery::archive_command(target, "account-origin", Some(account), false)?;
        assert!(account.iter().any(|s| s.contains("exact_context_events")));
        assert!(account.iter().any(|s| s.contains("exact_pointer_samples")));
        for (flag, suffix) in [
            ("exact_wall_clock", "-clock"),
            ("exact_page", "-page"),
            ("exact_root_settings", "-settings"),
            ("exact_app_secrets", "-secrets"),
        ] {
            let expected = selects.contains(&suffix);
            assert_eq!(account.iter().any(|s| s.contains(flag)), expected, "{flag}");
        }
        let mut archives = vec![account];
        // The local archive has no geometry reports or account worker.
        if !geometry && !selected.account_secrets {
            let (_, origin) = origin_product::command(
                &app.0,
                (target, false),
                (&catalogue, "shown"),
                (false, selected.archive, &hooks),
            )?;
            archives.push(origin);
        }
        for args in archives {
            assert_eq!(
                args.iter().any(|s| s.contains("exact_hover_pointer")),
                bound
            );
            assert_eq!(services.cfgs().count(), 10);
            for flag in services.cfgs() {
                assert!(args.iter().any(|s| s.contains(flag)), "{flag}");
            }
            // Without this choice the engine keeps every resolver, also that of `aria-actions`.
            assert!(!args.iter().any(|s| s.contains("exact_core_product")));
            let dir = args.windows(2).find(|a| a[0] == "--target-dir").unwrap();
            // The name of the checkout can hold a suffix too.
            let dir = Path::new(&dir[1]).file_name().unwrap().to_str().unwrap();
            assert_eq!(dir.contains("-control-events"), bound, "{dir}");
            for suffix in [
                "-secrets",
                "-localized",
                "-language",
                "-box-edges",
                "-text-size",
                "-conditional-pan",
                "-slider-limits",
                "-shared-labels",
                "-version",
                "-spacing",
                "-list-selection",
                "-geometry",
                "-settings",
            ] {
                assert_eq!(dir.contains(suffix), selects.contains(&suffix), "{dir}");
            }
            let spacing = selects.contains(&"-spacing");
            let language = selects.contains(&"-language");
            for (flag, set) in [
                ("exact_localized", selects.contains(&"-localized")),
                ("exact_bundle_version", selects.contains(&"-version")),
                ("exact_no_system_spacing", !spacing),
                ("exact_text_language", language),
                ("exact_box_edges", selects.contains(&"-box-edges")),
                ("exact_text_size_limit", selects.contains(&"-text-size")),
                ("exact_layout_pan", selects.contains(&"-conditional-pan")),
                ("exact_slider_limits", selects.contains(&"-slider-limits")),
                ("exact_shared_labels", selects.contains(&"-shared-labels")),
                ("exact_typography", spacing || bound || language),
                ("exact_list_selection", selects.contains(&"-list-selection")),
                ("exact_geometry_observers", geometry),
                ("exact_root_settings", selects.contains(&"-settings")),
                ("exact_link_drags", bound),
                ("exact_drag_results", bound),
                ("exact_access_focus", bound),
                ("exact_focus_pairs", bound),
                ("exact_control_events", bound),
                ("exact_access_disabled", bound),
                ("exact_native", bound),
                ("exact_vectors", bound),
                ("exact_canvas_images", bound),
                ("exact_scene_admission", bound),
            ] {
                assert_eq!(
                    args.iter().any(|s| s.contains(flag)),
                    set,
                    "{selects:?} {flag}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn a_local_app_that_can_open_another_window_shares_its_origin() {
    use super::swift_hooks::SwiftHooks;
    for (link, several) in [
        ("", false),
        (r#"link "New" href="/" target="_blank""#, true),
    ] {
        let text = ORIGIN
            .replace("component App:", "routes nav:\n  library \"/\"\n  note \"/note\"\ncomponent App:\n  state selection = \"\" restore")
            .replace("    column:", &format!("    column:\n      {link}"));
        let app = App::new("local-scenes", &text);
        let target = origin::Target::Standalone(&app.0, false);
        let (mapped, selected) =
            origin::compile_for_build(None, &app.source(), target, false, |errors| {
                contract::format_compile_errors(&errors).into()
            })
            .unwrap();
        let origin = selected.unwrap();
        assert_eq!(origin.account_windows, several);
        let mut hooks = SwiftHooks {
            local_collection: true,
            account_windows: origin.account_windows,
            ..Default::default()
        };
        hooks.configure_window_hosts(&mapped.0, true, false, true, false, false);
        let (_, args) = origin_product::command(
            &app.0,
            (catalogue::target(true), false),
            ("rust-native", "shown"),
            (false, origin.archive, &hooks),
        )
        .unwrap();
        assert_eq!(args.iter().any(|arg| arg == "windows"), several);
        let mut sources = Vec::new();
        hooks.attach_window_sources(&mut sources);
        let links = |name: &str| sources.iter().any(|path| path.ends_with(name));
        assert_eq!(links("OriginScenes.swift"), several);
        assert!(links("OriginLinks.swift"));
        hooks.test_identifiers = true;
        for (name, simulator, expected) in [
            ("notes", true, false),
            ("notebook-scenes", false, false),
            ("notebook-scenes", true, several),
        ] {
            let mut fixture = Vec::new();
            hooks.attach_scene_fixture(name, simulator, &mut fixture);
            assert_eq!(
                fixture.iter().any(|p| p.ends_with("Scenes.swift")),
                expected,
                "{name}"
            );
        }
        assert!(links("OriginRecord.swift") && !links("WindowHost.swift"));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn collection_delivery_lasts_until_the_last_scene_leaves() {
    use super::swift_hooks::{DeliveryHooks, SwiftHooks};
    let mut hooks = String::new();
    SwiftHooks {
        local_collection: true,
        account_windows: true,
        delivery: DeliveryHooks::Origin,
        ..Default::default()
    }
    .emit(&mut hooks);
    let body = super::swift_hooks::SCENE_DELIVERY_HOOKS;
    assert!(hooks.contains(body));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Delivery.swift");
    let probe = r#"
class OriginStartup { var host: DeliveryHost? }
typealias SessionView = OriginStartup
class OriginScenes: OriginStartup {
  static let scenes = OriginScenes()
  static func shared() -> OriginScenes { scenes }
}
class DeliveryHost {
  var closed = false
  static func originPlanPath(attachedTo owner: OriginStartup) -> String? {
    owner.host = DeliveryHost()
    return "plan"
  }
  static func attached(to owner: OriginStartup) -> DeliveryHost? { owner.host }
  static func attach(_ host: DeliveryHost?, to owner: OriginStartup) { owner.host = host }
  static func detach(from owner: OriginStartup) {
    owner.host?.closed = true
    owner.host = nil
  }
}
MainActor.assumeIsolated {
  let scenes = OriginScenes.shared()
  let a = SessionView(), b = SessionView()
  precondition(originDeliveryPlan(scenes) == "plan")
  let host = scenes.host!
  transferOriginDelivery(a, to: a)
  transferOriginDelivery(b, to: b)
  precondition(a.host === host && b.host === host)
  releaseCollectionDelivery(a)
  precondition(a.host == nil && b.host === host && scenes.host === host && !host.closed)
  releaseCollectionDelivery(b)
  closeCollectionDelivery(scenes)
  precondition(b.host == nil && scenes.host == nil && host.closed)
}
"#;
    std::fs::write(&path, format!("{body}\n{probe}")).unwrap();
    crate::run("xcrun", &["swift".into(), path.display().to_string()]).unwrap();
}
