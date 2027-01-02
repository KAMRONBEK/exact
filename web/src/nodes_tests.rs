//! Table-wide cases use the real static projector and live row writer, with
//! literal HTML/SVG references. The blocking slice pins the browser's verdicts.
use super::{nodes, props};
use exact_kernel_style::{NodeType as N, PropId as P};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .find(|p| p.join("apps/hello/app.json").is_file())
        .unwrap()
        .into()
}

// A literal reference for every projected kind, independent of its disposition.
fn literal(kind: N) -> &'static str {
    match kind {
        N::View | N::Text => "<div></div>",
        N::List | N::ScrollView => "<div style=\"overflow-y:auto;\"></div>",
        N::Image => "<img alt=\"\" src=\"/image.svg\" loading=\"lazy\" decoding=\"async\">",
        N::TextInput => "<input>",
        N::Control => "<button type=\"button\"></button>",
        N::Pressable => "<button type=\"button\" style=\"background:none;border:0;padding:0;font:inherit;color:inherit;\"></button>",
        N::Svg | N::SvgViewport => "<svg></svg>",
        N::SvgGroup => "<g></g>", N::SvgPath => "<path></path>",
        N::SvgPolyline => "<polyline></polyline>", N::SvgPolygon => "<polygon></polygon>",
        N::SvgCircle => "<circle></circle>", N::SvgLine => "<line></line>",
        N::SvgRect => "<rect></rect>", N::SvgEllipse => "<ellipse></ellipse>",
        N::SvgDefs => "<defs></defs>", N::SvgLinearGradient => "<linearGradient></linearGradient>",
        N::SvgRadialGradient => "<radialGradient></radialGradient>", N::SvgStop => "<stop></stop>",
        N::SvgUse => "<use></use>", N::SvgSymbol => "<symbol></symbol>",
        N::SvgClipPath => "<clipPath></clipPath>", N::SvgText => "<text></text>",
        N::SvgTSpan => "<tspan></tspan>", N::SvgMarker => "<marker></marker>",
        N::SvgMask => "<mask></mask>", N::SvgPattern => "<pattern></pattern>",
        N::SvgFe => "<feFlood></feFlood>",
        N::SvgForeignObject => "<foreignObject></foreignObject>", N::SvgFilter => "<filter></filter>",
        N::WebView => r#"<iframe src="https://preview.invalid/" sandbox="" referrerpolicy="no-referrer"></iframe>"#,
        N::Video => "<video></video>",
        _ => panic!("a newly projected kind needs a literal reference"),
    }
}

// These belong to a cell, so their literal reference is a whole table.
fn cell(id: P) -> bool {
    matches!(id, P::Scope | P::ColSpan | P::RowSpan)
}

/// An attribute whose image is compared with its picture.
fn beside_source(id: P) -> bool {
    id.image_hint().is_some() || matches!(id, P::ImagePlaceholder | P::FadeDuration)
}

fn projection(kind: N, property: Option<(P, &str)>, tag_name: &str) -> (String, String) {
    if let Some((id, value)) =
        property.filter(|(id, _)| cell(*id) || matches!(id, P::Datetime | P::TimeFormat))
    {
        let app = root().join("apps/web-fixture/nodes");
        let source = match id {
            P::Datetime => format!("component Case\n  view\n    view id=\"target\"\n      time datetime={value}\n"),
            P::TimeFormat => format!("component Case\n  view\n    view id=\"target\"\n      time datetime=0 format={value}\n"),
            _ => format!("component Scope\n  view\n    table id=\"target\"\n      tbody\n        tr\n          th {}={value}\n", id.name().to_lowercase()),
        };
        let (plan, map) =
            contract::compile_path_source_mapped(&app.join("app.contract"), &source).unwrap();
        let runner = super::boot(plan.clone(), "/").unwrap();
        let page = super::project(
            &runner,
            &map,
            &app,
            &[],
            &mut Default::default(),
            false,
            false,
        )
        .unwrap();
        let plan = crate::plan::Plan::new(&plan);
        let live = crate::resource::children(&plan, None, None, &mut Default::default()).unwrap();
        return (page.html, live);
    }
    let value = property.map_or("\"sample\"", |(_, v)| v);
    let authored = if value == "true" || value == "false" {
        format!("inert={value}")
    } else if !value.starts_with('"') {
        format!("tabindex={value}")
    } else {
        format!("title={value}")
    };
    let tag = if kind == N::WebView {
        "iframe"
    } else if property.is_some_and(|p| p.0 == P::Closedby) {
        "dialog"
    } else {
        "view"
    };
    let extra = if kind == N::SvgFe {
        format!(" lang=\"{tag_name}\"")
    } else if kind == N::Image && property.is_none_or(|(p, _)| beside_source(p)) {
        " lang=\"/image.svg\"".into()
    } else {
        String::new()
    };
    let source = format!(
        "component Case\n  view\n    view id=\"target\"\n      {tag} {authored}{extra}{}\n",
        if kind == N::WebView {
            r#" src="https://preview.invalid/" sandbox="""#
        } else if kind == N::Control {
            " type=\"button\""
        } else {
            ""
        }
    );
    let app = root().join("apps/web-fixture/nodes");
    let (mut plan, map) =
        contract::compile_path_source_mapped(&app.join("app.contract"), &source).unwrap();
    plan.nodes.to_mut()[1].node_type = kind as u8;
    if kind.is_svg_element() {
        plan.nodes.to_mut()[0].node_type = N::Svg as u8;
    }
    let source_prop = if value == "true" || value == "false" {
        P::Inert
    } else if value.starts_with('"') {
        P::Title
    } else {
        P::TabIndex
    };
    for binding in plan.bindings.to_mut().iter_mut() {
        if kind == N::SvgFe
            && binding.kind == exact_plan::BindingKind::Prop
            && binding.id == P::Lang as u16
        {
            binding.id = P::Fe as u16;
        }
        if kind == N::Image
            && property.is_none_or(|(p, _)| beside_source(p))
            && binding.id == P::Lang as u16
        {
            binding.id = P::ImageSource as u16;
        }
        if binding.kind == exact_plan::BindingKind::Prop && binding.id == source_prop as u16 {
            if let Some((id, _)) = property {
                binding.id = id as u16;
            }
        }
    }
    let runner =
        super::boot(plan.clone(), "/").unwrap_or_else(|e| panic!("{kind:?} {property:?}: {e:?}"));
    let page = super::project(
        &runner,
        &map,
        &app,
        &[],
        &mut Default::default(),
        false,
        false,
    )
    .unwrap();
    let plan = crate::plan::Plan::new(&plan);
    let live = crate::resource::children(&plan, None, None, &mut Default::default()).unwrap();
    (page.html, live)
}

pub(crate) fn view_value(id: P) -> Option<String> {
    let props::Disposition::Attribute(_, printer, target) = props::disposition(id) else {
        return None;
    };
    target
        .accepts("div", nodes::HTML)
        .then(|| prop_values(printer, id).remove(0).0)
}

fn prop_values(printer: props::Printer, id: P) -> Vec<(String, String)> {
    if id == P::Scope {
        return ["row", "col"]
            .map(|v| (serde_json::to_string(v).unwrap(), v.into()))
            .into();
    }
    if let Some((values, _)) = id.image_hint() {
        return values
            .iter()
            .map(|v| (serde_json::to_string(v).unwrap(), v.to_string()))
            .collect();
    }
    prop_literal_values(printer, id)
        .into_iter()
        .map(|(a, b)| (a.into(), b.into()))
        .collect()
}
fn prop_literal_values(printer: props::Printer, id: P) -> Vec<(&'static str, &'static str)> {
    use props::Printer::*;
    match printer {
        Presence | InversePresence | Boolean => vec![("true", "true"), ("false", "false")],
        Number if id.widget_aria().and_then(|attr| attr.min) == Some(1) => {
            vec![("2", "2"), ("1", "1")]
        }
        Number if id == P::ColSpan => vec![("2", "2"), ("1000", "1000")],
        Number => vec![("2", "2"), ("0", "0")],
        Reference | References => vec![("\"target\"", "target"), ("\"\"", "")],
        Image => vec![("\"/image.svg\"", "/image.svg")],
        Media => vec![("\"/clip.mp4\"", "/clip.mp4")],
        Tokens => vec![("\"help  next\"", "help next")],
        _ => match id {
            P::AccessibilityRole => vec![("\"button\"", "button"), ("\"checkbox\"", "checkbox")],
            P::AccessibilityPressed => vec![("\"mixed\"", "mixed"), ("\"false\"", "false")],
            P::AccessibilityHasPopup => vec![("\"menu\"", "menu")],
            P::AccessibilityValueNow | P::AccessibilityValueMin | P::AccessibilityValueMax => {
                vec![("\"25\"", "25")]
            }
            P::TimeFormat => vec![("\"date-short\"", "date-short")],
            P::Popover => vec![("\"auto\"", "auto"), ("\"manual\"", "manual")],
            P::Command => vec![("\"show-popover\"", "show-popover")],
            P::Popovertargetaction => vec![("\"toggle\"", "toggle")],
            P::Closedby => vec![("\"any\"", "any")],
            P::Wakelock => vec![("\"screen\"", "screen")],
            P::Orientationlock => vec![("\"portrait\"", "portrait"), ("\"none\"", "none")],
            P::Href => vec![("\"#target\"", "#target")],
            P::X1
            | P::Y1
            | P::X2
            | P::Y2
            | P::Fx
            | P::Fy
            | P::Fr
            | P::TextX
            | P::TextY
            | P::TextDx
            | P::TextDy
            | P::MarkerWidth
            | P::MarkerHeight
            | P::RefX
            | P::RefY => vec![("\"2\"", "2"), ("\"25%\"", "25%")],
            P::Points => vec![("\"2,2 12,8 2,16\"", "2,2 12,8 2,16")],
            P::D => vec![("\"M4 4H28V28H4Z\"", "M4 4H28V28H4Z")],
            P::ViewBox => vec![("\"0 0 64 64\"", "0 0 64 64")],
            _ => vec![("\"sample\"", "sample"), ("\"a & < b\"", "a & < b")],
        },
    }
}

fn cases() -> Value {
    let mut kinds = vec![];
    let mut properties = vec![];
    let mut refused = vec![];
    for kind in N::ALL {
        match nodes::disposition(kind) {
            nodes::Disposition::Element(..) if kind == N::Head => {} // Document metadata is compared with the runner by the root head journey.
            nodes::Disposition::Element(..) | nodes::Disposition::FilterPrimitive => {
                let svg = kind.is_svg_element();
                let (generated, live) = projection(kind, None, "feFlood");
                // The ordinary title is shared context, outside the row under test.
                let reference = literal(kind).replacen('>', " title=\"sample\">", 1);
                let outer = if svg { "svg" } else { "div" };
                kinds.push(
                    json!({"key":format!("{kind:?}"), "generated":generated, "live":live,
                    "reference":format!("<{outer} id=\"target\">{reference}</{outer}>")}),
                );
            }
            nodes::Disposition::Behaviour(why) => {
                assert!(!why.is_empty());
                refused.push(json!({"kind":format!("{kind:?}"),"reason":why}));
            }
        }
    }
    for id in P::ALL {
        if let props::Disposition::Attribute(name, printer, target) = props::disposition(id) {
            let (kind, tag) = match target {
                props::Target::Input
                | props::Target::Type
                | props::Target::FormControl
                | props::Target::Disableable
                | props::Target::Field
                | props::Target::Value => (N::TextInput, "input"),
                props::Target::Image => (N::Image, "img"),
                props::Target::Svg(tags) => match tags.split_ascii_whitespace().next().unwrap() {
                    "svg" => (N::SvgViewport, "svg"),
                    "polyline" => (N::SvgPolyline, "polyline"),
                    "line" => (N::SvgLine, "line"),
                    "radialGradient" => (N::SvgRadialGradient, "radialGradient"),
                    "linearGradient" => (N::SvgLinearGradient, "linearGradient"),
                    "stop" => (N::SvgStop, "stop"),
                    "clipPath" => (N::SvgClipPath, "clipPath"),
                    "text" => (N::SvgText, "text"),
                    "marker" => (N::SvgMarker, "marker"),
                    "mask" => (N::SvgMask, "mask"),
                    "pattern" => (N::SvgPattern, "pattern"),
                    "filter" => (N::SvgFilter, "filter"),
                    "path" => (N::SvgPath, "path"),
                    tag if tag.starts_with("fe") => (N::SvgFe, tag),
                    _ => panic!("SVG scope needs a literal reference"),
                },
                props::Target::Button => (N::Control, "button"),
                props::Target::Dialog => (N::View, "dialog"),
                props::Target::Html(tags) => match tags[0] {
                    "video" => (N::Video, "video"),
                    "button" => (N::Control, "button"),
                    "input" => (N::TextInput, "input"),
                    tag => (N::View, tag),
                },
                props::Target::Link => (N::SvgUse, "use"),
                props::Target::Any => (N::View, "div"),
            };
            for (authored, text) in prop_values(printer, id) {
                if id == P::Loading && text == "only-if-cached" {
                    // The projector fixture bypasses target admission. Check the refusal here.
                    let source = format!(
                        r#"component App:
  view:
    image "/image.svg" loading={authored} alt="Card"
"#
                    );
                    let plan = contract::compile(&source).unwrap();
                    let errors =
                        contract::check_plan_target(&plan, "web", None, &root()).unwrap_err();
                    assert!(errors.iter().any(|e| e.message.contains(&text)));
                    continue;
                }
                let svg = kind.is_svg_element();
                // A dialog's semantic tag is fixed by the element table. Supply it
                // through the same plan path rather than a browser-created twin.
                let (generated, live) = projection(kind, Some((id, &authored)), tag);

                let attribute = if matches!(
                    printer,
                    props::Printer::Presence | props::Printer::InversePresence
                ) {
                    if (text == "true") == (printer == props::Printer::Presence) {
                        format!(" {name}")
                    } else {
                        String::new()
                    }
                } else {
                    format!(" {name}=\"{}\"", super::escape(&text))
                };
                let fixed = if id == P::ImageSource {
                    " alt=\"\" loading=\"lazy\" decoding=\"async\""
                } else if id == P::Loading {
                    " alt=\"\" src=\"/image.svg\" decoding=\"async\""
                } else if matches!(id, P::ImagePlaceholder | P::FadeDuration) {
                    " alt=\"\" src=\"/image.svg\" loading=\"lazy\" decoding=\"async\""
                } else if id == P::Decoding {
                    " alt=\"\" src=\"/image.svg\" loading=\"lazy\""
                } else if id == P::Fetchpriority {
                    if text == "high" {
                        " alt=\"\" src=\"/image.svg\" loading=\"eager\" decoding=\"async\""
                    } else {
                        " alt=\"\" src=\"/image.svg\" loading=\"lazy\" decoding=\"async\""
                    }
                } else if id == P::TimeFormat {
                    " data-exact-epoch=\"0\""
                } else if kind == N::Control {
                    " type=\"button\""
                } else {
                    ""
                };
                let end = if matches!(tag, "input" | "img") {
                    String::new()
                } else {
                    format!("</{tag}>")
                };
                let outer = if svg { "svg" } else { "div" };
                let reference = if cell(id) {
                    format!("<table id=\"target\"><tbody><tr><th{attribute} style=\"font-weight:700;text-align:center;\"></th></tr></tbody></table>")
                } else {
                    format!("<{outer} id=\"target\"><{tag}{attribute}{fixed}>{end}</{outer}>")
                };
                properties.push(json!({"key":format!("{}={authored}",id.name()),"property":id.name(),"attribute":name,
                    "generated":generated,"live":live,"reference":reference}));
            }
        } else {
            let reason = match props::disposition(id) {
                props::Disposition::Behaviour(why)
                | props::Disposition::NotYet(why)
                | props::Disposition::Metadata(why)
                | props::Disposition::Elsewhere(why)
                | props::Disposition::Inert(why) => why,
                props::Disposition::Text => "text content is projected by the element",
                props::Disposition::Element => "the element table projects the semantic tag",
                props::Disposition::Route => "the URL projection owns this row",
                props::Disposition::List(..) => "the list lowering owns containment, estimates and edge margins; its runner and browser comparisons cover these rows",
                props::Disposition::GroupedRow => "the site presentation owns the grouped row flags; its grouped-list comparison covers this row",
                props::Disposition::SwipeRow => "the place of the content among its actions comes from the site; the swipe row comparison covers this row",
                props::Disposition::Attribute(..) => unreachable!(),
            };
            assert!(!reason.is_empty());
            refused.push(json!({"property":id.name(),"reason":reason}));
        }
    }
    let plan = contract::compile("component Runtime\n  state on = true\n  view\n    column\n      svg\n      view inert=on\n      video muted=on\n").unwrap();
    let plan = crate::plan::Plan::new(&plan);
    let mut runtime = include_str!("resource.js")
        .split_once("function patch(")
        .unwrap()
        .1
        .split_once("r.exact=")
        .unwrap()
        .0
        .to_string();
    runtime.insert_str(0, "function patch(");
    nodes::runtime(&plan, &mut runtime).unwrap();
    json!({"kinds":kinds,"properties":properties,"refused":refused,"runtime":runtime})
}

#[test]
#[ignore = "run by web/tests/nodes-browser.test.mjs"]
fn nodes_cases_for_browser() {
    let mut data = cases();
    data["filters"] = release_page(FILTERS).into();
    let live = |region: &str, offset: &str| {
        release_page(&format!(
            r##"component App:
  state shift = 3
  action move:
    shift = 4
  view:
    column:
      button "Move" press=move
      svg width=160 height=80:
        defs:
          filter id="shadow" filterUnits="userSpaceOnUse" {region}:
            feOffset dy=shift {offset}
        rect width=50 height=50 filter="url(#shadow)"
"##
        ))
    };
    data["live_filter"] = live(
        "height=(shift * 20)",
        r#"width=(shift == 3 ? "60%" : "80%")"#,
    )
    .into();
    data["live_offset"] = live("height=80", "").into();
    data["descriptions"] = release_page(DESCRIPTIONS).into();
    data["description_frames"] = description_frames();
    data["spans"] = release_page(SPANS).into();
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    std::fs::copy(
        root().join("apps/web-fixture/nodes/live.contract"),
        app.join("app.contract"),
    )
    .unwrap();
    std::fs::copy(root().join("apps/hello/app.json"), app.join("app.json")).unwrap();
    data["list_page"] = crate::tests::publish(app, &app.join("site")).into();
    data["static_page"] = crate::tests::app_index("web-fixture/nodes").into();
    std::fs::write(
        std::env::var("EXACT_NODES_CASES").unwrap(),
        serde_json::to_vec_pretty(&data).unwrap(),
    )
    .unwrap();
}

fn recorded() -> Value {
    serde_json::from_slice(
        &std::fs::read(root().join("web/tests/nodes-chrome.json"))
            .expect("run the node browser comparison to record its verdicts"),
    )
    .unwrap()
}

fn differences(data: &Value, recorded: &Value) -> Vec<String> {
    let mut failures: Vec<_> = ["kinds", "properties"]
        .into_iter()
        .flat_map(|table| data[table].as_array().unwrap())
        .filter_map(|case| {
            let entry = &recorded[case["key"].as_str().unwrap()];
            (entry["same"] != true
                || ["generated", "live", "reference"]
                    .iter()
                    .any(|field| entry[*field] != case[*field]))
            .then(|| case["key"].as_str().unwrap().to_string())
        })
        .collect();
    for field in ["runtime", "refused"] {
        if data[field] != recorded[format!("${field}")] {
            failures.push(field.into());
        }
    }
    failures
}

#[test]
#[ignore = "hourly: nodes and props hold the recorded browser verdicts"]
fn nodes_and_props_hold_the_recorded_browser_verdicts() {
    let failures = differences(&cases(), &recorded());
    assert!(failures.is_empty(), "browser verdicts differ: {failures:?}");
}

#[test]
#[ignore = "hourly: nodes seeded mutations fail the recorded browser comparison"]
fn nodes_seeded_mutations_fail_the_recorded_browser_comparison() {
    let data = cases();
    let recorded = recorded();
    assert!(differences(&data, &recorded).is_empty());
    for (table, key, from, to) in [
        (
            "runtime",
            "runtime",
            "document.createElementNS(row.ns,row.tag)",
            "document.createElement(row.tag)",
        ),
        (
            "properties",
            "accessibilityControls=\"target\"",
            "target",
            "absent",
        ),
        (
            "properties",
            "disabled=false",
            "attrs:{}",
            "attrs:{disabled:'false'}",
        ),
        (
            "properties",
            "placeholder=\"sample\"",
            "tag:'input'",
            "tag:'div'",
        ),
    ] {
        let mut seed = data.clone();
        let value = if table == "runtime" {
            &mut seed["runtime"]
        } else {
            &mut seed[table]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|c| c["key"] == key)
                .unwrap()["live"]
        };
        let original = value.as_str().unwrap();
        assert!(original.contains(from), "{key} needs the seeded operation");
        *value = original.replace(from, to).into();
        assert!(
            differences(&seed, &recorded)
                .iter()
                .any(|failure| failure == key),
            "{key} seed escaped"
        );
    }
}

#[test]
fn nodes_live_reference_targets_are_checked_before_publication() {
    let source = include_str!("../../apps/web-fixture/nodes/live.contract");
    for (seed, accepted) in [
        (source.to_string(), true),
        (
            source.replace("view id=\"target\"", "view id=\"absent\""),
            false,
        ),
    ] {
        let plan = contract::compile(&seed).unwrap();
        let plan = crate::plan::Plan::new(&plan);
        let mut census = crate::census::Census::default();
        let result = crate::resource::children(&plan, None, None, &mut census);
        if accepted {
            result.unwrap();
        } else {
            result.unwrap();
            assert!(census
                .refusals
                .values()
                .any(|d| d.message.contains("target sites []")));
        }
    }
}

#[test]
fn nodes_item_boolean_selects_presence_removal_without_state_reads() {
    let source = include_str!("../../apps/web-fixture/nodes/live.contract")
        .replace("disabled=disabled", "disabled=false");
    let plan = contract::compile(&source).unwrap();
    let plan = crate::plan::Plan::new(&plan);
    let mut runtime = include_str!("resource.js").to_string();
    nodes::runtime(&plan, &mut runtime).unwrap();
    assert!(runtime.contains("if(value===null)node.removeAttribute(name)"));
}

#[test]
fn a_progress_value_that_turns_none_leaves_the_attribute_out() {
    for (value, removes) in [("some(1)", true), ("1", false)] {
        let source = format!(
            "component App\n  state value = {value}\n  action go\n    value = {value}\n  view\n    column\n      button \"Go\" press=go\n      progress value=value max=4\n"
        );
        let plan = contract::compile(&source).unwrap();
        let plan = crate::plan::Plan::new(&plan);
        let mut runtime = include_str!("resource.js").to_string();
        nodes::runtime(&plan, &mut runtime).unwrap();
        let remove = "if(value===null)node.removeAttribute(name)";
        assert_eq!(runtime.contains(remove), removes, "{value}");
    }
}

#[test]
fn row_ids_share_an_encoding_until_the_row_returns_or_throws() {
    let source = r#"component Rows:
  view:
    column:
      for i in range(2) key=i:
        column:
          text "One" id="a"
          text "Two" id="b"
          text "Three" id="c"
          text "Four" id="d"
          text "Five" id="e"
"#;
    let mixed = source.replace(r#"id="e""#, "id=`e-${i}`");
    let mixed = contract::compile(&mixed).unwrap();
    let mixed = crate::plan::Plan::new(&mixed);
    assert!(!props::idref::shared_suffix(&mixed));

    let plan = contract::compile(source).unwrap();
    let plan = crate::plan::Plan::new(&plan);
    let each = crate::resource::RUNTIME
        .lines()
        .find(|s| s.starts_with("function each("))
        .unwrap();
    assert!(nodes::scoped_ids(&plan));
    let site = plan
        .view_nodes()
        .find(|(site, _)| props::idref::repeated_id(&plan, *site).is_some())
        .unwrap()
        .0;
    let id = props::idref::instance_id(&plan, site, site, "details");
    for flat in [false, true] {
        let runtime = crate::resource::each_runtime(&plan, each, flat).unwrap();
        assert_eq!(runtime.matches("id+':'+ordinal").count(), 1, "{runtime}");
        crate::tests::run_js(&format!(
            r#"{runtime}
const encode=globalThis.encodeURIComponent;
let calls=0;
const encodeURIComponent=s=>{{calls++;return encode(s)}};
const key=v=>v;
const ids=each([1,1],key,(_,row)=>{{
  if(row!==$ids.at(-1))throw 'wrong row';
  const first={id};
  try{{each([2],key,()=>{{if({id}===first)throw 'parent';throw 'stop'}})}}
  catch(e){{if(e!=='stop')throw e}}
  if(first!=={id})throw 'lost parent';
  return [first];
}});
if(ids[0]===ids[1]||$ids.length||calls!==4)throw Error([ids,calls]);"#
        ));
    }
}

#[test]
fn seeded_property_hooks_refuse_missing_and_duplicate_anchors() {
    let plan =
        contract::compile(include_str!("../../apps/web-fixture/wprops/app.contract")).unwrap();
    let plan = crate::plan::Plan::new(&plan);
    let html = format!(
        "<script>(()=>{{const source=$image(value);{}</script>",
        include_str!("resource.js")
    );
    nodes::insert_helpers(&mut html.clone(), &props::image_runtime(&plan)).unwrap();
    let anchor = "<script>(()=>{";
    assert_eq!(html.matches(anchor).count(), 1);
    for replacement in [String::new(), anchor.repeat(2)] {
        assert!(nodes::insert_helpers(
            &mut html.replacen(anchor, &replacement, 1),
            &props::image_runtime(&plan)
        )
        .is_err());
    }
    let each = crate::resource::RUNTIME
        .lines()
        .find(|s| s.starts_with("function each("))
        .unwrap();
    assert!(nodes::scoped_ids(&plan));
    for flat in [false, true] {
        assert!(crate::resource::each_runtime(&plan, each, flat)
            .unwrap()
            .contains("finally{$ids.pop();}"));
        for anchor in ["function each(", "return emit(v,id+':'+ordinal);"] {
            for replacement in [String::new(), anchor.repeat(2)] {
                assert!(crate::resource::each_runtime(
                    &plan,
                    &each.replace(anchor, &replacement),
                    flat
                )
                .is_err());
            }
        }
    }
}
#[test]
fn seeded_viewport_metadata_refuses_conflicting_values() {
    let source = "component Meta\n  view\n    column\n      view viewport-fit=\"cover\"\n";
    let plan = contract::compile(source).unwrap();
    let plan = crate::plan::Plan::new(&plan);
    assert_eq!(
        props::viewport_meta(&plan, false, None).unwrap(),
        ",viewport-fit=cover"
    );
    let plan =
        contract::compile(&format!("{source}      view viewport-fit=\"contain\"\n")).unwrap();
    let plan = crate::plan::Plan::new(&plan);
    assert!(props::viewport_meta(&plan, false, None)
        .unwrap_err()
        .1
        .contains("conflicts"));
}
#[test]
fn image_sources_refuse_unsafe_constant_urls_by_name() {
    use exact_kernel_style::{PropId, PropValue};
    for source in [
        "javascript:alert(1)",
        "data:image/svg+xml,x",
        "file:///image.png",
        " app:/private",
        "x\ny.png",
        "x\u{85}y.png",
    ] {
        assert!(
            props::attribute(
                None,
                PropId::ImageSource,
                &PropValue::Str(source.into()),
                "img",
                nodes::HTML
            )
            .is_err(),
            "{source}"
        );
    }
    for source in [
        "/image.png",
        "image.png",
        "https://images.example/a.png",
        "HTTP://images.example/a.png",
        "HTTP:relative.svg",
    ] {
        props::attribute(
            None,
            PropId::ImageSource,
            &PropValue::Str(source.into()),
            "img",
            nodes::HTML,
        )
        .unwrap();
    }
}

#[test]
fn seeded_symbol_hook_refuses_absent_and_duplicate_contents() {
    let plan = exact_plan::Plan::default();
    let plan = crate::plan::Plan::new(&plan);
    plan.facts.live_rows.borrow_mut().artwork = true;
    let html = include_str!("resource.js").to_owned();
    nodes::runtime(&plan, &mut html.clone()).unwrap();
    let anchor = "else patch(node,row.children);";
    assert_eq!(html.matches(anchor).count(), 1);
    let guarded = "else patchRows(node,row.children);";
    for replacement in [
        String::new(),
        format!("{anchor}{anchor}"),
        format!("{guarded}{guarded}"),
        format!("{anchor}{guarded}"),
    ] {
        let mut broken = html.replacen(anchor, &replacement, 1);
        let error = nodes::runtime(&plan, &mut broken).unwrap_err();
        assert!(
            error.contains("symbol contents"),
            "{replacement:?}: {error}"
        );
    }
}

#[test]
fn symbol_hook_finds_the_guarded_child_descent() {
    let plan = exact_plan::Plan::default();
    let plan = crate::plan::Plan::new(&plan);
    plan.facts.live_rows.borrow_mut().artwork = true;
    let mut guarded = crate::events::guard_patch(include_str!("resource.js")).unwrap();
    assert!(!guarded.contains("else patch(node,row.children);"));
    nodes::runtime(&plan, &mut guarded).unwrap();
    assert_eq!(
        guarded
            .matches("else if(row.attrs['data-symbol']!=null)")
            .count(),
        1
    );
    assert!(guarded.contains(
        "$paintSymbol(node,row.attrs['data-symbol']);else patchRows(node,row.children);"
    ));
}

#[test]
fn portable_symbol_rows_and_unknown_platform_names_have_named_outcomes() {
    let raw = exact_plan::Plan::default();
    let plan = crate::plan::Plan::new(&raw);
    let add = props::symbol(&plan, "symbol:add").unwrap();
    assert!(add.content.contains("M12 5v14M5 12h14"));
    assert!(props::symbol(&plan, "symbol:sf/flag.checkered")
        .unwrap_err()
        .contains("no licensed portable web glyph"));
}

mod property_acceptance {
    use crate as exact_static_web;
    include!("../tests/wprops.rs");
}

mod back_hint_acceptance {
    use crate as exact_static_web;
    include!("../tests/back_hint.rs");
}

mod finite_acceptance {
    use crate as exact_static_web;
    include!("../tests/finite_values.rs");
}
mod controls_acceptance {
    use crate as exact_static_web;
    include!("../tests/dynamic_controls.rs");
}

mod initializer_acceptance {
    use crate as exact_static_web;
    include!("../tests/state_inputs.rs");
}

mod value_acceptance {
    use crate as exact_static_web;
    include!("../tests/value_projections.rs");
}

mod routed_items_acceptance {
    use crate as exact_static_web;
    include!("../tests/routed_items.rs");
}

#[test]
fn href_refuses_unsafe_constant_and_svg_urls_by_name() {
    use exact_kernel_style::{PropId, PropValue};
    for bad in [
        "javascript:alert(1)",
        "  JaVaScRiPt:alert(1)",
        "javascript:alert(1)#x",
        "data:text/html,<script>alert(1)</script>",
        "vbscript:msgbox(1)",
        "file:///etc/passwd",
        "https://example.com\n",
        "#frag\x00",
    ] {
        for (tag, ns) in [
            ("a", nodes::HTML),
            ("use", nodes::SVG),
            ("image", nodes::SVG),
        ] {
            assert!(
                props::attribute(None, PropId::Href, &PropValue::Str(bad.into()), tag, ns).is_err(),
                "{tag} should refuse {bad:?}"
            );
        }
    }
    for ok in [
        "/about",
        "#section",
        "https://example.com/a?b=1#c",
        "HTTP://example.com",
        "mailto:user@example.com",
        "tel:+15551234567",
        "relative.html",
    ] {
        for (tag, ns) in [("a", nodes::HTML), ("use", nodes::SVG)] {
            props::attribute(None, PropId::Href, &PropValue::Str(ok.into()), tag, ns).unwrap();
        }
    }
}

#[test]
fn chrome_properties_without_a_presenter_refuse_with_the_mechanism_and_fix() {
    for id in [
        P::ContextPreview,
        P::ContextTarget,
        P::ContextMagnify,
        P::BackgroundMaterial,
        P::MenuRemove,
        P::MenuKeys,
    ] {
        let props::Disposition::Behaviour(reason) = props::disposition(id) else {
            panic!("{} needs its declared refusal", id.name())
        };
        assert!(
            reason.contains("needs") && reason.contains("; use "),
            "{reason}"
        );
        let result = props::attribute(
            None,
            id,
            &exact_kernel_style::PropValue::Bool(true),
            "button",
            nodes::HTML,
        );
        assert!(
            result.is_err(),
            "{} must emit no inert attribute",
            id.name()
        );
        assert!(result.unwrap_err().contains(id.name()));
    }
}

#[test]
fn grouped_separator_uses_its_site_presentation() {
    let emission = props::attribute(
        None,
        P::GroupedRowSeparator,
        &exact_kernel_style::PropValue::Bool(true),
        "div",
        nodes::HTML,
    );
    assert!(
        emission.is_err(),
        "the generic property printer emitted a grouped separator without its row site: {emission:?}"
    );
}

#[path = "../tests/support/author.rs"]
mod author;

#[allow(dead_code)]
#[path = "../tests/support/core_engine.rs"]
mod core_engine;

const DESCRIPTIONS: &str = include_str!("../tests/descriptions.contract");

const SPANS: &str = r#"component App:
  state wide = true
  action flip:
    wide = !wide
  view:
    main:
      table:
        tr:
          th colspan=(wide ? 2 : 1):
            text "Hours"
        tr:
          td rowspan=(wide ? 0 : 1):
            text "Weekdays"
          td:
            text "Morning"
        tr:
          td:
            text "Afternoon"
      button "Change" press=flip
"#;

#[test]
fn changing_cell_spans_alone_select_turns() {
    let compiled = contract::compile(SPANS).unwrap();
    let plan = crate::plan::Plan::new(&compiled);
    assert!(crate::active::needs_turns(&plan));
}

/// The runner refuses a `dd` directly inside a `for`. The browser test checks
/// those rows separately, after the boxes shared with the runner.
fn description_frames() -> Value {
    let viewport = exact_plan_analysis::viewport::Viewport {
        width: 800.into(),
        height: 800.into(),
        ..Default::default()
    };
    let (source, _) = DESCRIPTIONS.split_once("      dl testId=\"rows\"").unwrap();
    let plan = contract::compile(source).unwrap();
    let mut runner = core_engine::TestRunner::boot(plan, (), viewport, "/").unwrap();
    let mut read = |change: bool| {
        if change {
            runner.act("change", vec![]).unwrap();
        }
        let scene = runner.scene();
        let snapshot = runner.snapshot();
        let page = snapshot.find_by_test_id("page").unwrap();
        let mut frames = serde_json::Map::new();
        // Scene positions are relative to the parent. Compare in page coordinates.
        let mut nodes: Vec<_> = scene
            .item(page)
            .unwrap()
            .children
            .iter()
            .map(|&n| (n, 0., 0.))
            .collect();
        while let Some((id, x, y)) = nodes.pop() {
            let item = scene.item(id).unwrap();
            let (x, y) = (x + item.node.x, y + item.node.y);
            if let Some(name) = snapshot.node(id).and_then(|n| n.props.str(P::TestId)) {
                frames.insert(
                    name.into(),
                    json!([x, y, item.node.width, item.node.height]),
                );
            }
            nodes.extend(item.children.iter().map(|&n| (n, x, y)));
        }
        Value::Object(frames)
    };
    json!([read(false), read(true), read(true)])
}

const FILTERS: &str = include_str!("../tests/svg-filters.contract");

fn release_page(source: &str) -> String {
    let (_temp, mut request) = crate::regressions_tests::fixture(source);
    request.development = false;
    let mut site = crate::prepare(&request).unwrap();
    String::from_utf8(site.files.remove("index.html").unwrap()).unwrap()
}

#[test]
fn description_lists_and_spanning_cells_publish_without_script() {
    let html = release_page(
        r#"component App:
  view:
    main:
      dl margin=0 margin-top="unset":
        dt:
          text "Name"
        dd margin-block=0 margin-left="unset" margin-right=4:
          text "Ada"
      table:
        tbody:
          tr:
            th colspan=2 rowspan=0:
              text "All"
"#,
    );
    assert!(!html.contains("<script"));
    for expected in [
        "[data-exact-layout=d]{margin-block:1em}",
        r#"<dl data-exact-layout="d" style="margin-top:revert-layer;margin-right:0px;margin-bottom:0px;margin-left:0px;"><dt>"#,
        r#"<dd style="margin-top:0px;margin-right:4px;margin-bottom:0px;margin-left:revert-layer;">"#,
        r#"<th colspan="2" rowspan="0""#,
    ] {
        assert!(html.contains(expected), "{expected}: {html}");
    }
}

#[test]
fn only_fixed_description_list_margins_can_drop_the_layout_rule() {
    for (margins, needs_rule) in [
        ("margin=8", false),
        ("margin-top=8 margin-bottom=9", false),
        (
            r#"margin-bottom=8 margin-top=(viewport.pointer == "coarse" ? "unset" : "4px")"#,
            true,
        ),
        (
            r#"margin-bottom=8 margin-top=(viewport.width < 600 ? "unset" : "4px")"#,
            true,
        ),
    ] {
        let html = release_page(&format!(
            r#"type Window = {{ pointer: string, width: number }}
component App:
  resource viewport = exactViewport() as shape Window
  view:
    dl {margins}:
      dt:
        text "Name"
      dd:
        text "Ada"
"#
        ));
        assert_eq!(
            html.contains(r#"data-exact-layout="d""#),
            needs_rule,
            "{html}"
        );
        assert_eq!(html.contains("margin-block:1em"), needs_rule, "{html}");
    }
}

#[test]
fn mounted_description_lists_can_inherit_either_block_axis() {
    for (margins, needs_rule) in [("margin-top=8 margin-bottom=9", true), ("margin=8", false)] {
        let (_temp, mut request) = crate::regressions_tests::fixture(&format!(
            r#"component App:
  view:
    dl {margins}:
      dt:
        text "Name"
      dd:
        text "Ada"
"#
        ));
        request.development = false;
        for (file, embed) in [("index.html", false), ("index.js", true)] {
            request.fragment = (!embed).then(|| "terms".into());
            let mut census = crate::census::Census::default();
            census.embed = embed.then(Default::default);
            let site = crate::prepare_recorded(&request, &mut census).unwrap();
            let output = std::str::from_utf8(&site.files[file]).unwrap();
            for part in [
                "<dl data-exact-layout=",
                "[data-exact-layout=d]{margin-block:1em}",
            ] {
                assert_eq!(output.contains(part), needs_rule, "{file} {margins} {part}");
            }
        }
    }
}

#[test]
fn svg_filters_use_local_definitions_without_script() {
    let html = release_page(FILTERS);
    assert!(!html.contains("<script"));
    for expected in [
        r#"id="raised""#,
        r#"height="80""#,
        r#"filterUnits="userSpaceOnUse""#,
        r#"stdDeviation="1.2""#,
        r#"dy="-3.6""#,
        r#"<feMergeNode in="light""#,
        "url(#raised)",
    ] {
        assert!(html.contains(expected), "{expected} in {html}");
    }
    let fixed = FILTERS
        .replace("  view:", "  state shift = 3\n  view:")
        .replace("dy=3", "dy=shift");
    assert_eq!(release_page(&fixed), html);
}

const LIGHTING: &str = r##"component App:
  view:
    svg width=40 height=40:
      filter id="lit" primitiveUnits="userSpaceOnUse":
        feTurbulence type="fractalNoise" baseFrequency="0.05 0.1" numOctaves=2 seed=1 stitchTiles="stitch" result="noise"
        feDisplacementMap in="SourceGraphic" in2="noise" scale=2 xChannelSelector="R" yChannelSelector="G"
        feMorphology operator="dilate" radius="1 2"
        feDiffuseLighting surfaceScale=2 diffuseConstant=1 lighting-color="white" kernelUnitLength="1 2":
          fePointLight x=3 y=4 z=5
        feSpecularLighting specularConstant=1 specularExponent=4:
          feSpotLight x=5 y=6 z=7 pointsAtX=1 pointsAtY=2 pointsAtZ=3 limitingConeAngle=50
        feDiffuseLighting:
          feDistantLight azimuth=45 elevation=50
        feFlood flood-color="red" flood-opacity=0.5 x="10%" width="25%"
        feBlend in2="noise" mode="multiply"
        feDropShadow dx=2 dy=3 stdDeviation=4
        feComponentTransfer:
          feFuncR type="linear" slope=1 intercept=0
          feFuncG type="gamma" amplitude=1 exponent=2 offset=0
          feFuncB type="table" tableValues="0 1"
          feFuncA type="identity"
        feTile
        feConvolveMatrix order=1 kernelMatrix="1" preserveAlpha="true"
        feColorMatrix type="saturate" values="0.8"
      rect width=30 height=30 filter="url(#lit)"
"##;

#[test]
fn svg_filters_name_the_unsupported_elements_on_native_targets() {
    let fixtures = [FILTERS, LIGHTING].map(crate::regressions_tests::fixture);
    let mut tags = contract_lower::vocab::tags();
    tags.retain(|(_, tag)| matches!(tag.node_type, N::SvgFilter | N::SvgFe));
    assert_eq!(tags.len(), 25);
    for host in ["ios", "macos", "android", "linux", "windows"] {
        let mut errors = Vec::new();
        for (_, request) in &fixtures {
            let entry = request.app.join("app.contract");
            errors.extend(
                contract::compile_path_ported_for_target(&entry, host)
                    .err()
                    .unwrap(),
            );
        }
        for (tag, _) in &tags {
            let name = format!("`{tag}`");
            assert!(
                errors.iter().any(|e| e.message.contains(&name)
                    && e.message.contains(host)
                    && e.message.contains("web")),
                "{host} did not name {tag}: {errors:?}"
            );
        }
    }
}

#[test]
fn svg_filters_keep_primitive_attributes_and_nested_children() {
    let (_temp, request) = crate::regressions_tests::fixture(LIGHTING);
    let site = crate::prepare(&request).unwrap();
    let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
    for attr in [
        "type=\"fractalNoise\"",
        "xChannelSelector=\"R\"",
        "scale=\"2\"",
        "radius=\"1 2\"",
        "kernelUnitLength=\"1 2\"",
        "z=\"5\"",
        "pointsAtY=\"2\"",
        "width=\"25%\"",
        "dx=\"2\"",
        "order=\"1\"",
        "type=\"saturate\"",
    ] {
        assert!(html.contains(attr), "{attr} in {html}");
    }
}

#[test]
fn svg_filters_reject_foreign_tags_and_attributes() {
    for tag in ["script", "feImage", "path", "feFlood onclick=alert"] {
        let mut props = exact_kernel_style::PropList::new();
        props.set(P::Fe, tag.into());
        assert!(nodes::element(N::SvgFe, &props).is_err(), "{tag}");
    }
    let external = FILTERS.replace("url(#raised)", "url(https://example.com/art.svg#raised)");
    let (_temp, request) = crate::regressions_tests::fixture(&external);
    assert!(crate::prepare(&request).is_err());
    for seed in [
        "feFlood href=\"https://example.com/image\"",
        "feImage href=\"https://example.com/image\"",
        "feOffset onclick=\"run()\"",
        "feOffset stdDeviation=4",
        "fePointLight z=1",
    ] {
        let (_temp, request) = crate::regressions_tests::fixture(
            &FILTERS.replace("feGaussianBlur stdDeviation=1.2", seed),
        );
        assert!(crate::prepare(&request).is_err(), "{seed}");
    }
}

/// The stylesheet of the browser fixes a modal dialog to the viewport. An inline position
/// would replace that and put the dialog at the top of a scrolled page. An inline display would
/// show a closed dialog.
#[test]
fn a_dialog_leaves_its_position_and_display_to_the_browser() {
    let manifest = r#"{"name":"Ask","app":{"id":"com.example.ask","name":"Ask"}}"#;
    let tag = |attributes: &str, child: &str| {
        let source = format!(
            "component App:\n  state n = 0\n  action ask:\n    n = n + 1\n    showModal(\"ask\")\n  view:\n    column:\n      button \"Ask\" press=ask\n      text n\n      dialog id=\"ask\" aria-label=\"Ask\"{attributes}:\n        {child}\n"
        );
        let (dir, result) = crate::tests::build_app(manifest, &source, false);
        assert_eq!(result.exit_code, 0, "{result:?}");
        let html = std::fs::read_to_string(dir.path().join("out/index.html")).unwrap();
        let dialog = html.split_once("<dialog").unwrap().1;
        dialog.split_once('>').unwrap().0.to_string()
    };
    let text = "text \"Sure?\"";
    assert!(!tag("", text).contains("position:"));
    assert!(tag(" position=\"absolute\"", text).contains("position:absolute"));
    let scroll = "scroll height=\"100%\":\n          text \"Sure?\"";
    assert!(!tag("", scroll).contains("class="));
}

/// A live `time` keeps the texts it can show in the same property. They are no button's titles.
#[test]
fn a_live_time_prints_no_button_titles() {
    let props::Disposition::Attribute(_, _, target) = props::disposition(P::TextReservation) else {
        panic!("the titles need an attribute");
    };
    assert!(target.accepts("div", nodes::HTML));
    assert!(!target.accepts("time", nodes::HTML));
}

#[test]
fn keyboard_context_leaves_bound_web_editors_unchanged() {
    let source = r#"component App:
  state draft = "Start"
  state query = "Find"
  view:
    column:
      textarea bind=draft aria-label="Draft" keyboardDismissMode="interactive" -exact-keyboard-context="writing-role"
      input bind=query aria-label="Search" -exact-keyboard-context="search-role"
      text `${draft} ${query}`
"#;
    let plain = source
        .replace(r#" -exact-keyboard-context="writing-role""#, "")
        .replace(r#" -exact-keyboard-context="search-role""#, "");
    let publish = |source: &str| {
        let (_temp, mut request) = crate::regressions_tests::fixture(source);
        request.development = false;
        crate::prepare(&request).unwrap().files
    };
    assert!(publish(source) == publish(&plain));
}
