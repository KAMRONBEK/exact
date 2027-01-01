//! Where a field shows a range of its text, for a popover that points at it (LLP 1271.005 D13).
use super::{Calls, Host, Http};
use crate::paint::{field_content, field_value, View};
use crate::{font, Rect};
use exact_core_engine::EditorCommand;
use exact_scene::{flag, text::WhiteSpace, Kind};
use std::collections::HashMap;
use std::ops::Range;

/// A box in the content of a field: x, y, width and height.
pub type Area = [f32; 4];

/// Lays out the text of a field as the painter of the window draws it.
pub trait FieldText {
    /// The boxes of each of `ranges`, line by line, before the field scrolls. An empty range has
    /// one box without a width. `part` is some of the field's text and the units before it, and
    /// the ranges count from its start. `None` when the text cannot be laid out.
    fn boxes(
        &self,
        view: &View<'_>,
        field: u32,
        part: (&str, usize),
        size: (f32, f32),
        ranges: &[Range<usize>],
    ) -> Option<Vec<Vec<Area>>>;
}

/// How the painter without a text engine draws a field.
struct Bitmap;

impl FieldText for Bitmap {
    fn boxes(
        &self,
        view: &View<'_>,
        field: u32,
        (text, _): (&str, usize),
        (width, height): (f32, f32),
        ranges: &[Range<usize>],
    ) -> Option<Vec<Vec<Area>>> {
        let several = several(view, field);
        // Each line by its units and its bytes.
        let mut lines: Vec<(Range<usize>, Range<usize>)> = Vec::new();
        let (mut byte, mut unit) = (0, 0);
        let space = match several {
            true => WhiteSpace::PreWrap,
            false => WhiteSpace::Pre,
        };
        font::each_line(text, Some(width as u32), space, several, &mut |line, _| {
            let at = line.as_ptr() as usize - text.as_ptr() as usize;
            unit += units(&text[byte..at]);
            byte = at;
            lines.push((unit..unit + units(line), at..at + line.len()));
            true
        });
        let pitch = font::LINE as f32;
        let top = match several {
            true => 0.,
            false => ((height as i32 - font::LINE as i32) / 2) as f32,
        };
        let advance = |line: &Range<usize>, to: usize| {
            let mut at = 0;
            let before = text[line.clone()].chars().take_while(|c| {
                at += c.len_utf16();
                at <= to
            });
            before.map(|c| font::glyph(c).0).sum::<u32>() as f32
        };
        let boxes = |range: &Range<usize>| {
            let rows = lines.iter().enumerate();
            if range.is_empty() {
                // The caret between two wrapped lines stands at the start of the second.
                let row = rows.rev().find(|(_, (own, _))| own.start <= range.start);
                let found = row.map(|(row, (own, line))| {
                    let x = advance(line, range.start - own.start);
                    [x, top + row as f32 * pitch, 0., pitch]
                });
                return found.into_iter().collect();
            }
            rows.filter_map(|(row, (own, line))| {
                let from = range.start.max(own.start);
                let to = range.end.min(own.end);
                (from < to).then(|| {
                    let [left, right] = [from, to].map(|at| advance(line, at - own.start));
                    [left, top + row as f32 * pitch, right - left, pitch]
                })
            })
            .collect()
        };
        Some(ranges.iter().map(boxes).collect())
    }
}

impl View<'_> {
    /// The text of a field as the painter shows it.
    pub fn field_text(&self, field: u32) -> &str {
        field_value(self.snapshot, self.companion, self.typed, field)
    }
}

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

fn several(view: &View<'_>, field: u32) -> bool {
    let item = view.snapshot.item(field);
    item.is_some_and(|item| item.node.flags & flag::FIELDMULTILINE != 0)
}

/// How far the editor of a field has scrolled its text.
#[derive(Default)]
struct Scrolled {
    /// The text that it showed.
    text: String,
    /// A position in the first row that shows.
    at: usize,
    /// How much of that row is above the edge, or how much of a single line is left of it.
    hidden: f32,
    /// The caret after an edit or a selection. The editor scrolls to it and has yet to say how far.
    caret: Option<usize>,
}

pub(crate) struct Ranges {
    text: Box<dyn FieldText>,
    scrolled: HashMap<u32, Scrolled>,
    /// Counts what the editors told, for `read`.
    told: u64,
    /// The revision, the focus and `told` when the open popovers were last measured.
    read: (u64, Option<u32>, u64),
}

impl Default for Ranges {
    fn default() -> Self {
        Self {
            text: Box::new(Bitmap),
            scrolled: HashMap::new(),
            told: 1,
            read: Default::default(),
        }
    }
}

/// The part of `text` whose lines can show while any of `seen` does, with the units before it, and
/// whether it reaches the end. `rows` lines fill the field.
fn part(text: &str, seen: Range<usize>, rows: usize) -> (&str, usize, bool) {
    let byte = |at: usize| {
        let mut unit = 0;
        let found = text.char_indices().find(|(_, c)| {
            unit += c.len_utf16();
            unit > at
        });
        found.map_or(text.len(), |(byte, _)| byte)
    };
    let (first, last) = (byte(seen.start), byte(seen.end));
    let from = text[..first].rmatch_indices('\n').nth(rows);
    let from = from.map_or(0, |(at, _)| at + 1);
    let to = text[last..].match_indices('\n').nth(rows);
    let to = to.map_or(text.len(), |(at, _)| last + at);
    (&text[from..to], units(&text[..from]), to == text.len())
}

/// The first line of `lines` that shows in a field of this size, `[x, y]` of whose text is at its
/// corner.
fn first_visible(lines: &[Area], [x, y]: [f32; 2], (w, h): (f32, f32)) -> Option<Area> {
    let seen = |&[left, top, width, height]: &Area| {
        let from = [left - x, top - y].map(|side| side.max(0.));
        let to = [(left - x + width).min(w), (top - y + height).min(h)];
        let size = [to[0] - from[0], to[1] - from[1]];
        (size[0] > 0. && size[1] > 0.).then_some([from[0], from[1], size[0], size[1]])
    };
    let mut parts = lines.iter().filter_map(seen);
    let first = parts.next()?;
    // Text in two directions can have several boxes in one line.
    Some(
        parts
            .take_while(|part| part[1] == first[1])
            .fold(first, |[x, y, width, height], part| {
                let left = x.min(part[0]);
                [left, y, (x + width).max(part[0] + part[2]) - left, height]
            }),
    )
}

impl<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    > Host<C, H, DATA, EDITS, ROUTES, SELECT>
{
    /// Whether the app opens a popover at a range of a field's text.
    pub fn points_at_text(&self) -> bool {
        self.ranges.is_some()
    }

    /// Find ranges where this draws them.
    pub fn draws_text(&mut self, text: Box<dyn FieldText>) {
        if let Some(ranges) = &mut self.ranges {
            ranges.text = text;
        }
    }

    /// The editor shows its text from this row, or a single line from `hidden` on.
    pub fn field_scrolled(&mut self, field: u32, at: usize, hidden: f32) {
        self.tell(field, |scrolled| {
            (scrolled.at, scrolled.hidden, scrolled.caret) = (at, hidden, None);
        });
    }

    /// The person edits the text of `field`, which leaves the caret here. Call it before
    /// [`Host::enter`], whose action can ask where the text is before the editor says.
    pub fn field_edited(&mut self, field: u32, text: &str, caret: usize) {
        self.tell(field, |scrolled| {
            text.clone_into(&mut scrolled.text);
            scrolled.caret = Some(caret);
        });
    }

    /// The editor will scroll to text that the app selects in the focused `field`. A popover that
    /// the same action opens can point at it.
    pub(super) fn field_commanded(&mut self, field: u32, command: &EditorCommand) {
        let &EditorCommand::Range {
            offsets: [start, end],
            backward,
            ..
        } = command
        else {
            return;
        };
        if self.editable(field) {
            let caret = if backward { start } else { end } as usize;
            self.tell(field, |scrolled| scrolled.caret = Some(caret));
        }
    }

    /// Drop what is known of each field that is not `mounted`.
    pub fn forget_ranges(&mut self, mounted: impl Fn(u32) -> bool) {
        if let Some(ranges) = &mut self.ranges {
            ranges.scrolled.retain(|&field, _| mounted(field));
        }
    }

    fn tell(&mut self, field: u32, change: impl FnOnce(&mut Scrolled)) {
        let Some(mut ranges) = self.ranges.take() else {
            return;
        };
        self.follow_scrolled(&mut ranges, field);
        change(ranges.scrolled.entry(field).or_default());
        ranges.told += 1;
        self.ranges = Some(ranges);
    }

    /// Text that the app wrote is shown from its start. The editor puts the caret at its end and
    /// scrolls there.
    fn follow_scrolled(&self, ranges: &mut Ranges, field: u32) {
        let text = self.field_text(field);
        let known = ranges.scrolled.get(&field);
        if known.is_none_or(|known| known.text != text) {
            let written = known.is_some() && self.focus == Some(field);
            let scrolled = Scrolled {
                text: text.to_owned(),
                caret: written.then(|| units(text)),
                ..Default::default()
            };
            ranges.scrolled.insert(field, scrolled);
        }
    }

    /// The visible part of the first line of a range that shows, from the corner of `field`.
    pub(super) fn range_part(&mut self, field: u32, range: [u32; 2]) -> Option<Area> {
        let mut ranges = self.ranges.take()?;
        self.follow_scrolled(&mut ranges, field);
        let part = self.measure_range(&ranges, field, range.map(|at| at as usize));
        self.ranges = Some(ranges);
        part
    }

    fn measure_range(&self, ranges: &Ranges, field: u32, [start, end]: [usize; 2]) -> Option<Area> {
        let node = &self.snapshot.item(field)?.node;
        let meta = self.companion.node(field)?;
        if Kind::of(node.kind) != Some(Kind::Field) || meta.secure || meta.markup_markdown {
            return None;
        }
        let whole = self.field_text(field);
        let mut at = 0;
        let mut boundaries = std::iter::once(0).chain(whole.chars().map(|c| {
            at += c.len_utf16();
            at
        }));
        // The offsets ascend, so one pass finds both. Neither can split a surrogate pair.
        if start > end
            || !boundaries.any(|b| b == start)
            || start != end && !boundaries.any(|b| b == end)
        {
            return None;
        }
        let view = self.view();
        let several = several(&view, field);
        let border = Rect::snap(0., 0., node.width, node.height);
        let content = field_content(&view, field, border);
        let size = (content.w as f32, content.h as f32);
        let scrolled = &ranges.scrolled[&field];
        let caret = scrolled.caret.filter(|_| self.focus == Some(field));
        // Only the editor scrolls a single line.
        let hidden = match several || self.focus == Some(field) {
            true => scrolled.hidden,
            false => 0.,
        };
        let length = units(whole);
        let top = scrolled.at.min(length);
        let caret = caret.map(|at| at.min(length));
        let seen = top.min(caret.unwrap_or(top))..top.max(caret.unwrap_or(top));
        let facts = meta.paragraph.unwrap_or_default();
        let height = facts.line_height.filter(|&height| height > 0.);
        let pitch = height.unwrap_or(facts.size).clamp(1., font::LINE as f32);
        let (text, before, last) = match several {
            true => part(whole, seen, (size.1 / pitch).ceil() as usize + 1),
            false => (whole, 0, true),
        };
        let length = units(text);
        if end < before || start > before + length {
            return None;
        }
        let inside = |at: usize| at.saturating_sub(before).min(length);
        let (from, to) = (inside(start), inside(end));
        let point = |at: usize| at..at;
        let mut asked = vec![
            from..to,
            point(from),
            point(inside(top)),
            point(length),
            point(caret.map_or(0, inside)),
        ];
        // A line break has a place too, as in Chromium, so a blank line counts.
        let mut at = 0;
        asked.extend(text.chars().filter_map(|c| {
            let own = at;
            at += c.len_utf16();
            (c == '\n' && (from..to).contains(&own)).then(|| point(own))
        }));
        let found = ranges
            .text
            .boxes(&view, field, (text, before), size, &asked)?;
        let first = |index: usize| found.get(index)?.first().copied();
        let (row, end_of_text) = (first(2)?, first(3)?);
        let mut corner = match several {
            true => [0., row[1] + hidden],
            false => [hidden, 0.],
        };
        // The editor scrolls no further than it has to, and not past the end of the text.
        let axis = usize::from(several);
        let port = [size.0, size.1][axis];
        let extent = |area: Area| match several {
            true => area[3],
            false => 1.,
        };
        let most = (end_of_text[axis] + extent(end_of_text) - port).max(0.);
        if last && corner[axis] > most + 1. {
            corner[axis] = most;
        }
        if let Some(caret) = caret.and_then(|_| first(4)) {
            let near = caret[axis];
            corner[axis] = corner[axis].max(near + extent(caret) - port).min(near);
        }
        // A caret at the edge of the text's box stands inside it.
        let place = |&[x, y, _, height]: &Area| {
            let x = match x - corner[0] {
                past if past >= size.0 && past < size.0 + 1. => corner[0] + size.0 - 1.,
                _ => x,
            };
            [x, y, 1., height]
        };
        let mut lines: Vec<_> = found[0].iter().copied().filter(|a| a[2] > 0.).collect();
        lines.extend(found[5..].iter().flatten().map(place));
        if lines.is_empty() {
            lines.push(place(&first(1)?));
        }
        lines.sort_by(|a, b| a[1].total_cmp(&b[1]));
        let [x, y, w, h] = first_visible(&lines, corner, size)?;
        Some([content.x as f32 + x, content.y as f32 + y, w, h])
    }

    /// Measure again where the open popovers point at text, before a frame is painted. One whose
    /// range left the field closes.
    pub fn follow_ranges(&mut self) {
        let Some(ranges) = &mut self.ranges else {
            return;
        };
        let now = (self.snapshot.header.revision, self.focus, ranges.told);
        if std::mem::replace(&mut ranges.read, now) == now {
            return;
        }
        // An editor at its start says nothing. Know its text, so that a later write is seen as one.
        if let Some(field) = self.focused_field() {
            if let Some(mut ranges) = self.ranges.take() {
                self.follow_scrolled(&mut ranges, field);
                self.ranges = Some(ranges);
            }
        }
        let mut depth = 0;
        while let Some(open) = self.menus.stack.get(depth) {
            let source = open.opener.node;
            let command = open.command;
            depth += 1;
            let Some((range, was)) = command.and_then(|c| Some((c.range?, c.part))) else {
                continue;
            };
            let part = self.range_part(source, range);
            if part == was {
                continue;
            }
            if part.is_none() {
                depth -= 1;
                self.dismiss_menu(depth);
                continue;
            }
            if let Some(command) = &mut self.menus.stack[depth - 1].command {
                command.part = part;
            }
            self.stale = true;
        }
    }
}
