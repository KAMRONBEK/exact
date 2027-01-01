use super::{host, VIEWPORT};
#[cfg(all(exact_native, exact_field_decorations))]
use super::{received, Engine, Snapshot, Text};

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
            decoration: |_, _, name| (name == "mention").then_some([1, 2, 3, 0, 0, 0]),
            ..exact_core_plan::COLUMNS
        });
        for (mode, text, shown, start, end) in [
            ("uppercase", "The quick", "THE QUICK", 4u32, 9u32),
            ("uppercase", "aß quick", "ASS QUICK", 4, 9),
            ("lowercase", "İ QUICK", "i\u{307} quick", 3, 8),
            ("capitalize", "ß quick", "SS Quick", 3, 8),
        ] {
            let at = text.encode_utf16().count() - 5;
            let label = format!(
                r##"decoration mention color="#d52052"
component App:
  view:
    text "{text}" text-transform="{mode}" decorations=TextDecorations(value="{text}", spans=[TextDecorationSpan(name="mention", start={at}, end={})])
"##,
                at + 5
            );
            let mut engine = open(&label, links).unwrap();
            engine.open("/").unwrap();
            let mut scene = Snapshot::default();
            received(&mut engine, &mut scene);
            let id = scene.roots()[0];
            assert_eq!(scene.row::<Text>(id).unwrap().1, shown);
            let bytes = [start, end, 1, 2, 3, 0, 0].map(u32::to_le_bytes).concat();
            assert_eq!(
                scene.row::<FieldDecorations>(id).unwrap().1,
                exact_scene::exgl::encode_base64(&bytes),
                "{mode} on {text}"
            );
        }
        let published = |value: &str, start: &str, original: &str| {
            let source = source
                .replace("value=\"@sam\"", &format!("value={original:?}"))
                .replace("🌊 @sam", value);
            let mut engine =
                open(&source.replace("start=1", &format!("start={start}")), links).unwrap();
            engine.open("/").unwrap();
            let mut scene = Snapshot::default();
            received(&mut engine, &mut scene);
            let field = scene.roots()[0];
            assert_eq!(scene.row::<Text>(field).map_or("", |(_, text)| text), value);
            scene
                .row::<FieldDecorations>(field)
                .map(|(_, wire)| wire.to_owned())
        };
        assert_eq!(published("Hi @sam", "3", "Ho @sam"), Some(String::new()));
        let published = |value: &str, start: &str| published(value, start, "@sam");
        let shorter = [0u32, 3, 1, 2, 3, 0, 0].map(u32::to_le_bytes).concat();
        assert_eq!(
            published("@sm", "0"),
            Some(exact_scene::exgl::encode_base64(&shorter))
        );
        let fresh = [0u32, 4, 1, 2, 3, 0, 0].map(u32::to_le_bytes).concat();
        assert_eq!(
            published("@sam", "0"),
            Some(exact_scene::exgl::encode_base64(&fresh))
        );
        assert_eq!(published("@lee", "0"), Some(String::new()));
        assert_eq!(published("", "1"), Some(String::new()));
        let bytes = [4u32, 7, 1, 2, 3, 0, 0].map(u32::to_le_bytes).concat();
        assert_eq!(
            published("🌊 @sam", "1"),
            Some(exact_scene::exgl::encode_base64(&bytes))
        );
        assert_eq!(published("🌊 @sam", "(0 / 0)"), None);
        assert_eq!(published("🌊 @sam", "(1 / 0)"), None);
    }
}
