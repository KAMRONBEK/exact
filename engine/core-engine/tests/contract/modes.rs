//! `setMode` moves every paint that reads a token of the design, and no other.
use super::{find, host, present, receipt, VIEWPORT};
use exact_core_engine::CoreEngine;
use exact_engine_api::{Engine, Event, Verdict};
use exact_plan::Plan;
use exact_scene::{Revision, Snapshot};

const DESIGN: &str = "forma modes

axes
  dark-style = black | dim | blue  under scheme=dark

theme
  surface.page = light-dark(#ffffff, #000000)
    when dark-style=dim: light-dark(#ffffff, #15202b)
  surface.bar = light-dark(#ffffff, #000000)
    when dark-style=dim: light-dark(#ffffff, #1e2732)
    when dark-style=blue: light-dark(#ffffff, #0000ff)
";

const LITERAL: &str = "light-dark(#ffffff, #000000)";

pub(super) fn compile(design: &str, source: &str) -> Plan {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("app.forma"), design).unwrap();
    let app = dir.path().join("app.contract");
    std::fs::write(&app, source).unwrap();
    contract::compile_path(&app).unwrap()
}

#[cfg(not(exact_native))]
pub(super) fn engine(plan: &Plan, session: u64) -> CoreEngine {
    CoreEngine::new(plan, session, host(VIEWPORT)).unwrap()
}

#[cfg(exact_native)]
pub(super) fn engine(plan: &Plan, session: u64) -> CoreEngine {
    let mut inputs = host(VIEWPORT);
    inputs.column = exact_core_plan::StyleColumn::Ios;
    let mut links = exact_core_link::dynamic(inputs.column);
    links.native = Some(&exact_core_plan::native_tables::NativeTables::UIKIT_TEST);
    CoreEngine::selected(plan, session, inputs, links).unwrap()
}

pub(super) struct Shown {
    pub(super) engine: CoreEngine,
    pub(super) scene: Snapshot,
}

impl Shown {
    pub(super) fn open(plan: &Plan) -> Self {
        Self::with(engine(plan, 1))
    }

    pub(super) fn with(mut engine: CoreEngine) -> Self {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        present(&mut engine, &mut scene);
        Self { engine, scene }
    }

    pub(super) fn node(&mut self, test_id: &str) -> u32 {
        find(&mut self.engine, test_id).unwrap()
    }

    /// Press a button, and say whether that changed the scene.
    pub(super) fn press(&mut self, test_id: &str) -> bool {
        let node = self.node(test_id);
        self.post(Event::Press { node }).is_some()
    }

    /// The accepted revision that an event leads to.
    pub(super) fn post(&mut self, event: Event) -> Option<Revision> {
        assert_eq!(self.engine.post(event), Verdict::Queued);
        assert_eq!(self.engine.run(), Verdict::Accepted);
        self.take()
    }

    pub(super) fn take(&mut self) -> Option<Revision> {
        let revision = self.engine.take_revision().unwrap()?;
        self.scene.apply(&revision).unwrap();
        let ack = receipt(revision.header);
        assert_eq!(self.engine.acknowledge(ack), Verdict::Accepted);
        Some(revision)
    }

    pub(super) fn background(&mut self, test_id: &str) -> [u32; 2] {
        let node = self.node(test_id);
        let (paint, _) = self.scene.row::<exact_scene::Paint>(node).unwrap();
        [paint.background_light, paint.background_dark]
    }
}

#[test]
fn a_mode_moves_each_token_to_its_own_colour_and_leaves_a_literal() {
    let plan = compile(
        DESIGN,
        &format!(
            r#"component App:
  action dim:
    setMode("dark-style", "dim")
  action black:
    setMode("dark-style", "black")
  view:
    column background-color="surface.page" testId="page":
      column background-color="surface.bar" testId="bar" height=10
      column background-color="{LITERAL}" testId="literal" height=10
      button "Dim" press=dim testId="dim"
      button "Black" press=black testId="black"
"#
        ),
    );
    let mut app = Shown::open(&plan);
    let paints = |app: &mut Shown| ["page", "bar", "literal"].map(|id| app.background(id));
    let default = [[0xffffffff, 0x000000ff]; 3];
    assert_eq!(paints(&mut app), default);
    assert!(app.press("dim"));
    let dim = [0x15202bff, 0x1e2732ff, 0x000000ff].map(|dark| [0xffffffff, dark]);
    assert_eq!(paints(&mut app), dim);
    assert!(!app.press("dim"), "the mode is in force already");
    assert!(app.press("black"));
    assert_eq!(paints(&mut app), default);
}

/// The same design with the values of one mode in the place of the default ones, and no axis.
pub(super) fn fixed(page: &str, bar: &str) -> String {
    format!("forma modes\n\ntheme\n  surface.page = {page}\n  surface.bar = {bar}\n")
}

/// Paints only a native host's tables carry.
const NATIVE: &str = if cfg!(exact_native) {
    r##"      column height=10 background-image="linear-gradient(90deg, surface.page, #000000 40%, surface.bar)"
"##
} else {
    ""
};

/// Every kind of paint, with tokens that share a default beside a literal of the same value.
/// `press` is the body of the action that sets the mode, which the design without one replaces.
pub(super) fn painted(press: &str, literal: &str) -> String {
    format!(
        r#"component App:
  state chosen = false
  state rows = 1
  action mode:
    {press}
  action choose:
    chosen = true
  action more:
    rows = 2
  view:
    column testId="root" color="surface.bar" background-color="surface.page":
      text "Inherited"
      text "Own" color="surface.page"
      text "Literal" color="{literal}"
      column height=10 border="1px solid surface.bar"
      column height=10 border-top="2px solid surface.page" border-radius=4
      column height=10 box-shadow="0 1px 2px surface.bar, 0 4px 8px surface.page"
      column height=10 background-color=(chosen ? "surface.bar" : "surface.page")
      column accent-color="surface.bar":
        column height=10 background-color="AccentColor"
        text "Accent" color="AccentColor"
      column border="1px solid surface.bar" background-color="surface.page":
        :hover:
          background-color="surface.bar"
          border-color="surface.page"
          color="surface.page"
        text "Under a pointer"
      svg width=20 height=20 viewBox="0 0 20 20" aria-label="Mark":
        rect width=10 height=10 fill="surface.bar" stroke="surface.page"
        circle cx=5 cy=5 r=2 fill="currentColor"
      image "symbol:add" aria-label="Add" -exact-tint-color="surface.bar"
      input aria-label="Name" accent-color="surface.page" placeholder="Name"
      if rows > 1:
        text "Later" background-color="surface.bar"
      button "Mode" press=mode testId="mode"
      button "Choose" press=choose testId="choose"
      button "More" press=more testId="more"
{NATIVE}"#
    )
}

/// The two scenes hold the same rows. A failure prints only the lines that differ.
pub(super) fn same(app: &Shown, twin: &Shown, when: &str) {
    if app.scene.tables() == twin.scene.tables() {
        return;
    }
    let [ours, theirs] = [app, twin].map(|shown| format!("{:#?}", shown.scene.tables()));
    let lines = ours.lines().zip(theirs.lines()).enumerate();
    let differ: Vec<_> = lines.filter(|(_, (a, b))| a != b).take(20).collect();
    panic!("{when}: {differ:#?}");
}

/// A mode publishes the scene the design would with that mode's values as its only ones, when
/// it is set and through every later change.
#[test]
fn a_mode_publishes_the_scene_of_a_design_written_with_its_values() {
    let still = "rows = 1";
    let app = |mode: &str| {
        compile(
            DESIGN,
            &painted(&format!("setMode(\"dark-style\", \"{mode}\")"), LITERAL),
        )
    };
    let twin = |page: &str, bar: &str| compile(&fixed(page, bar), &painted(still, LITERAL));
    let white = |dark: &str| format!("light-dark(#ffffff, {dark})");
    for (mode, page, bar) in [
        ("dim", "#15202b", "#1e2732"),
        ("blue", "#000000", "#0000ff"),
        ("black", "#000000", "#000000"),
    ] {
        let mut app = Shown::open(&app(mode));
        let mut twin = Shown::open(&twin(&white(page), &white(bar)));
        assert_eq!(app.press("mode"), mode != "black", "{mode}");
        same(&app, &twin, mode);
        for later in ["choose", "more"] {
            app.press(later);
            twin.press(later);
            same(&app, &twin, &format!("{mode}, {later}"));
        }
    }
}

/// A platform colour paints as its fallback written in its place: as a token, in one mode of a
/// token, and as the colour of a role.
#[test]
fn a_platform_colour_publishes_the_scene_of_its_fallback() {
    let design = |colour: &dyn Fn(&str) -> String| {
        let [page, bar, accent, field] = [
            "#112233",
            "light-dark(#445566, #30b0c7)",
            "#778899",
            "#aabbcc",
        ]
        .map(colour);
        format!(
            "forma modes

axes
  dark-style = black | dim

theme
  surface.page = {page}
  surface.bar = #ddeeff
    when dark-style=dim: {bar}
  AccentColor = {accent}
  Field = {field}
"
        )
    };
    let roles = r#"      column height=10 border="1px solid AccentColor" background-color="AccentColor"
      column height=10 border="1px solid AccentColorText" background-color="Field"
      text "Accent" color="AccentColor" text-decoration-line="underline"
      text "Field" color="Field"
"#;
    let source = painted("setMode(\"dark-style\", \"dim\")", LITERAL) + roles;
    let platform =
        |hex: &str| format!("-exact-platform-color(ios systemTealColor, web var(--ink), {hex})");
    let mut app = Shown::open(&compile(&design(&platform), &source));
    let mut twin = Shown::open(&compile(&design(&str::to_owned), &source));
    same(&app, &twin, "opened");
    for press in ["mode", "choose", "more"] {
        assert!(app.press(press) && twin.press(press));
        same(&app, &twin, press);
    }
}

const ANY: &str = r#"component App:
  state wanted = "dim"
  state oversized = false
  state rems = 99999999
  action want(value: string):
    wanted = value
  action mode:
    setMode("dark-style", wanted)
  action refused:
    setMode("dark-style", "blue")
    oversized = true
  view:
    column background-color="surface.bar" testId="bar":
      if oversized:
        text "Hello" width=`${rems}rem`
      button "None" press=want("sepia") testId="none"
      button "Blue" press=want("blue") testId="blue"
      button "Mode" press=mode testId="mode"
      button "Refused" press=refused testId="refused"
"#;

#[test]
fn a_value_the_axis_does_not_have_changes_nothing() {
    let mut app = Shown::open(&compile(DESIGN, ANY));
    assert!(app.press("mode"));
    app.press("none");
    let before = app.scene.tables();
    assert!(!app.press("mode"));
    assert_eq!(app.scene.tables(), before);
    assert_eq!(app.background("bar"), [0xffffffff, 0x1e2732ff]);
}

#[test]
fn a_refused_turn_keeps_the_mode_and_a_new_session_starts_in_the_default_one() {
    let plan = compile(DESIGN, ANY);
    let mut app = Shown::open(&plan);
    app.press("mode");
    // Layout refuses the text, which mounts after the mode is set.
    let node = app.node("refused");
    assert_eq!(app.engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(app.engine.run(), Verdict::CommitRefused);
    assert!(app.engine.take_revision().unwrap().is_none());
    app.press("blue");
    assert_eq!(app.background("bar"), [0xffffffff, 0x1e2732ff]);
    assert!(app.press("mode"), "the refused mode is not in force");
    assert_eq!(app.background("bar"), [0xffffffff, 0x0000ffff]);
    assert_eq!(
        Shown::open(&plan).background("bar"),
        [0xffffffff, 0x000000ff]
    );
}

/// An edit of the design shows at once in the mode the app is in.
#[cfg(feature = "development")]
#[test]
fn an_edited_design_keeps_the_mode() {
    let mut app = Shown::open(&compile(DESIGN, ANY));
    app.press("mode");
    let edited = compile(&DESIGN.replace("#1e2732", "#223344"), ANY).encode();
    app.engine.replace_design_plan(&edited).unwrap();
    present(&mut app.engine, &mut app.scene);
    assert_eq!(app.background("bar"), [0xffffffff, 0x223344ff]);
}

/// The development reader answers for the mode on the screen.
#[cfg(feature = "development")]
#[test]
fn a_development_snapshot_reads_the_mode_of_the_window() {
    let source = r#"component App:
  action dim:
    setMode("dark-style", "dim")
  view:
    column background-color="surface.bar" testId="bar":
      column -exact-mode="dark-style=blue" background-color="surface.bar" testId="pinned" height=9
      button "Dim" press=dim testId="dim"
"#;
    let mut app = Shown::open(&compile(DESIGN, source));
    app.press("dim");
    let [bar, pinned] = ["bar", "pinned"].map(|id| app.node(id));
    let snapshot = app.engine.style_snapshot().unwrap();
    let mode = |value: &str| vec![("dark-style".to_owned(), value.to_owned())];
    assert_eq!(snapshot.modes(), mode("dim"));
    for (node, value, dark) in [(bar, "dim", "#1e2732"), (pinned, "blue", "#0000ff")] {
        assert_eq!(snapshot.modes_of_view(node), Some(mode(value)));
        let shown = format!("light-dark(#ffffff, {dark})");
        assert_eq!(
            snapshot.node(node).unwrap().style.background_color,
            exact_kernel_style::ColorValue::parse_light_dark(&shown),
        );
    }
}

/// A theme picker gives each swatch its mode from a row or through a component.
#[test]
fn a_pin_can_come_from_a_row_or_a_component_prop() {
    let source = r#"type Theme = {
  id: string
  pin: string
}

component App:
  state themes = [Theme(id="black", pin="dark-style=black"), Theme(id="dim", pin="dark-style=dim")]
  action blue:
    setMode("dark-style", "blue")
  action turn:
    themes = [Theme(id="black", pin="dark-style=dim"), Theme(id="dim", pin="sepia")]
  view:
    column:
      for theme in themes key=theme.id:
        column -exact-mode=theme.pin background-color="surface.bar" height=9
        Swatch(pin=theme.pin)
      button "Blue" press=blue testId="blue"
      button "Turn" press=turn testId="turn"

component Swatch(pin: string):
  view:
    column -exact-mode=pin background-color="surface.bar" height=9
"#;
    let mut app = Shown::open(&compile(DESIGN, source));
    let dark = |app: &Shown| {
        let rows = app.scene.rows::<exact_scene::Paint>().iter();
        let mut dark = Vec::from_iter(rows.map(|(_, row)| row.0.background_dark));
        // Each colour is in a row and in its component.
        dark.retain(|colour| *colour != 0);
        dark.sort();
        dark
    };
    const BLACK: u32 = 0x000000ff;
    const DIM: u32 = 0x1e2732ff;
    const BLUE: u32 = 0x0000ffff;
    assert_eq!(dark(&app), [BLACK, BLACK, DIM, DIM]);
    app.press("blue");
    assert_eq!(dark(&app), [BLACK, BLACK, DIM, DIM]);
    // A pin the design does not declare pins nothing.
    app.press("turn");
    assert_eq!(dark(&app), [BLUE, BLUE, DIM, DIM]);
}

/// A pin holds its subtree in a mode on the axes it names. An inner pin wins on its own axis,
/// and text that inherits its colour takes the colour of the mode around it.
#[test]
fn a_pin_holds_its_subtree_in_a_mode() {
    let design = "forma modes

axes
  dark-style = black | dim  under scheme=dark
  brand = blue | green

theme
  surface.page = light-dark(#ffffff, #000000)
    when dark-style=dim: light-dark(#ffffff, #15202b)
  accent.fill = #1d9bf0
    when brand=green: #00ba7c
";
    let box_of = |id: &str| {
        format!("column background-color=\"surface.page\" border-top=\"1px solid accent.fill\" testId=\"{id}\" height=10")
    };
    let source = format!(
        r#"component App:
  state preview = "dark-style=dim"
  action choose(pin: string):
    preview = pin
  action dim:
    setMode("dark-style", "dim")
  action green:
    setMode("brand", "green")
  view:
    column color="surface.page":
      {window}
      column -exact-mode="dark-style=dim":
        {dim}
        text "Inherited" testId="text"
        column -exact-mode="brand=green dark-style=black":
          {inner}
      column -exact-mode=(preview == "" ? "" : "dark-style=dim"):
        {chosen}
      button "None" press=choose("") testId="none"
      button "Dim" press=dim testId="set-dim"
      button "Green" press=green testId="set-green"
"#,
        window = box_of("window"),
        dim = box_of("dim"),
        inner = box_of("inner"),
        chosen = box_of("chosen"),
    );
    let mut app = Shown::open(&compile(design, &source));
    let shown = |app: &mut Shown| {
        let text = app.node("text");
        let ink = app.scene.row::<exact_scene::TextColour>(text).unwrap().0;
        assert_eq!([ink.light, ink.dark], [0xffffffff, 0x15202bff]);
        ["window", "dim", "inner", "chosen"].map(|id| {
            let node = app.node(id);
            let (paint, _) = app.scene.row::<exact_scene::Paint>(node).unwrap();
            [paint.background_dark, paint.top_dark]
        })
    };
    const BLACK: u32 = 0x000000ff;
    const DIM: u32 = 0x15202bff;
    const BLUE: u32 = 0x1d9bf0ff;
    const GREEN: u32 = 0x00ba7cff;
    let (pinned, inner) = ([DIM, BLUE], [BLACK, GREEN]);
    assert_eq!(shown(&mut app), [[BLACK, BLUE], pinned, inner, pinned]);
    app.press("none");
    assert_eq!(
        shown(&mut app),
        [[BLACK, BLUE], pinned, inner, [BLACK, BLUE]]
    );
    app.press("set-green");
    let pinned = [DIM, GREEN];
    assert_eq!(
        shown(&mut app),
        [[BLACK, GREEN], pinned, inner, [BLACK, GREEN]]
    );
    app.press("set-dim");
    assert_eq!(shown(&mut app), [pinned, pinned, inner, pinned]);
}

#[test]
fn a_trapping_pin_inherits_and_can_recover() {
    let plan = compile(
        DESIGN,
        r#"component App:
  state n = 1
  action flip:
    n = -n
  view:
    column -exact-mode="dark-style=dim":
      button "Flip" press=flip testId="flip"
      column -exact-mode=(range(n).length > 0 ? "dark-style=blue" : "dark-style=black") background-color="surface.bar" height=10 testId="bar"
"#,
    );
    let mut app = Shown::open(&plan);
    assert_eq!(app.background("bar")[1], 0x0000ffff);
    assert!(app.press("flip"));
    assert_eq!(app.background("bar")[1], 0x1e2732ff);
    assert!(app.press("flip"));
    assert_eq!(app.background("bar")[1], 0x0000ffff);
}
