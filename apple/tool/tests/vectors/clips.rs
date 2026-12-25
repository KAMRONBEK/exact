use exact_apple_tool::root;
use exact_core_engine::{CoreEngine, HostInputs};
use exact_core_plan::{native_tables::NativeTables, StyleColumn};
use exact_engine_api::{Engine, Viewport};

const DRAWING: &str = include_str!("../../../../vector/tests/clips/app.contract");

pub(super) fn open(plan: exact_plan::Plan) -> CoreEngine {
    let inputs = HostInputs {
        viewport: Viewport {
            width: 320.,
            height: 640.,
            font: 17.,
        },
        platform: Box::new(super::arguments::Text),
        column: StyleColumn::Ios,
    };
    let mut links = exact_core_link::dynamic_images(inputs.column);
    links.native = Some(&NativeTables::UIKIT_TEST);
    let mut engine = CoreEngine::selected(plan, 1, inputs, links).unwrap();
    engine.open("/").unwrap();
    engine
}

#[test]
fn a_press_changes_only_the_clipped_fill() {
    let plan = contract::compile(DRAWING).unwrap();
    let masked = contract::compile(include_str!(
        "../../../../vector/tests/clips/masks.contract"
    ))
    .unwrap();
    exact_apple_tool::admit_ios_plan(&masked, &root().join("vector/tests/clips"), false).unwrap();
    assert_eq!(
        exact_vector::bake_uikit(&plan).unwrap(),
        exact_vector::bake_uikit(&masked).unwrap()
    );
    exact_apple_tool::admit_ios_plan(&plan, &root().join("vector/tests/clips"), false).unwrap();
    let (records, errors) = exact_vector::lower::lower_plan(&plan, None);
    assert!(errors.is_empty());
    let site = records[0].record.rows[0].site;
    let mut engine = open(plan);
    let mut before = engine.image_and_vector_rows().unwrap().1;
    let fill = &mut before.iter_mut().find(|v| v.site == site).unwrap().fill;
    let initial = fill.1;
    engine
        .dispatch_test_id_event("change", exact_plan::EventKind::Press, None)
        .unwrap();
    let after = engine.image_and_vector_rows().unwrap().1;
    let changed = after.iter().find(|v| v.site == site).unwrap().fill.1;
    assert_eq!((initial, changed), (0x0000ffff, 0xff0000ff));
    fill.1 = changed;
    fill.2 = changed;
    assert_eq!(before, after);
    #[cfg(target_os = "macos")]
    compare_layers(initial, changed);
}

#[test]
#[cfg(target_os = "macos")]
fn an_app_links_the_clip_or_gradient_reader_only_when_it_draws_one() {
    use exact_apple_tool::build::{self, Options};
    let dir = tempfile::tempdir().unwrap();
    let plain = "component App:\n  view:\n    svg width=24 height=24:\n      circle r=4\n";
    let gradient = "component App:\n  view:\n    svg width=24 height=24:\n      linearGradient id=\"g\":\n        stop stop-color=\"red\"\n        stop offset=1 stop-color=\"blue\"\n      circle r=4 fill=\"url(#g)\"\n";
    for (app, source, clips, gradients) in [
        ("vector-clips", DRAWING, true, false),
        ("vector-gradient", gradient, false, true),
        ("vector-plain", plain, false, false),
    ] {
        let path = dir.path().join("app.contract");
        std::fs::write(&path, source).unwrap();
        let options = Options {
            simulator: false,
            development: false,
            reference: false,
        };
        build::compile_app_from(options, app, &path).unwrap();
        let archive = build::product_directory("compile-only")
            .join(format!("device-{app}-release/libExactVectors.a"));
        let nm = std::process::Command::new("xcrun")
            .args(["nm", "-u"])
            .arg(archive)
            .output()
            .unwrap();
        assert!(nm.status.success());
        // `CGPath.union` as CoreGraphics exports it: only the clip reader joins outlines.
        let symbols = String::from_utf8_lossy(&nm.stdout);
        let joins = symbols.contains("CGPathRefa12CoreGraphicsE5union");
        assert_eq!(joins, clips, "{app}");
        assert_eq!(
            symbols.contains("CGGradientCreateWithColors"),
            gradients,
            "{app}"
        );
    }
}

#[cfg(target_os = "macos")]
fn compare_layers(initial: u32, changed: u32) {
    use std::{fs, process::Command};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let seeds = [
        ("", ""),
        ("evenodd", "nonzero"),
        ("translate(2 0)", "translate(0 0)"),
        ("path transform=\"scale(2)\"", "path"),
        ("g transform=\"scale(2)\"", "g"),
        ("translate(2 2)", "translate(0 0)"),
    ];
    for (i, (from, to)) in seeds.iter().enumerate() {
        let source = DRAWING.replace(from, to);
        let plan = contract::compile(&source).unwrap();
        let bytes = exact_vector::bake_uikit(&plan).unwrap();
        fs::write(path.join(i.to_string()), &bytes[12..]).unwrap();
    }
    let outline = "            path transform=\"scale(2)\" d=\"M0 0H12V9H0Z M2 2H9V7H2Z\"\n";
    assert!(DRAWING.contains(outline));
    let empty = DRAWING
        .replace("clip-rule=\"evenodd\":", "clip-rule=\"evenodd\"")
        .replace(outline, "");
    let flat = DRAWING.replace(outline, "            rect width=0 height=9\n");
    for (name, source) in [("empty", empty), ("flat", flat)] {
        let bytes = exact_vector::bake_uikit(&contract::compile(&source).unwrap()).unwrap();
        fs::write(path.join(name), &bytes[12..]).unwrap();
    }

    // Exercise the view's layer construction on macOS without a UIKit window.
    let view = include_str!("../../../../apple/vectors/swift/VectorView.swift");
    let start = view.find("  private func buildSublayers").unwrap();
    let end = view.find("  private func updateAccessibility").unwrap();
    let swift = include_str!("Clips.swift").replace("// GEOMETRY", &view[start..end]);
    fs::write(path.join("main.swift"), swift).unwrap();
    fs::copy(
        root().join("vector/tests/clips/pixels.txt"),
        path.join("pixels"),
    )
    .unwrap();
    assert!(Command::new("xcrun")
        .args(["swiftc", "-D", "VECTOR_CLIPS", "-Osize"])
        .arg(root().join("apple/vectors/swift/VectorRecord.swift"))
        .args(["main.swift", "-o", "draw"])
        .current_dir(path)
        .status()
        .unwrap()
        .success());
    assert!(Command::new(path.join("draw"))
        .arg(seeds.len().to_string())
        .args([initial.to_string(), changed.to_string()])
        .current_dir(path)
        .status()
        .unwrap()
        .success());
}
