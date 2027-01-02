use super::*;

#[test]
#[ignore = "closes alerts in every way through XCTest and reads their toggle events"]
fn an_alert_reports_when_it_opens_and_closes() -> Result<()> {
    let product = build::build_app_core_from(
        Options {
            simulator: true,
            development: false,
            reference: false,
        },
        "alert-toggle",
        &root().join("apple/tool/tests/alerts/toggle.contract"),
    )?;
    let out = tempfile::tempdir().map_err(|e| e.to_string())?;
    let mut device =
        Simulator::named_for_automation(&format!("alert-toggle-{}", std::process::id()))?;
    let test = include_str!("Toggle.swift").replace("BUNDLE_ID", &product.identifier);
    let result = device
        .install(&product)
        .and_then(|()| observer::observe(&device.id, out.path(), &test, "Toggle"));
    let deleted = device.delete();
    result?;
    deleted
}
