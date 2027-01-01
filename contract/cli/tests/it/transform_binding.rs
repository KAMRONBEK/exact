//! Fixed photo-transform authoring: IDREF, four geometry and six release numbers.
use crate::exact_runner::Kernel;
use crate::exact_runner::{agent, DataError, DataSource, Runner};
use exact_kernel_style::PropId;
use exact_plan::{EventKind, Plan, Value};

pub(super) struct NoData;
impl DataSource for NoData {
    fn query(&mut self, name: &str, _: &[Value]) -> Result<Value, DataError> {
        panic!("unexpected query: {name}")
    }
}

/// The handle with `event` bound to `handler`, and its partner (a transform
/// drag needs both, LLP 1057.003 C6) bound to a well-formed `partner`.
fn source(event: &str, params: &str, handler: &str, idref: &str) -> String {
    let (other, other_params) = partner(event);
    format!("component App\n  state value = 0\n  action receive({params})\n    value = 1\n  action partner({other_params})\n    value = 2\n  view\n    column overflow=\"hidden\"\n      column id=\"photo\" width=\"100%\" height=\"100%\" box-sizing=\"border-box\"\n        column testId=\"handle\" transformDragFor={idref} {event}={handler} {other}=partner\n")
}
fn partner(event: &str) -> (&'static str, &'static str) {
    if event == "transformgeometry" {
        ("transformrelease", RELEASE)
    } else {
        ("transformgeometry", GEOMETRY)
    }
}

pub(super) const GEOMETRY: &str = "bw: number, bh: number, pw: number, ph: number";
pub(super) const RELEASE: &str =
    "x: number, y: number, scale: number, vx: number, vy: number, vs: number";

#[test]
fn an_ineligible_transform_target_is_named_with_its_repair() {
    let src = source("transformgeometry", GEOMETRY, "receive", "\"photo\"")
        .replace(" box-sizing=\"border-box\"", "");
    let (plan, warnings) = contract::compile_warned(&src);
    let _runner = Runner::boot(
        plan.unwrap(),
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let warning = warnings
        .iter()
        .find(|w| w.id == "lower-transform-drag-ineligible")
        .unwrap_or_else(|| panic!("missing transform eligibility warning: {warnings:?}"));
    assert!(warning.is_warning());
    assert_eq!(warning.span.line, 9);
    assert!(warning.message.contains("target `photo`"), "{warning}");
    assert!(
        warning.message.contains("box-sizing=\"border-box\""),
        "{warning}"
    );
}

fn eligibility_source(clip: &str, target: &str) -> String {
    source("transformgeometry", GEOMETRY, "receive", "\"photo\"")
        .replace(
            "column overflow=\"hidden\"",
            &format!("column id=\"viewport\" {clip}"),
        )
        .replace(
            "width=\"100%\" height=\"100%\" box-sizing=\"border-box\"",
            target,
        )
}

fn under(src: &str, parent: &str) -> String {
    let (component, view) = src.split_once("  view\n").unwrap();
    let indented: String = view.lines().map(|line| format!("  {line}\n")).collect();
    format!("{component}  view\n    {parent}\n{indented}")
}

const FULL: &str = "width=\"100%\" height=\"100%\" box-sizing=\"border-box\"";
const CLIP: &str = "overflow=\"hidden\"";
const ELIGIBILITY: &str = "lower-transform-drag-ineligible";

fn eligibility(src: &str) -> Vec<contract::CompileError> {
    let (plan, warnings) = contract::compile_warned(src);
    let plan = plan.unwrap_or_else(|e| panic!("{e}\n{src}"));
    Plan::decode(&plan.encode()).unwrap();
    warnings
        .into_iter()
        .filter(|w| w.id == ELIGIBILITY)
        .collect()
}

#[test]
fn static_transform_geometry_failures_name_the_target_or_clip_and_repair() {
    for (clip, target, label, repair) in [
        (
            CLIP.into(),
            FULL.replace("width=\"100%\"", "width=200"),
            "target `photo`",
            "width=\"100%\"",
        ),
        (
            CLIP.into(),
            FULL.replace("height=\"100%\"", "height=\"90%\""),
            "target `photo`",
            "height=\"100%\"",
        ),
        (
            CLIP.into(),
            FULL.replace("width=\"100%\"", "width=\"calc(100% - 1px)\""),
            "target `photo`",
            "width=\"100%\"",
        ),
        (
            CLIP.into(),
            FULL.replace("height=\"100%\"", "height=\"100vh\""),
            "target `photo`",
            "height=\"100%\"",
        ),
        (
            CLIP.into(),
            FULL.replace("width=\"100%\" ", ""),
            "target `photo`",
            "width=\"100%\"",
        ),
        (
            CLIP.into(),
            FULL.replace("height=\"100%\" ", ""),
            "target `photo`",
            "height=\"100%\"",
        ),
        (
            CLIP.into(),
            FULL.replace("border-box", "content-box"),
            "target `photo`",
            "box-sizing=\"border-box\"",
        ),
        (
            "".into(),
            FULL.into(),
            "clip `viewport`",
            "overflow-x=\"hidden\"",
        ),
        (
            "overflow-x=\"hidden\"".into(),
            FULL.into(),
            "clip `viewport`",
            "overflow-y=\"hidden\"",
        ),
        (
            "overflow=\"auto\"".into(),
            FULL.into(),
            "clip `viewport`",
            "overflow-x=\"hidden\"",
        ),
        (
            "overflow=\"hidden visible\"".into(),
            FULL.into(),
            "clip `viewport`",
            "overflow-y=\"hidden\"",
        ),
        (
            format!("{CLIP} padding-inline=1"),
            FULL.into(),
            "clip `viewport`",
            "padding=0",
        ),
        (
            CLIP.into(),
            format!("{FULL} margin-inline=1"),
            "target `photo`",
            "margin=0",
        ),
        (
            CLIP.into(),
            format!("{FULL} padding-inline-end=1"),
            "target `photo`",
            "padding=0",
        ),
        (
            CLIP.into(),
            format!("{FULL} padding-left=1"),
            "target `photo`",
            "padding=0",
        ),
        (
            format!("{CLIP} padding=\"0 1%\""),
            FULL.into(),
            "clip `viewport`",
            "padding=0",
        ),
        (
            CLIP.into(),
            format!("{FULL} border=\"1px solid\""),
            "target `photo`",
            "border-width=0",
        ),
        (
            format!("{CLIP} border-top=\"1px solid\""),
            FULL.into(),
            "clip `viewport`",
            "border-width=0",
        ),
        (
            CLIP.into(),
            format!("{FULL} margin=\"0 -1px\""),
            "target `photo`",
            "margin=0",
        ),
        (
            CLIP.into(),
            format!("{FULL} margin=\"auto\""),
            "target `photo`",
            "margin=0",
        ),
        (
            CLIP.into(),
            format!("{FULL} inset=1"),
            "target `photo`",
            "inset=0",
        ),
        (
            CLIP.into(),
            format!("{FULL} left=\"env(safe-area-inset-left)\""),
            "target `photo`",
            "inset=0",
        ),
        (
            format!("{CLIP} padding=\"calc(10% - 10px)\""),
            FULL.into(),
            "clip `viewport`",
            "padding=0",
        ),
        (
            CLIP.into(),
            format!("{FULL} transform-origin=\"0% 50%\""),
            "target `photo`",
            "transform-origin=\"50% 50%\"",
        ),
        (
            CLIP.into(),
            format!("{FULL} scale=0"),
            "target `photo`",
            "scale=1",
        ),
        (
            CLIP.into(),
            format!("{FULL} rotate=10"),
            "target `photo`",
            "rotate=0",
        ),
        (
            CLIP.into(),
            format!("{FULL} translate=\"10% 0px\""),
            "target `photo`",
            "pixel translation",
        ),
        (
            format!("{CLIP} scale=2"),
            FULL.into(),
            "clip `viewport`",
            "scale=1",
        ),
        (
            format!("{CLIP} translate=\"1px\""),
            FULL.into(),
            "clip `viewport`",
            "identity transform",
        ),
    ] {
        let src = eligibility_source(&clip, &target);
        let warnings = eligibility(&src);
        assert!(
            warnings.iter().any(|w| w.message.contains(label)
                && w.message.contains(repair)
                && w.span.line == if label.starts_with("clip") { 8 } else { 9 }),
            "expected {label}: {repair}; {warnings:?}\n{src}"
        );
        assert!(warnings.iter().all(|w| w.is_warning()));
    }
}

#[test]
fn eligible_transform_styles_follow_shorthand_overrides_and_effective_insets() {
    for (clip, target) in [
        (CLIP.into(), FULL.into()),
        (
            CLIP.into(),
            format!("{FULL} scale=2 translate=\"-12px 3px\""),
        ),
        (
            CLIP.into(),
            format!("{FULL} padding=\"0 0 0 1px\" padding-left=0"),
        ),
        (CLIP.into(), format!("{FULL} margin=\"0%\" inset=\"auto\"")),
        (
            CLIP.into(),
            format!("{FULL} border-width=3 border-style=\"hidden\""),
        ),
        (
            format!("{CLIP} border-width=3 border-style=\"none\""),
            FULL.into(),
        ),
        (
            CLIP.into(),
            format!("{FULL} border=\"1px solid\" border-width=0"),
        ),
        (
            "overflow=\"auto\" overflow-x=\"hidden\" overflow-y=\"hidden\"".into(),
            FULL.into(),
        ),
        ("overflow=\"hidden hidden\"".into(), FULL.into()),
        (
            format!("{CLIP} padding=0 margin=2"),
            format!("{FULL} padding=0"),
        ),
    ] {
        let src = eligibility_source(&clip, &target);
        assert!(eligibility(&src).is_empty(), "{src}");
    }
    for (own, binds) in [("", false), ("box-sizing=\"border-box\"", true)] {
        let src = format!(
            "style Photo\n  box-sizing=\"content-box\"\n{}",
            eligibility_source(
                CLIP,
                &format!("width=\"100%\" height=\"100%\" class=Photo {own}")
            )
        );
        let warnings = eligibility(&src);
        assert_eq!(warnings.is_empty(), binds, "{warnings:?}");
    }
}

#[test]
fn transform_geometry_is_checked_independently_of_scroll_ancestors() {
    for (clip, target, repair, binds) in [
        (CLIP, FULL.to_string(), "", true),
        (
            CLIP,
            FULL.replace(" box-sizing=\"border-box\"", ""),
            "border box",
            false,
        ),
        (
            CLIP,
            FULL.replace("width=\"100%\"", "width=200"),
            "width=\"100%\"",
            false,
        ),
        ("", FULL.to_string(), "clip `viewport`", false),
        (CLIP, format!("{FULL} inset=1"), "inset=0", false),
        (
            "overflow=\"hidden\" padding=1",
            FULL.to_string(),
            "padding=0",
            false,
        ),
    ] {
        let src = eligibility_source(clip, &target);
        for src in [
            under(&src, "scroll height=300"),
            src.replace(
                "        column testId",
                "        scroll height=300\n          column testId",
            ),
        ] {
            let warnings = eligibility(&src);
            if binds {
                assert!(warnings.is_empty(), "{warnings:?}\n{src}");
            } else {
                assert!(
                    warnings.iter().any(|w| w.message.contains(repair)),
                    "{warnings:?}\n{src}"
                );
            }
        }
    }
}

#[test]
fn transform_diagnostics_preserve_view_defaults_in_dialogs() {
    for (target, binds) in [
        (FULL.to_string(), true),
        (FULL.replace(" box-sizing=\"border-box\"", ""), false),
    ] {
        let src = eligibility_source(CLIP, &target);
        for src in [
            under(&src, "dialog"),
            src.replace("column id=\"viewport\"", "dialog id=\"viewport\""),
        ] {
            let warnings = eligibility(&src);
            if binds {
                assert!(warnings.is_empty(), "{warnings:?}\n{src}");
            } else {
                assert!(
                    warnings.iter().any(|w| w.message.contains("target `photo`")
                        && w.message.contains("box-sizing=\"border-box\"")),
                    "{warnings:?}\n{src}"
                );
            }
        }
    }
}

#[test]
fn transform_diagnostics_check_dialog_and_control_path_rows() {
    for parent in [
        "dialog",
        "button appearance=\"none\" aria-label=\"Photo\"",
        "list height=300",
    ] {
        for (row, repair, warns) in [
            ("display=\"none\"", "show it", true),
            ("rotate=10", "rotate=0", true),
            ("inert=true", "inert=false", true),
            ("disabled=true", "disabled=false", true),
            ("inert=(value == 0)", "", false),
            ("rotate=(value == 0 ? 10 : 0)", "", false),
        ] {
            let src = under(
                &eligibility_source(CLIP, FULL),
                &format!("{parent} id=\"outer\" {row}"),
            );
            let warnings = eligibility(&src);
            if warns {
                assert!(
                    warnings
                        .iter()
                        .any(|w| w.message.contains("path element `outer`")
                            && w.message.contains(repair)
                            && w.span.line == 8),
                    "{warnings:?}\n{src}"
                );
            } else {
                assert!(warnings.is_empty(), "{warnings:?}\n{src}");
            }
        }
    }
}

#[test]
fn transform_targets_and_clips_must_be_views() {
    for tag in ["scroll", "button appearance=\"none\" aria-label=\"Photo\""] {
        for (element, label) in [("viewport", "clip `viewport`"), ("photo", "target `photo`")] {
            let src = eligibility_source("overflow=\"hidden\" height=300", FULL).replace(
                &format!("column id=\"{element}\""),
                &format!("{tag} id=\"{element}\""),
            );
            let warnings = eligibility(&src);
            assert!(
                warnings.iter().any(|w| w.message.contains(label)
                    && w.message.contains("plain View")
                    && w.message.contains("`column` or `box`")
                    && w.span.line == if element == "viewport" { 8 } else { 9 }),
                "{warnings:?}\n{src}"
            );
            if element == "viewport" {
                assert!(
                    warnings
                        .iter()
                        .any(|w| w.message.contains("overflow=\"hidden\"")
                            && w.message.contains("padding=0")
                            && w.message.contains("border-width=0")),
                    "{warnings:?}\n{src}"
                );
            }
        }
    }
}

#[test]
fn a_root_transform_target_needs_a_clipping_parent() {
    let src = eligibility_source(CLIP, FULL);
    let (component, view) = src.split_once("  view\n").unwrap();
    let view: String = view
        .lines()
        .skip(1)
        .map(|line| format!("{}\n", line.strip_prefix("  ").unwrap()))
        .collect();
    let src = format!("{component}  view\n{view}");
    let warnings = eligibility(&src);
    assert!(
        warnings.iter().any(|w| w.message.contains("target `photo`")
            && w.message.contains("clipping parent")
            && w.message.contains("`column` or `box`")
            && w.message.contains("overflow=\"hidden\"")
            && w.span.line == 8),
        "{warnings:?}\n{src}"
    );
}

#[test]
fn transform_diagnostics_apply_class_overrides_before_rewriting_transforms() {
    for (class, own, warns) in [
        ("rotate(10deg)", "\"none\"", false),
        ("none", "\"rotate(10deg)\"", true),
        (
            "rotate(10deg)",
            "(value == 0 ? \"none\" : \"rotate(10deg)\")",
            false,
        ),
        ("none", "(value == 0 ? \"rotate(10deg)\" : \"none\")", false),
    ] {
        for (element, label) in [
            ("id=\"photo\"", "target `photo`"),
            ("id=\"viewport\"", "clip `viewport`"),
            ("testId=\"handle\"", "`column` on the handle's path"),
        ] {
            let src = format!(
                "style Photo\n  transform=\"{class}\"\n{}",
                eligibility_source(CLIP, FULL)
                    .replace(element, &format!("{element} class=Photo transform={own}"))
            );
            let warnings = eligibility(&src);
            if warns {
                assert!(
                    warnings
                        .iter()
                        .any(|w| w.message.contains(label) && w.message.contains("rotation")),
                    "{warnings:?}\n{src}"
                );
            } else {
                assert!(warnings.is_empty(), "{warnings:?}\n{src}");
            }
        }
    }
}

#[test]
fn transform_diagnostics_name_statically_inert_or_disabled_path_elements() {
    for prop in ["inert", "disabled"] {
        for (element, label) in [
            ("id=\"photo\"", "target `photo`"),
            ("id=\"viewport\"", "clip `viewport`"),
            ("testId=\"handle\"", "`column` on the handle's path"),
        ] {
            for (value, warns) in [("true", true), ("false", false), ("blocked", false)] {
                let src = eligibility_source(CLIP, FULL)
                    .replace(
                        "  state value = 0\n",
                        "  state value = 0\n  state blocked = true\n",
                    )
                    .replace(element, &format!("{element} {prop}={value}"));
                let warnings = eligibility(&src);
                if warns {
                    assert!(
                        warnings.iter().any(|w| w.message.contains(label)
                            && w.message.contains(&format!("{prop}=false"))),
                        "{warnings:?}\n{src}"
                    );
                } else {
                    assert!(warnings.is_empty(), "{warnings:?}\n{src}");
                }
            }
        }
    }
}

#[test]
fn transform_diagnostics_check_authored_rows_below_controls_and_collections() {
    for parent in [
        "button appearance=\"none\" aria-label=\"Photo\"",
        "button aria-label=\"Photo\"",
        "link aria-label=\"Photo\"",
        "list height=300",
    ] {
        for (target, repair) in [
            (FULL.to_string(), None),
            (
                FULL.replace("width=\"100%\"", "width=200"),
                Some("width=\"100%\""),
            ),
            (
                FULL.replace(" box-sizing=\"border-box\"", ""),
                Some("box-sizing=\"border-box\""),
            ),
        ] {
            let src = under(&eligibility_source(CLIP, &target), parent);
            let warnings = eligibility(&src);
            if let Some(repair) = repair {
                assert!(
                    warnings
                        .iter()
                        .any(|w| w.message.contains("target `photo`") && w.message.contains(repair)),
                    "{warnings:?}\n{src}"
                );
            } else {
                assert!(warnings.is_empty(), "{warnings:?}\n{src}");
            }
        }
    }
}

#[test]
fn transform_diagnostics_assume_no_defaults_below_a_grouped_list() {
    // The grouped sheet writes rows under the author's, so an unwritten row
    // there is not the CSS default.
    for target in [
        FULL.to_string(),
        FULL.replace(" box-sizing=\"border-box\"", ""),
    ] {
        let src = eligibility_source(CLIP, &target);
        let src = under(&under(&src, "section"), "list listStyle=\"inset-grouped\"");
        let warnings = eligibility(&src);
        assert!(warnings.is_empty(), "{warnings:?}\n{src}");
    }
}

#[test]
fn dynamic_transform_values_are_not_rejected_from_their_initial_values() {
    let src = eligibility_source(
        "overflow=clipping padding=pad border-width=pad border-style=line",
        "width=size height=size box-sizing=sizing padding=pad border-width=pad border-style=line margin=offset inset=offset scale=factor translate=shift transform-origin=origin",
    ).replace("  state value = 0\n", "  state value = 0\n  state clipping = \"hidden\"\n  state size = \"100%\"\n  state sizing = \"border-box\"\n  state pad = 0\n  state line = \"none\"\n  state offset = 0\n  state factor = 1\n  state shift = \"0px\"\n  state origin = \"50% 50%\"\n");
    let invalid = src.replace(
        "state sizing = \"border-box\"",
        "state sizing = \"content-box\"",
    );
    for source in [&src, &invalid] {
        assert!(eligibility(source).is_empty());
        assert!(eligibility(&source.replace("overflow=clipping", CLIP)).is_empty());
    }
    // Isolate the solver's fixed clip requirement from other dynamic style rows.
    let choice = "overflow-x=(value == 0 ? \"hidden\" : \"auto\")";
    let clip = eligibility_source(&format!("{choice} overflow-y=\"hidden\""), FULL);
    let plan = contract::compile(&clip).unwrap();
    assert_eq!(
        plan.bindings
            .iter()
            .filter(|b| exact_core_plan::bound_overflow(&plan, b))
            .count(),
        1
    );
    let error = Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .err()
    .expect("an open choice cannot make a box scroll");
    assert!(error.contains(r#""style-binding.computed": 1"#), "{error}");
    let fixed = clip.replace(choice, "overflow-x=\"hidden\"");
    Runner::boot(
        contract::compile(&fixed).unwrap(),
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    // A length relative to a font size is resolved only when the app runs.
    let relative = eligibility_source(CLIP, &format!("{FULL} padding=\"1rem\""));
    let (result, warnings) = contract::compile_warned(&relative);
    result.unwrap();
    assert!(warnings.iter().all(|w| w.id != ELIGIBILITY), "{warnings:?}");
    let choice = format!(
        "style Good\n  box-sizing=\"border-box\"\nstyle Bad\n  box-sizing=\"content-box\"\n{}",
        eligibility_source(
            CLIP,
            "width=\"100%\" height=\"100%\" class=(value == 0 ? Good : Bad)"
        )
    );
    assert!(eligibility(&choice).is_empty());
}

#[test]
fn transform_handlers_compile_bake_roundtrip_and_export_old_and_new_ordinals() {
    for (event, params, ordinal) in [
        ("transformgeometry", GEOMETRY, 15),
        ("transformrelease", RELEASE, 16),
    ] {
        let plan = contract::compile(&source(event, params, "receive", "\"photo\"")).unwrap();
        let plan = contract::bake(plan, NoData).unwrap();
        let plan = Plan::decode(&plan.encode()).unwrap();
        let runner = Runner::boot(
            plan,
            NoData,
            Kernel::with_monospace(),
            Default::default(),
            "/",
        )
        .unwrap();
        let key = runner.kernel().find_by_test_id("handle")[0];
        let handle = runner.kernel().node_by_key(key).unwrap();
        let prop = PropId::from_name("transformDragFor").unwrap();
        assert_eq!(prop as u16, 76);
        assert_eq!(handle.props.str(prop), Some("photo"));
        let event_kind = EventKind::from_name(event).unwrap();
        assert_eq!(event_kind as u8, ordinal);
        assert!(runner.handlers_of(handle.id).contains(&event_kind));
        let tree: serde_json::Value = serde_json::from_str(&agent::tree(&runner)).unwrap();
        assert!(tree["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["props"]["transformDragFor"] == "photo"
                && n["handlers"]
                    .as_array()
                    .is_some_and(|h| h.contains(&serde_json::json!(event)))));
    }
    assert_eq!(EventKind::Heightrelease as u8, 14);
    assert_eq!(EventKind::Navigate as u8, 13);
    assert_eq!(PropId::HeightDragFor as u16, 75);
}

#[test]
fn exact_numeric_arity_and_string_idref_are_required() {
    for (event, params) in [
        ("transformgeometry", GEOMETRY),
        ("transformrelease", RELEASE),
    ] {
        for bad in [
            params.rsplit_once(',').unwrap().0.to_string(),
            format!("{params}, extra: number"),
        ] {
            let e = contract::compile(&source(event, &bad, "receive", "\"photo\""))
                .unwrap_err()
                .to_string();
            assert!(e.contains("handler-arity"), "{e}");
        }
        for ty in ["string", "bool"] {
            let bad = params.replacen("number", ty, 1);
            let e = contract::compile(&source(event, &bad, "receive", "\"photo\""))
                .unwrap_err()
                .to_string();
            assert!(e.contains("type-handler-payload"), "{e}");
        }
        for bad in ["1", "false"] {
            let e = contract::compile(&source(event, params, "receive", bad))
                .unwrap_err()
                .to_string();
            assert!(e.contains("attr-type"), "{e}");
        }
        contract::compile(&source(
            event,
            &format!("origin: string, {params}"),
            "receive(\"photo\")",
            "\"photo\"",
        ))
        .unwrap();
    }
}

#[test]
fn one_transform_handler_without_the_other_is_refused() {
    for (event, params, missing) in [
        ("transformgeometry", GEOMETRY, "transformrelease"),
        ("transformrelease", RELEASE, "transformgeometry"),
    ] {
        let src = format!("component App\n  state value = 0\n  action receive({params})\n    value = 1\n  view\n    column\n      column id=\"photo\"\n        column transformDragFor=\"photo\" {event}=receive\n");
        let e = contract::compile(&src).unwrap_err().to_string();
        assert!(
            e.contains("lower-transform-drag-handlers") && e.contains(&format!("add `{missing}=`")),
            "{e}"
        );
    }
}

#[test]
fn numeric_types_are_rechecked_after_child_action_inlining() {
    for (event, params) in [
        ("transformgeometry", GEOMETRY),
        ("transformrelease", RELEASE),
    ] {
        for invalid in [false, true] {
            let params = if invalid {
                params.replacen("number", "string", 1)
            } else {
                params.into()
            };
            let (other, other_params) = partner(event);
            let src = format!("component App\n  state n = 0\n  action receive({params})\n    n = 1\n  action partner({other_params})\n    n = 2\n  view\n    column\n      Handle(callback=receive, other=partner)\ncomponent Handle\n  props\n    callback: action\n    other: action\n  view\n    column transformDragFor=\"photo\" {event}=callback {other}=other\n");
            let result = contract::compile(&src);
            if invalid {
                assert!(result
                    .unwrap_err()
                    .to_string()
                    .contains("type-handler-payload"));
            } else {
                result.unwrap();
            }
        }
    }
}

#[test]
fn pixel_translate_literals_and_dynamic_template_reach_kernel_rows() {
    let src = "component App\n  state x = 0\n  state y = 0\n  action move(a: number, b: number)\n    x = a\n    y = b\n  view\n    column\n      column testId=\"literal\" translate=\"-12.5px 3px\"\n      column testId=\"dynamic\" translate=`${x}px ${y}px`\n";
    let plan = contract::bake(contract::compile(src).unwrap(), NoData).unwrap();
    let mut r = Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let literal = r.kernel().find_by_test_id("literal")[0];
    assert_eq!(
        r.kernel().node_by_key(literal).unwrap().style.translate,
        exact_kernel_style::Vec2 { x: -12.5, y: 3.0 }
    );
    let dynamic = r.kernel().find_by_test_id("dynamic")[0];
    r.act("move", vec![Value::Number(27.25), Value::Number(-40.0)])
        .unwrap();
    assert_eq!(
        r.kernel().node_by_key(dynamic).unwrap().style.translate,
        exact_kernel_style::Vec2 { x: 27.25, y: -40.0 }
    );
    // A value the row refuses is unset, as CSS does an invalid value at
    // computed-value time, and journaled; the runner goes on.
    r.act("move", vec![Value::Number(1e40), Value::Number(0.0)])
        .unwrap();
    assert_eq!(
        r.kernel().node_by_key(dynamic).unwrap().style.translate,
        exact_kernel_style::Vec2 { x: 0.0, y: 0.0 }
    );
    assert_eq!(
        r.engine
            .journal_lines()
            .iter()
            .filter(|line| line.contains("invalid translate value"))
            .count(),
        1,
    );
    r.act("move", vec![Value::Number(1.0), Value::Number(2.0)])
        .unwrap();
    assert_eq!(
        r.kernel().node_by_key(dynamic).unwrap().style.translate,
        exact_kernel_style::Vec2 { x: 1.0, y: 2.0 }
    );
    for bad in [
        "1 2",
        "20%% 0",
        "calc(1px + 2rem) 0",
        "1px 2px 3px 4px",
        "NaNpx 0",
        "1e39px 0",
    ] {
        let src = format!("component App\n  view\n    column translate=\"{bad}\"\n");
        assert!(contract::compile(&src).is_err(), "{bad}");
    }
}

#[test]
fn scale_takes_one_factor_or_one_for_each_axis() {
    let source = r#"component App
  state x = 1
  state text = "1 50%"
  action size(n: number, next: string)
    x = n
    text = next
  view
    column
      column testId="number" scale=0.5
      column testId="literal" scale="1 0.5"
      column testId="template" scale=`${x} 0.5`
      column testId="text" scale=text
      column testId="choice" scale=(x == 1 ? "1 0.5" : "2")
      for i in [1, 2] key=i
        column testId=`row${i}` scale=`${i} ${x}`
"#;
    let plan = contract::compile(source).unwrap();
    let mut r = Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let factors = |r: &Runner<NoData>, id: &str| {
        let k = r.kernel();
        let scale = k.node_by_key(k.find_by_test_id(id)[0]).unwrap().style.scale;
        [scale.x, scale.y]
    };
    for (id, first, next) in [
        ("number", [0.5, 0.5], [0.5, 0.5]),
        ("literal", [1.0, 0.5], [1.0, 0.5]),
        ("template", [1.0, 0.5], [3.0, 0.5]),
        // An invalid text is unset and journaled.
        ("text", [1.0, 0.5], [1.0, 1.0]),
        ("choice", [1.0, 0.5], [2.0, 2.0]),
        ("row2", [2.0, 1.0], [2.0, 3.0]),
    ] {
        r.act("size", vec![Value::Number(1.0), Value::str("1 50%")])
            .unwrap();
        assert_eq!(factors(&r, id), first, "{id}");
        r.act("size", vec![Value::Number(3.0), Value::str("1 2 3")])
            .unwrap();
        assert_eq!(factors(&r, id), next, "{id}");
    }
    assert!(r
        .engine
        .journal_lines()
        .iter()
        .any(|line| line.contains("invalid scale value")));
    for bad in ["1 2 3", "big", "1 2px", "1, 2", "1 1e39", "1 1e41%"] {
        let src = format!("component App\n  view\n    column scale=\"{bad}\"\n");
        assert!(contract::compile(&src).is_err(), "{bad}");
    }
}

#[test]
fn a_gesture_refuses_a_factor_for_each_axis() {
    for (scale, admitted) in [
        ("0.5", true),
        ("\"2 2\"", true),
        ("(wide ? 2 : 1)", true),
        ("\"1 0.5\"", false),
        ("(wide ? \"1 0.5\" : \"1\")", false),
        ("text", false),
        ("maybe", false),
        ("share", true),
    ] {
        let source = format!(
            "component App\n  state wide = false\n  state text = \"1\"\n  state maybe: string? = none\n  state share: number? = none\n  action flip\n    wide = !wide\n    text = \"2\"\n    maybe = some(\"1 2\")\n    share = some(2)\n  action open\n    wide = false\n  view\n    column scale={scale} gesture=\"long-press(duration=0.35)\" longpress=open\n      button press=flip\n        text \"Flip\"\n"
        );
        let result = contract::compile(&source);
        assert_eq!(result.is_ok(), admitted, "{scale}: {:?}", result.err());
        if let Err(error) = result {
            assert!(
                error.message.contains("one factor for both axes"),
                "{error}"
            );
        }
    }
}

#[test]
fn an_invalid_translate_clears_every_axis_and_the_next_move_recovers() {
    let source = r#"component App
  state position = "25% -3px 4px"
  action move(next: string)
    position = next
  view
    column testId="card" translate=position
"#;
    let plan = contract::compile(source).unwrap();
    let mut r = Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let card = r.kernel().find_by_test_id("card")[0];
    for (text, expected) in [
        ("25% -3px 4px", [25.0, -3.0, 4.0]),
        ("25% -3px 1e40px", [0.0, 0.0, 0.0]),
        ("10% 2px 6px", [10.0, 2.0, 6.0]),
        ("none", [0.0, 0.0, 0.0]),
    ] {
        r.act("move", vec![Value::str(text)]).unwrap();
        let style = &r.kernel().node_by_key(card).unwrap().style;
        assert_eq!(
            [
                style.translate_percent.x,
                style.translate.y,
                style.translate_z
            ],
            expected
        );
    }
    let log = r.engine.journal_lines();
    assert_eq!(
        log.iter()
            .filter(|l| l.contains("invalid translate"))
            .count(),
        1
    );
}
