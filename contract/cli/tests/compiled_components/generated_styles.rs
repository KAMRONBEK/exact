use crate::compiled_components::{
    boot, compare, compile_both_source, find_by_test_id, snap_tree, Outcome, Runner, StubData,
};
use contract_lower::style_names::STYLE_NAMES;
use exact_core_plan::native_tables::NativeTables;
use exact_kernel_style::StyleCodec;

/// A host whose presenter draws vertical paragraphs.
static VERTICAL_TEXT: NativeTables = {
    let mut tables = NativeTables::UIKIT_TEST;
    tables.vertical_text = true;
    tables
};

fn authored(property: &str) -> String {
    match property {
        "::placeholder color" => "input aria-label=\"Field\" placeholder=\"Example\" testId=id\n      ::placeholder\n        color=value".into(),
        "-exact-press-opacity-to" => "button \"Label\" testId=id\n      :active\n        opacity=value".into(),
        "resize" => "textarea aria-label=\"Field\" testId=id resize=(true ? value : value)".into(),
        "field-sizing" => "textarea aria-label=\"Field\" testId=id field-sizing=value".into(),
        "outline" => "input aria-label=\"Field\" testId=id outline=(value ? \"none\" : \"2px solid #2563eb\")".into(),
        "outline-style" =>
            format!("input aria-label=\"Field\" testId=id {property}=(value ? \"none\" : \"unset\")"),
        "-exact-control-size" | "-exact-corner-style" =>
            format!("button \"Label\" testId=id {property}=value"),
        "wrap-flow" | "shape-outside" | "shape-margin" =>
            format!("view position=\"absolute\" width=32 height=32 testId=id {property}=value"),
        "position-area" | "position-try-fallbacks" =>
            format!("view popover=\"auto\" testId=id {property}=value"),
        "flood-color" | "flood-opacity" =>
            format!("svg width=32 height=32\n      filter id=\"effect\"\n        feFlood testId=id {property}=value\n      rect width=32 height=32 filter=\"url(#effect)\""),
        "lighting-color" =>
            "svg width=32 height=32\n      filter id=\"effect\"\n        feDiffuseLighting lighting-color=value testId=id\n          fePointLight x=1 y=2 z=3\n      rect width=32 height=32 filter=\"url(#effect)\"".into(),
        "color-interpolation-filters" =>
            "svg width=32 height=32\n      filter id=\"effect\" color-interpolation-filters=value testId=id\n        feFlood\n      rect width=32 height=32 filter=\"url(#effect)\"".into(),
        "stop-color" | "stop-opacity" => format!("svg width=32 height=32\n      defs\n        linearGradient id=\"gradient\"\n          stop offset=0 testId=id {property}=value\n          stop offset=1\n      rect width=32 height=32 fill=\"url(#gradient)\""),
        "mask-type" =>
            "svg width=32 height=32\n      mask id=\"mask\" testId=id mask-type=value\n        rect width=32 height=32 fill=\"white\"\n      rect width=32 height=32 mask=\"url(#mask)\"".into(),
        "mask" =>
            "svg width=32 height=32\n      mask id=\"mask\"\n        rect width=32 height=32 fill=\"white\"\n      rect width=32 height=32 testId=id mask=value".into(),
        "marker-start" | "marker-mid" | "marker-end" | "marker" =>
            format!("svg width=32 height=32\n      defs\n        marker id=\"arrow\"\n          path d=\"M0 0 L3 3\"\n      path d=\"M0 0 L15 15 L30 30\" testId=id {property}=value"),
        "text-anchor" | "dominant-baseline" =>
            format!("svg width=32 height=32\n      text \"Label\" x=10 y=10 testId=id {property}=value"),
        "x" | "y" | "rx" | "ry" =>
            format!("svg width=32 height=32\n      rect width=16 height=16 testId=id {property}=value"),
        "cx" | "cy" => format!("svg width=32 height=32\n      circle r=4 testId=id {property}=value"),
        "r" => "svg width=32 height=32\n      circle cx=8 cy=8 testId=id r=value".into(),
        "transform-origin" => "view width=32 height=32 scale=2 testId=id transform-origin=value".into(),
        // Only a literal hidden label has a visibility row. Visible is the default.
        "visibility" => r#"column
      if value == "hidden"
        text "Label" testId=id visibility="hidden"
      else
        text "Label" testId=id"#.into(),
        "mix-blend-mode" | "isolation" | "transform" | "transform-box" | "vector-effect" | "clip-rule" | "fill" | "stroke" | "stroke-width" |
        "stroke-linecap" | "stroke-linejoin" | "stroke-miterlimit" | "stroke-dasharray" |
        "stroke-dashoffset" | "fill-opacity" | "stroke-opacity" | "fill-rule" | "paint-order" =>
            format!("svg width=32 height=32\n      path d=\"M0 0 L15 15 L30 10 Z\" testId=id {property}=value"),
        "object-fit" | "image-rendering" | "-exact-symbol-rendering" | "-exact-symbol-palette" | "-exact-symbol-scale" | "-exact-symbol-color-rendering-mode" | "-exact-symbol-variable-value-mode" | "-exact-symbol-value" | "-exact-symbol-effect" =>
            format!("column\n      image \"symbol:settings\" testId=id {property}=value"),
        "scroll-timeline" | "scroll-timeline-name" | "scroll-timeline-axis" | "scroll-snap-type" =>
            format!("view overflow=\"auto\" width=32 height=32 testId=id {property}=value\n      view width=64 height=64"),
        "zoom" => "iframe \"https://fixture.example/\" testId=id zoom=value".into(),
        "-exact-glass-tint" => format!(r#"box backgroundMaterial="glass" testId=id {property}=value"#),
        "-exact-safe-area-padding" => "column testId=id -exact-safe-area-padding=value\n      column height=10".into(),
        "-exact-view-that-fits" =>
            format!("view testId=id {property}=value\n      text \"Label\"\n      text \"L\""),
        "-exact-safe-area" => "view role=\"tabpanel\" testId=id -exact-safe-area=value".into(),
        "-exact-mode" => "text \"Label\" testId=id color=\"ink\" -exact-mode=value".into(),
        "vertical-align" => "text\n      image \"app:/picture.png\" testId=id vertical-align=value".into(),
        "column-rule" => "view column-width=24 testId=id column-rule=value".into(),
        "animation-timeline" =>
            "view testId=id animation=\"pulse 1s\" animation-timeline=value".into(),
        "animation" | "animation-name" | "-exact-exit-animation" =>
            format!("view testId=id {property}=value"),
        _ if property.starts_with("animation-") =>
            format!("view testId=id animation-name=\"pulse\" {property}=value"),
        _ => format!("text \"Label\" testId=id {property}=value"),
    }
}

fn examples(property: &str) -> Option<(&'static str, &'static str)> {
    Some(match property {
        "flex" => ("1 0 auto", "0 1 auto"),
        "padding" | "margin" => ("4px 8px", "2px 6px"),
        "-exact-scroll-edge-effect" | "-exact-scroll-edge-effect-style" => ("soft", "hard"),
        "content-visibility" => ("visible", "auto"),
        "rotate" => ("x 20deg", "y 30deg"),
        "user-select" => ("none", "text"),
        "contain-intrinsic-height" => ("auto 32px", "auto 48px"),
        "resize" => ("none", "vertical"),
        "-exact-mode" => ("density=compact", "density=roomy"),
        "-webkit-text-stroke" => ("1px red", "2px blue"),
        "animation" | "-exact-exit-animation" => ("pulse 1s", "fade 2s"),
        "animation-name" => ("pulse", "fade"),
        "animation-duration" | "animation-delay" => ("1s", "2s"),
        "animation-timing-function" => ("ease-in", "ease-out"),
        "animation-iteration-count" => ("1", "2"),
        "animation-direction" => ("normal", "reverse"),
        "animation-fill-mode" => ("forwards", "backwards"),
        "animation-play-state" => ("running", "paused"),
        "-exact-layout-transition" => ("100ms ease-in", "200ms ease-out"),
        "transition" => ("opacity 100ms", "opacity 200ms"),
        "scroll-timeline" | "view-timeline" => ("--first x", "--second y"),
        "scroll-snap-type" => ("x mandatory", "y proximity"),
        "scroll-snap-align" => ("start", "end"),
        "position-area" => ("top", "bottom"),
        "border" | "border-top" | "border-right" | "border-bottom" | "border-left" => {
            ("1px solid red", "2px dashed blue")
        }
        "font" => ("-exact-title1", "-exact-body"),
        "font-family" => ("serif", "monospace"),
        "text-decoration" => ("underline", "line-through"),
        "columns" => ("24px 2", "32px 3"),
        "text-box-edge" => ("cap alphabetic", "ex text"),
        "text-box" => ("trim-both cap alphabetic", "trim-start ex text"),
        "vertical-align" => ("middle", "text-top"),
        "column-rule" => ("1px solid red", "2px solid blue"),
        "clip-path" => (
            "path('M 0 0 L 10 0 L 10 10 Z')",
            "path('M 0 0 L 20 0 L 20 20 Z')",
        ),
        "font-stretch" => ("75%", "125%"),
        "text-fit" => ("shrink 80%", "shrink 90%"),
        "-exact-drag-timeline" => ("--first x", "--second y"),
        "-exact-safe-area" => ("top", "bottom"),
        "-exact-safe-area-padding" => ("20px", "2px 1px"),
        "-exact-additional-safe-area" => ("20px", "-2px 1px"),
        "-exact-safe-area-ignore" => ("container top", "keyboard bottom"),
        "-exact-translate-velocity" => ("2 4", "4 8"),
        "mask" => ("none", "url(#mask)"),
        "marker-start" | "marker-mid" | "marker-end" | "marker" => ("none", "url(#arrow)"),
        _ => return None,
    })
}

fn codec_examples(codec: StyleCodec) -> Option<(&'static str, &'static str)> {
    use StyleCodec::*;
    Some(match codec {
        ColorValue | KeywordColor | Paint => ("red", "blue"),
        Vec2 => ("2px 4px", "4px 8px"),
        Tracks => ("1fr 2fr", "2fr 3fr"),
        Placement => ("1 / 2", "2 / 4"),
        ClipPath | ShapeOutside => ("circle(25%)", "ellipse(25% 35%)"),
        AspectRatio => ("1 / 2", "2 / 1"),
        DashArray => ("1 2", "3 4"),
        Transform => ("translate(2px)", "scale(2)"),
        TransformOrigin => ("left top", "right bottom"),
        PaintOrder => ("fill", "stroke"),
        Filter | BackdropFilter => ("blur(2px)", "blur(4px)"),
        BackgroundImage | MaskImage => ("linear-gradient(red, blue)", "linear-gradient(blue, red)"),
        BoxShadow | TextShadow => ("1px 2px 3px red", "2px 3px 4px blue"),
        FontVariations => ("'wght' 400", "'wght' 700"),
        FontFeatures => ("'liga' 0", "'liga' 1"),
        CornerShape => ("round", "bevel"),
        SymbolPalette => ("red blue", "blue red"),
        DragTimeline => ("x", "y"),
        AnimationTimeline => ("auto", "scroll()"),
        AnimationRange => ("entry 10% exit 90%", "entry 20% exit 80%"),
        TimelineScope | TimelineName => ("--first", "--second"),
        ViewTimelineInset => ("2px", "4px"),
        PositionTryFallbacks => ("flip-block", "flip-inline"),
        _ => return None,
    })
}

#[test]
fn portable_runner_preserves_style_refusals() {
    let plan = contract::compile(
        r#"component App
  view
    column
      view scale=2 transform-origin="left top"
      text "Label" rotate="x 20deg"
      text "Label" visibility="visible"
      text "Label" user-select="text"
"#,
    )
    .unwrap();
    let error = boot(plan).err().expect("portable admission must refuse");
    for key in [
        "style.rotate_axis",
        "value.style.visibility",
        "value.style.user_select",
    ] {
        assert!(error.contains(key), "{key} missing from {error}");
    }
    assert!(!error.contains("transform_origin"), "{error}");
}

#[test]
fn generated_prop_fed_styles_have_inline_plan_and_scene_semantics() {
    let mut failures = Vec::new();
    let mut compiled_once = 0;
    let mut covered = 0;
    for &(property, _, ref target) in STYLE_NAMES {
        let written = contract_syntax::Attr {
            name: property.into(),
            value: contract_syntax::Expr::Number(0.0, Default::default()),
            span: Default::default(),
            written: true,
        };
        let rows = contract_lower::tags::rows(&written);
        let first = rows.first().copied();
        let candidates = examples(property)
            .into_iter()
            .chain(first.and_then(|row| codec_examples(row.codec())))
            .chain(first.into_iter().flat_map(|row| {
                let names = row.enum_names();
                names
                    .iter()
                    .enumerate()
                    .flat_map(move |(i, a)| names[i + 1..].iter().map(move |b| (*a, *b)))
            }))
            .map(|(a, b)| (format!("{a:?}"), format!("{b:?}")))
            .chain([
                ("0.5".into(), "1".into()),
                ("1".into(), "2".into()),
                ("4".into(), "8".into()),
            ])
            .chain(
                matches!(property, "outline" | "outline-style")
                    .then(|| ("true".into(), "false".into())),
            );
        let mut realized = false;
        let mut last_refusal = None;
        for (one, two) in candidates {
            assert_ne!(one, two, "{property}");
            let ty = if one.starts_with('"') {
                "string"
            } else if one == "true" {
                "bool"
            } else {
                "number"
            };
            let body = authored(property);
            let source = format!("keyframes pulse\n  from opacity=0\n  to opacity=1\nkeyframes fade\n  from opacity=1\n  to opacity=0\ncomponent App\n  view\n    column\n      Badge(id=\"a\", value={one})\n      Badge(id=\"b\", value={two})\ncomponent Badge\n  props\n    id: string\n    value: {ty}\n  view\n    {body}\n");
            let result = if property == "-exact-mode" {
                let mut file = contract_syntax::parse(&source).unwrap();
                file.design = Some(contract_syntax::DesignSource {
                    path: "app.forma".into(),
                    home: "app.forma".into(),
                    text: "forma generated\n\naxes\n  density = compact | roomy\n\ntheme\n  ink = #112233\n    when density=roomy: #778899\n".into(),
                    source_id: 1,
                    bindable: false,
                    package: None,
                    root: None,
                });
                let checked = contract_types::check(&file, contract_lower::is_module_tag).unwrap();
                crate::compiled_components::lower_both(&checked, None)
            } else {
                compile_both_source(&source)
            };
            let pair = match result {
                Ok(pair) => pair,
                Err(error) => {
                    last_refusal = Some(error);
                    continue;
                }
            };
            if let (Outcome::Refused(id), _) | (_, Outcome::Refused(id)) = &pair {
                last_refusal = Some(id.clone());
            }
            if let (Outcome::Accepted(compiled), Outcome::Accepted(inline)) = &pair {
                let settled = |plan: &exact_plan::Plan| -> Result<_, String> {
                    let plan = plan.redecode().unwrap();
                    let native: Option<&'static NativeTables> = match property {
                        "transform-origin" | "rotate" | "user-select" => {
                            Some(&NativeTables::UIKIT_TEST)
                        }
                        "writing-mode" => Some(&VERTICAL_TEXT),
                        _ => None,
                    };
                    let runner = match native {
                        Some(native) => {
                            Runner::boot_native(plan, StubData, Default::default(), "/", native)?
                        }
                        None => boot(plan)?,
                    };
                    let rows = ["a", "b"]
                        .map(|id| {
                            let view = find_by_test_id(&runner, id)?;
                            let node = runner.kernel().node(view)?;
                            if property == "-exact-additional-safe-area" {
                                let edges = runner.snapshot().additional.get(&view)?;
                                return Some(vec![format!("{edges:?}")]);
                            }
                            if property == "-exact-safe-area-padding" {
                                let edges = runner.snapshot().safe_padding.get(&view)?;
                                return Some(vec![format!("{edges:?}")]);
                            }
                            if property == "-exact-mode" {
                                return Some(vec![format!(
                                    "{:?}",
                                    node.computed(exact_kernel_style::StyleId::TextColor)
                                )]);
                            }
                            Some(
                                rows.iter()
                                    .map(|&row| {
                                        format!(
                                            "{:?}",
                                            node.style.mask.has(row).then(|| node.style.get(row))
                                        )
                                    })
                                    .collect::<Vec<_>>(),
                            )
                        })
                        .into_iter()
                        .collect::<Option<Vec<_>>>()
                        .ok_or("both named nodes must be mounted")?;
                    Ok((rows, snap_tree(&runner)))
                };
                match (settled(compiled), settled(inline)) {
                    (Ok(a), Ok(b)) if a == b && a.0[0] != a.0[1] => {
                        realized = true;
                        compiled_once += usize::from(!compiled.component_defs.is_empty());
                    }
                    (Ok(a), Ok(b)) if a == b => {
                        last_refusal = Some(format!("both rows settled to {:?}", a.0[0]));
                    }
                    (a, b) => {
                        failures.push(format!("{property}={one}/{two}: {a:?} differs from {b:?}"))
                    }
                }
            }
            if let Err(error) = compare(property, pair, &[]) {
                failures.push(error.lines().next().unwrap().to_owned());
            }
            if realized {
                break;
            }
        }
        if realized {
            covered += 1;
        } else {
            failures.push(format!(
                "{property} {target:?}: no accepted distinct pair ({last_refusal:?})"
            ));
        }
    }
    eprintln!(
        "{covered}/{} properties with distinct realized pairs, {compiled_once} compiled once",
        STYLE_NAMES.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A row under a state is checked by its own name.
#[test]
fn shared_admission_checks_a_row_of_a_state() {
    let source = r#"component App
  view
    column
      Badge(ink=1)
      Badge(ink=0.5)
component Badge
  props
    ink: number
  view
    button "Badge"
      :active
        background-color=ink
"#;
    let (compiled, inline) = compile_both_source(source).unwrap();
    let Outcome::Refused(id) = inline else {
        panic!("inline must refuse the fractional color");
    };
    assert!(matches!(compiled, Outcome::Refused(actual) if actual == id));
}

/// Each keyword that a component keeps in a derive styles its elements as the keyword does where
/// the call is expanded, and a native host admits the same words.
#[test]
fn a_keyword_in_a_derive_keeps_the_meaning_of_the_literal() {
    let mut shared = 0;
    for &(property, _, ref target) in STYLE_NAMES {
        let contract_lower::tags::AttrTarget::Styles(&[row, ..]) = target else {
            continue;
        };
        for word in row.enum_names() {
            for body in [
                "column ROW\n      text \"x\"",
                "text \"x\" ROW",
                "button \"x\" ROW",
            ] {
                let view = body.replace("ROW", &format!("{property}=word"));
                let source = format!("component App\n  view\n    column\n      Card()\n      Card()\ncomponent Card\n  derive word = {word:?}\n  view\n    {view}\n");
                let name = format!("{property}={word:?} in {body}");
                // Types refuse some rows on some elements before either form lowers.
                let Ok(pair) = compile_both_source(&source) else {
                    continue;
                };
                let (Outcome::Accepted(framed), Outcome::Accepted(inline)) = &pair else {
                    let (Outcome::Refused(framed), Outcome::Refused(inline)) = &pair else {
                        panic!("{name}: only one form compiles");
                    };
                    assert_eq!(framed, inline, "{name}");
                    continue;
                };
                shared += usize::from(!framed.component_defs.is_empty());
                let [ours, theirs] = [framed, inline].map(|plan| {
                    let host = exact_core_plan::AdmissionHost::UIKit;
                    let admitted = exact_core_link::DYNAMIC.admit_on(host, plan, |_, _| {});
                    let glyphs = exact_core_plan::needs_tier2_text(plan);
                    (
                        admitted.map(|a| a.missing.into_keys().collect::<Vec<_>>()),
                        glyphs,
                    )
                });
                assert_eq!(ours, theirs, "{name}");
                let [framed, inline] = [framed, inline]
                    .map(|plan| Some(snap_tree(&boot(plan.redecode().unwrap()).ok()?)));
                assert_eq!(framed, inline, "{name}");
            }
        }
    }
    assert!(shared > 100, "{shared}");
}
