use super::*;

/// The plain program runs one window, and an overlay stays alone.
#[test]
fn an_app_opens_more_windows_in_the_standard_program() {
    let app = |action: &str, link: &str| {
        plan(&format!(
            r#"routes nav:
  home "/" Home
component App:
  view:
    column:
      outlet
component Home:
  action more:
    {action}
  view:
    column:
      button "More" press=more
      link href="/"{link}:
        text "Home"
"#
        ))
    };
    let stays = "nav = go(nav, path(\"home\"))";
    let mut overlay = App::default();
    overlay.window.kind = WindowKind::Overlay;
    let framed = App::default();
    assert_eq!(admit(&app(stays, ""), &framed).unwrap(), Runner::Plain);
    assert_eq!(admit(&app(stays, ""), &overlay).unwrap(), Runner::Standard);
    for opens in [
        app("openWindow(path(\"home\"))", ""),
        app("openWindow(path(\"home\"), reuse=false)", ""),
        app(stays, " target=\"_blank\""),
        app(stays, " window=\"new\""),
        app(stays, " window=\"reuse\""),
    ] {
        assert_eq!(admit(&opens, &framed).unwrap(), Runner::Standard);
        let refused = admit(&opens, &overlay).unwrap_err();
        assert_eq!(refused.len(), 1, "{refused:?}");
        assert!(refused[0].message.contains("An overlay covers the screen"));
    }
}
