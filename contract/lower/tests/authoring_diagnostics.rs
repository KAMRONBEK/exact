//! Regression tests for actionable Contract authoring diagnostics (`P13`, `LLP 1116.014`).

fn compile_err(src: &str) -> (String, String) {
    let file = contract_syntax::parse(src).expect("parse");
    let checked = match contract_types::check(&file, contract_lower::tags::style) {
        Ok(c) => c,
        Err(e) => return (e.id.to_string(), e.message),
    };
    let analysis = contract_analyze::check(&checked).expect("analyze");
    let e = contract_lower::lower(&checked, &analysis, None).unwrap_err();
    (e.id.to_string(), e.message)
}

#[test]
fn click_tap_and_css_attr_hints_name_the_repair() {
    for bad in ["click", "on-click", "tap", "onTap", "on-tap"] {
        let src = format!(
            "component App:\n  state n = 0\n  action go:\n    n = n + 1\n  view:\n    button \"Go\" {bad}=go\n"
        );
        let (id, msg) = compile_err(&src);
        assert_eq!(id, "lower-unknown-attr", "{bad}: {msg}");
        assert!(
            msg.contains("is `press` here"),
            "expected press hint for `{bad}`, got: {msg}"
        );
    }

    let (id, msg) =
        compile_err("component App:\n  view:\n    column padding-x=12:\n      text \"Hi\"\n");
    assert_eq!(id, "lower-unknown-attr");
    assert!(
        msg.contains("`padding-inline`")
            && msg.contains("`padding-left`")
            && msg.contains("`padding-right`"),
        "expected padding-inline + left/right hint for padding-x, got: {msg}"
    );

    let (id, msg) =
        compile_err("component App:\n  view:\n    text \"Hi\" word-break=\"break-all\"\n");
    assert_eq!(id, "lower-unknown-attr");
    assert!(
        msg.contains("overflow-wrap=\"break-word\"") && msg.contains("word-break: break-all"),
        "expected honest overflow-wrap hint for word-break, got: {msg}"
    );

    let (id, msg) = compile_err(
        "component App:\n  view:\n    image \"https://example.com/a.png\" alt=\"a\" decoding=\"immediate\"\n",
    );
    assert_eq!(id, "lower-attr-value");
    assert!(
        msg.contains("sync, async, auto"),
        "expected the supported decoding hints, got: {msg}"
    );
    let (id, msg) = compile_err(
        "component App:\n  view:\n    text \"caption\" -exact-safe-area-extend=\"top\"\n",
    );
    assert_eq!(id, "lower-attr-tag");
    assert!(msg.contains("`image`") && msg.contains("`column`"), "{msg}");
}

#[test]
fn computed_border_shorthand_names_matching_longhands_and_literal_choice() {
    let (id, msg) = compile_err(
        "component App:\n  state c = \"#ccc\"\n  view:\n    column border=`1px solid ${c}`:\n      text \"Hi\"\n",
    );
    assert_eq!(id, "lower-css-shorthand");
    assert!(
        msg.contains("border-width=1 border-style=\"solid\" border-color="),
        "got: {msg}"
    );

    let (id, msg) = compile_err(
        "component App:\n  state c = \"#ccc\"\n  view:\n    column border-bottom=`1px solid ${c}`:\n      text \"Hi\"\n",
    );
    assert_eq!(id, "lower-css-shorthand");
    assert!(
        msg.contains("border-bottom-width=1 border-bottom-style=\"solid\" border-bottom-color="),
        "got: {msg}"
    );
}

#[test]
fn select_event_on_select_element_refuses_and_hints_change() {
    let src = r#"component App:
  state region = "us"
  action setRegion(v: string):
    region = v
  view:
    select value=region select=setRegion aria-label="Region":
      option "US" value="us"
"#;
    let (id, msg) = compile_err(src);
    assert_eq!(id, "type-handler-event", "got: {id} {msg}");
    assert!(
        msg.contains("`change=handler`") && msg.contains("MarkdownSelection"),
        "got: {msg}"
    );

    let ok_src = src.replace("select=setRegion", "change=setRegion");
    let ok_file = contract_syntax::parse(&ok_src).unwrap();
    let ok_checked = contract_types::check(&ok_file, contract_lower::tags::style).unwrap();
    let ok_analysis = contract_analyze::check(&ok_checked).unwrap();
    contract_lower::lower(&ok_checked, &ok_analysis, None).unwrap();
}

#[test]
fn option_equality_comparison_hints_meaning_preserving_rewrites() {
    let src = r#"component App:
  state badge: string? = none
  derive isNew = badge == "New"
  view:
    text (isNew ? "yes" : "no")
"#;
    let (id, msg) = compile_err(src);
    assert_eq!(id, "type-operand", "got: {id} {msg}");
    assert!(
        msg.contains("opt == some(val)") && msg.contains("match opt:"),
        "got: {msg}"
    );
    assert!(
        !msg.contains("??"),
        "hint must not suggest semantic-changing ?? default: {msg}"
    );
}

#[test]
fn bounded_list_overflow_assignment_hints_slice_and_prepend() {
    let src = r#"type Line = {
  id: string,
}

component App:
  state lines: Line[256] = []
  action add(id: string):
    let next = lines.concat([Line(id=id)])
    lines = next
  view:
    button "Add" press=add("a")
"#;
    let (id, msg) = compile_err(src);
    assert_eq!(id, "type-assign", "got: {id} {msg}");
    assert!(
        msg.contains(".slice(0, 256)") && msg.contains(".prepend(item, 256)"),
        "expected .slice/.prepend cap hint, got: {msg}"
    );

    // Control: capping with `.slice(0, 256)` compiles cleanly.
    let ok_src = src.replace("lines = next", "lines = next.slice(0, 256)");
    let ok_file = contract_syntax::parse(&ok_src).unwrap();
    let ok_checked = contract_types::check(&ok_file, contract_lower::tags::style).unwrap();
    let ok_analysis = contract_analyze::check(&ok_checked).unwrap();
    contract_lower::lower(&ok_checked, &ok_analysis, None).unwrap();
}

#[test]
fn gap_helpers_check_constant_strings_before_a_branch_mounts() {
    let app = |gap: &str| {
        format!(
            r#"fn space() -> number = 8
fn adaptive(n: number) -> string = `clamp(${{n}}px, 8vh, 20px)`
fn points(n: number) -> string = `${{n}}px`
component App:
  state open = false
  state amount = 8
  view:
    column:
      if open:
        column {gap}:
          text "Visible"
"#
        )
    };
    for gap in [
        "gap=adaptive(space())",
        "row-gap=`clamp(${8}px, 8vh, 20px)`",
        "column-gap=(open ? points(amount) : adaptive(8))",
    ] {
        let (id, why) = compile_err(&app(gap));
        assert_eq!(id, "lower-attr-value", "{gap}: {why}");
        assert!(why.contains("clamp(8px, 8vh, 20px)"), "{gap}: {why}");
    }
    for gap in [
        "gap=space()",
        "row-gap=points(space())",
        "column-gap=points(amount)",
        "gap=(open ? points(8) : \"2rem\")",
        "margin-top=adaptive(8)",
    ] {
        let file = contract_syntax::parse(&app(gap)).unwrap();
        let checked = contract_types::check(&file, contract_lower::tags::style).unwrap();
        let analysis = contract_analyze::check(&checked).unwrap();
        contract_lower::lower(&checked, &analysis, None).unwrap();
    }
}

#[test]
fn an_option_group_stands_in_a_select_with_a_label_and_options() {
    let app = |view: &str| format!("component App:\n  view:\n    {view}\n");
    let select = |body: &str| app(&format!("select aria-label=\"Type\":\n      {body}"));
    let option = "option \"Basic\" value=\"basic\"";
    for (source, id, text) in [
        (
            select(&format!("optgroup label=\"A\":\n        optgroup label=\"B\":\n          {option}")),
            "lower-option-parent",
            "holds no other `optgroup`",
        ),
        (
            select(&format!("optgroup label=\"A\":\n        if true:\n          optgroup label=\"B\":\n            {option}")),
            "lower-option-parent",
            "holds no other `optgroup`",
        ),
        (
            app(&format!("column:\n      optgroup label=\"A\":\n        {option}")),
            "lower-option-parent",
            "`optgroup` belongs in a `select`",
        ),
        (
            select("optgroup label=\"A\":\n        text \"Basic\""),
            "lower-option-parent",
            "holds `option`s, not `text`",
        ),
        (
            select(&format!("optgroup:\n        {option}")),
            "lower-attr-value",
            "needs a `label`",
        ),
        (
            select(&format!("optgroup \"A\":\n        {option}")),
            "lower-attr-value",
            "needs a `label`",
        ),
        (
            select(&format!("optgroup label=\"A\" color=\"red\":\n        {option}")),
            "lower-attr-tag",
            "takes no `color`",
        ),
        (
            format!("style Red:\n  color=\"red\"\n\n{}", select(&format!("optgroup label=\"A\" class=Red:\n        {option}"))),
            "lower-attr-tag",
            "takes no `class`",
        ),
        (
            app("button \"Go\" label=\"A\""),
            "lower-unknown-attr",
            "`aria-label`",
        ),
    ] {
        let (found, message) = compile_err(&source);
        assert_eq!(found, id, "{source}{message}");
        assert!(message.contains(text), "{source}{message}");
    }
}

#[test]
fn an_option_holds_one_text_or_a_title_and_a_line() {
    let app = |option: &str, value: &str| {
        let source = format!(
            "component App:\n  view:\n    select aria-label=\"Type\":\n      option{value}:\n        {}\n",
            option.replace('|', "\n        ")
        );
        compile_err(&source)
    };
    let value = " value=\"a\"";
    let two = r#"text "Listening"|text "Audio on front""#;
    for (option, value, id) in [
        (two, "", "lower-option-value"),
        (
            &format!("{two}|text \"More\"") as &str,
            value,
            "lower-option-text",
        ),
        (
            &format!("{two}|image \"a.png\"") as &str,
            value,
            "lower-option-text",
        ),
        (
            r#"text "Listening"|text "Audio on front" color="red""#,
            value,
            "lower-option-text",
        ),
        (
            r#"text "Audio on front""#,
            " \"Listening\" value=\"a\"",
            "lower-option-text",
        ),
        (
            r#"text "Listening" color="red""#,
            value,
            "lower-option-text",
        ),
        (r#"strong "Listening""#, value, "lower-option-text"),
        (
            r#"text "Listening""#,
            " value=\"a\" rows=2",
            "lower-attr-tag",
        ),
    ] {
        let (found, message) = app(option, value);
        assert_eq!(found, id, "{option}: {message}");
    }
}

#[test]
fn a_source_names_a_file_directly_in_a_player_without_a_src() {
    let app = |view: &str| format!("component App:\n  state on = true\n  view:\n    {view}\n");
    let file = "source \"assets/a.webm\" type=\"video/webm; codecs=vp9\"";
    for player in ["video", "audio"] {
        let source = app(&format!("{player} muted=true:\n      {file}\n      {file}"));
        let file = contract_syntax::parse(&source).unwrap();
        let checked = contract_types::check(&file, contract_lower::tags::style).unwrap();
        let analysis = contract_analyze::check(&checked).unwrap();
        contract_lower::lower(&checked, &analysis, None).unwrap();
    }
    for (view, text) in [
        (file.to_owned(), "directly in the `video` or `audio`"),
        (
            format!("video:\n      column:\n        {file}"),
            "directly in the `video`",
        ),
        (
            format!("video:\n      if on:\n        {file}"),
            "directly in the `video`",
        ),
        (
            format!("video \"assets/a.mp4\":\n      {file}"),
            "with a `src`",
        ),
        (
            format!("audio src=\"assets/a.mp3\":\n      {file}"),
            "with a `src`",
        ),
        (
            "video:\n      source type=\"video/webm\"".into(),
            "needs its file",
        ),
        (format!("video:\n      {file} width=10"), "takes no `width`"),
        (
            format!("video:\n      {file} src=\"assets/b.mov\""),
            "one `source` for each file",
        ),
        (
            "video:\n      source \"assets/a.webm\" type=\"vp9\"".into(),
            "no MIME type",
        ),
        (
            "video:\n      source \"assets/a.webm\" type=(on ? \"video/webm\" : \"video/mp4\")"
                .into(),
            "`type` of a `source` as text",
        ),
        (
            "video:\n      source \"assets/a.webm\":\n        text \"Clip\"".into(),
            "holds nothing",
        ),
        (
            "video \"assets/a.mp4\" alpha=\"stacked\"".into(),
            "describes one file",
        ),
        (
            "audio:\n      source \"assets/a.mp3\" alpha=\"stacked\"".into(),
            "shows no picture",
        ),
        (
            "video:\n      source \"assets/a.mp4\" alpha=\"premultiplied\"".into(),
            "`alpha` takes \"stacked\"",
        ),
        (
            "video controls=on:\n      source \"assets/a.mp4\" alpha=\"stacked\"".into(),
            "Remove `controls`",
        ),
    ] {
        let (found, message) = compile_err(&app(&view));
        assert_eq!(found, "lower-media-source", "{view}: {message}");
        assert!(message.contains(text), "{view}: {message}");
    }
    let (found, message) = compile_err(&app("column alpha=\"stacked\""));
    assert_eq!(found, "lower-attr-tag", "{message}");
    assert!(message.contains("use `opacity`"), "{message}");
}

#[test]
fn the_lint_beside_another_error_knows_the_label_of_a_group() {
    let lint = |view: &str| -> Vec<_> {
        let source = format!("component App:\n  view:\n    {view}\n");
        contract_lower::lint(&contract_syntax::parse(&source).unwrap())
            .into_iter()
            .map(|e| e.id)
            .collect()
    };
    let group = "select aria-label=\"Type\":\n      optgroup label=\"A\":\n        option \"Basic\" value=\"basic\"";
    assert!(lint(group).is_empty(), "{:?}", lint(group));
    assert_eq!(lint("button \"Go\" label=\"A\""), ["lower-unknown-attr"]);
}

#[test]
fn a_server_that_an_argument_names_is_text_before_a_path() {
    let source = |param: &str, lines: &str| {
        format!("source load(server: {param}) -> string:\n{lines}component App:\n  view:\n    text \"Hi\"\n")
    };
    for (param, lines, why) in [
        (
            "number",
            "  url \"{server}/a\"\n",
            "Declare it as a `string`",
        ),
        ("string", "  url \"{server}a\"\n", "`{server}/items`"),
        ("string", "  url \"{host}/a\"\n", "names no parameter"),
        (
            "string",
            "  method \"POST\"\n  url \"{operation}/a\"\n",
            "`{operation}` names no parameter",
        ),
        (
            "string",
            "  url \"https://{server}/a\"\n",
            "the URL's origin is written out",
        ),
        (
            "string",
            "  url \"{server}/a\"\n  header \"Authorization\" \"Bearer {secret:api.token}\"\n",
            "take `{secret:api.token}` out",
        ),
    ] {
        let (id, message) = compile_err(&source(param, lines));
        assert_eq!(id, "source-line", "{lines}: {message}");
        assert!(message.contains(why), "{lines}: {message}");
    }
}
