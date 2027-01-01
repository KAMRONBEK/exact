use super::super::core_product::Own;
use super::super::prebuilt_reader_tests::Linked;
use super::super::{BuildAction, Options};
use super::*;
use std::collections::BTreeMap;

fn sources(dir: &Path, out: &mut Vec<String>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        if path.is_dir() {
            if !["target", "tests"].contains(&name) {
                sources(&path, out);
            }
        } else if name.ends_with(".swift") || name.ends_with(".rs") && !name.starts_with("moments")
        {
            out.push(fs::read_to_string(&path).unwrap());
        }
    }
}

/// A call whose function nobody declares would be left out of every app, without a word.
#[test]
fn a_feature_declares_each_function_that_a_moment_calls() {
    let mut texts = Vec::new();
    sources(&crate::root().join("apple"), &mut texts);
    let given: BTreeSet<&str> = texts.iter().flat_map(|text| declared(text)).collect();
    // The builder writes this name from a variable.
    let named = |name: &str| name == "closeScreenRequests";
    let calls = MOMENTS.iter().flat_map(|(_, _, calls)| *calls);
    let names = calls.map(|call| call.split('(').next().unwrap());
    let missing = names.filter(|name| !given.contains(name) && !named(name));
    assert_eq!(Vec::from_iter(missing), [] as [&str; 0]);
}

#[test]
fn a_moment_calls_what_the_app_links_in_the_order_of_the_list() {
    let sounds = "@MainActor\nfunc closeSounds(_ view: SessionView) {\n}\n";
    let motion = "@MainActor func closeMotionHost(_ view: SessionView) { stop() }\n\
                  @MainActor func syncMotionApplyHook(_ view: SessionView, _ ids: Set<UInt32>) {}\n";
    let not_linked = "private func closeTabBarHost(_: some UIView) {}\n\
                      func closeRefreshHost<T: UIView>(_: T) {}\n\
                      func resetRecycledVideo() {}\n";
    let text = moments([motion, not_linked, sounds]);
    let close = "import UIKit\n@MainActor func closeLinkedHosts(_ host: SessionView) {\n  \
                 closeSounds(host)\n  closeMotionHost(host)\n}\n";
    assert!(text.starts_with(close), "{text}");
    assert_eq!(text.matches("func ").count(), 2, "{text}");
    assert!(text.contains("{\n  syncMotionApplyHook(host, changed())\n}\n"));
    assert_eq!(moments([not_linked]), "import UIKit\n");
    let canvas = moments([include_str!("../../../world/swift/ModelCanvas.swift")]);
    assert!(canvas.contains("retireModelCanvas(view)"), "{canvas}");
    let native = moments([crate::build::native_views::NATIVE_VIEW_HOOKS]);
    assert!(native.contains("retireNativeView(host, view, keepingDisplay: departing)"));
}

#[test]
fn a_build_writes_the_moments_of_what_it_links() {
    let link = |build, app| {
        let source = crate::root().join(app);
        let linked = Linked::of(build, Options::release(false), &source, &BTreeMap::new());
        fs::read_to_string(linked.unwrap().out.path().join("Moments.swift")).unwrap()
    };
    let every = link(
        BuildAction::LinkOwn(Own::DynamicCore),
        "apple/development/app.contract",
    );
    for call in [
        "closeMotionHost(host)",
        "retireTransformHook(host, id, keepingDisplay: departing || held)",
        "resetRecycledScrollEdge(host, id, view)",
    ] {
        assert!(every.contains(&format!("\n  {call}\n")), "{call}: {every}");
    }
    let hello = BuildAction::LinkOwn(Own::Core);
    assert_eq!(link(hello, "apps/hello/app.contract"), "import UIKit\n");
}

#[test]
#[ignore = "reuses a UIKit label on an owned simulator"]
fn a_recycled_row_releases_its_pointer() -> crate::Result<()> {
    pointer_probe("PointerReuse", true)
}

#[test]
#[ignore = "sends UIKit touches without the optional contact reader on an owned simulator"]
fn pointer_modifiers_without_touch_facts() -> crate::Result<()> {
    pointer_probe("PointerModifiers", false)
}

fn pointer_probe(probe: &str, detailed: bool) -> crate::Result<()> {
    use crate::build::{swift_hooks::SwiftHooks, swift_link::context_sources};
    use crate::simulator::{simctl, Simulator};
    let dir = tempfile::tempdir()?;
    let hooks = SwiftHooks {
        pointer_events: true,
        touch_facts: detailed,
        pointer_samples: detailed,
        ..Default::default()
    };
    let tests = crate::root().join("apple/tool/tests/gestures");
    let mut sources = vec![
        tests.join("PointerHost.swift"),
        tests.join(format!("{probe}.swift")),
    ];
    context_sources(&mut sources, &hooks, false, false);
    let mut links = String::from("import UIKit\n");
    hooks.emit_pointer_stubs(&mut links);
    let file = dir.path().join("Links.swift");
    fs::write(&file, links)?;
    sources.push(file);
    link(dir.path(), &mut sources)?;
    let binary = dir.path().join(probe);
    let mut args = crate::strings(&[
        "--sdk",
        "iphonesimulator",
        "swiftc",
        "-target",
        "arm64-apple-ios16.0-simulator",
        "-o",
        binary.to_str().unwrap(),
    ]);
    args.extend(sources.iter().map(|p| p.display().to_string()));
    crate::run_swift(&args, dir.path())?;
    let mut device = Simulator::named(probe)?;
    let result = simctl(&["spawn", &device.id, binary.to_str().unwrap()]);
    let deleted = device.delete();
    result?;
    deleted
}
