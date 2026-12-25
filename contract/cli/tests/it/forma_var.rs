//! @ref LLP 1153 D6 — `var(--name)` is the token `name`: it compiles to the
//! plan the name compiles to, for a colour, a length, a number, a type, a
//! family, a box and a text shadow, a duration and an easing; a name the
//! design lacks is refused naming the tokens the row could take, fallback or
//! not, in a row or where a component's argument carries it to one (a
//! `fn`'s result and a `derive`'s value name a token as an argument does); a
//! `var()` whose name data completes is the name it makes; a fallback is
//! warned once; a token of another kind is refused as its name is.

use std::path::PathBuf;

fn app(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("exact3-var-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (file, text) in files {
        std::fs::write(dir.join(file), text).unwrap();
    }
    dir.join("app.contract")
}

const DESIGN: &str = "forma t\n\naxes\n  density = regular | compact\n\ntheme\n  ink = light-dark(#111111, #eeeeee)\n    when density=compact: light-dark(#222222, #dddddd)\n  paper = #ffffff  scheme=fixed\n  space.row = 12px\n    when density=compact: 8px\n  card.min = 9.5rem\n  faded: number = 0.5\n  type.body = -exact-body/1.35 \"InterVariable\"\n  face = \"InterVariable\", system-ui\n  shadow.card: box-shadow = 0 1px 3px ink\n  glow: text-shadow = 0 0 2px #ff0000\n  duration.fast = 150ms\n  easing.standard = cubic-bezier(0.2, 0, 0, 1)\n";

/// One view, its tokens spelled by `t`: as the token's name, or as `var()`.
fn view(t: &dyn Fn(&str) -> String) -> String {
    format!(
        "keyframes appear\n  from opacity=0\n  to opacity=1\n\nstyle Card\n  background-color=\"{paper}\"\n\nfn tint(on: bool) -> string = on ? \"{ink}\" : \"{paper}\"\n\ncomponent App\n  state on = true\n  derive shade = on ? \"{paper}\" : \"{ink}\"\n  view\n    column class=Card padding=\"{row}\" color=\"{ink}\" box-shadow=\"{shadow}\" transition=\"opacity {fast} {ease}\"\n      text \"a\" font=\"{body}\" opacity=\"{faded}\" border=\"1px solid {ink}\" text-shadow=\"{glow}\"\n      text \"b\" font-family=\"{face}\" animation=\"appear {fast}\"\n      Badge(tint=\"{ink}\")\n      text \"d\" color=tint(on) background-color=shade\n\ncomponent Badge\n  props\n    tint: string\n  view\n    text \"c\" color=tint\n",
        paper = t("paper"),
        row = t("space.row"),
        ink = t("ink"),
        shadow = t("shadow.card"),
        fast = t("duration.fast"),
        ease = t("easing.standard"),
        glow = t("glow"),
        body = t("type.body"),
        faded = t("faded"),
        face = t("face"),
    )
}

#[test]
fn a_var_compiles_to_the_plan_its_name_does() {
    let named = app(
        "named",
        &[
            ("app.forma", DESIGN),
            ("app.contract", &view(&|n| n.to_string())),
        ],
    );
    let var = app(
        "var",
        &[
            ("app.forma", DESIGN),
            ("app.contract", &view(&|n| format!("var(--{n})"))),
        ],
    );
    let named = contract::compile_path(&named).unwrap_or_else(|e| panic!("{e}"));
    let var = contract::compile_path(&var).unwrap_or_else(|e| panic!("{e}"));
    // The varying colour and length are kept as tokens, read by the rows.
    let kept: Vec<&str> = var.theme.iter().map(|t| var.str(t.name)).collect();
    assert!(
        kept.contains(&"ink") && kept.contains(&"space.row"),
        "{kept:?}"
    );
    assert!(named.encode() == var.encode(), "the plans differ");
    // An inline `theme`, the design a source text has, is named the same way.
    let inline = |ink: &str| {
        let src = format!("theme\n  brand = \"#c8102e\"\n\ncomponent App\n  view\n    text \"a\" color=\"{ink}\"\n");
        contract::compile(&src)
            .unwrap_or_else(|e| panic!("{e}"))
            .encode()
    };
    assert!(
        inline("brand") == inline("VAR( --brand )"),
        "the inline plans differ"
    );
}

/// A `var()` whose name data completes, the whole of a template, is the name
/// that template makes, which the runtime reads against the design: in a
/// row, a `fn`'s result and a `derive`, as `type-${t}` is.
#[test]
fn a_var_whose_name_data_completes_is_that_name() {
    const TYPES: &str = "forma t\n\ntheme\n  type-fire = #c2410c  scheme=fixed\n  type-water = #2a5fc4  scheme=fixed\n";
    let plan = |label: &str, tint: &str| {
        let view = format!("fn tint(t: string) -> string = `{tint}`\n\ncomponent App\n  state t = \"fire\"\n  derive shade = `{tint}`\n  view\n    column\n      text \"a\" color=tint(t) background-color=shade\n      text \"b\" border-color=`{tint}`\n");
        let dir = app(label, &[("app.forma", TYPES), ("app.contract", &view)]);
        contract::compile_path(&dir)
            .unwrap_or_else(|e| panic!("{e}"))
            .encode()
    };
    assert!(
        plan("completed-name", "type-${t}") == plan("completed-var", "var(--type-${t})"),
        "the plans differ"
    );
}

#[test]
fn a_name_the_design_lacks_is_refused_naming_the_tokens_of_its_kind() {
    let path = app(
        "unknown",
        &[
            ("app.forma", DESIGN),
            ("app.contract", "component App\n  view\n    column color=\"var(--inc)\" padding=\"var(--space.rows, 4px)\"\n      text \"a\" background-color=\"var(--surface-card)\"\n      text \"b\" border=\"1px solid var(--line)\" color=\"var(--exact-label)\"\n"),
        ],
    );
    let Err(all) = contract::compile_path_all(&path, false) else {
        panic!("compiled");
    };
    let at = |what: &str| {
        all.iter()
            .find(|e| e.message.contains(what))
            .unwrap_or_else(|| panic!("no refusal names {what}: {all:#?}"))
    };
    let colour = at("`--inc`");
    assert_eq!(colour.id, "forma-unknown-token");
    assert!(
        colour
            .message
            .contains("its colour tokens are `ink`, `paper`")
            && !colour.message.contains("space.row")
            && !colour.message.contains("fallback"),
        "{}",
        colour.message
    );
    // A fallback does not save a misspelt name; a length row lists lengths.
    let length = at("`--space.rows`");
    assert_eq!(length.id, "forma-unknown-token");
    assert!(
        length.message.contains("its length tokens are `space.row`")
            && length.message.contains("the fallback is not used"),
        "{}",
        length.message
    );
    // A shorthand lists every kind it takes; a role is named bare.
    assert!(at("`--line`").message.contains("colour or length tokens"));
    assert!(
        at("`--exact-label`")
            .message
            .contains("`-exact-label` is a role"),
        "{all:#?}"
    );
    // Each refusal is said once, and nothing else of its row.
    assert_eq!(all.len(), 5, "{all:#?}");
    // A source text with no design says where tokens come from.
    let e = contract::compile("component App\n  view\n    text \"a\" color=\"var(--ink, #111)\"\n")
        .unwrap_err();
    assert_eq!(e.id, "forma-unknown-token");
    assert!(
        e.message.contains("this app has no design") && e.message.contains("forma import css"),
        "{}",
        e.message
    );
}

#[test]
fn a_name_the_design_lacks_is_refused_where_an_argument_carries_it_to_a_row() {
    for tint in ["var(--missing, #000)", "var(--missing)"] {
        let view = format!("component App\n  view\n    column\n      Badge(tint=\"{tint}\")\n\ncomponent Badge\n  props\n    tint: string\n  view\n    text \"c\" color=tint\n");
        let path = app("carried", &[("app.forma", DESIGN), ("app.contract", &view)]);
        let e = contract::compile_path(&path).unwrap_err();
        assert_eq!(e.id, "forma-unknown-token", "{tint}: {e}");
        assert!(
            e.message.contains("its colour tokens are `ink`, `paper`"),
            "{tint}: {}",
            e.message
        );
    }
    // An argument no style row reads is text, left as written.
    let view = "component App\n  view\n    column\n      Label(words=\"var(--missing)\")\n\ncomponent Label\n  props\n    words: string\n  view\n    text words\n";
    let path = app("text", &[("app.forma", DESIGN), ("app.contract", view)]);
    contract::compile_path(&path).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn a_fallback_is_ignored_and_warned_once() {
    let path = app(
        "fallback",
        &[
            ("app.forma", DESIGN),
            ("app.contract", "component App\n  view\n    column color=\"var(--ink, #000)\" padding=\"var(--space.row, 4px)\"\n      box --ink=\"red\"\n      text \"a\" border=\"1px solid var(--ink, rgb(0 0 0))\"\n"),
        ],
    );
    let (result, warnings) = contract::compile_path_all_warned(&path, false);
    result.unwrap_or_else(|e| panic!("{e:#?}"));
    let said: Vec<_> = warnings
        .iter()
        .filter(|w| w.id == "forma-var-fallback")
        .collect();
    assert_eq!(said.len(), 1, "{warnings:#?}");
    assert!(
        said[0]
            .message
            .starts_with("`var(--ink, #000)`: `ink` is a token of the design")
            && said[0].message.contains("2 other `var()`s"),
        "{}",
        said[0].message
    );
    // A design that does not parse fails the build; no fallback is said to
    // name one of its tokens.
    let path = app(
        "unparsed",
        &[
            ("app.forma", "forma t\n\ntheme\n  ink #111111\n"),
            (
                "app.contract",
                "component App\n  view\n    text \"a\" color=\"var(--typo, red)\"\n",
            ),
        ],
    );
    let (result, warnings) = contract::compile_path_all_warned(&path, false);
    let Err(all) = result else {
        panic!("compiled");
    };
    assert!(all.iter().any(|e| e.id.starts_with("forma-")), "{all:#?}");
    assert!(
        !warnings.iter().any(|w| w.id == "forma-var-fallback"),
        "{warnings:#?}"
    );
}

#[test]
fn a_token_of_another_kind_is_refused_as_its_name_is() {
    let refused = |name: &str, view: &str| {
        let path = app(name, &[("app.forma", DESIGN), ("app.contract", view)]);
        contract::compile_path(&path).unwrap_err()
    };
    let e = refused(
        "length-in-colour",
        "component App\n  view\n    column color=\"var(--space.row)\"\n      text \"a\"\n",
    );
    assert_eq!(e.id, "forma-kind", "{e:?}");
    assert!(e.message.contains("takes a colour"), "{}", e.message);
    let e = refused(
        "colour-in-length",
        "component App\n  view\n    column padding=\"var(--ink)\"\n      text \"a\"\n",
    );
    assert_eq!(e.id, "forma-kind", "{e:?}");
}

/// A length token in a grid track list is its value, as a browser writes in
/// a `var()` before it parses the tracks; a token that varies by app mode is
/// no track.
#[test]
fn a_length_token_in_grid_tracks_is_its_value() {
    let grid = |tracks: &str| {
        let path = app(
            "grid",
            &[
                ("app.forma", DESIGN),
                ("app.contract", &format!("component App\n  view\n    view display=\"grid\" grid-template-columns=\"{tracks}\"\n      text \"a\"\n")),
            ],
        );
        contract::compile_path(&path)
            .map(|p| p.encode())
            .map_err(|e| e.to_string())
    };
    let written = b"repeat(auto-fill, minmax(min(100%, 9.5rem), 1fr))";
    for tracks in [
        "repeat(auto-fill, minmax(min(100%, var(--card.min)), 1fr))",
        "repeat(auto-fill, minmax(min(100%, card.min), 1fr))",
    ] {
        let plan = grid(tracks).unwrap_or_else(|e| panic!("{tracks}: {e}"));
        assert!(
            plan.windows(written.len()).any(|w| w == written),
            "{tracks}"
        );
    }
    let varies = grid("repeat(2, var(--space.row))").unwrap_err();
    assert!(
        varies.contains("with one value in every app mode"),
        "{varies}"
    );
}

/// A length token inside `calc()`, `min()`, `max()` or `clamp()` is read
/// where the row is drawn, as a `var()` there is: a `rem` token, and one
/// that varies by app mode, compile.
#[test]
fn a_length_token_in_a_math_function_compiles() {
    for (i, margin) in [
        "calc(var(--space.row) * -1)",
        "calc(space.row * -1)",
        "max(var(--card.min), 50%)",
        "clamp(4px, calc(100% - 2 * var(--card.min)), 40rem)",
    ]
    .into_iter()
    .enumerate()
    {
        let path = app(
            &format!("math-{i}"),
            &[
                ("app.forma", DESIGN),
                ("app.contract", &format!("component App\n  view\n    column margin-top=\"{margin}\"\n      text \"a\"\n")),
            ],
        );
        if let Err(e) = contract::compile_path(&path) {
            panic!("{margin}: {e}");
        }
    }
}

#[test]
fn missing_dotted_measures_name_the_authored_value() {
    for row in [
        "width=\"space.missing\"",
        "padding=\"0 space.missing\"",
        "width=\"calc(space.missing + 1px)\"",
        "grid-template-columns=\"space.missing 1fr\"",
        "flex=\"1 space.missing\"",
        "width=false ? \"4px\" : \"space.missing\"",
        "opacity=\"number.missing\"",
    ] {
        let source = format!("component App\n  view\n    column {row}\n      text \"ok\"\n");
        let path = app(
            "missing-measure",
            &[("app.contract", &source), ("app.forma", DESIGN)],
        );
        let error = contract::compile_path(&path).err().unwrap();
        assert_eq!(error.id, "forma-unknown-token", "{row}: {error}");
        let value = row.split('"').rev().nth(1).unwrap();
        assert!(error.message.contains(value), "{row}: {error}");
    }
    for (value, expected) in [
        ("calc(space.missing + )", "lower-attr-value"),
        ("3space.missing", "lower-attr-value"),
        ("var(--absent)", "forma-unknown-token"),
        ("ink", "forma-kind"),
    ] {
        let source =
            format!("component App\n  view\n    column width=\"{value}\"\n      text \"ok\"\n");
        let path = app(
            "invalid-measure",
            &[("app.contract", &source), ("app.forma", DESIGN)],
        );
        assert_eq!(
            contract::compile_path(&path).err().unwrap().id,
            expected,
            "{value}"
        );
    }
}

#[test]
fn substitution_never_fuses_a_variable_with_an_adjacent_identifier() {
    let design = "forma t\n\ntheme\n  pane.primary = #223344\n  pane.primary.stripe = #556677\n  pane.primary2 = #112233\n";
    for attr in ["var(--pane.primary).stripe", "var(--pane.primary)2"] {
        let src = format!("component App\n  view\n    text \"ok\" color=\"{attr}\"\n");
        let path = app("adjacent", &[("app.contract", &src), ("app.forma", design)]);
        assert!(contract::compile_path(&path).is_err(), "{attr}");
    }
}

#[test]
fn indent_keywords_are_whole_words() {
    for name in ["indent.hanging", "indent.each-line"] {
        let design = format!("forma t\n\ntheme\n  {name} = 12px\n");
        let src = format!("component App\n  view\n    text \"ok\" text-indent=\"{name}\"\n");
        let path = app(
            "indent-token",
            &[("app.contract", &src), ("app.forma", &design)],
        );
        contract::compile_path(&path).unwrap_or_else(|e| panic!("{e}"));
    }
    for value in ["12px hanging", "12px each-line"] {
        let src = format!("component App\n  view\n    text \"ok\" text-indent=\"{value}\"\n");
        assert!(contract::compile(&src).is_err());
    }
}

#[test]
fn a_bad_synthetic_colour_reports_once_per_source_location() {
    let src = "component App\n  view\n    column\n      text \"one\" color=\"light-dark(ink, missing.one)\"\n      text \"two\" color=\"light-dark(paper, missing.two)\"\n";
    let path = app(
        "synthetic-errors",
        &[("app.contract", src), ("app.forma", DESIGN)],
    );
    let errors = contract::compile_path_all(&path, false).err().unwrap();
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(errors.iter().all(|e| e.id == "forma-unknown-token"));
    assert!(errors.iter().any(|e| e.message.contains("missing.one")));
    assert!(errors.iter().any(|e| e.message.contains("missing.two")));
}

#[test]
fn composite_variables_reach_style_bindings() {
    let build = |ink: &str| {
        let src = format!(
            r#"fn lift(active: bool) -> string = active ? "0 1px 2px {ink}" : "none"

component App
  state raised = true
  state shadow = "0 2px 3px {ink}"
  derive edge = "0 3px 4px {ink}"
  derive edge2 = raised ? edge : "none"
  action liftMore
    shadow = "0 4px 5px {ink}"
  view
    column box-shadow=edge2
      text "fn" box-shadow=lift(raised)
      button press=liftMore box-shadow=shadow
        text "state"
"#
        );
        let path = app(
            "bound-shadow",
            &[("app.contract", &src), ("app.forma", DESIGN)],
        );
        contract::compile_path(&path)
    };
    let named = build("ink").unwrap();
    let var = build("var(--ink)").unwrap();
    assert_eq!(named.encode(), var.encode());
    assert_eq!(
        build("var(--missing)").err().unwrap().id,
        "forma-unknown-token"
    );
}

#[test]
fn sharing_a_composite_variable_with_text_preserves_its_spelling() {
    let src = "component App\n  derive shadow = \"0 1px 2px var(--ink)\"\n  view\n    text shadow box-shadow=shadow\n";
    let path = app("also-text", &[("app.contract", src), ("app.forma", DESIGN)]);
    let plan = contract::compile_path(&path).unwrap();
    let bytes = plan.encode();
    for value in ["0 1px 2px ink", "0 1px 2px var(--ink)"] {
        assert!(
            bytes.windows(value.len()).any(|w| w == value.as_bytes()),
            "{value}"
        );
    }
}

#[test]
fn element_custom_properties_cost_no_native_plan_bytes() {
    let source = r#"component App:
  state progress = 42
  view:
    column:
      box:
        text progress
      box width="4px" height="3px"
      Meter(progress=42)
      Meter(progress=75)
component Meter:
  props:
    progress: number
  view:
    column
"#;
    let declared = source
        .replace(
            "box:",
            "box --slider-progress=`${progress}%` --2-axis=2 --unused=none:",
        )
        .replace("    column\n", "    column --progress=progress\n")
        .replace("4px", "var(--slider-progress, 4px)")
        .replace("3px", "var(--progress, 3px)");
    let app = crate::diagnostics::App::new("element-properties");
    let path = app.write("app.contract", &declared);
    let mut session = contract::CompileSession::default();
    for host in ["ios", "macos", "android", "linux", "web"] {
        session
            .check_target(&path, Some(host), &mut Default::default())
            .unwrap();
    }
    let bytes = |target| {
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(&path, target).unwrap()
        else {
            unreachable!()
        };
        plan.encode()
    };
    let native = ["ios", "macos", "android", "linux", "windows"].map(|host| (host, bytes(host)));
    let web = bytes("web");
    app.write("app.contract", source);
    for (host, plan) in native {
        assert_eq!(plan, bytes(host), "{host}");
    }
    assert_ne!(web, bytes("web"));
}

#[test]
fn custom_property_nesting_is_bounded() {
    let compile = |n| {
        let value = format!("{}red{}", "(".repeat(n), ")".repeat(n));
        contract::compile(&format!(
            "component App:\n  view:\n    box --ink=\"{value}\"\n"
        ))
    };
    compile(64).unwrap();
    let e = compile(65).unwrap_err();
    assert!(
        e.message.contains("--ink") && e.message.contains("64"),
        "{e}"
    );
}

#[test]
fn registered_insets_remain_style_rows() {
    contract::compile(
        r#"style Padding:
  --exact-safe-area-inset-top="8px"
component App:
  view:
    box class=Padding:
      @media (min-width: 700px):
        --exact-safe-area-inset-bottom="0px"
"#,
    )
    .unwrap();
}

#[test]
fn custom_property_refusals_name_the_declaration_and_remedy() {
    for (name, value, hint) in [
        ("--exact-a", "1", "reserved"),
        ("--route-width", "1", "reserved"),
        ("--sheet-width", "1", "reserved"),
        ("--sheet-height", "1", "reserved"),
        ("--sheet-clear", "1", "reserved"),
        ("--sheet-side", "1", "reserved"),
        ("--sheet-end", "1", "reserved"),
        ("--x-a", "2", "reserved"),
        ("--Name", "1", "lowercase"),
        ("--", "1", "name after"),
        ("--bool", "true", "value ? 1 : 0"),
        ("--flag", "some(false)", "value ? 1 : 0"),
        ("--ink", r#""red;position:fixed""#, "one CSS value"),
        ("--ink", r#"some("red;position:fixed")"#, "one CSS value"),
        ("--ink", r#"(flag ? "red;" : "blue")"#, "one CSS value"),
        ("--ink", r#"(flag ? none : some("red;"))"#, "one CSS value"),
        (
            "--ink",
            r#"(match some(flag) { case some(x) => "red;", case none => "blue" })"#,
            "one CSS value",
        ),
        ("--ink", r#""red!important""#, "one CSS value"),
        ("--ink", r#""red}""#, "one CSS value"),
        ("--ink", r#""foo(""#, "one CSS value"),
        ("--ink", r#""foo(])""#, "one CSS value"),
        ("--ink", r#""'abc""#, "one CSS value"),
        ("--ink", r#""a<b""#, "one CSS value"),
    ] {
        let source =
            format!("component App:\n  state flag = false\n  view:\n    box {name}={value}\n");
        let e = contract::compile(&source).unwrap_err();
        assert!(e.message.contains(name) && e.message.contains(hint), "{e}");
    }
    for source in [
        "style Card:\n  --ink=1\ncomponent App:\n  view:\n    box class=Card\n",
        "component App:\n  view:\n    box:\n      :hover:\n        --ink=1\n",
        "component App:\n  view:\n    dialog:\n      ::backdrop:\n        --ink=1\n",
        "component App:\n  view:\n    box:\n      @media (min-width: 700px):\n        --ink=1\n",
    ] {
        let e = contract::compile(source).unwrap_err();
        assert!(
            e.message.contains("--ink") && e.message.contains("on the element"),
            "{e}"
        );
    }
}

#[test]
fn custom_property_literals_are_checked_in_components_and_enum_matches() {
    let unused =
        "component App:\n  view:\n    box\ncomponent Other:\n  view:\n    box --ink=some(false)\n";
    for (attr, hint) in [
        ("--Name=1", "lowercase"),
        ("--ink=\"red;\"", "one CSS value"),
    ] {
        let svg = unused.replace("box --ink=some(false)", &format!("svg {attr}"));
        let Err(e) = contract::compile(&svg) else {
            panic!("accepted {svg}")
        };
        assert!(e.message.contains(hint), "{e}");
    }
    let e = contract::compile(unused).unwrap_err();
    assert!(
        e.message.contains("--ink") && e.message.contains("value ? 1 : 0"),
        "{e}"
    );
    for source in [
        "component App:\n  view:\n    box\ncomponent Other:\n  view:\n    box --ink=\"red;\"\n",
        "component App:\n  state n = 3\n  view:\n    Cell(score=n * 2)\ncomponent Cell:\n  props:\n    score: number\n  view:\n    box --ink=(score > 0 && score < 10 ? \"red;\" : \"blue\")\n",
        "enum Mark = Small | Large\ncomponent App:\n  state mark = Mark.Small\n  view:\n    box --ink=(match mark { case Small => \"a;b\", case Large => \"blue\" })\n",
    ] {
        let Err(e) = contract::compile(source) else { panic!("accepted {source}") };
        assert!(e.message.contains("--ink") && e.message.contains("one CSS value"), "{e}");
    }
}

#[test]
fn scoped_vars_report_typos_cycles_and_sibling_declarations() {
    let source = |attrs: &str, width: &str| {
        format!(
            "component App\n  view\n    column\n      box {attrs}\n      box width=\"{width}\"\n"
        )
    };
    let declaration = r#"--slider-progress="42%""#;
    let typo = contract::compile(&source(declaration, "var(--slider-progres)")).unwrap_err();
    assert!(typo.message.contains("--slider-progress"), "{typo}");
    let sibling = contract::compile(&source(declaration, "var(--slider-progress)")).unwrap_err();
    assert!(sibling.message.contains("line 4"), "{sibling}");
    let cycle = contract::compile(
        "component App\n  view\n    box --a=\"var(--b)\" --b=\"var(--a)\" width=\"var(--a)\"\n",
    )
    .unwrap_err();
    assert!(cycle.message.contains("cycle"), "{cycle}");
}

#[test]
fn scoped_vars_cross_files_and_keep_the_declaration_scope() {
    let path = app(
        "scoped",
        &[
            (
                "app.contract",
                r##"use Grid from "./grid.contract"
theme
  ink = "#123456"
component App
  state dragging = true
  view
    column --image-cropper-dragging=`${dragging ? 1 : 0}px`
      Grid()
      box --ink="#334455" --copy="var(--ink)"
        column --ink="#000000" background-color="var(--copy)"
          Grid()
      box background-color="var(--ink)"
"##,
            ),
            (
                "grid.contract",
                r#"component Grid
  view
    column width="var(--image-cropper-dragging)"
      box width="clamp(0px, min(2px, max(1px, var(--image-cropper-dragging))), 5px)"
"#,
            ),
        ],
    );
    for host in ["ios", "macos", "linux", "windows", "android", "web"] {
        contract::compile_path_ported_for_target(&path, host)
            .unwrap_or_else(|e| panic!("{host} {e:?}"));
    }
}

#[test]
fn scoped_vars_follow_aliases_before_shadowing_and_clear_missing_rows() {
    let source = r#"component App:
  view:
    column --a="18px" --alias="var(--a)":
      box --a="5px" --missing=none width="var(--missing, var(--alias))" height="var(--missing)"
"#;
    let literal = source
        .replace("var(--missing, var(--alias))", "18px")
        .replace("var(--missing)", "unset");
    assert_eq!(
        contract::compile(source).unwrap().encode(),
        contract::compile(&literal).unwrap().encode()
    );
    let cycle = source.replace("--alias=\"var(--a)\"", "--alias=\"var(--a, var(--alias))\"");
    assert!(contract::compile(&cycle)
        .unwrap_err()
        .message
        .contains("cycle"));
    let number = r#"component App
  state active = true
  view
    box --a=(active ? some(0.5) : none) opacity="var(--a, 0.8)"
"#;
    contract::compile(number).unwrap();
}

#[test]
fn scoped_vars_require_an_element_outside_media_and_keyframes() {
    for source in [
        "component App:\n  view:\n    column --a=0.5:\n      @media (min-width: 700px):\n        opacity=\"var(--a)\"\n",
        "keyframes fade\n  from opacity=\"var(--a)\"\n  to opacity=1\ncomponent App\n  view\n    box --a=0.5 animation=\"fade 1s\"\n",
    ] {
        let error = contract::compile(source).unwrap_err();
        assert!(error.message.contains("@media") || error.id == "forma-unknown-token", "{error}");
    }
}

#[test]
fn scoped_vars_in_bindings_need_a_style_row_even_with_a_token() {
    let source = "component App\n  derive w = \"var(--size)\"\n  view\n    column --size=\"10px\"\n      box width=w\n";
    for app in [
        source.to_owned(),
        source.replace("derive", "state"),
        "component App\n  state w = some(\"var(--size)\")\n  view\n    box --size=\"10px\" width=(match w { case some(x) => x, case none => \"5px\" })\n".into(),
        "fn pick() -> string = \"var(--size)\"\ncomponent App\n  view\n    box --size=\"10px\" width=pick()\n".into(),
        "component App\n  view\n    column --size=\"10px\"\n      Child(w=\"var(--size)\")\ncomponent Child(w: string)\n  state kept = w\n  view\n    box width=kept\n".into(),
        "component App\n  state w = \"var(--size)\"\n  view\n    column --size=\"10px\"\n      Child(w=w)\ncomponent Child(w: string)\n  view\n    box width=w\n".into(),
        "component App\n  state w = \"var(--size)\"\n  view\n    column --size=\"10px\" --copy=w\n      box width=\"var(--copy)\"\n".into(),
        "component App\n  view\n    column --size=\"10px\"\n      let w = \"var(--size)\"\n      box width=w\n".into(),
        "component App\n  view\n    column --size=\"10px\"\n      for w in [\"var(--size)\"] key=w\n        box width=w\n".into(),
        "fn same(w: string) -> string = w\ncomponent App\n  view\n    column --size=\"10px\"\n      Child(w=\"var(--size)\")\ncomponent Child(w: string)\n  view\n    box width=same(w)\n".into(),
    ] {
        for theme in ["", "theme\n  size = \"42px\"\n"] {
            let error = contract::compile(&format!("{theme}{app}")).unwrap_err();
            assert!(error.message.contains("--size") && error.message.contains("style row"), "{error}");
        }
    }
}

#[test]
fn scoped_vars_in_computed_declarations_need_a_string_literal_for_a_style_row() {
    for value in [
        r#"(flag ? "var(--a)" : "20px")"#,
        r#"some("var(--a)")"#,
        r#"`${flag ? "var(--a)" : "20px"}`"#,
    ] {
        let source = format!("component App\n  state flag = true\n  view\n    box --a=\"10px\" --b={value}\n      box --a=\"55px\" width=\"var(--b)\"\n");
        let error = contract::compile(&source).unwrap_err();
        assert!(
            error.message.contains("--b") && error.message.contains("string literal"),
            "{error}"
        );
        contract::compile(source.split("      box").next().unwrap()).unwrap();
    }
}

#[test]
fn scoped_vars_cross_repeated_wrappers() {
    let uses = "      Outer()\n".repeat(8);
    let source = format!("component App\n  view\n    column --size=\"10px\"\n{uses}component Outer\n  view\n    column\n      Inner()\ncomponent Inner\n  view\n    column width=\"var(--size)\"\n");
    contract::compile(&source).unwrap();
}

#[test]
fn scoped_vars_in_enum_results_resolve_in_the_style_row() {
    let source = r#"enum Mark = Small | Large
component App
  state mark = Mark.Small
  view
    column --size="10px"
      box width=(match mark { case Small => "var(--size)", case Large => "18px" })
"#;
    assert_eq!(
        contract::compile(source).unwrap().encode(),
        contract::compile(&source.replace("var(--size)", "10px"))
            .unwrap()
            .encode()
    );
}

#[test]
fn scoped_vars_leave_text_that_no_style_row_uses() {
    let source = r##"fn name() -> string = "var(--ink)"
component App
  state hint = "var(--ink)"
  state shown = ""
  derive label = `use ${hint}`
  derive size = hint == "var(--ink)" ? "4px" : "8px"
  action show
    shown = "var(--ink)"
  view
    column --ink="#334455"
      text hint
      text label
      text name()
      text shown
      box width=size
      button "Show" press=show
      Badge()
      Badge(tint="red")
component Badge(tint: string = "var(--ink)", on: bool = true):
  view:
    box --badge=(on ? tint : "blue"):
      text tint
"##;
    let app = crate::diagnostics::App::new("scoped-text");
    let plans = [source.to_owned(), source.replace("--ink=", "--other=")].map(|text| {
        let path = app.write("app.contract", &text);
        contract::compile_path_ported_for_target(&path, "web").unwrap();
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(&path, "linux").unwrap()
        else {
            unreachable!()
        };
        plan.encode()
    });
    assert_eq!(plans[0], plans[1]);
}
