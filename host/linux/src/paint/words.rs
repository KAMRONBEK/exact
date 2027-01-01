//! The words a frame shows: a field's value, a control's label and a text node's lines.
use super::*;
use exact_scene::Role;

// Keep one bitmap cell beyond the left edge because ink can extend past a glyph's advance.
pub(super) fn field_tail(value: &str, width: i32, secure: bool) -> (&str, i32) {
    let mut end = 0;
    for (i, ch) in value.char_indices().rev() {
        end += font::glyph(if secure { '*' } else { ch }).0 as i32;
        if end - width >= u16::BITS as i32 {
            return (&value[i..], end);
        }
    }
    (value, end)
}

/// A field's text: what was last typed into it, until the engine publishes its value.
pub(crate) fn field_value<'a>(
    snapshot: &'a Snapshot,
    companion: &'a TerminalCompanion,
    typed: &'a HashMap<u32, String>,
    field: u32,
) -> &'a str {
    let held = snapshot.row::<Text>(field).map(|(_, text)| text.as_str());
    let published = companion.nodes.get(&field).and_then(|m| m.value.as_deref());
    let typed = typed.get(&field).map(String::as_str);
    typed.or(published).or(held).unwrap_or("")
}

/// A menu caption can include a trailing disclosure mark. Other
/// pressables with several labels keep each label's layout and ink.
pub fn single_caption(scene: &Snapshot, node: u32) -> bool {
    let Some(it) = scene.item(node) else {
        return false;
    };
    (it.children.len() <= 1 || scene.role(node) == Some(exact_scene::Role::Menuitem))
        && it.children.iter().all(|&id| {
            scene
                .item(id)
                .is_some_and(|item| Kind::of(item.node.kind) == Some(Kind::Text))
        })
}

/// A native button measures its face as one box. Its symbol and caption
/// can have zero-sized layout boxes even when both should be visible.
pub fn button_symbol(scene: &Snapshot, companion: &TerminalCompanion, node: u32) -> Option<u32> {
    let [image, caption] = scene.item(node)?.children.as_slice() else {
        return None;
    };
    let source = companion.nodes.get(image)?.image_source.as_deref()?;
    (source.starts_with("symbol:") && scene.row::<Text>(*caption).is_some()).then_some(*image)
}

/// A control's text nodes in reading order, without those that are not displayed.
pub fn label(snapshot: &Snapshot, control: u32) -> String {
    words(snapshot, control)
        .map(|(_, text)| text)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether `id` is a `group` inside the tree item `item`. As in a browser, the name of the item leaves out
/// what such a group holds.
pub fn named_apart(scene: &Snapshot, item: u32, id: u32) -> bool {
    scene.role(id) == Some(Role::Group) && scene.role(item) == Some(Role::Treeitem)
}

/// Whether a reader goes on with the element `part` inside an element that speaks for its contents. Only a
/// tree item holds others.
pub fn read_apart(speaker: Option<Role>, part: Option<Role>) -> bool {
    speaker == Some(Role::Treeitem) && matches!(part, Some(Role::Treeitem | Role::Group))
}

pub(super) fn words(snapshot: &Snapshot, control: u32) -> impl Iterator<Item = (u32, &str)> {
    let mut stack = vec![control];
    core::iter::from_fn(move || loop {
        let id = stack.pop()?;
        if let Some(item) = snapshot.item(id) {
            let shown = |child: &u32| !snapshot.display_none(*child);
            stack.extend(item.children.iter().rev().copied().filter(shown));
        }
        if let Some((_, text)) = snapshot.row::<Text>(id) {
            return Some((id, text.as_str()));
        }
    })
}

#[cfg(windows)]
impl View<'_> {
    pub fn captions(&self, button: u32) -> impl Iterator<Item = (u32, &str)> {
        words(self.snapshot, button).filter_map(|(id, text)| {
            let text = text.trim();
            (!text.is_empty()).then_some((id, text))
        })
    }

    pub fn caption_alignment(&self, button: u32) -> u32 {
        self.companion
            .caption(button)
            .alignment
            .or_else(|| {
                let (first, _) = self.captions(button).next()?;
                self.companion.caption(first).alignment
            })
            .unwrap_or(2)
    }
}

pub(super) fn text_scale(snapshot: &Snapshot, id: u32) -> u32 {
    let size = snapshot.row::<Font>(id).map(|(font, _)| font.size);
    let size = size.or(snapshot.row::<Heading>(id).map(|(heading, _)| heading.size));
    font::scale(size.unwrap_or(font::SIZE))
}

/// A text node's lines, broken as layout measured them.
pub(super) fn lines<const HARDWARE: bool>(
    snapshot: &Snapshot,
    frame: &mut Frame,
    label: Label<'_>,
    batch: &mut Option<&mut Vec<Quad>>,
    native: &mut impl Native,
) {
    let (rect, clip) = (label.rect, label.clip);
    // Wrapped text may extend below its box, but never above its first line.
    if rect.y >= clip.rect.y + clip.rect.h && !label.runs.iter().any(Run::tracks_hits) {
        return;
    }
    let scale = text_scale(snapshot, label.face);
    let alignment = snapshot
        .row::<TextStyle>(label.id)
        .map_or(0, |(style, _)| style.alignment);
    let grid = native.grid();
    let draw = |frame: &mut Frame, batch: &mut Option<&mut Vec<Quad>>, line: &str, at, ink| {
        if grid == crate::frame::Grid::ONE {
            caption::<HARDWARE>(frame, batch, line, at, scale, clip, ink);
        } else {
            flush::<HARDWARE>(frame, batch);
            frame.text_on(grid, line, at, scale, clip, ink);
        }
    };
    wrapped_for_paint(label, scale, |line, width, top| {
        let spare = rect.w - (width * scale) as i32;
        let left = rect.x + (spare.max(0) as f32 * font::xalign(alignment, false)) as i32;
        if label.runs.is_empty() {
            let line = font::hyphenated(line);
            draw(frame, batch, &line, (left, top), label.ink);
            return;
        }
        // Each line is a slice of the displayed text.
        let start = line.as_ptr() as usize - label.text.as_ptr() as usize;
        let end = start + line.len();
        let first = label.runs.partition_point(|r| r.bytes.end <= start);
        let runs = label.runs[first..].iter();
        let mut x = left;
        for run in runs.take_while(|r| r.bytes.start < end) {
            let part = &label.text[run.bytes.start.max(start)..run.bytes.end.min(end)];
            let part = if run.bytes.end >= end {
                font::hyphenated(part)
            } else {
                part.into()
            };
            let width = (part.chars().map(|c| font::glyph(c).0).sum::<u32>() * scale) as i32;
            // The measured line leaves out the space after its last glyph.
            let space = if run.bytes.end >= end { scale } else { 0 };
            let area = Rect::new(x, top, width - space as i32, (font::LINE * scale) as i32);
            run.record_hit(area);
            for &rgba in &run.backgrounds {
                fill_inline::<HARDWARE>(
                    frame,
                    batch,
                    native,
                    grid.rect(area),
                    grid.clip(clip),
                    rgba,
                );
            }
            if run.ink & 255 != 0 {
                draw(frame, batch, &part, (x, top), run.ink);
            }
            x += width;
        }
    });
}

pub(super) fn wrapped_for_paint(
    label: Label<'_>,
    scale: u32,
    mut emit: impl FnMut(&str, u32, i32),
) {
    let mut top = i64::from(label.rect.y);
    let clip = label.clip.rect;
    let bottom = i64::from(clip.y) + i64::from(clip.h);
    let height = i64::from(font::LINE) * i64::from(scale);
    // Wrapped text can overflow its box. Each extra line costs at least one byte.
    let text = label.text;
    let bound = height.saturating_mul(text.len() as i64 + 1);
    // Tab must reach a link even when none of its lines is visible yet.
    let links = label.runs.iter().any(Run::tracks_hits);
    if !links && bound <= i64::from(clip.y) - top {
        return;
    }
    let limit = Some(label.width / scale);
    let paint = &mut |line: &str, width| {
        emit(line, width, top as i32);
        top += height;
        links || top < bottom
    };
    font::each_line(text, limit, label.white_space, label.break_words, paint);
}
