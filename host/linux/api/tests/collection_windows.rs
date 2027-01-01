//! A presenter without the `collection-windows` feature refuses an app that needs it.
#![cfg(not(feature = "collection-windows"))]

#[test]
fn seeded_a_presenter_without_shared_windows_names_the_feature() {
    let root = tempfile::tempdir().unwrap();
    let manifest = r#"{"app":{"id":"org.example.notes","name":"Notes"}}"#;
    std::fs::write(root.path().join("app.json"), manifest).unwrap();
    let file = root.path().join("app.contract");
    let check = |action: &str, link: &str| {
        let source = format!(
            r#"routes nav:
  home "/"
type Note = {{ id: string }}
collection notes: Note key id origin:
  order (id)
component App:
  state asked = false
  action another:
    {action}
  view:
    column:
      button "Open" press=another{link}
      list virtualized=true height=200 estimated-item-height=48:
        for n in notes:
          row height=48:
            text n.id
"#
        );
        std::fs::write(&file, source).unwrap();
        let compiled = contract::compile_path_collection_mapped(&file).unwrap();
        exact_linux_api::origin::describe(root.path(), compiled.envelope, false)
            .map(drop)
            .map_err(|e| e.to_string())
    };
    check("asked = true", "").unwrap();
    assert_eq!(
        check("openWindow(path(\"home\"))", "").unwrap_err(),
        exact_linux_api::COLLECTION_WINDOWS_REPAIR
    );
    assert_eq!(
        check(
            "asked = true",
            "\n      link \"Notes\" href=\"/\" window=\"new\""
        )
        .unwrap_err(),
        exact_linux_api::COLLECTION_WINDOWS_REPAIR
    );
}
