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
    let league = build("league")?;
    let reader = build("reader")?;
    assert!(!sender.bundle.join("PlugIns").exists());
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
