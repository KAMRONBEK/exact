//! Which scroll boxes a route session saves and places.
use crate::{plan, projection, regressions_tests::fixture, route_scroll};

#[test]
fn scroll_restoration_manual_opts_out_of_scroll_kinds() {
    let source = r#"component App
  view
    column
      scroll height=120 testId="default"
        text "Default"
      scroll height=120 scroll-restoration="auto" testId="auto"
        text "Auto"
      scroll height=120 scroll-restoration="manual" testId="manual"
        text "Manual"
      box overflow-x="auto" scroll-restoration="manual" testId="manual-box"
        text "Carousel"
"#;
    let compiled = contract::compile(source).unwrap();
    let plan = plan::Plan::new(&compiled);
    let ids: Vec<_> = route_scroll::scroll_kinds(&plan)
        .into_iter()
        .map(|i| projection::props::literal(&plan, i, exact_kernel_style::PropId::TestId).unwrap())
        .collect();
    assert_eq!(ids, ["default", "auto"]);
}

#[test]
fn scroll_restoration_takes_one_of_two_words() {
    for (word, admitted) in [
        ("\"auto\"", true),
        ("\"manual\"", true),
        ("\"none\"", false),
        ("(own ? \"manual\" : \"auto\")", false),
        ("mode", false),
    ] {
        let mode = if word == "mode" {
            "  derive mode = \"manual\"\n"
        } else {
            ""
        };
        let source = format!(
            "component App:\n  state own = true\n{mode}  action flip:\n    own = !own\n  view:\n    column:\n      button \"Flip\" press=flip\n      scroll height=100 scroll-restoration={word}:\n        text `${{own}}`\n      if own:\n        scroll height=100 scrollTop=(own ? 9 : 0) scroll-restoration={word}:\n          text \"Shown\"\n"
        );
        for development in [false, true] {
            let (_temp, mut request) = fixture(&source);
            request.development = development;
            match crate::prepare(&request) {
                Ok(site) => {
                    let page = String::from_utf8_lossy(&site.files["index.html"]);
                    assert!(admitted && !page.contains("...{}"), "{word}: {page}");
                }
                Err(e) => assert!(
                    !admitted && format!("{e:?}").contains("scroll-restoration is"),
                    "{word}: {e:?}"
                ),
            }
        }
    }
}

#[test]
fn a_page_notes_what_its_scroll_commands_move() {
    for (command, scrolls) in [
        ("scrollIntoView(\"field\", block=\"start\")", true),
        ("scrollBy(\"box\", 0, 90)", true),
        ("focus(\"field\")", true),
        ("selectText(\"field\")", true),
        ("blur()", false),
    ] {
        for (body, boxes) in [
            ("column id=\"box\" height=120 overflow-y=\"auto\"", true),
            ("column", false),
        ] {
            if !boxes && command.starts_with("scrollBy") {
                continue;
            }
            let source = format!(
                r#"routes nav
  home "/"
    render=build
  far "/far"
    render=build
component App
  state note = ""
  action write(next: string)
    note = next
  action open
    nav = push(nav, path("far"))
    {command}
  view
    main navigationKey=`${{top(nav).id}}`
      button "Open" press=open
      {body}
        input id="field" aria-label="Note" value=note input=write
"#
            );
            for development in [false, true] {
                let (_temp, mut request) = fixture(&source);
                request.development = development;
                let site = crate::prepare(&request).unwrap();
                let noted = site.files.iter().any(|(name, file)| {
                    (name.ends_with(".html") || name.ends_with(".js"))
                        && String::from_utf8_lossy(file).contains("_kept")
                });
                assert_eq!(noted, scrolls && boxes, "{command}, {body}");
            }
        }
    }
}

#[test]
fn route_scroll_skips_window_reset_when_document_scroller_is_inert() {
    let source = r#"routes nav:
  home "/"
  detail "/detail"
component App:
  view:
    column:
      scroll document height=120 inert=(top(nav).name == "detail"):
        text "Feed"
"#;
    let compiled = contract::compile(source).unwrap();
    let plan = plan::Plan::new(&compiled);
    let kinds = route_scroll::scroll_kinds(&plan);
    let emitted =
        route_scroll::scroll_session(&plan, &kinds, false, true, false, false, (false, false))
            .unwrap();
    assert!(
        emitted.contains(
            "still=routePagesLeft?.has(page)&&page.closest('[inert]');\nif(saved||!restore&&!still)place(window,"
        ),
        "expected inert document-scroller guard before place(window, left, top)"
    );
}

#[test]
fn a_session_reveals_a_part_only_when_the_view_can_name_one() {
    for (attribute, reveals) in [
        ("", false),
        (" testId=\"last\"", false),
        (" id=\"last\"", true),
    ] {
        let source = format!(
            r#"routes nav:
  home "/"
component App:
  view:
    scroll height=120:
      text "Feed"
      text "End"{attribute}
"#
        );
        let compiled = contract::compile(&source).unwrap();
        let plan = plan::Plan::new(&compiled);
        let kinds = route_scroll::scroll_kinds(&plan);
        let emitted =
            route_scroll::scroll_session(&plan, &kinds, false, true, false, false, (false, false))
                .unwrap();
        assert_eq!(emitted.contains("scrollIntoView"), reveals, "{attribute}");
    }
}
