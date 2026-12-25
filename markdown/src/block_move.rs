use crate::block::{self, BlockKind, B};
use crate::offsets::Offsets;
use crate::{Edit, Range};

/// Move a whole top-level Markdown block.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BlockMove {
    /// Put the block before its predecessor.
    Up,
    /// Put the block after its successor.
    Down,
    /// Insert before block n in the original document, or at the end for n == block count.
    ToGap(usize),
}

impl BlockMove {
    /// Recognize the optional field commands without linking them into every editor.
    #[inline]
    pub fn command(name: &str) -> Option<Self> {
        match name {
            "moveBlockUp" => Some(Self::Up),
            "moveBlockDown" => Some(Self::Down),
            _ => None,
        }
    }

    /// One source replacement, or none if the selection cannot move.
    // Keep this body out of unused Wasm modules. Inlining on native
    // would export the offset constructor even for ordinary edits.
    #[cfg_attr(target_arch = "wasm32", inline)]
    pub fn edit(self, source: &str, selection: Range) -> Option<Edit> {
        let offsets = Offsets::new(source);
        let sel = offsets.range8(selection);
        if offsets.range16(&sel) != selection {
            return None;
        }
        let (blocks, unclosed) = top_level(source);
        let index = blocks
            .iter()
            .position(|b| b.start <= sel.start && sel.end <= b.end)?;
        let up = index.checked_sub(1);
        // Swap the block and the entire intervening span. Its internal joins stay intact.
        let (first, split, last) = match self {
            Self::Up => (up?, up?, index),
            Self::Down => (index, index, index + 1),
            Self::ToGap(n) if n < index => (n, up?, index),
            Self::ToGap(n) if n > index + 1 => (index, index, n - 1),
            Self::ToGap(_) => return None,
        };
        let end = blocks.get(last)?.end;
        let left = blocks[first].start..blocks[split].end;
        let right = blocks[split + 1].start..end;
        // An open fence would swallow the block placed after it.
        if unclosed && last + 1 == blocks.len() {
            return None;
        }
        let gap = |at: usize| {
            if source[at..].starts_with("\r\n") {
                "\r\n\r\n"
            } else {
                "\n\n"
            }
        };
        let mut span = left.start..right.end;
        let mut text = String::new();
        if first > 0 {
            let end = blocks[first - 1].end;
            if &source[end..left.start] != gap(end) {
                span.start = end;
                text.push_str(gap(end));
            }
        }
        let right_start = text.len();
        text.push_str(&source[right.clone()]);
        text.push_str(gap(left.end));
        let left_start = text.len();
        text.push_str(&source[left.clone()]);
        if let Some(next) = blocks
            .get(last + 1)
            .filter(|next| &source[right.end..next.start] != gap(right.end))
        {
            span.end = next.start;
            text.push_str(gap(right.end));
        }
        if text == source[span.clone()] {
            return None;
        }
        let new_start = if index == last {
            right_start
        } else {
            left_start
        };
        let range = offsets.range16(&span);
        let base = range.start + text[..new_start].encode_utf16().count() as u32;
        let carry = |at| base + (at - offsets.to16(blocks[index].start));
        Some(Edit {
            replacements: vec![(range, text)],
            selection: Range::new(carry(selection.start), carry(selection.end)),
        })
    }

    /// What a screen reader says about the move: the block it passed, or why nothing moves.
    pub fn announcement(self, source: &str, selection: Range) -> String {
        let sel = Offsets::new(source).range8(selection);
        let (blocks, unclosed) = top_level(source);
        let Some(index) = blocks
            .iter()
            .position(|b| b.start <= sel.start && sel.end <= b.end)
        else {
            return "Select text in one block to move it".into();
        };
        let (passed, down) = match self {
            Self::Up => (index.checked_sub(1), false),
            Self::Down => (Some(index + 1), true),
            Self::ToGap(n) if n > index => (n.checked_sub(1).filter(|&n| n > index), true),
            Self::ToGap(n) => (Some(n).filter(|&n| n < index), false),
        };
        let Some(passed) = passed.and_then(|n| blocks.get(n)) else {
            return match self {
                Self::Up => "Block is already first",
                Self::Down => "Block is already last",
                Self::ToGap(_) => "Block stays in place",
            }
            .into();
        };
        if self.edit(source, selection).is_none() {
            // Two equal blocks trade places without a change.
            return if unclosed {
                "Close the code block before moving it"
            } else {
                "Block stays in place"
            }
            .into();
        }
        let (toward, label) = (if down { "below" } else { "above" }, label(source, passed));
        if label.is_empty() {
            return format!("Block moved {}", if down { "down" } else { "up" });
        }
        format!("Moved {toward} {label}")
    }
}

/// The first line of `block` as the reader draws it, cut to 80 characters.
fn label(source: &str, block: &B) -> String {
    let text = &source[block.clone()];
    let styled = crate::style(text, None);
    let offsets = Offsets::new(text);
    let hidden: Vec<B> = (styled.hidden.iter())
        .chain(styled.replaced.iter().map(|r| &r.range))
        .map(|&r| offsets.range8(r))
        .collect();
    let shown = |at: usize| !hidden.iter().any(|r| r.contains(&at));
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let kept = line.char_indices().filter(|(i, _)| shown(at + i));
        let words = kept.map(|(_, c)| c).collect::<String>();
        if !words.trim().is_empty() {
            return words.trim().chars().take(80).collect();
        }
        at += line.len();
    }
    String::new()
}

// The scanner emits one group per fence, one record per list item and
// no record for an empty quoted line. Keep those lines inside their quote.
#[inline]
pub(crate) fn top_level(source: &str) -> (Vec<B>, bool) {
    use BlockKind::*;
    let blocks = block::scan(source);
    let unclosed = blocks
        .last()
        .is_some_and(|b| b.kind == Code || b.kind == Fence && b.range == b.group);
    let mut groups: Vec<B> = Vec::new();
    let mut list = None;
    let mut quoted = false;
    let mut append = |range: B, quote: bool, ordered: Option<bool>, depth: u8| {
        let previous = groups.last_mut().filter(|prev| {
            if quote {
                quoted && matches!(&source[prev.end..range.start], "\n" | "\r\n")
            } else {
                list.is_some() && ordered.is_some() && (depth > 0 || ordered == list)
            }
        });
        if let Some(prev) = previous {
            prev.end = range.end;
        } else {
            groups.push(range);
            list = if quote { None } else { ordered };
        }
        quoted = quote;
    };
    let mut at = 0;
    let mut records = blocks.into_iter();
    loop {
        let next = records.next();
        let start = next.as_ref().map_or(source.len(), |b| b.group.start);
        if start < at {
            continue;
        }
        // Only blank lines and empty quote markers can fall between records.
        for line in source[at..start].split_inclusive('\n') {
            if line.contains('>') {
                let end = at + line.trim_end_matches(['\r', '\n']).len();
                append(at..end, true, None, 0);
            }
            at += line.len();
        }
        let Some(block) = next else { break };
        let ordered = match block.kind {
            Bullet | Task(_) => Some(false),
            Ordered => Some(true),
            _ => None,
        };
        at = block.group.end;
        append(block.group, block.quote > 0, ordered, block.depth);
    }
    (groups, unclosed)
}
