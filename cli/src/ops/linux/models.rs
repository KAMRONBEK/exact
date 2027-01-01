//! The `loadModel` and `unloadModel` calls that a Linux window answers (LLP 1183.007 L6).
use super::api;
use std::path::Path;

/// Refuses a call that no game of the window can answer.
pub(super) fn check(root: &Path, plan: &exact_plan::Plan) -> Result<(), String> {
    exact_plan_analysis::arguments::model_call(plan, "linux", |call, canvas| {
        if canvas != "world" {
            return Err(format!(
                "A Linux window has one game, on the canvas surface=world(). Write \"world\" in place of \"{canvas}\" in {call}, or leave {call} out of the Linux entry."
            ));
        }
        let manifest = contract::Manifest::read(root)?;
        let game = serde_json::from_value::<api::World>(manifest.json["worlds"][canvas].clone());
        if game.is_ok_and(|game| game.descriptor().models) {
            return Ok(());
        }
        Err(format!(
            "{call} needs a Linux game with places for models. Name \"exact-game-animated-preview\" as worlds.world in app.json, or leave {call} out of the Linux entry."
        ))
    })
    .map(drop)
}

#[cfg(test)]
mod tests {
    use super::super::compile;
    use std::fs;

    const PAGE: &str = r#"component App:
  mutation model as shape bool
  action clear:
    send model = unloadModel("world", "stage")
  view:
    canvas surface=world() width="100%" height="100%":
      button "Clear" press=clear
"#;

    #[test]
    fn a_build_refuses_a_call_that_its_game_cannot_answer() {
        let app = tempfile::tempdir().unwrap();
        let build = |page: &str, worlds: &str| {
            let id = r#""app": {"id": "org.example.preview", "name": "Preview"}"#;
            fs::write(app.path().join("app.json"), format!("{{{id}{worlds}}}")).unwrap();
            fs::write(app.path().join("app.contract"), page).unwrap();
            compile(app.path(), false, None).map(drop)
        };
        let preview = r#", "worlds": {"world": "exact-game-animated-preview"}"#;
        build(PAGE, preview).unwrap();
        let renamed = PAGE.replace("world", "stage");
        let why = build(&renamed, preview).unwrap_err();
        assert!(
            why.contains(r#"Write "world" in place of "stage""#),
            "{why}"
        );
        for worlds in ["", r#", "worlds": {"world": "chronobounce"}"#] {
            let why = build(PAGE, worlds).unwrap_err();
            assert!(why.contains("needs a Linux game with places"), "{why}");
        }
    }
}
