use exact_apple_tool::root;

const DRAWING: &str = include_str!("../../../../vector/tests/gradients/app.contract");

/// The fixture's pixels come from the browser: `vector/tests/gradients/pixels.txt`.
#[test]
fn a_gradient_matches_the_browser_and_follows_a_bound_colour() {
    let plan = contract::compile(DRAWING).unwrap();
    exact_apple_tool::admit_ios_plan(&plan, &root().join("vector/tests/gradients"), false).unwrap();
    let (records, _) = exact_vector::lower::lower_plan(&plan, None);
    let site = records[0].record.rows[0].site;
    let mut engine = super::clips::open(plan);
    let before = engine.image_and_vector_rows().unwrap().1;
    engine
        .dispatch_test_id_event("change", exact_plan::EventKind::Press, None)
        .unwrap();
    let after = engine.image_and_vector_rows().unwrap().1;
    let colour = |rows: &[exact_core_engine::VectorNodeRow]| {
        rows.iter().find(|v| v.site == site).unwrap().current
    };
    let (cold, hot) = (colour(&before), colour(&after));
    assert_eq!((cold.1, hot.1), (0x0080ffff, 0xff8000ff));
    #[cfg(target_os = "macos")]
    compare_with_the_browser(cold.1, hot.1);
}

#[cfg(target_os = "macos")]
fn compare_with_the_browser(cold: u32, hot: u32) {
    use std::{fs, process::Command};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let bake = |name: &str, source: &str| {
        let bytes = exact_vector::bake_uikit(&contract::compile(source).unwrap()).unwrap();
        fs::write(path.join(name), &bytes[12..]).unwrap();
    };
    bake("0", DRAWING);
    let seeds = [
        (
            "stop-opacity=0\n          linearGradient id=\"shared",
            "stop-opacity=1\n          linearGradient id=\"shared",
        ),
        ("#0000ff\" stop-opacity=0", "#ffffff\" stop-opacity=0"),
        ("gradientUnits=\"userSpaceOnUse\"", ""),
        ("rotate(45 0.5 0.5)", "rotate(0)"),
        ("r=\"50%\"", "r=\"40%\""),
        ("fill-opacity=0.6", ""),
        (
            "offset=\"0.5\" stop-color=\"#ffee00\"",
            "offset=\"0.8\" stop-color=\"#ffee00\"",
        ),
        (" clip-path=\"url(#window)\"", ""),
        ("stroke=\"url(#mark)\"", "stroke=\"url(#fade)\""),
    ];
    for (i, (from, to)) in seeds.iter().enumerate() {
        let source = DRAWING.replacen(from, to, 1);
        assert_ne!(source, DRAWING, "{from}");
        // The clip has no other user, so its definition goes with its reference.
        let source = if from.contains("clip-path") {
            source.replace(
                "          clipPath id=\"window\":\n            circle cx=24 cy=120 r=18\n",
                "",
            )
        } else {
            source
        };
        bake(&(i + 1).to_string(), &source);
    }
    let steep = |transform: &str| {
        format!("      rect width=100 height=100 fill=\"url(#g)\" transform=\"{transform}\"\n")
    };
    bake("steep", &format!("component App:\n  view:\n    svg width=240 height=192:\n      linearGradient id=\"g\":\n        stop stop-color=\"red\"\n        stop offset=1 stop-color=\"blue\"\n{}{}", steep("skewX(89.9)"), steep("scale(1e30 1e-30) rotate(45)")));
    bake("small", "component App:\n  view:\n    svg width=8 height=8:\n      linearGradient id=\"g\":\n        stop stop-color=\"red\"\n        stop offset=1 stop-color=\"blue\"\n      rect width=4 height=4 fill=\"url(#g)\"\n");
    fs::copy(
        root().join("vector/tests/gradients/pixels.txt"),
        path.join("pixels"),
    )
    .unwrap();

    // Mac Catalyst runs the UIKit view itself without a simulator.
    let sdk = Command::new("xcrun")
        .args(["--sdk", "macosx", "--show-sdk-path"])
        .output()
        .unwrap();
    let sdk = String::from_utf8(sdk.stdout).unwrap();
    let sdk = sdk.trim();
    let support = format!("{sdk}/System/iOSSupport");
    let sources = root().join("apple/vectors/swift");
    let compiled = Command::new("xcrun")
        .args(["--sdk", "macosx", "swiftc", "-sdk", sdk, "-target"])
        .arg(format!(
            "{}-apple-ios17.0-macabi",
            if cfg!(target_arch = "x86_64") {
                "x86_64"
            } else {
                "arm64"
            }
        ))
        .arg("-F")
        .arg(format!("{support}/System/Library/Frameworks"))
        .arg("-L")
        .arg(format!("{support}/usr/lib"))
        .args([
            "-suppress-warnings",
            "-swift-version",
            "5",
            "-parse-as-library",
        ])
        .args(["-D", "VECTOR_CLIPS", "-D", "VECTOR_GRADIENTS"])
        .args(
            ["VectorRecord", "VectorView", "VectorGradients"]
                .map(|n| sources.join(format!("{n}.swift"))),
        )
        .arg(root().join("apple/tool/tests/vectors/Gradients.swift"))
        .args(["-o", "draw"])
        .current_dir(path)
        .status()
        .unwrap();
    assert!(compiled.success());
    assert!(Command::new(path.join("draw"))
        .args([seeds.len() + 1, cold as usize, hot as usize].map(|n| n.to_string()))
        .current_dir(path)
        .status()
        .unwrap()
        .success());
}
