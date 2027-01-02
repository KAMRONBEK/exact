use super::*;
const SOURCE: &str = include_str!("../tests/workloads/board.contract");

#[test]
fn a_page_with_one_request_and_many_elements_is_published() {
    let request = include_str!("../../apps/web-fixture/requests/scalar.contract");
    for lines in [0, 50] {
        let lines: String = (0..lines)
            .map(|i| format!("      text \"{i}\"\n"))
            .collect();
        let (_temp, build) = crate::regressions_tests::fixture(&format!("{request}{lines}"));
        crate::tests::publish(&build.app, &build.out);
    }
}

#[test]
fn only_undecorated_button_labels_in_compared_rows_share_the_button() {
    let source = include_str!("../tests/workloads/pressure.contract");
    let count = |source: &str, development| {
        let compiled = contract::compile(source).unwrap();
        let mut plan = Plan::new(&compiled);
        plan.facts.development = development;
        let labels = || {
            plan.view_nodes()
                .filter_map(|(i, n)| {
                    let tag = crate::projection::nodes::plan_element(&plan, &n).ok()?.0;
                    plain_label(&plan, NodesId(i as u32), &tag)
                })
                .count()
        };
        let cold = labels();
        plan.facts.binding_graph.set(true);
        assert_eq!(cold, labels());
        cold
    };
    assert_eq!(count(source, false), 2);
    assert_eq!(count(source, true), 0);
    assert_eq!(count(&source.replace("key=i", "key=i + 1"), false), 0);
    let label = "text `Thread ${i}`";
    for suffix in [
        " testId=`label-${i}`",
        " font-weight=700",
        " aria-label=\"Message\"",
        "\n                text \"Second\"",
    ] {
        let changed = source.replace(label, &format!("{label}{suffix}"));
        assert_eq!(count(&changed, false), 1, "{suffix}");
    }
}

#[test]
fn native_display_needs_a_plain_unsized_button_in_a_centered_row() {
    let source = include_str!("../tests/workloads/pressure.contract");
    let count = |text: &str| {
        let compiled = contract::compile(text).unwrap();
        let plan = Plan::new(&compiled);
        plan.view_nodes()
            .filter(|(i, _)| {
                plain_label(&plan, NodesId(*i as u32), "button")
                    .is_some_and(|label| label.native_display)
            })
            .count()
    };
    assert_eq!(count(source), 1);
    for (from, to) in [
        ("button press=expand", "button width=74 press=expand"),
        (
            "button press=expand",
            "button display=\"flex\" press=expand",
        ),
        ("row height=(i", "column height=(i"),
        ("align-items=\"center\"", "align-items=\"stretch\""),
        ("row height=(i", "row display=\"block\" height=(i"),
    ] {
        assert_eq!(count(&source.replace(from, to)), 0, "{to}");
    }
}

#[test]
fn only_a_filter_and_its_own_array_share_a_source() {
    let source = include_str!("../tests/workloads/pressure.contract");
    let filter = |arms: &str| {
        let text = source.replace(
            "rows : rows.filter(i => i.toString().includes(result))",
            arms,
        );
        let compiled = contract::compile(&text).unwrap();
        filter_source(&Plan::new(&compiled), 0)
    };
    assert!(filter("rows : rows.filter(i => i < 5)").is_some());
    assert!(filter("rows.filter(i => i < 5) : rows").is_some());
    assert_eq!(filter("range(10) : rows.filter(i => i < 5)"), None);
    assert_eq!(filter("rows : rows.map(i => i + 1)"), None);
    assert_eq!(
        filter("rows : rows.filter(i => i < 5).map(i => i + 1)"),
        None
    );
    assert_eq!(filter("rows : rows"), None);
}

#[test]
fn viewport_row_reuse_requires_an_identity_key_and_only_item_comparisons() {
    let source = include_str!("../tests/workloads/pressure.contract");
    let projected = |text: &str| {
        let compiled = contract::compile(text).unwrap();
        let plan = Plan::new(&compiled);
        plan.facts.binding_graph.set(true);
        plan.facts.flat_view.set(true);
        matches!(eligible(&plan, 0), Some((_, Rows::Compared(ids))) if ids.len() == 2)
    };
    assert!(projected(source));
    assert!(projected(&source.replace("i == current", "current != i")));
    for (from, to) in [
        ("key=i", "key=i + 1"),
        ("i == current", "i < current"),
        ("i == expanded", "i == expanded + 1"),
        ("Thread ${i}", "Thread ${i} / ${current}"),
    ] {
        assert!(!projected(&source.replace(from, to)), "{to}");
    }
}

#[test]
fn conditional_display_needs_fixed_keys_and_passive_content() {
    let source = include_str!("../tests/workloads/pressure.contract");
    let direct = |text: &str, development| {
        let compiled = contract::compile(text).unwrap();
        let mut plan = Plan::new(&compiled);
        plan.facts.binding_graph.set(true);
        plan.facts.flat_view.set(true);
        plan.facts.development = development;
        matches!(eligible(&plan, 2), Some((_, Rows::Display)))
    };
    assert!(direct(source, false));
    assert!(!direct(source, true));
    for (from, to) in [
        ("key=m", "key=m + 1"),
        ("range(80)", "range(current)"),
        (
            "text \"See",
            "button press=toggle\n                    text \"See",
        ),
        ("image \"/note?timeline\"", "image `/note?timeline-${m}`"),
        ("width=136", "loading=\"eager\" width=136"),
        ("thread ${current}", "thread ${unread}"),
    ] {
        assert!(!direct(&source.replace(from, to), false), "{to}");
    }
}

fn admitted(source: &str) -> bool {
    let compiled = contract::compile(source).unwrap();
    let plan = Plan::new(&compiled);
    plan.facts.binding_graph.set(true);
    matches!(eligible(&plan, 0), Some((_, Rows::Selection(_))))
}

#[test]
fn seeded_other_row_dependencies_require_the_general_patcher() {
    assert!(admitted(SOURCE));
    assert!(admitted(
        &SOURCE.replace("selected == id", "id != selected")
    ));
    for (from, to) in [
        ("selected == id", "selected > id"),
        ("selected == id", "selected == id + 1"),
        ("key=id", "key=id + 1"),
        ("${id}`", "${selected}`"),
        ("text `${id}`", "text `${offset == id ? 1 : 0}`"),
        (
            "for id in range(objects)",
            "text \"Other\"\n          for id in range(objects)",
        ),
    ] {
        assert!(!admitted(&SOURCE.replace(from, to)), "{to}");
    }
}

#[test]
fn seeded_filtered_text_keeps_keys_without_instance_snapshots() {
    let editor = include_str!("../tests/workloads/editor.contract");
    for count in [8, 64] {
        let words = vec!["\"東京\""; count].join(",");
        let source = editor.replace("\"東京\", \"京都\", \"大阪\"", &words);
        for (fixture, shared) in [
            (source.clone(), true),
            (source.replace("text word", "text (word + draft)"), false),
            (source.replace("key=word", "key=draft"), false),
            (
                source.replace(&words, &vec!["\"東京\""; 65].join(",")),
                false,
            ),
        ] {
            let page = crate::expr_tests::build(&fixture).unwrap();
            assert!(page.contains("function each("));
            assert!(!page.contains("saved.instances"), "{fixture}");
            assert_eq!(!page.contains("function scopeRetire("), shared, "{fixture}");
        }
    }
}

#[test]
fn seeded_conditional_range_needs_no_row_snapshots() {
    for size in [8, 64] {
        let source = include_str!("../tests/workloads/routes.contract")
            .replace("range(32)", &format!("range({size})"));
        for (fixture, direct) in [
            (source.clone(), true),
            (source.replace("key=i", "key=i + 1"), false),
            (source.replace("key=i", "key=i % 2"), false),
            (
                source
                    .replace(
                        "if top(nav).name == \"item\"",
                        "for parent in range(2) key=parent",
                    )
                    .replace("row ${i}", "row ${parent} ${i}"),
                false,
            ),
        ] {
            let page = crate::expr_tests::build(&fixture).unwrap();
            assert_eq!(page.contains("'range:1'"), direct, "{fixture}");
            assert_eq!(!page.contains("function each("), direct, "{fixture}");
            assert!(!page.contains("saved.instances"), "{fixture}");
            assert_eq!(!page.contains("function scopeRetire("), direct, "{fixture}");
        }
    }
}

#[test]
fn seeded_root_text_turns_keep_generic_rows_separate() {
    let source = include_str!("../tests/workloads/dashboard.contract");
    for (fixture, direct) in [
        (source.to_owned(), true),
        (source.replace("key=i", "key=i + 1"), false),
        (
            format!("{source}      for j in range(2) key=j + 1\n        text `${{tick + j}}`\n"),
            false,
        ),
    ] {
        let page = crate::expr_tests::build(&fixture).unwrap();
        assert_eq!(
            page.contains("const identity=id,old=bindingCache.get(identity)"),
            direct
        );
        assert_eq!(page.contains("function write(i,v){edits[i]=v;}"), direct);
        assert_eq!(page.contains("function applyWrite("), !direct);
        if direct {
            assert!(!page.contains("bindingCache.get('range:"));
            assert!(page.contains("restore(edits);"));
        }
    }
}

#[test]
fn seeded_root_text_skips_only_the_unused_region_and_frame() {
    let source = include_str!("../tests/workloads/dashboard.contract");
    let generic = source.replace("key=i", "key=i + 1");
    let nested = source
        .replace("      for i", "      if clicks > 0\n        for i")
        .replace("        text `${tick + i}", "          text `${tick + i}");
    for (fixture, direct) in [
        (source, true),
        (generic.as_str(), false),
        (nested.as_str(), false),
    ] {
        let page = crate::expr_tests::build(fixture).unwrap();
        assert!(!page.contains("function region("), "{fixture}");
        for marker in ["regionCache", "items[0]", "site??=inputs.at(-1)"] {
            assert_eq!(page.contains(marker), !direct, "{marker} in {fixture}");
        }
        assert!(page.contains("bindingCache.clear()") || page.contains("cacheUndo"));
    }
}

#[test]
fn direct_board_writes_survive_the_next_view() {
    let source = include_str!("../tests/workloads/board.contract");
    let page = crate::expr_tests::build(source).unwrap();
    assert!(page.contains("function pickRange("));
    assert!(!page.contains("restore(edits);"));
}

#[test]
fn seeded_range_validation_keeps_the_written_slot_indices() {
    let source = include_str!("../tests/workloads/dashboard.contract");
    let standalone = source
        .split_once("component App")
        .unwrap()
        .1
        .replace(" testId=`quote-${i}`", "");
    let app = format!("component App{standalone}").replace(
        "  state clicks",
        "  derive limit = range(samples).length\n  state clicks",
    );
    let page = crate::expr_tests::build(&app).unwrap();
    assert!(page.contains("validateRanges()"));
    assert!(page.contains("edits.push([i,v]);"));
    assert!(page.contains("for(const [i,v]of edits)applyWrite(i,v);"));
}

#[test]
fn seeded_text_frame_reuse_requires_stable_fields() {
    let source = include_str!("../tests/workloads/dashboard.contract");
    for (fixture, stable) in [
        (source.to_owned(), true),
        (
            source.replace("testId=`quote-${i}`", "aria-label=`Price ${tick + i}`"),
            false,
        ),
        (source.replace("key=i", "key=i + 1"), false),
    ] {
        let page = crate::expr_tests::build(&fixture).unwrap();
        assert_eq!(page.contains("$prior?.path??"), stable);
        if stable {
            assert!(!page.contains("items=[v]"));
            assert!(!page.contains("items[0]"));
        }
    }
}

#[test]
fn seeded_passive_range_tracks_both_count_and_style() {
    use crate::component_factories::component_dom;
    let source = r#"component App:
  state count = 2
  state tick = 0
  action move:
    tick = tick + 1
  action resize:
    count = 5 - count
  view:
    column:
      button "Move" press=move
      button "Resize" press=resize
      column:
        for i in range(count) key=i:
          view position="absolute" left=(i * 10 + tick)
"#;
    let page = crate::expr_tests::build(source).unwrap();
    assert!(!page.contains("function each("));
    let empty = source.replace("count = 2", "count = 0");
    let release = crate::expr_tests::build(&empty).unwrap();
    let (head, script) = release.split_once("</head>").unwrap();
    assert!(head.contains("position:absolute;"));
    assert!(!script.contains("position:absolute;"));
    for other in [
        source.replace("key=i", "key=i % 2"),
        format!("{}:\n            text \"Child\"\n", source.trim_end()),
    ] {
        assert!(crate::expr_tests::build(&other)
            .unwrap()
            .contains("function each("));
    }
    component_dom::run(
        &component_dom::extract_scripts(&page),
        r#"
const assert = require('node:assert/strict');
const field = root.firstElementChild.children[2];
const first = field.firstElementChild;
function check(count, tick) {
  assert.equal(field.children.length, count);
  assert.equal(field.firstElementChild, first);
  field.children.forEach((child, i) => {
    assert.ok(child.getAttribute('class'));
    const inline = child.getAttribute('style');
    assert.ok(!inline.includes('position:'));
    assert.ok(inline.includes('left:' + (10 * i + tick) + 'px'));
  });
}
check(2, 0);
const writes = [];
Object.defineProperties(first.style, {
  left: {set(px) {
    writes.push(px);
    const stale = this.length > 1 ? 'color:red;' : '';
    first.attributes.set('style', stale + 'left:' + px + ';');
  }},
  length: {value: 1, writable: true},
});
const [move, resize] = buttons(root);
const look = first.getAttribute('class');
first.setAttribute('class', 'stale');
let walks = 0;
Object.defineProperty(first, 'firstElementChild', {get() {
  walks++;
  return this.children[0] || null;
}});
move.onclick(ev());
check(2, 1);
assert.equal(first.getAttribute('class'), look);
assert.equal(walks, 0);
assert.deepEqual(writes, ['1px']);
const extra = document.createElement('span');
first.insertBefore(extra, null);
first.style.length = 2;
first.setAttribute('style', 'color:red;left:33px;');
move.onclick(ev());
check(2, 2);
assert.equal(first.children.length, 0);
assert.doesNotMatch(first.getAttribute('style'), /color/);
resize.onclick(ev());
check(3, 2);
resize.onclick(ev());
check(2, 2);
"#,
    );

    let both = source.replace(
        "left=(i * 10 + tick)",
        "left=(i * 10 + tick / 10000000) translate=`${i - tick}px ${tick}px`",
    );
    let page = crate::expr_tests::build(&both).unwrap();
    component_dom::run(
        &component_dom::extract_scripts(&page),
        r#"
const assert = require('node:assert/strict');
const rows = root.firstElementChild.children[2];
const style = rows.firstElementChild.style;
Object.assign(style, {length: 2, translate: ''});
buttons(root)[0].onclick(ev());
// The number's exponent must survive the property write.
assert.equal(style.left, '1e-7px');
assert.equal(style.translate, '-1px 1px');
"#,
    );
}
