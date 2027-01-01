//! An app that chooses the uniform renderer gets Exact's one look for a button that has none of
//! its own (LLP 1172.023.007 D7).

use crate::exact_runner::{DataError, DataSource, Kernel, Runner, Value};
use crate::folder::Folder;
use exact_core_plan::BindingKey;
use exact_kernel_style::{
    generated::PropId, Dimension, NodeType, RowValue, StyleId, StyleProps, TextOverflow,
};
use exact_plan::BindingsRow;
use std::path::PathBuf;

struct NoData;

impl DataSource for NoData {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }
}

struct App(Folder);

impl App {
    fn new(renderer: &str, column: &str) -> Self {
        let dir = Folder::new();
        let manifest = format!(
            r#"{{"name": "A", "app": {{"id": "com.example.a", "name": "A"}}, "renderer": "{renderer}"}}"#
        );
        std::fs::write(dir.join("app.json"), manifest).unwrap();
        let source = format!(
            "style Wide:\n  padding-left=40\n\ncomponent App:\n  view:\n    column:\n{column}"
        );
        std::fs::write(dir.join("app.contract"), source).unwrap();
        Self(dir)
    }

    fn page(&self) -> PathBuf {
        self.0.join("app.contract")
    }

    /// The node with the test id `at`.
    fn at(&self) -> (NodeType, StyleProps) {
        let plan = contract::compile_path(&self.page()).unwrap();
        let kernel = Kernel::with_monospace();
        let runner = Runner::boot(plan, NoData, kernel, Default::default(), "/").unwrap();
        let kernel = runner.kernel();
        let node = kernel.node_by_key(kernel.find_by_test_id("at")[0]).unwrap();
        (node.node_type, node.style.clone())
    }
}

fn button(attrs: &str) -> String {
    format!("      button testId=\"at\" {attrs}:\n        text \"Save\"\n")
}

#[test]
fn an_unstyled_button_is_a_box_with_the_one_look() {
    let app = App::new("platform", &button("width=90"));
    assert_eq!(app.at().0, NodeType::Control);
    let app = App::new("uniform", &button("width=90"));
    let (kind, style) = app.at();
    assert_eq!(kind, NodeType::Pressable);
    assert_eq!(style.width, Dimension::Points(90.));
    assert_eq!(style.padding_left, Dimension::Points(14.));
    let filled = App::new("uniform", &button("buttonStyle=\"filled\""));
    let (kind, prominent) = filled.at();
    assert_eq!(kind, NodeType::Pressable);
    assert_ne!(prominent.background_color, style.background_color);
}

#[test]
fn a_command_without_a_box_takes_no_look() {
    let source = r#"component App:
  state note = ""
  action clear:
    note = ""
  view:
    column:
      textarea id="note" bind=note aria-label="Note"
      button "Clear" testId="at" aria-controls="note" -exact-menu="selection only" press=clear
      button "Empty" aria-keyshortcuts="Meta+E" -exact-menu="shortcut only" press=clear
"#;
    let app = App::new("uniform", "");
    std::fs::write(app.page(), source).unwrap();
    assert_eq!(app.at().1.padding_left, Dimension::Points(0.));
}

#[test]
fn what_the_author_says_wins() {
    let app = App::new("uniform", &button("class=Wide margin-top=3"));
    let style = app.at().1;
    assert_eq!(style.padding_left, Dimension::Points(40.));
    assert_eq!(style.padding_right, Dimension::Points(14.));
    let app = App::new("uniform", &button("appearance=\"none\""));
    assert_eq!(app.at().1.padding_left, Dimension::Points(0.));
}

#[test]
fn a_caption_stands_at_the_side_that_text_align_names() {
    use exact_kernel_style::{AlignItems, JustifyContent};
    let sides = |attrs: &str| {
        let style = App::new("uniform", &button(attrs)).at().1;
        (style.justify_content, style.align_items)
    };
    let (across, down) = (JustifyContent::Center, AlignItems::Center);
    assert_eq!(sides("width=90"), (across, down));
    let start = "text-align=\"start\"";
    assert_eq!(sides(start), (JustifyContent::Start, down));
    let end = "text-align=(1 < 2 ? \"right\" : \"center\")";
    assert_eq!(sides(end), (JustifyContent::End, down));
    for column in ["\"column\"", "(1 < 2 ? \"column\" : \"row\")"] {
        let both = format!("{start} flex-direction={column}");
        assert_eq!(sides(&both), (across, AlignItems::Start));
    }
}

#[test]
fn a_heading_and_a_buttons_label_are_titles() {
    let page = r#"
      header:
        text "Bar" role="heading"
      text "Heading" role="heading"
      text "Other font" role="heading" font-family="serif"
      text "Text"
      button appearance="none":
        text "Label"
        view:
          text "3"
      button appearance="none":
        if 1 < 2:
          text "Add"
        else:
          text "Added"
      button appearance="none":
        text "Card"
        text "Price"
      button appearance="none":
        column:
          text "Row"
"#;
    let titles = |renderer| {
        let app = App::new(renderer, page);
        let plan = contract::compile_path(&app.page()).unwrap();
        let bindings = |node: &exact_plan::NodesRow| {
            let ids = node.bindings.iter();
            ids.map(|id| plan.binding(id)).collect::<Vec<_>>()
        };
        let title = |b: &BindingsRow| {
            b.is_style(StyleId::FontFamily) && b.direct_text(&plan) == Some("-exact-title")
        };
        let nodes = plan.nodes.iter().map(|node| bindings(&node));
        let titles = nodes.filter(|rows| rows.iter().any(title));
        let content = |rows: Vec<BindingsRow>| {
            let mut rows = rows.iter().filter(|b| b.is_prop(PropId::Text));
            rows.find_map(|b| b.direct_text(&plan)).unwrap().to_owned()
        };
        titles.map(content).collect::<Vec<_>>()
    };
    assert_eq!(titles("uniform"), ["Heading", "Label", "Add", "Added"]);
    assert_eq!(titles("platform"), [""; 0]);
}

#[test]
fn an_alerts_buttons_stay_the_platforms() {
    let alert = "      dialog(id=\"ask\", role=\"alertdialog\", aria-label=\"Sure?\"):\n        text \"It goes.\"\n        button(commandfor=\"ask\", command=\"close\", testId=\"at\"):\n          text \"OK\"\n";
    let app = App::new("uniform", alert);
    assert_eq!(app.at().0, NodeType::Control);
}

#[test]
fn common_lowering_admits_uniform_on_its_targets() {
    let app = App::new("uniform", &button(""));
    let compiled = |host| contract::compile_path_ported_for_target(&app.page(), host);
    for host in ["android", "ios", "linux", "macos", "windows"] {
        assert!(compiled(host).is_ok(), "{host}");
    }
    let (web, _) = contract::compile_path_mapped_with_omissions(&app.page(), false).unwrap();
    assert!(web
        .nodes
        .iter()
        .any(|node| node.node_type == NodeType::Control as u8));
    assert!(!web.nodes.iter().any(|node| node.bindings.iter().any(|id| {
        let binding = web.binding(id);
        binding.is_style(StyleId::FontFamily) && binding.direct_text(&web) == Some("-exact-title")
    })));
    let refused = compiled("tvos").err().unwrap();
    assert!(refused[0].message.contains("`renderer`"), "{refused:?}");
}

#[test]
fn renderer_checks_follow_the_selected_host() {
    let app = App::new("uniform", &button(""));
    let path = app.page();
    let source = std::fs::read_to_string(&path).unwrap();
    let mut session = contract::CompileSession::new();
    let mut check = |host| session.check_path_source_for_target(&path, &source, host);
    for host in [
        Some("android"),
        Some("macos"),
        Some("ios"),
        Some("web"),
        Some("windows"),
        None,
    ] {
        let report = check(host);
        assert!(report.ok, "{host:?}: {:?}", report.diagnostics);
    }
    let report = check(Some("tvos"));
    let mut found = report.diagnostics.iter();
    assert!(
        !report.ok && found.any(|d| d.error.message.contains("`renderer`")),
        "{:?}",
        report.diagnostics
    );
}

/// A list with one row, a button.
fn row(attrs: &str, inside: &str) -> String {
    format!(
        "      list height=200:\n        for i in [1] key=i:\n          button testId=\"at\" {attrs}:\n{inside}            text \"Row\"\n"
    )
}

#[test]
fn a_lists_row_has_the_look_but_for_the_states_of_its_cell() {
    let row_color = |attrs| App::new("uniform", &row(attrs, "")).at().1.text_color;
    assert_ne!(row_color("disabled=true"), row_color(""));
    let hovered = "            :hover:\n              opacity=0.5\n";
    let app = App::new("uniform", &row("", hovered));
    let refused = contract::compile_path(&app.page()).err().unwrap();
    assert!(refused.message.contains("a list's row"), "{refused:?}");
}

#[test]
fn how_a_caption_fits_is_a_style_of_its_text() {
    let fit = "appearance=\"auto\" text-fit=\"shrink 60%\" white-space=\"nowrap\"";
    let page = format!("      button {fit}:\n        text \"Save\" testId=\"at\"\n");
    let app = App::new("uniform", &page);
    let (kind, style) = app.at();
    assert_eq!(kind, NodeType::Text);
    assert_eq!(style.min_width, Dimension::Points(0.));
    assert_eq!(style.text_overflow, TextOverflow::Ellipsis);
    let plan = contract::compile_path(&app.page()).unwrap();
    let fits = |node: &exact_plan::NodesRow| {
        let mut rows = node.bindings.iter().map(|id| plan.binding(id));
        rows.any(|b| b.is_style(StyleId::Fit))
    };
    let kinds = plan.nodes.iter().filter(|n| fits(n)).map(|n| n.node_type);
    assert_eq!(kinds.collect::<Vec<_>>(), [NodeType::Text as u8]);
}

#[test]
fn a_button_in_the_platforms_bar_stays_the_platforms() {
    let app = App::new("uniform", "");
    let source = r#"routes nav:
  home "/"
component App:
  state count = 0
  action add:
    count = count + 1
  view:
    main navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          header:
            h2 "Edit"
            button "Bar" press=add
          button "Page" press=add
"#;
    std::fs::write(app.page(), source).unwrap();
    let buttons = |host| {
        let compiled = contract::compile_path_ported_for_target(&app.page(), host);
        let Ok(contract::PortCompiled::Ordinary(plan, _)) = compiled else {
            panic!("{host}");
        };
        let is_button = |node: &exact_plan::NodesRow| {
            let mut rows = node.bindings.iter().map(|id| plan.binding(id));
            rows.any(|b| {
                b.is_prop(PropId::AccessibilityRole) && b.direct_text(&plan) == Some("button")
            })
        };
        let buttons = plan.nodes.iter().filter(|node| is_button(node));
        buttons.map(|node| node.node_type).collect::<Vec<_>>()
    };
    let [control, pressable] = [NodeType::Control, NodeType::Pressable].map(|kind| kind as u8);
    for host in ["ios", "macos"] {
        assert_eq!(buttons(host), [control, pressable], "{host}");
    }
    assert_eq!(buttons("android"), [pressable, pressable]);
}

#[test]
fn a_menus_button_shows_that_it_opens_one() {
    let menu = r#"
      button "Sort" popovertarget="ways" -exact-menu-indicator="visible"
      column id="ways" popover="auto" role="menu":
        button "By name" popovertarget="ways" popovertargetaction="hide"
"#;
    let app = App::new("uniform", menu);
    let plan = contract::compile_path(&app.page()).unwrap();
    let mut rows = plan.nodes.iter().flat_map(|node| node.bindings.iter());
    let arrow = Some("symbol:sf/chevron.down");
    assert!(rows.any(|id| plan.binding(id).direct_text(&plan) == arrow));
}

#[test]
fn a_button_of_glass_has_the_platforms_glass_where_there_is_one() {
    // Its material, and whether that has a tint.
    let ground = |host: &str, page: &str| {
        let app = App::new("uniform", page);
        let compiled = contract::compile_path_ported_for_target(&app.page(), host);
        let contract::PortCompiled::Ordinary(plan, _) = compiled.unwrap() else {
            panic!("{host}");
        };
        let ids = plan.nodes.iter().flat_map(|node| node.bindings.iter());
        let rows: Vec<_> = ids.map(|id| plan.binding(id)).collect();
        let material = rows.iter().find(|b| b.is_prop(PropId::BackgroundMaterial));
        let material = material.map(|b| b.direct_text(&plan).unwrap().to_owned());
        let tint = rows.iter().any(|b| b.is_style(StyleId::GlassTint));
        (material, tint)
    };
    let glass = "buttonStyle=\"glass\"";
    for host in ["ios", "macos"] {
        for (attrs, material, tint) in [
            (glass, "glass", false),
            ("buttonStyle=\"clear-glass\"", "glass-clear", false),
            ("buttonStyle=\"prominent-glass\"", "glass", true),
            ("buttonStyle=\"glass\" aria-pressed=true", "glass", true),
        ] {
            assert_eq!(
                ground(host, &button(attrs)),
                (Some(material.into()), tint),
                "{host}, {attrs}"
            );
        }
        let choice = "buttonStyle=(1 < 2 ? \"filled\" : \"gray\")";
        assert_eq!(ground(host, &button(choice)), (None, false), "{host}");
    }
    assert_eq!(ground("android", &button(glass)), (None, false));
    let pressed = "      button buttonStyle=\"glass\":\n        :active:\n          opacity=0.5\n        text \"Save\"\n";
    assert_eq!(ground("macos", pressed), (Some("glass".into()), false));
}

/// The style of the node `at` with the uniform renderer.
fn style(page: &str) -> StyleProps {
    App::new("uniform", page).at().1
}

#[test]
fn a_button_that_is_on_looks_so() {
    let look = |attrs: &str| {
        let style = style(&button(attrs));
        (style.background_color, style.text_color)
    };
    let filled = look("buttonStyle=\"filled\"");
    for state in ["aria-pressed", "role=\"radio\" aria-checked"] {
        let [on, off] = ["true", "false"].map(|is| format!("{state}={is}"));
        assert_eq!(look(&on), filled, "{on}");
        assert_eq!(look(&off), look(""), "{off}");
        assert_eq!(look(&format!("{on} disabled=true")), filled, "{on}");
        let off = look(&format!("{off} buttonStyle=\"filled\""));
        assert_ne!(off, filled, "{state}");
    }
    assert_ne!(look("destructive=true"), look(""));
}

#[test]
fn a_row_of_tabs_or_radio_buttons_is_a_track_with_the_chosen_one_raised() {
    let rows = |list: &str, item: &str, attrs: &str, at: [&str; 3]| {
        let on = if item == "tab" {
            "aria-selected"
        } else {
            "aria-checked"
        };
        let [row, first, second] = at;
        let button = format!("        button \"A\" role=\"{item}\" {on}");
        style(&format!(
            "      row role=\"{list}\" aria-label=\"Range\" {attrs} {row}:\n{button}=true {first}\n{button}=false {second}\n"
        ))
    };
    let at = "testId=\"at\"";
    let places = [[at, "", ""], ["", at, ""], ["", "", at]];
    for (list, item) in [("tablist", "tab"), ("radiogroup", "radio")] {
        let part = |attrs| places.map(|at| rows(list, item, attrs, at));
        let [track, chosen, other] = part("");
        assert_eq!(track.padding_left, Dimension::Points(2.), "{list}");
        assert_eq!(
            other.background_color,
            StyleProps::default().background_color
        );
        assert_ne!(chosen.background_color, track.background_color);
        assert_eq!(chosen.text_color, other.text_color);
        let [small, ..] = part("-exact-control-size=\"small\"");
        assert_ne!(small.border_radius_top_left, track.border_radius_top_left);
        // Buttons that stand apart are buttons.
        let [apart, chosen, other] = part("gap=8");
        assert_eq!(apart.padding_left, Dimension::Points(0.), "{list}");
        assert_ne!(chosen.text_color, other.text_color);
    }
}

#[test]
fn a_look_is_that_of_its_group_or_of_the_apps_choice() {
    let save = |attrs: &str| style(&button(attrs));
    let mini = save("-exact-control-size=\"mini\"");
    assert_ne!(mini.font_size, save("").font_size);
    let around = "      row -exact-control-size=\"mini\":\n        button \"Save\" testId=\"at\"\n";
    assert_eq!(style(around), mini);
    for (name, word, other) in [
        ("-exact-control-size", "mini", "medium"),
        ("-exact-control-size", "extra-large", "medium"),
        ("-exact-corner-style", "capsule", "dynamic"),
        ("buttonStyle", "filled", "bordered"),
        ("buttonStyle", "plain", "bordered"),
    ] {
        let choice = |on| save(&format!("{name}=({on} ? \"{word}\" : \"{other}\")"));
        let said = save(&format!("{name}=\"{word}\""));
        let paint = |s: StyleProps| {
            (
                s.background_color,
                s.text_color,
                s.padding_left.clone(),
                s.font_size,
                s.border_radius_top_left.clone(),
            )
        };
        assert_ne!(paint(said.clone()), paint(save("")), "{word}");
        assert_eq!(paint(choice("1 < 2")), paint(said), "{word}");
        assert_eq!(paint(choice("2 < 1")), paint(save("")), "{word}");
    }
}

#[test]
fn the_second_text_of_a_column_is_a_smaller_line() {
    let texts = |direction: &str, first: &str, second: &str| {
        style(&format!(
            "      button appearance=\"auto\" {direction}:\n        text \"Good\" {first}\n        text \"10 minutes\" {second}\n"
        ))
    };
    let (at, column) = ("testId=\"at\"", "flex-direction=\"column\"");
    let [title, line] = [texts(column, at, ""), texts(column, "", at)];
    assert_ne!(line.font_size, title.font_size);
    assert_eq!(texts("", "", at).font_size, title.font_size);
    let own = texts(column, "", &format!("{at} font-size=\"20px\""));
    assert_eq!(own.font_size, 20.);
}

/// The letters and lines of a title and of the line under it, on `host` with the reader's `body` size.
fn letters(host: &str, size: &str, body: f64) -> [(f32, f32); 2] {
    let inside =
        "        text \"Good\" testId=\"title\"\n        text \"10 minutes\" testId=\"under\"\n";
    let page =
        format!("      button appearance=\"auto\" flex-direction=\"column\" -exact-control-size=\"{size}\":\n{inside}");
    let app = App::new("uniform", &page);
    let compiled = contract::compile_path_ported_for_target(&app.page(), host);
    let Ok(contract::PortCompiled::Ordinary(plan, _)) = compiled else {
        panic!("{host}");
    };
    let kernel = Kernel::with_monospace();
    let mut runner = Runner::boot(plan, NoData, kernel, Default::default(), "/").unwrap();
    runner.set_root_font_size(body).unwrap();
    ["title", "under"].map(|id| {
        let kernel = runner.kernel();
        let node = kernel.node_by_key(kernel.find_by_test_id(id)[0]).unwrap();
        let rows = [StyleId::FontSize, StyleId::LineHeight].map(|row| node.computed(row));
        let [RowValue::Number(size), RowValue::LineHeight(line)] = rows else {
            panic!("{rows:?}");
        };
        (size as f32, line.resolve(size as f32).unwrap())
    })
}

#[test]
fn a_button_grows_with_the_readers_text_size() {
    for (size, points) in [
        ("mini", 12.),
        ("small", 13.),
        ("medium", 15.),
        ("large", 17.),
        ("extra-large", 19.),
    ] {
        for host in ["android", "macos", "linux", "windows"] {
            let [title, under] = letters(host, size, 16.);
            assert_eq!(title, (points, 20.), "{size} on {host}");
            assert!((under.0 - points * 0.8).abs() < 0.001 && (under.1 - 16.).abs() < 0.001);
            let [title, under] = letters(host, size, 32.);
            let by = if host == "android" { 2. } else { 1. };
            assert_eq!(title, (points * by, 20. * by), "{size} on {host}");
            assert!((under.0 - points * 0.8 * by).abs() < 0.001);
        }
    }
    // The curve of iOS is not a line, and its sizes are whole points.
    let app = App::new("uniform", &button(""));
    let compiled = contract::compile_path_ported_for_target(&app.page(), "ios");
    let Ok(contract::PortCompiled::Ordinary(plan, _)) = compiled else {
        panic!("ios");
    };
    let mut rows = plan.nodes.iter().flat_map(|node| node.bindings.iter());
    assert!(rows.any(|id| {
        let row = plan.binding(id);
        row.is_style(StyleId::FontSize)
            && row.direct_text(&plan) == Some("-exact-scaled(15px, -exact-body)")
    }));
}
