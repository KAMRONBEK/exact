use super::*;
use crate::lines::paint::tests::paint_slow;

/// Letters of unequal widths, a second font for digits, a ligature and a letter of two glyphs.
struct Uneven;

impl Shaper for Uneven {
    fn shape(&mut self, request: &ShapeRequest<'_>) -> ShapedRun {
        let text = &request.paragraph[request.target.clone()];
        let mut glyphs: Vec<Glyph> = Vec::new();
        let mut within = Vec::new();
        let mut before = ' ';
        for (at, ch) in text.char_indices() {
            let glyph = |id: u32, advance: f32| Glyph {
                id,
                cluster: (request.target.start + at) as u32,
                advance,
                x_offset: 0.,
                y_offset: 0.,
            };
            let ligates = before == 'f' && ch == 'i';
            within.push(ligates);
            before = ch;
            if ligates {
                continue;
            }
            glyphs.push(glyph(ch.into(), 3.1 + (u32::from(ch) % 7) as f32 * 1.37));
            if ch == 'w' {
                glyphs.push(glyph(1, 0.6));
            }
        }
        // A line cannot end within the ligature.
        let unsafe_to_break = glyphs
            .iter()
            .map(|glyph| {
                let next = glyph.cluster as usize - request.target.start + 1;
                within.get(next).copied().unwrap_or(false)
            })
            .collect();
        ShapedRun {
            font: request.font,
            unsafe_to_concat: Some(vec![false; glyphs.len()]),
            glyphs: glyphs.into(),
            unsafe_to_break: Some(unsafe_to_break),
        }
    }

    fn metrics(&mut self, font: FontId) -> FontMetrics {
        let taller = if font.0 == 7 { 1.4 } else { 1. };
        let em = font.size() * taller;
        DeterministicShaper { em }.metrics(font)
    }

    fn fallback(&mut self, text: &str, style: &FontStyle, _: Lang) -> Vec<(Range<usize>, FontId)> {
        let mut runs: Vec<(Range<usize>, FontId)> = Vec::new();
        for (at, ch) in text.char_indices() {
            let font = if ch.is_ascii_digit() {
                FontId(7)
            } else {
                style.font
            }
            .at_size(style.size);
            match runs.last_mut() {
                Some(run) if run.1 == font => run.0.end = at + ch.len_utf8(),
                _ => runs.push((at..at + ch.len_utf8(), font)),
            }
        }
        runs
    }

    fn word_boundaries(&mut self, _: &str, _: Lang) -> Option<Segmentation> {
        None
    }

    fn capabilities(&self) -> ShaperCapabilities {
        DeterministicShaper::default().capabilities()
    }
}

struct Random(u64);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % end
    }

    fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len())]
    }
}

const WHITE_SPACE: [WhiteSpace; 8] = [
    WhiteSpace::Normal,
    WhiteSpace::Normal,
    WhiteSpace::Normal,
    WhiteSpace::PreLine,
    WhiteSpace::PreLine,
    WhiteSpace::Pre,
    WhiteSpace::Nowrap,
    WhiteSpace::PreWrap,
];

fn paragraph(random: &mut Random) -> (Items, Vec<TextStyle>) {
    let white_space = random.pick(&WHITE_SPACE);
    let has_edges = random.below(2) == 0;
    let styles: Vec<TextStyle> = (0..4)
        .map(|at| {
            let mut style = TextStyle {
                white_space: if random.below(20) == 0 {
                    random.pick(&WHITE_SPACE)
                } else {
                    white_space
                },
                overflow_wrap: random.pick(&[OverflowWrap::Normal, OverflowWrap::BreakWord]),
                text_align: random.pick(&[
                    TextAlign::Start,
                    TextAlign::Center,
                    TextAlign::End,
                    TextAlign::Justify,
                ]),
                ..TextStyle::default()
            };
            style.font.size = [16., 16., 13., 22.][at];
            if at > 0 && random.below(25) == 0 {
                style.font.size = 0.;
            }
            if random.below(3) != 0 {
                let height = random.pick(&[18 * 64, 25 * 64 + 9, 9 * 64]);
                style.line_height = Some(LayoutUnit::from_raw(height));
            }
            if random.below(200) == 0 {
                style.vertical_align = VerticalAlign::Super;
            }
            style
        })
        .collect();
    let mut items = Items::default();
    let mut open: Vec<(NodeKey, [LayoutUnit; 3], usize)> = Vec::new();
    let mut source = 0;
    for index in 0..random.below(14) + 1 {
        match random.below(3) {
            0 => {
                let paint_only = !has_edges || random.below(2) == 0;
                let pulled = if random.below(12) == 0 { -40 } else { 21 };
                let mut edge = |least: i32| {
                    let edge = random.pick(&[0, 0, 3 * 64, 100, 7, least]);
                    LayoutUnit::from_raw(if paint_only { 0 } else { edge })
                };
                let sides = [edge(0), edge(0), edge(pulled)];
                let [padding_start, border_start, margin_start] = sides;
                let node = NodeKey {
                    index: index as u32,
                    generation: 0,
                };
                let style = random.below(4);
                items.push(
                    ItemKind::InlineBoxStart {
                        node,
                        direction: if random.below(30) == 0 {
                            Direction::Rtl
                        } else {
                            Direction::Ltr
                        },
                        continuation: false,
                        padding_start,
                        border_start,
                        margin_start,
                        vertical_align: styles[style].vertical_align,
                        paint_only,
                    },
                    source..source,
                    style,
                );
                open.push((node, sides, style));
            }
            1 if !open.is_empty() => close(&mut items, open.pop().unwrap(), source),
            _ => {}
        }
        let mut text = String::new();
        for _ in 0..random.below(7) {
            text += random.pick(&["fi", "w", "word", "long-winded", "12", "a7", "office", "I"]);
            text += random.pick(&[" ", " ", " ", "  ", "", "\n", " \n "]);
        }
        items.push_text(&text, source, open.last().map_or(0, |it| it.2));
        source += text.len();
    }
    while let Some(last) = open.pop() {
        close(&mut items, last, source);
    }
    (items, styles)
}

fn close(items: &mut Items, (node, sides, style): (NodeKey, [LayoutUnit; 3], usize), at: usize) {
    let [padding_end, border_end, margin_end] = sides;
    items.push(
        ItemKind::InlineBoxEnd {
            node,
            padding_end,
            border_end,
            margin_end,
        },
        at..at,
        style,
    );
}

#[test]
fn a_line_with_boxes_is_that_of_the_state_machine() {
    let (mut lines, mut short) = (0, 0);
    for seed in 0..6000 {
        let mut random = Random(seed);
        let (items, styles) = paragraph(&mut random);
        let settings = Settings {
            width: LayoutUnit::from_raw(random.pick(&[70, 160, 420]) * 64 + 13),
            indent: LayoutUnit::from_raw(random.pick(&[0, 0, 12 * 64])),
            ..Default::default()
        };
        let shaper = &mut Uneven;
        let Ok(p) = Prepared::new(&items, &styles, settings, shaper) else {
            continue;
        };
        let mut start = 0;
        while start < p.flow.cells.len() {
            // Any break can end the line, not only the one that the scan picks.
            let from = p
                .breaks
                .partition_point(|b| p.flow.index(b.byte()) <= start);
            let b = p.breaks[(from + random.below(9)).min(p.breaks.len() - 1)];
            let origin = random.pick(&[0., 7.25]);
            let available = p.settings.width.to_f64() - origin;
            let mut job = PaintJob::new(p.as_ref(), start, b, LayoutUnit::ZERO, origin, available);
            job.synchronous = true;
            lines += 1;
            let budget = &mut Budget::new(u32::MAX);
            if let Some(line) = job.try_paint_boxed_ltr(p.as_ref(), shaper, budget) {
                let slow = paint_slow(&p, start, b, origin, available, shaper);
                let Poll::Ready(line) = line else {
                    unreachable!()
                };
                assert_eq!(line, slow, "{seed} from {start}: {:?}", items.text());
                short += 1;
            }
            start = p.flow.index(b.byte());
        }
    }
    assert!(4 * short > lines, "only {short} of {lines} lines");
}

#[test]
fn boxes_without_edges_are_measured_as_plain_text() {
    let mut measured = 0;
    for seed in 0..12000 {
        let mut random = Random(seed);
        let (items, styles) = paragraph(&mut random);
        let settings = Settings {
            width: LayoutUnit::from_raw(random.below(300) as i32 * 97),
            indent: LayoutUnit::from_raw(random.pick(&[0, 0, 12 * 64])),
            ..Default::default()
        };
        let shaper = &mut Uneven;
        let Ok(plain) = Prepared::new(&items, &styles, settings, shaper) else {
            continue;
        };
        if plain.itemization.boxes.is_empty() || !plain.plain_measure {
            continue;
        }
        measured += 1;
        let mut whole = plain.clone();
        alloc::rc::Rc::make_mut(&mut whole.core).plain_measure = false;
        let mut of = |p: &Prepared| {
            let widths = [p.min_content_width(shaper), p.max_content_width(shaper)];
            (p.layout(shaper, None), widths)
        };
        assert_eq!(of(&plain), of(&whole), "{seed}: {:?}", items.text());
    }
    assert!(measured > 2000, "only {measured} paragraphs");
}
