//! What the window of an app with sign-in may ask for, show and play (LLP 1231.000 D24).
use super::*;
use exact_linux_api::{account as package, MotionWindow};

/// Notes with the sources in `declared`, what reads or sends them, and `shown` on its page.
fn notes(
    declared: &str,
    state: &str,
    shown: &str,
) -> Result<(exact_linux_api::App, exact_plan::Plan), String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/notes/release");
    let project = tempfile::tempdir().unwrap();
    let dir = project.path();
    std::fs::copy(root.join("app.json"), dir.join("app.json")).unwrap();
    std::fs::create_dir(dir.join("assets")).unwrap();
    let still = std::fs::File::create(dir.join("assets/still.png")).unwrap();
    let mut still = png::Encoder::new(still, 1, 1).write_header().unwrap();
    still.write_image_data(&[1]).unwrap();
    drop(still);
    let source = std::fs::read_to_string(root.join("app.contract")).unwrap();
    let source = source
        .replacen(
            "collection notes",
            &format!("type Item = {{ name: string }}\n\n{declared}\ncollection notes"),
            1,
        )
        .replacen("  resource wall", &format!("{state}  resource wall"), 1)
        .replacen(
            "    column gap=8:\n",
            &format!("    column gap=8:\n{shown}"),
            1,
        );
    let file = dir.join("app.contract");
    std::fs::write(&file, source).unwrap();
    let compiled = contract::compile_path_collection_mapped(&file).map_err(|e| format!("{e:?}"))?;
    let login = super::account::login(dir);
    Ok(package::describe(dir, compiled.envelope, login, false)?)
}

const HOME: &str = "http://127.0.0.1:8787/api/items";
const SIGNED: &str = "  header \"Authorization\" \"Bearer {secret:auth.access_token}\"\n";
const ASKS: &str = "  resource item = ask(draftText) as shape Item else empty(name=\"\")\n";
const SENDS: &str =
    "  mutation sent as shape Item\n  action file:\n    send sent = ask(draftText)\n";

fn ask(method: &str, url: &str, rest: &str) -> String {
    format!("source ask(name: string) -> Item:\n  method \"{method}\"\n  url \"{url}\"\n{rest}")
}

#[test]
fn an_account_app_asks_and_sends_with_its_token() {
    let body = format!("{SIGNED}  body json\n");
    let key = format!("{SIGNED}  header \"apikey\" \"public\"\n  body json\n");
    for (source, state) in [
        (ask("GET", &format!("{HOME}/{{name}}"), SIGNED), ASKS),
        (ask("GET", "https://open.example/{name}", ""), ASKS),
        (ask("POST", HOME, &format!("{body}  readonly\n")), ASKS),
        (ask("POST", HOME, &body), SENDS),
        (ask("PATCH", HOME, &body), SENDS),
        (ask("POST", HOME, &key), SENDS),
        (ask("POST", "https://open.example/", "  body json\n"), SENDS),
    ] {
        let (app, plan) = notes(&source, state, "").unwrap_or_else(|e| panic!("{source}{e}"));
        assert_eq!(app.provider(&plan), Provider::Account, "{source}");
        package::decode(&encode(&app, &plan).unwrap()).unwrap();
    }
}

#[test]
fn an_account_app_names_the_request_that_its_window_refuses() {
    let token = "only to an address at the declared issuer, http://127.0.0.1:8787";
    let away = "https://other.example/items";
    for (source, state, cause) in [
        (ask("GET", away, SIGNED), ASKS, token),
        (ask("POST", away, SIGNED), SENDS, token),
        (
            ask("GET", "http://127.0.0.1:8788/items", SIGNED),
            ASKS,
            token,
        ),
        (
            ask(
                "GET",
                HOME,
                "  header \"X-Token\" \"{secret:auth.access_token}\"\n",
            ),
            ASKS,
            token,
        ),
        (
            ask("DELETE", HOME, SIGNED),
            SENDS,
            "`ask` needs GET or a JSON POST or PATCH",
        ),
        (
            ask("PATCH", HOME, SIGNED),
            ASKS,
            "a Linux resource needs GET",
        ),
        (
            ask("GET", "http://open.example/", ""),
            ASKS,
            "`ask` needs GET",
        ),
        (
            ask("GET", "{name}/items", ""),
            ASKS,
            "Write the server in its `url`, with one source for each server",
        ),
        (
            ask("GET", HOME, "  header \"Accept\" \"text/csv\"\n"),
            ASKS,
            "`ask` cannot send this `Accept`",
        ),
        (
            ask(
                "POST",
                HOME,
                "  header \"Content-Type\" \"application/json\"\n",
            ),
            SENDS,
            "only with a body",
        ),
    ] {
        let why = notes(&source, state, "").unwrap_err();
        assert!(why.contains(cause), "{source}{why}");
    }
}

/// A package names its presenter, and only an app whose boxes move gets the one with a player.
#[test]
fn an_account_app_shows_its_own_pictures_and_moves() {
    let still = "      image \"assets/still.png\" alt=\"Still\" width=8 height=8\n";
    let drawn =
        "      svg viewBox=\"0 0 8 8\" width=8 height=8:\n        rect x=0 y=0 width=8 height=8\n";
    let fades =
        "      box width=8 height=8 opacity=(draft == \"\" ? 1 : 0.5) transition=\"opacity 1s\"\n";
    for (shown, moves) in [("", false), (still, false), (drawn, false), (fades, true)] {
        let (app, plan) = notes("", "", shown).unwrap_or_else(|e| panic!("{shown}{e}"));
        let package = encode(&app, &plan).unwrap();
        let (read, _) = package::decode_with_plan::<true>(&package).unwrap();
        assert_eq!(read.images.files.len(), usize::from(shown == still));
        assert_eq!(read.vectors.len(), usize::from(shown == drawn));
        let provider = match moves {
            true => MotionWindow::Account.presenter(true),
            false => Provider::Account,
        };
        assert_eq!(app.provider(&plan), provider, "{shown}");
        assert_eq!(package::decode(&package).is_ok(), !moves, "{shown}");
    }
    let page = "      iframe \"https://open.example/\" title=\"Page\" width=8 height=8\n";
    assert!(notes("", "", page).is_err());
}
