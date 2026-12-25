use super::*;

/// A test named `fails at N:` has one failure, on line N. `exact verify` runs the same file in
/// `session/verify/src/authored_tests.rs`.
#[test]
fn seeded_deferred_fetches_land_when_the_test_releases_them() {
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/late-replies");
    let out = exact_test(&app, "app.test.contract");
    assert_eq!(out.text, "16 tests, 8 failed", "{:?}", out.findings);
    let mut found = out.findings.iter();
    for (name, failures) in failures(&out) {
        let Some(line) = name.strip_prefix("fails at ") else {
            assert!(failures.is_empty(), "{name}: {failures:?}");
            continue;
        };
        assert_eq!(failures.len(), 1, "{name}: {failures:?}");
        let line: usize = line.split(':').next().unwrap().parse().unwrap();
        let finding = found.next().unwrap();
        assert_eq!(
            finding.range.as_ref().unwrap().line,
            line,
            "{name}: {failures:?}"
        );
    }
    assert!(found.next().is_none());
}
