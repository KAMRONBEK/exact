#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
pub use exact_text_tables::grapheme::{restart_distance, GraphemeState};
#[cfg(test)]
use exact_text_tables::{
    grapheme_break_class, indic_conjunct_break, is_extended_pictographic, GraphemeBreakClass as G,
    IndicConjunctBreak as I,
};

/// Compact grapheme-cluster boundaries. Pure ASCII without `\r` has a boundary
/// at every byte offset `0..=len` without allocating a `Vec<usize>`.
#[derive(Clone)]
pub(crate) enum GraphemeBounds {
    EveryByte(usize),
    /// Includes the end sentinel. Every byte before the first entry is also a boundary.
    Explicit(Vec<usize>),
}

impl GraphemeBounds {
    pub(crate) async fn for_flow(flow: &crate::items::Flow, work: &mut crate::work::Work) -> Self {
        // Phase one has normalized CRLF and lone CR to LF. Every remaining
        // ASCII byte therefore starts a cluster.
        if flow.is_ascii() {
            Self::EveryByte(flow.text.len())
        } else {
            // Replay the final ASCII cell. A combining mark can attach to it.
            let start = flow.unindexed_ascii().saturating_sub(1);
            explicit(&flow.text, start, flow.cells.len() - start, work).await
        }
    }

    #[inline]
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::EveryByte(len) => len + 1,
            Self::Explicit(bounds) => bounds[0] + bounds.len(),
        }
    }

    pub(crate) fn iter(&self) -> impl ExactSizeIterator<Item = usize> + '_ {
        (0..self.len()).map(|i| match self {
            Self::EveryByte(_) => i,
            Self::Explicit(bounds) if i < bounds[0] => i,
            Self::Explicit(bounds) => bounds[i - bounds[0]],
        })
    }

    /// The first boundary at or after `byte`, which is within the text.
    pub(crate) fn ceil(&self, byte: usize) -> usize {
        match self {
            Self::EveryByte(_) => byte,
            Self::Explicit(bounds) if byte < bounds[0] => byte,
            Self::Explicit(bounds) => bounds[bounds.partition_point(|&b| b < byte)],
        }
    }

    #[inline]
    pub(crate) fn contains(&self, byte: usize) -> bool {
        match self {
            Self::EveryByte(len) => byte <= *len,
            Self::Explicit(bounds) => byte < bounds[0] || bounds.binary_search(&byte).is_ok(),
        }
    }
}

pub fn boundaries(text: &str) -> Vec<usize> {
    match crate::work::finish(boundary_steps_compact(
        text,
        0,
        None,
        &mut Default::default(),
    )) {
        GraphemeBounds::EveryByte(len) => (0..=len).collect(),
        GraphemeBounds::Explicit(bounds) => bounds,
    }
}

/// The boundaries of `text`, which has `scalars` characters or fewer: the list takes its
/// room once, so a boundary written moves none before it.
pub(crate) async fn boundary_steps_compact(
    text: &str,
    scalars: usize,
    known_ascii: Option<bool>,
    work: &mut crate::work::Work,
) -> GraphemeBounds {
    let ascii = match known_ascii {
        Some(a) => a,
        None => crate::work::is_ascii(text, work).await,
    };
    // CRLF is the only ASCII pair without a boundary. If a CR appears
    // late, build the explicit table in bounded steps from the beginning.
    if ascii {
        let mut has_cr = false;
        for chunk in text.as_bytes().chunks(256) {
            charge_chunk!(work, chunk.len());
            if chunk.contains(&b'\r') {
                has_cr = true;
                break;
            }
        }
        if !has_cr {
            return GraphemeBounds::EveryByte(text.len());
        }
    }
    explicit(text, 0, if ascii { text.len() } else { scalars }, work).await
}

async fn explicit(
    text: &str,
    start: usize,
    scalars: usize,
    work: &mut crate::work::Work,
) -> GraphemeBounds {
    let mut state = GraphemeState::default();
    let mut bounds = Vec::with_capacity(scalars + 1);
    for (i, c) in text[start..].char_indices() {
        charge!(work);
        if state.advance(c) {
            bounds.push(start + i);
        }
    }
    bounds.push(text.len());
    GraphemeBounds::Explicit(bounds)
}

#[cfg(test)]
#[path = "grapheme_tests.rs"]
mod tests;
