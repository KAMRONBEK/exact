use super::{build, engine_texts, open_engine, Answered, Engine, Question, SCALARS};
use serde_json::{json, Value};

#[test]
fn literal_scalar_counts_need_no_browser_helper() {
    let literal = SCALARS.replace("Array.from(draft)", "Array.from(\"𠮷\")");
    let plan = contract::compile(&literal).unwrap();
    let plan = crate::plan::Plan::new(&plan);
    let code = plan.derives[0].body;
    let page = crate::expr::expr(&plan, code).unwrap();
    let standalone = crate::lowering::lower(&plan, code).unwrap().value.js();
    assert_eq!([page, standalone], ["1", "1"]);
    let live = literal.replace("Array.from", "draft.length + Array.from");
    assert!(!build(&live).unwrap().contains("$scalars"));
}

pub(super) fn cases() -> Value {
    use exact_engine_api::{Event, Verdict};
    let mut engine = open_engine(SCALARS);
    let [input, save] = ["draft", "save"].map(|id| {
        let q = Question::Find { test_id: id.into() };
        let Ok(Answered::Node(Some(node))) = engine.sync(q) else {
            panic!("{id}")
        };
        node
    });
    let edge = format!("{}𠮷", "a".repeat(499));
    let ids = ["count", "units", "saved"].map(String::from);
    let edits = ["𠮷", "か\u{3099}", "が", &edge, &format!("{edge}x"), ""].map(|draft| {
        assert_eq!(
            engine.post(Event::Text {
                node: input,
                text: draft.into()
            }),
            Verdict::Queued
        );
        let q = Question::Disabled {
            test_id: "save".into(),
        };
        let Ok(Answered::Disabled(Some(disabled))) = engine.sync(q) else {
            panic!("Save")
        };
        if !disabled {
            assert_eq!(engine.post(Event::Press { node: save }), Verdict::Queued);
        }
        let shown = engine_texts(&mut engine, &ids);
        json!([
            draft,
            [shown["count"], shown["units"], disabled, shown["saved"]]
        ])
    });
    json!({"html": build(SCALARS).unwrap(), "edits": edits})
}
