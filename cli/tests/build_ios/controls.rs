use super::*;

#[test]
fn recording_controls_are_checked_for_their_host_and_profile() {
    let temp = TempDir::new().unwrap();
    let dir = temp.path();
    let fixture = Path::new("../modules/packages/media/tests/record-control");
    fs::copy(fixture.join("app.json"), dir.join("app.json")).unwrap();
    fs::copy(fixture.join("app.contract"), dir.join("app.contract")).unwrap();
    let check = |args: &str| {
        let args: Vec<_> = args.split(' ').map(str::to_string).collect();
        let out = exact_cli::run(&args, dir);
        let messages: Vec<_> = out.findings.into_iter().map(|f| f.message).collect();
        messages.join("\n")
    };
    for args in ["check", "check ios", "check ios --sdk device --unsigned"] {
        assert_eq!(check(args), "", "{args}");
    }
    assert!(check("check ios --release").contains("Remove controls"));
    // The preview has no recorder, and removing the control would not give it one.
    let strict = check("check --strict");
    assert!(
        strict.contains("startAudioRecording") && !strict.contains("controls"),
        "{strict}"
    );

    let mut app: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.join("app.json")).unwrap()).unwrap();
    app.as_object_mut().unwrap().remove("host");
    fs::write(dir.join("app.json"), app.to_string()).unwrap();
    let message = check("check");
    assert!(
        message.contains("controls") && message.contains("host.ios.minimumOS"),
        "{message}"
    );
}
