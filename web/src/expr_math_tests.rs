use super::{build, engine};

pub(super) fn source() -> String {
    let mut source = super::row_fixture();
    for (_, of, e) in super::lowered(true) {
        source.push_str(&format!(
            "        text {e} testId=`{}-${{r.id}}`\n",
            of.name()
        ));
    }
    source
}

fn ids() -> Vec<String> {
    let mut ids = Vec::new();
    for row in super::rows().as_array().unwrap() {
        for (_, of, _) in super::lowered(true) {
            ids.push(format!("{}-{}", of.name(), row["id"].as_str().unwrap()));
        }
    }
    ids
}

pub(super) fn cases() -> serde_json::Value {
    let source = source();
    let ids = ids();
    serde_json::json!({"html": build(&source).unwrap(), "ids": ids, "engine": engine(&source, &ids)})
}

#[test]
fn math_rows_match_the_runner() {
    let source = source();
    let ids = ids();
    let html = build(&source).unwrap();
    assert!(super::unused(&html).is_empty());
    let shown = super::pages(&[html], &ids).remove(0);
    assert_eq!(shown, engine(&source, &ids));
}
