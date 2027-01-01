//! Select the Windows refresh control from the app's declarations.
use super::super::{super::compile, api::Runner, program};
use std::fs;

#[test]
fn only_an_app_with_a_refresh_attribute_links_the_control() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let sdk = contract::root::checkout();
    for renderer in ["", r#","renderer":"uniform""#] {
        let manifest = format!(r#"{{"app":{{"id":"org.example.feed","name":"Feed"}}{renderer}}}"#);
        fs::write(root.join("app.json"), manifest).unwrap();
        let mut plain = None;
        for attr in ["", "refresh=reload", "refreshing=busy"] {
            let source = format!(
                r#"component App:
  state busy = false
  action reload:
    busy = true
  view:
    scroll height=200 {attr}:
      input aria-label="Search"
"#
            );
            fs::write(root.join("app.contract"), source).unwrap();
            let package = compile(root, false).unwrap();
            assert_eq!(package.runner, Runner::Standard);
            let pulls = !attr.is_empty();
            assert_eq!(
                package.is_cargo_built(),
                pulls || !renderer.is_empty(),
                "{attr}"
            );
            if pulls {
                assert_ne!(package.app.providers, plain);
            } else {
                plain = package.app.providers.clone();
            }
            if let Some((stage, _)) = package.modules {
                let selected = (&stage, package.app.uniform, false);
                let (_, manifest) =
                    program(selected, &sdk, package.runner, "feed", &[], None).unwrap();
                assert_eq!(manifest.contains("\"pull-refresh\""), pulls, "{manifest}");
            }
        }
    }
}
