use super::{host, received, Engine, Snapshot, Text, VIEWPORT};

#[test]
fn field_decorations_need_a_reader_in_the_running_session() {
    use exact_core_plan::{native_tables::NativeTables, StyleColumn};
    let source = r##"decoration mention color="#d52052"
component App:
  state note = "🌊 @sam"
  action edit(value: string):
    note = value
  view:
    textarea aria-label="Note" value=note input=edit decorations=TextDecorations(value="@sam", spans=[TextDecorationSpan(name="mention", start=1, end=99)])
"##;
    let mut links = exact_core_link::dynamic(StyleColumn::Ios);
    links.native = Some(&NativeTables::UIKIT_TEST);
    let open = |src: &str, links| {
        let mut inputs = host(VIEWPORT);
        inputs.column = StyleColumn::Ios;
        exact_core_engine::CoreEngine::selected(contract::compile(src).unwrap(), 1, inputs, links)
    };
    #[cfg(not(all(exact_native, exact_field_decorations)))]
    for src in [source.to_owned(), source.replace(" input=edit", "")] {
        let error = open(&src, links).err().expect("missing field reader");
        assert!(error.contains("prop.decorations"), "{error}");
    }
    #[cfg(all(exact_native, exact_field_decorations))]
    {
        use exact_scene::FieldDecorations;
        links.columns = Some(&exact_core_plan::ColumnLink {
            decoration: |_, name| (name == "mention").then_some([1, 2, 3, 0, 0]),
            ..exact_core_plan::COLUMNS
        });
        let published = |start: &str| {
            let mut engine =
                open(&source.replace("start=1", &format!("start={start}")), links).unwrap();
            engine.open("/").unwrap();
            let mut scene = Snapshot::default();
            received(&mut engine, &mut scene);
            let field = scene.roots()[0];
            assert_eq!(scene.row::<Text>(field).unwrap().1, "🌊 @sam");
            scene
                .row::<FieldDecorations>(field)
                .map(|(_, wire)| wire.to_owned())
        };
        let bytes = [4u32, 7, 1, 2, 3, 0, 0].map(u32::to_le_bytes).concat();
        assert_eq!(
            published("1"),
            Some(exact_scene::exgl::encode_base64(&bytes))
        );
        assert_eq!(published("(0 / 0)"), None);
        assert_eq!(published("(1 / 0)"), None);
    }
}
