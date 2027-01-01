use super::*;

#[test]
fn control_commands_wait_for_their_own_decision() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let commands = include_str!("../../../keyboard/ControlFocus.swift");
    let start = commands.find("  func activationKeys(").unwrap();
    let end = commands
        .find("  override var preferredFocusEnvironments")
        .unwrap();
    let fields = include_str!("../../../keyboard/FieldKeys.swift");
    let held = &fields[..fields.find("// Observe one hardware press").unwrap()];
    let receive = &fields[fields.find("extension SessionView {").unwrap()
        ..fields.find("private func postControlKey").unwrap()];
    let source = dir.path().join("Commands.swift");
    fs::write(
        &source,
        format!(
            "{held}\n{receive}\nextension SessionView {{\n{}\n}}",
            &commands[start..end]
        ),
    )?;
    let bin = dir.path().join("keys");
    let probe = root().join("apple/tool/tests/accessibility/KeyDecisions.swift");
    let keys = root().join("apple/keyboard/ControlKey.swift");
    run(
        "xcrun",
        &strings(&[
            "swiftc",
            "-parse-as-library",
            "-module-alias",
            "UIKit=Foundation",
            source.to_str().unwrap(),
            keys.to_str().unwrap(),
            probe.to_str().unwrap(),
            "-o",
            bin.to_str().unwrap(),
        ]),
    )?;
    run(bin.to_str().unwrap(), &[])?;
    Ok(())
}
