//! A component that declares `style: sizing?` lets each call size it (`LLP 1223.001` D2).

use super::exact_runner::{Event, Kernel, Offer};
use super::{text_of, view_id, EmptySource, Runner};
use contract::{compile_at_tier, ComponentTier, FixApplicability};
use exact_kernel_style::GridLine;
use exact_plan::Plan;

fn compiled(src: &str, tier: ComponentTier) -> Plan {
    compile_at_tier(src, tier).unwrap_or_else(|e| panic!("{e}\n{src}"))
}

fn booted(plan: &Plan, width: f32) -> Runner<EmptySource> {
    let plan = Plan::decode(&plan.encode()).unwrap();
    let kernel = Kernel::with_monospace();
    let mut runner = Runner::boot(plan, EmptySource, kernel, Default::default(), "/").unwrap();
    lay_out(&mut runner, width);
    runner
}

fn lay_out(runner: &mut Runner<EmptySource>, width: f32) {
    let root = view_id(runner, "root");
    let kernel = runner.kernel_mut();
    kernel
        .compute_layout(root, Offer::definite(width, 400.0))
        .unwrap();
}

/// The width and height of each test id, to a tenth of a pixel.
fn sizes(runner: &Runner<EmptySource>, ids: &[&str]) -> Vec<(f32, f32)> {
    let tenth = |v: f32| (v * 10.0).round() / 10.0;
    ids.iter()
        .map(|id| {
            let frame = runner.kernel().node(view_id(runner, id)).unwrap().frame;
            (tenth(frame.width), tenth(frame.height))
        })
        .collect()
}

/// The sizes at `width`, the same with shared bodies and with inlined ones, and the same as
/// `by_hand`, where the sizes are written on the elements.
#[track_caller]
fn same_sizes(src: &str, by_hand: &str, width: f32, ids: &[&str]) -> Vec<(f32, f32)> {
    let shared = compiled(src, ComponentTier::Frames);
    assert_eq!(shared.component_defs.len(), 1, "one body for every call");
    let shared = sizes(&booted(&shared, width), ids);
    let inlined = compiled(src, ComponentTier::Inline);
    assert_eq!(shared, sizes(&booted(&inlined, width), ids), "inlined");
    let by_hand = compiled(by_hand, ComponentTier::Inline);
    assert_eq!(inlined.encode(), by_hand.encode(), "as written by hand");
    shared
}

const LIST: &str = r#"
style Grow
  flex = 1
  min-width = 0

component App
  state name = "Japanese"
  action rename
    name = "Japanese verbs"
  view
    column testId="root"
      row
        Title(value=name, id="title", style=[Grow])
        text "128" testId="count"
      row
        Title(value=name, id="heading")
      button "rename" testId="rename" press=rename

component Title(value: string, id: string, style: sizing?)
  view
    text value testId=id style=[style] white-space="nowrap" overflow="hidden" text-overflow="ellipsis"
"#;

#[test]
fn a_call_sizes_a_title_in_a_row_and_leaves_the_one_in_a_header() {
    const TITLE: &str = r#"white-space="nowrap" overflow="hidden" text-overflow="ellipsis""#;
    let by_hand = LIST
        .replace(
            r#"Title(value=name, id="title", style=[Grow])"#,
            &format!(r#"text name testId="title" {TITLE} flex-basis="0%" flex-grow=1 flex-shrink=1 min-width=0"#),
        )
        .replace(
            r#"Title(value=name, id="heading")"#,
            &format!(r#"text name testId="heading" {TITLE}"#),
        );
    for (width, title) in [(320.0, 291.2), (80.0, 51.2)] {
        let widths: Vec<f32> = same_sizes(LIST, &by_hand, width, &["title", "count", "heading"])
            .iter()
            .map(|(width, _)| *width)
            .collect();
        assert_eq!(widths, [title, 28.8, 76.8], "at {width}");
    }
    // The size adds no element, and a new text keeps the one there was.
    let nodes = |src| {
        let runner = booted(&compiled(src, ComponentTier::Frames), 320.0);
        fn count(runner: &Runner<EmptySource>, id: super::ViewId) -> usize {
            let children = runner.kernel().node(id).unwrap().children().to_vec();
            1 + children.iter().map(|&c| count(runner, c)).sum::<usize>()
        }
        count(&runner, view_id(&runner, "root"))
    };
    assert_eq!(nodes(LIST), nodes(&by_hand));
    let mut runner = booted(&compiled(LIST, ComponentTier::Frames), 320.0);
    let title = view_id(&runner, "title");
    let rename = view_id(&runner, "rename");
    runner.dispatch(rename, Event::Press).unwrap();
    lay_out(&mut runner, 320.0);
    assert_eq!(view_id(&runner, "title"), title);
    assert_eq!(
        sizes(&runner, &["title", "heading"]),
        [(291.2, 19.2), (134.4, 19.2)]
    );
}

const BOXES: &str = r#"
style Fill
  width = "100%"
style Half
  width = "50%"
  height = 20
style Wide(w: number)
  width = w
style Own
  width = 40
  height = 10

component App
  state n = 30
  state tall = false
  state side = "start"
  action grow
    n = n + 10
    tall = !tall
  view
    column testId="root" align-items="flex-start"
      button "grow" testId="grow" press=grow
CALLS

component Box(id: string, style: sizing?)
  view
    column testId=id PLACE
"#;

fn boxes(calls: &[&str], place: &str) -> String {
    let calls: Vec<_> = calls
        .iter()
        .enumerate()
        .map(|(i, style)| match *style {
            "" => format!("      Box(id=\"b{i}\")"),
            style => format!("      Box(id=\"b{i}\", style={style})"),
        })
        .collect();
    BOXES
        .replace("CALLS", &calls.join("\n"))
        .replace("PLACE", place)
}

#[test]
fn a_call_passes_literals_computed_numbers_and_choices() {
    let calls = [
        "[Fill]",
        "[Half]",
        "[Wide(n)]",
        "[Wide(n * 2)]",
        "[tall ? Half : Fill]",
        "[tall ? Half : none]",
        "[Fill, Half]",
        "",
    ];
    let ids = ["b0", "b1", "b2", "b3", "b4", "b5", "b6", "b7"];
    let shared = compiled(&boxes(&calls, "style=[style]"), ComponentTier::Frames);
    assert_eq!(shared.component_defs.len(), 1, "one body for every call");
    let inlined = compiled(&boxes(&calls, "style=[style]"), ComponentTier::Inline);
    for plan in [shared, inlined] {
        let mut runner = booted(&plan, 200.0);
        let before = [
            (200.0, 0.0),
            (100.0, 20.0),
            (30.0, 0.0),
            (60.0, 0.0),
            (200.0, 0.0),
            (0.0, 0.0),
            (100.0, 20.0),
            (0.0, 0.0),
        ];
        assert_eq!(sizes(&runner, &ids), before);
        let grow = view_id(&runner, "grow");
        runner.dispatch(grow, Event::Press).unwrap();
        lay_out(&mut runner, 200.0);
        let mut after = before;
        after[2].0 = 40.0;
        after[3].0 = 80.0;
        after[4] = (100.0, 20.0);
        after[5] = (100.0, 20.0);
        assert_eq!(sizes(&runner, &ids), after);
    }
}

/// A style's parameter takes a choice of literals, also under a media query, for a property that
/// no number can be computed for, and from a caller with a name like a parameter's.
#[test]
fn a_call_chooses_the_argument_of_a_style() {
    let calls = [
        r#"[Part(tall ? "100%" : "50%", 8)]"#,
        "[Place(tall ? -2 : 1, true), Half]",
    ];
    let src = boxes(&calls, "style=[style]").replace(
        "style Fill\n",
        "style Part(tall: string, h: number)\n  width = tall\n  height = h\n  @media (max-width: 600px)\n    width = \"25%\"\nstyle Place(line: number, tall: bool)\n  grid-column = tall ? line : 3\nstyle Fill\n",
    );
    for tier in [ComponentTier::Frames, ComponentTier::Inline] {
        let mut runner = booted(&compiled(&src, tier), 200.0);
        let mut check = |viewport: f64, width: f32, line: i16| {
            runner.set_viewport(viewport, 800.0).unwrap();
            lay_out(&mut runner, 200.0);
            assert_eq!(sizes(&runner, &["b0"]), [(width, 8.0)]);
            let style = runner.kernel().node(view_id(&runner, "b1")).unwrap().style;
            assert_eq!(style.rare.grid_column.start, GridLine::Line(line));
            let grow = view_id(&runner, "grow");
            runner.dispatch(grow, Event::Press).unwrap();
        };
        check(700.0, 100.0, 1);
        check(700.0, 200.0, -2);
        check(600.0, 50.0, 1);
    }
}

/// A computed size holds each argument once, whatever its conditions.
#[test]
fn a_computed_size_does_not_repeat_its_arguments() {
    let length = |count: usize| {
        let names: Vec<_> = (0..count).map(|i| format!("a{i}")).collect();
        let sum = names.join(" + ");
        let parameters = names.join(": number, ");
        let arguments = vec!["tall ? 2 : 1"; count].join(", ");
        let src = boxes(&[&format!("[Sum({arguments})]")], "style=[style]").replace(
            "style Fill\n",
            &format!("style Sum({parameters}: number)\n  width = {sum}\nstyle Fill\n"),
        );
        let plan = compiled(&src, ComponentTier::Frames);
        assert_eq!(sizes(&booted(&plan, 200.0), &["b0"]), [(count as f32, 0.0)]);
        plan.encode().len()
    };
    let [four, eight, twelve] = [4, 8, 12].map(length);
    assert!(
        twelve - eight < 2 * (eight - four),
        "{four} {eight} {twelve}"
    );
}

/// `bind` names two props by their places, which move when `style` becomes numbers.
#[test]
fn a_sized_component_keeps_its_binding() {
    let src = r#"
style Wide
  width = 120
component App
  state name = "Ada"
  view
    column testId="root" align-items="flex-start"
      Field(bind=name, style=[Wide])
      text name testId="name"
component Field(style: sizing?, label: string = "Name", value: string, edit: action(string))
  bind value = edit
  view
    column testId="field" style=[style]
      input value=value input=edit aria-label=label testId="input"
"#;
    for tier in [ComponentTier::Frames, ComponentTier::Inline] {
        let mut runner = booted(&compiled(src, tier), 200.0);
        assert_eq!(sizes(&runner, &["field"])[0].0, 120.0);
        let input = view_id(&runner, "input");
        runner
            .dispatch(input, Event::Input("Grace".into()))
            .unwrap();
        assert_eq!(text_of(&runner, "name"), "Grace");
    }
    for pair in ["style = edit", "value = style"] {
        let e = refusal(&src.replace("bind value = edit", &format!("bind {pair}")));
        assert!(
            e.message.contains("`bind` cannot name `style: sizing?`"),
            "{e}"
        );
    }
}

/// The order of CSS: a later style wins, and what the element itself writes wins over all.
#[test]
fn the_components_own_sizes_give_way_only_before_the_call() {
    for (place, sized, plain) in [
        ("style=[Own, style]", (100.0, 20.0), (40.0, 10.0)),
        ("style=[style, Own]", (40.0, 10.0), (40.0, 10.0)),
        ("style=[style] width=70", (70.0, 20.0), (70.0, 0.0)),
        ("class=Own style=[style]", (100.0, 20.0), (40.0, 10.0)),
    ] {
        let src = boxes(&["[Half]", ""], place);
        for tier in [ComponentTier::Frames, ComponentTier::Inline] {
            let runner = booted(&compiled(&src, tier), 200.0);
            assert_eq!(sizes(&runner, &["b0", "b1"]), [sized, plain], "{place}");
        }
    }
}

const MORE: &str = "
style Padded
  width = 40
  padding = 4
style Flexed
  width = 40
  flex = \"0 0 auto\"
style Tall
  height = 20
style Cap
  max-width = 30
style Fill
";

/// A call without a style, or whose condition gives none, has the size that it has when no call
/// has one.
#[test]
fn a_size_in_one_call_changes_no_other_call() {
    let select = |attrs: &str| {
        format!(
            "select testId=id value=\"m\" aria-label=\"Size\" {attrs}\n      option \"{}\" value=\"m\"",
            "wide ".repeat(20)
        )
    };
    let capped = [
        select("style=[style]"),
        select("class=(COND ? Cap : none) style=[style]"),
    ];
    let elements = [
        "column testId=id style=[style]",
        "column testId=id class=Half style=[style]",
        r#"column testId=id class=Half style=[style, COND ? Own : none]"#,
        r#"column testId=id class=Half style=[COND ? Own : none, style]"#,
        r#"column testId=id class=Own style=[style, COND ? Half : none]"#,
        r#"column testId=id class=Padded style=[style, COND ? Half : none]"#,
        r#"column testId=id class=Flexed style=[style, COND ? Half : none]"#,
        r#"progress testId=id value=0.5 aria-label="Read" style=[style]"#,
        r#"progress testId=id value=0.5 aria-label="Read" class=Tall style=[style]"#,
        r#"progress testId=id value=0.5 aria-label="Read" class=(COND ? Own : none) style=[style]"#,
        r#"progress testId=id value=0.5 aria-label="Read" style=[style, COND ? Own : none]"#,
        r#"progress testId=id aria-label="Reading" style=[style]"#,
        r#"input testId=id type="Range" value=5 min=0 max=9 aria-label="Speed" style=[style]"#,
        r#"input testId=id type="range" value=5 min=0 max=9 aria-label="Speed" class=(COND ? Own : none) style=[style]"#,
    ];
    let elements = elements.map(|element| (element, "Wide(n)"));
    let capped = capped.iter().map(|element| (element.as_str(), "Cap"));
    for (element, size) in elements.into_iter().chain(capped) {
        // A condition that inlining settles, and one that a state decides.
        for (tier, condition) in [
            (ComponentTier::Frames, r#"id == """#),
            (ComponentTier::Inline, r#"id == """#),
            (ComponentTier::Inline, "narrow"),
        ] {
            let both = |calls: &[&str]| {
                let src = boxes(calls, "")
                    .replace("column testId=id ", element)
                    .replace("COND", condition)
                    .replace("Box(id=", "Box(narrow=tall, id=")
                    .replace("Box(id: string", "Box(narrow: bool, id: string")
                    .replace("style Fill\n", MORE);
                sizes(&booted(&compiled(&src, tier), 200.0), &["b0", "b1"])
            };
            let sized = format!("[{size}]");
            let later = format!("[tall ? {size} : none]");
            let alone = both(&["", ""]);
            let beside = both(&["", &sized]);
            assert_eq!(alone[0], beside[0], "{element}");
            assert_ne!(alone[1], beside[1], "{element}");
            assert_eq!(alone, both(&["", &later]), "{element}");
        }
    }
}

/// `none` in a call's style clears the size before it, as in a list on an element.
#[test]
fn a_call_clears_a_size_with_none() {
    let src = boxes(
        &["[Maybe(false)]", "[Maybe(true)]", ""],
        "style=[Own, style]",
    )
    .replace(
        "style Fill\n",
        "style Maybe(on: bool)\n  width = on ? 80 : none\nstyle Fill\n",
    );
    for tier in [ComponentTier::Frames, ComponentTier::Inline] {
        let runner = booted(&compiled(&src, tier), 200.0);
        assert_eq!(
            sizes(&runner, &["b0", "b1", "b2"]),
            [(0.0, 10.0), (80.0, 10.0), (40.0, 10.0)]
        );
    }
}

/// A size that the component's own style hides costs its calls and its body nothing.
#[test]
fn a_hidden_size_leaves_no_number() {
    let encoded = |src: &str| compiled(src, ComponentTier::Frames).encode();
    for (sized, plain) in [
        ("style=[style, Own]", "style=[Own]"),
        ("style=[style] width=40 height=10", "width=40 height=10"),
    ] {
        let sized = boxes(&["[Half]", "[Wide(n)]"], sized);
        let plain = boxes(&["", ""], plain).replace(", style: sizing?", "");
        assert_eq!(encoded(&sized), encoded(&plain));
    }
}

/// `why` answers for the prop that the author declared.
#[test]
fn why_finds_the_style_of_a_component() {
    let src = boxes(&["[Half]"], "style=[style]");
    let file = contract_syntax::parse(&src).unwrap();
    let found = &contract::why_json(&file, "Box.style")["matches"];
    assert_eq!(found[0]["name"], "style", "{found}");
    assert_eq!(found[0]["blastRadius"][0], "Box.view", "{found}");
    assert_eq!(found.as_array().unwrap().len(), 1);
}

/// Every size that a call sets is the one written on the element.
#[test]
fn a_call_sets_each_property_that_places_a_box() {
    for size in [
        "width = \"50%\"",
        "height = 30",
        "min-width = 30",
        "min-height = 30",
        "max-width = 10",
        "max-height = 10",
        "aspect-ratio = \"2 / 1\"",
        "flex = \"2 1 30px\"",
        "flex-grow = 2",
        "flex-shrink = 0",
        "flex-basis = 30",
        "align-self = \"stretch\"",
        "grid-column = \"1 / 3\"",
        "grid-row = 2",
    ] {
        let grid = |src: String| {
            src.replace("style Fill\n", &format!("style Size\n  {size}\nstyle Fill\n"))
                .replace(
                    "column testId=\"root\" align-items=\"flex-start\"",
                    "view testId=\"root\" display=\"grid\" grid-template-columns=\"60px 60px\" justify-items=\"start\"",
                )
        };
        let sized = grid(boxes(&["[Size]", ""], "width=20 height=5 style=[style]"));
        // The element's own `width` or `height` would win over the call's.
        let own = match size.split(' ').next().unwrap() {
            "width" => "height=5",
            "height" | "aspect-ratio" => "width=20",
            _ => "width=20 height=5",
        };
        let sized = sized.replace("width=20 height=5", own);
        let written = size.replace(" = ", "=");
        let by_hand = grid(boxes(&["", ""], own))
            .replace(", style: sizing?", "")
            .replace(
                "Box(id=\"b0\")",
                &format!("column testId=\"b0\" {own} {written}"),
            )
            .replace("Box(id=\"b1\")", &format!("column testId=\"b1\" {own}"));
        let laid_out = |src: &str, tier| {
            let runner = booted(&compiled(src, tier), 200.0);
            let frame = |id| runner.kernel().node(view_id(&runner, id)).unwrap().frame;
            ["b0", "b1"].map(frame)
        };
        let expected = laid_out(&by_hand, ComponentTier::Inline);
        for tier in [ComponentTier::Frames, ComponentTier::Inline] {
            assert_eq!(laid_out(&sized, tier), expected, "{size}");
        }
        let plain = grid(boxes(&["", ""], own)).replace(", style: sizing?", "");
        let differs = compiled(&sized, ComponentTier::Inline).encode()
            != compiled(&plain, ComponentTier::Inline).encode();
        assert!(differs, "{size} reaches the plan");
    }
}

/// `flex` sets three properties, and a style after it may set one of them alone.
#[test]
fn a_flex_and_its_parts_meet_in_the_order_of_the_styles() {
    for (own, call, place, sized) in [
        ("flex = 1", "flex-grow = 3", "style=[Own, style]", 150.0),
        (
            "flex = 1",
            "flex-grow = 3",
            "class=Own style=[style]",
            150.0,
        ),
        ("flex = 1", "flex-grow = 3", "style=[style, Own]", 100.0),
        ("flex = 1", "flex-grow = 3", "style=[style] flex=1", 100.0),
        ("flex-grow = 1", "flex = 3", "style=[Own, style]", 150.0),
        ("flex-grow = 1", "flex = 3", "style=[style, Own]", 100.0),
        (
            "flex = 1",
            "flex-grow = 3",
            "style=[style, id == \"\" ? none : Own]",
            100.0,
        ),
        (
            "flex = 1",
            "flex-grow = 3",
            "style=[Own, style, id == \"\" ? Own : none]",
            150.0,
        ),
    ] {
        let src = boxes(&["[Grow]", ""], place)
            .replace("column testId=\"root\"", "row testId=\"root\"")
            .replace("      button \"grow\" testId=\"grow\" press=grow\n", "")
            .replace("  width = 40\n  height = 10\n", &format!("  {own}\n"))
            .replace(
                "style Fill\n",
                &format!("style Grow\n  {call}\nstyle Fill\n"),
            );
        for tier in [ComponentTier::Frames, ComponentTier::Inline] {
            let runner = booted(&compiled(&src, tier), 200.0);
            let widths = [(sized, 0.0), (200.0 - sized, 0.0)];
            assert_eq!(
                sizes(&runner, &["b0", "b1"]),
                widths,
                "{own}, {call}, {place}"
            );
        }
    }
}

/// Every size reaches the element at one place in the source, whatever values it takes.
#[test]
fn calls_that_set_different_kinds_of_size_share_one_body() {
    let src = boxes(&["[Middle]", "[Half]"], "style=[style]").replace(
        "style Fill\n",
        "style Middle\n  align-self = \"center\"\n  width = 80\n  max-width = \"50%\"\nstyle Fill\n",
    );
    let plan = compiled(&src, ComponentTier::Frames);
    assert_eq!(plan.component_defs.len(), 1);
    let runner = booted(&plan, 200.0);
    assert_eq!(sizes(&runner, &["b0", "b1"]), [(80.0, 0.0), (100.0, 20.0)]);
    let middle = runner.kernel().node(view_id(&runner, "b0")).unwrap().frame;
    assert_eq!(middle.x, 60.0);
}

#[test]
fn a_component_hands_the_size_on_to_the_component_it_starts_with() {
    let src = boxes(&["[Half]", ""], "style=[style]").replace(
        "component Box(id: string, style: sizing?)",
        "component Box(id: string, style: sizing?)\n  view\n    Inner(id=id, style=[Own, style])\n\ncomponent Inner(id: string, style: sizing?)",
    );
    for tier in [ComponentTier::Frames, ComponentTier::Inline] {
        let runner = booted(&compiled(&src, tier), 200.0);
        assert_eq!(sizes(&runner, &["b0", "b1"]), [(100.0, 20.0), (40.0, 10.0)]);
    }
}

#[test]
fn a_style_that_only_a_call_names_keeps_its_media_rows() {
    let src = boxes(&["[Half]"], "style=[style]").replace(
        "  width = \"50%\"\n",
        "  width = \"50%\"\n  @media (max-width: 600px)\n    width = \"25%\"\n",
    );
    let mut runner = booted(&compiled(&src, ComponentTier::Frames), 200.0);
    for (viewport, width) in [(601.0, 100.0), (600.0, 50.0)] {
        runner.set_viewport(viewport, 800.0).unwrap();
        lay_out(&mut runner, 200.0);
        assert_eq!(sizes(&runner, &["b0"]), [(width, 20.0)], "at {viewport}");
    }
}

/// The formatter compares the program before and after, wherever its words then stand.
#[test]
fn a_file_with_a_sized_component_is_formatted() {
    let tidy =
        boxes(&["[Half]"], "style=[style]") + "\npreview \"Box\":\n  Box(id=\"p\", style=[Half])\n";
    let src = tidy
        .replace("(id: string, style", "(id: string,style")
        .replace("\", style", "\",style");
    let formatted = contract_syntax::fmt::format(&src).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(formatted.matches(", style").count(), 3, "{formatted}");
}

/// Each file declares a `Wide` of its own, so a reference has to follow its own `use`.
#[test]
fn a_call_names_the_styles_its_own_file_sees() {
    let dir = super::llp1223_001::temp_dir("sizing");
    for (name, text) in [
        (
            "app.contract",
            "use Box from \"./box.contract\"\nuse Wide from \"./sizes.contract\"\ncomponent App\n  view\n    column testId=\"root\" align-items=\"flex-start\"\n      Box(id=\"b0\", style=[Wide(30)])\n      Box(id=\"b1\")\n",
        ),
        ("sizes.contract", "style Wide(w: number)\n  width = w\n"),
        (
            "box.contract",
            "style Wide(w: number)\n  width = w * 2\ncomponent Box(id: string, style: sizing?)\n  view\n    column testId=id style=[Wide(40), style]\n",
        ),
    ] {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let plan = contract::compile_path(&dir.join("app.contract")).unwrap_or_else(|e| panic!("{e}"));
    let runner = booted(&plan, 200.0);
    assert_eq!(sizes(&runner, &["b0", "b1"]), [(30.0, 0.0), (80.0, 0.0)]);

    // Beside a sized component, `style` in a list is the size that a call passes.
    let own = "style style\n  width = 1\n";
    std::fs::write(
        dir.join("sizes.contract"),
        format!("{own}style Wide(w: number)\n  width = w\n"),
    )
    .unwrap();
    let e = contract::compile_path(&dir.join("app.contract")).unwrap_err();
    assert_eq!(
        (e.id.as_str(), e.span.line),
        ("syntax-sizing-name", 1),
        "{e}"
    );
    std::fs::remove_dir_all(dir).unwrap();
    let src =
        boxes(&["[Half]"], "style=[style]").replace("style Fill\n", &format!("{own}style Fill\n"));
    assert_eq!(refusal(&src).id, "syntax-sizing-name");
    let unsized_box = boxes(&[""], "style=[style]")
        .replace("style Fill\n", &format!("{own}style Fill\n"))
        .replace(", style: sizing?", "");
    assert_eq!(
        sizes(
            &booted(&compiled(&unsized_box, ComponentTier::Frames), 200.0),
            &["b0"]
        ),
        [(1.0, 0.0)]
    );
}

/// Only `style: sizing?` names styles. An ordinary `style` prop takes any value, so a name in it
/// follows the `use` of a function, and a style of that name adds nothing to the app.
#[test]
fn an_ordinary_style_prop_takes_a_value() {
    let dir = super::llp1223_001::temp_dir("ordinary-style");
    for (name, text) in [
        (
            "app.contract",
            "use double as twice from \"./math.contract\"\nuse Bars from \"./bars.contract\"\nstyle compact\n  width = 1\n  @media (max-width: 600px)\n    width = 2\ncomponent App\n  state compact = \"small\"\n  action grow\n    compact = \"large\"\n  view\n    column testId=\"root\" align-items=\"flex-start\"\n      Bars(style=[twice(15)])\n      Badge(style=compact)\n      button \"grow\" press=grow\ncomponent Badge(style: string)\n  view\n    text style\n",
        ),
        ("math.contract", "fn double(n: number) -> number = n * 2\n"),
        (
            "bars.contract",
            "component Bars(style: number[])\n  view\n    column\n      for w, i in style key=i\n        column testId=\"b0\" width=w\n",
        ),
    ] {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let plan = contract::compile_path(&dir.join("app.contract")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(sizes(&booted(&plan, 200.0), &["b0"]), [(30.0, 0.0)]);
    assert_eq!(plan.resources.len(), 0, "no style reads the viewport");
    std::fs::remove_dir_all(dir).unwrap();
}

/// A preview is an app of its own: the app ships without the sizes that only a preview passes.
#[test]
fn a_preview_sizes_a_component_and_adds_nothing_to_the_app() {
    let src = boxes(&["[Fill]", ""], "style=[style]");
    let app = compiled(&src, ComponentTier::Frames);
    let preview = "preview \"Boxes\"\n  column\n    Box(id=\"p\", style=[STYLE])\n";
    let previewed = |style| format!("{src}\n{}", preview.replace("STYLE", style));
    let shown = previewed("Half, Wide(7)");
    let plan = compiled(&shown, ComponentTier::Frames);
    assert_eq!(app.encode(), plan.encode());
    let path = std::path::Path::new("app.contract");
    let report = contract::verify_previews_path_json(path, None, Some(&shown)).unwrap();
    assert_eq!(report["ok"], true, "{report}");
    // The preview itself has the size: at 5000 px it overflows its viewport.
    let wide = previewed("Wide(5000)");
    let overflows = |src: &str| {
        let report = contract::verify_previews_path_json(path, None, Some(src)).unwrap();
        report["previews"][0]["overflows"].as_array().unwrap().len()
    };
    assert_eq!((overflows(&shown), overflows(&wide)), (0, 1));
    // A component that only a preview draws sizes nothing for the app.
    let demo =
        |call| format!("{src}\ncomponent Demo\n  view\n    {call}\n\npreview \"Demo\"\n  Demo()\n");
    let sized = demo("Box(id=\"d\", style=[Wide(5000)])");
    let encoded = |src: &str| compiled(src, ComponentTier::Frames).encode();
    assert_eq!(encoded(&sized), encoded(&demo("Box(id=\"d\")")));
    assert_eq!(overflows(&sized), 1);
    let refused =
        previewed("Red").replace("style Fill\n", "style Red\n  color = \"red\"\nstyle Fill\n");
    assert_eq!(refusal(&refused).id, "syntax-sizing-style");
}

fn refusal(src: &str) -> contract::CompileError {
    let e = compile_at_tier(src, ComponentTier::Frames).unwrap_err();
    let inline = compile_at_tier(src, ComponentTier::Inline).unwrap_err();
    assert_eq!((&e.id, e.span), (&inline.id, inline.span));
    e
}

#[test]
fn a_call_sets_only_sizes() {
    for (style, id, says) in [
        (
            "color = \"red\"",
            "syntax-sizing-style",
            "`color` is not a size",
        ),
        (
            "padding = 4",
            "syntax-sizing-style",
            "`padding` is not a size",
        ),
        (
            "align-self = n > 1 ? align : \"center\"",
            "syntax-sizing-style",
            "`align-self` in a call's style is a literal or a choice of literals",
        ),
        (
            "width = `${n}%`",
            "syntax-sizing-style",
            "a computed `width`",
        ),
        ("width = align", "type-prop", "a computed `width`"),
    ] {
        let src = boxes(&["[Bad(n, side)]"], "style=[style]").replace(
            "style Fill\n",
            &format!("style Bad(n: number, align: string)\n  {style}\nstyle Fill\n"),
        );
        let e = refusal(&src);
        assert_eq!(e.id, id, "{style}: {e}");
        assert!(e.message.contains(says), "{style}: {e}");
    }
}

/// A component that hands its size on is a caller too.
#[test]
fn a_component_hands_on_only_sizes() {
    for list in ["[Red, style]", "[style, Red]"] {
        let src = boxes(&["[Half]"], "style=[style]")
            .replace("style Fill\n", "style Red\n  color = \"red\"\nstyle Fill\n")
            .replace(
                "component Box(id: string, style: sizing?)",
                &format!("component Box(id: string, style: sizing?)\n  view\n    Inner(id=id, style={list})\n\ncomponent Inner(id: string, style: sizing?)"),
            );
        let e = refusal(&src);
        assert_eq!(e.id, "syntax-sizing-style", "{list}: {e}");
        assert!(e.message.contains("`color` is not a size"), "{list}: {e}");
    }
}

/// A style's parameter takes its declared type from a call as it does on an element.
#[test]
fn a_style_argument_has_the_type_of_its_parameter() {
    for (style, item) in [
        ("Bad(w: number)\n  width = w", "Bad(\"50%\")"),
        ("Bad(w: number)\n  width = w", "Bad(1 + 1 ? 40 : 40)"),
        ("Bad(w: number)\n  width = w == \"-2\" ? 40 : 20", "Bad(-2)"),
        ("Bad(w: number?)\n  width = w ?? 20", "Bad(40)"),
        // A condition that a literal settles leaves the other argument checked.
        (
            "Bad(w: number, on: bool)\n  width = on ? w : 20",
            "Bad(\"50%\", false)",
        ),
    ] {
        let declared =
            |src: String| src.replace("style Fill\n", &format!("style {style}\nstyle Fill\n"));
        let call = declared(boxes(&[&format!("[{item}]")], "style=[style]"));
        let element = declared(boxes(&[""], &format!("style=[{item}]")));
        let element = element.replace(", style: sizing?", "");
        let (call, element) = (refusal(&call), refusal(&element));
        assert_eq!((&call.id, &call.message), (&element.id, &element.message));
    }
}

/// A `sizing` type that the program declares is that type, and a `class` that a component
/// passes on is its argument.
#[test]
fn a_programs_own_names_keep_their_meaning() {
    let own = "type sizing = { width: number }\ncomponent App\n  view\n    column testId=\"root\"\n      Card(style=some(sizing(width=30)))\ncomponent Card(style: sizing? = none)\n  view\n    column testId=\"b0\" width=(match style { case some(s) => s.width, case none => 10 })\n";
    for tier in [ComponentTier::Frames, ComponentTier::Inline] {
        assert_eq!(
            sizes(&booted(&compiled(&own, tier), 200.0), &["b0"]),
            [(30.0, 0.0)]
        );
    }
    let passed = boxes(&["[Half]"], "style=[style]").replace(
        "component Box(id: string, style: sizing?)",
        "component Box(id: string, style: sizing?)\n  view\n    Inner(id=id, class=\"compact\", style=[style])\n\ncomponent Inner(id: string, class: string, style: sizing?)",
    );
    for tier in [ComponentTier::Frames, ComponentTier::Inline] {
        assert_eq!(
            sizes(&booted(&compiled(&passed, tier), 200.0), &["b0"]),
            [(100.0, 20.0)]
        );
    }
}

#[test]
fn a_component_places_the_style_once_on_its_one_outer_element() {
    let view = |view: &str| {
        boxes(&["[Half]"], "").replace("    column testId=id \n", &format!("{view}\n"))
    };
    for (src, says) in [
        (view("    column testId=id"), "places it nowhere"),
        (
            view("    column testId=id\n      column style=[style]"),
            "on the one outer element",
        ),
        (
            view("    column testId=id style=[style]\n      column style=[style]"),
            "goes once",
        ),
        (
            view("    column testId=id style=[style]\n    column"),
            "on the one outer element",
        ),
        (
            view("    if id == \"b0\"\n      column testId=id style=[style]"),
            "on the one outer element",
        ),
        (
            view("    column testId=id style=[id == \"b0\" ? style : none]"),
            "as an item of its own",
        ),
    ] {
        let e = refusal(&src);
        assert_eq!(e.id, "syntax-sizing-place", "{src}: {e}");
        assert!(e.message.contains(says), "{e}");
    }
    let root = boxes(&["[Half]"], "style=[style]")
        .replace("component App\n", "component App(style: sizing?)\n")
        .replace("testId=\"root\"", "testId=\"root\" style=[style]");
    assert_eq!(refusal(&root).id, "analyze-root-props");
    let e = contract::standalone_root(&root).unwrap_err();
    assert!(e.message.contains("takes props (`style`)"), "{e}");
    let defaulted =
        boxes(&["[Half]"], "style=[style]").replace("style: sizing?)", "style: sizing? = none)");
    assert_eq!(refusal(&defaulted).id, "syntax-sizing-default");
}

/// A call cannot size a component whose author did not agree to it. The fix writes both edits
/// the author needs, and waits to be asked.
#[test]
fn a_style_for_a_component_without_the_prop_is_refused_with_both_edits() {
    for (header, element, fixed) in [
        (
            "component Box(id: string)",
            "column testId=id",
            "component Box(id: string, style: sizing?)\n  view\n    column testId=id style=[style]\n",
        ),
        (
            "component Box(\n  id: string,\n)",
            "column(testId=id)",
            "component Box(\n  id: string, style: sizing?\n)\n  view\n    column(testId=id, style=[style])\n",
        ),
        (
            "component Box\n  props\n    id: string",
            "column style=[Own] testId=id:\n      text id",
            "component Box\n  props\n    id: string\n    style: sizing?\n  view\n    column style=[Own, style] testId=id:\n      text id\n",
        ),
        (
            "component Box\n  in id: string",
            "column testId=id:\n      text id",
            "component Box\n  in id: string\n  in style: sizing?\n  view\n    column testId=id style=[style]:\n      text id\n",
        ),
        (
            "component Box",
            "column testId=id\n  props\n    id: string",
            "component Box\n  view\n    column testId=id style=[style]\n  props\n    id: string\n    style: sizing?\n",
        ),
    ] {
        let src = boxes(&["[Half]"], "")
            .replace("component Box(id: string, style: sizing?)", header)
            .replace("column testId=id \n", &format!("{element}\n"));
        let e = refusal(&src);
        assert_eq!(e.id, "type-unknown-prop", "{header}: {e}");
        assert!(e.message.contains("`Box` has no prop `style`; available props: `id`"), "{e}");
        let fixes = contract::edits::fixes_for_error(&e, "app.contract", &src);
        assert_eq!(fixes.len(), 1, "{header}: {e}");
        assert_eq!(fixes[0].applicability, FixApplicability::PossiblyWrong);
        let edits = &fixes[0].files[0].replacements;
        assert_eq!(edits.len(), 2, "{header}");
        assert!(edits[0].end <= edits[1].start, "{header}: in the order of the text");
        let mut text = src;
        for edit in edits.iter().rev() {
            text.replace_range(edit.start..edit.end, &edit.text);
        }
        assert!(text.ends_with(fixed), "{text}");
        compiled(&text, ComponentTier::Frames);
    }
}

/// A component that hands its style to one without the prop gets the refusal of a direct call.
#[test]
fn a_component_hands_its_size_only_to_one_that_takes_it() {
    let src = boxes(&["[Half]"], "").replace(
        "component Box(id: string, style: sizing?)",
        "component Box(id: string, style: sizing?)\n  view\n    Inner(id=id, style=[style])\n\ncomponent Inner(id: string)",
    );
    let e = refusal(&src);
    assert_eq!(e.id, "type-unknown-prop", "{e}");
    assert!(
        e.message.contains("declare `style: sizing?` in `Inner`"),
        "{e}"
    );
}

/// The fix edits the component that the call means. A component of the same name in the caller's
/// file is another one.
#[test]
fn a_call_to_an_imported_component_offers_no_edit_of_a_local_one() {
    let dir = super::llp1223_001::temp_dir("sizing-fix");
    let app = "use Box as RemoteBox from \"./box.contract\"\nstyle Half\n  width = \"50%\"\ncomponent App\n  view\n    column\n      Box()\n      RemoteBox(style=[Half])\ncomponent Box\n  view\n    column height=1\n";
    std::fs::write(dir.join("app.contract"), app).unwrap();
    let remote = "component Box\n  view\n    column height=2\n";
    std::fs::write(dir.join("box.contract"), remote).unwrap();
    let e = contract::compile_path(&dir.join("app.contract")).unwrap_err();
    assert_eq!(e.id, "type-unknown-prop", "{e}");
    assert!(
        e.message.contains("declare `style: sizing?` in `Box`"),
        "{e}"
    );
    let fixes = contract::edits::fixes_for_error(&e, "app.contract", app);
    assert!(fixes.is_empty(), "{fixes:?}");
    // A file that the app imports gets the edits for its own component.
    let remote = "style Half\n  width = \"50%\"\ncomponent Box\n  view\n    Tile(style=[Half])\ncomponent Tile\n  view\n    column height=2\n";
    std::fs::write(dir.join("box.contract"), remote).unwrap();
    let app = "use Box from \"./box.contract\"\ncomponent App\n  view\n    column\n      Box()\n";
    std::fs::write(dir.join("app.contract"), app).unwrap();
    let e = contract::compile_path(&dir.join("app.contract")).unwrap_err();
    let fixes = contract::edits::fixes_for_error(&e, "box.contract", remote);
    assert_eq!(fixes.len(), 1, "{e}");
    std::fs::remove_dir_all(dir).unwrap();
}
