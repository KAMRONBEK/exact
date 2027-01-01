use super::*;

#[test]
fn generated_grammars_cover_every_live_compiler_tag_and_command() {
    let tm = generate_textmate_grammar();
    assert_eq!(tm["scopeName"], "source.contract");
    let tag_rx = tm["repository"]["tag"]["match"].as_str().unwrap();
    let cmd_rx = tm["repository"]["command"]["match"].as_str().unwrap();
    let ts = generate_treesitter_highlights();

    for (tag, _) in vocab::tags() {
        assert!(
            tag_rx.contains(&regex_escape(tag)),
            "TextMate missing tag {tag}"
        );
        assert!(
            ts.contains(&format!("\"{tag}\"")),
            "Tree-sitter missing tag {tag}"
        );
    }
    for &cmd in HOST_COMMANDS {
        assert!(
            cmd_rx.contains(&regex_escape(cmd)),
            "TextMate missing command {cmd}"
        );
        assert!(
            ts.contains(&format!("\"{cmd}\"")),
            "Tree-sitter missing command {cmd}"
        );
    }
    assert_eq!(tm, generate_textmate_grammar());
    assert_eq!(ts, generate_treesitter_highlights());
}

#[test]
fn llp1223_single_table_editor_grammar() {
    assert!(!KEYWORDS.contains(&"null"));
    assert!(!KEYWORDS.contains(&"out"));
    assert!(!KEYWORDS.contains(&"shape"));
    assert!(!KEYWORDS.contains(&"and"));
    assert!(!KEYWORDS.contains(&"or"));
    assert!(!KEYWORDS.contains(&"not"));
    for kw in [
        "api", "app", "assert", "chrome", "do", "elif", "empty", "event", "expect", "fn",
        "fragment", "from", "inject", "is", "let", "members", "none", "preview", "provide",
        "query", "slot", "some", "type", "use", "uses", "where", "with",
    ] {
        assert!(KEYWORDS.contains(&kw), "missing Slate v1 keyword `{kw}`");
    }
    let tm = generate_textmate_grammar();
    let tag_rx = tm["repository"]["tag"]["match"].as_str().unwrap();
    let attr_rx = tm["repository"]["attribute"]["match"].as_str().unwrap();
    let num_rx = tm["repository"]["number"]["match"].as_str().unwrap();
    let op_rx = tm["repository"]["operator"]["match"].as_str().unwrap();
    assert!(tag_rx.contains("\\(|\\{"));
    assert!(attr_rx.contains("[\\s(,]") && attr_rx.contains("(?==(?!=))"));
    assert!(num_rx.contains("|%|") && num_rx.contains("dvh") && num_rx.contains("vh"));
    for op in ["===", "\\?\\?", "\\?\\.", "::"] {
        assert!(op_rx.contains(op), "operator pattern missing `{op}`");
    }
    assert_eq!(tm["repository"]["slashdash"]["match"], "/-");
    let ts = generate_treesitter_grammar();
    for needle in [
        "slashdash",
        "directive",
        "pseudo",
        "interpolation",
        "\"???\"".replace("???", "??").as_str(),
        "\"?.\"",
        "\"===\"",
    ] {
        assert!(ts.contains(needle), "Tree-sitter missing `{needle}`");
    }
    let words = generate_treesitter_highlights();
    assert!(words.contains("\"api\"") && words.contains("\"preview\""));
    assert!(!words.contains("\"null\"") && !words.contains("\"out\""));
}

#[test]
fn seeded_missing_compiler_tag_is_detected() {
    let tm = generate_textmate_grammar();
    let tag_rx = tm["repository"]["tag"]["match"].as_str().unwrap();
    assert!(!tag_rx.contains("nonexistent-seeded-tag"));
}
