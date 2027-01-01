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
        let read = self.write(&sdk, root, &out, &file)?;
        if let Some(surfaces) = &mut app.surfaces {
            surfaces.seal(&file)?;
        }
        Ok(read)
    }
}

#[cfg(test)]
mod tests {
    use super::super::compile;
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
}
