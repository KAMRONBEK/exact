use crate::{
    expr::{self, Scope},
    plan::Plan,
    projection::styles,
};
use exact_kernel_style::{style::theme, StyleId, StyleProps};
use exact_plan::{BindingKind, Opcode, StrId, Value};
use exact_plan_kernel_helpers::bridge;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

fn paths(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if !matches!(
                path.file_name().unwrap().to_str().unwrap(),
                "target" | "node_modules" | ".git"
            ) {
                paths(&path, out);
            }
        } else if path.extension().is_some_and(|e| e == "contract") {
            out.push(path);
        }
    }
}

#[test]
fn mode_binding_shape_census() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let temp = tempfile::tempdir().unwrap();
    for extension in ["contract", "forma"] {
        std::fs::copy(
            root.join(format!("session/tests/style_origins/selection.{extension}")),
            temp.path().join(format!("app.{extension}")),
        )
        .unwrap();
    }
    let mut corpus = vec![];
    paths(&root.join("contract/corpus"), &mut corpus);
    let mut fixtures = vec![temp.path().join("app.contract")];
    for dir in ["apps", "web/tests", "session/tests"] {
        paths(&root.join(dir), &mut fixtures);
    }
    for (group, paths) in [("corpus", corpus), ("fixtures", fixtures)] {
        let (
            mut accepted,
            mut bindings,
            mut varying,
            mut shape,
            mut unequal,
            mut fallback,
            mut omitted,
            mut pins,
        ) = (0, 0, 0, 0, 0, 0, 0, 0);
        for path in &paths {
            // An origin collection source is read as its ported envelope's plan.
            let (raw, map) = match contract::compile_path_mapped_with_omissions(path, true) {
                Ok(compiled) => compiled,
                Err(errors) if errors.iter().any(|e| e.id == "lower-collection-port") => {
                    match contract::compile_path_ported(path) {
                        Ok(contract::PortCompiled::Collection(app)) => {
                            (app.plan.plan().clone(), app.map)
                        }
                        other => panic!("{}: {:?}", path.display(), other.map(|_| "ordinary")),
                    }
                }
                Err(_) => continue,
            };
            accepted += 1;
            omitted += map.omitted_style_record_count();
            if raw.theme.is_empty() {
                continue;
            }
            let _theme_tables = bridge::hold_theme_tables(&raw);
            let plan = Plan::new(&raw);
            let n = bridge::tuples(&plan);
            for (i, node) in plan.nodes.iter().enumerate() {
                let mut scope = node
                    .arm
                    .map_or_else(Scope::default, |arm| Scope::at_arm(&plan, arm));
                scope.turns = true;
                for b in node.bindings.iter().map(|id| plan.binding(id)) {
                    if b.kind != BindingKind::Style {
                        continue;
                    }
                    if b.id == StyleId::Mode as u16 {
                        pins += 1;
                        continue;
                    }
                    let mut leaves = Vec::new();
                    if expr::finite(&plan, b.expr, &scope, &mut |v| {
                        leaves.push(v.clone());
                        Ok(String::new())
                    })
                    .is_err()
                    {
                        leaves.clear();
                        leaves.extend(
                            exact_plan::bytecode::instructions(plan.code(b.expr))
                                .map(Result::unwrap)
                                .filter(|ins| ins.op == Opcode::Str)
                                .map(|ins| Value::str(plan.str(StrId(ins.args[0] as u32)))),
                        );
                        fallback += 1;
                    }
                    let mut reads = false;
                    let mut changes = false;
                    let mut changes_shape = false;
                    for value in leaves {
                        let mut results = BTreeSet::new();
                        let mut shapes = BTreeSet::new();
                        let mut examples = Vec::new();
                        for tuple in 0..n {
                            let before = bridge::set_tuple(tuple);
                            let mut style = StyleProps::default();
                            let (printed, names) = theme::recorded(|| {
                                let id = if bridge::unsets(b.id, &value) {
                                    StyleId::from_bit(b.id as u32).unwrap()
                                } else {
                                    bridge::set_binding_style(&mut style, &b, &value, &plan)
                                        .map_err(|e| format!("{e:?}"))?
                                };
                                styles::declaration(&style, id, &plan)
                            });
                            bridge::set_tuple(before);
                            reads |= !names.is_empty();
                            let keys = printed.as_ref().map(|s| {
                                s.split(';')
                                    .filter_map(|d| d.split_once(':').map(|(k, _)| k))
                                    .collect::<Vec<_>>()
                            });
                            let classification = format!(
                                "{keys:?} paired={} root={}",
                                styles::paired_shadow(&style),
                                node.parent.is_none() && styles::root_value(&style)
                            );
                            shapes.insert(classification.clone());
                            results.insert(format!("{printed:?}"));
                            examples.push((printed, classification, names));
                        }
                        if examples.iter().all(|(_, _, names)| names.is_empty()) {
                            continue;
                        }
                        changes |= results.len() > 1;
                        changes_shape |= shapes.len() > 1;
                        if shapes.len() > 1 {
                            println!(
                                "SHAPE {} node {i} {} {value:?}: {examples:?}",
                                path.file_name().unwrap().to_string_lossy(),
                                StyleId::from_bit(b.id as u32).unwrap().name()
                            );
                        }
                    }
                    bindings += usize::from(reads);
                    varying += usize::from(reads && n > 1);
                    shape += usize::from(changes_shape);
                    unequal += usize::from(changes);
                }
            }
        }
        println!("SHAPE {group}: accepted={accepted}/{} reads={bindings} reads_with_axes={varying} different_values={unequal} different_shapes={shape} omitted={omitted} pins={pins} nonfinite_checked_literals={fallback}", paths.len());
        assert!(accepted >= if group == "corpus" { 60 } else { 130 });
        if group == "fixtures" {
            assert!(bindings >= 8 && unequal >= 2);
        }
        assert!(
            shape * 20 <= unequal,
            "tuple-dependent declaration shapes exceed the adoption threshold"
        );
    }
}

#[test]
fn mode_sheet_and_viewport_use_the_same_patch_loop() {
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mode-viewport");
    for development in [false, true] {
        let (compiled, map) = contract::compile_path_mapped(&app.join("app.contract")).unwrap();
        let runner = crate::projection::boot(compiled, "/").unwrap();
        let mut census = crate::census::Census::default();
        census.development = development;
        census.fragment = Some("guest-app".into());
        let page =
            crate::projection::project(&runner, &map, &app, &[], &mut census, true, false).unwrap();
        assert!(!census.mode_css.is_empty() && page.viewport_reads.is_some());
        assert_eq!(!page.elements.is_empty(), development);
        assert!(census.refusals.is_empty(), "{:?}", census.refusals);
        assert!(page.activation.contains("if(node!==sheet)"));
        assert_eq!(page.activation.contains("$work.domScans++"), development);
        if let Some(out) = std::env::var_os("EXACT_MODE_PINS_OUT") {
            let dir = PathBuf::from(out).join(format!("mode-viewport-{development}"));
            std::fs::create_dir_all(&dir).unwrap();
            let css = census.mode_css.values().cloned().collect::<String>();
            let page = [page.html.as_str(), page.activation.as_str()].concat();
            let html = crate::embed_build::fragment_document(None, &css, &page);
            std::fs::write(
                dir.join("index.html"),
                format!(r#"<!doctype html><section id="guest-app">{html}</section>"#),
            )
            .unwrap();
        }
    }
}

#[test]
fn a_fragment_marks_its_sheet_only_for_a_script_that_updates_rows() {
    for (app, marked) in [
        ("  view\n    text \"exactSheet\"\n", false),
        (
            "  state on = false\n  action flip\n    on = !on\n  view\n    column\n      button \"Go\" press=flip\n      if on\n        text \"On\"\n",
            true,
        ),
    ] {
        let (_temp, mut request) =
            crate::regressions_tests::fixture(&format!("component App\n{app}"));
        request.development = false;
        request.fragment = Some("host".into());
        let site = crate::prepare(&request).unwrap();
        let html = String::from_utf8_lossy(&site.files["index.html"]);
        assert_eq!(
            html.starts_with("<style data-exact-sheet>"),
            marked,
            "{html}"
        );
    }
}

#[test]
fn finite_loop_mode_pin_resolves_row_items_and_token_gaps() {
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mode-viewport");
    let temp = tempfile::tempdir().unwrap();
    std::fs::copy(app.join("app.forma"), temp.path().join("app.forma")).unwrap();
    std::fs::copy(app.join("app.json"), temp.path().join("app.json")).unwrap();
    std::fs::write(
        temp.path().join("app.contract"),
        concat!(
            "component App:\n",
            "  state tone = \"a\"\n",
            "  action flip:\n",
            "    tone = tone == \"a\" ? \"b\" : \"a\"\n",
            "  view:\n",
            "    column:\n",
            "      button \"Flip\" press=flip\n",
            "      for pin in [\"density=compact\", \"density=roomy\"] key=pin:\n",
            "        column -exact-mode=pin gap=\"space\":\n",
            "          text tone\n",
        ),
    )
    .unwrap();
    let (compiled, map) = contract::compile_path_mapped(&temp.path().join("app.contract")).unwrap();
    let runner = crate::projection::boot(compiled, "/").unwrap();
    let mut census = crate::census::Census::default();
    let page =
        crate::projection::project(&runner, &map, temp.path(), &[], &mut census, true, false)
            .unwrap();
    assert!(census.refusals.is_empty(), "{:?}", census.refusals);
    let css: String = census.mode_css.values().cloned().collect();
    assert!(
        page.html.contains("data-exact-mode=\"density=compact\"")
            && page.html.contains("data-exact-mode=\"density=roomy\""),
        "expected both pinned row modes in markup: {}",
        page.html
    );
    assert!(
        (css.contains("4px") || page.html.contains("4px"))
            && (css.contains("8px") || page.html.contains("8px")),
        "expected both compact (4px) and roomy (8px) token gaps: css={css} html={}",
        page.html
    );
}

#[test]
fn optional_mode_uses_the_parent_until_a_pin_is_chosen() {
    let source = r#"enum Pin = "density=compact" | "density=roomy"
component App:
  state choice: Pin? = none
  action choose:
    choice = some("density=roomy")
  view:
    column -exact-mode="density=compact":
      button "Choose" press=choose
      column -exact-mode=choice:
        text "Result"
"#;
    let (_dir, mut request) = crate::regressions_tests::fixture(source);
    request.development = false;
    std::fs::write(
        request.app.join("app.forma"),
        "forma pins\naxes\n  density = compact | roomy\n",
    )
    .unwrap();
    let site = crate::prepare(&request).unwrap();
    let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
    assert!(html.contains("density=compact"));
    assert!(html.contains("density=roomy"));

    let invalid = source
        .replace("choice: Pin? = none", "choice = 1")
        .replace("choice = some(\"density=roomy\")", "choice = choice + 1")
        .replace("mode=choice", "mode=`${choice}`");
    std::fs::write(request.app.join("app.contract"), &invalid).unwrap();
    let d = crate::regressions_tests::refused(&request, "-exact-mode");
    let range = d.range.unwrap();
    assert_eq!(range.start, invalid.rfind("-exact-mode").unwrap());
    assert_eq!(&invalid[range.start..range.end], "-exact-mode");
}
