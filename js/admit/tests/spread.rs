use exact_js_admit::{Bundle, ModuleOrigin};

#[test]
fn spread_reads_the_global() {
    for src in [
        "[...navigator.languages]",
        "({...navigator})",
        "f(...navigator.languages)",
        r#"function f(k) { return { [k]: [...navigator.languages, "en"] }[k].join(",") }"#,
    ] {
        for origin in [ModuleOrigin::AppAuthored, ModuleOrigin::NodeModules] {
            let report = Bundle::new(src)
                .admit_segment(0..src.len(), origin, Default::default())
                .expect_err(src);
            assert!(
                report.findings.iter().any(|f| f.symbol == "navigator"),
                "{src} {origin:?}"
            );
        }
    }
}
