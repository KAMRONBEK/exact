use super::run;

/// A style can make a button of a header a box, which a navigation bar cannot hold. The check
/// names that button once, also when it is not the one that opens the menu.
#[test]
fn a_header_menu_refusal_names_the_button_whose_style_draws_a_box() {
    let check = |done: &str, more: &str, header: &str, label: &str, handler: &str| {
        let app = format!(
            r##"routes nav:
  home "/"
component App:
  state x = ""
  action set(v: string):
    x = v
  view:
    main navigationKey=`${{top(nav).id}}` width="100%" height="100%":
      for e in stack(nav) key=e.id:
        column navigationKey=`${{e.id}}`:
          header{header}:
            h1 "Letter"
            button "Done" press=set("d"){done}
            button popovertarget="m"{label}:
              image "symbol:more"{more}
          column id="m" popover="auto" role="menu":
            button "A" role="menuitem"{handler} popovertarget="m" popovertargetaction="hide"
          button x press=set("b") background-color="#336699"
"##
        );
        let (out, _) = run("exact check ios", &[("app.contract", app.as_bytes())]);
        let errors =
            (out.findings.into_iter()).filter(|f| f.severity == exact_diag::Severity::Error);
        errors
            .map(|f| (f.range.unwrap().line, f.message, f.related.len()))
            .collect::<Vec<_>>()
    };
    let empty = check(
        "",
        " aria-hidden=true",
        "",
        r#" aria-label=(x == "" ? "More" : "")"#,
        r#" press=set("a")"#,
    );
    assert!(
        empty
            .iter()
            .any(|(_, message, _)| message.contains("aria-label")),
        "{empty:?}"
    );
    let missing = check("", "", "", r#" aria-label="More""#, "");
    assert!(
        matches!(&missing[..], [(17, message, 0)] if message.contains("`press`")),
        "{missing:?}"
    );
    let check = |done, more, header, label| check(done, more, header, label, r#" press=set("a")"#);
    let unnamed = check("", " aria-hidden=true", "", "");
    assert!(
        unnamed
            .iter()
            .any(|(_, message, _)| message.contains("aria-label")),
        "{unnamed:?}"
    );
    let check = |done, more, header| check(done, more, header, r#" aria-label="More""#);
    for (done, more, line, related, named) in [
        (
            " background-color=\"#fff\"",
            "",
            13,
            0,
            "its `background-color`",
        ),
        (" appearance=\"none\"", "", 13, 0, "its `appearance`"),
        ("", " width=22 height=24", 14, 0, "not `width`"),
        ("", " height=24", 14, 0, "`height`"),
        (
            "",
            " aria-hidden=false alt=\"Menu\"",
            14,
            0,
            "`aria-hidden`",
        ),
        ("", " width=0 height=0", 14, 0, "`width`"),
        ("", " color=\"red\"", 14, 0, "not `color`"),
        (
            " background-color=\"#fff\"",
            " width=22",
            13,
            1,
            "its `background-color`",
        ),
    ] {
        let found = check(done, more, "");
        assert!(
            matches!(&found[..], [(at, message, also)]
                if *at == line && *also == related && message.contains(named)),
            "{done}{more}: {found:?}"
        );
        let own = check(done, more, " appearance=\"none\"");
        assert!(
            own.is_empty(),
            "{done}{more} in a header of its own: {own:?}"
        );
    }
    for more in [
        "",
        " width=24 height=24",
        " aria-hidden=true",
        " width=24 height=24 aria-hidden=true",
        r#" width=24 height=24 aria-hidden="true""#,
    ] {
        let found = check("", more, "");
        assert!(found.is_empty(), "{more}: {found:?}");
    }
}

#[test]
fn custom_header_buttons_keep_their_own_accessibility() {
    for (look, image) in [
        (r#"appearance="none""#, ""),
        (r##"background-color="#336699""##, ""),
        (r#"display="block""#, ""),
        ("", r#"color="red""#),
    ] {
        let source = format!(
            r#"routes nav:
  home "/"
component App:
  state favorite = false
  action toggle:
    favorite = !favorite
  view:
    main navigationKey=`${{top(nav).id}}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${{e.id}}`:
          header:
            h2 "Favorite"
            button press=toggle aria-hidden=true {look}:
              image "symbol:star" width=24 height=24 aria-hidden=true {image}
"#
        );
        for command in ["exact check ios", "exact check macos"] {
            let (out, _) = run(command, &[("app.contract", source.as_bytes())]);
            for finding in out.findings {
                assert_ne!(
                    finding.severity,
                    exact_diag::Severity::Error,
                    "{look} {image}: {}",
                    finding.message
                );
            }
        }
    }
}
