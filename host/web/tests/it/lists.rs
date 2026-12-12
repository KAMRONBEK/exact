//! LLP 1010 §6.2: logical text over a virtualized list's rows, mounted or not.
use exact_kernel::Kernel;
use exact_runner::{DataError, DataSource, Event, Runner, Value, Viewport};
use std::cell::Cell;
use std::rc::Rc;

// A row's text, and its press on a box beside it: a press around the text
// would make it a control's label, which a copy leaves out as the page does.
const SOURCE: &str = r#"shape Item
  id: number
component App
  state reverse = false
  state skip = 0
  state jump = 0
  resource rows = rows(reverse, skip) as shape Item[]
  action reorder
    reverse = !reverse
  action trim(n: number)
    skip = n
  action go(n: number)
    jump = n
  view
    list virtualized=true estimated-item-height=24 height=240 width=390 overflow-x="hidden" testId="list" scrollTop=jump
      for item in rows key=item.id
        Cell(item=item)
component Cell
  props
    item: Item
  state count = 0
  action bump
    count = count + 1
  view
    row height=24
      text `${item.id}:${count}` testId=`value-${item.id}`
      view press=bump testId=`row-${item.id}` width=24 height=24
"#;

#[derive(Clone)]
struct Data {
    count: usize,
    calls: Rc<Cell<usize>>,
}
impl DataSource for Data {
    fn query(&mut self, _: &str, args: &[Value]) -> Result<Value, DataError> {
        self.calls.set(self.calls.get() + 1);
        let skip = match args.get(1) {
            Some(Value::Number(n)) => *n as usize,
            _ => 0,
        };
        let mut rows: Vec<_> = (skip..self.count)
            .map(|id| Value::record(vec![Value::Number(id as f64)]))
            .collect();
        if args.first() == Some(&Value::Bool(true)) {
            rows.reverse();
        }
        Ok(Value::list(rows))
    }
}
fn data(count: usize) -> Data {
    Data {
        count,
        calls: Rc::new(Cell::new(0)),
    }
}
fn view(r: &Runner<Data>, name: &str) -> u32 {
    let k = r.kernel();
    k.node_by_key(k.find_by_test_id(name)[0]).unwrap().id
}
#[test]
fn logical_text_copy_spans_unmounted_rows_without_changing_the_window() {
    use exact_runner::{CollectionFeedback, ListTextPosition, RowMeasurement};
    let d = data(1000);
    let calls = d.calls.clone();
    let mut r = Runner::boot(
        contract::compile(SOURCE).unwrap(),
        d,
        Kernel::with_monospace(),
        Viewport::default(),
        "/",
    )
    .unwrap();
    let list = view(&r, "list");
    let snapshot = r.collections().remove(0);
    r.collection_feedback(CollectionFeedback {
        view: list,
        revision: snapshot.revision,
        scroll_sequence: snapshot.scroll_sequence + 1,
        offset: 12000.0,
        port_cross: 390.0,
        port_main: 240.0,
        cross: 390.0,
        padding: [0.0; 2],
        measurements: snapshot
            .rows
            .iter()
            .map(|row| RowMeasurement {
                view: row.view,
                epoch: row.epoch,
                size: 24.0,
            })
            .collect(),
        focus_view: None,
        interaction_view: None,
    })
    .unwrap();
    r.dispatch(view(&r, "row-500"), Event::Press).unwrap();
    let count = r.kernel().live_count();
    let slots = r.kernel().arena().slot_count();
    let copy = r
        .list_text(list, None, exact_runner::ListTextPolicy::Web)
        .unwrap();
    let expected = (0..1000)
        .map(|i| format!("{i}:{}", usize::from(i == 500)))
        .collect::<Vec<_>>()
        .join("\n\n");
    assert_eq!(copy, expected);
    assert_eq!(count, r.kernel().live_count());
    assert_eq!(slots, r.kernel().arena().slot_count());
    assert_eq!(calls.get(), 1);
    assert!(r.kernel().find_by_test_id("row-0").is_empty());
    let a = ListTextPosition {
        fixed: None,
        key: "n:498",
        paragraph: 0,
        offset: 2,
    };
    let b = ListTextPosition {
        fixed: None,
        key: "n:502",
        paragraph: 0,
        offset: 3,
    };
    assert_eq!(
        r.list_text(list, Some((a, b)), exact_runner::ListTextPolicy::Web)
            .unwrap(),
        "8:0\n\n499:0\n\n500:1\n\n501:0\n\n502"
    );
    assert_eq!(
        r.list_text(list, Some((b, a)), exact_runner::ListTextPolicy::Web)
            .unwrap(),
        r.list_text(list, Some((a, b)), exact_runner::ListTextPolicy::Web)
            .unwrap()
    );
    r.act("reorder", vec![]).unwrap();
    assert_eq!(r.list_index(list, "n:498"), Some(501));
    assert_eq!(
        r.list_text(list, Some((a, b)), exact_runner::ListTextPolicy::Web)
            .unwrap(),
        ":0\n\n501:0\n\n500:1\n\n499:0\n\n49"
    );
    r.act("trim", vec![Value::Number(500.0)]).unwrap();
    assert!(r
        .list_text(list, Some((a, b)), exact_runner::ListTextPolicy::Web)
        .is_err());
    assert!(!r.is_poisoned());
}

#[test]
fn logical_text_joins_inline_runs_skips_hidden_text_and_uses_utf16_positions() {
    use exact_runner::ListTextPosition;
    let source = SOURCE.replace(
        "      text `${item.id}:${count}` testId=`value-${item.id}`",
        r#"      text
        text "A🦊"
        text `${item.id}`
      view display="none"
        text "secret"
      text "tail""#,
    );
    let r = Runner::boot(
        contract::compile(&source).unwrap(),
        data(3),
        Kernel::with_monospace(),
        Viewport::default(),
        "/",
    )
    .unwrap();
    let list = view(&r, "list");
    assert_eq!(
        r.list_text(list, None, exact_runner::ListTextPolicy::Web)
            .unwrap(),
        "A🦊0\n\ntail\n\nA🦊1\n\ntail\n\nA🦊2\n\ntail"
    );
    let a = ListTextPosition {
        fixed: None,
        key: "n:0",
        paragraph: 0,
        offset: 1,
    };
    let b = ListTextPosition {
        fixed: None,
        key: "n:2",
        paragraph: 1,
        offset: 2,
    };
    assert_eq!(
        r.list_text(list, Some((a, b)), exact_runner::ListTextPolicy::Web)
            .unwrap(),
        "🦊0\n\ntail\n\nA🦊1\n\ntail\n\nA🦊2\n\nta"
    );
}

/// X81: text the reader cannot select (`user-select: none`, on it or above)
/// stays out of a copy, as the browser and the Mac's copy of plain rows
/// leave it out. It still counts toward a paragraph ordinal, as the hosts
/// number a row's texts, so a label before the code moves no endpoint.
#[test]
fn logical_text_leaves_out_unselectable_text() {
    use exact_runner::ListTextPosition;
    let source = SOURCE.replace(
        r#"    row height=24
      text `${item.id}:${count}` testId=`value-${item.id}`
      view press=bump testId=`row-${item.id}` width=24 height=24"#,
        r#"    row height=24
      text `L${item.id}` user-select="none"
      text `code ${item.id}`
      view user-select="none"
        text "gutter""#,
    );
    let r = Runner::boot(
        contract::compile(&source).unwrap(),
        data(1000),
        Kernel::with_monospace(),
        Viewport::default(),
        "/",
    )
    .unwrap();
    let list = view(&r, "list");
    let codes = |ids: std::ops::Range<usize>| {
        ids.map(|i| format!("code {i}"))
            .collect::<Vec<_>>()
            .join("\n\n")
    };
    assert_eq!(
        r.list_text(list, None, exact_runner::ListTextPolicy::Web)
            .unwrap(),
        codes(0..1000),
        "⌘A"
    );
    // The endpoints the Mac host and the wasm page give: the code is
    // paragraph 1, after the label.
    let at = |key, offset| ListTextPosition {
        fixed: None,
        key,
        paragraph: 1,
        offset,
    };
    assert_eq!(
        r.list_text(
            list,
            Some((at("n:1", 0), at("n:3", 6))),
            exact_runner::ListTextPolicy::Web
        )
        .unwrap(),
        codes(1..4)
    );
    assert_eq!(
        r.list_text(
            list,
            Some((at("n:1", 0), at("n:3", 2))),
            exact_runner::ListTextPolicy::Web
        )
        .unwrap(),
        "code 1\n\ncode 2\n\nco",
        "a drag that ends inside row 3's code"
    );
    // Across rows that are not mounted.
    let far = r
        .list_text(
            list,
            Some((at("n:900", 3), at("n:2", 5))),
            exact_runner::ListTextPolicy::Web,
        )
        .unwrap();
    assert_eq!(far, format!("2\n\n{}\n\ncod", codes(3..900)));
    assert!(!r.is_poisoned());
    // `none` on the list leaves all of its text out.
    let source = source.replace(
        r#"list virtualized=true "#,
        r#"list user-select="none" virtualized=true "#,
    );
    let r = Runner::boot(
        contract::compile(&source).unwrap(),
        data(3),
        Kernel::with_monospace(),
        Viewport::default(),
        "/",
    )
    .unwrap();
    assert_eq!(
        r.list_text(view(&r, "list"), None, exact_runner::ListTextPolicy::Web)
            .unwrap(),
        ""
    );
}

#[test]
fn virtualized_list_positions_follow_the_row_role() {
    let source = include_str!("../../../web-js/fixtures/virtual-list-roles.contract");
    let root = super::document::document(source);
    const ITEM_ROLES: &[&str] = &[
        "option",
        "listitem",
        "menuitem",
        "menuitemcheckbox",
        "row",
        "radio",
        "article",
        "treeitem",
    ];
    fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
        tag.split_once(&format!(" {name}=\""))?.1.split('"').next()
    }
    fn item_role(tag: &str) -> Option<&str> {
        let name = tag.split_whitespace().next().unwrap_or("");
        let r = attr(tag, "role").or_else(|| match name {
            "input" if attr(tag, "type") == Some("radio") => Some("radio"),
            "article" => Some("article"),
            _ => None,
        })?;
        ITEM_ROLES.contains(&r).then_some(r)
    }
    let mut failures = Vec::new();
    for spec in source
        .lines()
        .filter_map(|line| line.trim().strip_prefix("// item "))
    {
        let fields: Vec<_> = spec.split_whitespace().collect();
        let [list, owner, role, role_el, bearer] = fields[..] else {
            panic!("bad row expectation: {spec}");
        };
        let (_, html) = root.split_once(&format!("data-testid=\"{list}\"")).unwrap();
        let html = html
            .split_once(" data-exact-list ")
            .map_or(html, |(part, _)| part);
        let tags: Vec<_> = html
            .split('<')
            .filter_map(|s| s.split_once('>').map(|(tag, _)| tag))
            .collect();
        let wrappers: Vec<_> = tags
            .iter()
            .enumerate()
            .filter(|(_, tag)| attr(tag, "data-listitemkey").is_some())
            .collect();
        assert!(!wrappers.is_empty(), "{list} has no prerendered rows");
        for (i, &(start, wrapper)) in wrappers.iter().enumerate() {
            let key = attr(wrapper, "data-listitemkey").unwrap();
            let pos = (key.trim_start_matches("n:").parse::<u32>().unwrap() + 1).to_string();
            let end = wrappers.get(i + 1).map_or(tags.len(), |&(index, _)| index);
            let roles: Vec<_> = tags[start..end]
                .iter()
                .enumerate()
                .filter_map(|(index, tag)| {
                    if tag.starts_with('/') {
                        return None;
                    }
                    let id = if index == 0 {
                        "wrapper"
                    } else {
                        attr(tag, "data-testid").unwrap_or(tag)
                    };
                    Some((id, item_role(tag)?))
                })
                .collect();
            let projected: Vec<_> = tags[start..end]
                .iter()
                .enumerate()
                .filter_map(|(index, tag)| {
                    let pair = (attr(tag, "aria-posinset"), attr(tag, "aria-setsize"));
                    (pair != (None, None)).then(|| {
                        let id = if index == 0 {
                            "wrapper"
                        } else {
                            attr(tag, "data-testid").unwrap_or(tag)
                        };
                        (id, pair)
                    })
                })
                .collect();
            let expected_roles = if role == "-" {
                vec![]
            } else {
                vec![(role_el, role)]
            };
            let expected_positions = if bearer == "-" {
                vec![]
            } else {
                vec![(bearer, (Some(pos.as_str()), Some("200")))]
            };
            let wrapper_role = if owner == "list" {
                "listitem"
            } else {
                "presentation"
            };
            if roles != expected_roles
                || projected != expected_positions
                || attr(wrapper, "role") != Some(wrapper_role)
            {
                failures.push(format!(
                    "{list} {key}: wrapper={:?} (want {wrapper_role}), roles={roles:?} (want {expected_roles:?}), positions={projected:?} (want {expected_positions:?})",
                    attr(wrapper, "role")
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn authored_set_numbers_render_in_web_document() {
    let html = super::document::document(
        r#"
component Repro
  view
    column role="listbox" aria-label="Fruits"
      text "Apple" role="option" aria-selected=false aria-posinset=5 aria-setsize=100
      text "Pear" role="option" aria-setsize=-1
"#,
    );
    assert!(
        html.contains(r#"aria-posinset="5""#) && html.contains(r#"aria-setsize="100""#),
        "expected authored position and size in web document: {html}"
    );
    assert!(
        html.contains(r#"aria-setsize="-1""#),
        "expected unknown -1 size in web document: {html}"
    );
}
