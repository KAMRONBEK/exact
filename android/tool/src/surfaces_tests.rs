//! An app's own surfaces on Android (LLP 1009): what `app.json` may say, the crate of their
//! library, and what the package holds.
use crate::hybrid_verify::{
    jni, resolve_expectations, verify_hybrid_with, HybridExpectation, HybridVerifyOptions,
};
use crate::hybrid_verify_tests::{build_zip, minimal_dex, minimal_plan_bytes, MockTools};
use crate::verify::Entry;
use crate::world_table::surfaces;
use crate::{check_manifests, stage_hybrid, workspace};
use serde_json::json;
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::Path;

const METER: &str = "meter_view::Meter";
const BOTH: &str = "Android draws \"worlds\" or \"surfaces\", not both yet. Keep one of them in app.json, or build this app for iOS or macOS.";

fn app(rest: serde_json::Value) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let mut manifest = json!({"app": {"id": "org.example.meter", "name": "Meter"}});
    let rows = manifest.as_object_mut().unwrap();
    rows.extend(rest.as_object().unwrap().clone());
    fs::write(dir.path().join("app.json"), manifest.to_string()).unwrap();
    dir
}

fn expected(rest: serde_json::Value) -> Result<HybridExpectation, String> {
    let dir = app(rest);
    resolve_expectations(&HybridVerifyOptions {
        app_dir: Some(dir.path().into()),
        ..Default::default()
    })
}

#[test]
fn an_app_has_surfaces_or_a_world_and_both_need_the_same_minimum() {
    let drawn = expected(json!({"surfaces": {"meter": METER}})).unwrap();
    assert!(drawn.surfaces && drawn.world.is_none());
    assert_eq!(drawn.min_sdk, 33);
    let old = json!({"surfaces": {"meter": METER}, "host": {"android": {"minSdkVersion": 30}}});
    assert_eq!(expected(old).unwrap().min_sdk, 30);
    let plain = expected(json!({"surfaces": {}})).unwrap();
    assert!(!plain.surfaces);
    assert_eq!(plain.min_sdk, 29);

    let world = json!({"world": "exact-game-plant-life"});
    let both = json!({"surfaces": {"meter": METER}, "worlds": world});
    assert_eq!(expected(both).unwrap_err(), BOTH);
    let world = expected(json!({"surfaces": {}, "worlds": world})).unwrap();
    assert!(!world.surfaces && world.world.is_some());
}

fn empty_plan(dir: &Path) -> std::path::PathBuf {
    let plan = contract::compile("component App:\n  view:\n    text \"\"\n").unwrap();
    let path = dir.join("app.plan");
    fs::write(&path, plan.encode()).unwrap();
    path
}

/// The manifest and the source of the library that a build of `dir` writes.
fn library(dir: &Path) -> Result<(toml::Value, String), String> {
    let out = tempfile::tempdir().unwrap();
    let plan = empty_plan(out.path());
    assert!(surfaces::generate(
        &workspace().unwrap(),
        dir,
        &plan,
        out.path()
    )?);
    assert!(out.path().join("Cargo.lock").is_file());
    let manifest = fs::read_to_string(out.path().join("Cargo.toml")).unwrap();
    let source = fs::read_to_string(out.path().join("src/lib.rs")).unwrap();
    Ok((toml::from_str(&manifest).unwrap(), source))
}

#[test]
fn the_library_holds_the_types_of_app_json_and_no_game() {
    let sample = workspace().unwrap().join("apps/surface-meter");
    let (manifest, source) = library(&sample).unwrap();
    let dependencies = manifest["dependencies"].as_table().unwrap();
    let names: Vec<_> = dependencies.keys().map(String::as_str).collect();
    let engine = [
        "exact-game-android",
        "exact-game-android-surface-ffi",
        "exact-gpu-vulkan",
    ];
    assert_eq!(names, [&engine[..], &["meter-view"]].concat());
    for name in &engine[..2] {
        assert_eq!(dependencies[*name]["features"], vec!["surfaces"].into());
    }
    let row = "name: \"meter\",\n            make: |name, wake, link| make::<meter_view::Meter>(name, include_bytes!(\"../surface-0.shaders\"), wake, link),";
    assert!(source.contains(row), "{source}");

    let unlisted = app(json!({"surfaces": {"log": "log_view::Log"}}));
    let why = library(unlisted.path()).unwrap_err();
    assert_eq!(why, "surfaces.log names log_view, which the app's Cargo.toml does not list. Add log_view with its path to its [dependencies].");
    let plain = app(json!({}));
    let out = plain.path().join("table");
    assert_eq!(
        surfaces::generate(
            &workspace().unwrap(),
            plain.path(),
            &empty_plan(plain.path()),
            &out
        ),
        Ok(false)
    );
    assert!(!out.exists());
}

/// Cargo stops at a crate without source, after the bake has written its program.
#[test]
fn the_library_and_the_bake_take_a_changed_app_lock_and_keep_an_unchanged_one() {
    let root = workspace().unwrap();
    let surfaces = app(json!({"surfaces": {"meter": METER}}));
    let dir = surfaces.path();
    fs::write(dir.join("Cargo.toml"), "[package]\nname = 'meter-view'\n").unwrap();
    let plan = empty_plan(dir);
    let saved = json!({"digest": "", "role": "app", "importer": "", "packages": {}});
    fs::write(contract::package_admission_path(&plan), saved.to_string()).unwrap();
    let game = app(json!({"worlds": {"world": "exact-game-plant-life"}}));

    let table = dir.join("table");
    let world = game.path().join("table");
    let locks = [&table, &table.join("bake-meter_view"), &world].map(|at| at.join("Cargo.lock"));
    let build = |version: &str| {
        let lock =
            format!("version = 4\n\n[[package]]\nname = \"pinned\"\nversion = \"{version}\"\n");
        for app in [dir, game.path()] {
            fs::write(app.join("Cargo.lock"), &lock).unwrap();
        }
        assert!(surfaces::generate(&root, dir, &plan, &table).unwrap());
        let why = surfaces::bake(&root, dir, &plan, &table, &dir.join("built")).unwrap_err();
        assert!(why.contains("meter_view must also build"), "{why}");
        crate::generate_world_table(&root, game.path(), &world)
            .unwrap()
            .unwrap();
        lock
    };
    let first = build("1.0.0");
    // Cargo adds the packages of the written crate.
    let resolved = format!("{first}\n[[package]]\nname = \"added\"\nversion = \"0.1.0\"\n");
    for lock in &locks {
        assert_eq!(fs::read_to_string(lock).unwrap(), first);
        fs::write(lock, &resolved).unwrap();
    }
    build("1.0.0");
    for lock in &locks {
        assert_eq!(fs::read_to_string(lock).unwrap(), resolved, "{lock:?}");
    }
    let second = build("2.0.0");
    for lock in &locks {
        assert_eq!(fs::read_to_string(lock).unwrap(), second, "{lock:?}");
    }
}

#[test]
fn a_canvas_needs_its_type_in_app_json_and_only_a_surface_raises_errors() {
    let compile = |canvas: &str| {
        let source = format!(
            "component App:\n  state why = \"\"\n  action failed(reason: string):\n    why = reason\n  view:\n    column:\n      canvas surface={canvas} width=9 height=9\n      text why\n"
        );
        contract::compile(&source).unwrap()
    };
    let undrawn =
        "surface \"log\" has no drawer. Name its Rust type under \"surfaces\" in app.json.";
    let silent = "surface \"world\" raises no error. Remove error= from its canvas.";
    let game = "surface \"world\" is a game, which takes no arguments. Write surface=world(), and send each value with postMessage(text, \"world\").";
    let world = json!({"worlds": {"world": "exact-game-plant-life"}});
    for (rest, canvas, why) in [
        (json!({"surfaces": {"meter": METER}}), "log()", undrawn),
        (world.clone(), "world() error=failed", silent),
        (world, "world(seed=7)", game),
        (json!({}), "world() error=failed", silent),
    ] {
        let (dir, plan) = (app(rest), compile(canvas));
        assert_eq!(check_manifests(&plan, dir.path(), 33).unwrap_err(), why);
        let built = stage_hybrid(&plan, dir.path(), &dir.path().join("out"), None);
        assert_eq!(built.unwrap_err(), why);
    }
    let renamed = app(json!({"worlds": {"garden": "exact-game-plant-life"}}));
    let plan = compile("garden()");
    let why = check_manifests(&plan, renamed.path(), 33).unwrap_err();
    assert!(why.contains("garden") && why.contains("world"), "{why}");
    assert_eq!(
        expected(json!({"worlds": {"garden": "exact-game-plant-life"}})).unwrap_err(),
        why
    );
    let sample = workspace().unwrap().join("apps/surface-meter");
    check_manifests(&compile("meter(level=1) error=failed"), &sample, 33).unwrap();
}

const FOG: &str = "struct Uniforms { time: f32, level: f32, tint: vec3f }
@group(0) @binding(0) var<uniform> u: Uniforms;
@fragment fn fog() -> @location(0) vec4f { return vec4f(u.tint * u.level, u.time); }
";

/// Compiles an app whose view is `view`, with `fog.wgsl` in its assets.
fn shaded(rest: serde_json::Value, view: &str) -> (tempfile::TempDir, exact_plan::Plan) {
    let dir = app(rest);
    let path = dir.path().join("app.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["packages"] = json!(["@exact/shader"]);
    fs::write(path, manifest.to_string()).unwrap();
    fs::create_dir(dir.path().join("assets")).unwrap();
    fs::write(dir.path().join("assets/fog.wgsl"), FOG).unwrap();
    let source = format!("use shader, ShaderState from \"@exact/shader\"\ncomponent App:\n  resource fx = exactSurface(\"fog\") as shape ShaderState\n  state level = 1\n  state wide = false\n  view:\n    column:\n{view}      text fx.error\n");
    let file = dir.path().join("app.contract");
    fs::write(&file, source).unwrap();
    let (plan, map) = contract::compile_path_all(&file, false).unwrap();
    let plan_file = dir.path().join("app.plan");
    fs::write(&plan_file, plan.encode()).unwrap();
    drop(map);
    (dir, plan)
}

const TINTED: &str = "      canvas id=\"fog\" surface=shader(src=\"assets/fog.wgsl\", level=level, tint=[1, 0, 0]) height=80\n";

#[test]
fn a_shader_canvas_has_a_type_of_its_own_in_the_library() {
    let view = format!("{TINTED}      canvas surface=shader(src=\"assets/fog.wgsl\", level=1, tint=[1, 1, 1], maxFps=30) height=80\n");
    let (dir, plan) = shaded(json!({"surfaces": {"meter": METER}}), &view);
    fs::write(
        dir.path().join("Cargo.toml"),
        "[package]\nname = 'meter-view'\n",
    )
    .unwrap();
    assert_eq!(check_manifests(&plan, dir.path(), 33), Ok(()));
    let table = dir.path().join("table");
    let file = dir.path().join("app.plan");
    assert!(surfaces::generate(&workspace().unwrap(), dir.path(), &file, &table).unwrap());
    assert!(!surfaces::only_shaders(dir.path()).unwrap());
    let library = fs::read_to_string(table.join("src/lib.rs")).unwrap();
    for row in [
        "name: \"@exact/shader:fog\",\n            make: |name, wake, link| make::<exact_app_shaders::Shader0>(name, include_bytes!(\"../surface-0.shaders\")",
        "make::<exact_app_shaders::Shader1>(name, include_bytes!(\"../surface-1.shaders\")",
        "make::<meter_view::Meter>(name, include_bytes!(\"../surface-2.shaders\")",
    ] {
        assert!(library.contains(row), "{row}\n{library}");
    }
    let types = fs::read_to_string(table.join("exact_app_shaders/src/lib.rs")).unwrap();
    for part in [
        "&[Arg::string(\"src\").loose(), Arg::number(\"level\").loose(), Arg::list(\"tint\").loose(), Arg::number(\"maxFps\").loose(), ];",
        "&[pipeline(wgsl!(\"1/assets/fog.wgsl\"), \"fog\", true)];",
        "const SIZE: usize = 32;",
        "&[(\"time\", \"f32\", 0), (\"level\", \"f32\", 4), (\"tint\", \"vec3f\", 16)];",
    ] {
        assert!(types.contains(part), "{part}\n{types}");
    }
}

#[test]
fn a_shader_canvas_that_android_cannot_draw_is_refused() {
    let refusal = |rest, view: &str| {
        let (dir, plan) = shaded(rest, view);
        let refusals = surfaces::shader_refusals(&plan, dir.path());
        let nodes: Vec<_> = refusals
            .iter()
            .map(|(id, _)| plan.node(*id).surface)
            .collect();
        assert!(nodes.iter().all(Option::is_some));
        let first = refusals.into_iter().next().map(|(_, why)| why);
        first
            .or(check_manifests(&plan, dir.path(), 29).err())
            .unwrap_or_default()
    };
    assert_eq!(refusal(json!({}), TINTED), "");
    assert!(surfaces::only_shaders(shaded(json!({}), TINTED).0.path()).unwrap());
    let world = json!({"worlds": {"world": "exact-game-plant-life"}});
    let why = surfaces::world_and_shader("@exact/shader:fog");
    assert_eq!(refusal(world.clone(), TINTED), why);
    let (dir, plan) = shaded(world, TINTED);
    let table = dir.path().join("table");
    let file = dir.path().join("app.plan");
    let built = surfaces::generate(&workspace().unwrap(), dir.path(), &file, &table);
    assert_eq!(built, Err(why.clone()));
    let plan = plan.encode();
    let names = ["AndroidManifest.xml", "resources.arsc", "classes.dex"];
    let mut entries = names.map(|name| (name, &b""[..], 0)).to_vec();
    entries.push(("assets/app.plan", &plan, 0));
    let packed = build_zip(&entries, true);
    let options = HybridVerifyOptions {
        app_dir: Some(dir.path().into()),
        ..Default::default()
    };
    let expected = resolve_expectations(&options).unwrap();
    let tools = MockTools::world(&expected.package, false);
    let verified = verify_hybrid_with(&packed, &options, &expected, &tools);
    assert_eq!(verified.unwrap_err(), why);
    let short = TINTED.replace("[1, 0, 0]", "[1, 0]");
    let why = "shader: `tint: vec3f` takes a list of 3 numbers";
    assert_eq!(refusal(json!({}), &short), why);
    let listed = format!(
        "      for n in [1, 2] key=n:\n  {}",
        TINTED.trim_end_matches('\n')
    ) + "\n";
    let why = refusal(json!({}), &listed);
    assert!(why.contains("outside a repeated region"), "{why}");

    // Both uses of a component give their canvases one name.
    let twice = "      Dial(scale=1)\n      Dial(scale=2)\n";
    let (dir, _) = shaded(json!({}), TINTED);
    let file = dir.path().join("app.contract");
    let source = fs::read_to_string(&file).unwrap().replace(TINTED, twice);
    let dial = TINTED
        .replace("  canvas id=\"fog\"", "canvas")
        .replace("level=level", "level=1, renderScale=scale");
    let source = format!("{source}component Dial(scale: number):\n  view:\n{dial}");
    fs::write(&file, source).unwrap();
    let (plan, _) = contract::compile_path_all(&file, false).unwrap();
    let refusals = surfaces::shader_refusals(&plan, dir.path());
    let why = "shader: renderScale: expected a number above 0 and at most 1";
    assert_eq!(refusals.len(), 1, "{refusals:?}");
    assert_eq!(refusals[0].1, why);
    let plan_file = dir.path().join("twice.plan");
    fs::write(&plan_file, plan.encode()).unwrap();
    let table = dir.path().join("table");
    let built = surfaces::generate(&workspace().unwrap(), dir.path(), &plan_file, &table);
    assert_eq!(built.unwrap_err(), why);
}

/// A constant argument from a `fn` that the plan stores once is held to the uniform's type.
#[test]
fn a_shader_canvas_checks_a_constant_of_a_shared_fn() {
    let arms: Vec<_> = (0..80).map(|i| format!("(x == {i} ? {i} : 0)")).collect();
    let (dir, _) = shaded(
        json!({}),
        &TINTED.replace("level=level", "level=1, renderScale=1"),
    );
    let file = dir.path().join("app.contract");
    let source = fs::read_to_string(&file).unwrap().replacen(
        "  view:\n",
        "  derive one = 1\n  action grow:\n    level = scale(level) + scale(level + 1) + scale(level + 2)\n  view:\n",
        1,
    );
    let long = format!("fn scale(x: number) -> number = {}\n", arms.join(" + "));
    fs::write(
        &file,
        long + &source.replace("renderScale=1", "renderScale=scale(one) + 4"),
    )
    .unwrap();
    let plan = match contract::compile_path_ported_for_target(&file, "android").unwrap() {
        contract::PortCompiled::Ordinary(plan, _) => plan,
        contract::PortCompiled::Collection(_) => panic!("no collection was declared"),
    };
    assert_eq!(plan.functions.len(), 1);
    let refusals = surfaces::shader_refusals(&plan, dir.path());
    let why = "shader: renderScale: expected a number above 0 and at most 1";
    assert_eq!(refusals.len(), 1, "{refusals:?}");
    assert_eq!(refusals[0].1, why);
}

/// Checks a package whose `assets/event-streams` holds `rows`, compressed as `aapt2` leaves it.
fn check_streams(rows: Option<&str>, classes: &[&str], calls: &[&str]) -> Result<(), String> {
    check_streams_of(None, rows, classes, calls)
}

/// The same for an app whose `app.json` gives the rows `declared`.
fn check_streams_of(
    declared: Option<&str>,
    rows: Option<&str>,
    classes: &[&str],
    calls: &[&str],
) -> Result<(), String> {
    let mut deflated = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::best());
    let mut crc = flate2::Crc::new();
    deflated
        .write_all(rows.unwrap_or_default().as_bytes())
        .unwrap();
    crc.update(rows.unwrap_or_default().as_bytes());
    let deflated = deflated.finish().unwrap();
    let entry = rows.map(|rows| Entry {
        name: "assets/event-streams",
        method: 8,
        crc: crc.sum(),
        uncompressed_len: rows.len(),
        data: &deflated,
    });
    let dex = (classes.iter().map(|name| format!("exact.android.{name}"))).collect();
    let symbols: String = (calls.iter())
        .map(|name| format!("0000000000001000 T Java_exact_android_StreamNative_{name}\n"))
        .collect();
    jni::streams(entry.as_ref(), declared, &dex, &symbols)
}

const STREAM_CALLS: [&str; 3] = ["declare", "take", "input"];

#[test]
fn a_package_holds_the_reader_and_the_rows_of_streams_or_neither() {
    let rows = Some("event record - - 60000 0 1");
    let reader = &["StreamNative"];
    check_streams(rows, reader, &STREAM_CALLS).unwrap();
    check_streams(None, &[], &[]).unwrap();
    let why =
        |rows, classes: &[&str], calls: &[&str]| check_streams(rows, classes, calls).unwrap_err();
    assert!(why(rows, &[], &STREAM_CALLS).starts_with("add DEX"));
    assert!(why(None, reader, &[]).starts_with("remove DEX"));
    assert!(why(None, &[], &["take"]).contains("remove JNI export"));
    for absent in STREAM_CALLS {
        let kept: Vec<_> = STREAM_CALLS.into_iter().filter(|n| *n != absent).collect();
        assert!(why(rows, reader, &kept).starts_with("add JNI export"));
    }
}

#[test]
fn a_package_holds_the_rows_that_its_app_json_declares() {
    let rows = "event record - - 60000 0 1";
    let reader = &["StreamNative"];
    let empty = check_streams(Some(""), reader, &STREAM_CALLS).unwrap_err();
    assert!(empty.contains("assets/event-streams is empty"), "{empty}");
    let check = |declared, packed: Option<&str>| match packed {
        Some(_) => check_streams_of(Some(declared), packed, reader, &STREAM_CALLS),
        None => check_streams_of(Some(declared), None, &[], &[]),
    };
    check(rows, Some(rows)).unwrap();
    check("", None).unwrap();
    for (declared, packed) in [
        (rows, None),
        ("", Some(rows)),
        ("event record - - 9000 0 1", Some(rows)),
    ] {
        let why = check(declared, packed).unwrap_err();
        assert!(why.contains("disagrees with app.json"), "{why}");
    }
}

#[test]
fn a_package_holds_the_websocket_client_only_for_a_socket_row() {
    let lines = "line record - - 60000 0 1";
    let sockets = format!("{lines}\nchat record - - 60000 1 socket\nevent record - - 60000 0 0");
    let check = |rows, classes: &[&str]| check_streams(Some(rows), classes, &STREAM_CALLS);
    check(lines, &["StreamNative"]).unwrap();
    check(&sockets, &["StreamNative", "SocketStream"]).unwrap();
    let extra = check(lines, &["StreamNative", "SocketStream"]).unwrap_err();
    assert!(
        extra.starts_with("remove DEX class exact.android.SocketStream"),
        "{extra}"
    );
    let missing = check(&sockets, &["StreamNative"]).unwrap_err();
    assert!(
        missing.starts_with("add DEX class exact.android.SocketStream"),
        "{missing}"
    );
}

#[test]
fn a_package_holds_the_view_and_the_calls_of_surfaces_or_none_of_them() {
    let classes = [
        "dev.exact.shell.ExactAppSurface",
        "exact.android.SurfaceNative",
    ];
    let calls = ["takeShown", "report"].map(|n| format!("Java_exact_android_SurfaceNative_{n}"));
    let plan = contract::compile(
        "component App:\n  view:\n    canvas surface=meter() aria-label=\"Meter\"\n",
    )
    .unwrap();
    let check = |required: bool, classes: &[&str], calls: &[String]| {
        let dex: HashSet<_> = classes.iter().map(|name| name.to_string()).collect();
        let symbols = calls
            .iter()
            .map(|name| format!("0000000000001000 T {name}\n"));
        jni::surfaces(required, &plan, &dex, &symbols.collect::<String>())
    };
    check(true, &classes, &calls).unwrap();
    check(false, &[], &[]).unwrap();
    for absent in 0..2 {
        let kept = 1 - absent;
        let why = check(true, &[classes[kept]], &calls).unwrap_err();
        assert!(
            why.contains(classes[absent]) && why.starts_with("add"),
            "{why}"
        );
        let why = check(true, &classes, &calls[kept..=kept]).unwrap_err();
        assert!(why.contains(&calls[absent]), "{why}");
        let why = check(false, &[classes[kept]], &[]).unwrap_err();
        assert!(
            why.contains(classes[kept]) && why.starts_with("remove"),
            "{why}"
        );
        let why = check(false, &[], &calls[kept..=kept]).unwrap_err();
        assert!(why.contains(&calls[kept]), "{why}");
    }
}

#[test]
fn only_an_app_surface_that_takes_text_has_both_editor_classes() {
    let plan = contract::compile("component App:\n  view:\n    canvas surface=meter() inputmode=\"text\" aria-label=\"Meter\"\n").unwrap();
    let symbols = "0000000000001000 T Java_exact_android_SurfaceNative_takeShown\n0000000000001000 T Java_exact_android_SurfaceNative_report\n";
    let mut dex = [
        "dev.exact.shell.ExactAppSurface",
        "exact.android.SurfaceNative",
        "dev.exact.shell.ExactSurfaceText",
        "exact.android.SurfaceKeyboard",
    ]
    .map(String::from)
    .into_iter()
    .collect::<HashSet<_>>();
    jni::surfaces(true, &plan, &dex, symbols).unwrap();
    jni::surfaces(false, &plan, &HashSet::new(), "").unwrap();
    for class in [
        "dev.exact.shell.ExactSurfaceText",
        "exact.android.SurfaceKeyboard",
    ] {
        dex.remove(class);
        let why = jni::surfaces(true, &plan, &dex, symbols).unwrap_err();
        assert!(why.contains(class) && why.starts_with("add"), "{why}");
        dex.insert(class.to_owned());
        let why = jni::surfaces(false, &plan, &HashSet::from([class.to_owned()]), "").unwrap_err();
        assert!(why.contains(class) && why.starts_with("remove"), "{why}");
    }
}

#[test]
fn signed_updates_cannot_replace_a_surface_library() {
    let dir = app(json!({"surfaces": {"meter": METER}}));
    fs::write(
        dir.path().join("Cargo.toml"),
        "[package]\nname = 'meter-view'\n",
    )
    .unwrap();
    let file = dir.path().join("delivery.json");
    fs::write(&file, r#"{"target":"android-arm64"}"#).unwrap();
    let plan = contract::compile(
        "component App:\n  view:\n    canvas surface=meter(level=1) width=9 height=9\n",
    )
    .unwrap();
    let why = check_manifests(&plan, dir.path(), 33).unwrap_err();
    assert!(
        why.contains("delivery.json") && why.contains("Remove"),
        "{why}"
    );
    fs::write(&file, r#"{"target":"ios-arm64"}"#).unwrap();
    check_manifests(&plan, dir.path(), 33).unwrap();
}

#[test]
fn a_surface_library_needs_the_base_view_in_the_dex() {
    let so = crate::tests::elf(crate::PAGE);
    let apk = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            (
                "classes.dex",
                &minimal_dex("Ldev/exact/shell/ExactAppSurface;"),
                0,
            ),
            ("assets/app.plan", minimal_plan_bytes(), 0),
            ("lib/arm64-v8a/libexact_android.so", &so, 0),
            ("lib/arm64-v8a/libexact_surface.so", &so, 0),
        ],
        true,
    );
    let drawn = HybridExpectation {
        manifest: None,
        package: "org.example.meter".into(),
        world: None,
        surfaces: true,
        min_sdk: 33,
        allow_cleartext: false,
    };
    let tools = MockTools::world(&drawn.package, false);
    let why =
        verify_hybrid_with(&apk, &HybridVerifyOptions::default(), &drawn, &tools).unwrap_err();
    assert!(
        why.contains("DEX is missing dev.exact.shell.ExactWorldSurface"),
        "{why}"
    );
}

#[test]
fn a_surface_needs_the_main_page() {
    let plan = contract::compile(
        "component App:\n  view:\n    dialog id=\"sheet\" aria-label=\"Level\":\n      column:\n        canvas surface=meter(level=1) width=9 height=9\n",
    )
    .unwrap();
    let sample = workspace().unwrap().join("apps/surface-meter");
    let why = "Android cannot draw surface \"meter\" in a dialog or sheet. Move its canvas to the main page.";
    assert_eq!(check_manifests(&plan, &sample, 33).unwrap_err(), why);
    let out = tempfile::tempdir().unwrap();
    assert_eq!(
        stage_hybrid(&plan, &sample, out.path(), None).unwrap_err(),
        why
    );
}

#[test]
fn root_manifest_uses_the_drawing_hosts_minimum() {
    for config in [
        json!({"surfaces":{"meter":METER}}),
        json!({"worlds":{"world":"exact-game-plant-life"}}),
    ] {
        let dir = app(config);
        fs::write(dir.path().join("AndroidManifest.xml"), r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android"><uses-sdk android:minSdkVersion="30"/></manifest>"#).unwrap();
        crate::app_code_aars::check_inputs(dir.path(), false).unwrap();
    }
}
