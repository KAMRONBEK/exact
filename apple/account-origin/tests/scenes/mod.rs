//! The scenes of an app with several windows (LLP 1172.009.001 §5), compiled over doubles of UIKit
//! and of the origin. `Check.swift` exits with the number of the first thing that is wrong.
use super::manifest;
use std::path::Path;
use std::process::Command;

/// The exit code of the check over `scenes`, the text of `AccountScenes.swift`.
fn check(dir: &Path, scenes: &str) -> Option<i32> {
    let file = dir.join("AccountScenes.swift");
    std::fs::write(
        &file,
        scenes.replace("import UIKit\n", "import Foundation\n"),
    )
    .unwrap();
    let program = dir.join("check");
    let run = Command::new("xcrun")
        .args(["swiftc", "-parse-as-library", "-o"])
        .arg(&program)
        .arg(file)
        .arg(manifest().join("swift/AccountWindows.swift"))
        .arg(manifest().join("swift/AccountStreamFrames.swift"))
        .arg(manifest().join("tests/scenes/Check.swift"))
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&run.stderr);
    assert!(run.status.success(), "{errors}");
    Command::new(program).status().unwrap().code()
}

/// Each fault, applied to `AccountScenes.swift`, and what the check must exit with.
const SEEDS: [(&str, &str, i32); 13] = [
    (
        "opened || app.openSessions.count(where: { $0.role == .windowApplication }) > 1",
        "true",
        2,
    ),
    ("!= scene || opened", "!= nil || true", 2),
    (
        "activity.userInfo = [Self.activity: name]",
        "activity.userInfo = [Self.activity: name, 1: place]",
        3,
    ),
    ("?.page?.place == place", "?.page == nil", 2),
    ("reuse && ", "", 6),
    (
        "$0.activationState == .background",
        "$0.activationState != nil",
        8,
    ),
    ("?? true", "?? false", 8),
    ("    asked = [:]\n", "", 9),
    (
        "app.connectedScenes.first { ($0.delegate as? AccountScene)?.page === page }",
        "page.window?.windowScene",
        10,
    ),
    ("        opened || app", "        app", 10),
    ("return isEmpty && asked.isEmpty", "return isEmpty", 11),
    ("          page.follow(place)\n", "", 13),
    ("    _ = place(window.asked)\n", "", 15),
];

#[test]
#[ignore = "compiles fourteen Swift programs with swiftc; the hourly unit runs it"]
fn the_scenes_of_an_account_open_close_and_leave_together() {
    let source = std::fs::read_to_string(manifest().join("swift/AccountScenes.swift")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(check(dir.path(), &source), Some(0));
    for (from, to, wrong) in SEEDS {
        assert_eq!(source.matches(from).count(), 1, "{from}");
        let exit = check(dir.path(), &source.replace(from, to));
        assert_eq!(exit, Some(wrong), "{from}");
    }
}
