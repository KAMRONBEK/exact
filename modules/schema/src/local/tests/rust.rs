use super::*;
use crate::local::rust::{lock_folder, repairs};

#[test]
fn a_crate_that_a_workspace_excludes_has_its_own_lock() {
    let repository = App::new();
    repository.file("Cargo.toml", "[workspace]\nmembers = [\"data\"]\n");
    repository.file("data/Cargo.toml", "[package]\nname = \"data\"\n");
    let root = repository.0.canonicalize().unwrap();
    let folder = || lock_folder(&root.join("data")).unwrap();
    assert_eq!(folder(), root);
    repository.file("Cargo.toml", "[workspace]\nexclude = [\"data\"]\n");
    assert_eq!(folder(), root.join("data"));
}

#[test]
fn a_broken_or_missing_crate_can_be_repaired_with_those_beyond_it() {
    let repository = App::new();
    for (path, text) in [
        ("Cargo.toml", "[workspace"),
        ("meter/Cargo.toml", "[workspace]\n[dependencies]\nscale = { path = \"../scale\" }\nticks = { path = \"../ticks\" }\n[dev-dependencies]\nother = { path = \"../other\" }\n"),
        // Its workspace cannot be read.
        ("scale/Cargo.toml", "[dependencies]\nlines = { workspace = true }\n"),
        ("other/Cargo.toml", ""),
    ] {
        repository.file(path, text);
    }
    let root = repository.0.canonicalize().unwrap();
    let found = repairs(vec![root.join("meter")]);
    let found: Vec<_> = found
        .iter()
        .filter(|path| path.starts_with(&root))
        .collect();
    let ticks = root.join("meter").join("../ticks");
    let expected = [
        root.join("Cargo.toml"),
        root.join("meter"),
        ticks,
        root.join("scale"),
    ];
    assert_eq!(found, expected.iter().collect::<Vec<_>>());
}

/// The part of the Linux host that the bindings of a view name.
const LINUX: &str = r#"#![allow(unused_imports)]
pub mod providers { pub use crate::module::{Context, Fields, Json, Service}; }
pub mod desktop {
    pub mod editor {
        pub struct Action;
        pub struct Editor<T>(pub T);
        impl<T> Editor<T> { pub fn encode(self) -> Action { Action } }
    }
    pub mod views {
        use crate::module::{Fields, Json};
        pub mod gtk { pub struct Widget; }
        pub type Props = std::collections::BTreeMap<String, String>;
        pub type Factory = fn(Events) -> Box<dyn View>;
        #[derive(Clone)]
        pub struct Events;
        impl Events {
            pub fn session(&self) -> &str { "one" }
            pub fn emit(&self, name: &str, value: Option<Json>) {
                assert_eq!((name, value), ("picked", Some(Json::String("d1".into()))));
            }
        }
        pub trait View {
            fn child(&self) -> gtk::Widget;
            fn apply(&mut self, props: &Props) -> Result<(), String>;
            fn dispatch(&mut self, name: &str, fields: &Fields) -> Result<Json, String>;
        }
        pub struct Bindings {
            pub package: &'static str,
            pub views: &'static [(&'static str, Factory)],
            pub present: Option<fn(&str, &str, &Fields) -> Result<super::editor::Action, String>>,
        }
    }
}
"#;

const MOVES: &str = r#"
use super::api::*;
pub struct Provider;
impl Operations for Provider {
    fn r#move(&mut self, _: &Context, args: MoveArgs) -> Result<Moved, String> {
        let rest = vec![args.card.clone(), ExactId_Card(args.card.0.clone() + "0")];
        let mut moved = moved(args.card, args.destination, rest);
        moved.side = match args.side { Side::FaceUp => Side::Down, Side::Down => Side::FaceUp };
        Ok(moved)
    }
}
fn moved(card: ExactId_Card, deck: ExactId_Deck, rest: Vec<ExactId_Card>) -> Moved {
    Moved { card, deck, last: None, rest, side: Side::Down }
}
"#;

const VIEW: &str = r#"
use super::api::card_panel::{Command, Events, Implementation, Props, TopArgs, UndoArgs};
use crate::exact_linux::desktop::views::gtk::Widget;
pub struct CardPanel(Events);
impl Implementation for CardPanel {
    fn new(events: Events) -> Self { Self(events) }
    fn widget(&self) -> Widget { Widget }
    fn update(&mut self, props: Props) { assert_eq!(props.card, ExactId_Card("01".into())); }
    fn command(&mut self, Command::Select { card }: Command) {
        assert_eq!(card, ExactId_Card("02".into()));
        self.0.emit_picked(ExactId_Deck("d1".into()));
    }
    fn undo(&mut self, args: UndoArgs) -> Result<Moved, String> {
        if args.strokes > 1.0 { return Err("one stroke".into()); }
        Ok(moved(ExactId_Card("01".into()), ExactId_Deck("d1".into()), vec![]))
    }
    fn top(&mut self, _: TopArgs) -> Result<Option<ExactId_Card>, String> { Ok(None) }
}
"#;

const CALL: &str = r#"
#![allow(dead_code)]
mod api;
mod exact_linux;
mod implementation;
#[path = "RUNTIME"]
mod module;
use module::{Context, Fields, Json, Service};
fn main() {
    let text = |text: &str| Json::String(text.into());
    let context = Context;
    let fields = Fields::from([("card".into(), text("01")), ("destination".into(), text("d1")), ("side".into(), text("face-up"))]);
    let moved = implementation::Provider.invoke(&context, "move", &fields).unwrap();
    assert_eq!(moved, Json::Object(Fields::from([
        ("card".into(), text("01")),
        ("deck".into(), text("d1")),
        ("last".into(), Json::Option(None)),
        ("rest".into(), Json::List(vec![text("01"), text("010")])),
        ("side".into(), text("down")),
    ])));
    let mut unknown = fields.clone();
    unknown.insert("side".into(), text("up"));
    assert_eq!(implementation::Provider.invoke(&context, "move", &unknown), Err("invalid module field".into()));
    SHOW
}
"#;

const SHOW: &str = r#"
    let mut view = api::UI.views[0].1(exact_linux::desktop::views::Events);
    view.apply(&[("card".to_string(), "01".to_string())].into()).unwrap();
    let selected = view.dispatch("select", &Fields::from([("card".into(), text("02"))]));
    assert_eq!(selected, Ok(Json::Null));
    let mut undo = |strokes| view.dispatch("undo", &Fields::from([("strokes".into(), Json::Number(strokes))]));
    let Ok(Json::Object(undone)) = undo(1.0) else { panic!("undo answers with a record") };
    assert_eq!((undone.len(), &undone["deck"]), (5, &text("d1")));
    assert_eq!(undo(2.0), Err("one stroke".into()));
    assert_eq!(view.dispatch("top", &Fields::new()), Ok(Json::Option(None)));
"#;

#[test]
fn rust_refuses_swapped_ids_and_carries_ids_and_choices_as_strings() {
    use std::process::Command;

    let source = "enum Side = \"face-up\" | \"down\"
type Moved = { card: Id<Card>, deck: Id<Deck>, last: Id<Card>?, rest: Id<Card>[], side: Side }
module:
  async move(card: Id<Card>, destination: Id<Deck>, side: Side) -> Moved
";
    let panel = "  view card-panel:
    prop card: Id<Card>
    event picked(deck: Id<Deck>)
    command select(card: Id<Card>) once
    command undo(strokes: number) -> Moved once
    command top() -> option<Id<Card>> once
";
    let portable = crate::codegen::generate_linux(&meter_schema(source)).unwrap();
    let linux = crate::codegen::generate_linux(&meter_schema(&format!("{source}{panel}"))).unwrap();
    let runtime = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/local/tests/fixtures/desktop.rs");
    std::thread::scope(|scope| {
        for (api, view, show) in [(portable, "", ""), (linux, VIEW, SHOW)] {
            let runtime = runtime.to_str().unwrap();
            scope.spawn(move || {
                let app = App::new();
                app.file(
                    "api.rs",
                    &api.replace("exact_linux::", "crate::exact_linux::"),
                );
                app.file("exact_linux.rs", LINUX);
                let call = CALL.replace("RUNTIME", runtime).replace("SHOW", show);
                app.file("main.rs", &call);
                let compile = |provider: &str| {
                    app.file("implementation.rs", &format!("{provider}{view}"));
                    let output = Command::new("rustc")
                        .current_dir(&app.0)
                        .args(["--edition", "2021", "-D", "warnings", "main.rs"])
                        .output()
                        .unwrap();
                    let reason = String::from_utf8_lossy(&output.stderr).into_owned();
                    (output.status.success(), reason)
                };
                let (compiled, reason) = compile(MOVES);
                assert!(compiled, "{reason}");
                let run = Command::new(app.0.join("main")).output().unwrap();
                assert!(
                    run.status.success(),
                    "{}",
                    String::from_utf8_lossy(&run.stderr)
                );
                let swapped = "moved(args.destination, args.card, rest)";
                let (compiled, reason) =
                    compile(&MOVES.replace("moved(args.card, args.destination, rest)", swapped));
                let named = ["ExactId_Card", "ExactId_Deck"].map(|ty| reason.contains(ty));
                assert!(!compiled && named == [true; 2], "{reason}");
            });
        }
    });
}

#[test]
fn rust_compiles_prelude_choices_and_a_provider_without_arguments() {
    let source = "enum Option = \"some\" | \"none\"
enum From = \"here\" | \"there\"
type Fields = { choice: Option, from: From }
module:
  async choose(choice: Option, from: From) -> Option
  async describe(choice: Option) -> Fields
";
    let app = App::new();
    let api = crate::codegen::generate_linux(&meter_schema(source)).unwrap();
    app.file(
        "api.rs",
        &api.replace("exact_linux::", "crate::exact_linux::"),
    );
    app.file(
        "implementation.rs",
        "use super::api::*;
pub struct Provider;
impl Operations for Provider {
    fn choose(&mut self, _: &Context, args: ChooseArgs) -> Result<Option, String> { Ok(args.choice) }
    fn describe(&mut self, _: &Context, args: DescribeArgs) -> Result<Fields, String> {
        Ok(Fields { choice: args.choice, from: From::Here })
    }
}
",
    );
    let clock = meter_schema("module:\n  read now() -> number\n");
    let api = crate::codegen::generate_linux(&clock).unwrap();
    app.file(
        "clock/api.rs",
        &api.replace("exact_linux::", "crate::exact_linux::"),
    );
    app.file("clock/mod.rs", "mod api; mod implementation;");
    app.file(
        "clock/implementation.rs",
        "use super::api::*;
pub struct Provider;
impl Operations for Provider {
    fn now(&mut self, _: &Context, _: NowArgs) -> Result<f64, String> { Ok(0.) }
}
",
    );
    // Linux answers `present` outside the worker, whose adapter then has no operation.
    let picker = meter_schema("module:\n  present pick() -> bool\n");
    let api = crate::codegen::generate_linux(&picker).unwrap();
    app.file(
        "picker/api.rs",
        &api.replace("exact_linux::", "crate::exact_linux::"),
    );
    app.file("picker/mod.rs", "mod api; mod implementation;");
    app.file(
        "picker/implementation.rs",
        "use super::api::*;
pub struct Presenter;
impl Presentations for Presenter {
    fn pick(_: &str, _: PickArgs) -> Result<Editor<bool>, String> { Ok(Editor(true)) }
}
",
    );
    app.file("exact_linux.rs", LINUX);
    let runtime = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/local/tests/fixtures/desktop.rs");
    app.file(
        "main.rs",
        &format!("#![allow(dead_code)]\nmod api;\nmod implementation;\nmod clock;\nmod picker;\nmod exact_linux;\n#[path = {runtime:?}]\nmod module;\n"),
    );
    let output = std::process::Command::new("rustc")
        .current_dir(&app.0)
        .args(["--edition", "2021", "--crate-type", "lib"])
        .args(["-Dunused-variables", "--emit", "metadata", "main.rs"])
        .output()
        .unwrap();
    let reason = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{reason}");
}
