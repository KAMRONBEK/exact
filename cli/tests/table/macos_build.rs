use super::*;

#[test]
fn build_macos_dmg_and_sign_identity_refusal_matrix_and_plan_contract() {
    let app: &[(&str, &[u8])] = &[("app.contract", b"component App\n  view\n    text \"hi\"\n")];

    // `--dmg` on non-macos host is refused loudly.
    let (web_dmg, _) = run("exact build web --release --dmg", app);
    assert_eq!(web_dmg.verdict, Verdict::Usage);
    assert_eq!(web_dmg.findings[0].id, "cli.host-unsupported");

    // Distribution signing has its own admission rules.
    let (ios_sign, _) = run("exact build ios --release --sign-identity DevID", app);
    assert_eq!(ios_sign.verdict, Verdict::Usage);
    assert_eq!(ios_sign.findings[0].id, "cli.unexpected-argument");

    // `--dmg` without `--release` on macOS is refused loudly.
    let (dev_dmg, _) = run("exact build macos --dmg", app);
    assert_eq!(dev_dmg.verdict, Verdict::Usage);
    assert_eq!(dev_dmg.findings[0].id, "cli.argument-malformed");

    // `--sign-identity` without `--release` on macOS is refused loudly.
    let (dev_sign, _) = run("exact build macos --sign-identity DevID", app);
    assert_eq!(dev_sign.verdict, Verdict::Usage);
    assert_eq!(dev_sign.findings[0].id, "cli.argument-malformed");

    // `--sign-identity` combined with `--unsigned` is refused loudly.
    let (both, _) = run(
        "exact build macos --release --unsigned --sign-identity DevID",
        app,
    );
    assert_eq!(both.verdict, Verdict::Usage);
    assert_eq!(both.findings[0].id, "cli.argument-malformed");

    // `--plan` dry-run with `--dmg` passes with schema-valid null packaging fields and `distributable: false`.
    let (plan, _) = run("exact build macos --release --dmg --plan", app);
    assert_eq!(plan.verdict, Verdict::Pass, "{:#?}", plan.findings);
    if !cfg!(target_os = "macos") {
        assert_eq!(
            plan.result.get("build_mode"),
            Some(&serde_json::Value::Null)
        );
        let (build, _) = run("exact build macos --release --unsigned", app);
        assert_ne!(build.verdict, Verdict::Pass);
        assert!(build.findings[0].message.contains("Xcode"));
    }
    assert_eq!(plan.result["dmg"], serde_json::Value::Null);
    assert_eq!(plan.result["dsym_archive"], serde_json::Value::Null);
    assert_eq!(plan.result["symbol_archive"], serde_json::Value::Null);
    assert_eq!(plan.result["distributable"], serde_json::json!(false));

    // `exact dev macos --pick` is refused loudly.
    let (pick_mac, _) = run("exact dev macos --pick --once", app);
    assert_eq!(pick_mac.verdict, Verdict::Environment);
    assert_eq!(pick_mac.findings[0].id, "dev.refused");

    // `exact check <host>` reports plan-admission refusals with source ranges across ios/macos/android.
    let unsupported: &[(&str, &[u8])] = &[(
        "app.contract",
        b"component App:\n  view:\n    button \"Hello\" user-select=\"text\"\n",
    )];
    for cmd in [
        "exact check ios app.contract",
        "exact check macos app.contract",
        "exact check android app.contract",
    ] {
        let (checked, _) = run(cmd, unsupported);
        assert_eq!(checked.verdict, Verdict::Findings, "{cmd}: {checked:?}");
        let finding = checked
            .findings
            .iter()
            .find(|f| f.actual.as_deref() == Some("value.style.user_select"))
            .unwrap_or_else(|| {
                panic!(
                    "{cmd} missing value.style.user_select: {:?}",
                    checked.findings
                )
            });
        let range = finding
            .range
            .as_ref()
            .unwrap_or_else(|| panic!("{cmd} finding must carry a source range: {finding:?}"));
        assert_eq!(range.line, 3, "{cmd}: {range:?}");
    }
}

#[test]
fn build_macos_notarization_requires_an_explicit_direct_release_identity() {
    let app: &[(&str, &[u8])] = &[(
        "app.contract",
        b"component App:\n  view:\n    text \"hi\"\n",
    )];
    for bad in [
        "web --release --sign-identity Example",
        "macos --release",
        "macos --release --unsigned --sign-identity Example",
        "macos --release --profile app-store --sign-identity Example",
        "macos --sign-identity Example",
        "macos --release --sign-identity -",
    ] {
        let cmd = format!("exact build {bad} --plan --notary-profile Local");
        let (refusal, _) = run(&cmd, app);
        assert_eq!(refusal.verdict, Verdict::Usage, "{cmd}");
    }
    let (preview, _) = run(
        "exact build macos --release --sign-identity Example --notary-profile Local --dmg --plan",
        app,
    );
    assert_eq!(preview.verdict, Verdict::Pass, "{:?}", preview.findings);
    assert_eq!(preview.result["notarized"], false);
    assert_eq!(preview.result["distributable"], false);
}

#[test]
fn mac_host_packs_require_one_pinned_operation() {
    for bad in [
        "ios --release --export-host-pack",
        "macos --release --host-pack Pack --allow-unpinned-host-pack",
        "macos --release --host-pack Pack --export-host-pack",
    ] {
        let cmd = format!("exact build {bad} --plan");
        let (refusal, _) = run(&cmd, &[]);
        assert_eq!(refusal.verdict, Verdict::Usage, "{cmd}");
    }
    for flags in [
        "--host-pack Pack",
        "--export-host-pack",
        "--release --host-pack Pack",
        "--release --export-host-pack",
    ] {
        let cmd = format!("exact build macos --plan {flags}");
        let (preview, _) = run(&cmd, &[]);
        assert_eq!(
            preview.verdict,
            Verdict::Pass,
            "{cmd}: {:?}",
            preview.findings
        );
        assert!(preview.result["macos_host_pack"].is_null());
    }
}
