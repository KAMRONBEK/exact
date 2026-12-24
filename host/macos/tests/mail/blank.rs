use super::*;

#[test]
#[ignore = "presses blank places of an AppKit window, its sheets and a popover during an edit"]
fn blank_press_ends_editing_on_main() {
    exercise_blank_press(false);
}

#[test]
#[ignore = "presses blank places of an AppKit window, its sheets and a popover on a worker"]
fn blank_press_ends_editing_on_worker() {
    exercise_blank_press(true);
}

fn exercise_blank_press(worker: bool) {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.contract"),
        include_str!("blank.contract"),
    )
    .unwrap();
    fs::write(
        app.path().join("app.json"),
        format!(
            r#"{{"app":{{"name":"BlankPress","id":"org.example.blankpress"}},"host":{{"macos":{{"workerEngine":{worker}}}}}}}"#
        ),
    )
    .unwrap();
    // AppKit delivers a click to the views of a window that is on screen.
    exercise_window(
        app.path(),
        &workspace_root().join(if worker {
            "target/macos-blank"
        } else {
            "target/macos-blank-direct"
        }),
        "BlankPress",
        &format!(
            "private let expectsWorker = {worker}\n{}",
            include_str!("BlankPress.swift")
        ),
        true,
    );
}
