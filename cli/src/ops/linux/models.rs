//! The `loadModel` and `unloadModel` that the game of a Linux window answers (LLP 1183.007 L6).
use super::api;
use exact_apple_tool::build;
use exact_plan::Plan;
use exact_plan_analysis::arguments::model_call;
use std::path::Path;

/// Refuses a call that no game of the window can answer.
pub(super) fn check(root: &Path, plan: &Plan) -> Result<(), String> {
    let calls = model_call(plan, "linux", |_, _| Ok(()))?;
    if calls.is_none() {
        return Ok(());
    }
    let manifest = contract::Manifest::read(root)?;
    let Some(game) = api::provided(&manifest.json)? else {
        let rows = build::worlds(&manifest.json).map_err(|e| e.to_string())?;
        return build::check_model_calls(root, plan, &rows, "linux").map(drop);
    };
    let game = game.descriptor();
    model_call(plan, "linux", |call, canvas| {
        if canvas != "world" {
            return Err(format!(
                "A Linux window loads models into a game that Exact provides, on the canvas surface=world(). Write \"world\" in place of \"{canvas}\" in {call}, or leave {call} out of the Linux entry."
            ));
        }
        if game.models {
            return Ok(());
        }
        Err(format!(
            "{call} needs a game with places for models, and {} has none. Name \"exact-game-animated-preview\" or a game of your own under worlds in app.json, or leave {call} out of the Linux entry.",
            game.world
        ))
    })
    .map(drop)
}

#[cfg(test)]
mod tests {
    use super::super::{
        api::{self, Provider},
        compile,
    };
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
        for (worlds, expected) in [
            ("", "Declare the game for unloadModel under worlds.world"),
            (
                r#", "worlds": {"world": "chronobounce"}"#,
                "chronobounce has none",
            ),
            (
                r#", "worlds": {"stage": "exact-game-starter-2d"}"#,
                "Declare the game for unloadModel under worlds.world",
            ),
        ] {
            let why = build(PAGE, worlds).unwrap_err();
            assert!(why.contains(expected), "{why}");
        }
    }

    /// A page that calls `calls` on an own game, whose canvas is `arena`.
    fn own(calls: &str, package: &str) -> Result<api::App, String> {
        let app = tempfile::tempdir().unwrap();
        let worlds = format!(r#""worlds": {{"arena": "{package}"}}"#);
        let id = r#""app": {"id": "org.example.own", "name": "Own"}"#;
        fs::write(app.path().join("app.json"), format!("{{{id}, {worlds}}}")).unwrap();
        let page = format!(
            r#"type Page = {{ platform: string }}
component App:
  resource page = exactPage() as shape Page
  mutation model as shape bool
  action change:
{calls}
  view:
    column:
      canvas surface=arena() width=100 height=40
      button "Change" press=change
"#
        );
        fs::write(app.path().join("app.contract"), page).unwrap();
        compile(app.path(), false, None).map(|(app, ..)| app)
    }

    #[test]
    fn a_build_reads_the_places_of_an_own_game() {
        let load =
            r#"    send model = loadModel("arena", "stage", "https://example.org/fox.model")"#;
        let app = own(load, "exact-game-model-preview").unwrap();
        assert!(api::surfaces::models(&app));
        for call in [load, r#"    send model = unloadModel("arena", "stage")"#] {
            let why = own(call, "exact-game-starter-2d").unwrap_err();
            let needs = "install model places in exact-game-starter-2d and set models = true";
            assert!(why.contains(needs), "{why}");
        }
        // The program links nothing for a call that runs on other hosts only.
        let elsewhere = format!("    if page.platform == \"web\":\n  {load}");
        let app = own(&elsewhere, "exact-game-starter-2d").unwrap();
        assert!(!api::surfaces::models(&app));
    }

    /// The download checks the server's certificate, and its client is in no lockfile of an app
    /// without models.
    #[test]
    fn an_own_game_with_models_asks_for_what_its_downloads_need() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let manifest = r#"{"app": {"id": "org.example.own", "name": "Own"}, "grants": ["clipboard.write"], "worlds": {"arena": "exact-game-model-preview"}}"#;
        fs::write(root.join("app.json"), manifest).unwrap();
        let page = r#"component App:
  mutation model as shape bool
  action load:
    send model = loadModel("arena", "stage", "https://example.org/fox.model")
  action copy:
    copyText("fox")
  view:
    column:
      canvas surface=arena() width=100 height=40
      button "Load" press=load
      button "Copy" press=copy
"#;
        let load = r#"send model = loadModel("arena", "stage", "https://example.org/fox.model")"#;
        let still = page.replace(load, r#"copyText("still")"#);
        for (page, models) in [(page, true), (&*still, false)] {
            fs::write(root.join("app.contract"), page).unwrap();
            let (app, plan, _) = compile(root, false, None).unwrap();
            let needs = super::super::debian_dependencies(&app, &plan, false);
            assert_eq!(needs.contains("ca-certificates"), models, "{needs}");
            let (features, lock) = super::super::providers::linked_for(root, &app, &plan);
            assert_eq!(features.contains("surface-models"), models, "{features}");
            let prefix = if models { "models-" } else { "" };
            assert_eq!(lock, format!("clipboard-{prefix}Provider.lock"));
        }
    }

    /// The window alone, and beside each part of an app that the Linux build admits with a canvas.
    #[test]
    fn each_window_asks_an_own_game_for_motion() {
        let page = r#"type Note = { id: string }
collection notes: Note key id origin:
  order (id)
component App:
  resource told = told() as shape string
  mutation answer as shape string
  action ask:
    send answer = requestPermission("accelerometer", "arena")
  view:
    column:
      text told
      canvas surface=arena() width=100 height=40
      button "Shake" press=ask
      list virtualized=true height=200 estimated-item-height=48:
        for note in notes:
          text note.id height=48
"#;
        let source = "  resource told = told() as shape string\n";
        let untold = page.replace(source, "").replace("      text told\n", "");
        let listless = |page: &str| {
            page[page.find("component").unwrap()..page.find("      list").unwrap()].to_owned()
        };
        let script = ("app.ts", "export const told = () => \"script\";\n");
        let code = (
            "app.rs",
            "#[derive(Default)]\nstruct App;\nexact_app::export!(App: told);\nimpl App {\n    async fn told(&self) -> Result<String, exact_app::Error> { Ok(\"code\".into()) }\n}\n",
        );
        let windows = [
            (listless(&untold), None, Provider::Plain),
            (untold.clone(), None, Provider::Origin),
            (listless(page), Some(script), Provider::Script),
            (page.to_owned(), Some(script), Provider::OriginScript),
            (listless(page), Some(code), Provider::AppCode),
            (page.to_owned(), Some(code), Provider::Origin),
        ];
        let (mut opened, mut wanted) = (Vec::new(), Vec::new());
        for (page, file, provider) in windows {
            let app = tempfile::tempdir().unwrap();
            let manifest = r#"{"app": {"id": "org.example.game", "name": "Game"}, "worlds": {"arena": "my-game"}}"#;
            fs::write(app.path().join("app.json"), manifest).unwrap();
            fs::write(app.path().join("app.contract"), page).unwrap();
            if let Some((name, text)) = file {
                fs::write(app.path().join(name), text).unwrap();
            }
            let compiled = compile(app.path(), false, None);
            opened.push(compiled.map(|(app, plan, _)| app.provider(&plan)));
            wanted.push(Ok(provider));
        }
        assert_eq!(opened, wanted);
    }
}
