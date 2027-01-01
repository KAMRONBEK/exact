use super::*;

fn tokens(names: &[&str]) -> Tokens {
    Tokens {
        names: names.iter().map(|n| (n.to_string(), None)).collect(),
        designed: true,
        parsed: true,
        ..Tokens::default()
    }
}

fn written(s: &str) -> Result<Option<String>, Why> {
    text(s, &tokens(&["ink", "space.row"]), false, &mut None).map(|o| o.map(|(s, _)| s))
}

#[test]
fn a_declared_var_is_its_name_wherever_it_stands() {
    assert_eq!(written("var(--ink)").unwrap().as_deref(), Some("ink"));
    assert_eq!(written("VAR( --ink )").unwrap().as_deref(), Some("ink"));
    assert_eq!(
        written("1px solid var(--ink, #000)").unwrap().as_deref(),
        Some("1px solid ink")
    );
    assert_eq!(
        written("color-mix(in srgb, var(--ink) 50%, var(--ink, rgb(0 0 0)))")
            .unwrap()
            .as_deref(),
        Some("color-mix(in srgb, ink 50%, ink)")
    );
    assert_eq!(
        written("var(--space.row)").unwrap().as_deref(),
        Some("space.row")
    );
    // Quoted text, and a word ending in `var(`, are not calls.
    assert_eq!(written("'var(--x)', serif").unwrap(), None);
    assert_eq!(written("somevar(--x)").unwrap(), None);
}

#[test]
fn any_other_var_is_refused() {
    assert_eq!(
        written("var(--inc)"),
        Err(Why::Unknown("inc".into(), false))
    );
    assert_eq!(
        written("var(--inc, red)"),
        Err(Why::Unknown("inc".into(), true))
    );
    assert_eq!(written("var(ink)"), Err(Why::Unnamed));
    assert_eq!(written("var(--ink"), Err(Why::Unnamed));
    // A name a template's hole completes.
    let t = tokens(&["ink"]);
    assert_eq!(text("var(--", &t, true, &mut None), Err(Why::Computed));
}

#[test]
fn the_hosts_safe_area_is_left_for_the_kernel() {
    let region = "var(--exact-safe-area-corners-inset-top, 0px)";
    assert_eq!(written(region).unwrap().as_deref(), Some(region));
    assert!(written(&region.replace("top", "top-other")).is_err());
    let row = "calc(-1 * var(--exact-safe-area-inset-top)) var(--ink)";
    assert_eq!(
        written(row).unwrap().as_deref(),
        Some("calc(-1 * var(--exact-safe-area-inset-top)) ink")
    );
    assert_eq!(
        written("var(--exact-safe-area-inset-middle)"),
        Err(Why::Unknown("exact-safe-area-inset-middle".into(), false))
    );
}

#[test]
fn a_fallback_is_kept_for_the_warning() {
    let t = tokens(&["ink"]);
    let (_, fallbacks) = text("var(--ink, #111)", &t, false, &mut None)
        .unwrap()
        .unwrap();
    assert_eq!(fallbacks, ["var(--ink, #111)"]);
    assert_eq!(call_name("var(--ink, #111)"), "ink");
    assert_eq!(whole_var(" var(--ink) "), Some(("ink".into(), false)));
    assert_eq!(
        whole_var("var(--ink, rgb(0 0 0))"),
        Some(("ink".into(), true))
    );
    assert_eq!(whole_var("color: var(--ink);"), None);
    assert_eq!(whole_var("var(--ink, #000) var(--paper)"), None);
}

#[test]
fn a_view_is_left_alone_when_no_candidate_rewrites() {
    for (pad, expected) in [
        ("8px", None),
        ("var(--exact-safe-area-inset-top, 0px)", None),
        ("var(--missing, 0px)", None),
        ("var(--gap, 4px) var(--gap, 6px)", Some("gap gap")),
    ] {
        let src = format!(
            r#"theme
  gap = "8px"
component App
  view
    Box(pad="{pad}")
component Box
  props
    pad: string
  view
    column padding=pad
      text "hi" margin=pad
"#
        );
        let file = contract_syntax::parse(&src).unwrap();
        let mut checked = contract_types::check(&file, crate::tags::style).unwrap();
        let mut ft = FileTokens::new(&file);
        let view = &mut checked.expanded.root.view;
        let carried = carries(Node::walk(view), &ft);
        if !pad.contains("var(") {
            assert!(ft.own.get().is_none() && ft.tokens.get().is_none());
        }
        assert_eq!(carried, expected.is_some(), "{pad}");
        let Some(expected) = expected else {
            continue;
        };
        let fallbacks = carry(view, &mut ft);
        assert_eq!(ft.carried_rows().len(), 2);
        for row in ft.carried_rows() {
            assert!(matches!(&row.value, Expr::Str(s, _) if s == expected));
        }
        let calls: Vec<_> = fallbacks.iter().map(|(_, call)| call.as_str()).collect();
        assert_eq!(calls, ["var(--gap, 4px)", "var(--gap, 6px)"]);
    }
}
