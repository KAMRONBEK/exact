use super::*;

#[test]
fn ios_against_checks_the_source_with_the_pinned_release_links() {
    let (_, bootstrap) = ios_fixture();
    let source = r#"component App:
  state count = 1
  view:
    column padding-top=24:
      text (count == 1 ? "Today" : "Away")
"#;
    let plan = contract::compile(source).unwrap().encode();
    let record = serde_json::to_vec(&release_record(&plan, &bootstrap, true)).unwrap();
    let pin = encode_hex(blob(&record).sha256);
    let candidate = source.replace("count == 1", "count > 0 && count < 3");
    let check = |value: &str, pin: &str, option: &str, boot: &[u8]| {
        let changed = candidate.replace("padding-top=24", value);
        super::super::run(
            &format!("exact push ios --against {pin}:App.app/App --check {option}"),
            &[
                ("app.contract", changed.as_bytes()),
                ("App.app/App", b"release"),
                ("App.app/delivery.json", boot),
                ("linked-expressions.json", &record),
            ],
        )
        .0
    };
    let inset = r#"padding-top="env(safe-area-inset-top)""#;
    let out = check(inset, &pin, "", &bootstrap);
    assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
    assert_eq!(out.result["ios_styles"]["status"], "partial");
    assert_eq!(out.result["ios_expressions"]["missing_uses"], 0);
    let out = check(r#"padding-top="calc(33.333% + 8px)""#, &pin, "", &bootstrap);
    assert_eq!(out.result["ios_styles"]["status"], "refused", "{out:?}");
    let why = &out.findings[0].message;
    assert!(
        why.contains("element") && why.contains("padding-top at offset"),
        "{why}"
    );
    let out = check(
        r#"position=(count == 1 ? "absolute" : "relative")"#,
        &pin,
        "",
        &bootstrap,
    );
    assert!(
        out.findings[0]
            .message
            .contains("The installed app cannot read View element 0, position at offset 24."),
        "{out:?}"
    );
    let out = check(r#"margin-top="-33.333%""#, &pin, "", &bootstrap);
    assert_eq!(out.result["ios_admission"]["status"], "refused", "{out:?}");
    assert!(out.findings[0].message.contains("margin-top"));
    let out = check(inset, "wrong", "", &bootstrap);
    assert_eq!(out.result["ios_styles"]["status"], "not checked");
    assert!(out.findings[0].message.contains("digest mismatch"));
    let out = check(inset, &pin, "", b"changed");
    assert_eq!(out.result["ios_styles"]["status"], "not checked");
    assert!(out.findings[0]
        .message
        .contains("Bootstrap digest mismatch"));
    assert_ne!(
        check(inset, &pin, "--publish", &bootstrap).verdict,
        Verdict::Pass
    );
}

#[test]
fn ios_against_names_each_unlinked_element() {
    let (_, bootstrap) = ios_fixture();
    let source =
        "component App:\n  view:\n    column padding-top=24:\n      text \"Hi\" padding-top=24\n";
    let changed = source.replace("padding-top=24", r#"padding-top="calc(33.333% + 8px)""#);
    let out = source_check(source, &changed, &bootstrap);
    let why = &out.findings[0].message;
    assert!(
        why.contains("element 0, padding-top") && why.contains("element 1, padding-top"),
        "{why}"
    );
    assert_eq!(why.matches("padding-top at offset").count(), 2, "{why}");
    assert_eq!(out.result["ios_styles"]["missing_bindings"], 2);
}

fn source_check(source: &str, changed: &str, bootstrap: &[u8]) -> exact_op::Envelope {
    let plan = contract::compile(source).unwrap().encode();
    let record = serde_json::to_vec(&release_record(&plan, bootstrap, true)).unwrap();
    let pin = encode_hex(blob(&record).sha256);
    super::super::run(
        &format!("exact push ios --against {pin}:App.app/App --check"),
        &[
            ("app.contract", changed.as_bytes()),
            ("App.app/App", b"release"),
            ("App.app/delivery.json", bootstrap),
            ("linked-expressions.json", &record),
        ],
    )
    .0
}

#[test]
fn ios_against_checks_the_installed_capabilities() {
    let (_, bootstrap) = ios_fixture();
    let mut boot: serde_json::Value = serde_json::from_slice(&bootstrap).unwrap();
    let source = r#"type Counts = { late: number }
component App:
  resource frames = exactFrames() as shape Counts
  view:
    text `${frames.late}`
"#;
    let mut check = |names| {
        boot["linked_capabilities"] = names;
        source_check(source, source, &serde_json::to_vec(&boot).unwrap())
    };
    let out = check(serde_json::json!(["host.ios.v1.frame_counts"]));
    assert_eq!(out.verdict, Verdict::Pass, "{out:?}");
    let out = check(serde_json::json!(["host.ios.v1.screen_turn"]));
    assert_ne!(out.verdict, Verdict::Pass, "{out:?}");
    assert!(out.findings[0].message.contains("host.ios.v1.frame_counts"));
    assert_eq!(out.result["ios_styles"]["status"], "partial");
    assert_eq!(out.result["ios_expressions"]["status"], "checked");
    assert_eq!(out.result["ios_kinds"]["status"], "checked");
}

#[test]
fn ios_against_and_the_store_agree_on_capabilities() {
    use exact_apple_tool::build::delivery::ios_needs;
    let sheet = r#"component App:
  view:
    column navigationKey="details" navigationPresentation="modal" navigationDetent="medium large":
      text "Details"
"#;
    let plain = sheet.replace(r#" navigationDetent="medium large""#, "");
    let changed = sheet.replace("medium large", "large");
    let (_, bootstrap) = ios_fixture();
    let mut boot: exact_delivery::DeliveryBootstrap = serde_json::from_slice(&bootstrap).unwrap();
    // An older build can link the detent reader without recording a table.
    let linked = ios_needs(&contract::compile(sheet).unwrap());
    let with = |extra: &str| {
        let mut names = linked.clone();
        names.insert(extra.to_owned());
        names
    };
    let worlds = with("host.ios.v1.worlds:world#abc");
    let code = with("host.ios.v1.app-code#abc");
    for (installed, after, reason) in [
        (linked.clone(), sheet, ""),
        (linked.clone(), &plain, "route settings"),
        (linked.clone(), &changed, "route settings"),
        (Default::default(), sheet, "route settings"),
        (with("host.ios.v1.frame_counts"), sheet, ""),
        (worlds, sheet, "canvas worlds"),
        (code, sheet, "compiled app code"),
        (
            with("host.ios.v1.widget:weather#abc"),
            sheet,
            "widget weather",
        ),
        (
            with("host.ios.v1.activity:ride#abc"),
            sheet,
            "live activity ride",
        ),
    ] {
        let mut f = Fixture::new();
        f.envelope.target = boot.target.clone();
        f.envelope.linked_capabilities = installed.clone();
        boot.linked_capabilities = installed;
        let plan = contract::compile(after).unwrap();
        let mut update = f.manifest(&[("hello.plan", &plan.encode())]);
        update.linked_capabilities = ios_needs(&plan);
        let signed = f.signed(1, &update);
        let staged = f.open().stage_update(signed.input(), SCHEMA);
        let out = source_check(sheet, after, &serde_json::to_vec(&boot).unwrap());
        assert_eq!(staged.is_ok(), reason.is_empty(), "{after}: {staged:?}");
        assert_eq!(
            out.verdict == Verdict::Pass,
            staged.is_ok(),
            "{staged:?} vs {out:?}"
        );
        if !reason.is_empty() {
            assert!(staged.unwrap_err().to_string().contains(reason));
            assert!(out.findings[0].message.contains(reason), "{out:?}");
        }
    }
}

#[test]
fn ios_against_reports_an_oversized_bootstrap_before_comparing_digests() {
    use exact_delivery::BOOTSTRAP_LIMIT;
    let (_, mut bootstrap) = ios_fixture();
    let source = std::str::from_utf8(PLAN).unwrap();
    bootstrap.resize(BOOTSTRAP_LIMIT, b' ');
    assert_eq!(
        source_check(source, source, &bootstrap).verdict,
        Verdict::Pass
    );
    bootstrap.extend(b"  ");
    let out = source_check(source, source, &bootstrap);
    let why = &out.findings[0].message;
    assert!(
        why.contains("delivery.json") && why.contains(&BOOTSTRAP_LIMIT.to_string()),
        "{why}"
    );
    assert_eq!(out.result["ios_expressions"]["status"], "not checked");
}

#[test]
fn ios_style_count_describes_its_unit_in_the_reference() {
    let push = exact_cli::table::OPERATIONS
        .iter()
        .find(|op| op.verb == "push")
        .unwrap();
    let schema: serde_json::Value = serde_json::from_str(push.output).unwrap();
    let field = &schema["properties"]["ios_styles"]["properties"]["missing_bindings"];
    assert_eq!(field["type"], "integer");
    let unit = field["description"].as_str().unwrap();
    assert!(
        unit.contains("element") && unit.contains("property"),
        "{unit}"
    );
}

#[test]
fn ios_against_reports_one_site_when_uikit_refuses_the_guide_example() {
    let guide = include_str!("../../../toolchain/guides/app.md");
    let examples = super::super::examples::parse(guide, std::path::Path::new("app.md"));
    let source = examples
        .iter()
        .find(|block| block.is_app() && block.body.matches("margin-top=24").count() == 2)
        .expect("the iOS guide needs its two-margin example")
        .body
        .as_str();
    let (_, bootstrap) = ios_fixture();
    let changed = source.replace("margin-top=24", r#"margin-top="-33.333%""#);
    let out = source_check(source, &changed, &bootstrap);
    assert_eq!(out.result["ios_admission"]["status"], "refused", "{out:?}");
    let why = &out.findings[0].message;
    assert!(
        why.contains("element 0, margin-top") && !why.contains("element 1,"),
        "{why}"
    );
    for check in ["ios_styles", "ios_expressions", "ios_kinds"] {
        assert_eq!(out.result[check]["status"], "not checked");
    }
    let fixed = changed.replacen(r#"margin-top="-33.333%""#, "margin-top=24", 1);
    let next = source_check(source, &fixed, &bootstrap);
    assert!(
        next.findings[0].message.contains("element 1, margin-top"),
        "{next:?}"
    );
}

#[test]
fn ios_against_checks_readers_even_when_style_alternatives_are_unchanged() {
    let (_, bootstrap) = ios_fixture();
    let panel = r#"component App:
  state shown = true
  view:
    view display=(shown ? "block" : "none"):
      text "Today"
"#;
    let text = panel.replace(
        "view display=(shown ? \"block\" : \"none\"):\n      text \"Today\"",
        "view:\n      text \"Today\" display=(shown ? \"block\" : \"none\")",
    );
    let direct = r#"component App:
  state query = " "
  view:
    column display=(query.trim().isEmpty() ? "flex" : "none"):
      text "Today" filter=(query == " " ? "none" : "blur(4px)")
"#;
    let call = direct.replace(r#"query == " ""#, "query.trim().isEmpty()");
    for (installed, candidate, property, offset) in
        [(direct, call, "filter", 56), (panel, text, "display", 11)]
    {
        let refused = source_check(installed, &candidate, &bootstrap);
        assert_eq!(
            refused.result["ios_styles"]["missing_bindings"], 1,
            "{refused:?}"
        );
        assert!(refused.findings[0].message.contains(&format!(
            "The installed app cannot read Text element 1, {property} at offset {offset}."
        )));
        let matched = source_check(&candidate, &candidate, &bootstrap);
        assert_eq!(matched.verdict, Verdict::Pass, "{matched:?}");
    }
}

#[test]
fn ios_against_warns_when_the_archived_root_runs_out_soon() {
    let (_, bootstrap) = ios_fixture();
    let source = "component App:\n  view:\n    text \"Hello\"\n";
    let out = source_check(source, source, &bootstrap);
    assert_eq!(out.verdict, Verdict::Pass, "{out:?}");
    assert!(
        out.findings
            .iter()
            .any(|f| f.message.contains("runs out in less than a day")),
        "{out:?}"
    );
}

#[test]
fn an_expired_archive_does_not_imply_that_installs_lack_a_renewal() {
    let (mut fixture, bootstrap) = ios_fixture();
    fixture.root.issued_at = 1_699_999_000;
    fixture.root.expires_at = 1_700_000_000;
    let mut archive: serde_json::Value = serde_json::from_slice(&bootstrap).unwrap();
    archive["root_text"] = String::from_utf8(fixture.bootstrap().root_bytes)
        .unwrap()
        .into();
    let source = "component App:\n  view:\n    text \"Hello\"\n";
    let out = source_check(source, source, &serde_json::to_vec(&archive).unwrap());
    assert_eq!(out.verdict, Verdict::Pass, "{out:?}");
    let message = &out.findings[0].message;
    assert!(
        message.contains("archive")
            && message.contains("2023-11-14")
            && message.contains("published")
            && !message.contains("Installed apps take no update"),
        "{message}"
    );
}

#[test]
fn policy_check_warns_when_the_source_root_runs_out_soon() {
    let (_, bootstrap) = ios_fixture();
    let out = super::super::run("exact push --check", &[("delivery.json", &bootstrap)]).0;
    assert_eq!(out.verdict, Verdict::Pass, "{out:?}");
    assert!(
        out.findings
            .iter()
            .any(|f| f.message.contains("runs out in less than a day")),
        "{out:?}"
    );
}
