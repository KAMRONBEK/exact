//! One field that a person and the app both write (LLP 1271.002 D3).
//!
//! [`Draft`] stays with the editor and [`Ledger`] with the engine. An edit
//! carries the whole text and the last app write its author had seen, so
//! neither side has to agree on positions with the other.
use crate::{Edit, Field};
use std::ops::Range;

/// What the editor sends. The text can be a password, so it has no Debug form.
#[derive(Clone, PartialEq, Eq)]
pub struct Sent {
    pub field: Field,
    pub revision: u64,
    pub serial: u64,
    pub text: String,
    /// The end of the last change, in UTF-16 units. The editor leaves its caret there.
    pub caret: usize,
}

/// What the engine answers after each turn that involved the field.
#[derive(Clone, PartialEq, Eq)]
pub struct Published {
    pub text: String,
    /// The last edit the app took.
    pub applied: u64,
    /// The last edit that was dropped because the field was locked.
    pub dropped: u64,
    /// How many times the app has written the field itself.
    pub serial: u64,
    /// The edits of the pastes that the app kept out, until the editor has seen them.
    pub refused: Vec<u64>,
}

/// A change measured from the end, where it still applies after the text
/// before it is replaced. All lengths are UTF-16 units.
#[derive(Clone)]
struct Splice {
    /// The edit that sent this change last. A repeated change has a new one.
    revision: u64,
    /// The edit that sent it first, or the newest of them for a joined composition.
    made: u64,
    suffix: usize,
    removed: usize,
    inserted: String,
    marked: bool,
    /// The edit that first held this paste, if the app hears about it.
    paste: Option<u64>,
}

/// The text and the selection that a paste replaced.
struct Before {
    paste: u64,
    text: Vec<u16>,
    selection: Range<usize>,
}

/// The editor's record of the changes the app has not taken yet.
pub struct Draft {
    field: Field,
    text: Vec<u16>,
    revision: u64,
    /// The last edit that the app took. A refused or dropped edit leaves `revision` above it.
    applied: u64,
    serial: u64,
    waiting: Vec<Splice>,
    /// Before the newest paste, until the person changes the text again.
    before: Option<Before>,
    /// The edit that Enter sent, until the app has taken it.
    submitted: Option<u64>,
}

/// The app's text, with the person's later changes made again on top of it.
#[derive(PartialEq, Eq)]
pub struct Written {
    pub text: String,
    /// The caret's place after the last repeated change, or the end.
    pub caret: usize,
    /// Set when a change was repeated. Send it as the newest edit.
    pub sent: Option<Sent>,
    /// The app wrote the field before it saw the text that Enter sent. Submit
    /// again after `sent`.
    pub submit: bool,
    /// The selection before a paste, when the app kept that paste out and nothing else changed.
    pub restored: Option<Range<usize>>,
}

impl Draft {
    pub fn new(field: Field, published: &Published) -> Self {
        Self {
            field,
            text: published.text.encode_utf16().collect(),
            revision: published.applied.max(published.dropped),
            applied: published.applied,
            serial: published.serial,
            waiting: Vec::new(),
            before: None,
            submitted: None,
        }
    }

    pub fn field(&self) -> Field {
        self.field
    }

    /// Send the text. The answer is the edit that the app must have taken first.
    pub fn submit(&mut self) -> u64 {
        let last = if self.waits() {
            self.revision
        } else {
            self.applied
        };
        self.submitted = Some(last);
        last
    }

    /// The last app write this draft has taken.
    pub fn serial(&self) -> u64 {
        self.serial
    }

    /// Whether the app's answer only keeps out the newest paste. The field then keeps its place.
    pub fn restores(&self, published: &Published) -> bool {
        let refused = |paste| published.refused.contains(&paste);
        self.before.as_ref().is_some_and(|before| {
            refused(before.paste)
                && before
                    .text
                    .iter()
                    .copied()
                    .eq(published.text.encode_utf16())
                && self
                    .waiting
                    .iter()
                    .all(|s| s.revision <= published.applied || s.paste.is_some_and(refused))
        })
    }

    /// Whether the app has yet to take an edit.
    pub fn waits(&self) -> bool {
        !self.waiting.is_empty()
    }

    pub fn text(&self) -> String {
        String::from_utf16_lossy(&self.text)
    }

    /// Record one change of the text the editor shows, in UTF-16 units.
    pub fn edit(&mut self, replaced: Range<usize>, inserted: &str) -> Sent {
        self.splice(replaced, inserted.into(), false)
    }

    /// Retain marked updates separately until the app says which it took.
    pub fn record(&mut self, edit: Edit) -> Sent {
        self.splice(edit.replaced, edit.inserted, edit.composing)
    }

    /// Record a paste that the app hears about and can keep out.
    pub fn paste(&mut self, edit: Edit) -> Sent {
        let (text, selection) = (self.text.clone(), edit.replaced.clone());
        let sent = self.record(edit);
        let paste = sent.revision;
        self.waiting.last_mut().expect("the paste").paste = Some(paste);
        self.before = Some(Before {
            paste,
            text,
            selection,
        });
        sent
    }

    fn splice(&mut self, replaced: Range<usize>, inserted: String, marked: bool) -> Sent {
        self.revision += 1;
        self.before = None;
        let suffix = self.text.len() - replaced.end;
        let removed = replaced.len();
        self.text.splice(replaced, inserted.encode_utf16());
        self.waiting.push(Splice {
            revision: self.revision,
            made: self.revision,
            suffix,
            removed,
            inserted,
            marked,
            paste: None,
        });
        self.sent()
    }

    fn sent(&self) -> Sent {
        Sent {
            field: self.field,
            revision: self.revision,
            serial: self.serial,
            text: self.text(),
            caret: self.text.len() - self.waiting.last().map_or(0, |last| last.suffix),
        }
    }

    /// Leave out a refused paste or a dropped change. The later changes were made around its text,
    /// and each keeps what it did to the rest. What it replaced is there again, and only a
    /// change that took text on both sides of it takes it too.
    fn forget(&mut self, at: usize) {
        let gone = self.waiting.remove(at);
        // Where its text stands, from the end. False marks what was typed inside it.
        let mut from = gone.suffix;
        let mut pasted = vec![true; units(&gone.inserted)];
        let mut restored = gone.removed;
        for next in &mut self.waiting[at..] {
            let (low, high) = (next.suffix, next.suffix + next.removed);
            let inserted = units(&next.inserted);
            if high <= from {
                from = low + inserted + (from - high);
                continue;
            }
            let to = from + pasted.len();
            let inside = low.clamp(from, to) - from..high.min(to) - from;
            let count = |part: &[bool]| part.iter().filter(|p| **p).count();
            let (below, cut) = (
                count(&pasted[..inside.start]),
                count(&pasted[inside.clone()]),
            );
            next.suffix -= below;
            next.removed -= cut;
            if low >= to || high > to {
                // The restored text stands after this change, or inside what it took.
                if low >= from && cut == inside.len() {
                    next.suffix += restored;
                } else {
                    next.removed += restored;
                    restored = 0;
                }
                pasted.truncate(inside.start);
            } else if low <= from {
                pasted.drain(inside);
                from = low + inserted;
            } else {
                pasted.splice(inside, std::iter::repeat_n(false, inserted));
            }
        }
    }

    /// Take the engine's answer. Some means the app wrote the field.
    ///
    /// Hold the newest answer during a composition and give it when that ends.
    pub fn receive(&mut self, published: &Published, limit: usize) -> Option<Written> {
        self.applied = published.applied;
        self.waiting.retain(|s| s.revision > published.applied);
        while let Some(at) = self
            .waiting
            .iter()
            .position(|s| s.made <= published.dropped)
        {
            self.forget(at);
        }
        let waiting = &self.waiting;
        self.submitted = self
            .submitted
            .filter(|&at| waiting.iter().any(|s| s.revision == at));
        if published.serial <= self.serial {
            return None;
        }
        self.serial = published.serial;
        let restores = self.restores(published);
        let restored = self.before.take().filter(|_| restores);
        for &paste in &published.refused {
            if let Some(at) = self.waiting.iter().position(|s| s.paste == Some(paste)) {
                self.forget(at);
            }
        }
        let text = &mut self.text;
        text.clear();
        text.extend(published.text.encode_utf16());
        let limit = limit.max(text.len());
        let mut caret = text.len();
        // Text typed after Enter belongs to the next submit.
        let submit = self.submitted.take() == Some(self.revision);
        self.revision += u64::from(!self.waiting.is_empty());
        self.submitted = submit.then_some(self.revision);
        // Fit one prefix of the composition. A trim at commit belongs
        // to the marked insertion and cannot delete the app's text.
        self.waiting.dedup_by(|next, previous| {
            if !previous.marked
                || previous.suffix != next.suffix
                || (!next.marked && next.removed == 0)
                || next.paste.is_some()
            {
                return false;
            }
            let mut left = next.removed;
            while left > 0 {
                let Some(ch) = previous.inserted.pop() else {
                    break;
                };
                left -= ch.len_utf16();
            }
            previous.removed += left;
            previous.inserted.push_str(&next.inserted);
            previous.marked = next.marked;
            previous.made = next.made;
            true
        });
        for splice in &mut self.waiting {
            let end = boundary(text, text.len().saturating_sub(splice.suffix));
            let mut start = boundary(text, end.saturating_sub(splice.removed));
            let room = limit - (text.len() - (end - start));
            if let Ok((prefix, _)) = crate::Document::prefix(&splice.inserted, room) {
                splice.inserted.truncate(prefix.len());
            } else {
                splice.inserted.clear();
                start = end;
            }
            splice.marked = false;
            splice.suffix = text.len() - end;
            splice.removed = end - start;
            splice.revision = self.revision;
            text.splice(start..end, splice.inserted.encode_utf16());
            caret = text.len() - splice.suffix;
        }
        Some(Written {
            text: self.text(),
            caret,
            sent: (!self.waiting.is_empty()).then(|| self.sent()),
            submit,
            restored: restored.map(|before| before.selection),
        })
    }
}

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Step back from the middle of a surrogate pair.
fn boundary(text: &[u16], at: usize) -> usize {
    at - usize::from(matches!(text.get(at), Some(0xdc00..=0xdfff)))
}

/// The engine's record of one field: who wrote the value it shows.
pub struct Ledger {
    applied: u64,
    dropped: u64,
    serial: u64,
    /// What the field shows. The app may never store what a person types.
    text: String,
    /// The value the app last gave, if its page binds or states one.
    given: Option<String>,
    /// The edits of refused pastes, each with the serial of its refusal.
    refused: Vec<(u64, u64)>,
}

impl Ledger {
    pub fn new(given: Option<&str>) -> Self {
        Self {
            applied: 0,
            dropped: 0,
            serial: 0,
            text: given.unwrap_or_default().into(),
            given: given.map(str::to_owned),
            refused: Vec::new(),
        }
    }

    pub fn applied(&self) -> u64 {
        self.applied
    }

    /// Whether the app may take this edit. One made before the author saw the
    /// app's last write waits for the editor to make it again on the new text.
    pub fn fresh(&self, sent: &Sent) -> bool {
        sent.serial == self.serial && sent.revision > self.applied
    }

    pub fn take(&mut self, sent: &Sent) -> bool {
        let current = self.fresh(sent);
        if current {
            self.applied = sent.revision;
            self.text.clone_from(&sent.text);
            // The editor had seen every answer when it made this edit.
            self.refused.clear();
        }
        current
    }

    /// Compare what the app gives now. A value that stays the same is not a
    /// write, so an app that ignores its input does not undo the typing.
    pub fn observe(&mut self, given: Option<&str>) {
        if self.given.as_deref() == given {
            return;
        }
        self.given = given.map(str::to_owned);
        if let Some(text) = given.filter(|text| *text != self.text) {
            self.text = text.into();
            self.serial += 1;
        }
    }

    /// Take text that came from outside the editor, which then shows it.
    pub fn replace(&mut self, text: &str) {
        self.text = text.into();
        self.serial += 1;
    }

    /// Drop an edit that came after the field was locked. The editor takes the text back from
    /// here and does not send the edit again, even one made before the app's last write. The
    /// edit does not count as applied, so an Enter that names it submits nothing.
    pub fn reject(&mut self, sent: &Sent) {
        if sent.revision > self.applied.max(self.dropped) {
            self.dropped = sent.revision;
            self.serial += 1;
        }
    }

    /// Keep out the paste that `sent` holds. The editor makes the later edits again without it.
    pub fn refuse(&mut self, sent: &Sent) {
        // The editor had seen the answers up to `sent.serial` when it made this edit.
        self.refused.retain(|(serial, _)| *serial > sent.serial);
        self.serial += 1;
        self.refused.push((self.serial, sent.revision));
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// How many times the app has written the text.
    pub fn serial(&self) -> u64 {
        self.serial
    }

    pub fn publish(&self) -> Published {
        Published {
            text: self.text.clone(),
            applied: self.applied,
            dropped: self.dropped,
            serial: self.serial,
            refused: self.refused.iter().map(|(_, edit)| *edit).collect(),
        }
    }
}
