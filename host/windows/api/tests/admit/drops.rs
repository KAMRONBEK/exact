//! Drops from another application (LLP 1263.003).
use super::{admit, plan, refused, App, Runner};
use exact_plan::Plan;

fn page(body: &str) -> Plan {
    plan(&format!(
        r#"component App:
  state got = ""
  action onDrop(e: DragEvent):
    got = e.types.join(",")
  action over:
    got = "over"
  action failed(reason: string):
    got = reason
  view:
    column:
      {body}
"#
    ))
}

#[test]
fn windows_admits_what_another_application_drags_in_the_standard_program() {
    for body in [
        r#"view drop=onDrop dropAccept="image/*""#,
        r#"view drop=onDrop dropAccept="files" error=failed"#,
        r#"view drop=onDrop dropAccept="text/plain" error=failed"#,
        r#"button "Import" press=over drop=onDrop dropAccept="text/csv,.csv""#,
        r#"scroll drop=onDrop dropAccept="text/plain" height=40"#,
        r#"column dragenter=over dragover=over dragleave=over drop=onDrop dropAccept="text/uri-list, text/plain, image/*""#,
        "column dragenter=over dragleave=over:\n        row drop=onDrop dropAccept=\"x-exact/file\"",
    ] {
        let runner = admit(&page(body), &App::default());
        assert_eq!(runner.unwrap(), Runner::Standard, "{body}");
    }
}

#[test]
fn windows_names_the_repair_of_a_drop_that_no_drag_could_reach() {
    for (body, remedy) in [
        ("view drop=onDrop", "`text/plain` or `text/uri-list`"),
        (
            r#"view drop=onDrop dropAccept="x-exact/card""#,
            "Put a Move button beside it",
        ),
        (
            "view dragenter=over",
            "Add `drop` and `dropAccept` to this element",
        ),
    ] {
        let why = refused(&page(body));
        assert!(why.contains(remedy), "{body}: {why}");
    }
}
