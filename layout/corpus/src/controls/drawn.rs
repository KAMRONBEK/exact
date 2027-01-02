//! Drawn paragraph inputs and their published geometry. The same node writes
//! the page and the solver tree, including anonymous text after an inline.
use super::inline::{harness, span};
use crate::{
    document::Node,
    engine::{face_metrics, read_seeded_for, Reading, Seeds},
    property::{Border, Extent, Property as P, Size},
};
use exact_layout::{Direction, Display, FloatSide, Position, WhiteSpace};
use serde_json::{json, Value};
use std::io::BufRead;

fn node(kind: char) -> Node {
    match kind {
        '[' => span(""),
        '{' => span("")
            .with(P::BorderLeft(Border(1)))
            .with(P::BorderRight(Border(1)))
            .with(P::BorderTop(Border(1)))
            .with(P::BorderBottom(Border(1))),
        '(' => span("")
            .with(P::PaddingLeft(Extent::Px(5)))
            .with(P::PaddingRight(Extent::Px(3))),
        '@' => span("")
            .with(P::Position(Position::Absolute))
            .with(P::Width(Size::Px(7)))
            .with(P::Height(Size::Px(5))),
        '%' => span("")
            .with(P::Float(FloatSide::Left))
            .with(P::Width(Size::Px(19)))
            .with(P::Height(Size::Px(16))),
        '!' => span("\n")
            .with(P::Display(Display::Contents))
            .with(P::WhiteSpace(WhiteSpace::Pre)),
        _ => unreachable!(),
    }
}

fn document(code: &str, width: u16, mode: usize, rtl: bool) -> Node {
    let mut stack = vec![Node::default()];
    for c in code.chars() {
        let parent = stack.last_mut().unwrap();
        match c {
            '[' | '{' | '(' => stack.push(node(c)),
            ']' | '}' | ')' => {
                let child = stack.pop().unwrap();
                stack.last_mut().unwrap().children.push(child);
            }
            '@' | '%' | '!' => parent.children.push(node(c)),
            _ => {
                let c = if c == '~' { '\u{ad}' } else { c };
                if parent.children.is_empty() {
                    parent.text.push(c);
                } else {
                    if parent.children.last().unwrap().display() != Display::Contents
                        || parent.children.last().unwrap().properties.len() != 1
                    {
                        parent
                            .children
                            .push(span("").with(P::Display(Display::Contents)));
                    }
                    parent.children.last_mut().unwrap().text.push(c);
                }
            }
        }
    }
    assert_eq!(stack.len(), 1);
    stack
        .pop()
        .unwrap()
        .with(P::Position(Position::Relative))
        .with(P::Width(Size::Px(width)))
        .with(P::FontSize(16))
        .with(P::LineHeight(16))
        .with(P::Direction(if rtl {
            Direction::Rtl
        } else {
            Direction::Ltr
        }))
        .with(P::WhiteSpace(
            [
                WhiteSpace::Normal,
                WhiteSpace::PreWrap,
                WhiteSpace::PreLine,
                WhiteSpace::Pre,
                WhiteSpace::BreakSpaces,
                WhiteSpace::Nowrap,
            ][mode],
        ))
}

fn observe(node: &Node) -> Result<Value, String> {
    let ink = std::rc::Rc::default();
    let source_lines = std::rc::Rc::default();
    let result = read_seeded_for(
        harness(),
        node,
        Seeds {
            glyphs: Some((0x2010, std::rc::Rc::clone(&ink))),
            source_lines: Some(std::rc::Rc::clone(&source_lines)),
            ..Seeds::default()
        },
    )?;
    let Reading::Frames(frames) = result else {
        return Err(format!("{result:?}"));
    };
    let mut boxes = Vec::new();
    for (frame, text) in frames.iter().zip(source_lines.borrow().iter()) {
        let mut reading = json!({});
        if let Some(f) = frame {
            if let Some(pieces) = &f.pieces {
                reading["pieces"] = json!(pieces);
            } else {
                reading["frame"] = json!(f.rect);
                reading["scroll"] = json!(f.scroll);
            }
        }
        if let Some(lines) = frame
            .as_ref()
            .and_then(|f| f.text.as_ref())
            .or(text.as_ref())
        {
            reading["lines"] = json!(lines);
        }
        boxes.push(reading);
    }
    let ascent = (face_metrics(16.).ascent * 64.) as i32;
    let mut glyphs: Vec<_> = ink
        .borrow()
        .iter()
        .map(|g| {
            [
                g.position.x.raw(),
                g.position.y.raw() - ascent,
                (g.glyph.advance * 64.).round() as i32,
                1024,
            ]
        })
        .collect();
    glyphs.sort_by_key(|r| (r[1], r[0]));
    Ok(json!({"boxes":boxes, "ink":glyphs}))
}

#[test]
#[ignore = "reads the paragraphs supplied by the draw"]
fn drawn_records() {
    for line in std::io::stdin().lock().lines() {
        let (code, width, mode, rtl): (String, u16, usize, bool) =
            serde_json::from_str(&line.unwrap()).unwrap();
        let node = document(&code, width, mode, rtl);
        let result = observe(&node).unwrap_or_else(|e| json!({"error":e}));
        println!("DRAW {}", json!([node.browser_html(), result]));
    }
}

/// Reads `code` from left to right, then from right to left. Chromium gives each box its
/// rectangles and the lines of its own text, in pixels.
fn assert_drawn(code: &str, width: u16, mode: usize, expected: [Value; 2]) {
    for (rtl, expected) in [false, true].into_iter().zip(expected) {
        let reading = observe(&document(code, width, mode, rtl)).unwrap();
        let pixels = |rects: &Value| -> Vec<Vec<f64>> {
            let rects = rects.as_array().into_iter().flatten();
            rects
                .map(|r| {
                    r.as_array()
                        .unwrap()
                        .iter()
                        .map(|v| v.as_f64().unwrap() / 64.)
                        .collect()
                })
                .collect()
        };
        let boxes = reading["boxes"].as_array().unwrap().iter().map(|b| {
            let mut rects = pixels(&b["pieces"]);
            if let Some(frame) = b.get("frame") {
                rects = pixels(&json!([frame]));
            }
            (rects, pixels(&b["lines"]))
        });
        let expected: Vec<(Vec<Vec<f64>>, Vec<Vec<f64>>)> =
            serde_json::from_value(expected).unwrap();
        assert_eq!(
            boxes.collect::<Vec<_>>(),
            expected,
            "{code:?}, right to left: {rtl}"
        );
    }
}

#[test]
fn a_place_after_a_space_that_does_not_fit_stays_before_the_break() {
    assert_drawn(
        "i @!",
        16,
        0,
        [
            json!([
                [[[0, 0, 16, 16]], [[0, 0, 16, 16]]],
                [[[16, 0, 7, 5]], []],
                [[], [[16, 0, 0, 16]]]
            ]),
            json!([
                [[[0, 0, 16, 16]], [[0, 0, 16, 16]]],
                [[[-7, 0, 7, 5]], []],
                [[], [[0, 0, 0, 16]]]
            ]),
        ],
    );
    assert_drawn(
        "xx中 @!",
        48,
        0,
        [
            json!([
                [[[0, 0, 48, 16]], [[0, 0, 48, 16]]],
                [[[48, 0, 7, 5]], []],
                [[], [[48, 0, 0, 16]]]
            ]),
            json!([
                [[[0, 0, 48, 16]], [[0, 0, 48, 16]]],
                [[[-7, 0, 7, 5]], []],
                [[], [[0, 0, 0, 16]]]
            ]),
        ],
    );
    assert_drawn(
        "( @!)",
        90,
        0,
        [
            json!([
                [[[0, 0, 90, 16]], []],
                [[[0, 0, 8, 16]], []],
                [[[5, 0, 7, 5]], []],
                [[], [[5, 0, 0, 16]]]
            ]),
            json!([
                [[[0, 0, 90, 16]], []],
                [[[82, 0, 8, 16]], []],
                [[[80, 0, 7, 5]], []],
                [[], [[87, 0, 0, 16]]]
            ]),
        ],
    );
    assert_drawn(
        "%中 @!",
        48,
        0,
        [
            json!([
                [[[0, 0, 48, 16]], []],
                [[[0, 0, 19, 16]], []],
                [[], [[19, 0, 16, 16]]],
                [[[35, 0, 7, 5]], []],
                [[], [[35, 0, 0, 16]]]
            ]),
            json!([
                [[[0, 0, 48, 16]], []],
                [[[0, 0, 19, 16]], []],
                [[], [[32, 0, 16, 16]]],
                [[[25, 0, 7, 5]], []],
                [[], [[32, 0, 0, 16]]]
            ]),
        ],
    );
}

#[test]
fn the_rectangle_of_a_break_follows_that_of_its_text_from_right_to_left() {
    assert_drawn(
        "[ab!]",
        64,
        3,
        [
            json!([
                [[[0, 0, 64, 16]], []],
                [[[0, 0, 32, 16], [32, 0, 0, 16]], [[0, 0, 32, 16]]],
                [[], [[32, 0, 0, 16]]]
            ]),
            json!([
                [[[0, 0, 64, 16]], []],
                [[[32, 0, 32, 16], [32, 0, 0, 16]], [[32, 0, 32, 16]]],
                [[], [[32, 0, 0, 16]]]
            ]),
        ],
    );
}

/// The edge of `{ }` leaves a space that fills the line only if that space is in the first
/// text item after the start or a forced break.
#[test]
fn a_closing_edge_wraps_only_after_the_first_text_of_a_line() {
    assert_drawn(
        " { }",
        16,
        4,
        [
            json!([
                [[[0, 0, 16, 32]], [[0, 0, 16, 16]]],
                [[[0, 15, 18, 18]], [[1, 16, 16, 16]]]
            ]),
            json!([
                [[[0, 0, 16, 32]], [[0, 0, 16, 16]]],
                [[[-2, 15, 18, 18]], [[-1, 16, 16, 16]]]
            ]),
        ],
    );
    assert_drawn(
        "{@ }",
        17,
        4,
        [
            json!([
                [[[0, 0, 17, 32]], []],
                [[[0, -1, 17, 18], [0, 15, 1, 18]], []],
                [[[1, 0, 7, 5]], []],
                [[], [[1, 0, 16, 16]]]
            ]),
            json!([
                [[[0, 0, 17, 32]], []],
                [[[0, -1, 17, 18], [16, 15, 1, 18]], []],
                [[[9, 0, 7, 5]], []],
                [[], [[0, 0, 16, 16]]]
            ]),
        ],
    );
    assert_drawn(
        "{ }x",
        17,
        4,
        [
            json!([
                [[[0, 0, 17, 32]], []],
                [[[0, -1, 17, 18], [0, 15, 1, 18]], [[1, 0, 16, 16]]],
                [[], [[1, 16, 16, 16]]]
            ]),
            json!([
                [[[0, 0, 17, 32]], []],
                [[[0, -1, 17, 18], [0, 15, 1, 18]], [[0, 0, 16, 16]]],
                [[], [[1, 16, 16, 16]]]
            ]),
        ],
    );
    assert_drawn(
        "{ }{ []}",
        17,
        4,
        [
            json!([
                [[[0, 0, 17, 48]], []],
                [[[0, -1, 17, 18], [0, 15, 1, 18]], [[1, 0, 16, 16]]],
                [[[0, 31, 18, 18]], [[1, 32, 16, 16]]],
                [[[17, 32, 0, 16]], []]
            ]),
            json!([
                [[[0, 0, 17, 48]], []],
                [[[0, -1, 17, 18], [16, 15, 1, 18]], [[0, 0, 16, 16]]],
                [[[-1, 31, 18, 18]], [[0, 32, 16, 16]]],
                [[[0, 32, 0, 16]], []]
            ]),
        ],
    );
}

#[test]
fn a_place_between_kept_spaces_stays_beside_the_first() {
    assert_drawn(
        "( ) []@ ",
        24,
        4,
        [
            json!([
                [[[0, 0, 24, 48]], []],
                [[[0, 0, 24, 16]], [[5, 0, 16, 16]]],
                [[], [[0, 16, 16, 16]]],
                [[[16, 16, 0, 16]], []],
                [[[16, 16, 7, 5]], []],
                [[], [[0, 32, 16, 16]]]
            ]),
            json!([
                [[[0, 0, 24, 48]], []],
                [[[0, 0, 24, 16]], [[5, 0, 16, 16]]],
                [[], [[8, 16, 16, 16]]],
                [[[8, 16, 0, 16]], []],
                [[[1, 16, 7, 5]], []],
                [[], [[8, 32, 16, 16]]]
            ]),
        ],
    );
    assert_drawn(
        "%W [@()]\t",
        98,
        4,
        [
            json!([
                [[[0, 0, 98, 32]], []],
                [[[0, 0, 19, 16]], []],
                [[], [[19, 0, 32, 16]]],
                [[[51, 0, 8, 16]], []],
                [[[51, 0, 7, 5]], []],
                [[[51, 0, 8, 16]], []],
                [[], [[0, 16, 128, 16]]]
            ]),
            json!([
                [[[0, 0, 98, 32]], []],
                [[[0, 0, 19, 16]], []],
                [[], [[66, 0, 32, 16]]],
                [[[58, 0, 8, 16]], []],
                [[[59, 0, 7, 5]], []],
                [[[58, 0, 8, 16]], []],
                [[], [[-30, 16, 128, 16]]]
            ]),
        ],
    );
}

/// The word is not broken at the float, and overflows beside it.
#[test]
fn a_line_stays_beside_a_float_that_stands_after_its_first_text() {
    assert_drawn(
        "[a%b]",
        64,
        0,
        [
            json!([
                [[[0, 0, 64, 16]], []],
                [[[19, 0, 16, 16], [35, 0, 16, 16]], [[19, 0, 16, 16]]],
                [[[0, 0, 19, 16]], []],
                [[], [[35, 0, 16, 16]]]
            ]),
            json!([
                [[[0, 0, 64, 16]], []],
                [[[32, 0, 16, 16], [48, 0, 16, 16]], [[32, 0, 16, 16]]],
                [[[0, 0, 19, 16]], []],
                [[], [[48, 0, 16, 16]]]
            ]),
        ],
    );
    assert_drawn(
        "[a%bb]",
        48,
        0,
        [
            json!([
                [[[0, 0, 48, 16]], []],
                [[[19, 0, 16, 16], [35, 0, 32, 16]], [[19, 0, 16, 16]]],
                [[[0, 0, 19, 16]], []],
                [[], [[35, 0, 32, 16]]]
            ]),
            json!([
                [[[0, 0, 48, 16]], []],
                [[[0, 0, 16, 16], [16, 0, 32, 16]], [[0, 0, 16, 16]]],
                [[[0, 0, 19, 16]], []],
                [[], [[16, 0, 32, 16]]]
            ]),
        ],
    );
    assert_drawn(
        "{a%bb}",
        48,
        0,
        [
            json!([
                [[[0, 0, 48, 16]], []],
                [[[19, -1, 50, 18]], [[20, 0, 16, 16]]],
                [[[0, 0, 19, 16]], []],
                [[], [[36, 0, 32, 16]]]
            ]),
            json!([
                [[[0, 0, 48, 16]], []],
                [[[-2, -1, 50, 18]], [[-1, 0, 16, 16]]],
                [[[0, 0, 19, 16]], []],
                [[], [[15, 0, 32, 16]]]
            ]),
        ],
    );
}

/// Removed white space before the float is no content, so the word moves below the float.
#[test]
fn a_word_moves_below_a_float_that_only_removed_space_precedes() {
    for code in ["[ %ab]", "[\t%ab]"] {
        assert_drawn(
            code,
            48,
            0,
            [
                json!([
                    [[[0, 0, 48, 32]], []],
                    [[[0, 16, 32, 16]], []],
                    [[[0, 0, 19, 16]], []],
                    [[], [[0, 16, 32, 16]]]
                ]),
                json!([
                    [[[0, 0, 48, 32]], []],
                    [[[16, 16, 32, 16]], []],
                    [[[0, 0, 19, 16]], []],
                    [[], [[16, 16, 32, 16]]]
                ]),
            ],
        );
    }
}

/// Chromium puts the later float of each below the line. Until ours does, the line moves below
/// it, and the text must not leave the paragraph.
#[test]
fn text_does_not_overflow_beside_a_float_that_leaves_it_no_room() {
    for (code, width) in [
        ("[a%b]", 32),
        ("[a %b]", 16),
        ("[cd %ab]", 48),
        ("[%a%b]", 64),
    ] {
        for rtl in [false, true] {
            let reading = observe(&document(code, width, 0, rtl)).unwrap();
            let boxes = reading["boxes"].as_array().unwrap();
            let lines = boxes
                .iter()
                .filter_map(|b| b["lines"].as_array())
                .flatten()
                .map(|r| [0, 2].map(|i| r[i].as_f64().unwrap() / 64.));
            for [x, used] in lines {
                assert!(
                    x >= 0. && x + used <= f64::from(width),
                    "{code:?}, right to left: {rtl}: {x} + {used}"
                );
            }
        }
    }
}

#[test]
fn an_empty_inline_after_a_last_space_stands_before_the_closing_edge() {
    assert_drawn(
        "{x []}",
        64,
        3,
        [
            json!([
                [[[0, 0, 64, 16]], []],
                [[[0, -1, 34, 18]], [[1, 0, 32, 16]]],
                [[[33, 0, 0, 16]], []]
            ]),
            json!([
                [[[0, 0, 64, 16]], []],
                [[[30, -1, 34, 18]], [[31, 0, 32, 16]]],
                [[[31, 0, 0, 16]], []]
            ]),
        ],
    );
}
