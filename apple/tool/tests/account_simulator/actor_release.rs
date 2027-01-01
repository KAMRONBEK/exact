use super::*;

#[test]
#[ignore = "signs in twice to an account release on a fresh simulator"]
fn account_release_resets_its_actor_when_login_changes() {
    let idp = provider(0, "acct-a");
    let app = notebook_at(port(&idp), |source| {
        source
            .replace(
                "  action signIn:",
                r#"  mutation visits as shape number
  action increment:
    send visits = visit()
  action signIn:"#,
            )
            .replace(
                "    column gap=8:",
                r#"    column gap=8:
      if signedIn:
        text match visits { case some(n) => `Visits ${n}`, case none => "Ready" }
        button "Count" press=increment"#,
            )
    });
    let path = app.path().join("app.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    manifest["dataActor"] = serde_json::json!({"scope":"session-reset","sources":["visit"]});
    std::fs::write(path, manifest.to_string()).unwrap();
    std::fs::write(
        app.path().join("app.ts"),
        "let visits = 0\nexport function visit(): number { return ++visits }",
    )
    .unwrap();
    let product = build::build_app_from(
        OPTIONS,
        "account-actor-release",
        &app.path().join("app.contract"),
    )
    .unwrap();
    let driver = Driver::build_in(app.path().join("driver"));
    let device =
        simulator::Simulator::fresh_named(&format!("account-actor-{}", std::process::id()))
            .unwrap();
    device.install(&product).unwrap();
    driver.drive(
        &device,
        &product.identifier,
        &[
            "launch",
            "tap Sign in",
            "sheet required",
            "wait Profile acct-a",
            "tap Count",
            "wait Visits 1",
            "tap Count",
            "wait Visits 2",
            "tap Sign out",
            "wait Sign in",
            "tap Sign in",
            "sheet",
            "wait Profile acct-a",
            "tap Count",
            "wait Visits 1",
        ],
    );
}
