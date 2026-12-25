//! Formatting commands as text replacements.
//!
//! @ref LLP 1045 D2, D6 — a command never restyles anything: it edits the
//! source the way a person would type it, and the styler draws the result.
//! A host applies the replacements as ordinary, undoable edits.

use crate::block::{self, BlockKind, B};
use crate::inline::Construct;
use crate::offsets::Offsets;
use crate::style::{analyze_selection, Analysis};
use crate::{Range, BOLD, CODE, ITALIC, LINK, STRIKE};

/// What a toolbar button, a shortcut or the Return key asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Toggle `**bold**`.
    Bold,
    /// Toggle `*italic*`.
    Italic,
    /// Toggle `` `code` ``.
    Code,
    /// Toggle `~~strikethrough~~`.
    Strike,
    /// Wrap the selection in a link to this target, or unwrap the link.
    Link(String),
    /// Toggle a heading of this level on the selected lines.
    Heading(u8),
    /// Toggle a bulleted list.
    Bullet,
    /// Toggle a numbered list.
    Ordered,
    /// Toggle a task list.
    Task,
    /// Toggle a block quote.
    Quote,
    /// Toggle a fenced code block around the selected lines.
    CodeBlock,
    /// Insert a footnote reference and begin its definition.
    Footnote,
    /// Insert an image or video figure of this source as its own paragraph,
    /// with the caret in its caption.
    Figure(String),
    /// Nest the selected lines one level.
    Indent,
    /// Lift the selected lines one level.
    Outdent,
    /// Check or uncheck the caret's task.
    ToggleTask,
    /// The Return key: continue a list or quote, or end it on an empty item.
    Newline,
    /// Start a new paragraph in prose. Other blocks keep their Return behavior.
    Paragraph,
}

/// Replacements against the source the command was given, sorted and never
/// overlapping, and the selection once they are applied.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Edit {
    /// (range of the old source, its new text)
    pub replacements: Vec<(Range, String)>,
    /// The selection in the new source.
    pub selection: Range,
}

impl Edit {
    /// The source with the replacements applied.
    pub fn apply(&self, source: &str) -> String {
        let offsets = Offsets::new(source);
        let reps = self
            .replacements
            .iter()
            .map(|(r, t)| (offsets.range8(*r), t.as_str()));
        replace(source, 0..source.len(), reps)
    }
}

fn replace<'a>(source: &str, scope: B, reps: impl Iterator<Item = (B, &'a str)>) -> String {
    let mut out = String::with_capacity(scope.len());
    let mut at = scope.start;
    for (range, text) in reps {
        out.push_str(&source[at..range.start]);
        out.push_str(text);
        at = range.end;
    }
    out.push_str(&source[at..scope.end]);
    out
}

/// Replacements in bytes, and the selection in the new text's bytes.
#[derive(Default)]
struct Draft {
    reps: Vec<(B, String)>,
    selection: Option<B>,
}

/// Where an old position lands. At a replacement's start, `after` decides
/// which side of the new text it takes.
fn shift(reps: &[(B, String)], mut pos: usize, after: bool) -> usize {
    let mut delta = 0isize;
    for (range, text) in reps {
        if range.start > pos || (pos == range.start && !after) {
            break;
        }
        delta += text.len() as isize - range.len() as isize;
        pos = pos.max(range.end);
    }
    (pos as isize + delta) as usize
}

struct Lines<'a> {
    source: &'a str,
}

impl Lines<'_> {
    fn start(&self, at: usize) -> usize {
        if at == self.source.len() && self.source.ends_with('\r') {
            return at;
        }
        self.source[..at].rfind('\n').map_or(0, |i| i + 1)
    }

    /// Return the last byte of the line break so the next line starts at end + 1.
    fn end(&self, at: usize) -> usize {
        let rest = &self.source[at..];
        match rest.find('\n') {
            Some(i) => at + i,
            None if rest.ends_with('\r') => self.source.len() - 1,
            None => self.source.len(),
        }
    }

    /// The lines a selection touches; a selection ending at a line's start
    /// does not take that line.
    fn touched(&self, sel: &B) -> Vec<B> {
        let first = self.start(sel.start);
        let last = if sel.end > sel.start && sel.end == self.start(sel.end) {
            sel.end - 1
        } else {
            sel.end
        };
        let last = self.end(last.max(first));
        let mut out = Vec::new();
        let mut at = first;
        loop {
            let end = self.end(at);
            out.push(at..end);
            if end >= last {
                return out;
            }
            at = end + 1;
        }
    }
}

/// A line's block syntax, in bytes of the source.
struct Prefix {
    /// After any quote markers and indent: where a block marker goes.
    marker: usize,
    /// Where the text begins.
    content: usize,
    kind: Option<BlockKind>,
    number: u64,
    quoted: bool,
}

/// Match the block scanner. Lines::end already excludes a final lone CR.
fn content_end(source: &str, end: usize) -> usize {
    end - usize::from(source[..end].ends_with('\r') && source[end..].starts_with('\n'))
}

fn prefix(source: &str, line: &B) -> Prefix {
    let text = &source[line.start..content_end(source, line.end)];
    let (quote, offset) = block::scan_quotes(text, |_| {});
    let rest = &text[offset..];
    let base = line.start + offset;
    let mut p = Prefix {
        marker: base + (rest.len() - rest.trim_start().len()),
        content: base,
        kind: None,
        number: 0,
        quoted: quote > 0,
    };
    p.content = p.marker;
    if let Some((level, len)) = block::heading(rest) {
        p.kind = Some(BlockKind::Heading(level));
        p.content = base + len;
    } else if block::rule(rest) {
        return p;
    } else if let Some(m) = block::list_marker(rest, offset) {
        p.marker = base + m.symbol.start;
        p.content = base + m.content;
        p.number = m.number.unwrap_or(0);
        p.kind = Some(match (m.task, m.number) {
            (Some((_, checked)), _) => BlockKind::Task(checked),
            (None, Some(_)) => BlockKind::Ordered,
            (None, None) => BlockKind::Bullet,
        });
    }
    p
}

/// The block that a line starting at `at` goes on with, if it starts none.
fn continued(blocks: &[block::Block], at: usize) -> Option<&BlockKind> {
    let above = blocks.partition_point(|b| b.range.start < at);
    let b = blocks[..above].last()?;
    (at <= b.range.end).then_some(&b.kind)
}

/// A line's prefix where the line stands. On a paragraph's later line a number
/// other than 1 is text (CommonMark 0.31.2 §5.2). A bare marker there still
/// counts as one, so that Return or the same command takes it back.
fn prefix_in(source: &str, line: &B, blocks: &[block::Block]) -> Prefix {
    let mut p = prefix(source, line);
    if p.kind == Some(BlockKind::Ordered)
        && p.number != 1
        && continued(blocks, line.start) == Some(&BlockKind::Body)
    {
        (p.kind, p.content) = (None, p.marker);
    }
    p
}

/// The opener and closer of a code span that shows `content` as it is, with
/// at least `ticks` backticks (LLP 1045 D2). The styler strips one space from
/// each end of content that is not all spaces when both ends are spaces, so
/// content that begins or ends with a backtick, or with spaces at both ends,
/// is padded with one space on each side. `padded` keeps padding the author
/// wrote wherever it still strips.
fn code_span(content: &str, ticks: usize, padded: bool) -> (String, String) {
    let longest = content.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let ticks = "`".repeat(ticks.max(longest + 1));
    let spaces = content.bytes().all(|c| c == b' ');
    let pad = !spaces
        && (padded
            || content.starts_with('`')
            || content.ends_with('`')
            || (content.starts_with(' ') && content.ends_with(' ')));
    if pad {
        (format!("{ticks} "), format!(" {ticks}"))
    } else {
        (ticks.clone(), ticks)
    }
}

/// Parts the literal tildes at either end of `range` from the `~~` that goes there: `~~~` strikes
/// nothing, and at the start of a line it opens a code block.
fn part_tildes(source: &str, analysis: &Analysis, range: &B, reps: &mut Vec<(B, String)>) {
    let bytes = source.as_bytes();
    let code = analysis.constructs.iter().filter(|c| c.kind == CODE);
    let raw: Vec<_> = code.map(|c| &c.outer).chain(&analysis.hidden).collect();
    let is_hidden = |at: usize| raw.iter().any(|r| r.contains(&at));
    let literal = |&at: &usize| {
        let escaped = at > 0 && bytes[at - 1] == b'\\' && is_hidden(at - 1);
        bytes.get(at) == Some(&b'~') && !escaped && !is_hidden(at)
    };
    for end in [range.start, range.end] {
        let before = (0..end).rev().take_while(literal);
        let after = (end..bytes.len()).take_while(literal);
        reps.extend(before.chain(after).map(|at| (at..at, "\\".into())));
    }
}

/// Puts replacements in source order, with a new delimiter before the backslashes at its place.
/// Two delimiters can part the same tilde, which takes one backslash.
fn in_order(reps: &mut Vec<(B, String)>) {
    reps.sort_by_key(|(r, text)| (r.start, r.end, text == "\\"));
    reps.dedup();
}

/// Removes markers, and the backslashes that parted literal tildes from them if the text stays.
fn unwrap_inline(
    source: &str,
    blocks: &[block::Block],
    kind: u8,
    mut plain: Vec<(B, String)>,
) -> Vec<(B, String)> {
    in_order(&mut plain);
    if kind != STRIKE || plain.is_empty() {
        return plain;
    }
    let mut bare = plain.clone();
    for (marker, _) in &plain {
        let (mut left, mut right) = (marker.start, marker.end);
        while source[..left].ends_with("\\~") {
            left -= 2;
            bare.push((left..left + 1, String::new()));
        }
        while source[right..].starts_with("\\~") {
            bare.push((right..right + 1, String::new()));
            right += 2;
        }
    }
    in_order(&mut bare);
    let scope = around(blocks, bare[0].0.start..bare[bare.len() - 1].0.end);
    if shown(source, scope.clone(), &bare) == shown(source, scope, &plain) {
        bare
    } else {
        plain
    }
}

/// A run such as `***` can belong to more than one format.
fn between_markers(source: &str, at: usize) -> bool {
    let markers = ['*', '_', '~'];
    source[..at].ends_with(markers) && source[at..].starts_with(markers)
}

/// Replacements, and the old source from the first new delimiter to the last.
type Wrapped = (Vec<(B, String)>, Option<B>);

/// Selected text that takes one new pair of delimiters per line, with the
/// source it can change.
struct Group {
    /// Indexes of the selections it covers.
    sels: Vec<usize>,
    runs: Vec<B>,
    extent: B,
}

/// Toggle a format over sorted selections: remove it if each already has it,
/// otherwise add it where it is missing. Return the replacements and the
/// selections in the new text.
fn inline(source: &str, sels: &[B], kind: u8, marker: &str) -> (Vec<(B, String)>, Vec<B>) {
    let (Some(first), Some(end)) = (sels.first(), sels.iter().map(|s| s.end).max()) else {
        return Default::default();
    };
    let analysis = analyze_selection(source, &(first.start..end));
    let formats = || analysis.constructs.iter().filter(|c| c.kind == kind);
    let mut remove: Vec<&Construct> = Vec::new();
    let mut groups: Vec<Group> = Vec::new();
    let mut kept = sels.to_vec();
    for (n, sel) in sels.iter().enumerate() {
        if sels.len() > 1 && source[sel.clone()].trim().is_empty() {
            continue;
        }
        // A caret toggles the innermost format. A range can include its delimiters.
        let inside = formats()
            .filter(|c| {
                let r = if sel.is_empty() { &c.inner } else { &c.outer };
                r.start <= sel.start && sel.end <= r.end
            })
            .min_by_key(|c| c.outer.len());
        let mut formatted: Vec<_> = inside.into_iter().collect();
        if formatted.is_empty() && !sel.is_empty() && formats().next().is_some() {
            let samples = crate::selection::samples(source, sel, &analysis, true);
            if samples.iter().all(|s| s.0 & kind != 0) {
                formatted.extend(
                    formats().filter(|c| c.inner.start < sel.end && sel.start < c.inner.end),
                );
            }
        }
        if !formatted.is_empty() {
            // Two selections can share a format.
            formatted.retain(|c| !remove.iter().any(|r| std::ptr::eq(*r, *c)));
            remove.extend(formatted);
            continue;
        }
        if sel.is_empty() {
            let m = marker.len();
            // A pair just made and left empty is taken back.
            if source[..sel.start].ends_with(marker) && source[sel.start..].starts_with(marker) {
                let at = sel.start - m;
                let pair = vec![(at..sel.start + m, String::new())];
                let reps = unwrap_inline(source, &analysis.blocks, kind, pair);
                let at = shift(&reps, at, false);
                return (reps, vec![at..at]);
            }
            let mut reps = vec![(sel.clone(), format!("{marker}{marker}"))];
            if kind == STRIKE {
                part_tildes(source, &analysis, sel, &mut reps);
                in_order(&mut reps);
            }
            let at = shift(&reps, sel.start, false) + m;
            return (reps, vec![at..at]);
        }
        // Trim each selected line before joining so block prefixes stay outside.
        let mut runs = (Lines { source }).touched(sel);
        runs.retain_mut(|line| {
            let at = sel
                .start
                .max(prefix_in(source, line, &analysis.blocks).content);
            let end = sel.end.min(line.end);
            if at >= end {
                return false;
            }
            let piece = source[at..end].trim_start();
            line.start = end - piece.len();
            line.end = line.start + piece.trim_end().len();
            line.start < line.end
        });
        let (Some(first), Some(last)) = (runs.first(), runs.last()) else {
            continue;
        };
        kept[n] = first.start..last.end;
        let mut extent = kept[n].clone();
        // Join overlapping formats and lone delimiters that would collide with
        // the new pair. In code, the original backticks are part of the text.
        if kind != CODE {
            let touches = |at, outer, inner| {
                at == outer && !between_markers(source, at) && !between_markers(source, inner)
            };
            for c in formats() {
                if (c.outer.start < last.end && first.start < c.outer.end)
                    || touches(last.end, c.outer.start, c.inner.start)
                    || touches(first.start, c.outer.end, c.inner.end)
                {
                    extent.start = extent.start.min(c.outer.start);
                    extent.end = extent.end.max(c.outer.end);
                }
            }
        }
        let mut group = Group {
            sels: vec![n],
            runs,
            extent,
        };
        // Selections that would change the same source share its delimiters.
        while let Some(mut before) = groups.pop_if(|g| g.extent.end >= group.extent.start) {
            before.sels.append(&mut group.sels);
            before.runs.append(&mut group.runs);
            before.extent.start = before.extent.start.min(group.extent.start);
            before.extent.end = before.extent.end.max(group.extent.end);
            group = before;
        }
        groups.push(group);
    }
    let mut reps = Vec::new();
    if groups.is_empty() {
        for c in remove {
            reps.push((c.outer.start..c.inner.start, String::new()));
            reps.push((c.inner.end..c.outer.end, String::new()));
        }
        reps = unwrap_inline(source, &analysis.blocks, kind, reps);
    }
    for Group { sels, runs, extent } in groups {
        let joined: Vec<_> = formats()
            .filter(|c| kind != CODE && extent.start <= c.outer.start && c.outer.end <= extent.end)
            .collect();
        let (mut wrapped, ends) =
            wrap_group(source, runs, marker, kind, &joined, extent, &analysis);
        reps.append(&mut wrapped);
        // Text joined to a lone selection becomes part of it, unless another one is there.
        if let ([n], Some(ends)) = (sels.as_slice(), ends) {
            let near = |s: &&B| s.start < ends.end && ends.start < s.end;
            if kept.iter().filter(near).count() == 1 {
                kept[*n] = ends;
            }
        }
    }
    in_order(&mut reps);
    for sel in &mut kept {
        let start = shift(&reps, sel.start, true);
        *sel = start..shift(&reps, sel.end, false).max(start);
    }
    (reps, kept)
}

/// Wrap one group, joining its formats unless that would change the text shown.
fn wrap_group(
    source: &str,
    runs: Vec<B>,
    marker: &str,
    kind: u8,
    joined: &[&Construct],
    extent: B,
    analysis: &Analysis,
) -> Wrapped {
    let wrap = |runs, joined| wrap_inline(source, analysis, runs, marker, kind, joined);
    if joined.is_empty() {
        return wrap(runs, &[]);
    }

    // Removing a marker beside another or across a format boundary can
    // expose syntax. Removing the stars from `__a__*b*` reveals the
    // underscores. Keep the original pairs if only they preserve the text.
    let adjacent = joined
        .iter()
        .any(|c| between_markers(source, c.outer.start) || between_markers(source, c.outer.end));
    let mixed = analysis
        .constructs
        .iter()
        .any(|c| c.kind != kind && c.outer.start < extent.end && extent.start < c.outer.end);
    if !adjacent && !mixed {
        return wrap(runs, joined);
    }
    let joined = wrap(runs.clone(), joined);
    let scope = around(&analysis.blocks, extent);
    let preserves = |wrapped: &Wrapped| {
        preserves_inline_text(source, scope.clone(), &analysis.hidden, &wrapped.0)
    };
    if !preserves(&joined) {
        let separate = wrap(runs, &[]);
        if preserves(&separate) {
            return separate;
        }
    }
    joined
}

/// The range of the blocks that `extent` touches.
fn around(blocks: &[block::Block], extent: B) -> B {
    blocks
        .iter()
        .filter(|b| b.range.start < extent.end && extent.start < b.range.end)
        .fold(extent.clone(), |r, b| {
            r.start.min(b.range.start)..r.end.max(b.range.end)
        })
}

fn visible<'a>(source: &'a str, range: B, hidden: &'a [B]) -> impl Iterator<Item = u8> + 'a {
    let mut hidden = hidden.iter().peekable();
    range
        .filter(move |&at| {
            while hidden.next_if(|r| r.end <= at).is_some() {}
            hidden.peek().is_none_or(|r| at < r.start)
        })
        .map(|at| source.as_bytes()[at])
}

/// The bytes outside syntax after an edit. Reparses only the affected blocks.
fn shown(source: &str, scope: B, reps: &[(B, String)]) -> Vec<u8> {
    let reps = reps.iter().map(|(r, t)| (r.clone(), t.as_str()));
    let edited = replace(source, scope, reps);
    let all = 0..edited.len();
    let after = analyze_selection(&edited, &all);
    visible(&edited, all, &after.hidden).collect()
}

// Compare with the original analysis, including any delimiters that were literal text.
fn preserves_inline_text(source: &str, scope: B, hidden: &[B], reps: &[(B, String)]) -> bool {
    visible(source, scope.clone(), hidden).eq(shown(source, scope, reps))
}

fn wrap_inline(
    source: &str,
    analysis: &Analysis,
    mut runs: Vec<B>,
    marker: &str,
    kind: u8,
    joined: &[&Construct],
) -> Wrapped {
    let mut reps = Vec::with_capacity(2 * (runs.len() + joined.len()));
    for c in joined {
        runs.push(c.outer.clone());
        reps.push((c.outer.start..c.inner.start, String::new()));
        reps.push((c.inner.end..c.outer.end, String::new()));
    }
    // A format that spans a soft break joins both lines. Splitting it could
    // insert literal markers in a code span or link across the break.
    if !joined.is_empty() {
        runs.sort_unstable_by_key(|r| r.start);
    }
    let mut runs = runs.into_iter().peekable();
    let mut ends = None;
    while let Some(mut run) = runs.next() {
        while let Some(next) = runs.next_if(|next| next.start <= run.end) {
            run.end = run.end.max(next.end);
        }
        let (open, close) = if kind == CODE {
            code_span(&source[run.clone()], marker.len(), false)
        } else {
            (marker.to_string(), marker.to_string())
        };
        if kind == STRIKE {
            part_tildes(source, analysis, &run, &mut reps);
        }
        reps.push((run.start..run.start, open));
        reps.push((run.end..run.end, close));
        ends = Some((ends.map_or(run.start, |(first, _)| first), run.end));
    }
    in_order(&mut reps);
    (reps, ends.map(|(open, close)| open..close))
}

fn encode_target(target: &str, escape_syntax: bool) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(target.len());
    for c in target.chars() {
        if escape_syntax && matches!(c, '\\' | '(' | ')' | '<' | '>') {
            out.push('\\');
            out.push(c);
        } else if matches!(c, '\\' | '(' | ')' | '<' | '>') || c.is_whitespace() || c.is_control() {
            for &b in c.encode_utf8(&mut [0; 4]).as_bytes() {
                out.push('%');
                out.push(HEX[(b >> 4) as usize] as char);
                out.push(HEX[(b & 0xf) as usize] as char);
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn destination(target: &str) -> String {
    encode_target(target, true)
}

fn link(source: &str, sel: B, target: &str) -> Draft {
    let target = destination(target);
    let analysis = analyze_selection(source, &sel);
    if let Some(c) = analysis
        .constructs
        .iter()
        .find(|c| c.kind == LINK && c.outer.start <= sel.start && sel.end <= c.outer.end)
    {
        let (open, close, selection) = if target.is_empty() {
            ("", String::new(), None)
        } else {
            (
                "[",
                format!("]({target})"),
                Some(c.outer.start + 1..c.outer.start + 1 + c.inner.len()),
            )
        };
        return Draft {
            reps: vec![
                (c.outer.start..c.inner.start, open.into()),
                (c.inner.end..c.outer.end, close),
            ],
            selection,
        };
    }
    let reps = vec![
        (sel.start..sel.start, "[".to_string()),
        (sel.end..sel.end, format!("]({target})")),
    ];
    // The caret goes where something is missing: the label, else the target.
    let selection = if sel.is_empty() {
        sel.start + 1..sel.start + 1
    } else if target.is_empty() {
        sel.end + 3..sel.end + 3
    } else {
        sel.start + 1..sel.end + 1
    };
    Draft {
        reps,
        selection: Some(selection),
    }
}

fn blocks(source: &str, sel: B, command: &Command) -> Draft {
    let lines = Lines { source }.touched(&sel);
    let single = lines.len() == 1;
    let scanned = block::scan_with_selection(source, Some(&sel));
    let prefixes: Vec<Prefix> = lines
        .into_iter()
        .filter(|l| single || !source[l.clone()].trim().is_empty())
        .map(|l| prefix_in(source, &l, &scanned))
        .collect();
    let same = |p: &Prefix| match (command, &p.kind) {
        (Command::Heading(n), Some(BlockKind::Heading(level))) => n == level,
        (Command::Bullet, Some(BlockKind::Bullet))
        | (Command::Ordered, Some(BlockKind::Ordered))
        | (Command::Task, Some(BlockKind::Task(_))) => true,
        _ => false,
    };
    let remove = prefixes.iter().all(same);
    let reps = prefixes
        .iter()
        .enumerate()
        .map(|(n, p)| {
            let marker = match command {
                _ if remove => String::new(),
                Command::Heading(level) => {
                    const H: [&str; 6] = ["# ", "## ", "### ", "#### ", "##### ", "###### "];
                    H[(*level).clamp(1, 6) as usize - 1].to_string()
                }
                Command::Ordered => format!("{}. ", n + 1),
                Command::Task => "- [ ] ".to_string(),
                _ => "- ".to_string(),
            };
            (p.marker..p.content, marker)
        })
        .collect();
    Draft {
        reps,
        selection: None,
    }
}

fn quote(source: &str, sel: B) -> Draft {
    let lines = Lines { source }.touched(&sel);
    let single = lines.len() == 1;
    let lines: Vec<B> = lines
        .into_iter()
        .filter(|l| single || !source[l.clone()].trim().is_empty())
        .collect();
    let quoted = lines
        .iter()
        .all(|l| block::scan_quotes(&source[l.start..content_end(source, l.end)], |_| {}).0 > 0);
    let reps = lines
        .iter()
        .map(|l| {
            if !quoted {
                return (l.start..l.start, "> ".to_string());
            }
            let mut first = None;
            block::scan_quotes(&source[l.clone()], |m| {
                first.get_or_insert(m);
            });
            let m = first.expect("quoted line has a marker");
            (l.start + m.start..l.start + m.end, String::new())
        })
        .collect();
    Draft {
        reps,
        selection: None,
    }
}

fn code_block(source: &str, sel: B) -> Draft {
    let blocks = block::scan(source);
    let fenced = blocks.iter().filter(|b| {
        b.kind == BlockKind::Fence && b.group.start <= sel.start && sel.end <= b.group.end
    });
    let mut reps: Vec<(B, String)> = fenced
        .map(|b| {
            let eol = |s: &str, end: bool| {
                if (end && s.ends_with("\r\n")) || (!end && s.starts_with("\r\n")) {
                    2
                } else {
                    usize::from((end && s.ends_with('\n')) || (!end && s.starts_with('\n')))
                }
            };
            let after = eol(&source[b.range.end..], false);
            let range = if after > 0 {
                b.range.start..b.range.end + after
            } else {
                b.range.start - eol(&source[..b.range.start], true)..b.range.end
            };
            (range, String::new())
        })
        .collect();
    // Two fences with nothing between share a newline: one removal.
    if let [a, b] = reps.as_mut_slice() {
        if b.0.start < a.0.end {
            b.0.start = a.0.end;
        }
    }
    if !reps.is_empty() {
        return Draft {
            reps,
            selection: None,
        };
    }
    let lines = Lines { source }.touched(&sel);
    let (start, end) = (lines[0].start, lines[lines.len() - 1].end);
    Draft {
        reps: vec![
            (start..start, "```\n".to_string()),
            (end..end, "\n```".to_string()),
        ],
        selection: Some(sel.start + 4..sel.end + 4),
    }
}

fn indent(source: &str, sel: B, out: bool) -> Draft {
    let reps = Lines { source }
        .touched(&sel)
        .into_iter()
        .filter_map(|l| {
            // A quoted line's indent is counted after its `>` markers.
            let (_, quote) = block::scan_quotes(&source[l.clone()], |_| {});
            let at = l.start + quote;
            if !out {
                return Some((at..at, "  ".to_string()));
            }
            let text = &source[at..l.end];
            let lead = if text.starts_with('\t') {
                1
            } else {
                text.bytes().take(2).take_while(|&c| c == b' ').count()
            };
            (lead > 0).then(|| (at..at + lead, String::new()))
        })
        .collect();
    Draft {
        reps,
        selection: None,
    }
}

fn toggle_task(source: &str, sel: B) -> Draft {
    let lines = Lines { source };
    let line = lines.start(sel.start)..lines.end(sel.start);
    let p = prefix(source, &line);
    let reps = match p.kind {
        // `- [ ] `: the mark is three bytes before the text, or two at a line's end.
        Some(BlockKind::Task(checked)) => {
            let open = source[p.marker..line.end]
                .find('[')
                .map_or(p.marker, |i| p.marker + i);
            vec![(
                open + 1..open + 2,
                if checked { " " } else { "x" }.to_string(),
            )]
        }
        _ => Vec::new(),
    };
    Draft {
        reps,
        selection: Some(sel),
    }
}

fn newline_gap(s: &str, at_end: bool) -> &'static str {
    if s.is_empty() || (at_end && s.ends_with("\n\n")) || (!at_end && s.starts_with("\n\n")) {
        ""
    } else if (at_end && s.ends_with('\n')) || (!at_end && s.starts_with('\n')) {
        "\n"
    } else {
        "\n\n"
    }
}

fn figure(source: &str, sel: B, src: &str) -> Draft {
    let (lead, trail) = (
        newline_gap(&source[..sel.start], true),
        newline_gap(&source[sel.end..], false),
    );
    // Figures are also consumed by the block reader, whose URL is borrowed
    // directly from source. URL-encode syntax rather than Markdown-escaping it.
    let target = encode_target(src, false);
    let caret = sel.start + lead.len() + 2;
    Draft {
        reps: vec![(sel, format!("{lead}![]({target}){trail}"))],
        selection: Some(caret..caret),
    }
}

fn footnote(source: &str, sel: B) -> Draft {
    fn scan(mut rest: &str, mut f: impl FnMut(u64)) {
        while let Some(at) = rest.find("[^") {
            rest = &rest[at + 2..];
            let digits = rest.bytes().take_while(|c| c.is_ascii_digit()).count();
            if digits > 0 && rest[digits..].starts_with(']') {
                if let Ok(n) = rest[..digits].parse::<u64>() {
                    f(n);
                }
            }
        }
    }
    let mut max: Option<u64> = None;
    scan(source, |n| max = Some(max.map_or(n, |m| m.max(n))));
    let next = match max {
        Some(m) if m < u64::MAX => m + 1,
        Some(_) => {
            let mut used = std::collections::HashSet::new();
            scan(source, |n| {
                used.insert(n);
            });
            (1..=u64::MAX).find(|n| !used.contains(n)).unwrap_or(1)
        }
        None => 1,
    };
    // At the end the definition follows the new reference.
    let gap = if sel.end == source.len() {
        "\n\n"
    } else {
        newline_gap(source, true)
    };
    let reps = vec![
        (sel.end..sel.end, format!("[^{next}]")),
        (source.len()..source.len(), format!("{gap}[^{next}]: ")),
    ];
    let end = source.len() + reps.iter().map(|r| r.1.len()).sum::<usize>();
    Draft {
        reps,
        selection: Some(end..end),
    }
}

// An autolink's literal text must not introduce formatting or another URL in its label.
fn link_label(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if "\\`*_~[]<>:".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// One half of a code span cut by a block break. Cutting only shortens the
/// backtick runs inside, so the span's own delimiter still closes each half.
fn code_half(source: &str, c: &Construct, content: &str) -> (String, String) {
    let open = &source[c.outer.start..c.inner.start];
    let ticks = open.trim_end_matches(' ').len();
    code_span(content, ticks, open.len() > ticks)
}

/// Close and reopen the constructs that the break would cut apart.
fn split_inline(source: &str, sel: &B, text: String, active: &[&Construct]) -> Draft {
    let autolink = |c: &Construct| {
        (c.kind == LINK && &source[c.outer.start..c.inner.start] == "<")
            .then(|| format!("]({})", destination(c.href.as_deref().unwrap_or_default())))
    };
    // Trimming an outer format must keep its delimiter outside nested ones.
    let (mut reps, mut left_at) = (Vec::new(), 0);
    for c in active.iter().rev() {
        if c.inner.start < sel.start && sel.start < c.inner.end {
            let left = &source[c.inner.start..sel.start];
            if let Some(close) = autolink(c) {
                reps.push((
                    c.outer.start..sel.start,
                    format!("[{}{close}", link_label(left)),
                ));
                continue;
            }
            let trim = if c.kind == CODE {
                0
            } else {
                left.len() - left.trim_end().len()
            };
            let at = (sel.start - trim).max(left_at);
            left_at = at;
            let close = if c.kind == CODE {
                let (open, close) = code_half(source, c, left);
                if open != source[c.outer.start..c.inner.start] {
                    reps.push((c.outer.start..c.inner.start, open));
                }
                close
            } else {
                source[c.inner.end..c.outer.end].to_string()
            };
            reps.push((at..at, close));
        }
    }
    reps.push((sel.clone(), text));
    let (mut openers, mut right_at) = (Vec::new(), source.len());
    for c in active.iter().rev() {
        if c.inner.start < sel.end && sel.end < c.inner.end {
            let right = &source[sel.end..c.inner.end];
            if let Some(close) = autolink(c) {
                openers.push((sel.end..sel.end, "[".into()));
                openers.push((
                    sel.end..c.outer.end,
                    format!("{}{close}", link_label(right)),
                ));
                continue;
            }
            let trim = if c.kind == CODE {
                0
            } else {
                right.len() - right.trim_start().len()
            };
            let at = (sel.end + trim).min(right_at);
            right_at = at;
            let open = if c.kind == CODE {
                let (open, close) = code_half(source, c, right);
                if close != source[c.inner.end..c.outer.end] {
                    reps.push((c.inner.end..c.outer.end, close));
                }
                open
            } else {
                source[c.outer.start..c.inner.start].to_string()
            };
            openers.push((at..at, open));
        }
    }
    reps.extend(openers.into_iter().rev());
    reps.sort_by_key(|(r, _)| (r.start, r.end));
    // A rewritten right-hand label starts at the caret but stays after it.
    let delta: isize = reps
        .iter()
        .filter(|(r, _)| r.end <= sel.end)
        .map(|(r, t)| t.len() as isize - r.len() as isize)
        .sum();
    let caret = (sel.end as isize + delta) as usize;
    Draft {
        reps,
        selection: Some(caret..caret),
    }
}

fn newline(source: &str, mut sel: B, paragraph: bool) -> Draft {
    let lines = Lines { source };
    let line = lines.start(sel.start)..lines.end(sel.start);
    let analysis = analyze_selection(source, &sel);
    // Return in a fence keeps the indent alone.
    let coded = analysis.blocks.iter().any(|b| {
        matches!(b.kind, BlockKind::Code | BlockKind::Fence)
            && b.range.start <= sel.start
            && sel.start <= b.range.end
    });
    let p = prefix_in(source, &line, &analysis.blocks);
    let block = p.kind.is_some() || p.quoted;
    let prose = |at| match analysis
        .blocks
        .iter()
        .find(|b| b.range.start <= at && at <= b.range.end)
    {
        Some(b) => b.kind == BlockKind::Body && b.depth == 0 && b.quote == 0,
        None => {
            at != source.len()
                || analysis.blocks.last().is_none_or(|b| match b.kind {
                    BlockKind::Code => false,
                    BlockKind::Fence => b.range.start != b.group.start,
                    _ => true,
                })
        }
    };
    let spaced = paragraph && !coded && !block && prose(sel.start) && prose(sel.end);
    let mut active = Vec::new();
    if !coded {
        let split = block || spaced;
        // The parser visits nested delimiters from the inside out.
        for c in &analysis.constructs {
            let emphasis = matches!(c.kind, BOLD | ITALIC | STRIKE);
            if !split && !emphasis {
                continue;
            }
            for edge in [&mut sel.start, &mut sel.end] {
                if c.outer.start < *edge && *edge <= c.inner.start {
                    *edge = c.outer.start;
                } else if c.inner.end <= *edge && *edge < c.outer.end {
                    *edge = c.outer.end;
                }
            }

            // A soft break within the same emphasis needs no new delimiters.
            let inside = |at| c.inner.start < at && at < c.inner.end;
            let (left, right) = (inside(sel.start), inside(sel.end));
            if (emphasis || matches!(c.kind, CODE | LINK)) && (left != right || (split && left)) {
                active.push(c);
            }
        }
        active.sort_by_key(|c| c.outer.start);
    }
    let plain = |text: String| {
        if !active.is_empty() {
            return split_inline(source, &sel, text, &active);
        }
        let caret = sel.start + text.len();
        Draft {
            reps: vec![(sel.clone(), text)],
            selection: Some(caret..caret),
        }
    };
    let end = content_end(source, line.end);
    if coded {
        let text = &source[line.start..end];
        let lead = &text[..text.len() - text.trim_start().len()];
        return plain(format!("\n{lead}"));
    }
    let listed = matches!(
        p.kind,
        Some(BlockKind::Bullet | BlockKind::Ordered | BlockKind::Task(_))
    );
    if (!listed && !p.quoted) || sel.start < p.content {
        return plain(if spaced { "\n\n" } else { "\n" }.to_string());
    }
    if source[p.content..end].trim().is_empty() {
        // End the list. Keep both bytes of CRLF unless the selection spans the break.
        let through = if sel.end > line.end { sel.end } else { end };
        return Draft {
            reps: vec![(line.start..through, String::new())],
            selection: Some(line.start..line.start),
        };
    }
    let lead = &source[line.start..p.marker];
    let marker = match p.kind {
        Some(BlockKind::Ordered) => {
            // The delimiter follows the authored digits, which may be `01`.
            let marker = &source[p.marker..p.content];
            let digits = marker.bytes().take_while(|c| c.is_ascii_digit()).count();
            format!("{}{}", p.number + 1, &marker[digits..])
        }
        Some(BlockKind::Task(_)) => "- [ ] ".to_string(),
        Some(BlockKind::Bullet) => source[p.marker..p.content].to_string(),
        _ => String::new(),
    };
    let mut draft = plain(format!("\n{lead}{marker}"));
    if p.kind == Some(BlockKind::Ordered) {
        let (mut at, mut number) = (lines.end(sel.end), p.number + 2);
        while at < source.len() {
            let next = at + 1..lines.end(at + 1);
            if matches!(
                continued(&analysis.blocks, next.start),
                Some(BlockKind::Bullet | BlockKind::Ordered | BlockKind::Task(_))
            ) {
                at = next.end;
                continue;
            }
            let q = prefix_in(source, &next, &analysis.blocks);
            if source[next.clone()].trim().is_empty()
                || q.marker - next.start < p.marker - line.start
            {
                break;
            }
            if q.marker - next.start == p.marker - line.start {
                if q.kind != Some(BlockKind::Ordered) {
                    break;
                }
                let digits = source[q.marker..]
                    .bytes()
                    .take_while(|c| c.is_ascii_digit())
                    .count();
                draft
                    .reps
                    .push((q.marker..q.marker + digits, number.to_string()));
                number += 1;
            }
            at = next.end;
        }
    }
    draft
}

/// Walk to a byte in the edited text. Unchanged spans use the original
/// offsets, so only the inserted text needs a new UTF-16 count.
fn to16_after(offsets: &Offsets, reps: &[(B, String)], mut remaining: usize) -> u32 {
    let mut old = 0;
    let mut units = 0;
    for (range, text) in reps {
        let gap = range.start - old;
        if remaining <= gap {
            break;
        }
        units += offsets.to16(range.start) - offsets.to16(old);
        remaining -= gap;
        let inserted = &text[..text.floor_char_boundary(remaining)];
        units += if inserted.is_ascii() {
            inserted.len()
        } else {
            inserted.encode_utf16().count()
        } as u32;
        if remaining <= text.len() {
            return units;
        }
        remaining -= text.len();
        old = range.end;
    }
    units + (offsets.to16(old.saturating_add(remaining)) - offsets.to16(old))
}

/// Turns `command` at `selection` into replacements and the selection after.
pub fn edit(source: &str, selection: Range, command: Command) -> Edit {
    let offsets = Offsets::new(source);
    let sel = offsets.range8(selection);
    let (reps, after) = match inline_command(source, std::slice::from_ref(&sel), &command) {
        Some(edit) => edit,
        None => {
            let mut draft = match &command {
                Command::Link(target) => link(source, sel.clone(), target),
                Command::Quote => quote(source, sel.clone()),
                Command::CodeBlock => code_block(source, sel.clone()),
                Command::Footnote => footnote(source, sel.clone()),
                Command::Figure(src) => figure(source, sel.clone(), src),
                Command::Indent => indent(source, sel.clone(), false),
                Command::Outdent => indent(source, sel.clone(), true),
                Command::ToggleTask => toggle_task(source, sel.clone()),
                Command::Newline | Command::Paragraph => {
                    newline(source, sel.clone(), command == Command::Paragraph)
                }
                _ => blocks(source, sel.clone(), &command),
            };
            draft
                .reps
                .sort_by_key(|(range, _)| (range.start, range.end));
            let after = draft.selection.unwrap_or_else(|| {
                let start = shift(&draft.reps, sel.start, true);
                start..shift(&draft.reps, sel.end, true).max(start)
            });
            (draft.reps, vec![after])
        }
    };
    let (replacements, selections) = to16(source, &offsets, reps, after);
    Edit {
        replacements,
        selection: selections[0],
    }
}

/// Toggles an inline format over several selections as one edit, and returns
/// them after it in source order. Text between them keeps its formats unless a
/// format it shares with a selection is removed or joined. Other commands need
/// a single selection and return `None`.
pub fn edit_ranges(
    source: &str,
    selections: &[Range],
    command: &Command,
) -> Option<(Vec<(Range, String)>, Vec<Range>)> {
    let offsets = Offsets::new(source);
    let mut sels: Vec<B> = selections.iter().map(|s| offsets.range8(*s)).collect();
    sels.sort_by_key(|s| (s.start, s.end));
    let (reps, after) = inline_command(source, &sels, command)?;
    Some(to16(source, &offsets, reps, after))
}

fn inline_command(
    source: &str,
    sels: &[B],
    command: &Command,
) -> Option<(Vec<(B, String)>, Vec<B>)> {
    let (kind, marker) = match command {
        Command::Bold => (BOLD, "**"),
        Command::Italic => (ITALIC, "*"),
        Command::Strike => (STRIKE, "~~"),
        Command::Code => {
            let ticks = sels
                .iter()
                .flat_map(|s| source[s.clone()].split(|c| c != '`'))
                .map(str::len)
                .max()
                .unwrap_or(0);
            return Some(inline(source, sels, CODE, &"`".repeat(ticks + 1)));
        }
        _ => return None,
    };
    Some(inline(source, sels, kind, marker))
}

fn to16(
    source: &str,
    offsets: &Offsets,
    mut reps: Vec<(B, String)>,
    after: Vec<B>,
) -> (Vec<(Range, String)>, Vec<Range>) {
    reps.retain(|(range, text)| !range.is_empty() || !text.is_empty());
    let ascii = source.is_ascii() && reps.iter().all(|(_, t)| t.is_ascii());
    let unit = |at| {
        if ascii {
            at as u32
        } else {
            to16_after(offsets, &reps, at)
        }
    };
    let selections = after
        .iter()
        .map(|s| Range::new(unit(s.start), unit(s.end)))
        .collect();
    let replacements = reps
        .into_iter()
        .map(|(r, t)| (offsets.range16(&r), t))
        .collect();
    (replacements, selections)
}
