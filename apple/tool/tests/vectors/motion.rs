#![cfg(target_os = "macos")]
use exact_apple_tool::root;
use exact_schema::StyleId;
use exact_vector::lower::{path_wire, shape_wire};
use exact_vector::record::OUTLINE_MAX_SEGMENTS;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn bake(path: &Path, name: &str, body: &str) {
    let source = format!(
        "component App:\n  state n = 0\n  state on = false\n  view:\n    svg width=100 height=100:\n{body}"
    );
    let bytes = exact_vector::bake_uikit(&contract::compile(&source).unwrap()).unwrap();
    fs::write(path.join(name), &bytes[12..]).unwrap();
}

/// Compiles Swift for Mac Catalyst, where UIKit draws without a simulator.
pub(super) fn catalyst(folder: &Path, sources: &[PathBuf]) -> Command {
    let sdk = Command::new("xcrun")
        .args(["--sdk", "macosx", "--show-sdk-path"])
        .output()
        .unwrap();
    let sdk = String::from_utf8(sdk.stdout).unwrap();
    let sdk = sdk.trim();
    let support = format!("{sdk}/System/iOSSupport");
    let mut compile = Command::new("xcrun");
    compile
        .args(["--sdk", "macosx", "swiftc", "-sdk", sdk, "-target"])
        .arg(format!(
            "{}-apple-ios17.0-macabi",
            std::env::consts::ARCH.replace("aarch64", "arm64")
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
        .args(["VECTOR_CLIPS", "VECTOR_MOTION", "VECTOR_DASHES"].map(|name| format!("-D{name}")))
        .args(sources)
        .args(["-o", "draw"])
        .current_dir(folder);
    compile
}

/// The UIKit view with its moving parts.
pub(super) const VIEW: [&str; 4] = ["VectorRecord", "VectorView", "VectorMotion", "VectorDashes"];

pub(super) fn swift(name: &str) -> PathBuf {
    root().join(format!("apple/{name}.swift"))
}

fn run(path: &Path, args: &[String]) {
    let mut sources = VIEW.map(|n| swift(&format!("vectors/swift/{n}"))).to_vec();
    sources.extend(
        [
            "vectors/Timing",
            "transform/TransitionTiming",
            "tool/tests/vectors/Motion",
        ]
        .map(swift),
    );
    assert!(catalyst(path, &sources).status().unwrap().success());
    let ran = Command::new(path.join("draw"))
        .args(args)
        .current_dir(path)
        .status();
    assert!(ran.unwrap().success());
}

const OFFSETS: [f32; 9] = [0.0, 63.0, 100.0, 251.5, 252.0, 300.0, -40.0, 1e6, -3e7];

#[test]
fn moving_dashes_cover_the_pixels_of_still_ones() {
    let dir = tempfile::tempdir().unwrap();
    let ring = |[circle, rect]: [&str; 2]| {
        format!(
            r##"      circle cx=50 cy=50 r=40 fill="none" stroke="red" stroke-width=8 stroke-dasharray=252 stroke-dashoffset={circle}
      rect x=20 y=30 width=20 height=30 rx=6 fill="none" stroke="blue" stroke-width=3 stroke-linecap="round" stroke-dasharray="9 5 3" stroke-dashoffset={rect} transform="translate(8 2) rotate(12)" clip-path="url(#half)"
      clipPath id="half":
        rect x=18 y=28 width=30 height=22
"##
        )
    };
    bake(dir.path(), "moving", &ring(["n"; 2]));
    for (i, offset) in OFFSETS.iter().enumerate() {
        // An odd dash list repeats, so the two periods are 504 and 34.
        let within = [504.0, 34.0].map(|period| (offset % period).to_string());
        bake(
            dir.path(),
            &format!("still{i}"),
            &ring(within.each_ref().map(String::as_str)),
        );
    }
    // More dashes than a host cuts, and what it draws instead.
    let line = |path: &str| format!("      path {path} stroke=\"red\" stroke-width=8\n");
    let long = "M-3000 50H3000";
    bake(
        dir.path(),
        "many",
        &line("d=(on ? \"M0 0H9\" : \"M0 9H9\") stroke-dasharray=\"6 4\""),
    );
    bake(dir.path(), "solid", &line(&format!("d=\"{long}\"")));
    fs::write(dir.path().join("long"), path_wire(long).unwrap()).unwrap();
    run(dir.path(), &OFFSETS.map(|n| n.to_string()));
}

#[test]
fn a_path_from_data_can_have_as_many_segments_as_the_engine_sends() {
    let dir = tempfile::tempdir().unwrap();
    let zigzag: String = (0..OUTLINE_MAX_SEGMENTS - 1)
        .map(|i| format!("L{} {}", i % 100, i / 170))
        .collect();
    let long = format!("M0 0{zigzag}");
    let line = |path: &str| format!("      path {path} fill=\"none\" stroke=\"red\"\n");
    bake(
        dir.path(),
        "bound",
        &line("d=(on ? \"M0 0H9\" : \"M0 9H9\")"),
    );
    bake(dir.path(), "literal", &line(&format!("d=\"{long}\"")));
    fs::write(dir.path().join("long"), path_wire(&long).unwrap()).unwrap();
    run(dir.path(), &["segments".into()]);
}

/// The outline that the engine sends for the first shape of a drawing.
fn outline(shape: &str, bound: &[(StyleId, f32)]) -> Vec<u8> {
    let source = format!(
        "component App:\n  state n = 0\n  view:\n    svg width=100 height=100:\n      {shape}\n"
    );
    let plan = contract::compile(&source).unwrap();
    let is_shape = |n: exact_plan::NodesRow| n.node_type == exact_schema::NodeType::SvgRect as u8;
    let site = plan.nodes.iter().position(is_shape).unwrap();
    shape_wire(&plan, site as u32, |id| {
        bound.iter().find(|b| b.0 as u16 == id).map(|b| b.1)
    })
    .unwrap()
}

#[test]
fn transitions_play_on_the_layer_of_the_shape() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let linear = |name: &str| format!(r#"transition="{name} 400ms linear 100ms""#);
    let ring = r##"circle cx=50 cy=50 r=40 fill="none" stroke-width=8"##;
    let colour = r##"(n == 0 ? "#ff0000" : "#0000ff")"##;
    for (name, shape) in [
        (
            "r",
            format!(
                "circle cx=50 cy=50 r=(n) fill=\"red\" stroke=\"blue\" stroke-width=4 {}",
                linear("r")
            ),
        ),
        (
            "dash",
            format!(
                "{ring} stroke=\"red\" stroke-dasharray=252 stroke-dashoffset=(n) {}",
                linear("stroke-dashoffset")
            ),
        ),
        (
            "fill",
            format!("circle cx=50 cy=50 r=40 fill={colour} {}", linear("fill")),
        ),
        (
            "stroke",
            format!("{ring} stroke={colour} {}", linear("stroke")),
        ),
        (
            "faded",
            format!(
                "{ring} stroke={colour} stroke-opacity=(n) {}",
                linear("stroke")
            ),
        ),
        (
            "d",
            format!(
                "path d=`M${{n}} 5 L95 50 5 95Z` stroke=\"blue\" stroke-width=4 {}",
                linear("d")
            ),
        ),
        (
            "dashed",
            format!(
                "path d=`M${{n}} 5 L95 50 5 95Z` stroke=\"blue\" stroke-width=4 stroke-dasharray=\"9 5\" {}",
                linear("d")
            ),
        ),
        (
            "draws",
            format!(
                "path d=`M${{n}} 5 L95 50 5 95Z` stroke=\"blue\" stroke-width=4 pathLength=1 stroke-dasharray=1 stroke-dashoffset=(n) {}",
                linear("stroke-dashoffset")
            ),
        ),
        (
            "spring",
            format!("circle r=(n) fill=\"red\" transition=\"r -exact-spring(200, 20, 1)\""),
        ),
    ] {
        bake(path, name, &format!("      {shape}\n"));
    }
    let rect = format!(
        "rect x=20 y=(n) width=60 height=(n) rx=(n) fill=\"red\" stroke=\"blue\" stroke-width=6 {}",
        r#"transition="height 400ms linear 100ms, y 400ms linear 100ms, rx 400ms linear 100ms""#
    );
    bake(path, "rect", &format!("      {rect}\n"));
    for (i, n) in [0.0, 30.0, 60.0].into_iter().enumerate() {
        let wire = outline(
            &rect,
            &[
                (StyleId::Y, 5.0 + n / 2.0),
                (StyleId::Height, n),
                (StyleId::Rx, n / 3.0),
            ],
        );
        fs::write(path.join(format!("rect{i}")), wire).unwrap();
        let d = format!("M{n} 5 L95 50 5 95Z");
        fs::write(path.join(format!("d{i}")), path_wire(&d).unwrap()).unwrap();
    }
    fs::write(
        path.join("other"),
        path_wire("M0 5 L95 50 5 95 9 9Z").unwrap(),
    )
    .unwrap();
    for count in [8, 64] {
        let shape = format!("      circle r=4 fill={colour} {}\n", linear("fill"));
        bake(path, &format!("many{count}"), &shape.repeat(count));
    }
    run(path, &["transitions".into()]);
}
