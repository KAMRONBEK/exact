use super::{data_manifest, index, prepare, Path};

pub(super) fn publish(root: &Path) {
    let path = "L 30 40 L 50 60 ".repeat(24);
    let surface = r#"component App:
  state wide = false
  action toggle:
    wide = !wide
  view:
    main:
      box testId="plain" opacity=(wide ? none : 0.5) clip-path="path('M 0 0 PATH Z')"
      column testId="pane" height=40 width=(wide ? 200 : 100) --ink=(wide ? none : some("green"))
      box testId="clip" clip-path="path('M 0 0 PATH Z')" --ink=(wide ? none : some("blue"))
      button "Toggle" press=toggle
      list listStyle="grouped":
        section:
          row:
            text "Item"
      remote-surface testId="slot":
        text "Slot"
"#;
    let surface = surface.replace("PATH", &path);
    let rows = r#"component App:
  view:
    main:
      list virtualized=true estimated-item-height=40 listStyle="none" height=120 display="block" overflow-y="auto" testId="list":
        for i in range(120) key=i:
          row height=40 --idx=i:
            if i < 60:
              text `item ${i}` height=(i >= 0 ? 40 : 20) --a=1
            else:
              text `item ${i}` height=(i >= 0 ? 40 : 20) --b=i
"#;
    let recycled = format!("{rows}      remote-surface testId=\"slot\":\n        text \"Slot\"\n");
    let plain_row = recycled.replace(
        "40 : 20) --b=i",
        &format!(r#"32 : 20) clip-path="path('M 0 0 {path} Z')""#),
    );
    let baked = r#"type Viewport = {
  arrangementAvailable: bool,
}
component App:
  resource viewport = exactViewport() as shape Viewport
  state show = true
  action toggle:
    show = !show
  view:
    main:
      box testId="plain" opacity=(show ? 0.5 : none)
      if viewport.arrangementAvailable:
        box --unused=1
      button "Toggle" press=toggle
      remote-surface testId="slot":
        text "Slot"
"#;
    let absent = baked.replace(
        "if viewport.arrangementAvailable:\n        box --unused=1",
        "box --unused=none",
    );
    for (name, source, development) in [
        ("surface", surface.as_str(), false),
        ("surface-dev", &surface, true),
        ("recycle", rows, false),
        ("surface-recycle", &recycled, false),
        ("surface-plain", &plain_row, false),
        ("surface-none", &absent, false),
        ("surface-baked", baked, false),
    ] {
        let request = prepare(
            &root.join(name),
            &data_manifest(&[], false),
            source,
            development,
        );
        let html = index(&request);
        if matches!(name, "surface-none" | "surface-baked") {
            assert!(!html.contains("$customWrite") && !html.contains("$sduiStyle"));
        }
    }
}
