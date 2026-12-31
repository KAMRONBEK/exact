use super::*;

/// Each block on a line: its kind, where it stands, its marker and its text.
fn outline(source: &str) -> Vec<String> {
    let doc = parse(source);
    let words = |from: usize, to: usize| -> String {
        doc.spans[from..to].iter().map(|s| &*s.text).collect()
    };
    let rows = doc.blocks.iter().map(|b| {
        let text = match b.kind {
            "row" => doc.cells[b.from..b.to]
                .iter()
                .map(|c| words(c.from, c.to))
                .collect::<Vec<_>>()
                .join("|"),
            "image" => format!("{} ({})", b.source, b.alt),
            _ => words(b.from, b.to),
        };
        let place = format!("{}{}", ">".repeat(b.quote), " ".repeat(b.indent));
        let parts = [&place, b.kind, b.task, &b.marker, &text];
        let parts = parts.iter().filter(|p| !p.is_empty());
        parts.map(|p| p.to_string()).collect::<Vec<_>>().join("·")
    });
    rows.collect()
}

#[test]
fn a_list_becomes_rows_that_know_their_place() {
    assert_eq!(
        outline("3. one\n   - deep\n\n   more\n4. two\n\n- [x] did\n- [ ] do\n-\n"),
        [
            " ·text·3.·one",
            "  ·text·◦·deep",
            " ·text·more",
            " ·text·4.·two",
            " ·text·done·•·did",
            " ·text·open·•·do",
            " ·text·•",
        ]
    );
}

#[test]
fn quotes_alerts_and_code_keep_their_blocks() {
    assert_eq!(
        outline("> a\n>\n> > b\n\n> [!WARNING]\n> hot\n\n```rs x\nfn a\n\n b\n```\n\n***\n"),
        [
            ">·text·a",
            ">>·text·b",
            ">·text·Warning",
            ">·text·hot",
            "code·fn a\n\n b",
            "rule"
        ]
    );
    let doc = parse("> [!WARNING]\n> hot\n\n```rs x\nfn a\n```");
    assert_eq!(doc.blocks[1].callout, "warning");
    assert_eq!((doc.blocks[1].gap, doc.blocks[1].inner), (0.0, 0.25));
    assert_eq!(doc.blocks[2].language, "rs");
    assert_eq!(doc.spans[doc.blocks[2].from].tone, "keyword");
}

#[test]
fn code_knows_the_columns_of_its_longest_line() {
    let longest = |code: &str| parse(&format!("```\n{code}\n```")).blocks[0].longest;
    assert_eq!(longest("ab\nabcd\n"), 4);
    assert_eq!(longest("\tab"), 10);
    assert_eq!(longest("漢字"), 4);
}

#[test]
fn a_new_list_or_quote_stands_apart_from_the_last() {
    let spaces = |source: &str| -> Vec<_> {
        let doc = parse(source);
        doc.blocks.iter().map(|b| (b.gap, b.inner)).collect()
    };
    assert_eq!(
        spaces("- a\n- b\n  - c\n\n1. d"),
        [(0.0, 0.0), (0.3, 0.0), (0.3, 0.0), (1.0, 0.0)]
    );
    assert_eq!(
        spaces("> a\n>\n> b\n\n> c"),
        [(0.0, 0.0), (0.0, 1.0), (1.0, 0.0)]
    );
}

#[test]
fn table_columns_have_one_width_in_every_row() {
    let doc =
        parse("| a | long heading |\n|:-:|--:|\n| **b** ![x](y.png) | |\n\n| c |\n|---|\n| d |");
    assert_eq!(
        doc.blocks
            .iter()
            .map(|b| (b.kind, b.level))
            .collect::<Vec<_>>(),
        [("row", 1), ("row", 0), ("row", 1), ("row", 0)]
    );
    let columns: Vec<_> = doc
        .cells
        .iter()
        .map(|c| (c.align, c.word, c.weight))
        .collect();
    assert_eq!(
        columns,
        [
            ("center", 1, 3),
            ("right", 7, 12),
            ("center", 1, 3),
            ("right", 7, 12),
            ("left", 1, 1),
            ("left", 1, 1)
        ]
    );
    assert_eq!(doc.blocks[1].gap, 0.0);
    assert_eq!(doc.blocks[2].gap, 1.0);
    assert_eq!(
        outline("| a |\n|---|\n| b ![x](y.png) |"),
        ["row·a", "row·b x"]
    );
}

#[test]
fn spans_carry_their_look_and_link() {
    let doc = parse("a **b *c*** [d `e`][r] ~~f~~\ng  \nh\n\n[r]: x.md\n");
    let looks: Vec<_> = doc
        .spans
        .iter()
        .map(|s| {
            let look = [
                (s.bold, 'b'),
                (s.italic, 'i'),
                (s.code, 'c'),
                (s.strike, 's'),
            ];
            let look: String = look.iter().filter(|l| l.0).map(|l| l.1).collect();
            (&*s.text, look, &*s.href)
        })
        .collect();
    assert_eq!(
        looks,
        [
            ("a ", "".into(), ""),
            ("b ", "b".into(), ""),
            ("c", "bi".into(), ""),
            (" ", "".into(), ""),
            ("d ", "".into(), "x.md"),
            ("e", "c".into(), "x.md"),
            (" ", "".into(), ""),
            ("f", "s".into(), ""),
            (" g\nh", "".into(), ""),
        ]
    );
}

#[test]
fn headings_have_the_anchors_of_a_code_host() {
    let doc = parse("---\ntitle: x\n---\n## What's *New*?\n\n# Über_us 2\n\n## What's new\n\nx[^n]\n\n[^n]: note");
    let anchors: Vec<_> = doc.blocks.iter().map(|b| &*b.anchor).collect();
    assert_eq!(
        anchors,
        ["whats-new", "über_us-2", "whats-new-1", "", "fn-n"]
    );
    assert_eq!(doc.title, "Über_us 2");
    assert!(doc
        .spans
        .iter()
        .any(|s| s.href == "#fn-n" && s.text == "[n]"));
}

#[test]
fn pictures_stand_between_the_words_around_them() {
    assert_eq!(
        outline("- a ![b *c*](d.png) e\n"),
        [" ·text·•·a", " ·image·d.png (b c)", " ·text·e"]
    );
    let doc = parse("[![x](a.png)](b.md)");
    assert_eq!(doc.blocks[0].href, "b.md");
}

#[test]
fn html_keeps_its_words_pictures_and_links() {
    let source = "<!-- no -->\n<p align=\"center\">\n  <img alt=\"a > b\" src='l.png' width=\"120\">\n  <b>Big</b> &amp; <a href=\"x.md\">small</a>\n</p>\n<script>if (a<b) {}</script>\n\nPress <kbd>K</kbd><br>now <unknown>it</unknown>";
    assert_eq!(
        outline(source),
        [
            "image·l.png (a > b)",
            "text·Big & small",
            "text·Press K\nnow it"
        ]
    );
    let doc = parse(source);
    assert_eq!(doc.blocks[0].width, 120.0);
    assert!(doc.spans[0].bold && !doc.spans[1].bold);
    assert_eq!(doc.spans[2].href, "x.md");
    assert!(doc.spans.iter().any(|s| s.code && s.text == "K"));
    assert_eq!(
        outline("<h2 id=x>Hi</h2>\n\nthere"),
        ["heading·Hi", "text·there"]
    );
}

#[test]
fn every_range_is_inside_the_document() {
    let source = "# a\n\n- b\n\n| c |\n|-|\n| <img src=x> <h1>d |\n\n<b\n\n[^1]: \n\n<details>\n<summary>s</summary>\n\n```\n";
    for end in (0..=source.len()).filter(|n| source.is_char_boundary(*n)) {
        let doc = parse(&source[..end]);
        for b in &doc.blocks {
            let length = if b.kind == "row" {
                doc.cells.len()
            } else {
                doc.spans.len()
            };
            assert!(b.from <= b.to && b.to <= length, "{end}: {b:?}");
        }
    }
}
