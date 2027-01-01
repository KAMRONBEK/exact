use super::exercise_list_fixture;

#[test]
#[ignore = "scrolls and edits a virtualized strip in an offscreen AppKit window"]
fn horizontal_list_placement() {
    for worker in [true, false] {
        exercise_list_fixture(
            worker,
            "Strip",
            include_str!("strip.contract"),
            include_str!("StripWindow.swift"),
        );
    }
}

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

#[test]
#[ignore = "opens a list at the end of its fixed footer in an AppKit window"]
fn fixed_views_in_the_history() {
    let source = include_str!("placement.contract")
        .replace(
            "        for i in range(lines)",
            "        view height=17\n        for i in range(lines)",
        )
        .replace(
            "            text `Line ${i}`",
            "            text `Line ${i}`\n        view height=23",
        );
    let fixture = include_str!("PlacementWindow.swift").replace("1400", "1440");
    exercise_list_fixture(true, "Placement", &source, &fixture);
}

fn exercise_list_placement(worker: bool) {
    exercise_list_fixture(
        worker,
        "Placement",
        include_str!("placement.contract"),
        include_str!("PlacementWindow.swift"),
    );
}

/// The session view of a collection answers placement requests as the app's own session does.
#[test]
#[ignore = "opens and follows list ends in an AppKit app with a collection"]
fn list_placement_with_a_collection() {
    let contract = include_str!("placement.contract")
        .replace(
            "component App\n",
            "type Note = {\n  id: string,\n  title: string,\n}\ncollection notes: Note key id origin:\n  order (id)\ncomponent App:\n",
        )
        .replace(
            "    column width=\"100%\" height=\"100%\"\n",
            "    column width=\"100%\" height=\"100%\"\n      list virtualized=true height=40 flex-shrink=0 estimated-item-height=40\n        for note in notes\n          row height=40\n            text note.title\n",
        );
    exercise_list_fixture(
        false,
        "Collected",
        &contract,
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
#[ignore = "loads pictures above the clip of an AppKit list during a gesture"]
fn list_placement_of_loaded_pictures() {
    // The host reports the sizes itself. This address accepts a request and never answers.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let contract = r#"
component App
  state step = 0
  action advance
    step = step + 1
  view
    column width="100%" height="100%"
      list virtualized=true listStyle="none" width=320 height=400 flex-shrink=0 estimated-item-height=40 testId="list"
        for i in range(200) key=i
          row width="100%" min-height=40
            if i == 8 || i == 10
              image `http://ADDRESS/${i}.png` alt="Picture" testId=`picture-${i}`
            else
              text `Row ${i}` testId=`row-${i}`
      button "Advance" press=advance testId="advance"
      text `Step ${step}` testId="step"
"#
    .replace("ADDRESS", &silent.local_addr().unwrap().to_string());
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "Picture",
            &contract,
            include_str!("PictureWindow.swift"),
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

#[test]
#[ignore = "returns to a scrolled collection in an offscreen AppKit window"]
fn local_collection_back() {
    exercise_list_fixture(
        false,
        "CollectionBack",
        include_str!("back.contract"),
        include_str!("CollectionBack.swift"),
    );
}

#[test]
#[ignore = "reads the clip of a virtualized strip in an offscreen AppKit window"]
fn a_windowed_strip_from_the_right() {
    exercise_list_fixture(
        true,
        "RightStrip",
        include_str!("../../../../apple/tool/tests/gestures/rtl-window/app.contract"),
        include_str!("RightStripWindow.swift"),
    );
}
