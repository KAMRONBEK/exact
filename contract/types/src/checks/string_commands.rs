//! The commands that take a string take an enum's value too, as the rest
//! do: an enum is a string when it runs. A number or bool stays refused.

const CALLS: [(&str, &str); 9] = [
    ("setRangeText(v, v)", "type-set-range-text"),
    ("setRangeText(v, v, 0, 0, v)", "type-set-range-text"),
    ("showPopover(v)", "type-popover-command"),
    ("togglePopover(v, source=v)", "type-popover-command"),
    ("hidePopover(v)", "type-popover-command"),
    ("setMode(v, v)", "type-set-mode"),
    ("setRootFontSize(v)", "type-root-font-size"),
    ("observe(v, A(k=\"x\"), v)", "type-observe"),
    ("observeFeedback(v, v)", "type-observe"),
];

fn check(ty: &str, init: &str, call: &str) -> Result<(), String> {
    let src = format!(
        "shape A
  k: string

component App
  state v: {ty} = {init}
  action go
    {call}
  view
    button press=go
      text \"go\"
"
    );
    let file = contract_syntax::parse(&src).unwrap();
    crate::check(&file, |_| false)
        .map(|_| ())
        .map_err(|e| e.id.to_string())
}

#[test]
fn an_enum_is_a_string_argument() {
    let mut refused = Vec::new();
    for (call, _) in CALLS {
        for (ty, init) in [
            ("string", "\"end\""),
            ("enum<\"medium\", \"125%\">", "\"medium\""),
        ] {
            if let Err(id) = check(ty, init, call) {
                refused.push(format!("{call} with {ty}: {id}"));
            }
        }
    }
    assert!(refused.is_empty(), "{refused:#?}");
}

#[test]
fn a_number_or_bool_is_still_refused() {
    for (call, id) in CALLS {
        if call.starts_with("setRootFontSize") {
            assert_eq!(check("bool", "true", call), Err(id.to_string()), "{call}");
            // Each value of an enum is checked as a literal is.
            let enum_ty = "enum<\"medium\", \"end\">";
            assert_eq!(
                check(enum_ty, "\"medium\"", call),
                Err(id.to_string()),
                "{call}"
            );
            continue;
        }
        for (ty, init) in [("number", "1"), ("bool", "true")] {
            assert_eq!(
                check(ty, init, call),
                Err(id.to_string()),
                "{call} with {ty}"
            );
        }
    }
}
