use super::{build_app, fs, probe_texts, release_in, run_with_probe, workspace_root};
use exact_macos::{build::select_for_plan, MacosAppConfig};

#[test]
#[ignore = "builds and launches a release AppKit observer window"]
fn callbacks_reach_the_displayed_window() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(
        root.join("app.contract"),
        r#"component Geometry:
  state size = ""
  state visibility = ""
  state hidden = ""
  action measure(w: number, h: number):
    setPageZoom(1.25)
    size = `${w}x${h}`
  action see(e: IntersectionObserverEntry):
    visibility = e.isIntersecting ? `inside ${e.intersectionRatio}` : "outside"
  action checkHidden(e: IntersectionObserverEntry):
    hidden = e.isIntersecting ? "inside" : `outside ${e.intersectionRatio}`
  view:
    column:
      view width=120 height=32 box-sizing="border-box" padding=4 resize=measure intersect=see
      view display="none" width=120 height=32 intersect=checkHidden
      text `${size} ${visibility} ${hidden}`
"#,
    )
    .unwrap();
    let options = release_in(workspace_root().join("target/macos-geometry"));
    let app = build_app(root, &options).unwrap();
    let probe = run_with_probe(&app.executable, &root.join("geometry.json"));
    assert_eq!(probe_texts(&probe), ["112x24 inside 1 outside 0"]);
}

#[test]
#[ignore = "builds and launches a release AppKit list window"]
fn probe_waits_for_visible_and_clipped_rows_on_the_worker() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let source = r#"component ListGeometry:
  state rows = range(80)
  state size = ""
  state inside = ""
  state outside = ""
  action measure(w: number, h: number):
    size = `${w}x${h}`
  action see(i: number, e: IntersectionObserverEntry):
    if i == 0:
      inside = e.isIntersecting ? `in ${e.intersectionRatio}` : "out"
    if i == 6:
      outside = e.isIntersecting ? "in" : "out"
  view:
    column width="100%" height="100%":
      view width=120 height=32 box-sizing="border-box" padding=4 resize=measure
      text `${size} ${inside} ${outside}`
      list virtualized=true width="100%" height=200 estimated-item-height=40:
        for i in rows key=i:
          row height=40 width="100%" intersect=see(i):
            text `Row ${i}`
"#;
    fs::write(root.join("app.contract"), source).unwrap();
    let plan = contract::compile(source).unwrap();
    let selected = select_for_plan(&plan, &MacosAppConfig::load(root).unwrap(), true);
    assert!(selected.worker_engine);
    let options = release_in(workspace_root().join("target/macos-list-geometry"));
    let app = build_app(root, &options).unwrap();
    let probe = run_with_probe(&app.executable, &root.join("geometry.json"));
    assert_eq!(probe_texts(&probe)[0], "112x24 in 1 out");
}

#[test]
#[ignore = "builds a release AppKit window"]
fn vertical_preview_remeasures_its_columns() {
    let app = tempfile::tempdir().unwrap();
    fs::write(app.path().join("app.contract"), r#"component Preview:
  state large = false
  state report = ""
  action inspect(e: PointerEvent):
    report = `${e.characterRange?.start ?? -1}`
  action read(e: Selection):
    let first = e.rects.at(0)
    let second = e.rects.at(1)
    if e.rects.length == 2 && (second?.x ?? -1) + 24 == (first?.x ?? -1) && (first?.width ?? 0) == 24 && (second?.width ?? 0) == 24:
      report = `${e.start}:${e.end}:${e.text}`
  action enlarge():
    large = !large
  view:
    column:
      text "「今日は、ABCを読む。」" lang="ja" height=130 writing-mode="vertical-rl" align-self="flex-start" font-size=(large ? 34 : 17) line-height="40px" testId="preview"
      article:
        text writing-mode="vertical-rl" height=130 testId="runs":
          text "今日"
          strong "ABC"
      text "" writing-mode="vertical-rl" align-self="flex-start" testId="empty"
      row:
        text "「今日は、ABCを読む。」" lang="ja" height=130 width=96 font-size=20 line-height="24px" user-select="text" writing-mode=(large ? "vertical-rl" : "horizontal-tb") selectionchange=read contextmenu=inspect testId="reader"
        text (large ? "一二三四五六「今日" : "一二三四五\n「今日") white-space="pre-wrap" lang="ja" height=130 width=96 font-size=20 line-height="24px" user-select="text" writing-mode="vertical-rl" testId="later"
        text writing-mode="vertical-rl" height=130 width=96 font-size=20 line-height="24px" user-select="text" testId="padded":
          text "今日"
          strong "ABC" padding-left=6
      text testId="fractional" user-select="text" contextmenu=inspect width=300 font-size=13 line-height=1.45 "The quick brown fox jumps over the lazy dog, then it runs along the river until the evening and comes home by the light of the moon."
      text report testId="report"
      button press=enlarge testId="size":
        text "Font size"
"#).unwrap();
    let out = workspace_root().join("target/macos-vertical");
    let exercise = include_str!("VerticalWindow.swift");
    let home = super::exercise_window(app.path(), &out, "Preview", exercise, false);
    for name in ["preview-17.png", "preview-34.png"] {
        fs::copy(home.path().join(name), out.join(name)).unwrap();
    }
}

#[test]
fn vertical_forms_link_only_with_the_paragraph_mode() {
    for (attr, linked) in [
        ("", false),
        ("font-size=20", false),
        (r#"user-select="text""#, false),
        (r#"writing-mode="vertical-rl""#, true),
    ] {
        let page = format!("component App:\n  view:\n    text \"今日\" {attr}\n");
        let plan = contract::compile(&page).unwrap();
        let mut selection = select_for_plan(&plan, &MacosAppConfig::defaults_for("Preview"), true);
        let (_, swift) = exact_macos::build::emit_links(&selection);
        assert_eq!(swift.contains("kCTVerticalFormsAttributeName"), linked);
        assert_eq!(
            selection
                .core_links(&plan)
                .unwrap()
                .contains(".with_vertical_text()"),
            linked
        );
    }
}

#[test]
#[ignore = "checks hit testing, focus and accessibility in an AppKit window"]
fn bound_visibility_keeps_space_and_passes_presses_through() {
    let app = tempfile::tempdir().unwrap();
    let root = workspace_root();
    fs::copy(
        root.join("apple/tool/tests/accessibility/visibility.contract"),
        app.path().join("app.contract"),
    )
    .unwrap();
    super::exercise_window(
        app.path(),
        &root.join("target/macos-visibility"),
        "Visibility",
        include_str!("VisibilityWindow.swift"),
        false,
    );
}
