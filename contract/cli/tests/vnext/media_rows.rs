//! A row that only `@media` sets leaves the element as it is written while the query is false.

use super::{boot, EmptySource};

/// Each element's display, direction and left padding in a narrow, a wide and a narrow window.
fn check(src: &str, looks: &[(&str, &str, &str)]) {
    let (_, mut r) = boot(src, EmptySource);
    for (width, wide) in [(320.0, false), (900.0, true), (320.0, false)] {
        r.set_viewport(width, 800.0).unwrap();
        let k = r.kernel();
        let drawn: Vec<_> = looks
            .iter()
            .map(|(id, ..)| {
                let style = &k.node_by_key(k.find_by_test_id(id)[0]).unwrap().style;
                let (row, pad) = (&style.flex_direction, &style.padding_left);
                format!("{id} {:?} {row:?} {pad:?}", style.display)
            })
            .collect();
        let want: Vec<_> = looks
            .iter()
            .map(|(id, narrow, matched)| format!("{id} {}", if wide { matched } else { narrow }))
            .collect();
        assert_eq!(drawn, want, "at {width}");
    }
}

#[test]
fn a_direction_for_wide_windows_leaves_a_column_a_column() {
    let src = r##"
style Spread:
  gap=20
  @media (min-width: 900px):
    flex-direction="row"
  @media (max-width: 480px):
    gap=16
style Gap:
  gap=8
style Up:
  flex-direction="column-reverse"
style Shown:
  @media (min-width: 900px):
    display="none"
component App:
  state on = true
  view:
    box:
      column class=Spread testId="class"
      column class=(on ? Spread : none) testId="choice"
      column testId="element":
        @media (min-width: 900px):
          flex-direction="row"
      column class=Up testId="over":
        @media (min-width: 900px):
          flex-direction="row"
      column style=[Up, Spread] testId="list"
      column style=[Gap, Up, Spread] testId="last"
      column class=Shown testId="shown"
"##;
    let (column, up) = ("Flex Column Points(0.0)", "Flex ColumnReverse Points(0.0)");
    let row = "Flex Row Points(0.0)";
    check(
        src,
        &[
            ("class", column, row),
            ("choice", column, row),
            ("element", column, row),
            ("over", up, row),
            ("list", up, row),
            ("last", up, row),
            ("shown", column, "None Column Points(0.0)"),
        ],
    );
}

#[test]
fn a_side_for_wide_windows_leaves_the_shorthand_under_it() {
    let src = r##"
style Pad:
  padding=16
  @media (min-width: 900px):
    padding-left=4
component App:
  view:
    box:
      column class=Pad testId="class"
      column padding=16 testId="element":
        @media (min-width: 900px):
          padding-left=4
      column padding-left=16 testId="sides":
        @media (min-width: 900px):
          padding=4
"##;
    let (narrow, wide) = ("Flex Column Points(16.0)", "Flex Column Points(4.0)");
    check(
        src,
        &[
            ("class", narrow, wide),
            ("element", narrow, wide),
            ("sides", narrow, wide),
        ],
    );
}
