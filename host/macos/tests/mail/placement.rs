use super::exercise_list_fixture;

#[test]
#[ignore = "opens and follows list ends from scene placement requests on the AppKit worker"]
fn list_placement_on_appkit() {
    exercise_list_placement(true);
}

#[test]
#[ignore = "checks list placement with the worker disabled"]
fn list_placement_on_main() {
    exercise_list_placement(false);
}

fn exercise_list_placement(worker: bool) {
    exercise_list_fixture(
        worker,
        "Placement",
        include_str!("placement.contract"),
        include_str!("PlacementWindow.swift"),
    );
}

#[test]
#[ignore = "rewraps a shaped paragraph above the clip of an AppKit list"]
fn list_placement_of_shaped_text() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "ShapedReader",
            r#"
component App
  state narrow = false
  state step = 0
  action side
    narrow = !narrow
  action advance
    step = step + 1
  view
    column width="100%" height="100%"
      list virtualized=true listStyle="none" width=(narrow ? 180 : 320) height=200 flex-shrink=0 estimated-item-height=40 testId="list"
        for i in range(30) key=i
          column width="100%" height=(i == 10 ? 640 : 40)
            if i == 10
              text "The morning train leaves the harbour and crosses the river. The afternoon train returns by the same bridge. We can see both from the station garden. There are benches beside the gate and a clock above the ticket office." width="40%" text-wrap="balance" font-size=16 line-height="20px" testId="shaped"
            else
              text `Row ${i}`
      button "Side" press=side testId="side"
      button "Advance" press=advance testId="advance"
      text `Step ${step}` testId="step"
"#,
            include_str!("ShapedReaderWindow.swift"),
        );
    }
}

#[test]
#[ignore = "compares gradient and child paint ranks in an offscreen AppKit window"]
fn gradient_behind_negative_children_on_appkit() {
    exercise_list_fixture(
        false,
        "Gradient",
        r#"
component App:
  view:
    column:
      for radius in [0, 10, 20] key=radius:
        view position="relative" z-index=0 width=64 height=80 border-radius=radius border-top-left-radius=(radius == 20 ? 4 : radius) testId=`shade-${radius}` background-image=(radius == 20 ? "radial-gradient(circle, blue, cyan), linear-gradient(blue, cyan)" : "linear-gradient(blue, cyan)"):
          view position="relative" z-index=-1 width=32 height=40 testId=`child-${radius}` background-color="red"
"#,
        include_str!("GradientWindow.swift"),
    );
}

/// A header of a picture, two texts and a button is as high as SwiftUI's, also after the
/// window's pixels to a point change.
#[test]
#[ignore = "builds a release app and reads its boxes in an offscreen AppKit window"]
fn system_spacing_on_appkit() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "Spacing",
            r#"component App:
  action zoom:
    setPageZoom(2)
  view:
    column gap="-exact-system" padding="-exact-system" align-items="start":
      view width=96 height=96 testId="image"
      text "Headline" font="-exact-headline" testId="title"
      text "Caption" font="-exact-caption1" testId="caption"
      button "Larger" press=zoom testId="button"
"#,
            include_str!("SpacingWindow.swift"),
        );
    }
}
