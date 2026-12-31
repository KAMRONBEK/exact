//! The programs of apps with `host.windows.pictureCache` (LLP 1162.003 D3).
use super::super::super::compile;
use super::super::{api, needs_clang, program_for};
use api::Runner;
use std::fs;

const PHOTOS: &str = r#"type Edit = { text: string }
source thumb(id: string, token: string) -> Image:
  url "https://example.com/{id}"
  header "Authorization" "Bearer {token}"
source edits() -> Edit:
  url "https://example.com/edits"
source like(id: string) -> number:
  url "https://example.com/like"
  method "POST"
  body json
component App:
  state userId = "one"
  resource cover = thumb("a", "first") when userId != ""
  mutation liked as shape number
  MORE
  action love:
    send liked = like("a")
  view:
    column:
      image cover.src alt="Cover" width=40 height=20
      button "Like" press=love
      SHOWN
"#;

#[test]
fn an_app_that_keeps_pictures_links_the_store_only_when_no_installed_program_has_all_it_needs() {
    let label = "resource label = name() as shape string";
    let edit = "resource edit = edits() as shape Edit else empty()";
    let hear = "resource edit = edits() as shape Edit else empty()\n  action hear:\n    userId = edit.text";
    let ts = "export function name(): string { return \"Photos\"; }\n";
    let rs = "#[derive(Default)]\nstruct App;\nexact_app::export!(App: name);\nimpl App {\n    async fn name(&self) -> Result<String, exact_app::Error> { Ok(\"Photos\".into()) }\n}\n";
    let streams = r#","event_streams":{"edit":{"on_event":"hear"}}"#;
    let frame =
        r#"iframe src="https://example.com/map" sandbox="" aria-label="Map" width=100 height=40"#;
    let clip = r#"video "assets/clip.mp4" width=100 height=40"#;
    for (more, shown, extra, file, runner, compiled) in [
        (
            edit,
            "text edit.text",
            "",
            None,
            Runner::PictureCache,
            false,
        ),
        (
            label,
            "text label",
            "",
            Some(("app.ts", ts)),
            Runner::Script,
            true,
        ),
        (
            label,
            "text label",
            "",
            Some(("app.rs", rs)),
            Runner::AppCode,
            true,
        ),
        (hear, "text edit.text", streams, None, Runner::Streams, true),
        ("", frame, "", None, Runner::Web, true),
        ("", clip, "", None, Runner::Video, true),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let source = PHOTOS.replace("MORE", more).replace("SHOWN", shown);
        let app = |settings: &str| {
            format!(
                r#"{{"app":{{"id":"org.example.photos","name":"Photos"}},"host":{{"windows":{{{settings}}}}}{extra}}}"#
            )
        };
        let kept = app(r#""pictureCache":{"account":"userId","sources":["thumb"]}"#);
        fs::write(root.join("app.contract"), source).unwrap();
        fs::write(root.join("app.json"), kept).unwrap();
        fs::create_dir(root.join("assets")).unwrap();
        fs::write(
            root.join("assets/clip.mp4"),
            include_bytes!("../../../../../../web/tests/fixtures/video-part/assets/numbers.mp4"),
        )
        .unwrap();
        if let Some((name, text)) = file {
            fs::write(root.join(name), text).unwrap();
        }
        let package = compile(root, false).unwrap();
        assert_eq!(package.runner, runner);
        assert_eq!(package.is_cargo_built(), compiled, "{runner:?}");
        if let Some((stage, _)) = &package.modules {
            let (_, manifest) = program_for(
                (
                    stage,
                    false,
                    false,
                    package.app.script,
                    package
                        .app
                        .app_code
                        .as_ref()
                        .map(|c| (c.http, c.services.as_slice())),
                ),
                &contract::root::checkout(),
                runner,
                "photos",
                &[],
                None,
            )
            .unwrap();
            assert!(manifest.contains("\"picture-cache\""), "{manifest}");
            // The tools that the build asks for are those its features compile with.
            let engine = ["script", "web", "streams", "sockets", "video"]
                .iter()
                .any(|feature| manifest.contains(&format!("{feature:?}")));
            assert_eq!(
                engine,
                needs_clang(runner, package.app.script),
                "{manifest}"
            );
        }
        // Without the setting the app has a program without the store.
        fs::write(root.join("app.json"), app("")).unwrap();
        let package = compile(root, false).unwrap();
        assert!(!package.is_cargo_built(), "{runner:?}");
        assert_ne!(package.runner, Runner::PictureCache);
    }
}

#[test]
fn sample_rows_leave_no_picture_to_keep() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let source = PHOTOS.replace("MORE", "").replace("SHOWN", "");
    fs::write(root.join("rows.json"), r#"[{"id":1,"title":"One"}]"#).unwrap();
    let app = r#"{"app":{"id":"org.example.photos","name":"Photos"},"host":{"windows":{"local":{"version":1,"url":"https://example.com/rows","seed":"rows.json"},"pictureCache":{"account":"userId","sources":["thumb"]}}}}"#;
    fs::write(root.join("app.json"), app).unwrap();
    let app = api::describe(root, false).unwrap();
    let refusals = api::admit(&contract::compile(&source).unwrap(), &app).unwrap_err();
    let named = |r: &api::Refusal| r.message.starts_with("Remove `local` or `pictureCache`");
    assert!(refusals.iter().any(named), "{refusals:?}");
}
