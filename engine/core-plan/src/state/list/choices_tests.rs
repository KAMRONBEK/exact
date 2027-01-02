//! The items of rows that a list has not mounted.
use super::*;

#[test]
fn a_list_gives_the_items_of_rows_that_are_not_mounted() {
    let plan = plan(
        r#"component App:
  state off = false
  action press:
    off = !off
  view:
    column:
      list virtualized=true role="listbox" height=100 estimated-item-height=20 testId="rows":
        for n in range(300) key=n:
          column testId=`row-${n}`:
            button `Town ${n}` role="option" disabled=(n == 200)
            text "Plain" role="option"
            row role="option" aria-label=(n == 201 ? " " : `Named ${n}`) press=press:
              text "Inside"
            Two(n=n, press=press)
            row role="toolbar":
              button "Other" role="option"
            column aria-disabled=(n == 201):
              button "Last" role="option"
      list testId="whole" virtualized=true height=100 estimated-item-height=20:
        for n in range(2) key=n:
          button n.toString() role="option"

component Two(n: number, press: action()):
  view:
    column:
      if n == 202:
        button "Hidden" role="option" aria-hidden=true
        button "Gone" role="option" display="none"
        input type="range" role="option" aria-label="Size" value=1 min=0 max=9
        input role="option" aria-label="Search" value=""
        select role="option" aria-label="Country" value="a":
          option "A" value="a"
      if n == 203:
        dialog aria-label="Rename":
          button "Apply" role="option"
        row role="option" press=press:
          text "New"
          text "York"
      text role="option" press=press:
        text "One "
        text `two ${n}`
"#,
    );
    let space = Constraints::new(120 * 64, 160 * 64);
    let mut s = crate::boot_selected(&plan, 1, space, "/", 0., crate::DYNAMIC).unwrap();
    let first = s.virtualized_list_slots()[0];
    settle(&mut s, first, 0.);
    let list = |name| s.target(name).unwrap();
    let rows = list("rows");
    let (mounted, count) = s.list_rows_mounted(rows).unwrap();
    assert_eq!(count, 300);
    assert!(mounted.iter().any(|(_, row)| *row == 0) && mounted.len() < 40);
    assert!(s.target("row-200").is_none());
    let (mounted, count) = s.list_rows_mounted(list("whole")).unwrap();
    assert_eq!(mounted.len(), count);
    let items = |row| {
        let items = s.row_items(rows, row, "option").unwrap();
        let items = items.into_iter().map(|item| (item.at, item.label));
        items.collect::<Vec<_>>()
    };
    let item = |at, label: &str| (at, label.to_string());
    for (row, expected) in [
        (
            0,
            vec![
                item(0, "Town 0"),
                item(2, "Named 0"),
                item(3, "One two 0"),
                item(4, "Last"),
            ],
        ),
        (
            200,
            vec![
                item(2, "Named 200"),
                item(3, "One two 200"),
                item(4, "Last"),
            ],
        ),
        (
            201,
            vec![
                item(0, "Town 201"),
                // A blank label leaves the name to the text.
                item(2, "Inside"),
                item(3, "One two 201"),
            ],
        ),
        (
            202,
            vec![
                item(0, "Town 202"),
                item(2, "Named 202"),
                item(8, "One two 202"),
                item(9, "Last"),
            ],
        ),
        (
            203,
            vec![
                item(0, "Town 203"),
                item(2, "Named 203"),
                item(3, "New York"),
                item(4, "One two 203"),
                item(5, "Last"),
            ],
        ),
    ] {
        assert_eq!(items(row), expected, "row {row}");
    }
    assert!(s.row_items(rows, 0, "treeitem").unwrap().is_empty());
    assert!(s.row_items(rows, 300, "option").is_none());
}
