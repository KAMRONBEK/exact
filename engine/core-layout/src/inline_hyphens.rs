//! The words that the host divides (`hyphens: auto`), where the engine's lines show every text. The
//! engine breaks a word at a soft hyphen, so its text has one wherever a word may be divided. They
//! are its own: what the lines say of the text is without them.
use super::*;
use exact_core::{layout_seam::OwnedTextRun, style_ir::Language};

/// Where a word of a language may be divided, in bytes. An empty tag is the device's language.
pub type Divide = fn(word: &str, language: &str) -> Vec<usize>;

/// Whether a text can ask for its words to be divided.
pub const DIVIDES_WORDS: bool = cfg!(exact_hyphens);

/// What the host does for the texts whose `hyphens` has a value.
#[derive(Clone, Copy)]
pub struct LabelBreaks {
    pub value: u16,
    /// Asked for the engine's lines. Without it the host lays such a text out.
    pub divide: Option<Divide>,
}

const SOFT: char = '\u{ad}';
/// A shorter word stays whole, as in browsers (CSS Text 4, `hyphenate-limit-chars`).
const SHORTEST: usize = 5;

/// What divides the words of a text, if they are divided.
pub(super) fn dividing(breaks: Option<LabelBreaks>, rows: &TypographyRows) -> Option<Divide> {
    let asked = |it: &LabelBreaks| u16::from(rows.hyphens) == it.value + 1;
    breaks.filter(|it| DIVIDES_WORDS && asked(it))?.divide
}

/// Whether a word goes on with this character.
fn is_letter(ch: char) -> bool {
    ch.is_alphabetic() || ch == SOFT
}

/// `text` with soft hyphens. A word stays whole that goes on before or after the text, or that has
/// soft hyphens of its own (CSS Text 3 §6.1).
fn divided(
    text: &str,
    [before, after]: [bool; 2],
    (divide, language): (Divide, Language),
) -> String {
    let language = exact_schema::Language::from_bytes(language.bytes());
    let mut out = String::with_capacity(text.len() + text.len() / 4);
    let mut rest = text;
    while !rest.is_empty() {
        let (gap, word) = rest.split_at(rest.find(is_letter).unwrap_or(rest.len()));
        out.push_str(gap);
        let end = word.find(|ch| !is_letter(ch)).unwrap_or(word.len());
        let (word, next) = word.split_at(end);
        let whole = before && out.is_empty()
            || after && next.is_empty()
            || word.contains(SOFT)
            || word.chars().count() < SHORTEST;
        let mut from = 0;
        if !whole {
            for at in divide(word, language.tag()) {
                out.push_str(&word[from..at]);
                out.push(SOFT);
                from = at;
            }
        }
        out.push_str(&word[from..]);
        rest = next;
    }
    out
}

pub(super) fn divided_text(text: &str, by: (Divide, Language)) -> String {
    divided(text, [false; 2], by)
}

pub(super) fn divided_runs(runs: &[OwnedTextRun], divide: Divide) -> Vec<String> {
    let joins = |ch: Option<char>| ch.is_some_and(is_letter);
    let run = |(at, run): (usize, &OwnedTextRun)| {
        // An empty run ends no word.
        let mut others = runs[..at].iter().rev();
        let before = others.find_map(|it| it.text.chars().last());
        let after = runs[at + 1..].iter().find_map(|it| it.text.chars().next());
        divided(
            laid_text(run),
            [joins(before), joins(after)],
            (divide, run.language),
        )
    };
    runs.iter().enumerate().map(run).collect()
}

/// Where the engine's text has a soft hyphen that the shown one does not.
pub(super) struct Added(Vec<usize>);

impl Added {
    pub(super) fn between<'a>(laid: impl Iterator<Item = &'a str>, shown: &str) -> Self {
        let (mut shown, mut at) = (shown.chars().peekable(), 0);
        let mut added = vec![];
        for ch in laid.flat_map(str::chars) {
            if ch == SOFT && shown.peek() != Some(&SOFT) {
                added.push(at);
            } else {
                shown.next();
            }
            at += ch.len_utf8();
        }
        Self(added)
    }

    /// Makes lines of the engine's text lines of the shown one.
    pub(super) fn take_out(&self, lines: &mut [LineRecord]) {
        for line in lines {
            self.shown(&mut line.source);
            for glyph in &mut line.glyphs {
                self.shown(&mut glyph.source);
            }
        }
    }

    fn shown(&self, part: &mut Range<usize>) {
        for at in [&mut part.start, &mut part.end] {
            *at -= self.0.partition_point(|hyphen| *hyphen < *at) * SOFT.len_utf8();
        }
    }
}

impl CoreLayoutDriver {
    pub(crate) fn dividing(&self, style: &ComputedStyle) -> Option<(Divide, Language)> {
        let breaks = self.inline.as_ref()?.label_breaks;
        let rows = breaks.map(|_| style.typography())?;
        Some((dividing(breaks, &rows)?, rows.language))
    }

    /// The text that the engine breaks into lines, in its runs.
    pub(crate) fn laid(&self, id: SlotId, key: NodeKey) -> impl Iterator<Item = &str> {
        let inline = self.inline.as_ref();
        let runs = inline.and_then(|it| it.run_children.get(&id));
        let keys = core::iter::once(key).chain(runs.into_iter().flatten().copied());
        keys.map(|key| self.job.tree().text(key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_divided_unless_it_is_short_or_has_its_own_hyphens_or_goes_on() {
        let half: Divide = |word, _| vec![word.len() / 2];
        let of = |text, joins| divided(text, joins, (half, Language::default())).replace(SOFT, "-");
        assert_eq!(
            of("A longer word, café", [false; 2]),
            "A lon-ger word, café"
        );
        assert_eq!(of("lon\u{ad}gest number", [false; 2]), "lon-gest num-ber");
        assert_eq!(
            of("number number number", [true; 2]),
            "number num-ber number"
        );
    }

    #[test]
    fn a_word_goes_on_after_an_empty_run_and_in_a_hyphen() {
        let half: Divide = |word, _| vec![word.len() / 2];
        let run = |text: &str| OwnedTextRun {
            text: text.into(),
            ..Default::default()
        };
        let runs = ["number", "", "number", " number"].map(run);
        assert_eq!(
            divided_runs(&runs, half),
            ["number", "", "number", " num\u{ad}ber"]
        );
        let runs = ["number", "\u{ad}"].map(run);
        assert_eq!(divided_runs(&runs, half), ["number", "\u{ad}"]);
    }

    #[test]
    fn only_the_hyphens_of_the_engine_are_taken_out() {
        let added = Added::between(
            ["lon\u{ad}gest n", "um\u{ad}ber"].into_iter(),
            "lon\u{ad}gest number",
        );
        let shown = |mut part: Range<usize>| {
            added.shown(&mut part);
            part
        };
        assert_eq!(added.0, [13]);
        // The own hyphen, the letter before the added one, that one, and the letter after it.
        assert_eq!([3..5, 12..13].map(shown), [3..5, 12..13]);
        assert_eq!([13..15, 15..16].map(shown), [13..13, 13..14]);
    }
}
