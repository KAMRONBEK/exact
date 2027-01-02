use super::*;
#[path = "../../../../js/ibex/tests/support/deadlines.rs"]
mod deadlines;

#[test]
#[ignore = "runs the standalone and signed-in Swift HTTP senders on the iOS Simulator"]
fn actor_deadlines() {
    let idp = provider(0, "acct-a");
    let scratch = tempfile::tempdir().unwrap();
    let driver = Driver::build_in(scratch.path().join("driver"));
    let device = simulator::Simulator::fresh_named(&format!(
        "f3-actor-deadlines-on-devices-{}",
        std::process::id()
    ))
    .unwrap();
    for account in [false, true] {
        let mut steps = vec!["launch"];
        let app = if account {
            steps.extend(["tap Sign in", "sheet required", "wait Profile acct-a"]);
            notebook_at(port(&idp), |source| {
                let actions = deadlines::ACTIONS.replace("path(\"home\")", "path(\"notes\")");
                source
                    .replace("  action signIn:", &format!("{actions}  action signIn:"))
                    .replace(
                        "    column gap=8:\n",
                        &format!("    column gap=8:\n{}", deadlines::VIEW),
                    )
            })
        } else {
            tempfile::tempdir().unwrap()
        };
        let server = deadlines::install(app.path());
        let product = build::build_path(
            build::Options {
                development: true,
                ..OPTIONS
            },
            if account {
                "account-deadline"
            } else {
                "actor-deadline"
            },
            &app.path().join("app.contract"),
            true,
        )
        .unwrap();
        device.install(&product).unwrap();
        let peer = std::thread::spawn(move || deadlines::serve(server));
        steps.extend([
            "tap Probe",
            "wait Ready to retire",
            "tap Retire",
            "tap Verify",
            "wait Retired",
        ]);
        driver.drive(&device, &product.identifier, &steps);
        peer.join().unwrap();
    }
}
