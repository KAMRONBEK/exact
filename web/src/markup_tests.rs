use super::*;

const ADJACENT: &str = "~~~\nx\n~~~\n~~~\n\n~~~\n\n> A quote\n\n[Read](https://example.org)";

const EXAMPLES: &[&str] = &[
    ADJACENT,
    "> Outer\n> > Inner\n> Outer again",
    "> - one\n>   3. three\n> - two",
    "- first\n\n- second",
    "- parent\n\n  - child\n\n- sibling",
    "- parent\n  3. A\n  7. B\n- sibling",
    "7. seven\n8. eight",
    "- [x] done\n- [ ] todo",
    "3. [x] was ordered\n4. next",
    "Paragraph with **bold** and *emphasis* or `inline`.\n\n```\ncode\n```",
    "> a\n> b\n> c",
    "# Title",
    "#",
    "- First\n  4. four\n    - bullet\n  5. five\n- Last",
    "> ### Title\n> body\n> - item",
    "- שלום\n- עולם",
    "# <script>sample</script>\n\n- <em title=\"raw\">html</em>\n- \" data-fake=\"no\" > text\n- [bad](javascript:sample) [ok](https://example.org/r?a=1&b=2)\n\n> <span>text</span>",
    "- \n- item\n- ",
    "- a\n  - b\n    - c\n      4. d",
    "1. first\n1. second",
    "- row",
    "## Title\n\n- first\n- second\n\n> quote",
    "- a longer line that wraps at narrower widths and ends with a [link](https://example.org)\n- **bold**\n  continued\n\n1. item",
    "- row\n- second row\n\n3. three\n7. seven",
    "- שלום\n- עולם\n\n1. אחד\n2. שני",
    "> - A\n>   - B\n>     - C\n>       4. D\n\n> outer\n\n> again\n\n> > inner\n\n> end",
    "## Section heading\n\nIntro paragraph.\n\n- first item\n- second item\n\n1. step one\n2. step two\n\n> A quotation",
    "> - one\n>   3. three",
    "> ---",
    "> ▎ literal\n> ▎ more",
    "> [▎ link](https://example.com)",
    "> [A\n> B](https://example.org)",
    "[Watch](<https://youtu.be/abc\\_123>)",
];

fn corpus() -> Vec<String> {
    let mut docs: Vec<_> = EXAMPLES.iter().map(|s| s.to_string()).collect();
    for tail in ["Visible paragraph", "## Subtitle", "![Map](map.png)"] {
        docs.push(ADJACENT.replace("[Read](https://example.org)", tail));
    }
    docs.push(ADJACENT.replace("\n\n~~~", "\ny\n~~~"));

    // Cross every pair of blocks with different separators. A distinctive
    // linked suffix exposes shifts even when both blocks have no text.
    let blocks = [
        "## Title",
        "Body with **ink** and `code`.",
        "- one\n- two",
        "- loose\n\n- items",
        "- parent\n\n  - child\n- sibling",
        "007. first\n42. second",
        "0) zero\n3) three",
        "- [x] done\n- [ ] next",
        "> quoted",
        "> outer\n> > inner\n> back",
        "> - bullet\n>   8. nested",
        "~~~\nx\n~~~",
        "~~~\n~~~",
        "~~~\n\n~~~",
        "~~~\nx\n~~~\n~~~\n\n~~~",
        "```\n\n```\n```\ny\n```",
        "    indented\n    code",
        "[🌳](https://example.org/?a=1&b=2)",
        "![picture](https://example.org/a.png)",
        "![caption](a.png) and [guide](/guide)",
        "#",
        "> ---",
        "> ▎ literal",
        "---",
    ];
    for first in blocks {
        for second in blocks {
            for gap in ["\n", "\n\n", "\n \t\n", "\r\n\r\n", "\n\n\n"] {
                docs.push(format!("{first}{gap}{second}\n\n> End\n\n[Last](/last)"));
            }
        }
    }

    // The Markdown suite's distinct parser inputs. Generate the large
    // repetitions here and read the same repository documents as its
    // this_repositorys_own_documents_hold_the_invariants test.
    docs.extend(
        serde_json::from_str::<Vec<String>>(include_str!("../tests/fixtures/markdown-inputs.json"))
            .unwrap(),
    );
    // The command case splits a mail autolink at the caret. Both halves
    // must retain the full destination.
    let marked = "- <a@b|.com>";
    let caret = exact_markdown::Range::caret(marked.find('|').unwrap() as u32);
    let source = marked.replace('|', "");
    let edit = exact_markdown::edit(&source, caret, exact_markdown::Command::Newline);
    docs.push(source.clone());
    docs.push(edit.apply(&source));
    stress_inputs(&mut docs);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    let mut paths = vec![root.join("README.md"), root.join("AGENTS.md")];
    for dir in ["llp", "rules"] {
        paths.extend(
            std::fs::read_dir(root.join(dir))
                .unwrap()
                .map(|e| e.unwrap().path())
                .filter(|p| p.extension().is_some_and(|x| x == "md")),
        );
    }
    paths.sort();
    docs.extend(
        paths
            .into_iter()
            .map(|p| std::fs::read_to_string(p).unwrap()),
    );
    let mut seen = std::collections::HashSet::new();
    docs.retain(|doc| seen.insert(doc.clone()));
    docs
}

fn stress_inputs(docs: &mut Vec<String>) {
    let side = "- [ ] item\n\n".repeat(1024);
    let block = "## A **title**\n\nSome *text* and [a link](https://example.com).\n\n- item\n- [x] done\n\n";
    let mut ticks = "start ".to_string();
    for n in 4..68 {
        ticks.push_str(&"`".repeat(n));
        ticks.push_str("x ");
    }
    ticks.push_str("\\``é` [label](u) <aa:`x> ``b`c``");
    docs.extend([
        ticks,
        "🐚".repeat(512),
        "🐚".repeat(513),
        "猫🌱".repeat(1024),
        r#"@"a\"b" "#.repeat(256),
        r#"@"a\"b" "#.repeat(1024),
        format!("😀{}<aa:tail>", "<".repeat(2048)),
        format!("{side}**here**\n\n{side}"),
        format!("{}\nSee https://example.org", "a".repeat(40_000)),
        format!("{}\nSee https://example.org", ":".repeat(40_000)),
        block.repeat(32),
        block.repeat(512),
        "**é** [🦀](https://e.dev)\n\n> *שלום*\n\n[^a]: note\n\nend[^a].\n\n".repeat(128),
        "***é** tail* **a *b* c** ~~x **y** z~~ _end_ ".repeat(256),
        "[".repeat(20_000) + "]",
        "a* ".repeat(20_000),
        "**a** ".repeat(20_000),
        format!("https://e/{}", ")".repeat(20_000)),
        format!("{}x{}", "[".repeat(20_000), "](u)".repeat(20_000)),
    ]);
    for n in [4_000, 16_000] {
        for open in ["[x](", "[a](<", "[a](b \"", "[a](b '", "[a](b (", "[a](b"] {
            docs.push(open.repeat(n));
        }
        let mut notes = String::from("[^unused]: unused\n\n[^f0]: first\n\n");
        for i in (0..n).rev() {
            notes.push_str(&format!("[^f{i}] "));
        }
        docs.push(notes + "[^f0]\n\n[^last]: unused last");
    }
    let (r, c) = ("[^a".repeat(2_000), "]".repeat(2_000));
    docs.extend([
        "*https://".repeat(4_000),
        "~https://a.b!".repeat(4_000),
        format!("~https://a.b{}", ")".repeat(4_000)),
        "_https://a".repeat(4_000),
        format!("*https://x.dev/{r} {c}"),
        format!("{}{}", "_https://a_".repeat(2_000), ")".repeat(2_000)),
        "*https://a(@b)".repeat(4_000),
        r"**https://x.dev/a\_b** ".repeat(4_000),
        "https://a_b(".repeat(4_000),
        format!("https://`a `{}a>`", "<".repeat(4_000)),
        format!(r"**https://x.dev/{}a>", r"\<".repeat(4_000)),
        format!("{}{}", "[a](one two ".repeat(4_000), ")".repeat(4_000)),
        format!("{}a{}", "[<".repeat(4_000), "](v)".repeat(4_000)),
        format!("{}a{}", "[".repeat(4_000), "](v)".repeat(4_000)),
        format!("{}[a](u){}", "[x ".repeat(4_000), "](v)".repeat(4_000)),
        format!("{}a>", "<http:".repeat(4_000)),
        format!("{}@b> mailto:", "<a".repeat(4_000)),
        format!("{}{}", "[a](x\x01 ".repeat(4_000), ")".repeat(4_000)),
        format!(
            "{}{}{}{}",
            "[![![a](b](u)".repeat(4_000),
            ")".repeat(4_000),
            "[x](y)",
            "](w)".repeat(4_000)
        ),
    ]);
    for (prefix, open, close) in [
        ("https://", "[a](", ")"),
        ("", "[a](", ")"),
        ("https://", "[a]( ", " )"),
        ("", "[a](x ", ")"),
        ("https://", "[a](x ", ")"),
    ] {
        for n in [4_000, 8_000] {
            docs.push(format!("{prefix}{}u\nz{}", open.repeat(n), close.repeat(n)));
            docs.push(format!(
                "{prefix}{}",
                format!("{open}u\nz{close}").repeat(n)
            ));
        }
    }
}

#[derive(Default, Debug, PartialEq)]
struct Reading<'a> {
    text: String,
    markers: Vec<(usize, String)>,
    links: Vec<(&'a str, String)>,
    images: Vec<(&'a str, &'a str)>,
}

// Node::html escapes both angle brackets in every attribute and text run.
// Compare the serialized fragments, including the text of each individual link.
fn read(html: &str) -> (Reading<'_>, Vec<(usize, &str)>) {
    let mut reading = Reading::default();
    let mut hidden = vec![];
    let mut link = None;
    let mut lists = Vec::new();
    let mut tags = html.split('<').skip(1).peekable();
    while let Some(part) = tags.next() {
        let (tag, text) = part.split_once('>').unwrap();
        let attr = |name| tag.split_once(name).unwrap().1.split_once('"').unwrap().0;
        let symbol = || {
            tag.split_once("list-style:&#39;")
                .map(|(_, s)| s.split_once("&#39;").unwrap().0)
        };
        if tag.starts_with("ol ") || tag.starts_with("ul ") {
            lists.push((symbol(), 0u32));
        } else if matches!(tag, "/ol" | "/ul") {
            lists.pop().unwrap();
        } else if tag == "li" || tag.starts_with("li ") {
            let (bullet, number) = lists.last_mut().unwrap();
            *number = if tag.contains(" value=") {
                attr(" value=\"").parse().unwrap()
            } else {
                *number + 1
            };
            let marker = symbol()
                .or(*bullet)
                .map_or_else(|| format!("{number}. "), str::to_owned);
            reading.markers.push((reading.text.len(), marker));
        } else if tag.starts_with("a ") {
            link = Some((attr(" href=\""), reading.text.len()));
        } else if tag == "/a" {
            let (href, start) = link.take().unwrap();
            reading.links.push((href, reading.text[start..].to_owned()));
        } else if tag.starts_with("img ") {
            reading.images.push((attr(" src=\""), attr(" alt=\"")));
        }
        if tag.contains(" aria-hidden=\"true\"") {
            assert!(
                tag.starts_with("span ") && tags.peek().unwrap().starts_with("/span>"),
                "only leaf spans can be decorative: {part}"
            );
            hidden.push((reading.text.len(), text));
        }
        // A native marker has no text node. Keep the quote bars that precede it.
        if tag.contains("display:inline-flex;justify-content:flex-end;") {
            let marker = text.trim_start_matches("▎ ");
            reading.markers.push((reading.text.len(), marker.into()));
            reading.text.push_str(&text[..text.len() - marker.len()]);
        } else {
            reading.text.push_str(text);
        }
    }
    assert!(link.is_none());
    (reading, hidden)
}

// Only the reader's synthesized quote prefix and its copies on continuation
// lines can be hidden. A literal bar in prose or code has a source range.
fn decorations(pieces: &[Piece]) -> Vec<(usize, &str)> {
    let mut at = 0;
    let mut bars = "";
    let mut allowed = vec![];
    for p in pieces {
        let marker = p.role == Role::Marker && p.source.is_none();
        if p.source.is_none() && p.role == Role::Ink {
            bars = "";
        }
        if marker && p.text.starts_with("▎ ") {
            bars = &p.text[..p.text.len() - p.text.trim_start_matches("▎ ").len()];
            allowed.push((at, bars));
        }
        if p.hang {
            at += bars.len();
            bars = "";
            continue;
        }
        for (i, line) in p.text.split('\n').enumerate() {
            if i > 0 && !bars.is_empty() && line.starts_with(bars) {
                allowed.push((at, bars));
            }
            at += escape(line).len();
        }
    }
    allowed
}

#[test]
fn markdown_preserves_flat_publication() {
    let documents = corpus();
    let compiled =
        contract::compile("component App:\n  view:\n    text \"body\" markup=\"markdown\"")
            .unwrap();
    std::thread::scope(|scope| {
        for worker in 0..4 {
            let chunk = documents.iter().skip(worker).step_by(4);
            let compiled = &compiled;
            scope.spawn(move || {
                let plan = Plan::new(compiled);
                for source in chunk {
                    let pieces = exact_markdown::pieces(source);
                    let original = flat_html(&pieces);
                    let blocks = exact_markdown::style(source, None).paragraphs;
                    assert!(
                        structure(blocks, &pieces, false).is_some(),
                        "Headings and lists became plain lines in {source:?}"
                    );
                    let published = parse(&plan, 0, source).unwrap().html(None, None);
                    let (expected, _) = read(&original);
                    let (actual, hidden) = read(&published);
                    assert_eq!(actual, expected, "Markdown {source:?}");
                    let mut allowed = decorations(&pieces).into_iter();
                    for bar in hidden {
                        assert!(
                            allowed.any(|candidate| candidate == bar),
                            "unexpected hidden text {bar:?} in {source:?}"
                        );
                    }
                }
            });
        }
    });
    println!("Compared {} Markdown documents", documents.len());
}

// The flat publisher's HTML, independent of block association and inlines().
// Preserve the old link admission and one anchor per line, even for empty lines.
fn flat_html(pieces: &[Piece]) -> String {
    use std::fmt::Write;
    let mut html = String::new();
    let mut start = true;
    let mut indented = false;
    for p in pieces {
        let mut style = String::new();
        if p.scale != 1.0 {
            write!(style, "font-size:{}em;", p.scale).unwrap();
        }
        if p.weight != 0 {
            write!(style, "font-weight:{};", p.weight).unwrap();
        }
        if p.italic {
            style.push_str("font-style:italic;");
        }
        if p.mono {
            style.push_str("font-family:ui-monospace,monospace;");
        }
        if p.strike {
            style.push_str("text-decoration:line-through;");
        }
        if matches!(p.role, Role::Marker | Role::Quote) {
            style.push_str("opacity:0.62;");
        }
        if p.hang {
            style.push_str("display:inline-flex;justify-content:flex-end;width:40px;white-space:pre;text-indent:0;");
        }
        let href = p.href.trim();
        let link = !href.is_empty()
            && p.role == Role::Link
            && crate::sanitize::admit_url_scheme(&p.href, crate::sanitize::UrlSink::Href, &[])
                .is_ok()
            && url::Url::parse("https://markup.invalid/")
                .and_then(|base| base.join(href))
                .is_ok_and(|u| matches!(u.scheme(), "http" | "https" | "mailto" | "tel"));
        let tag = if link { "a" } else { "span" };
        for raw in p.text.split_inclusive('\n') {
            if start && p.indent > 0.0 {
                let hanging = if p.hang { "text-indent:-40px;" } else { "" };
                write!(
                    html,
                    "<span style=\"display:block;padding-left:{}px;{hanging}\">",
                    p.indent
                )
                .unwrap();
                indented = true;
            }
            write!(html, "<{tag}").unwrap();
            let lower = href.to_ascii_lowercase();
            let external = link && (lower.starts_with("http:") || lower.starts_with("https:"));
            if link {
                write!(html, " href=\"{}\"", escape(href)).unwrap();
            }
            if external {
                html.push_str(" rel=\"external noopener\"");
            }
            if !style.is_empty() {
                write!(html, " style=\"{style}\"").unwrap();
            }
            if external {
                html.push_str(" target=\"_blank\"");
            }
            html.push('>');
            start = raw.ends_with('\n');
            if let Some(line) = raw.strip_suffix('\n') {
                if !line.is_empty() {
                    write!(html, "<span>{}</span>", escape(line)).unwrap();
                }
                html.push_str("<br>");
            } else {
                html.push_str(&escape(raw));
            }
            write!(html, "</{tag}>").unwrap();
            if start && indented {
                html.push_str("</span>");
                indented = false;
            }
        }
    }
    if indented {
        html.push_str("</span>");
    }
    html
}

#[test]
fn equal_counts_do_not_establish_paragraph_identity() {
    let source = "## First\n\n## Second";
    let mut blocks = exact_markdown::style(source, None).paragraphs;
    let pieces = exact_markdown::pieces(source);
    assert!(structure(blocks.clone(), &pieces, false).is_some());
    blocks.swap(0, 1);
    assert!(structure(blocks, &pieces, false).is_none());
}
