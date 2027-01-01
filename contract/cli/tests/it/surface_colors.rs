//! `color(…)` as an argument of a surface (LLP 1009 D3).
use crate::folder::Folder;
use contract_lower::SurfaceType;
use exact_plan::{Plan, SurfacesId};
use std::path::PathBuf;

const DESIGN: &str = "forma t

theme
  surface.board = light-dark(#ffffff, #111111)
  board.dot = #336699
  space.gap = 8px
";

struct App(Folder);
impl App {
    fn new(design: &str, source: &str) -> Self {
        let dir = Folder::new();
        std::fs::write(dir.join("app.forma"), design).unwrap();
        std::fs::write(dir.join("app.contract"), source).unwrap();
        Self(dir)
    }
    /// A page with one canvas, `surface=board(<args>)`.
    fn board(args: &str) -> Self {
        Self::new(DESIGN, &format!("component App:\n  state on = true\n  view:\n    column:\n      canvas surface=board({args}) height=8\n"))
    }
    fn entry(&self) -> PathBuf {
        self.0.join("app.contract")
    }
    fn compile(&self) -> (Plan, contract::SourceMap) {
        contract::compile_path_mapped(&self.entry()).unwrap()
    }
    fn refusal(&self) -> String {
        contract::compile_path(&self.entry())
            .unwrap_err()
            .to_string()
    }
}

/// What the plan holds for each argument that is a colour.
fn colours(plan: &Plan) -> Vec<&str> {
    let args = plan.surfaces.iter().flat_map(|s| s.args.iter());
    args.filter_map(|arg| exact_core_plan::surface_colour(plan, arg))
        .collect()
}

#[test]
fn a_colour_is_a_token_a_role_or_a_css_colour_and_only_it_has_a_row() {
    let app = App::board(
        r#"a=color("surface.board"), on=on, b=color("-exact-label"), c=color("CANVAS"), d=color("rebeccapurple"), e=color("light-dark(white, rgb(0 0 0 / 50%))"), f="board.dot""#,
    );
    let (plan, map) = app.compile();
    assert_eq!(
        colours(&plan),
        [
            "surface.board",
            "-exact-label",
            "Canvas",
            "#663399ff",
            "light-dark(#ffffffff, #00000080)"
        ]
    );
    let types = map.surface_signature(SurfacesId(0)).unwrap();
    use SurfaceType::{Bool, Color, String};
    assert_eq!(types, [Color, Bool, Color, Color, Color, Color, String]);
    let plan = Plan::decode(&plan.encode()).unwrap();
    assert_eq!(colours(&plan).len(), 5);

    // The same canvas without the colours has no row for one.
    let (plain, _) = App::board("on=on, f=\"board.dot\"").compile();
    assert!(!plain.has_surface_colors());
}

#[test]
fn a_wrong_colour_is_refused_at_the_text() {
    for (args, id, message) in [
        (
            r#"a=color("surface.bord")"#,
            "forma-unknown-token",
            "Did you mean `surface.board`?",
        ),
        (
            r#"a=color("-exact-lable")"#,
            "forma-unknown-token",
            "Did you mean `-exact-label`?",
        ),
        (
            r#"a=color("space.gap")"#,
            "forma-unknown-token",
            "is no colour token",
        ),
        (
            r#"a=color("currentColor")"#,
            "forma-unknown-token",
            "no fixed CSS colour",
        ),
        (
            r#"a=color(on ? "board.dot" : "surface.board")"#,
            "type-surface-argument",
            "takes one literal",
        ),
        (r#"a=color()"#, "type-surface-argument", "takes one literal"),
        (
            r#"a=`${color("board.dot")}`"#,
            "type-unknown-function",
            "is an argument of a surface",
        ),
    ] {
        let why = App::board(args).refusal();
        assert!(why.contains(id) && why.contains(message), "{args}: {why}");
    }
    let state = "component App:\n  state dot = color(\"board.dot\")\n  view:\n    text dot\n";
    let why = App::new(DESIGN, state).refusal();
    assert!(why.contains("is an argument of a surface"), "{why}");
}

#[test]
fn a_token_outside_srgb_is_hex_unless_it_varies() {
    let design = "forma t

axes
  density = cozy | compact

dials
  hue: number = 295 in 0..360 step=1 runtime

theme
  wide = light-dark(#fafafa, oklch(0.3 0.04 250))
  modes = oklch(0.3 0.04 250)
    when density=compact: #112233
  dial = oklch(0.8 0.15 hue)
";
    let source = "component App:\n  view:\n    canvas surface=board(a=color(\"wide\"), b=color(\"modes\"), c=color(\"dial\")) height=8\n";
    let (plan, _) = App::new(design, source).compile();
    assert_eq!(
        colours(&plan),
        ["light-dark(#fafafaff, #1e2f41ff)", "modes", "dial"]
    );
}

#[test]
fn an_app_function_named_color_keeps_its_meaning() {
    let source = "fn color(n: string) -> number = n.length\ncomponent App:\n  view:\n    canvas surface=board(a=color(\"four\")) height=8\n";
    let (plan, map) = App::new(DESIGN, source).compile();
    assert!(!plan.has_surface_colors());
    let types = map.surface_signature(SurfacesId(0)).unwrap();
    assert_eq!(types, [SurfaceType::Number]);
}

#[test]
fn each_host_without_it_refuses_the_colour_by_its_name() {
    let app = App::board("a=color(\"oklch(0.3 0.04 250)\")");
    let (plan, map) = app.compile();
    for &target in contract::MODULE_TARGETS {
        let checks = [
            contract::check_plan_target(&plan, target, Some(&map), &app.entry()),
            contract::check_plan_target(&plan, target, None, &app.entry()),
        ];
        for checked in checks {
            if matches!(
                target,
                "web" | "android" | "ios" | "macos" | "linux" | "windows"
            ) {
                checked.unwrap();
                continue;
            }
            let why = format!("{:?}", checked.unwrap_err());
            assert!(why.contains("surface-color-target"), "{target}: {why}");
            let named = format!(
                "`a=color(…)` passes a colour to a surface, which {target} does not do yet"
            );
            assert!(why.contains(&named), "{why}");
        }
    }
}

#[test]
fn a_token_that_follows_a_mode_or_a_dial_passes_where_a_colour_does() {
    let design = "forma t

axes
  density = cozy | compact

dials
  hue: number = 295 in 0..360 step=1 runtime

theme
  board.dot = #336699
    when density=compact: LinkText
  board.ink = oklch(0.8 0.15 hue)
  AccentColor = oklch(0.7 0.15 hue)
";
    let source = "component App:\n  view:\n    canvas surface=board(a=color(\"board.dot\"), b=color(\"board.ink\"), c=color(\"AccentColor\")) height=8\n";
    let app = App::new(design, source);
    let (plan, map) = app.compile();
    for target in ["web", "android", "ios", "macos", "linux", "windows"] {
        contract::check_plan_target(&plan, target, Some(&map), &app.entry()).unwrap();
    }
}

#[test]
fn a_colour_that_the_platform_looks_up_passes_where_a_colour_does() {
    let platform =
        "-exact-platform-color(ios systemRedColor, web var(--ink), light-dark(#ff0000, #aa0000))";
    for value in [
        platform.to_owned(),
        "-exact-platform-color(ios systemTealColor, macos systemTealColor, web CanvasText, light-dark(#30b0c7, #40c8e0))".into(),
        "-exact-platform-color(ios named:Brand, web rgb(1, 2, 3), macos controlAccentColor, #123456)".into(),
        format!("#336699\n    when density=compact: {platform}"),
    ] {
        let design = format!(
            "forma t\n\naxes\n  density = cozy | compact\n\ntheme\n  board.dot = {value}\n"
        );
        let source =
            "component App:\n  view:\n    canvas surface=board(a=color(\"board.dot\")) height=8\n";
        let app = App::new(&design, source);
        let (plan, map) = app.compile();
        for target in ["web", "android", "ios", "macos", "linux", "windows"] {
            contract::check_plan_target(&plan, target, Some(&map), &app.entry()).unwrap();
        }
    }
}

#[test]
fn a_refusal_names_the_file_of_the_canvas() {
    let source = "use Board from \"./board.contract\"\ncomponent App:\n  view:\n    Board()\n";
    let app = App::new(DESIGN, source);
    let board =
        "component Board:\n  view:\n    canvas surface=board(a=color(\"board.dot\")) height=8\n";
    std::fs::write(app.0.join("board.contract"), board).unwrap();
    let (plan, map) = app.compile();
    let errors = contract::check_plan_target(&plan, "tvos", Some(&map), &app.entry()).unwrap_err();
    let error = errors
        .iter()
        .find(|e| e.message.contains("`a=color(…)`"))
        .unwrap();
    let file = error.file.as_ref().and_then(|file| file.file_name());
    assert_eq!(file.unwrap(), "board.contract");
    assert_eq!(error.span.line, 3);
}

#[test]
fn a_role_that_the_design_gives_a_wide_colour_has_it_in_srgb() {
    let given = "light-dark(#0055cc, oklch(0.7 0.15 250))";
    let design = format!(
        "forma t\n\ntheme\n  AccentColor = {given}\n  Canvas = {given}\n  board = AccentColor\n"
    );
    let source = "component App:\n  view:\n    canvas surface=board(a=color(\"AccentColor\"), b=color(\"Canvas\"), c=color(\"board\"), d=color(\"LinkText\")) height=8\n";
    let (plan, map) = App::new(&design, source).compile();
    let srgb = "light-dark(#0055ccff, #4ba3f7ff)";
    let accent = format!("AccentColor={srgb}");
    assert_eq!(colours(&plan), [&*accent, srgb, srgb, "LinkText"]);
    let entry = std::path::Path::new("app.contract");
    contract::check_plan_target(&plan, "android", Some(&map), entry).unwrap();
}

#[test]
fn apple_colour_names_are_checked_on_the_platform_that_declares_them() {
    let source =
        "component App:\n  view:\n    canvas surface=board(dot=color(\"board.dot\")) height=8\n";
    for (host, wrong, right) in [
        ("ios", "systemTelColor", "systemTealColor"),
        ("ios", "controlAccentColor", "macos controlAccentColor"),
        (
            "macos",
            "systemBackgroundColor",
            "ios systemBackgroundColor",
        ),
        ("macos", "controlAccntColor", "controlAccentColor"),
    ] {
        let value = format!("-exact-platform-color(web rgb(1, 2, 3), {host} {wrong}, #123456)");
        let design = DESIGN.replace("#336699", &value);
        let why = App::new(&design, source).refusal();
        assert!(why.contains(wrong) && why.contains(right), "{why}");
        let inline = format!("component App:\n  view:\n    text \"dot\" color=\"{value}\"\n");
        let why = App::new(DESIGN, &inline).refusal();
        assert!(why.contains(wrong) && why.contains(right), "{why}");
    }
}

#[test]
fn a_bad_apple_colour_in_a_mode_points_to_the_variant() {
    let design = "forma t

axes
  density = cozy | compact

theme
  board.dot = #336699
    when density=compact: -exact-platform-color(ios systemTelColor, #123456)
";
    let source =
        "component App:\n  view:\n    canvas surface=board(dot=color(\"board.dot\")) height=8\n";
    let app = App::new(design, source);
    let errors = contract::compile_path_all_warned(&app.entry(), false)
        .0
        .err()
        .expect("bad mode colour");
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].span.line, 8);
    assert!(errors[0].message.contains("systemTealColor"), "{errors:?}");
}

#[test]
fn a_platform_colour_in_a_gradient_ends_before_the_next_stop() {
    let refusal = |stop: &str| {
        let source = format!("component App:\n  view:\n    view background-image=\"linear-gradient({stop}, rgb(1, 2, 3))\"\n");
        App::new(DESIGN, &source).refusal()
    };
    for stop in [
        "-exact-platform-color(ios systemTelColor)",
        "-exact-platform-color(ios systemTelColor, )",
        "-exact-platform-color(ios bogus, #000)",
    ] {
        let why = refusal(stop);
        assert!(
            why.contains("background-image") && !why.contains("Unknown UIColor"),
            "{why}"
        );
    }
    let why = refusal("-exact-platform-color(ios labelColor, #000), -exact-platform-color(ios systemTelColor, #fff)");
    assert!(
        why.contains("systemTelColor") && why.contains("systemTealColor"),
        "{why}"
    );
}

/// The checks hold one `Chart` for both places of the fill, and lowering gives each its own.
#[test]
fn a_canvas_in_a_repeated_fill_keeps_its_argument_types() {
    let source = "component App:
  state wide = false
  view:
    column:
      Tile(name=\"a\")
      Tile(name=\"b\")
      Tile(name=\"c\")
      Frame(wide=wide):
        Chart(size=2)
component Tile(name: string):
  view:
    row:
      text name
      text \"tile\"
component Frame(wide: bool):
  slot
  view:
    if wide:
      row:
        children
    else:
      column:
        children
component Chart(size: number):
  state on = true
  action turn:
    on = !on
  view:
    column:
      button \"turn\" press=turn
      canvas surface=board(size, on) height=8
";
    let (plan, map) = App::new(DESIGN, source).compile();
    assert!(!plan.surfaces.is_empty());
    for id in 0..plan.surfaces.len() as u32 {
        let types = map.surface_signature(SurfacesId(id)).unwrap();
        assert_eq!(types, [SurfaceType::Number, SurfaceType::Bool], "{id}");
    }
}

/// Without the excluded `Note`, `Chart` has another number than in the checked page.
#[test]
fn a_canvas_after_an_excluded_call_keeps_its_argument_types() {
    let source = "component App:
  view:
    column:
      Gate(show=false)
      Chart(size=2)
component Gate(show: bool):
  view:
    column:
      if show:
        Note()
component Note:
  state open = false
  action flip:
    open = !open
  view:
    button \"note\" press=flip
component Chart(size: number):
  state on = true
  action turn:
    on = !on
  view:
    column:
      button \"turn\" press=turn
      canvas surface=board(size, on) height=8
";
    let (plan, map) = App::new(DESIGN, source).compile();
    assert_eq!(plan.surfaces.len(), 1);
    let types = map.surface_signature(SurfacesId(0)).unwrap();
    assert_eq!(types, [SurfaceType::Number, SurfaceType::Bool]);
}
