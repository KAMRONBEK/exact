use std::path::Path;

#[test]
fn package_and_schema_changes_select_the_declaration_drift_check() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let report = exact_loop::measure::selections(root, None).unwrap();
    let rows = report["selections"].as_array().unwrap();
    for path in ["modules/packages", "modules/schema"] {
        assert!(
            rows.iter().filter(|row| row["path"] == path).any(|row| {
                row["units"].as_array().unwrap().iter().any(|unit| {
                    unit["id"] == "modules-registry"
                        && unit["check"] == "cargo test -p exact-module-registry -- --skip swift6_"
                })
            }),
            "change under {path} must select the registry declaration drift check"
        );
    }
}
