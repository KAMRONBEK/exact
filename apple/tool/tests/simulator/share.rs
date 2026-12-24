use super::*;

#[path = "../support/ui.rs"]
mod ui;

#[test]
#[ignore = "presents the system share sheet between two standalone apps"]
fn a_share_survives_the_sender_and_opens_once() -> Result<()> {
    let fixtures = root().join("apple/tool/tests/simulator/share");
    let build =
        |name: &str| build::build_simulator_app(name, &fixtures.join(name).join("app.contract"));
    let sender = build("sender")?;
    let reader = build("reader")?;
    let app = tempfile::tempdir()?;
    let dir = app.path();
    for file in ["app.json", "app.contract"] {
        fs::copy(fixtures.join("league").join(file), dir.join(file))?;
    }
    fs::copy(fixtures.join("league/share.ts"), dir.join("parse.ts"))?;
    fs::write(dir.join("share.ts"), include_str!("share/faults.ts"))?;
    let league = build::build_simulator_app("league", &dir.join("app.contract"))?;
    assert!(!sender.bundle.join("PlugIns").exists());
    for (app, handles) in [(&league, true), (&reader, false)] {
        let extension = app.bundle.join("PlugIns/ExactShare.appex");
        let plist = extension.join("Info.plist");
        let json = exact_apple_tool::run(
            "plutil",
            &exact_apple_tool::strings(&["-convert", "json", "-o", "-", plist.to_str().unwrap()]),
        )?;
        let info: Value = serde_json::from_str(&json)?;
        assert_eq!(
            info["ExactShareHandler"].as_str(),
            handles.then_some("submitShared")
        );
        assert_eq!(info["ExactShareField"].as_str(), handles.then_some("text"));
        assert_eq!(extension.join("share.ibc").is_file(), handles);
        let binary = fs::read(extension.join("ExactShare"))?;
        assert_eq!(binary.windows(9).any(|s| s == b"share.ibc"), handles);
    }
    let mut device = Simulator::named_for_automation("share-text")?;
    for app in [&league, &reader, &sender] {
        device.install(app)?;
    }
    let result = ["testReceiveText", "testReceiveLink"]
        .into_iter()
        .try_for_each(|test| ui::run_xctest(&device, test, include_str!("share/Observe.swift")));
    device.delete()?;
    result
}
