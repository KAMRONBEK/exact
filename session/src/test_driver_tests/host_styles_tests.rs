use super::*;

fn run(style: &str, content: &str) -> exact_op::Outcome {
    let dir = Dir::fresh().unwrap();
    let source = format!(
        r##"component App:
  state name = ""
  state ink = "#123456"
  action rename(next: string):
    name = next
  view:
    column {style}:
      input type="text" aria-label="Name" value=name input=rename testId="name"
      text "Hello" testId="hello"
{content}"##
    );
    std::fs::write(dir.0.join("app.contract"), source).unwrap();
    std::fs::write(
        dir.0.join("app.test.contract"),
        "test \"opens\":\n  type \"name\" \"Ada\"\n  expect state name == \"Ada\"\n  expect text \"hello\" == \"Hello\"\n",
    )
    .unwrap();
    exact_test(&dir.0, "app.test.contract")
}

#[test]
fn a_style_only_a_host_paints_does_not_stop_the_tests() {
    let field = "      input type=\"text\" aria-label=\"Ink\" caret-color=\"#123456\"\n";
    let turned = "      svg width=12 height=12 transform=\"scale(0.8)\":\n        circle r=2\n";
    // No portable session takes a mask, so this app runs with UIKit's rules.
    let masked = r##"      svg width=12 height=12 transform="scale(0.8)" mask="url(#m)":
        mask id="m":
          rect width=4 height=4 fill="#ffffff"
        circle r=2
"##;
    let clip = r#"clip-path="circle(4px)""#;
    for (style, content) in [
        ("", field),
        ("caret-color=ink", field),
        (r##"text-shadow="0 1px 2px #000000""##, field),
        (r##"outline="2px solid #000000""##, field),
        (r#"backdrop-filter="blur(4px)""#, field),
        (r#"font-feature-settings="'tnum'""#, field),
        (clip, field),
        ("", turned),
        (clip, masked),
    ] {
        let outcome = run(style, content);
        assert!(
            outcome.findings.is_empty(),
            "{style}: {:?}",
            outcome.findings
        );
        let rows = failures(&outcome);
        assert!(
            rows.len() == 1 && rows[0].1.is_empty(),
            "{style} {content}: {rows:?}"
        );
    }
}

#[test]
fn a_style_whose_layout_is_unknown_is_named_where_it_is_written() {
    let outcome = run("break-inside=\"avoid\" grid-auto-flow=\"row\"", "");
    let said = outcome.result["tests"][0].to_string();
    for part in [
        "`break-inside` (app.contract:7)",
        "`grid-auto-flow` (app.contract:7)",
        "exact test web",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
}
