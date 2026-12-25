use super::*;

fn specimen(executable_bytes: u64, bundle_bytes: u64) -> (Ledger, Sizes) {
    (
        [
            ("rust:fixture".into(), executable_bytes),
            ("resource:plan".into(), bundle_bytes - executable_bytes),
        ]
        .into(),
        Sizes {
            executable_bytes,
            bundle_bytes,
        },
    )
}

#[test]
fn recorded_component_ceilings_require_coarse_steps() {
    device_limits().unwrap();
    let template = "[hello]\nexecutable_bytes = 32768\nbundle_bytes = 36864\n";
    let valid = format!("{template}empty = 0\nsmall = 15360\nboundary = 16384\nlarge = 20480\n");
    parse_device_limits(&valid).unwrap();
    let invalid = format!("{template}small = 15361\nlarge = 17408\n");
    let error = parse_device_limits(&invalid)
        .err()
        .expect("misaligned component ceilings were accepted")
        .to_string();
    for expected in [
        "hello small: ceiling 15361 bytes must align to 1024 bytes",
        "hello large: ceiling 17408 bytes must align to 4096 bytes",
    ] {
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn product_ceilings_advise_lowering_at_the_previous_boundary() {
    let (mut groups, _) = specimen(32 * 1024, 64 * 1024);
    groups.insert("resource:plan".into(), 48 * 1024);
    let limit = ProductLimit {
        executable_bytes: 32 * 1024,
        bundle_bytes: 64 * 1024,
        groups,
    };
    let (measured, actual) = specimen(31 * 1024, 63 * 1024);
    let result = check_size("hello", &measured, &actual, &limit);
    assert!(result.failures.is_empty(), "{:?}", result.failures);
    assert!(result.advice.is_empty(), "{:?}", result.advice);

    let (measured, actual) = specimen(15 * 1024 + 1, 59 * 1024 + 1);
    let result = check_size("hello", &measured, &actual, &limit);
    assert!(result.failures.is_empty(), "{:?}", result.failures);
    assert_eq!(result.advice.len(), 2);
    for (message, lower) in result.advice.iter().zip([16 * 1024, 60 * 1024]) {
        assert!(
            message.contains(&format!("Lower the ceiling to {lower} bytes")),
            "{message}"
        );
    }
}

#[test]
fn either_product_total_over_its_ceiling_is_refused() {
    let limit = ProductLimit {
        executable_bytes: EXECUTABLE_PAGE,
        bundle_bytes: 2 * EXECUTABLE_PAGE,
        groups: [
            ("rust:fixture".into(), 2 * EXECUTABLE_PAGE),
            ("resource:plan".into(), 2 * EXECUTABLE_PAGE),
        ]
        .into(),
    };
    for (executable, bundle, field, measured, ceiling) in [
        (
            EXECUTABLE_PAGE + 1,
            2 * EXECUTABLE_PAGE,
            "executable_bytes",
            EXECUTABLE_PAGE + 1,
            EXECUTABLE_PAGE,
        ),
        (
            EXECUTABLE_PAGE,
            2 * EXECUTABLE_PAGE + 1,
            "bundle_bytes",
            2 * EXECUTABLE_PAGE + 1,
            2 * EXECUTABLE_PAGE,
        ),
    ] {
        let (groups, bytes) = specimen(executable, bundle);
        let result = check_size("hello", &groups, &bytes, &limit);
        assert_eq!(
            result.failures,
            [format!(
            "hello {field}: measured {measured} bytes exceeds ceiling {ceiling} bytes. Remove bytes."
        )]
        );
    }
    let (groups, bytes) = specimen(limit.executable_bytes, limit.bundle_bytes);
    let result = check_size("hello", &groups, &bytes, &limit);
    assert!(result.failures.is_empty());
    assert!(result.advice.is_empty());
}

#[test]
fn a_proxy_far_above_earlier_readings_passes_and_remains_in_the_result() {
    let reading = json!({
        "hello": {"samplesMs": vec![10000.; 10], "medianMs": 10000., "spreadMs": 0.},
        "reference": {"samplesMs": vec![9000.; 10], "medianMs": 9000., "spreadMs": 0.},
        "difference": {"samplesMs": vec![1000.; 10], "medianMs": 1000., "spreadMs": 0.}
    });
    let mut evidence = json!({"launchProxy": reading});
    for name in ["hello", "reference"] {
        evidence[name] = json!({
            "executable_bytes": 1,
            "bundle_bytes": 1,
            "ledger": {(ledger::UNOWNED): 1},
        });
    }
    check(&mut evidence, &["hello", "reference"]).unwrap();
    assert_eq!(evidence["ratchets"]["pass"], true);
    let outcome = crate::qualification_outcome(evidence, vec![]);
    assert!(outcome.findings.is_empty());
    assert_eq!(outcome.result["launchProxy"], reading);
}

#[test]
fn interim_hello_records_its_owed_ceiling() {
    let value: Ratchets = toml::from_str(include_str!("../../ratchets.toml")).unwrap();
    assert_eq!(value.device.hello.owed, Some(3781968));
}

#[test]
fn removing_owed_seed_is_refused_while_engine_is_interim() {
    let limits: Ratchets =
        toml::from_str("applier_lines = 6500\nswift_lines = 8500\n[device.hello]").unwrap();
    assert!(byte_debt(limits.device.hello.owed, true, 4118864)
        .unwrap_err()
        .contains("restore the M0 ceiling"));
    assert_eq!(
        byte_debt(Some(3781968), true, 4118864).unwrap()["debt"],
        336896
    );
}

/// Crates the Rust distribution links into a product; `Cargo.lock` names none of them.
/// A shipping build compiles `std` without its symbolizer, so those crates are not here (LLP 1190 C8).
const DISTRIBUTED: &[&str] = &[
    "___rust",
    "alloc",
    "compiler_builtins",
    "core",
    "std",
    "std_detect",
];

/// Ledger rows naming a Rust crate that neither `lock` nor the Rust distribution holds:
/// ceilings for code no build can link (LLP 1047.001.002 D1).
fn rows_for_absent_crates(limits: &BTreeMap<String, ProductLimit>, lock: &str) -> Vec<String> {
    let held: Vec<String> = lock
        .lines()
        .filter_map(|line| line.strip_prefix("name = \"")?.strip_suffix('"'))
        .map(|name| name.replace('-', "_"))
        .collect();
    let mut absent = Vec::new();
    for (app, limit) in limits {
        for name in limit
            .groups
            .keys()
            .filter_map(|group| group.strip_prefix("rust:"))
        {
            if !DISTRIBUTED.contains(&name) && !held.iter().any(|crate_name| crate_name == name) {
                absent.push(format!("{app} rust:{name}"));
            }
        }
    }
    absent
}

#[test]
fn ledger_rows_name_crates_the_lock_holds() {
    let lock = include_str!("../../../Cargo.lock");
    let recorded = rows_for_absent_crates(&device_limits().unwrap(), lock);
    assert!(
        recorded.is_empty(),
        "remove from apple/ledger.toml: {recorded:?}"
    );
    let seeded = "[hello]\nexecutable_bytes = 32768\nbundle_bytes = 36864\n\"rust:core\" = 4096\n\"rust:deleted_crate\" = 4096\n";
    let seeded = parse_device_limits(seeded).unwrap();
    assert_eq!(
        rows_for_absent_crates(&seeded, lock),
        ["hello rust:deleted_crate"]
    );
}
