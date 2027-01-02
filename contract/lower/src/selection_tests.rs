use super::*;
use crate::{CaptureSites, Profile};

fn check_no_index(entries: usize) -> Result<(), usize> {
    if entries != 0 {
        return Err(entries);
    }
    Ok(())
}

#[test]
fn authored_condition_ranges_survive_the_compiler_pipeline() {
    const ROOT: &str = "fn unit() -> number = 1\nfn total() -> number = unit() + unit()\ncomponent App:\n  state flag = true\n  view:\n    column gap=(((total() > 0) && flag) ? 1 : 2):\n      Panel(show=flag)\n      Panel(show=flag)\n";
    let root_guard = "((total() > 0) && flag)";
    let mut assertions = 0;
    for guard in ["show", "(show)", "!(show)", "!((show))"] {
        let panel = format!(
            "component Panel:\n  props:\n    show: bool\n  view:\n    column gap=({guard} ? 1 : 2)\n"
        );
        let mut file = contract_syntax::parse_source(ROOT, 3).unwrap();
        let child = contract_syntax::parse_source(&panel, 9).unwrap();
        file.names.extend(child.names).unwrap();
        file.components.extend(child.components);

        let expanded = contract_syntax::expand_mapped(&file).unwrap();
        let inlined = contract_syntax::inline(&file).unwrap();
        for views in [&expanded.root.view, &inlined] {
            assert_eq!(contract_syntax::Node::walk(views).count(), 3);
        }
        let shared = contract_syntax::share_calls(&file.fns[1].body, &|name| name == "unit");
        assert!(matches!(shared, Expr::Let { .. }));
        let checked = contract_types::check_all(&file, true, crate::tags::style, None).unwrap();
        let analysis = contract_analyze::check_all(&checked).unwrap();
        let (plan, sites) = crate::lower_all(
            &checked,
            &analysis,
            None,
            crate::CaptureSites::Selection,
            crate::Profile::Web,
            None,
        )
        .unwrap();
        assert_eq!(plan.nodes.len(), 2);

        fn check_range(
            (first, last): (Span, Span),
            source: &str,
            source_id: u32,
            line: u32,
            guard: &str,
        ) {
            assert_eq!((first.source_id, last.source_id), (source_id, source_id));
            assert_eq!((first.line, last.line), (line, line));
            let text = source.lines().nth(line as usize - 1).unwrap();
            assert_eq!(
                &text[first.col as usize - 1..last.end_col as usize - 1],
                guard
            );
        }

        let index = Authored::new(&file);
        let actual: Vec<_> = file
            .authored_attributes()
            .filter_map(|site| index.get(site.attribute().span).unwrap().condition_range())
            .collect();
        assert_eq!(actual.len(), 2);
        check_range(actual[0], ROOT, 3, 6, root_guard);
        check_range(actual[1], &panel, 9, 5, guard);
        let sites = sites.unwrap();
        assert_eq!(sites.attribute_arms.len(), 1);
        for arm in sites.attribute_arms {
            let [first, last] = arm.condition;
            check_range((first, last), &panel, 9, 5, guard);
        }
        assertions += actual.len();
    }
    assert_eq!(assertions, 8);
}

#[test]
fn an_unwritten_class_arm_has_no_winning_declaration() {
    let span = Span::default();
    let selected = Choice::choose(
        Expr::Ident("flag".into(), span),
        Choice::unwritten(span),
        Choice::row(&Expr::Number(1.0, span), span),
        None,
        Some((span, span)),
    )
    .unwrap();
    let Expr::Ternary(_, yes, no, _) = selected.value else {
        panic!("expected a class choice");
    };
    assert!(matches!(*yes, Expr::None(_)));
    assert!(matches!(*no, Expr::Number(0.0, _)));
}

#[test]
fn state_only_mapped_selection_indexes_no_authored_attributes() {
    for size in [10, 100] {
        let mut source = String::from(
            "component App\n  state busy = true\n  view\n    column disabled=busy\n      :disabled\n        opacity=0.5\n",
        );
        for i in 0..size {
            source.push_str(&format!("      column testId=\"unrelated-{i}\"\n"));
        }
        let file = contract_syntax::parse(&source).unwrap();
        let checked = contract_types::check_all(&file, true, crate::tags::style, None).unwrap();
        let analysis = contract_analyze::check_all(&checked).unwrap();
        for capture in [
            CaptureSites::Mapped,
            CaptureSites::WithOmissions,
            CaptureSites::Publication { omissions: false },
            CaptureSites::Publication { omissions: true },
            CaptureSites::Selection,
        ] {
            let start = std::time::Instant::now();
            let (_, sites) =
                crate::lower_all(&checked, &analysis, None, capture, Profile::Web, None).unwrap();
            let sites = sites.unwrap();
            assert_eq!(sites.nodes.len(), size + 1);
            assert_eq!(sites.selections.len(), 1);
            assert_eq!(sites.selections[0].inputs.len(), 1);
            assert_eq!(sites.selections[0].inputs[0].0, Some("disabled"));
            eprintln!(
                "{size} unrelated views, {} authored index entries, {:?}",
                sites.authored_attribute_entries,
                start.elapsed()
            );
            assert_eq!(check_no_index(sites.authored_attribute_entries), Ok(()));
            if capture == CaptureSites::Mapped {
                // Force indexing for a source whose choice needs no attribute.
                let eager = Authored::new(&file);
                let first = file.authored_attributes().next().unwrap().attribute().span;
                assert!(eager.get(first).is_some());
                let refusal = check_no_index(eager.indexed_count()).unwrap_err();
                assert_eq!(refusal, size + 2);
                eprintln!("eager index refused: {refusal} entries");
            }
        }
    }
}

/// The words of such a text have a node of their own, which carries the rows that draw them.
#[test]
fn a_choice_on_the_words_of_a_container_names_their_node() {
    for container in ["display=\"flex\"", "overflow=\"auto\""] {
        let source = format!(
            "component App\n  state on = true\n  view\n    text \"A\" {container} line-clamp=(on ? 1 : 2) opacity=(on ? 1 : 0.5)\n"
        );
        let file = contract_syntax::parse(&source).unwrap();
        let checked = contract_types::check_all(&file, true, crate::tags::style, None).unwrap();
        let analysis = contract_analyze::check_all(&checked).unwrap();
        let capture = CaptureSites::Selection;
        let (plan, sites) =
            crate::lower_all(&checked, &analysis, None, capture, Profile::Web, None).unwrap();
        let words = plan.nodes.len() as u64 - 1;
        let arms = sites.unwrap().attribute_arms;
        let keys: BTreeSet<_> = arms.iter().map(|arm| arm.key).collect();
        let key = |node: u64, row: StyleId| (node << 32) | row as u64;
        assert_eq!(
            keys,
            BTreeSet::from([
                key(words - 1, StyleId::Opacity),
                key(words, StyleId::LineClamp)
            ]),
            "{container}"
        );
    }
}

#[test]
fn only_selection_capture_builds_an_attribute_evaluator() {
    let file = contract_syntax::parse(
        "component App\n  state on = true\n  view\n    column gap=(on ? 1 : 2)\n",
    )
    .unwrap();
    let checked = contract_types::check_all(&file, true, crate::tags::style, None).unwrap();
    let analysis = contract_analyze::check_all(&checked).unwrap();
    for (capture, bytes) in [
        (CaptureSites::None, 0),
        (CaptureSites::Mapped, 0),
        (CaptureSites::WithOmissions, 0),
        (CaptureSites::Publication { omissions: false }, 0),
        (CaptureSites::Publication { omissions: true }, 0),
        (CaptureSites::Selection, 34),
    ] {
        let (_, sites) =
            crate::lower_all(&checked, &analysis, None, capture, Profile::Web, None).unwrap();
        assert_eq!(sites.map_or(0, |s| s.arm_program.len()), bytes);
    }
}
