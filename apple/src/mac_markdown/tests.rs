use super::*;
use serde_json::json;

#[test]
fn formatting_menu_and_edit_share_utf16_ranges() {
    let run_ranges = |text: &str, ranges: &[u32], action: &str| -> serde_json::Value {
        let action = CString::new(action).unwrap();
        unsafe {
            let result = exact_mac_markdown(
                text.as_ptr().cast(),
                text.len(),
                ranges.as_ptr(),
                ranges.len() / 2,
                action.as_ptr(),
                c"".as_ptr(),
            );
            assert!(!result.is_null());
            serde_json::from_slice(CString::from_raw(result).as_bytes()).unwrap()
        }
    };
    let run = |text: &str, start, end, action: &str| run_ranges(text, &[start, end], action);
    let selected = run("A **🌊** B", 4, 6, "newline");
    assert_eq!(selected["replacements"], json!([[2, 8, "\n"]]));
    assert_eq!(selected["selections"], json!([[3, 3]]));
    let collapsed = run("A **🌊** B", 6, 6, "newline");
    assert_eq!(collapsed["replacements"], json!([[8, 8, "\n"]]));
    assert_eq!(collapsed["selections"], json!([[9, 9]]));
    assert_eq!(run("🎵 note", 3, 7, "selection")["formats"], "");
    let edit = run("🎵 note", 3, 7, "bold");
    assert_eq!(edit["selections"], json!([[5, 9]]));
    assert_eq!(edit["replacements"], json!([[3, 3, "**"], [7, 7, "**"]]));
    assert_eq!(run("🎵 **note**", 5, 9, "selection")["formats"], "bold");
    let code = run("```\nnote\n```", 4, 8, "selection");
    let blocked = code["unavailable"].as_str().unwrap();
    assert!(blocked.split_whitespace().any(|f| f == "bold"));

    // The surrogate pair moves both ranges.
    let words = "🎵 one two three";
    let split = run_ranges(words, &[3, 6, 11, 16], "bold");
    assert_eq!(
        split["replacements"],
        json!([[3, 3, "**"], [6, 6, "**"], [11, 11, "**"], [16, 16, "**"]])
    );
    assert_eq!(split["selections"], json!([[5, 8], [17, 22]]));
    let facts = run_ranges(words, &[3, 6, 11, 16], "selection");
    let blocked = facts["unavailable"].as_str().unwrap();
    assert!(blocked.split_whitespace().any(|f| f == "link"));
    assert!(!blocked.split_whitespace().any(|f| f == "bold"));
    // A code block elsewhere is not what refuses the command.
    for text in [words, "🎵 one two three\n```\ncode\n```"] {
        let refused = run_ranges(text, &[3, 6, 11, 16], "link");
        assert_eq!(refused["error"], "command needs a single selection");
    }
    // Two spaces have no format, and still are two ranges.
    let spaces = run_ranges(words, &[6, 7, 10, 11], "selection");
    assert_eq!(spaces["unavailable"], facts["unavailable"]);
}

#[test]
fn a_block_move_carries_its_announcement_with_and_without_an_edit() {
    let run = |target| -> serde_json::Value {
        let text = "🌊\n\ntwo";
        unsafe {
            let json = exact_mac_block_move(text.as_ptr().cast(), text.len(), 5, 5, target);
            serde_json::from_slice(CString::from_raw(json).as_bytes()).unwrap()
        }
    };
    let moved = json!({
        "announcement": "Moved above 🌊",
        "replacements": [[0, 7, "two\n\n🌊"]],
        "selections": [[1, 1]],
    });
    assert_eq!(run(0), moved);
    assert_eq!(run(2), moved);
    assert_eq!(run(1), json!({"announcement": "Block is already last"}));
}
