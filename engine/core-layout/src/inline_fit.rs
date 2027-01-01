//! A text that shrinks to its box (`text-fit`) where the engine's lines show every text. The leaf
//! that looks for the size measures the lines that are drawn then, in the fonts they are drawn in.
use super::*;
use exact_core::layout_seam::{
    MeasureFont, Measurement, OwnedTextRun, TextMeasurer, TextSource, FIELD_SAMPLES,
};
use exact_text::{
    items::{ItemKind, Items},
    lines::{Line, Prepared, Settings},
};

type Shaped = Rc<RefCell<dyn Shaper>>;
/// The shaper, and who divides words.
#[derive(Clone)]
struct Lines(Shaped, Option<LabelBreaks>);

/// The lines of a text in a font, each no wider than `width` where they may break, in a box that
/// begins at 0, the height of the box around the first `most` of them, and the text with the
/// places where its words may be divided, if they are.
fn lines_in(
    Lines(own, breaks): &Lines,
    text: &str,
    font: MeasureFont<'_>,
    align: TextAlign,
    width: i32,
    most: usize,
) -> Result<(Vec<Line>, LayoutUnit, Option<Vec<String>>), CoreFault> {
    let mut shaper = own.borrow_mut();
    let rows = font.typography.copied().unwrap_or_default();
    let base = TextStyle {
        // The numbers of a terminal, which a style's are not.
        white_space: match font.size.white_space() {
            1 => WhiteSpace::Nowrap,
            2 => WhiteSpace::Pre,
            3 => WhiteSpace::PreWrap,
            4 => WhiteSpace::PreLine,
            _ => WhiteSpace::Normal,
        },
        text_align: align,
        ..font_style(font.size, &rows, language(&mut *shaper, rows.language))
    };
    let base = trimmed(&mut *shaper, base, &rows);
    let mut items = Items::default();
    let mut styles = vec![base];
    let mut at = 0;
    let runs = font.runs.unwrap_or_default();
    let divide = hyphens::dividing(*breaks, &rows);
    let divided = divide.map(|divide| match font.runs {
        Some(runs) => hyphens::divided_runs(runs, divide),
        None => vec![hyphens::divided_text(text, (divide, rows.language))],
    });
    for (number, run) in runs.iter().enumerate() {
        let text = divided.as_ref().map_or(laid_text(run), |it| &it[number]);
        let end = at + text.len();
        match run
            .image
            .map(|(_, sides)| sides.map(|v| LayoutUnit::from_raw((v * 64.) as i32)))
        {
            Some([width, height]) => {
                let image = ItemKind::AtomicInline {
                    node: NodeKey::default(),
                    width,
                    height,
                    baseline: height,
                    vertical_align: VerticalAlign::Baseline,
                    out_of_flow: false,
                };
                items.push(image, at..end, styles.len());
            }
            None => items.push_text(text, at, styles.len()),
        }
        at = end;
        styles.push(run_text_style(
            &styles[0],
            run,
            language(&mut *shaper, run.language),
        ));
    }
    if font.runs.is_none() {
        items.push_text(divided.as_ref().map_or(text, |it| &it[0]), 0, 0);
    }
    let settings = Settings {
        width: LayoutUnit::from_raw(width),
        direction: match font.size.direction {
            exact_core::style_ir::Direction::Rtl => Direction::Rtl,
            exact_core::style_ir::Direction::Ltr => Direction::Ltr,
        },
        ..Settings::default()
    };
    let refused = |_| CoreFault::MalformedStyle;
    drop(shaper);
    let mut shaper = LateShaper(Rc::new(RefCell::new(Some(own.clone()))));
    let prepared = Prepared::new(&items, &styles, settings, &mut shaper).map_err(refused)?;
    let mut lines = prepared.layout(&mut shaper, None);
    let trim = styles[0].properties.as_ref().map(|it| it.trim);
    let [over, under] = trim.unwrap_or_default();
    let top = over.zip(lines.first());
    let top = top.map_or(LayoutUnit::ZERO, |(over, first)| first.baseline - over);
    for line in &mut lines {
        line.block = line.block - top;
    }
    let last = lines[..most.min(lines.len())].last();
    let height = last.map_or(LayoutUnit::ZERO, |it| {
        it.block + under.map_or(it.height, |under| it.baseline + under)
    });
    Ok((lines, height, divided))
}

impl Lines {
    fn measured(
        &self,
        text: &str,
        font: MeasureFont<'_>,
        width: i32,
    ) -> Result<Measurement, CoreFault> {
        let most = match font.typography.map_or(0, |rows| rows.clamp) {
            0 => usize::MAX,
            most => most as usize,
        };
        let (lines, height, _) = lines_in(self, text, font, TextAlign::Start, width, most)?;
        let shown = lines.iter().take(most);
        let baseline = lines.first().map_or(0, |it| (it.block + it.baseline).raw());
        Ok(Measurement {
            width: shown.map(|line| line.used.raw()).max().unwrap_or(0),
            height: height.raw().max(0),
            baseline: baseline.clamp(0, height.raw().max(0)),
        })
    }
}

type Receipt = Result<(Measurement, Option<[f32; 3]>), CoreFault>;

impl TextMeasurer for Lines {
    fn receipt(&self, text: &str, font: MeasureFont<'_>, width: i32) -> Receipt {
        Ok((self.measured(text, font, width)?, None))
    }
    fn field_receipt(&self, multiline: bool, font: MeasureFont<'_>, width: i32) -> Receipt {
        self.receipt(FIELD_SAMPLES[usize::from(multiline)], font, width)
    }
    fn unwrapped(&self, text: &str, font: MeasureFont<'_>, available: i32) -> Receipt {
        self.receipt(text, font, available)
    }
    fn min_content(&self, text: &str, font: MeasureFont<'_>) -> Result<Measurement, CoreFault> {
        self.measured(text, font, 0)
    }
    fn point_geometry(&self) -> bool {
        true
    }
}

/// What a text that shrinks is measured by.
pub(super) fn measurer(shaper: &Shaped, breaks: Option<LabelBreaks>) -> Rc<RefCell<TextSource>> {
    let lines = Lines(shaper.clone(), breaks);
    Rc::new(RefCell::new(TextSource::custom(Box::new(lines))))
}

/// A text at the size that fits its box.
pub(super) struct Fitted {
    pub lines: Vec<LineRecord>,
    pub size: f32,
    pub runs: Option<Vec<OwnedTextRun>>,
}

impl CoreLayoutDriver {
    pub(super) fn fitted(
        &self,
        inline: &InlineState,
        id: SlotId,
        meta: &NodeMeta,
    ) -> Option<Fitted> {
        let [units, _] = crate::leaf::fit::settled(self, meta)?;
        let own = font_size(meta.kind, &meta.style);
        let font = match units {
            0 => own,
            _ => own.resized(units, meta.style.text.start),
        };
        let runs = self.text_runs.get(&id).filter(|runs| !runs.is_empty());
        let runs: Option<Vec<_>> = runs.map(|runs| match units {
            0 => runs.to_vec(),
            _ => runs
                .iter()
                .map(|run| run.shrunk(units, own.units))
                .collect(),
        });
        let key = meta.key?;
        let [width, _] = self.content_room(key)?;
        let fragment = self.job.accepted_fragment(key)?;
        let [left, top] = self.job.arena().with(fragment, |it| {
            [
                it.padding.left + it.border.left,
                it.padding.top + it.border.top,
            ]
        });
        let text =
            exact_core::style_ir::apply_text_transform(&meta.text, meta.style.text_transform());
        let typography = meta.style.measurement_typography();
        let measured = MeasureFont {
            size: font,
            typography: typography.as_ref(),
            runs: runs.as_deref(),
        };
        let align = text_align(&meta.style);
        let by = Lines(inline.shaper.clone(), inline.label_breaks);
        let (lines, _, divided) = lines_in(&by, &text, measured, align, width.raw(), 0).ok()?;
        let record = |line: Line| {
            // A right-to-left line that is too wide still begins at the right.
            let over = match meta.style.direction {
                exact_core::style_ir::Direction::Rtl => {
                    (width - line.origin - line.used).min(LayoutUnit::ZERO)
                }
                exact_core::style_ir::Direction::Ltr => LayoutUnit::ZERO,
            };
            let (left, top) = (left + over, top + line.block);
            LineRecord {
                bytes: line.bytes,
                source: line.source,
                origin: LayoutPoint {
                    x: left + line.origin,
                    y: top,
                },
                height: line.height,
                baseline: line.baseline,
                used: line.used,
                forced: line.forced,
                glyphs: line
                    .glyphs
                    .into_iter()
                    .map(|it| LineGlyph {
                        glyph: it.glyph,
                        face: it.font.0,
                        source: it.source,
                        position: LayoutPoint {
                            x: left + it.inline,
                            y: top + it.baseline,
                        },
                    })
                    .collect(),
                text_ranges: vec![],
                selection_extension: None,
                inline_extent: [LayoutUnit::ZERO; 2],
                atomics: vec![],
            }
        };
        let mut lines: Vec<_> = lines.into_iter().map(record).collect();
        if let Some(divided) = divided {
            let own: String = runs.iter().flatten().map(|run| &*run.text).collect();
            let own = runs.as_ref().map_or(&*text, |_| &own);
            hyphens::Added::between(divided.iter().map(|it| &**it), own).take_out(&mut lines);
        }
        Some(Fitted {
            lines,
            size: font.points(),
            runs,
        })
    }
}
