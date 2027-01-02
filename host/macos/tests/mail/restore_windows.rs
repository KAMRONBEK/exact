use super::*;

#[test]
#[ignore = "reopens unnamed AppKit windows in a second process"]
fn unnamed_windows() {
    let mut failures = Vec::new();
    for worker in [true, false] {
        let contract = include_str!("restore.contract").replace("oversized", &"x".repeat(16385));
        let home = exercise_list_fixture(
            worker,
            "Restore",
            &contract,
            include_str!("RestoreWindow.swift"),
        );
        for (option, expected) in [
            ("--missing", ""),
            ("--secondaries", ""),
            ("--late", ""),
            ("--finder", ""),
            ("--early-link", ""),
            ("--null", ""),
            ("--empty", ""),
            ("--cancel", ""),
            ("--bad", "missing window record boundary"),
            ("--refused", "invalid window state or stale schema"),
            ("--full", "worker queue is full"),
            (
                "--large",
                "omitted the window state because it exceeds 16 KiB",
            ),
            ("--link", ""),
            ("", ""),
        ] {
            if matches!(option, "--full" | "--empty" | "--null" | "--cancel") && !worker {
                continue;
            }
            let run = launch_window(home.path(), "ListRestore", ["--decode", option]);
            let log = String::from_utf8_lossy(&run.stderr);
            if !run.status.success()
                || !log.contains(expected)
                || (option == "--empty" && log.contains("could not save"))
            {
                failures.push(format!("worker={worker} {option} {} {log}", run.status));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
#[ignore = "shares local Notes across AppKit windows and restores them in another process"]
fn local_notes_windows() {
    let notes = include_str!("../../../../apps/notes/fixtures/local/app.contract");
    let source = notes
        .replace(
            "component Notebook:",
            r#"type Page = { name: string }
routes nav:
  library "/"
  note "/note"
component Notebook:
  resource page = exactPage() as shape Page
  state collapsed = false restore
  state libraryName = "Notes" persist
  action showNote:
    openWindow(path("note"), reuse=true)
  action another:
    openWindow(path("note"), reuse=false)
  action collapse:
    collapsed = true
    libraryName = "Books""#,
        )
        .replace(r#"state opened = """#, r#"state opened = "" restore"#)
        .replace(
            "    column gap=8:",
            r#"    column gap=8:
      link "New" href="/" target="_blank" testId="new"
      text `Page=${page.name}` testId="page-name"
      button "Another" press=another testId="another"
      button "Show note" press=showNote testId="show"
      button "Collapse" press=collapse testId="collapse"
      button "A" press=typeDraft("A") testId="a"
      button "B" press=typeDraft("B") testId="b"
      button "Edit A" press=typeTitle("AA") testId="edit-a"
      button "Edit B" press=typeTitle("BB") testId="edit-b"
      text libraryName testId=`library-${libraryName}`
      text `Selected ${opened} ${collapsed ? "closed" : "open"}` testId="value""#,
        );
    let home = exercise_list_fixture(
        false,
        "Notebook",
        &source,
        include_str!("NotebookWindow.swift"),
    );
    for option in ["", "--early", "--retry"] {
        run_window(&home, "ListNotebook", ["--decode", option]);
    }
}
