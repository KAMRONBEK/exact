use super::{build, engine_texts, open_engine, Answered, Engine, Question};
use serde_json::{json, Value};

pub(super) const HINT: &str = include_str!("../../../apps/web-fixture/expr/graphemes.contract");

#[test]
fn a_literal_prefix_needs_no_browser_helper() {
    let page = |hint: &str| build(&HINT.replace("firstGraphemes(word, shown)", hint)).unwrap();
    assert!(!page(r#"word + firstGraphemes("👩‍💻A", 1)"#).contains("$graphemes"));
    assert!(page("firstGraphemes(word, shown)").contains("$graphemes"));
}

/// The engine's prefixes after each edit, for the page to show after the same edit.
/// Beside the hint they take a fraction, a count of 0 or less and no number at all.
pub(super) fn cases() -> Value {
    use exact_engine_api::{Event, Verdict};
    let ids = ["hint", "fraction", "none"].map(String::from);
    let source = HINT.replace(
        "      button",
        "      text firstGraphemes(word, (shown - 2) * 1.9) testId=\"fraction\"\n      \
         text firstGraphemes(word, (shown - 1) / (shown - 1) * -1) testId=\"none\"\n      button",
    );
    let mut engine = open_engine(&source);
    let [input, more] = ["word", "more"].map(|id| {
        let q = Question::Find { test_id: id.into() };
        let Ok(Answered::Node(Some(node))) = engine.sync(q) else {
            panic!("{id}")
        };
        node
    });
    let words = [
        "がく",
        "か\u{3099}く",
        "👩‍💻A",
        "",
        "🇯🇵🇫🇷🇮",
        "👨‍👩‍👧‍👦👍🏽",
        "\u{1112}\u{1161}\u{11ab}글",
        "क्षि\u{200d}क",
        "e\u{301}\u{302}x",
        "plain",
    ];
    let mut turns = Vec::new();
    for _ in 1..=3 {
        let hints = words.map(|word| {
            let text = Event::Text {
                node: input,
                text: word.into(),
            };
            assert_eq!(engine.post(text), Verdict::Queued);
            json!([word, engine_texts(&mut engine, &ids)])
        });
        turns.push(json!(hints));
        assert_eq!(engine.post(Event::Press { node: more }), Verdict::Queued);
    }
    json!({"html": build(&source).unwrap(), "ids": ids, "turns": turns})
}
