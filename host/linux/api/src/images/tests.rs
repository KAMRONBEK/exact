use super::*;

#[test]
fn record_icons_use_the_runtime_key_without_granting_an_origin() {
    let root = tempfile::tempdir().unwrap();
    let entry = root.path().join("app.contract");
    fs::write(
        root.path().join("app.forma"),
        "forma editor\nicons\n  icon.gestures = icon(sf \"hand.tap\", role \"pencil\")\n",
    )
    .unwrap();
    let fixed = r#"type Entry = { icon: string }
component App:
  derive entries = [Entry(icon="symbol:icon.gestures")]
  view:
    column:
      for entry in entries key=entry.icon:
        image entry.icon
"#;
    let mutable = fixed.replace("derive entries", "state entries: Entry[]");
    let compile = |source: &str| {
        fs::write(&entry, source).unwrap();
        contract::compile_path(&entry).unwrap()
    };
    let dynamic = compile(&mutable);
    assert!(describe(root.path(), &dynamic, false)
        .err()
        .unwrap()
        .contains("declared data origin"));
    let with_count = mutable.replace(
        "  view:",
        "  resource count = fetch() as shape number\n  view:",
    );
    let origin =
        format!("source fetch() -> number:\n  url \"https://example.org/count\"\n{with_count}");
    for source in [origin.as_str(), fixed] {
        let plan = compile(source);
        let app = describe(root.path(), &plan, false).unwrap();
        let (mut loaded, plan) = decode(&encode(&app, &plan).unwrap()).unwrap();
        let key = exact_core_plan::icons::resolve_source(&plan, "symbol:icon.gestures").unwrap();
        assert_eq!(
            loaded.images.files.remove(&key),
            Some(artwork::glyph("pencil").unwrap())
        );
        assert!(decode(&encode(&loaded, &plan).unwrap()).is_err());
    }
}
