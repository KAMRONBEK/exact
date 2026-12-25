use exact_apple_tool::{root, run_swift, sdk_tool, simulator::Simulator, strings, Result};
use std::fs;

#[test]
#[ignore = "plays a touch beside a UIKit switch on a simulator"]
fn a_switch_that_changes_under_the_finger_does_not_turn() -> Result<()> {
    let fixture = tempfile::tempdir().map_err(|e| e.to_string())?;
    let dir = fixture.path();
    let sdk = sdk_tool(
        "xcrun",
        &strings(&["--sdk", "iphonesimulator", "--show-sdk-path"]),
    )?;
    let switch = include_str!("../../../swift/Switch.swift");
    let class = &switch[switch.find("/// Native `UISwitch`").unwrap()..];
    let class = &class[..class.find("extension SessionView {").unwrap()];
    let source = format!(
        "{}{class}",
        include_str!("../../../controls/SwitchSurround.swift")
    );
    let probe = root().join("apple/tool/tests/accessibility/SwitchTouch.swift");
    let build = |name: &str, from: &str, to: &str| -> Result<_> {
        assert_eq!(source.matches(from).count(), 1, "{name}");
        let file = dir.join(format!("{name}.swift"));
        fs::write(&file, source.replace(from, to)).map_err(|e| e.to_string())?;
        let out = dir.join(name);
        let files = [&file, &probe].map(|path| path.display().to_string());
        let target = "arm64-apple-ios16.0-simulator";
        let mut args = strings(&["swiftc", "-parse-as-library", "-sdk", &sdk]);
        args.extend(strings(&["-target", target, "-swift-version", "5"]));
        args.extend(files);
        args.extend(["-o".into(), out.display().to_string()]);
        run_swift(&args, dir)?;
        Ok(out)
    };
    let guard = "guard isEnabled, let node, ";
    let whole = build("whole", guard, guard)?;
    let seeds = [
        (
            build("enabled", guard, "guard let node, ")?,
            "a switch disabled under the finger turned",
        ),
        (
            build("shown", "host?.views[node] === self", "true")?,
            "a switch that left under the finger turned",
        ),
        (
            build(
                "row",
                "(tap.view as? SwitchSurround)?.touched == node",
                "true",
            )?,
            "a switch given to another row under the finger turned",
        ),
    ];
    let mut device = Simulator::named(&format!("switch-touch-{}", std::process::id()))?;
    let run = device.run_probe(&whole)?;
    let error = String::from_utf8_lossy(&run.stderr);
    assert!(run.status.success(), "{error}");
    for (probe, reason) in seeds {
        let run = device.run_probe(&probe)?;
        let error = String::from_utf8_lossy(&run.stderr);
        assert!(!run.status.success() && error.contains(reason), "{error}");
    }
    device.delete()
}
