use super::*;

const NOTE: &str = r#"component App:
  state dirty = true
  state attempts = 0
  action leave:
    attempts = attempts + 1
    if dirty:
      preventDefault()
  action accept:
    dirty = false
  view:
    column beforeunload=leave:
      text `${attempts}` testId="attempts"
      button "Saved" press=accept width=120 height=40
"#;

#[cfg(not(feature = "before-unload"))]
#[test]
fn seeded_without_support_the_app_cannot_promise_a_veto() {
    refused(contract::compile(NOTE).unwrap(), "beforeunload");
}

#[cfg(feature = "before-unload")]
#[test]
fn seeded_close_honors_only_the_current_veto() {
    check_veto(NOTE);
}

#[cfg(feature = "before-unload")]
fn check_veto(source: &str) {
    let mut app = Display::boot(contract::compile(source).unwrap(), (320, 240), 96).unwrap();
    let show = |f, _| Ok(f);
    app.dispatch(Expose, show).unwrap();
    for expected in ["1", "2"] {
        assert!(app.dispatch(Close, show).unwrap(), "lost the draft");
        assert_eq!(app.host.text("attempts").as_deref(), Some(expected));
    }
    let rect = app.host.presented().unwrap().controls[0].rect;
    let (x, y) = (rect.x + 5, rect.y + 5);
    assert!(app.dispatch(Down(x, y), show).unwrap());
    assert!(app.dispatch(Up(x, y), show).unwrap());
    assert!(!app.dispatch(Close, show).unwrap());
}

#[cfg(feature = "before-unload")]
#[test]
fn seeded_explicit_close_skips_the_veto_from_a_pointer_or_key() {
    let source = NOTE.replace("dirty = false", "close()");
    for pointer in [true, false] {
        let mut app = Display::boot(contract::compile(&source).unwrap(), (320, 240), 96).unwrap();
        let show = |f, _| Ok(f);
        app.dispatch(Expose, show).unwrap();
        assert!(app.dispatch(Close, show).unwrap());
        let exit = if pointer {
            let rect = app.host.presented().unwrap().controls[0].rect;
            let (x, y) = (rect.x + 5, rect.y + 5);
            assert!(app.dispatch(Down(x, y), show).unwrap());
            Up(x, y)
        } else {
            app.dispatch(Stroke("Tab", Held::default(), false), show)
                .unwrap();
            Stroke("Enter", Held::default(), false)
        };
        assert!(!app.dispatch(exit, show).unwrap());
        assert_eq!(app.host.text("attempts").as_deref(), Some("1"));
    }
}

#[cfg(feature = "before-unload")]
#[test]
fn seeded_close_admits_only_one_permanent_root_listener() {
    let child = NOTE.replace("testId=", "beforeunload=leave testId=");
    for source in [
        child.replace("column beforeunload=leave:", "column:"),
        child,
        NOTE.replace(
            "column beforeunload=leave",
            "column:\n      if dirty:\n        column beforeunload=leave",
        )
        .replace("      text", "          text")
        .replace("      button", "          button"),
    ] {
        refused(contract::compile(&source).unwrap(), "beforeunload");
    }
    let dialog = NOTE.replace("dirty = false", "close(\"dialog\")");
    // The shell closes the dialog that an action names.
    if cfg!(not(feature = "shell")) {
        refused(contract::compile(&dialog).unwrap(), "close");
    }
}

#[cfg(feature = "before-unload")]
#[test]
fn close_checks_the_mounted_draft() {
    let source = NOTE
        .replace(
            "  state dirty",
            "  collect:\n    unsaved: bool = any\n  state dirty",
        )
        .replace("if dirty:", "if unsaved:")
        .replace("      text", "      if dirty:\n        Draft()\n      text")
        + "component Draft:\n  report:\n    unsaved = true\n  view:\n    text \"Draft\"\n";
    check_veto(&source);
}
