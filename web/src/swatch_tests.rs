//! A background read from a record accepts every colour the app writes into it.
use crate::component_factories::component_dom;
use crate::expr_tests::build;

/// Rows whose fill is `a` until a press writes `b`.
fn rows(a: &str, b: &str) -> String {
    format!(
        r##"type Face = {{ id: number, fill: string }}
component App:
  state on = 0
  derive faces = range(2).map(i => Face(id=i, fill=(i == on ? "{a}" : "{b}")))
  action pick(i: number):
    on = i
  view:
    column:
      for f in faces key=f.id:
        button `${{f.id}}` press=pick(f.id) background-color=f.fill
"##
    )
}

#[test]
fn a_record_field_paints_every_colour_the_app_writes() {
    let html = build(&rows("light-dark(#fff3c4, #3d3a26)", "red")).unwrap();
    assert!(html.contains("color-scheme:light dark"), "{html}");
    component_dom::run(
        &component_dom::extract_scripts(&html),
        r#"
function expectFills(...fills) {
  buttons(root).forEach((b, i) => {
    const style = b.getAttribute('style');
    if (!style.includes('background-color:' + fills[i])) throw Error(style);
  });
}
expectFills('light-dark(', '#ff0000');
buttons(root)[1].onclick(ev());
expectFills('#ff0000', 'light-dark(');
"#,
    );
}

#[test]
fn seeded_a_string_that_is_not_a_colour_is_refused_before_a_press_meets_it() {
    let state = r##"component App:
  state fill = "#112233"
  action change:
    fill = "none"
  view:
    column:
      button "Change" press=change
      view background-color=fill
"##;
    for source in [rows("#112233", "none"), state.into()] {
        let refusal = build(&source).err().expect("a refusal");
        assert!(
            refusal.contains(r#"background-color can receive "none""#),
            "{refusal}"
        );
    }
}
