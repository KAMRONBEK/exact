use crate::{Build, DevSession};
use std::{collections::BTreeMap, fs, path::Path};

type Files = BTreeMap<String, Vec<u8>>;

const MANIFEST: &str = r#"{"app":{"id":"org.exact.fixture.edit","name":"Edit"}}"#;
const BUNDLED: &str =
    r#"{"app":{"id":"org.exact.fixture.edit","name":"Edit"},"modules":["app-sources"]}"#;
const PAGE: &str = r#"component App:
  state name = "Ada"
  resource hello = greet(name) as shape string else empty()
  view:
    column:
      text "Waiting"
      text hello
"#;

fn greet(word: &str) -> String {
    format!("export async function greet(name: string) {{ return `{word} ${{name}}` }}\n")
}

/// Routes whose documents share one script, which holds the module's address.
fn routed() -> String {
    let mut rows = String::new();
    for i in 0..400 {
        rows += &format!(
            "      row padding={}:\n        button press=bump:\n          text `Row {i} ${{n + {i}}}`\n",
            i % 9
        );
    }
    format!(
        "routes nav:\n  home \"/\" render=build\n  about \"/about\" render=build\n  terms \"/terms\" render=build\ncomponent App:\n  state n = 0\n  resource hello = greet(\"Ada\") as shape string else empty()\n  action bump:\n    n = n + 1\n  view:\n    column:\n      text hello\n      text top(nav).name\n{rows}"
    )
}

/// A client shell of eight routes, whose views load apart if they have enough `rows`.
fn shell(rows: usize) -> String {
    let mut contract = String::from("routes nav:\n  home \"/\" render=client\n");
    let mut views = String::new();
    for page in 1..8 {
        contract += &format!("  page{page} \"/page{page}\" render=client\n");
        views += &format!("      if top(nav).name == \"page{page}\":\n        column:\n");
        for row in 0..rows {
            views += &format!("          text `Page {page} row {row} ${{n + {row}}}`\n");
        }
    }
    contract
        + "component App:\n  state n = 0\n  resource hello = greet(\"Ada\") as shape string else empty()\n  action visit(url: string):\n    nav = push(nav, url)\n  view:\n    main navigationKey=top(nav).id.toString() navigate=visit:\n      text hello\n"
        + &views
}

fn read(dir: &Path, prefix: &str, files: &mut Files) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = format!("{prefix}{}", path.file_name().unwrap().to_str().unwrap());
        if path.is_dir() {
            read(&path, &format!("{name}/"), files);
        } else {
            files.insert(name, fs::read(path).unwrap());
        }
    }
}

struct App {
    temp: tempfile::TempDir,
    session: DevSession,
    builds: usize,
}

impl App {
    fn new(manifest: &str, contract: &str, app: &str) -> Self {
        let new = Self {
            temp: tempfile::tempdir().unwrap(),
            session: DevSession::default(),
            builds: 0,
        };
        fs::create_dir(new.temp.path().join("app")).unwrap();
        new.write("app.json", manifest);
        new.write("app.contract", contract);
        new.write("app.ts", app);
        new
    }

    fn write(&self, name: &str, text: &str) {
        fs::write(self.temp.path().join("app").join(name), text).unwrap();
    }

    fn built(&mut self, session: Option<&mut DevSession>) -> (Files, serde_json::Value) {
        self.builds += 1;
        let out = self.temp.path().join(format!("site-{}", self.builds));
        let options = Build {
            app: self.temp.path().join("app"),
            out: out.clone(),
            development: true,
            fragment: None,
        };
        let session = session.unwrap_or(&mut self.session);
        let result = crate::build_dev(&options, session);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        let mut files = Files::new();
        read(&out, "", &mut files);
        (files, result.result)
    }

    /// Build in the session, which must publish what a build without one does, and tell whether
    /// it reused the last site.
    fn build(&mut self) -> (Files, bool) {
        let before = self.session.sites_reused();
        let (files, result) = self.built(None);
        let reused = self.session.sites_reused() > before;
        let (whole, expected) = self.built(Some(&mut DevSession::default()));
        assert_eq!(result, expected);
        let names = |files: &Files| files.keys().cloned().collect::<Vec<_>>();
        assert_eq!(names(&files), names(&whole));
        for (name, bytes) in &files {
            assert!(*bytes == whole[name], "{name} differs");
        }
        (files, reused)
    }
}

#[test]
fn a_save_of_app_ts_publishes_the_same_files_as_a_whole_build() {
    for (manifest, contract) in [
        (MANIFEST, PAGE.to_owned()),
        (MANIFEST, routed()),
        (BUNDLED, PAGE.to_owned()),
        (BUNDLED, routed()),
    ] {
        let mut app = App::new(manifest, &contract, &greet("Hello"));
        let (first, reused) = app.build();
        assert!(!reused);
        // Each edit starts from the site of the one before.
        for word in ["Welcome", "Good day"] {
            app.write("app.ts", &greet(word));
            let (edited, reused) = app.build();
            assert!(reused && edited != first, "{word}");
        }
        app.write("app.ts", &greet("Hello"));
        assert!(app.build() == (first, true));
    }
}

#[test]
fn a_shared_script_and_its_name_follow_the_module() {
    let shared = |files: &Files| {
        let scripts = files.keys().filter(|name| name.starts_with("regions/"));
        scripts.cloned().collect::<Vec<_>>()
    };
    let mut app = App::new(BUNDLED, &routed(), &greet("Hello"));
    let before = shared(&app.build().0);
    app.write("app.ts", &greet("Welcome"));
    let (files, reused) = app.build();
    let after = shared(&files);
    assert!(
        reused && !before.is_empty() && before != after,
        "{before:?}"
    );
}

#[test]
fn a_lazy_chunk_with_a_new_name_needs_no_projection() {
    let source =
        "export async function greet(name: string) { return (await import('./word')).word + name }\n";
    let mut app = App::new(BUNDLED, PAGE, source);
    app.write("word.ts", "export const word = 'Hello '\n");
    let names = |files: Files| files.into_keys().collect::<Vec<_>>();
    let before = names(app.build().0);
    app.write("word.ts", "export const word = 'Welcome '\n");
    let (files, reused) = app.build();
    assert!(reused && names(files) != before);
}

/// The checker keeps what it found in each file. It must check a file again when a type that the
/// file imports changes, and must report an error until it is repaired.
#[test]
fn a_type_error_outside_the_edited_file_fails_every_build_until_it_is_repaired() {
    let source = "import { word } from './word';\nexport async function greet(name: string): Promise<string> { return word + name }\n";
    let mut app = App::new(BUNDLED, PAGE, source);
    app.write("word.ts", "export const word: string = 'Hello ';\n");
    let (first, _) = app.build();
    let refusal = |app: &mut App| {
        let options = Build {
            app: app.temp.path().join("app"),
            out: app.temp.path().join("refused"),
            development: true,
            fragment: None,
        };
        let result = crate::build_dev(&options, &mut app.session);
        assert_eq!(result.exit_code, 1, "{:?}", result.findings);
        result.findings[0].message.clone()
    };
    app.write(
        "app.ts",
        &source.replace("word + name", "word.trim() + name"),
    );
    app.write("word.ts", "export const word: number = 1;\n");
    let error = refusal(&mut app);
    assert!(
        error.contains("app.ts") && error.contains("TS2339"),
        "{error}"
    );
    // This edit is in the other file, and leaves the error where it is.
    app.write("word.ts", "export const word: number = 2;\n");
    assert_eq!(refusal(&mut app), error);
    app.write("word.ts", "export const word: string = 'Welcome ';\n");
    let (repaired, _) = app.build();
    assert!(repaired != first);
    // The failures left the staged sources and the checker's record to the repair.
    assert_eq!(app.session.bundle_builds(), 2);
}

#[test]
fn any_other_change_builds_the_whole_site() {
    let mut app = App::new(MANIFEST, PAGE, &greet("Hello"));
    app.build();
    // The page and the module change together.
    app.write("app.ts", &greet("Welcome"));
    app.write("app.contract", &PAGE.replace("Waiting", "One moment"));
    assert!(!app.build().1);
    app.write("app.ts", &greet("Good day"));
    app.write("app.json", &MANIFEST.replace("\"Edit\"}", "\"Edited\"}"));
    assert!(!app.build().1);
    // Code that evaluates text needs more of the page's policy.
    let mut app = App::new(BUNDLED, PAGE, &greet("Hello"));
    app.build();
    let evaluates =
        "export async function greet(name: string) { return String(eval('1')) + name }\n";
    app.write("app.ts", evaluates);
    assert!(!app.build().1);
}

#[test]
fn an_edit_preserves_text_that_matches_a_module_digest() {
    let mut app = App::new(MANIFEST, PAGE, &greet("Hello"));
    let (files, _) = app.built(None);
    let name = files
        .keys()
        .find(|name| name.starts_with("assets/app."))
        .unwrap();
    let digest = name.split('.').nth(1).unwrap();
    for literal in [digest, name.as_str()] {
        app.write("app.contract", &PAGE.replace("Waiting", literal));
        app.write("app.ts", &greet("Hello"));
        app.built(None);
        app.write("app.ts", &greet("Welcome"));
        assert_eq!(app.build().1, literal == digest);
    }
}

#[test]
fn an_edit_updates_the_page_policy() {
    let manifest = r#"{"app":{"id":"org.exact.fixture.edit","name":"Edit"},"host":{"web":{"csp":{"connect-src":["https://api.example"]}}}}"#;
    let mut app = App::new(manifest, PAGE, &greet("Hello"));
    let (_, result) = app.built(None);
    assert!(result["head_policies"]["index.html"].is_string());
    app.write("app.ts", &greet("Welcome"));
    assert!(app.build().1);
}

#[test]
fn an_edit_updates_the_reader_policy() {
    let manifest =
        r#"{"app":{"id":"org.exact.fixture.edit","name":"Edit"},"web_live_markdown":true}"#;
    let mut app = App::new(
        manifest,
        &PAGE.replace("text hello", "text hello markup=\"markdown\""),
        &greet("Hello"),
    );
    let (_, result) = app.built(None);
    assert!(result["reader_policies"]["index.html"].is_string());
    app.write("app.ts", &greet("Welcome"));
    assert!(app.build().1);
}

/// The policies of a server-driven site name each inline script, and one of them imports the module.
#[test]
fn an_edit_updates_the_policies_of_a_server_driven_site() {
    let surface = |tag: &str| format!("{PAGE}      {tag}:\n        text \"Slot\"\n");
    let fetches = PAGE.replace(
        "  view:",
        "  resource home = home() as remote X3RS else empty() keep\n  view:",
    );
    let fetches =
        format!("source home() as remote X3RS:\n  url \"https://api.example/home\"\n\n{fetches}");
    for contract in [
        surface("remote-surface"),
        surface("widget-surface"),
        fetches,
    ] {
        let mut app = App::new(MANIFEST, &contract, &greet("Hello"));
        let (before, _) = app.built(None);
        app.write("app.ts", &greet("Welcome"));
        let (after, _) = app.build();
        assert!(before["sdui-csp.json"] != after["sdui-csp.json"]);
    }
}

#[test]
fn the_combined_entry_and_its_typescript_module_keep_their_roles() {
    let contract = PAGE
        .replace(
            "  view:",
            "  resource greeting = greeting() as shape string\n  view:",
        )
        .replace("text hello", "text hello\n      text greeting");
    let mut app = App::new(MANIFEST, &contract, &greet("Hello"));
    app.write(
        "app.rs",
        r#"use exact_app::Error;
#[derive(Default)]
struct Simple;
exact_app::export!(Simple: greeting);
impl Simple {
    async fn greeting(&self) -> Result<String, Error> { Ok("from Rust".into()) }
}"#,
    );
    app.built(None);
    app.write("app.ts", &greet("Welcome"));
    assert!(!app.build().1);
}

#[test]
fn an_edit_updates_a_client_shell() {
    let map = r#","host":{"web":{"head":[{"script":{"type":"importmap","id":"map","text":{"imports":{"lib":"/lib.js"},"scopes":{"/a/":{"lib":"/a.js"}}}}}]}}"#;
    for extra in ["", r#","modules":["app-sources"]"#, map] {
        for rows in [12, 1] {
            let manifest = format!(
                r#"{{"app":{{"id":"org.exact.fixture.edit","name":"Edit"}},"web_routes":{{"client_shell":true}}{extra}}}"#
            );
            let mut app = App::new(&manifest, &shell(rows), &greet("Hello"));
            let (_, result) = app.built(None);
            let views = &result["regions"]["templates"];
            assert_eq!(views["page2"].is_string(), rows > 1, "{views}");
            for word in ["Welcome", "Good day", "Good night"] {
                app.write("app.ts", &greet(word));
                assert!(app.build().1, "{word} {rows}");
            }
        }
    }
}
