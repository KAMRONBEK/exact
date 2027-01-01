//! Text that shrinks to its box (`text-fit`, CSS Text 5 §8.2). The specification and browsers
//! shrink a line that does not wrap. Here a text that wraps shrinks too: to its longest word, its
//! `line-clamp` and the height of its box.
use super::{typographic, width_cache::TypographicLeaf, CoreLeaf};
use crate::{CoreLayoutDriver, NodeMeta};
use alloc::{boxed::Box, rc::Rc, string::String};
use core::cell::RefCell;
use exact_core::{
    layout_seam::{FontSize, LayoutDriver, LayoutKind, MeasureFont, OwnedTextRun},
    style_ir::{named::FontStart, ComputedStyle, TypographyRows},
};
use exact_layout::{LayoutUnit, LeafFailure, LeafMetrics, MeasureLeaf};
use exact_scene::text::line_offer;

/// A width grows almost evenly with the size, so these guesses in proportion usually find the
/// size. A host that rounds widths leaves the rest to halving.
const GUESSES: usize = 3;

/// The smallest size on the grid of 1/64 px that is not below this one. A hundredth of a step is
/// ignored: a percentage in 32 bits is that inexact.
fn grid_size(points: f64) -> i32 {
    (points * 64. + 0.99) as i32
}

type Runs = Rc<[OwnedTextRun]>;

/// The width and the height that a text has, in 1/64 px.
type Room = [i32; 2];

/// No limit to the height.
const ANY: i32 = i32::MAX;

/// A text at one size.
struct SizedText {
    drawn: TypographicLeaf,
    /// The text with the lines that a `line-clamp` can hide.
    whole: Option<TypographicLeaf>,
}

/// The text at the size that fits a room, or `None` where it fits at its own size.
type Smaller = Option<Rc<SizedText>>;

/// A text drawn at the largest size that fits its box, down to a limit.
/// Its parent sizes the box by the text at its own size.
struct FittingLeaf {
    own: SizedText,
    start: FontStart,
    /// The limit, in 1/64 px.
    least: i32,
    /// The minimum height and whether it includes the edges.
    minimum: Option<(i32, bool)>,
    /// The answers for the last width alone, and for the last width and height.
    shrunk: RefCell<[Option<(Room, Smaller)>; 2]>,
}

impl TypographicLeaf {
    fn units(&self) -> i32 {
        self.base.font.units
    }

    /// The width of the line where nothing limits it.
    fn line_width(&self) -> Result<i32, LeafFailure> {
        let font = MeasureFont {
            size: self.base.font,
            typography: self.typography.as_ref(),
            runs: self.runs.as_deref(),
        };
        let measurer = self.base.measurer.borrow();
        if self.base.reservation().is_some() {
            return Ok(self.base.words(&measurer, font)?.width);
        }
        let line = self.base.unwrapped(&measurer, font)?;
        if self.base.intrinsic.get().is_none() {
            self.base.intrinsic.set(Some((line, None)));
        }
        Ok(line.width)
    }
}

/// The height of all the lines at a width.
fn lines_at(text: &TypographicLeaf, width: i32) -> Result<i32, LeafFailure> {
    let width = LayoutUnit::from_raw(width);
    let lines = text.measure([Some(width), None])?;
    Ok(lines.contributions[1].max_content.raw())
}

impl SizedText {
    fn new(base: CoreLeaf, typography: Option<TypographyRows>, runs: Option<Runs>) -> Self {
        let text = |base, typography| TypographicLeaf {
            base,
            typography,
            runs: runs.clone(),
        };
        let whole = typography.filter(|rows| rows.clamp > 0).map(|rows| {
            let rows = TypographyRows { clamp: 0, ..rows };
            text(base.at(base.font), Some(rows))
        });
        Self {
            drawn: text(base, typography),
            whole,
        }
    }

    /// Whether every word stays on one line. `overflow-wrap` can allow a break inside a word.
    fn words_fit(&self, width: i32) -> Result<bool, LeafFailure> {
        let all = self.whole.as_ref().unwrap_or(&self.drawn);
        if all.typography.is_some_and(|rows| rows.overflow_wrap != 0) {
            return Ok(true);
        }
        let widths = all.measure([None; 2])?.contributions[0];
        let widest = match all.base.font.white_space() {
            // `pre` breaks no line at a space.
            2 => widths.max_content,
            _ => widths.min_content,
        };
        Ok(widest.raw() <= line_offer(width))
    }

    /// Whether the lines, broken at `width`, fit the line count and the room. The box is as high as
    /// the lines that its whole width shows.
    fn lines_fit(&self, width: i32, room: Room) -> Result<bool, LeafFailure> {
        let all = self.whole.as_ref().unwrap_or(&self.drawn);
        let lines = lines_at(all, width)?;
        Ok(lines <= line_offer(room[1])
            && (self.whole.is_none() || lines <= lines_at(&self.drawn, room[0])?))
    }
}

impl CoreLeaf {
    /// The same text in another font, not yet measured.
    fn at(&self, font: FontSize) -> Self {
        Self::with_natural(
            self.kind,
            self.text.clone(),
            self.reservation().map(Rc::from),
            font,
            None,
            None,
            self.measurer.clone(),
            self.asked.clone(),
        )
    }
}

impl FittingLeaf {
    fn resized(&self, units: i32) -> Rc<SizedText> {
        let own = &self.own.drawn;
        let font = own.base.font.resized(units, self.start);
        let from = own.base.font.units;
        let smaller = |runs: &Runs| runs.iter().map(|run| run.shrunk(units, from)).collect();
        let runs = own.runs.as_ref().map(smaller);
        Rc::new(SizedText::new(own.base.at(font), own.typography, runs))
    }

    fn fit(
        &self,
        width: i32,
        settled: Option<i32>,
        edges: LayoutUnit,
    ) -> Result<Smaller, LeafFailure> {
        let target = match self.minimum {
            Some((height, true)) => (height - edges.raw()).max(0),
            Some((height, false)) => height,
            None => ANY,
        };
        let height = settled.unwrap_or(target);
        // When the lines at the limit made the box taller, fitting to their own
        // height could enlarge the font again without changing the line count.
        if height > target {
            if let Some(text) = self.shrunk([width, target])? {
                if text.drawn.units() == self.least && lines_at(&text.drawn, width)? >= height {
                    return Ok(Some(text));
                }
            }
        }
        self.shrunk([width, height])
    }

    fn shrunk(&self, room: Room) -> Result<Smaller, LeafFailure> {
        let own = &self.own.drawn.base;
        let wraps = own.font.white_space() != 1;
        let room = [room[0], if wraps { room[1] } else { ANY }];
        let kept = usize::from(room[1] != ANY);
        if let Some((at, text)) = &self.shrunk.borrow()[kept] {
            if *at == room {
                return Ok(text.clone());
            }
        }
        // A terminal cell has one size.
        if !own.measurer.borrow().point_geometry() {
            return Ok(None);
        }
        // An authored size between two steps of the grid is too large, and the step below may fit.
        let size = grid_size(own.font.points().into());
        let text = if wraps {
            self.shrunk_lines(size, room)?
        } else {
            self.shrunk_line(size, room[0])?
        };
        self.shrunk.borrow_mut()[kept] = Some((room, text.clone()));
        Ok(text)
    }

    /// Halving finds a size that fits while the next one does not. For a limit of half of 32 px,
    /// that is 11 sizes. Each takes one measurement of the text and another with its `line-clamp`,
    /// and one more where the longest word is too wide at the authored size.
    fn shrunk_lines(&self, own: i32, room: Room) -> Result<Smaller, LeafFailure> {
        let width = room[0];
        // A line at its own size may use the extra unit of `line_offer`. One at a smaller size
        // stays inside the box, so a host never breaks it again where it draws the text.
        let inside = (width - 1).max(0);
        // The width alone gives a size that the height can only make smaller.
        let wide = match room[1] {
            ANY => None,
            _ => self.shrunk([width, ANY])?,
        };
        let words = self.own.words_fit(width)?;
        let mut over = match &wide {
            Some(text) if text.lines_fit(inside, room)? => return Ok(wide),
            Some(text) => text.drawn.units(),
            None if words && self.own.lines_fit(width, room)? => return Ok(None),
            None => own,
        };
        if self.least >= over {
            return Ok(wide);
        }
        let fits = |text: &SizedText| {
            Ok((words || text.words_fit(inside)?) && text.lines_fit(inside, room)?)
        };
        let mut best = self.resized(self.least);
        if fits(&best)? {
            while over - best.drawn.units() > 1 {
                let guess = self.resized((over + best.drawn.units()) / 2);
                if fits(&guess)? {
                    best = guess;
                } else {
                    over = guess.drawn.units();
                }
            }
        }
        Ok(Some(best))
    }

    fn shrunk_line(&self, own: i32, width: i32) -> Result<Smaller, LeafFailure> {
        let mut over = (own, self.own.drawn.line_width()?);
        if over.1 <= line_offer(width) || self.least >= over.0 {
            return Ok(None);
        }
        // The extra unit of `line_offer` is for a line at its own size. A smaller one stays inside
        // the box, so a host that draws in whole pixels never cuts it off.
        let mut best = self.resized(self.least);
        let mut line = best.drawn.line_width()?;
        for turn in 0.. {
            let size = best.drawn.units();
            let steps = i64::from(over.0) - i64::from(size);
            if line > width || steps < 2 {
                break;
            }
            let step = if turn < GUESSES {
                let room = i64::from(width) - i64::from(line);
                (room * steps / (i64::from(over.1) - i64::from(line))).clamp(1, steps - 1)
            } else {
                steps / 2
            };
            let guess = self.resized(size + step as i32);
            let guessed = guess.drawn.line_width()?;
            if guessed <= width {
                (best, line) = (guess, guessed);
            } else {
                over = (guess.drawn.units(), guessed);
            }
        }
        Ok(Some(best))
    }
}

impl MeasureLeaf for FittingLeaf {
    fn text_can_overflow(&self) -> bool {
        self.own.drawn.text_can_overflow()
    }
    fn first_line(&self) -> i32 {
        self.own.drawn.first_line()
    }
    fn natural_block_is_final(&self) -> bool {
        // The same content width can have different padding in a wider parent.
        !matches!(self.minimum, Some((_, true))) && self.own.drawn.natural_block_is_final()
    }
    fn baseline_stays_in_box(&self) -> bool {
        self.own.drawn.baseline_stays_in_box()
    }
    #[cfg(any(not(exact_core_product), exact_geometry_observers))]
    fn cuts_text(
        &self,
        room: [LayoutUnit; 2],
        edges: LayoutUnit,
        ellipsis: bool,
    ) -> Result<bool, LeafFailure> {
        let shrunk = self.fit(room[0].raw(), Some(room[1].raw()), edges)?;
        let text = shrunk.as_deref().unwrap_or(&self.own);
        text.drawn.cuts_text(room, edges, ellipsis)
    }
    fn measure(&self, known: [Option<LayoutUnit>; 2]) -> Result<LeafMetrics, LeafFailure> {
        self.measure_with_edges(known, LayoutUnit::ZERO)
    }
    fn measure_with_edges(
        &self,
        known: [Option<LayoutUnit>; 2],
        edges: LayoutUnit,
    ) -> Result<LeafMetrics, LeafFailure> {
        let asked = &self.own.drawn.base.asked;
        // The settled box can be taller when the parent assigns extra space.
        let height = asked.height.take();
        let shrunk = match known[0] {
            Some(width) => self.fit(width.raw(), height, edges)?,
            None => None,
        };
        let Some(text) = shrunk else {
            return self.own.drawn.measure(known);
        };
        let metrics = text.drawn.measure(known)?;
        asked
            .shrunk
            .set([text.drawn.units(), text.drawn.first_line()]);
        Ok(metrics)
    }
}

/// The size of a text in its settled box, or 0 for its own size, and its first baseline there.
/// `None` without the driver that shrinks texts: a style's `text-fit` then changes nothing.
pub(crate) fn settled(driver: &CoreLayoutDriver, meta: &NodeMeta) -> Option<[i32; 2]> {
    driver.typography.as_ref().and(meta.style.text_fit())?;
    let key = meta.key?;
    let leaf = driver.job.tree().measured_leaf(key)?;
    let [width, height] = driver.content_room(key)?;
    // The leaf keeps the text it measured in this box.
    driver.asked.shrunk.set([0; 2]);
    driver.asked.height.set(Some(height.raw()));
    let measured = leaf.measure_with_edges([Some(width), None], meta.size.height - height);
    driver.asked.height.set(None);
    measured.ok()?;
    let shrunk = driver.asked.shrunk.take();
    Some(match shrunk {
        [0, _] => [0, leaf.first_line()],
        line => line,
    })
}

fn attach(base: CoreLeaf, style: &ComputedStyle) -> Rc<dyn MeasureLeaf> {
    let typography = style.measurement_typography();
    shrinking(base, typography, None, style).unwrap_or_else(|base| typographic(base, style))
}

/// The text as one that shrinks to its box, or its leaf again if its style does not ask for that.
pub(super) fn shrinking(
    base: CoreLeaf,
    typography: Option<TypographyRows>,
    runs: Option<Runs>,
    style: &ComputedStyle,
) -> Result<Rc<dyn MeasureLeaf>, CoreLeaf> {
    let limit = style.text_fit().filter(|_| {
        matches!(base.kind, LayoutKind::Text | LayoutKind::AbsentText) && !base.font.is_markdown()
    });
    let Some(limit) = limit else {
        return Err(base);
    };
    let least = f64::from(base.font.points()) * f64::from(limit) / 100.;
    Ok(Rc::new(FittingLeaf {
        own: SizedText::new(base, typography, runs),
        start: style.text.start,
        least: grid_size(least),
        minimum: style.text_fit_minimum(),
        shrunk: Default::default(),
    }))
}

/// Select the text measurement of a product that declares `text-fit`, with its typography.
pub fn with_text_fit(driver: Box<dyn LayoutDriver>) -> Result<Box<dyn LayoutDriver>, String> {
    super::with(driver, attach)
}

#[cfg(test)]
#[path = "fit_tests.rs"]
mod tests;
