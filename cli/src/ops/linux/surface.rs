//! The library of an app whose own Rust types or games draw its canvases (LLP 1231.000 D11).
use super::*;
pub(super) use stage::Surfaces as Library;

/// The app's rows, after a check that each canvas has one.
pub(super) fn library(
    map: &contract::SourceMap,
    plan: &exact_plan::Plan,
    app: &api::App,
) -> Result<Option<Library>, String> {
    app.surfaces
        .as_ref()
        .map(|_| Library::new(map, plan, true))
        .transpose()
}

impl Library {
    /// Whether it holds a game, which locks its save while it runs.
    pub(super) fn plays(&self) -> bool {
        self.rows.values().any(|row| !row.contains("::"))
    }

    /// Builds the library, puts it in `product` and answers the sources that it was built from.
    pub(super) fn build(
        &self,
        root: &Path,
        product: &Path,
        app: &mut api::App,
    ) -> Result<BTreeSet<PathBuf>, String> {
        let sdk = exact_apple_tool::root();
        let out = root.join("target/exact-linux/surface");
        let file = product.join(api::surfaces::FILE);
        let read = self.write(&sdk, root, api::surfaces::models(app), &out, &file)?;
        if let Some(surfaces) = &mut app.surfaces {
            surfaces.seal(&file)?;
        }
        Ok(read)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{can_prelaunch, compile, keeps};
    use std::fs;

    /// The rows that the build links for a page whose canvas `arena` has this guard.
    fn linked(guard: &str) -> Vec<String> {
        let app = tempfile::tempdir().unwrap();
        let manifest = r#"{"app": {"id": "org.example.game", "name": "Game"},
            "surfaces": {"meter": "meter::Meter"}, "worlds": {"arena": "my-game", "attic": "other-game"}}"#;
        fs::write(app.path().join("app.json"), manifest).unwrap();
        let page = format!(
            r#"type Page = {{ platform: string }}
component App:
  resource page = exactPage() as shape Page
  view:
    column:
      canvas surface=meter() width=100 height=40
      if {guard}:
        canvas surface=arena() width=100 height=40
"#
        );
        fs::write(app.path().join("app.contract"), page).unwrap();
        let (_, _, extras) = compile(app.path(), false, None).unwrap();
        extras.surfaces.unwrap().rows.into_keys().collect()
    }

    #[test]
    fn a_build_links_only_the_games_that_linux_mounts() {
        assert_eq!(linked(r#"page.platform != "linux""#), ["meter"]);
        assert_eq!(linked(r#"page.platform != "web""#), ["arena", "meter"]);
    }

    /// The next window finds the save locked while the one before runs.
    #[test]
    fn dev_closes_the_window_of_a_game_before_it_opens_the_next() {
        let page = r#"component App:
  resource told = told() as shape string
  view:
    column:
      text told
      canvas surface=arena() width=100 height=40
"#;
        for (rows, closes) in [
            (r#""worlds": {"arena": "my-game"}"#, true),
            (r#""surfaces": {"arena": "arena::Arena"}"#, false),
        ] {
            let app = tempfile::tempdir().unwrap();
            let manifest =
                format!(r#"{{"app": {{"id": "org.example.game", "name": "Game"}}, {rows}}}"#);
            fs::write(app.path().join("app.json"), manifest).unwrap();
            fs::write(app.path().join("app.contract"), page).unwrap();
            let script = "export const told = () => \"script\";\n";
            fs::write(app.path().join("app.ts"), script).unwrap();
            let (app, plan, extras) = compile(app.path(), true, None).unwrap();
            assert!(can_prelaunch(app.provider(&plan)));
            assert_eq!(
                keeps(&app, &plan, extras.surfaces.as_ref()),
                closes,
                "{rows}"
            );
        }
    }
}
