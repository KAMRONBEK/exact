//! A line of text that shrinks to its box (`text-fit`, CSS Text 5 §8.2).
use super::{typographic, width_cache::TypographicLeaf, CoreLeaf};
use crate::{CoreLayoutDriver, NodeMeta};
use alloc::{boxed::Box, rc::Rc, string::String};
use core::cell::RefCell;
use exact_core::{
    layout_seam::{LayoutDriver, LayoutKind, MeasureFont},
    style_ir::{named::FontStart, ComputedStyle},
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

/// A text that does not wrap, drawn at the largest size that fits its box, down to a limit.
/// Its parent sizes the box by the text at its own size.
struct FittingLeaf {
    own: TypographicLeaf,
    start: FontStart,
    /// The limit, in 1/64 px.
    least: i32,
    /// The last width the text was too wide for, and the text at the size that fits it.
    shrunk: RefCell<Option<(i32, Rc<TypographicLeaf>)>>,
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
            runs: None,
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

impl FittingLeaf {
    fn resized(&self, units: i32) -> Rc<TypographicLeaf> {
        let own = &self.own.base;
        Rc::new(TypographicLeaf {
            base: CoreLeaf::with_natural(
                own.kind,
                own.text.clone(),
                own.reservation().map(Rc::from),
                own.font.resized(units, self.start),
                None,
                None,
                own.measurer.clone(),
                own.asked.clone(),
            ),
            typography: self.own.typography,
            runs: None,
        })
    }

    /// The smaller text to draw in this width, or `None` where the text fits at its own size.
    fn shrunk(&self, width: i32) -> Result<Option<Rc<TypographicLeaf>>, LeafFailure> {
        if let Some((at, text)) = &*self.shrunk.borrow() {
            if *at == width {
                return Ok(Some(text.clone()));
            }
        }
        // A terminal cell has one size.
        if !self.own.base.measurer.borrow().point_geometry() {
            return Ok(None);
        }
        let offer = line_offer(width);
        // An authored size between two steps of the grid is too large, and the step below may fit.
        let own = grid_size(self.own.base.font.points().into());
        let mut over = (own, self.own.line_width()?);
        if over.1 <= offer || self.least >= over.0 {
            return Ok(None);
        }
        let mut best = self.resized(self.least);
        let mut line = best.line_width()?;
        for turn in 0.. {
            let size = best.units();
            let steps = i64::from(over.0) - i64::from(size);
            if line > offer || steps < 2 {
                break;
            }
            let step = if turn < GUESSES {
                let room = i64::from(offer) - i64::from(line);
                (room * steps / (i64::from(over.1) - i64::from(line))).clamp(1, steps - 1)
            } else {
                steps / 2
            };
            let guess = self.resized(size + step as i32);
            let width = guess.line_width()?;
            if width <= offer {
                (best, line) = (guess, width);
            } else {
                over = (guess.units(), width);
            }
        }
        *self.shrunk.borrow_mut() = Some((width, best.clone()));
        Ok(Some(best))
    }
}

impl MeasureLeaf for FittingLeaf {
    fn text_can_overflow(&self) -> bool {
        self.own.text_can_overflow()
    }
    fn first_line(&self) -> i32 {
        self.own.first_line()
    }
    fn natural_block_is_final(&self) -> bool {
        self.own.natural_block_is_final()
    }
    fn baseline_stays_in_box(&self) -> bool {
        self.own.baseline_stays_in_box()
    }
    fn measure(&self, known: [Option<LayoutUnit>; 2]) -> Result<LeafMetrics, LeafFailure> {
        let shrunk = match known[0] {
            Some(width) => self.shrunk(width.raw())?,
            None => None,
        };
        let Some(text) = shrunk else {
            return self.own.measure(known);
        };
        let metrics = text.measure(known)?;
        let line = [text.units(), text.first_line()];
        self.own.base.measurer.borrow().shrunk.set(Some(line));
        Ok(metrics)
    }
}

/// The size of a text in its settled box, or 0 for its own size, and its first baseline there.
pub(crate) fn settled(driver: &CoreLayoutDriver, meta: &NodeMeta) -> Option<[i32; 2]> {
    meta.style.text_fit()?;
    let key = meta.key?;
    let fragment = driver.job.accepted_fragment(key)?;
    let width = driver.job.arena().with(fragment, |f| {
        let edges = [
            f.padding.left,
            f.padding.right,
            f.border.left,
            f.border.right,
        ];
        edges
            .into_iter()
            .fold(f.size.width, |width, edge| width - edge)
    });
    let leaf = driver.job.tree().measured_leaf(key)?;
    // The leaf keeps the text it measured at this width.
    driver.measurer.borrow().shrunk.set(None);
    leaf.measure([Some(width.max(LayoutUnit::ZERO)), None])
        .ok()?;
    let shrunk = driver.measurer.borrow().shrunk.take();
    Some(shrunk.unwrap_or_else(|| [0, leaf.first_line()]))
}

fn attach(base: CoreLeaf, style: &ComputedStyle) -> Rc<dyn MeasureLeaf> {
    let limit = style.text_fit().filter(|_| {
        matches!(base.kind, LayoutKind::Text | LayoutKind::AbsentText) && !base.font.is_markdown()
    });
    let Some(limit) = limit else {
        return typographic(base, style);
    };
    let least = f64::from(base.font.points()) * f64::from(limit) / 100.;
    Rc::new(FittingLeaf {
        own: TypographicLeaf {
            base,
            typography: style.measurement_typography(),
            runs: None,
        },
        start: style.text.start,
        least: grid_size(least),
        shrunk: RefCell::new(None),
    })
}

/// Select the text measurement of a product that declares `text-fit`, with its typography.
pub fn with_text_fit(driver: Box<dyn LayoutDriver>) -> Result<Box<dyn LayoutDriver>, String> {
    super::with(driver, attach)
}

#[cfg(test)]
#[path = "fit_tests.rs"]
mod tests;
