//! Catalog entries that choose a text (LLP 1060 §3): what the compiler refuses, and by which name.

const EN: &str = ".input {$count :number} .match $count one {{1 card due}} * {{{count} cards due}}";

/// A new folder with an empty `strings` folder.
fn app_dir() -> std::path::PathBuf {
    static APPS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = APPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("exact-plurals-{}-{n}", std::process::id()));
    std::fs::create_dir_all(dir.join("strings")).unwrap();
    dir
}

/// Compile `text t(<call>)` with these messages for the key `due`.
fn compile(tables: &[(&str, &str)], call: &str) -> Result<exact_plan::Plan, String> {
    let dir = app_dir();
    for (tag, message) in tables {
        let table = serde_json::json!({"due": message, "plain": "Plain"}).to_string();
        std::fs::write(dir.join(format!("strings/{tag}.json")), table).unwrap();
    }
    let app = dir.join("app.contract");
    let source = format!(
        "component App:\n  state who = \"Ada\"\n  state due = 2\n  view:\n    text t({call})\n"
    );
    std::fs::write(&app, source).unwrap();
    let plan = contract::compile_path(&app).map_err(|error| error.to_string());
    std::fs::remove_dir_all(&dir).unwrap();
    plan
}

#[test]
fn a_plural_message_that_cannot_work_is_refused_where_it_is_written() {
    let due = r#""due", count=due"#;
    let plural = |arms: &str| format!(".input {{$count :number}} .match $count {arms}");
    for (ja, call, id, says) in [
        (
            plural("one {{1}}"),
            due,
            "strings-message",
            "\"due\": `.match` needs an arm `* {{…}}`",
        ),
        (
            plural("single {{1}} * {{2}}"),
            due,
            "strings-message",
            "`single` is not a plural category",
        ),
        (
            ".input {$n :number} .match $n * {{1}}".into(),
            due,
            "strings-placeholder",
            "\"due\" chooses its text by `$n`, and en.json by `$count`",
        ),
        (
            plural("one {{{total}}} * {{{total}}}"),
            due,
            "strings-placeholder",
            "has `{total}`, which its en.json",
        ),
        (
            plural("* {{1}}"),
            r#""due""#,
            "type-strings-placeholder",
            "\"due\" has `{count}`",
        ),
        (
            plural("* {{1}}"),
            r#""due", count="2""#,
            "type-strings-argument",
            "strings/en.json chooses \"due\" by the number `count`: give it a number",
        ),
        (
            ".match $count one {{1}} * {{2}}".into(),
            due,
            "type-strings-argument",
            "begin the message with `.input {$count :number}`",
        ),
    ] {
        let error = compile(&[("en", EN), ("ja", &ja)], call).unwrap_err();
        assert!(
            error.matches(&format!("[{id}]")).count() == 1 && error.contains(says),
            "{ja}: {error}"
        );
    }
}

#[test]
fn a_key_that_names_an_arm_is_refused() {
    let dir = app_dir();
    let table = serde_json::json!({"due": EN, "due\u{1f}one": "x"}).to_string();
    std::fs::write(dir.join("strings/en.json"), table).unwrap();
    std::fs::write(
        dir.join("app.contract"),
        "component App:\n  view:\n    text t(\"due\", count=1)\n",
    )
    .unwrap();
    let error = contract::compile_path(&dir.join("app.contract")).unwrap_err();
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(
        error.to_string().contains("[strings-table] rename"),
        "{error}"
    );
}

#[test]
fn arguments_run_in_source_order() {
    let text = ".input {$count :number} .match $count one {{{who}: 1}} * {{{who}: {count}}}";
    let plan = compile(&[("en", text)], r#""due", who=who, count=due"#).unwrap();
    let code = plan.code_bytes();
    let slots: Vec<_> = exact_plan::bytecode::instructions(&code)
        .flatten()
        .filter(|instruction| instruction.op == exact_plan::Opcode::LoadSlot)
        .map(|instruction| instruction.args[0])
        .collect();
    assert_eq!(slots[..2], [0, 1], "{slots:?}");
}

#[test]
fn a_translation_can_choose_where_the_base_has_one_text() {
    let choose = |tag| (tag, EN);
    let plain = ("ja", "{count}枚");
    for tables in [
        vec![choose("en"), plain],
        vec![("en", "{count} due"), choose("de"), plain],
    ] {
        let plan = compile(&tables, r#""due", count=due"#).unwrap();
        let keys = |tag: &str| {
            let row = plan
                .locales
                .iter()
                .find(|row| plan.str(row.name) == tag)
                .unwrap();
            let texts = &plan.texts[row.texts.start as usize..][..row.texts.len as usize];
            texts
                .iter()
                .map(|text| plan.str(text.key))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            keys(tables.iter().find(|table| table.1 == EN).unwrap().0),
            ["due", "due\u{1f}one"]
        );
        // Japanese has no singular, so its table has one text and the calls keep one key for it.
        assert_eq!(keys("ja"), ["due"]);
    }
    let plan = compile(&[("ja", EN), ("en", "{count} due")], r#""due", count=due"#).unwrap();
    assert!(plan.texts.iter().all(|text| plan.str(text.key) == "due"));
}

#[test]
fn a_catalog_without_a_choice_keeps_its_plan() {
    let call = r#""due", count=due"#;
    let plan = compile(&[("en", "{count} due"), ("de", "{count} fällig")], call).unwrap();
    let code: Vec<_> = exact_plan::bytecode::instructions(&plan.code_bytes())
        .flatten()
        .map(|instruction| instruction.op)
        .collect();
    assert!(!code.contains(&exact_plan::Opcode::BindLocal), "{code:?}");
}
