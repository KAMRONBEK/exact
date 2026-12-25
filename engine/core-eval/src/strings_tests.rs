use super::*;

/// Expected values from `bun -e`: `s.indexOf(t)`, and `s.split(sep)`
/// with each piece `.toWellFormed()`.
#[test]
fn index_of_and_split_are_javascripts() {
    for (s, t, want) in [
        ("hello", "l", 2.0),
        ("hello", "", 0.0),
        ("", "", 0.0),
        ("hello", "z", -1.0),
        ("a😀b", "b", 3.0),
        ("😀😀", "😀", 0.0),
        ("é😀é", "é", 0.0),
        ("x😀é", "é", 3.0),
    ] {
        assert_eq!(index_of(s, t), want, "{s:?}.indexOf({t:?})");
    }
    for (s, sep, want) in [
        ("a,b,,c", ",", vec!["a", "b", "", "c"]),
        ("", ",", vec![""]),
        ("", "", vec![]),
        ("abc", "", vec!["a", "b", "c"]),
        ("a😀", "", vec!["a", "\u{FFFD}", "\u{FFFD}"]),
        ("aaa", "aa", vec!["", "a"]),
        (",a,", ",", vec!["", "a", ""]),
        ("a😀b😀", "😀", vec!["a", "b", ""]),
    ] {
        assert_eq!(split(s, sep), want, "{s:?}.split({sep:?})");
        assert_eq!(pieces(s, sep), want.len(), "{s:?}.split({sep:?}).length");
    }
}

/// Expected values from `bun -e`, `….toWellFormed()`.
#[test]
fn slice_is_javascripts_over_code_units() {
    let inf = f64::INFINITY;
    for (s, a, b, want) in [
        ("hello", 1.0, 3.0, "el"),
        ("hello", -3.0, inf, "llo"),
        ("hello", 1.9, -1.2, "ell"),
        ("hello", f64::NAN, 2.0, "he"),
        ("hello", -inf, inf, "hello"),
        ("hello", inf, 2.0, ""),
        ("hello", 3.0, 1.0, ""),
        ("a😀b", 1.0, 2.0, "\u{FFFD}"),
        ("a😀b", 2.0, 4.0, "\u{FFFD}b"),
        ("a😀b", 0.0, -1.0, "a😀"),
        ("ab", -0.0, 1.0, "a"),
        ("calc", 0.0, -1.0, "cal"),
        ("", 0.0, inf, ""),
    ] {
        assert_eq!(slice(s, a, b), want, "{s:?}.slice({a}, {b})");
    }
}

#[test]
fn transfer_html_checks_the_escaped_utf8_length() {
    assert_eq!(escape_html("峰", 3), Ok(None));
    assert_eq!(escape_html("峰", 2), Err(TooLong));
    assert_eq!(escape_html("峰&😀", 12), Ok(Some("峰&amp;😀".into())));
    assert_eq!(escape_html("峰&😀", 11), Err(TooLong));
    assert_eq!(escape_html("峰&😀", 7), Err(TooLong));
    assert_eq!(escape_html("&&", 9), Err(TooLong));
}

#[test]
fn replace_all_is_javascripts_with_get_substitution() {
    for (s, find, with, want) in [
        ("aXbXc", "X", "-", "a-b-c"),
        ("aaa", "aa", "b", "ba"),
        ("abc", "", "-", "-a-b-c-"),
        ("😀", "", "", "😀"),
        ("😀", "", "-", "-\u{FFFD}-\u{FFFD}-"),
        ("😀😀", "", "", "😀😀"),
        (
            "abc",
            "b",
            "[$&|$`|$'|$$|$1|$<n>|$]",
            "a[b|a|c|$|$1|$<n>|$]c",
        ),
        ("abc", "", "$`", "aababcabc"),
        ("x.y", ".", "$$", "x$y"),
        ("-5", "-", "", "5"),
        ("abc", "d", "x", "abc"),
        ("", "", " ", " "),
    ] {
        assert_eq!(
            replace_all(s, find, with, usize::MAX).as_deref(),
            Ok(want),
            "{s:?}.replaceAll({find:?}, {with:?})"
        );
    }
}

/// The bound is the normalized result's UTF-8 length, exactly: a pair
/// an empty pattern split and rejoined counts 4, a lone half 3.
#[test]
fn replace_all_counts_split_pairs_at_the_byte_boundary() {
    assert_eq!(replace_all("😀😀", "", "", 8).as_deref(), Ok("😀😀"));
    assert_eq!(replace_all("😀😀", "", "", 7), Err(TooLong));
    // A result that ends on a completed pair past the limit (the JS
    // target's budget.js holds the same).
    assert_eq!(replace_all("xxx", "x", "😀", 8), Err(TooLong));
    assert_eq!(replace_all("xx", "x", "😀", 8).as_deref(), Ok("😀😀"));
    let many = "😀".repeat(100);
    assert_eq!(
        replace_all(&many, "", "", 400).as_deref(),
        Ok(many.as_str())
    );
    assert_eq!(replace_all(&many, "", "", 399), Err(TooLong));
    // Each half alone, then a hyphen: 3 + 1 per half, 1 more at the start.
    assert_eq!(replace_all("😀", "", "-", 9).map(|s| s.len()), Ok(9));
    assert_eq!(replace_all("😀", "", "-", 8), Err(TooLong));
    // The halves `` $` `` carries across pieces: h, h, l, h, l is a lone
    // half and two pairs, 3 + 4 + 4.
    assert_eq!(
        replace_all("😀", "", "$`", 11).as_deref(),
        Ok("\u{FFFD}😀😀")
    );
    assert_eq!(replace_all("😀", "", "$`", 10), Err(TooLong));
    // A slice's half cut at the end is settled there, 3 bytes.
    assert_eq!(slice("😀", 0.0, 1.0).len(), 3);
}

/// `` $` `` doubles the string at every boundary: the result is
/// quadratic, and the bound stops it before it is built.
#[test]
fn a_quadratic_substitution_traps_at_the_bound() {
    let s = "x".repeat(10_000);
    assert_eq!(replace_all(&s, "", "$`$'", 1 << 20), Err(TooLong));
}

/// Order across U+E000 and U+10000, where code-point order differs.
#[test]
fn order_is_code_unit_order() {
    assert_eq!(order("09:30", "10:00"), Ordering::Less);
    assert_eq!(order("\u{E000}", "\u{10000}"), Ordering::Greater);
    assert!("\u{E000}" < "\u{10000}", "Rust's own order differs");
    assert_eq!(order("a", "ab"), Ordering::Less);
    assert_eq!(order("b", "ab"), Ordering::Greater);
    assert_eq!(order("", "a"), Ordering::Less);
    assert_eq!(order("é", "é"), Ordering::Equal);
}

#[test]
fn scalar_limit_preserves_spelling_and_utf16_operations() {
    let edge = format!("{}𠮷", "a".repeat(499));
    let source = format!(
        r#"
fn fits(text: string) -> bool = Array.from(text).length <= 500
assert Array.from("").length === 0
assert Array.from("𠮷").length === 1
assert Array.from("か\u3099").length === 2
assert Array.from("が").length === 1
assert fits("{edge}") === true
assert fits("{edge}x") === false
assert "{edge}".length === 501
assert "𠮷".split("").length === 2
component App:
  view:
    text "ok"
"#
    );
    assert!(contract::compile(&source).unwrap().scalar_counts.is_empty());
}

#[test]
fn only_an_unshadowed_array_from_string_length_counts_scalars() {
    for expr in [
        "Array.from(s)",
        "Array.from(s).join(\"\")",
        "Array.from().length",
        "Array.from(s, x => x).length",
        "Array.from([s]).length",
        "Array.from(1).length",
        "Array.from(s).length()",
        "s.from(s).length",
    ] {
        let source =
            format!("component App:\n  state s = \"abc\"\n  view:\n    text ({expr}).toString()\n");
        assert!(contract::compile(&source).is_err(), "{expr}");
    }
    let shadowed = r#"component App:
  state Array = "abc"
  view:
    text Array.from(Array).length.toString()
"#;
    let param = "fn size(Array: string) -> number = Array.from(Array).length\n";
    assert!(contract::compile(&format!(
        "{param}component App:\n  view:\n    text size(\"abc\").toString()\n"
    ))
    .is_err());
    assert!(contract::compile(shadowed).is_err());
    contract::compile(&shadowed.replace("Array.from(Array)", "Array")).unwrap();
}

/// A code unit or a scalar cut from the first eight texts would split a character.
#[test]
fn first_graphemes_keeps_characters_whole_and_their_spelling() {
    let mut source = String::new();
    for (text, count, want) in [
        ("がく", 1.0, "が"),
        ("か\u{3099}く", 1.0, "か\u{3099}"),
        ("👩‍💻A", 1.0, "👩‍💻"),
        ("🇯🇵🇫🇷", 1.0, "🇯🇵"),
        ("👨‍👩‍👧‍👦!", 1.0, "👨‍👩‍👧‍👦"),
        (
            "\u{1112}\u{1161}\u{11ab}글",
            1.0,
            "\u{1112}\u{1161}\u{11ab}",
        ),
        ("\r\na", 1.0, "\r\n"),
        ("क्षि!", 1.0, "क्षि"),
        ("", 1.0, ""),
        ("abc", 0.0, ""),
        ("abc", -1.0, ""),
        ("abc", 2.0, "ab"),
        ("abc", 9.0, "abc"),
    ] {
        assert_eq!(exact_stdlib::text::first_graphemes(text, count), want);
        let [text, want] = [text, want].map(|s| s.replace('\r', "\\u000d").replace('\n', "\\n"));
        source.push_str(&format!(
            "assert firstGraphemes(\"{text}\", {count}) === \"{want}\"\n"
        ));
    }
    source.push_str("component App:\n  view:\n    text \"ok\"\n");
    contract::compile(&source).unwrap();
    for (count, want) in [
        (1.9, "a"),
        (-0.5, ""),
        (f64::NAN, ""),
        (f64::INFINITY, "abc"),
    ] {
        assert_eq!(exact_stdlib::text::first_graphemes("abc", count), want);
    }
}
