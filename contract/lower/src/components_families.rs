use super::{designed, lower_with_census};

#[test]
fn closed_function_results_and_checked_arguments_share_styles() {
    let design = "forma app\n\ntheme\n  brand = #2563eb\n  danger = #dc2626\n  ink = #111827\n";
    let src = r##"enum Tone = "brand" | "danger" | "neutral"
enum Size = "sm" | "md"

fn toneInk(c: Tone?) -> string = match c { case some(x) => x == "danger" ? "danger" : x == "brand" ? "brand" : "ink", case none => "ink" }
fn sizeFont(s: Size) -> number = (s == "sm" ? 14 : 16) * 1.08
fn sizeLine(s: Size) -> number = (s == "sm" ? 20 : 24) * 1.08
fn passThroughColor(c: string) -> string = c

component App:
  view:
    column:
      MenuRow(label="One", tone=some("brand"))
      MenuRow(label="Two", tone=none)
      SizedLabel(label="Small", size="sm")
      SizedLabel(label="Medium", size="md")
      LeakColor(label="A", raw="#111111")
      LeakColor(label="B", raw="#222222")
      BadTone(label="X", tone=some("danger"))
      BadTone(label="Y", tone=none)

component MenuRow(label: string, tone: Tone?):
  view:
    text label color=toneInk(tone)

component SizedLabel(label: string, size: Size):
  view:
    text label font-size=sizeFont(size) line-height=`${sizeLine(size)}px`

component LeakColor(label: string, raw: string):
  view:
    text label color=passThroughColor(raw)

component BadTone(label: string, tone: Tone?):
  derive ink = toneInk(tone)
  view:
    text label color=ink
"##;
    let (plan, census) = lower_with_census(src, Some(design), crate::ComponentTier::Frames, true);
    let census = census.unwrap();
    assert_eq!(
        census.final_defs,
        vec!["BadTone", "LeakColor", "MenuRow", "SizedLabel"],
        "unexpected census: {census:#?}"
    );
    assert_eq!(plan.component_uses.len(), 8);
    let leak = census
        .components
        .iter()
        .find(|c| c.name == "LeakColor")
        .unwrap();
    assert_eq!(leak.stage, crate::FramingStage::Display);
    assert_eq!(leak.remaining_inline_uses, 0);
}

#[test]
fn closed_color_prop_mixed_sites_inline_unbounded_state_and_refuse_multi_side_lists() {
    let design = "forma app\naxes\n  density = compact | roomy\ntheme\n  \
        ink = #112233\n    when density=roomy: #334455\n";
    let src = r##"component App:
  state dyn_color = "#ef4444"
  view:
    column:
      ColorBox(tint="#111111")
      ColorBox(tint="#222222")
      ColorBox(tint=dyn_color)
      ColorBox(tint="#111111 #222222")
      column -exact-mode="density=roomy":
        ColorBox(tint="ink")
      StateColorBox(tint="#111111")
      StateColorBox(tint="#222222")
      DeriveAliasStateColorBox(tint="#111111")
      DeriveAliasStateColorBox(tint="#222222")

component ColorBox(tint: string):
  view:
    view border-color=tint:
      text "x"

component StateColorBox(tint: string):
  state cur = tint
  view:
    view background-color=cur:
      text "y"

component DeriveAliasStateColorBox(tint: string):
  state cur = tint
  derive bg = cur
  view:
    view background-color=bg:
      text "z"
"##;
    for web_target in [false, true] {
        let (plan, census) = super::lower_with_options(
            src,
            Some(design),
            crate::ComponentTier::Frames,
            crate::LowerOptions {
                web_target,
                capture_framing_census: true,
                ..Default::default()
            },
        );
        let census = census.unwrap();
        assert_eq!(census.final_defs, vec!["ColorBox"], "{census:#?}");
        assert_eq!(plan.component_uses.len(), if web_target { 2 } else { 3 });
        let component = |name: &str| census.components.iter().find(|c| c.name == name).unwrap();
        let cbox = component("ColorBox");
        assert_eq!(cbox.remaining_inline_uses, if web_target { 3 } else { 2 });
        if web_target {
            assert_eq!(cbox.context_counts.get("caller_mode"), Some(&1));
        }
        assert_eq!(cbox.context_counts.get("unproved_tint"), Some(&2));
        for name in ["StateColorBox", "DeriveAliasStateColorBox"] {
            let entry = component(name);
            assert_eq!(entry.stage, crate::FramingStage::Fallback);
            assert_eq!(entry.rejection_reason.as_deref(), Some("literal-input"));
        }
    }
}

#[test]
fn style_expr_proved_dimension_prop_forwards_through_wrapper_and_inlines_unproved_site() {
    let src = r#"fn boxWidth(w: number, h: number, maxH: string) -> string = w <= 0 ? "auto" : h > 0 && maxH.endsWith("px") ? `min(100%, ${w}px, calc(${maxH} * ${w} / ${h}))` : `${w}px`

component App:
  state dynH = "200px"
  view:
    column:
      OuterPic(w=320, h=180, maxH="100%")
      OuterPic(w=400, h=200, maxH="240px")
      InnerPic(w=100, h=100, maxH="100%")
      InnerPic(w=100, h=100, maxH=dynH)

component OuterPic(w: number, h: number, maxH: string = "100%"):
  derive limit = maxH
  view:
    view width="100%":
      InnerPic(w=w, h=h, maxH=limit)

component InnerPic(w: number, h: number, maxH: string):
  view:
    view width=boxWidth(w, h, maxH) max-height=maxH:
      text "pic"
"#;
    let (plan, census) = lower_with_census(src, None, crate::ComponentTier::Frames, true);
    let census = census.unwrap();
    assert_eq!(
        census.final_defs,
        vec!["InnerPic", "OuterPic"],
        "unexpected census: {census:#?}"
    );
    let inner = census
        .components
        .iter()
        .find(|c| c.name == "InnerPic")
        .unwrap();
    assert_eq!(
        inner.remaining_inline_uses, 1,
        "dynamic state maxH call site must stay inline"
    );
    assert_eq!(inner.context_counts.get("unproved_tint"), Some(&1));
    assert!(plan.component_uses.len() >= 3);
}

#[test]
fn rating_component_stays_framed_with_mixed_callers_while_invalid_aria_checked_still_refuses() {
    let source = concat!(
        "enum RatingSize = \"sm\" | \"md\" | \"lg\"\n",
        "fn ratingPx(s: RatingSize) -> number = s == \"sm\" ? 18 : s == \"lg\" ? 30 : 24\n",
        "fn ratingStars(n: number) -> string = n == 1 ? \"1 Star\" : `${n} Stars`\n",
        "fn ratingFraction(v: number, i: number) -> number = max(0, min(1, v - i))\n",
        "component App:\n",
        "  state stars = 3\n",
        "  action setStars(n: number):\n",
        "    stars = n\n",
        "  action noop(n: number):\n",
        "    stars = stars\n",
        "  view:\n",
        "    column:\n",
        "      Rating(value=stars, readOnly=false, change=setStars, testId=\"edit\")\n",
        "      Rating(value=4.5, size=\"sm\", readOnly=true, change=noop)\n",
        "      Rating(value=2, max=some(10), size=\"lg\", readOnly=true, change=noop)\n",
        "component Rating:\n",
        "  props:\n",
        "    value: number\n",
        "    max: number? = none\n",
        "    size: RatingSize = \"md\"\n",
        "    readOnly: bool\n",
        "    change: action(number)\n",
        "    testId: string = \"\"\n",
        "  state hovered = 0\n",
        "  action aim(star: number, on: bool):\n",
        "    hovered = on ? star : hovered\n",
        "  action leave(on: bool):\n",
        "    hovered = on ? hovered : 0\n",
        "  derive px = ratingPx(size)\n",
        "  derive shown = !readOnly && hovered > 0 ? hovered : value\n",
        "  derive count = match max { case some(x) => x, case none => 5 }\n",
        "  view:\n",
        "    row role=(readOnly ? \"img\" : \"radiogroup\") aria-label=(readOnly ? ratingStars(value) : \"\") align-items=\"center\" line-height=0 hover=leave:\n",
        "      for i in range(count) key=i:\n",
        "        view position=\"relative\" display=\"flex\" flex-shrink=0:\n",
        "          button appearance=\"none\" border-width=0 padding=0 background-color=\"transparent\" role=(readOnly ? \"none\" : \"radio\") aria-checked=(!readOnly && value == i + 1) aria-label=(readOnly ? \"\" : ratingStars(i + 1)) press=change(value == i + 1 ? 0 : i + 1) hover=aim(i + 1) testId=(testId == \"\" ? \"\" : `${testId}-${i + 1}`) display=\"flex\" color=\"#888\" cursor=(readOnly ? \"default\" : \"pointer\") pointer-events=(readOnly ? \"none\" : \"auto\"):\n",
        "            text \"*\" font-size=px display=\"block\"\n",
        "          if ratingFraction(shown, i) > 0:\n",
        "            view position=\"absolute\" top=0 bottom=0 left=0 width=`${ratingFraction(shown, i) * 100}%` overflow=\"hidden\" display=\"flex\" color=\"#f90\" pointer-events=\"none\":\n",
        "              text \"*\" font-size=px display=\"block\"\n",
    );
    let file = contract_syntax::parse(source).unwrap();
    let checked = contract_types::check(&file, crate::is_module_tag).unwrap();
    let analysis = contract_analyze::check(&checked).unwrap();
    let plan = crate::lower(&checked, &analysis, None).unwrap();
    let defs: Vec<&str> = plan
        .component_defs
        .iter()
        .map(|d| plan.str(d.name))
        .collect();
    assert!(
        defs.contains(&"Rating"),
        "Rating must stay framed: defs={defs:?}"
    );
    assert_eq!(
        plan.component_uses.len(),
        3,
        "all 3 mixed callers must reuse Rating"
    );

    // Negative safety check: an invalid string literal passed to `aria-checked` via a string prop MUST still refuse!
    let bad = concat!(
        "component App:\n",
        "  view:\n",
        "    column:\n",
        "      BadCheck(chk=\"bogus\")\n",
        "      BadCheck(chk=\"true\")\n",
        "component BadCheck:\n",
        "  props:\n",
        "    chk: string\n",
        "  view:\n",
        "    button aria-checked=chk:\n",
        "      text \"x\"\n",
    );
    let bad_file = contract_syntax::parse(bad).unwrap();
    let bad_checked = contract_types::check(&bad_file, crate::is_module_tag).unwrap();
    let bad_analysis = contract_analyze::check(&bad_checked).unwrap();
    let err = crate::lower(&bad_checked, &bad_analysis, None).unwrap_err();
    assert!(
        err.id == "lower-attr-value" || err.id == "lower-attr-type",
        "invalid aria-checked string prop must still refuse: {err:?}"
    );
}

#[test]
fn caller_derive_color_fn_proves_nested_dimension_prop_while_unsafe_derives_stay_rejected() {
    // Mirrors mixed `Chip` -> `ChipCore` (`derive fill = chipFill(...)`, `derive ink = chipInk(...)`)
    // -> `ButtonBase(fill=fill, fg=ink)` callers (pressable, non-pressable, deletable, omitted
    // default, keyed `for` loop). Verifies:
    // 1. Unshadowed caller derives backed by closed pure fns prove nested dimension/color props.
    // 2. Omitted callee defaults never resolve against caller derives.
    // 3. Pure fn parameters returned by a fn stay rejected.
    // 4. Same-named locals from `for`, `match`, or `let` hide caller derives, and an invalid
    //    shadowed value keeps inline lowering parity (produces the exact same refusal as inline).
    let src = r##"enum ChipColor = "default" | "primary"
fn chipFill(c: ChipColor, on: bool) -> string = c == "primary" ? "#cceeff" : (on ? "#2563eb" : "#eeeeee")
fn chipInk(c: ChipColor, on: bool) -> string = c == "primary" ? "#003366" : (on ? "#ffffff" : "#111111")
fn echoColor(s: string) -> string = s

component App:
  state hits = 0
  state items: string[] = ["#112233", "#445566"]
  state optColor: string? = some("#334455")
  action tap:
    hits = hits + 1
  view:
    column:
      ButtonBase(label="B1", fill="#2563eb", fg="#ffffff", press=tap):
        text "B1"
      ButtonBase(label="B2", fill="#eeeeee", fg="#111111", press=tap):
        text "B2"
      // Mixed Chip callers: pressable, non-pressable, deletable, omitted default color, loop
      Chip(label="One", color="primary", on=true, pressable=true, press=tap)
      Chip(label="Two", on=false, pressable=false, press=tap)
      for q in items key=q:
        Chip(label=q, color="primary", on=true, pressable=true, press=tap)
      BadStateCaller(label="S1", press=tap)
      BadStateCaller(label="S2", press=tap)
      ForwardedColor(label="P1", raw="#111111", press=tap)
      ForwardedColor(label="P2", raw="#222222", press=tap)
      BadFnParamCaller(label="F1", raw="#111111", press=tap)
      BadFnParamCaller(label="F2", raw="#222222", press=tap)
      // Negative: caller derives shadowed by `for`, `match`, and `let` locals
      ForShadowCaller(items=items, press=tap)
      ForShadowCaller(items=items, press=tap)
      MatchShadowCaller(opt=optColor, press=tap)
      MatchShadowCaller(opt=optColor, press=tap)
      LetShadowCaller(raw="#111111", press=tap)
      LetShadowCaller(raw="#222222", press=tap)
      // Negative: omitted callee default (`outline`) must NOT resolve against caller derive
      DefaultShadowCaller(label="D1", press=tap)
      DefaultShadowCaller(label="D2", press=tap)

component ButtonBase(label: string, fill: string = "#eeeeee", fg: string = "#111111", press: action()):
  slot
  view:
    button appearance="none" aria-label=label press=press background-color=fill color=fg:
      children

component BadDefaultBtn(label: string, fill: string = "var(--missing)", press: action()):
  slot
  view:
    button appearance="none" aria-label=label press=press background-color=fill:
      children

component Chip(label: string, color: ChipColor = "default", on: bool = false, pressable: bool = true, press: action()):
  view:
    ChipCore(label=label, color=color, on=on, pressable=pressable, press=press)

component ChipCore(label: string, color: ChipColor, on: bool, pressable: bool, press: action()):
  derive fill = chipFill(color, on)
  derive ink = chipInk(color, on)
  view:
    row color=ink:
      if pressable:
        ButtonBase(label=label, fill=fill, fg=ink, press=press):
          text label
      else:
        row background-color=fill color=ink:
          text label

component BadStateCaller(label: string, press: action()):
  state dynFill = "#2563eb"
  derive fill = dynFill
  view:
    row:
      ButtonBase(label=label, fill=fill, fg="#ffffff", press=press):
        text label

component ForwardedColor(label: string, raw: string, press: action()):
  derive fill = raw
  view:
    row:
      ButtonBase(label=label, fill=fill, fg="#ffffff", press=press):
        text label

component BadFnParamCaller(label: string, raw: string, press: action()):
  derive fill = echoColor(raw)
  view:
    row:
      ButtonBase(label=label, fill=fill, fg="#ffffff", press=press):
        text label

component ForShadowCaller(items: string[], press: action()):
  derive fill = "#2563eb"
  view:
    column:
      for fill in items key=fill:
        ButtonBase(label=fill, fill=fill, fg="#ffffff", press=press):
          text fill

component MatchShadowCaller(opt: string?, press: action()):
  derive fill = "#2563eb"
  view:
    row:
      match opt:
        some(fill):
          ButtonBase(label=fill, fill=fill, fg="#ffffff", press=press):
            text fill
        case none

component LetShadowCaller(raw: string, press: action()):
  derive fill = "#2563eb"
  view:
    row:
      ButtonBase(label="L", fill=(match some(raw) { case some(fill) => fill, case none => "#ffffff" }), fg="#ffffff", press=press):
        text "L"

component DefaultShadowCaller(label: string, press: action()):
  derive fill = "#2563eb"
  view:
    row:
      ButtonBase(label=label, press=press):
        text label
"##;
    let (plan, census) = lower_with_census(src, None, crate::ComponentTier::Frames, true);
    let census = census.unwrap();
    let defs: Vec<&str> = plan
        .component_defs
        .iter()
        .map(|d| plan.str(d.name))
        .collect();
    for expected in [
        "ForwardedColor",
        "ButtonBase",
        "ChipCore",
        "Chip",
        "DefaultShadowCaller",
    ] {
        assert!(
            defs.contains(&expected),
            "{expected} must be framed: defs={defs:?} census={census:#?}"
        );
    }
    for rejected in [
        "BadStateCaller",
        "BadFnParamCaller",
        "ForShadowCaller",
        "MatchShadowCaller",
        "LetShadowCaller",
    ] {
        assert!(
            !defs.contains(&rejected),
            "{rejected} must stay rejected: defs={defs:?} census={census:#?}"
        );
    }

    let file = designed(src, None);
    let checked = contract_types::check(&file, crate::is_module_tag).unwrap();
    let analysis = contract_analyze::check(&checked).unwrap();
    let (web, _) = crate::lower_all_with_options(
        &checked,
        &analysis,
        None,
        false,
        crate::Profile::Web,
        None,
        crate::ComponentTier::Frames,
        crate::LowerOptions {
            web_target: true,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert!(web
        .component_defs
        .iter()
        .any(|d| web.str(d.name) == "ButtonBase"));

    // Invalid shadowed value parity: a `for`/`match`/`let` local shadowing a valid `derive fill`
    // with an invalid color MUST refuse identically under Frames and Inline lowering.
    for invalid_src in [
        r##"component App:
  state hits = 0
  action tap:
    hits = hits + 1
  view:
    column:
      ButtonBase(label="A", fill="#2563eb", press=tap):
        text "A"
      ButtonBase(label="B", fill="#eeeeee", press=tap):
        text "B"
      ShadowBad(press=tap)
      ShadowBad(press=tap)
component ButtonBase(label: string, fill: string, press: action()):
  slot
  view:
    button appearance="none" aria-label=label press=press background-color=fill:
      children
component ShadowBad(press: action()):
  derive fill = "#2563eb"
  view:
    row:
      ButtonBase(label="X", fill=(match some("not-a-color-xyz") { case some(fill) => fill, case none => "#ffffff" }), press=press):
        text "X"
"##,
        r##"component App:
  state hits = 0
  action tap:
    hits = hits + 1
  view:
    column:
      BadDefaultBtn(label="A", fill="#2563eb", press=tap):
        text "A"
      BadDefaultBtn(label="B", fill="#eeeeee", press=tap):
        text "B"
      OmitDefault(press=tap)
      OmitDefault(press=tap)
component BadDefaultBtn(label: string, fill: string = "not-a-color-xyz", press: action()):
  slot
  view:
    button appearance="none" aria-label=label press=press background-color=fill:
      children
component OmitDefault(press: action()):
  derive fill = "#2563eb"
  view:
    row:
      BadDefaultBtn(label="X", press=press):
        text "X"
"##,
    ] {
        let file = designed(invalid_src, None);
        let checked = contract_types::check(&file, crate::is_module_tag).unwrap();
        let analysis = contract_analyze::check(&checked).unwrap();
        let framed = crate::lower_all_with_options(
            &checked,
            &analysis,
            None,
            false,
            crate::Profile::default(),
            None,
            crate::ComponentTier::Frames,
            crate::LowerOptions::default(),
            None,
        );
        let inline = crate::lower_all_with_options(
            &checked,
            &analysis,
            None,
            false,
            crate::Profile::default(),
            None,
            crate::ComponentTier::Inline,
            crate::LowerOptions::default(),
            None,
        );
        match (&framed, &inline) {
            (Err(fe), Err(ie)) => assert_eq!(
                fe[0].id, ie[0].id,
                "framed and inline must refuse with identical error id"
            ),
            (Ok((fp, _)), Ok(_)) => {
                let fdefs: Vec<&str> = fp.component_defs.iter().map(|d| fp.str(d.name)).collect();
                assert!(
                    !fdefs.contains(&"ShadowBad") && !fdefs.contains(&"OmitDefault"),
                    "invalid shadowed/default caller must stay inline: {fdefs:?}"
                );
            }
            _ => panic!(
                "framed ({:?}) vs inline ({:?}) verdict mismatch",
                framed.err(),
                inline.err()
            ),
        }
    }
    // Direct unit check for `Expr::Let` shadowing a caller `derive` in `use_dimension_proved`.
    let let_file = designed(src, None);
    let caller = let_file
        .components
        .iter()
        .find(|c| c.name == "ChipCore")
        .unwrap();
    let fns: std::collections::BTreeMap<_, _> =
        let_file.fns.iter().map(|d| (d.name.as_str(), d)).collect();
    let dims = std::collections::BTreeMap::from([(
        "ButtonBase".to_owned(),
        std::collections::BTreeMap::from([(
            "fill".to_owned(),
            crate::components_svg_tint::StyleUse::Color,
        )]),
    )]);
    let shadowed_let_arg = [contract_syntax::Attr {
        name: "fill".into(),
        value: contract_syntax::Expr::Let {
            name: "fill".into(),
            value: Box::new(contract_syntax::Expr::Str(
                "not-a-color".into(),
                Default::default(),
            )),
            body: Box::new(contract_syntax::Expr::Ident(
                "fill".into(),
                Default::default(),
            )),
            span: Default::default(),
        },
        span: Default::default(),
        written: false,
    }];
    assert!(
        !crate::components_svg_tint::use_dimension_proved(
            &let_file,
            "ButtonBase",
            &shadowed_let_arg,
            &dims,
            caller,
            &[],
            &fns,
        ),
        "Expr::Let local binding must shadow caller derive"
    );
}

#[test]
fn a_shared_empty_guard_still_checks_the_excluded_child() {
    let source = r#"component App:
  view:
    column:
      Picture(zoom="")
      Picture(zoom="")
component Picture(zoom: string):
  view:
    column:
      if zoom != "":
        Detail()
      else:
        text "preview"
component Detail:
  state open = false
  view:
    text "detail" "extra"
    text "second"
"#;
    let file = designed(source, None);
    let checked = contract_types::check(&file, crate::is_module_tag).unwrap();
    let analysis = contract_analyze::check(&checked).unwrap();
    let valid = source.replace(" \"extra\"", "");
    let (plan, _) = lower_with_census(&valid, None, crate::ComponentTier::Frames, false);
    assert_eq!(plan.component_uses.len(), 2);
    let inline = crate::lower_inline(&checked, &analysis, None).unwrap_err();
    assert_eq!(inline.id, "lower-positional");
    let framed = crate::lower_all_with_options(
        &checked,
        &analysis,
        None,
        false,
        crate::Profile::default(),
        None,
        crate::ComponentTier::Frames,
        Default::default(),
        None,
    )
    .err()
    .expect("the excluded child must be checked");
    assert_eq!((&framed[0].id, framed[0].span), (&inline.id, inline.span));
}

#[test]
fn computed_line_height_needs_the_callers_size_on_web() {
    let src = r#"enum Size = "sm" | "md"
fn sizeLine(s: Size) -> number = (s == "sm" ? 20 : 24) * 1.08
component App:
  view:
    column:
      SizedLabel(label="Small", size="sm")
      SizedLabel(label="Medium", size="md")
component SizedLabel(label: string, size: Size):
  view:
    text label line-height=`${sizeLine(size)}px`
"#;
    for (binding, value) in [
        ("", "`${sizeLine(size)}px`"),
        ("  derive line = sizeLine(size)\n", "`${line}px`"),
        (
            "  derive line = sizeLine(size)\n  derive alias = line\n",
            "`${alias}px`",
        ),
        ("  derive line = `${sizeLine(size)}px`\n", "line"),
    ] {
        let source = src
            .replace("  view:\n    text", &format!("{binding}  view:\n    text"))
            .replace(
                "line-height=`${sizeLine(size)}px`",
                &format!("line-height={value}"),
            );
        for web_target in [false, true] {
            let (plan, _) = super::lower_with_options(
                &source,
                None,
                crate::ComponentTier::Frames,
                crate::LowerOptions {
                    web_target,
                    ..Default::default()
                },
            );
            assert_eq!(
                plan.component_uses.len(),
                if web_target { 0 } else { 2 },
                "{source}"
            );
        }
    }
}

#[test]
fn shadowed_guards_keep_visible_text() {
    use contract_syntax::{Expr, Node};
    for (binding, view, expected) in [
        (
            "state z = \"on\"",
            "if z != \"\":\n        text \"visible\"",
            true,
        ),
        (
            "derive z = \"on\"",
            "if z != \"\":\n        text \"visible\"",
            true,
        ),
        (
            "",
            "for z in [\"on\"] key=z:\n        if z != \"\":\n          text \"visible\"",
            true,
        ),
        ("", "if z != \"\":\n        text \"visible\"", false),
    ] {
        let src = format!(
            r#"component App:
  view:
    Outer(z="")
component Outer(z: string):
  {binding}
  view:
    column:
      {view}
"#
        );
        let file = designed(&src, None);
        if !binding.is_empty() {
            assert_eq!(
                contract_types::check(&file, crate::is_module_tag)
                    .err()
                    .unwrap()
                    .id,
                "type-duplicate-name"
            );
        }
        let (_, bodies, errors) = contract_syntax::inline::expand_selective_sites_with_guards(
            &file,
            &["Outer".to_owned()].into(),
            None,
            false,
            &Default::default(),
            &[("Outer".to_owned(), ["z".to_owned()].into())].into(),
            false,
        );
        assert!(errors.is_empty(), "{errors:?}");
        let visible = Node::walk(&bodies[1].view).any(|node| {
            matches!(node, Node::Element { positional, .. }
                if matches!(positional.as_slice(), [Expr::Str(s, _)] if s == "visible"))
        });
        assert_eq!(visible, expected, "{src}");
    }
}

#[test]
fn semantic_colors_share_calls_while_negative_lengths_expand() {
    let src = r#"component App:
  view:
    column:
      Label(tone="-exact-secondary-label")
      Label(tone="-exact-label")
      Box(edge="10px")
      Box(edge="20px")
      Box(edge="-10px")
component Box(edge: string):
  view:
    view margin-left=edge:
      text "box"
component Label(tone: string):
  view:
    text "label" color=tone
"#;
    let (plan, census) = lower_with_census(src, None, crate::ComponentTier::Frames, true);
    assert_eq!(plan.component_uses.len(), 4, "{census:?}");
    assert_eq!(census.unwrap().remaining_inline_uses, 1);
}

#[test]
fn placement_and_nested_function_census() {
    let src = r#"fn inner(x: string) -> string = x
fn outer(y: string) -> string = inner(y == "red" ? y : "blue")
component App:
  view:
    column:
      button "Menu" popovertarget="m" appearance="none"
      column id="m" popover="auto":
        Wrap(x="one")
        Wrap(x="two")
      Label(tone="red")
      Label(tone="blue")
component Wrap(x: string):
  view:
    Inner(x=x)
component Inner(x: string):
  view:
    text x
component Label(tone: string):
  view:
    text "label" color=outer(tone)
"#;
    let (_, census) = lower_with_census(src, None, crate::ComponentTier::Frames, true);
    let census = census.unwrap();
    for (name, reason) in [
        ("Label", "literal-input"),
        ("Wrap", "forwarded-root-placement"),
    ] {
        let entry = census.components.iter().find(|c| c.name == name).unwrap();
        assert_eq!(
            entry.rejection_reason.as_deref(),
            Some(reason),
            "{census:?}"
        );
        assert_eq!(entry.remaining_inline_uses, 2);
    }
}

#[test]
fn a_local_colour_does_not_constrain_a_wrapper_prop() {
    use std::collections::{BTreeMap, BTreeSet};
    let file = designed(
        r#"component App:
  view:
    Outer(tone="anything")
component Outer(tone: string):
  view:
    column:
      for tone in ["red"] key=tone:
        Inner(color=tone)
      Inner(color=(match some("blue") { case some(tone) => tone, case none => "red" }))
component Inner(color: string):
  view:
    text "label" color=color
"#,
        None,
    );
    let keep = BTreeSet::from(["Outer".to_owned(), "Inner".to_owned()]);
    let mut props = BTreeMap::from([(
        "Inner".to_owned(),
        BTreeMap::from([(
            "color".to_owned(),
            crate::components_svg_tint::StyleUse::Color,
        )]),
    )]);
    crate::components_admit_sites::propagate_dimension_props(
        &file,
        &keep,
        &mut props,
        &BTreeMap::new(),
    );
    assert!(!props.contains_key("Outer"));
}

#[test]
fn native_scroll_height_must_bound_every_call() {
    let mut results = Vec::new();
    for (first, second) in [("120px", "auto"), ("auto", "120px"), ("120px", "240px")] {
        let source = format!(
            r#"component App:
  view:
    column:
      Box(h="{first}")
      Box(h="{second}")
component Box(h: string):
  view:
    scroll height=h:
      text "row"
"#
        );
        let file = designed(&source, None);
        let checked = contract_types::check(&file, crate::is_module_tag).unwrap();
        let analysis = contract_analyze::check(&checked).unwrap();
        for tier in [crate::ComponentTier::Inline, crate::ComponentTier::Frames] {
            let lowered = crate::lower_all_with_options(
                &checked,
                &analysis,
                None,
                false,
                crate::Profile::default(),
                None,
                tier,
                crate::LowerOptions {
                    named_host: Some("ios"),
                    ios_target: true,
                    ..Default::default()
                },
                None,
            );
            results.push(
                lowered
                    .map(|(plan, _)| plan.component_uses.len())
                    .map_err(|errors| errors[0].id.to_string()),
            );
        }
    }
    let refused = || Err("lower-scroll-unbounded".to_owned());
    assert_eq!(
        results,
        [refused(), refused(), refused(), refused(), Ok(0), Ok(2)]
    );
}

#[test]
fn a_map_parameter_does_not_read_the_component_derive() {
    let src = r#"component App:
  view:
    column:
      Box(h=120)
      Box(h=240)
component Box(h: number):
  derive part = h
  view:
    view width=["auto"].map(part => part).join(""):
      text "row"
"#;
    let (plan, _) = lower_with_census(src, None, crate::ComponentTier::Frames, false);
    assert_eq!(plan.component_uses.len(), 0);
}

#[test]
fn a_closed_function_cannot_hide_a_negative_pixel_length() {
    let src = r#"enum Size = "sm" | "md"
fn badLine(s: Size) -> number = s == "sm" ? -10 : 20
component App:
  state size: Size = "md"
  view:
    column:
      Label(size=size)
      Label(size=size)
component Label(size: Size):
  view:
    text "row" line-height=`${badLine(size)}px`
"#;
    let (plan, _) = lower_with_census(src, None, crate::ComponentTier::Frames, false);
    assert_eq!(plan.component_uses.len(), 0);
}

#[test]
fn a_function_parameter_cannot_prove_a_callers_state() {
    let src = r##"fn pick(p: string?, q: string) -> string = q
component App:
  view:
    column:
      Label(tint=none)
      Label(tint=none)
component Label(tint: string?):
  state p: string? = none
  view:
    text "row" color=pick(tint, match p { case some(x) => x, case none => "#000" })
"##;
    let (plan, _) = lower_with_census(src, None, crate::ComponentTier::Frames, false);
    assert_eq!(plan.component_uses.len(), 0);
}
