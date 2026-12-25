//! The publication for disabled-buttons-browser.test.mjs.
use exact_static_web::{build, Build};
use std::{fs, path::Path};

#[test]
fn disabled_button_publications() {
    for (mode, development) in [("release", false), ("development", true)] {
        let temp = tempfile::tempdir().unwrap();
        let app = include_str!("../../apps/hello/app.json");
        fs::write(temp.path().join("app.json"), app).unwrap();
        let source = include_str!("fixtures/disabled-buttons.contract");
        fs::write(temp.path().join("app.contract"), source).unwrap();
        let out = temp.path().join("site");
        let result = build(&Build {
            app: temp.path().into(),
            out: out.clone(),
            development,
            fragment: None,
        });
        assert_eq!(result.exit_code, 0, "{mode}: {:?}", result.findings);
        if let Some(dest) = std::env::var_os("EXACT_DISABLED_BUTTONS") {
            let html = Path::new(&dest).join(format!("{mode}.html"));
            fs::copy(out.join("index.html"), html).unwrap();
        }
    }
}
