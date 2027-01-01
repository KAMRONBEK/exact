//! Texts that were lowered once and are kept, as most of a page is when a list brings a row.
use crate::{Glyph, Item, Outlined, Page, Pictures, Quad, QuickMap, Scheme, quick::Quick};
use exact_painted::Drawing;
use exact_scene::exgl::ExglDocument;
use std::{
    cell::RefCell,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

/// After how many pages a text that none of them had is forgotten.
const KEPT: u32 = 64;

/// The letters of one text and the lines under and through them. The group of each
/// is that of the [`Lettered`] which shows them.
#[derive(Clone, Debug)]
pub struct Letters {
    /// No others have this number.
    pub(crate) number: u64,
    /// In paint order: a glyph, an outline, or the index of a quad below.
    pub(crate) items: Vec<Item>,
    pub(crate) quads: Vec<Quad>,
}

impl Letters {
    /// The colour of each letter and line in turn.
    pub fn colours(&self) -> Vec<[u8; 4]> {
        let colours = self.items.iter().filter_map(|item| match item {
            Item::Glyph(glyph) => Some(glyph.colour),
            Item::Outlined(outlined) => Some(outlined.colour),
            Item::Quad(nth) => Some(self.quads[*nth as usize].colour),
            _ => None,
        });
        colours.collect()
    }
}

impl PartialEq for Letters {
    fn eq(&self, other: &Self) -> bool {
        let all = |of: &Self| (of.items.clone(), of.quads.clone());
        self.number == other.number || all(self) == all(other)
    }
}

/// A text on a page.
#[derive(Clone, Debug, PartialEq)]
pub struct Lettered {
    pub letters: Arc<Letters>,
    /// The index of its group in the page.
    pub group: u32,
}

struct Known {
    lines: Arc<ExglDocument>,
    /// What else the letters depend on.
    name: u64,
    letters: Arc<Letters>,
    /// The last page that had them.
    page: u32,
}

#[derive(Default)]
pub(crate) struct Texts {
    /// By node, so that a text whose lines change on every page is kept once.
    known: QuickMap<u32, Known>,
    pages: u32,
}

thread_local! {
    static LOWERED: RefCell<Texts> = RefCell::default();
}

pub(crate) fn swap(texts: &mut Texts) {
    LOWERED.with_borrow_mut(|lowered| std::mem::swap(lowered, texts));
}

/// Lets go of the texts that this thread keeps for its next page.
pub(crate) fn forget() {
    LOWERED.take();
}

/// Begins a page.
pub(crate) fn begin() {
    LOWERED.with_borrow_mut(|texts| {
        texts.pages = texts.pages.wrapping_add(1);
        let pages = texts.pages;
        if pages.is_multiple_of(KEPT) {
            texts
                .known
                .retain(|_, known| pages.wrapping_sub(known.page) < KEPT);
        }
    });
}

/// What the letters of a text depend on besides its lines. None when it has a blur or lines with a look of their
/// own, or when it or something around it casts a shadow, which is made of each letter.
pub(crate) fn name(
    drawing: &Drawing,
    pictures: &Pictures,
    corner: [f32; 2],
    colour: u32,
    how: (f32, Scheme),
) -> Option<u64> {
    let first = drawing.faded.as_ref();
    let mut faded = std::iter::successors(first, |faded| faded.around.as_ref());
    if faded.any(|faded| !faded.casts.is_empty()) {
        return None;
    }
    let mut inks = vec![];
    if let Some(decor) = drawing.decor.as_deref() {
        let has_lines = !decor.lines.is_empty() || decor.stroke.is_some();
        if decor.text.is_some() || decor.blur > 0. || has_lines {
            return None;
        }
        let ink = |ink: &exact_painted::Ink| (ink.end, ink.number, ink.colour);
        inks.extend(decor.inks.iter().map(ink));
    }
    let (scale, scheme) = how;
    let at = corner.map(f32::to_bits);
    let how = (scale.to_bits(), scheme as u8, pictures.renewed());
    Some(Quick::of((at, how, colour, inks)))
}

/// Shows a text as it was lowered before. Says whether it was.
pub(crate) fn again(
    node: u32,
    lines: &Arc<ExglDocument>,
    name: u64,
    group: u32,
    out: &mut Page,
) -> bool {
    let known = LOWERED.with_borrow_mut(|texts| {
        let known = texts.known.get_mut(&node)?;
        known.page = texts.pages;
        let same = known.name == name && Arc::ptr_eq(&known.lines, lines);
        same.then(|| known.letters.clone())
    });
    let shown = known.is_some();
    known
        .into_iter()
        .for_each(|letters| out.push_letters(letters, group));
    shown
}

/// Keeps what a text added to the page, if that is no more than letters and lines. `before` is how many items
/// and quads the page had.
pub(crate) fn keep(
    node: u32,
    lines: &Arc<ExglDocument>,
    name: u64,
    group: u32,
    before: [usize; 2],
    out: &mut Page,
) {
    static NUMBERS: AtomicU64 = AtomicU64::new(0);
    let [first, quads] = before;
    let is_kept = |item: &Item| matches!(item, Item::Glyph(_) | Item::Outlined(_) | Item::Quad(_));
    if !out.items[first..].iter().all(is_kept) {
        return;
    }
    let items = out.items.drain(first..).map(|item| match item {
        Item::Glyph(glyph) => Item::Glyph(Glyph { group: 0, ..glyph }),
        Item::Outlined(it) => Item::Outlined(Outlined { group: 0, ..it }),
        Item::Quad(nth) => Item::Quad(nth - quads as u32),
        other => other,
    });
    let own = out.quads.drain(quads..);
    let letters = Arc::new(Letters {
        number: NUMBERS.fetch_add(1, Ordering::Relaxed),
        items: items.collect(),
        quads: own.map(|quad| Quad { group: 0, ..quad }).collect(),
    });
    LOWERED.with_borrow_mut(|texts| {
        let known = Known {
            lines: lines.clone(),
            name,
            letters: letters.clone(),
            page: texts.pages,
        };
        texts.known.insert(node, known);
    });
    out.push_letters(letters, group);
}

#[cfg(test)]
impl Page {
    /// The same with each letter and line of its texts by itself.
    pub(crate) fn spelled(mut self) -> Self {
        assert!(self.fades.is_empty() && self.apart.is_empty() && self.changes.is_empty());
        for item in std::mem::take(&mut self.items) {
            let Item::Letters(index) = item else {
                self.items.push(item);
                continue;
            };
            let Lettered { letters, group } = self.texts[index as usize].clone();
            for item in &letters.items {
                match item {
                    Item::Quad(nth) => self.push_quad(Quad {
                        group,
                        ..letters.quads[*nth as usize]
                    }),
                    Item::Glyph(it) => self.items.push(Item::Glyph(Glyph { group, ..*it })),
                    Item::Outlined(it) => self.items.push(Item::Outlined(Outlined {
                        group,
                        ..it.clone()
                    })),
                    other => panic!("{other:?} in a text that is kept"),
                }
            }
        }
        self.texts.clear();
        self
    }
}

#[cfg(test)]
#[path = "runs_tests.rs"]
mod tests;
