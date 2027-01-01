//! Multi-run inline paragraph run collection (`LLP 1186.005` D1, `LLP 1186.003`).
//!
//! When a `Text` / `AbsentText` paragraph mounts child `Text` runs (`text`, `strong`,
//! `em`, `time` authored in Contract), collects those runs in tree order with their
//! authoritative `ComputedStyle` (including paint-only `color` and `text-decoration`)
//! and forwards them to `LayoutDriver::set_text_runs`.
use super::*;
#[cfg(any(exact_host_appkit, exact_run_room))]
use alloc::string::String;

#[cfg(all(test, exact_run_room))]
mod tests;

#[inline]
fn is_text_slot(kind: LayoutKind) -> bool {
    matches!(kind, LayoutKind::Text | LayoutKind::AbsentText)
}

/// Whether a box is an image that a paragraph can keep room for.
#[inline]
fn is_run_image(kind: LayoutKind) -> bool {
    cfg!(exact_run_room) && kind == LayoutKind::Image
}

/// A `display: none` run makes no run and no width (CSS Display 3 §2.5).
fn makes_runs(row: &LayoutRow) -> bool {
    (is_text_slot(row.kind) || is_run_image(row.kind))
        && row.style.get().display != crate::style_ir::Display::None
}

pub fn run_decorations(style: &ComputedStyle) -> u8 {
    #[cfg(exact_typography)]
    {
        style.effective_decoration()
    }
    #[cfg(not(exact_typography))]
    {
        style.text_decoration_line()
    }
}

#[cfg(exact_markdown_runs)]
impl crate::Turn<'_> {
    pub(super) fn set_markdown_runs(&mut self, id: SlotId, enabled: bool) -> Result<(), CoreFault> {
        self.stage(|s| {
            let Some(row) = s.layout.rows.get(id) else {
                return Ok(());
            };
            if !is_text_slot(row.kind) || row.markdown == enabled {
                return Ok(());
            }
            s.layout.edit(id, &mut s.scratch.journal)?.markdown = enabled;
            if let Some(driver) = s.layout_links.driver.as_mut() {
                driver.set_markdown(id, enabled)?;
            }
            if enabled || s.layout.paragraph_root(id) != Some(id) {
                s.layout.sync_paragraph_runs(
                    id,
                    None,
                    &mut s.scratch.journal,
                    &mut s.layout_links.driver,
                )?;
            } else if let Some(driver) = s.layout_links.driver.as_mut() {
                if s.layout.pending_paragraph.get() == Some(id) {
                    s.layout.pending_paragraph = CompactSlot::NONE;
                }
                driver.set_text_runs(id, None)?;
                s.layout.needs_flush = true;
            }
            Ok(())
        })
    }

    /// Set a text's declared atoms, or the faces its app supplies. A label or an icon can
    /// change what the paragraph measures, so its runs are read again.
    #[cfg(exact_inline_atoms)]
    pub fn set_atoms(
        &mut self,
        id: SlotId,
        faces: bool,
        text: Option<&str>,
    ) -> Result<(), CoreFault> {
        self.stage(|s| {
            let Some(row) = s.layout.rows.get(id) else {
                return Ok(());
            };
            if !is_text_slot(row.kind) {
                return Ok(());
            }
            let mut atoms = row.atoms.as_deref().cloned().unwrap_or_default();
            let held = if faces {
                &mut atoms.faces
            } else {
                &mut atoms.kinds
            };
            let text = text.unwrap_or_default();
            if held == text {
                return Ok(());
            }
            *held = text.into();
            let markdown = row.markdown;
            s.layout.edit(id, &mut s.scratch.journal)?.atoms = Some(alloc::rc::Rc::new(atoms));
            if markdown {
                s.layout.sync_paragraph_runs(
                    id,
                    None,
                    &mut s.scratch.journal,
                    &mut s.layout_links.driver,
                )?;
            }
            Ok(())
        })
    }
}

/// The runs of a paragraph, and the text and the room beside it that each belongs to.
#[derive(Default)]
struct Runs {
    list: Vec<OwnedTextRun>,
    #[cfg(exact_run_room)]
    rooms: Vec<(SlotId, [i32; 2])>,
    /// The paragraph goes from right to left.
    #[cfg(exact_run_room)]
    turned: bool,
}

/// The box that a percentage reads is not known yet, so it counts as nothing.
#[cfg(exact_run_room)]
fn room_units(length: crate::style_ir::StyleValue) -> i32 {
    length.length(0).ok().flatten().unwrap_or(0).max(0)
}

/// The border and the padding of an element in a paragraph before its texts, and those after them, in
/// 1/64 points. An image has its width before it.
#[cfg(exact_run_room)]
pub fn run_room(kind: LayoutKind, style: &ComputedStyle) -> [[i32; 2]; 2] {
    if kind == LayoutKind::Image {
        return [[0, room_units(style.width)], [0; 2]];
    }
    let border = style.layout_border();
    let [left, right] =
        [3, 1].map(|side| [(border[side] * 64.) as i32, room_units(style.padding[side])]);
    match style.direction {
        crate::style_ir::Direction::Rtl => [right, left],
        _ => [left, right],
    }
}

/// Whether the first letter goes from right to left. Signs and digits go with the letters around
/// them.
#[cfg(exact_run_room)]
fn reads_left(mut text: impl Iterator<Item = char>) -> Option<bool> {
    let letter = text.find(|c| c.is_alphabetic())?;
    Some(
        matches!(letter, '\u{590}'..='\u{8FF}' | '\u{FB1D}'..='\u{FDFF}'
        | '\u{FE70}'..='\u{FEFC}' | '\u{10800}'..='\u{10FFF}' | '\u{1E800}'..='\u{1EFFF}'),
    )
}

#[cfg(exact_run_room)]
impl Runs {
    /// Puts the horizontal border and padding of `element` before the first and after the last of
    /// its texts, which are the runs from `start` (CSS 2.2 §8.6). An image is one text with its
    /// own width before it.
    fn pad(&mut self, element: SlotId, start: usize, style: &ComputedStyle, kind: LayoutKind) {
        self.rooms.resize(self.list.len(), (element, [0; 2]));
        let own = start..self.list.len();
        let shown = |i: &usize| !self.list[*i].text.is_empty();
        // White space at the edge of a line can collapse, so a run with a word takes the room first.
        let stays = |i: &usize| {
            let run = &self.list[*i];
            let kept = matches!(run.whitespace, WHITE_SPACE_PRE | WHITE_SPACE_PRE_WRAP);
            shown(i) && (kept || !run.text.trim_ascii().is_empty())
        };
        let ends =
            |run: &dyn Fn(&usize) -> bool| Some((own.clone().find(run)?, own.clone().rfind(run)?));
        let found = ends(&stays)
            .or_else(|| ends(&shown))
            .or_else(|| ends(&|i| !self.list[*i].textless))
            .or_else(|| ends(&|_| true));
        let Some((first, last)) = found else {
            return;
        };
        let start = own.clone().find(shown).unwrap_or(first);
        // Pango shapes the joiner as a rectangle. Its em is the image height, which an image has only
        // after its styles.
        #[cfg(target_os = "linux")]
        if kind == LayoutKind::Image && room_units(style.height) > 0 {
            self.list[first].size = points(room_units(style.height));
        }
        if kind == LayoutKind::Image {
            let sides = [style.width, style.height].map(|v| points(room_units(v)));
            self.list[first].image = Some((element, sides));
        }
        let [before, after] = run_room(kind, style).map(|[border, padding]| border + padding);
        // The first of several texts is at the start side of the element only if they read in its
        // direction. One text can have one direction for the rooms of all elements around it.
        let (runs, own) = (own, style.direction == crate::style_ir::Direction::Rtl);
        let reads = |i: usize| reads_left(self.list[i].text.chars()) == Some(own);
        let turned = match first == last || (reads(first) && reads(last)) {
            true => own,
            false => self.turned,
        };
        // In Exact's own lines the room is before the white space that starts the element, unless that
        // space collapses or reads against the element. Between letters of both directions it reads
        // like the paragraph (UAX #9, N1 and N2).
        let moves = start < first && {
            let texts = self.list[..start].iter().rev();
            let mut before = texts.flat_map(|run| run.text.chars().rev()).peekable();
            let beside = before.peek().copied();
            let before = reads_left(before).unwrap_or(self.turned);
            let texts = self.list[first..].iter();
            let word = texts.flat_map(|run| run.text.chars());
            let word = reads_left(word.skip_while(|c| !c.is_alphanumeric()).take(1));
            let space = if word.is_none_or(|word| word == before) {
                before
            } else {
                self.turned
            };
            let stays = match beside {
                Some(beside) => !beside.is_ascii_whitespace(),
                // At the start of a paragraph the lines place the box of a space like the letters
                // after it.
                None => word == Some(own),
            };
            stays && space == own
        };
        let (start, lead) = if moves { (start, own) } else { (first, turned) };
        if kind != LayoutKind::Image && before + after > 0 {
            let room = if own {
                [after, before]
            } else {
                [before, after]
            };
            self.list[runs.start].elements.push(RunElement {
                runs,
                room: room.map(points),
                turned: own,
                at: [start, last],
            });
        }
        let sides = [
            (first, start, 0, before, lead),
            (last, last, 1, after, turned),
        ];
        for (i, at, side, units, turned) in sides {
            let places = places_room() && !self.list[i].textless;
            self.rooms[i].1[side] += if places { units } else { 0 };
            self.list[i].room[side] += points(units);
            if units == 0 {
                continue;
            }
            let run = &mut self.list[at];
            if run.placed == [0.; 2] {
                run.turned = turned;
            } else if run.turned != turned {
                run.turned = self.turned;
            }
            run.placed[side] += points(units);
        }
    }
}

/// Whether the host measures the room with the text and places it on the same line.
#[cfg(all(exact_run_room, not(test)))]
fn places_room() -> bool {
    cfg!(any(
        target_os = "linux",
        exact_host_appkit,
        all(
            target_os = "ios",
            not(any(exact_apple_canvas, exact_android_canvas))
        )
    ))
}
#[cfg(all(exact_run_room, test))]
use tests::places_room;

/// The text that a host measures for a run with room beside it, in points. Unicode reserves this
/// character for a program's own use. A line without words gets a joiner without width, so that
/// each host measures one. On Linux the word joiner is an image.
#[cfg(exact_run_room)]
pub(super) fn with_room([before, after]: [f32; 2], mut text: &str) -> String {
    if text.is_empty() {
        text = ["\u{2060}", "\u{FEFF}"][usize::from(cfg!(target_os = "linux"))];
    }
    if !places_room() {
        return text.into();
    }
    alloc::format!("\u{FDD0}{before} {after}\u{FDD0}{text}")
}

impl crate::CoreSession {
    /// Where the elements that `paints` picks stand on the lines of a paragraph, an outer element
    /// before the ones in it. The list is empty without such an element, or where the host breaks
    /// the lines. A host that calls this has to build its driver with `with_run_fragments`: without
    /// it a debug build stops here, and others get `InvalidPhase`.
    pub fn run_fragments(
        &self,
        paragraph: SlotId,
        paints: &dyn Fn(SlotId) -> bool,
    ) -> Result<driver::PlacedRuns, CoreFault> {
        let mut runs = Vec::new();
        let (layout, driver) = (&self.layout, self.layout_links.driver.as_deref());
        layout.find_runs(paragraph, paints, &mut None, &mut runs)?;
        let Some(driver) = driver.filter(|_| !runs.is_empty()) else {
            return Ok(Default::default());
        };
        runs.clear();
        // An element is around those in it, so the driver also needs the others with room beside them.
        #[cfg(exact_run_room)]
        let picks = &|id| paints(id) || layout.has_room(id);
        #[cfg(not(exact_run_room))]
        let picks = paints;
        layout.find_runs(paragraph, picks, &mut Some(0), &mut runs)?;
        #[cfg_attr(not(exact_run_room), allow(unused_mut))]
        let mut placed = driver.run_fragments(paragraph, &runs)?;
        #[cfg(exact_run_room)]
        placed.retain(|(id, _)| paints(*id) && layout.is_text(*id));
        Ok(placed)
    }
}

/// An uncoloured run can have the same pair as a black one. Two platform colours
/// can have the same fallback and resolve to different colours on the host.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Ink {
    pair: [u32; 2],
    coloured: bool,
    #[cfg(any(not(exact_core_product), exact_platform_paint))]
    platform: Option<u16>,
}

fn ink(style: &ComputedStyle) -> Ink {
    Ink {
        pair: [style.color, style.dark],
        coloured: style.text.colour(),
        #[cfg(any(not(exact_core_product), exact_platform_paint))]
        platform: match style.extension(StylePropId::COLOR) {
            Some(StyleValue::PlatformColor(key, _)) => Some(key),
            _ => None,
        },
    }
}

impl LayoutSeam {
    fn paragraph_root(&self, mut slot: SlotId) -> Option<SlotId> {
        let row = self.rows.get(slot)?;
        let mut root = is_text_slot(row.kind).then_some(slot);
        if root.is_none() && !is_run_image(row.kind) {
            return None;
        }
        while let Some(parent) = self.rows.get(slot).and_then(|r| r.parent) {
            let Some(prow) = self.rows.get(parent) else {
                break;
            };
            if !is_text_slot(prow.kind) {
                break;
            }
            root = Some(parent);
            slot = parent;
        }
        root
    }

    /// The output of a row. A run shrinks by as much as its paragraph, and a version of a
    /// `-exact-view-that-fits` box that layout did not choose has no display.
    pub(super) fn row_output(&self, row: &LayoutRow, style: &ComputedStyle) -> LayoutOutput {
        #[cfg_attr(not(any(exact_text_fit, exact_view_that_fits)), allow(unused_mut))]
        let mut output = row.output_with_style(style);
        #[cfg(exact_view_that_fits)]
        if !row.participates
            && !row.kind.is_top_layer()
            && (row.parent)
                .and_then(|parent| self.rows.get(parent))
                .is_some_and(|parent| parent.style.get().view_that_fits())
        {
            output.display = crate::style_ir::Display::None;
        }
        #[cfg(exact_text_fit)]
        if let Some(root) = (row.parent)
            .filter(|_| is_text_slot(row.kind))
            .and_then(|parent| self.rows.get(self.paragraph_root(parent)?))
            .filter(|root| root.shrunk != 0)
        {
            let from = font_size(root.kind, &root.style.get()).units;
            let own = font_size(row.kind, style).units;
            output.text = output.text.resized();
            output.font_size = points::shrunk_size(own, root.shrunk, from);
        }
        output
    }

    /// Mark the children of a box that becomes a `-exact-view-that-fits` box or stops being one.
    /// `row_output` reads that of the box.
    #[cfg(exact_view_that_fits)]
    pub(super) fn touch_versions(
        &mut self,
        owner: SlotId,
        j: &mut TxnJournal,
    ) -> Result<(), CoreFault> {
        let mut next = self.row(owner)?.first.get();
        while let Some(id) = next {
            j.before_layout(id, &mut self.rows)?;
            next = self.row(id)?.next.get();
        }
        Ok(())
    }

    /// Mark the runs of a paragraph that shrinks to another size.
    #[cfg(exact_text_fit)]
    pub(super) fn touch_runs(
        rows: &mut PagedColumn<LayoutRow>,
        j: &mut TxnJournal,
        paragraph: SlotId,
    ) -> Result<(), CoreFault> {
        let mut next = rows.get(paragraph).and_then(|row| row.first.get());
        while let Some(id) = next {
            j.before_layout(id, rows)?;
            Self::touch_runs(rows, j, id)?;
            next = rows.get(id).and_then(|row| row.next.get());
        }
        Ok(())
    }

    #[cfg(exact_markdown_runs)]
    fn read_markdown(&self, row: &LayoutRow) -> Result<Vec<OwnedTextRun>, CoreFault> {
        let style = row.style.get();
        #[cfg(not(exact_inline_atoms))]
        let read = self.markdown_runs.ok_or(CoreFault::InvalidPlan)?;
        #[cfg(exact_inline_atoms)]
        let none = AtomSource::default();
        #[cfg(exact_inline_atoms)]
        let read = {
            let read = self.markdown_runs.as_ref().ok_or(CoreFault::InvalidPlan)?;
            let atoms = row.atoms.as_deref().unwrap_or(&none);
            move |text: &str, style: &ComputedStyle| read(text, style, atoms)
        };
        // The reader transforms the words it shows, never the source.
        Ok(row.text.with_str(|text| read(text, &style)))
    }

    #[cfg(exact_run_room)]
    pub(super) fn has_room(&self, id: SlotId) -> bool {
        let row = self.rows.get(id);
        row.is_some_and(|row| run_room(row.kind, &row.style.get()) != [[0; 2]; 2])
    }

    #[cfg(exact_run_room)]
    pub(super) fn is_text(&self, id: SlotId) -> bool {
        self.rows.get(id).is_some_and(|row| is_text_slot(row.kind))
    }

    /// The elements in a paragraph that `paints` picks, in tree order, each with the numbers of its
    /// texts among those that `collect_descendant_runs` finds. `None` for `next` counts no texts,
    /// which reads no Markdown.
    pub(super) fn find_runs(
        &self,
        slot: SlotId,
        paints: &dyn Fn(SlotId) -> bool,
        next: &mut Option<usize>,
        out: &mut Vec<(SlotId, core::ops::Range<usize>)>,
    ) -> Result<(), CoreFault> {
        let mut cur = self.rows.get(slot).and_then(|r| r.first.get());
        while let Some((child, row)) = cur.and_then(|id| Some((id, self.rows.get(id)?))) {
            cur = row.next.get();
            if !makes_runs(row) {
                continue;
            }
            let picked = paints(child).then_some(out.len());
            if picked.is_some() {
                out.push((child, next.unwrap_or(0)..0));
            }
            let before = *next;
            let nested = row.first.is_some() && !row.formatted_time;
            if nested {
                self.find_runs(child, paints, next, out)?;
            } else if let Some(next) =
                (next.as_mut()).filter(|_| row.kind != LayoutKind::AbsentText)
            {
                #[cfg(exact_markdown_runs)]
                let texts = match row.markdown {
                    true => self.read_markdown(row)?.len(),
                    false => 1,
                };
                #[cfg(not(exact_markdown_runs))]
                let texts = 1;
                *next += texts;
            }
            if *next == before && (nested || row.kind == LayoutKind::AbsentText) {
                *next = next.map(|next| next + 1);
            }
            if let Some(at) = picked {
                out[at].1.end = next.unwrap_or(0);
            }
        }
        Ok(())
    }

    fn collect_descendant_runs(
        &self,
        slot: SlotId,
        para_ink: Ink,
        out: &mut Runs,
    ) -> Result<(), CoreFault> {
        let mut cur = self.rows.get(slot).and_then(|r| r.first.get());
        while let Some(child) = cur {
            let Some(row) = self.rows.get(child) else {
                break;
            };
            let next = row.next.get();
            if makes_runs(row) {
                let start = out.list.len();
                let nested = row.first.is_some() && !row.formatted_time;
                if nested {
                    self.collect_descendant_runs(child, para_ink, out)?;
                }
                // An element without text has a line height and padding all the same (CSS 2.2 §10.8.1).
                let absent = nested || row.kind == LayoutKind::AbsentText;
                let textless = absent && out.list.len() == start;
                if textless || !absent {
                    let style = row.style.get();
                    let color_rgba = if ink(&style) != para_ink {
                        style.color
                    } else {
                        0
                    };
                    #[cfg(exact_markdown_runs)]
                    if row.markdown {
                        let mut runs = self.read_markdown(row)?;
                        for run in &mut runs {
                            run.color_rgba = color_rgba;
                        }
                        out.list.append(&mut runs);
                        #[cfg(exact_run_room)]
                        out.pad(child, start, &style, row.kind);
                        cur = next;
                        continue;
                    }
                    let font = font_size(row.kind, &style);
                    let transform = style.text_transform();
                    let text = row.text.with_str(|text| {
                        let text = match row.kind {
                            _ if textless => "",
                            // An image is a word joiner with room for it.
                            kind if is_run_image(kind) => "\u{2060}",
                            _ => text,
                        };
                        crate::style_ir::apply_text_transform(text, transform).into_owned()
                    });
                    let typography = style.typography();
                    out.list.try_reserve(1)?;
                    out.list.push(OwnedTextRun {
                        whitespace: typography.whitespace,
                        overflow_wrap: typography.overflow_wrap,
                        text,
                        size: font.points(),
                        weight: font.weight,
                        face: font.face,
                        leading: font.leading(),
                        letter_spacing: f32::from_bits(typography.spacing),
                        color_rgba,
                        decorations: run_decorations(&style),
                        language: typography.language,
                        textless,
                        #[cfg(exact_text_fit)]
                        own: (font.units, style.text.start),
                        ..Default::default()
                    });
                }
                #[cfg(exact_run_room)]
                out.pad(child, start, &row.style.get(), row.kind);
            }
            cur = next;
        }
        Ok(())
    }

    /// Mounting a paragraph visits its children in order. Keep just its root until the
    /// next paragraph or layout read so the driver never journals each longer prefix.
    pub(super) fn sync_paragraph_runs(
        &mut self,
        slot: SlotId,
        was_child_of: Option<SlotId>,
        j: &mut TxnJournal,
        driver: &mut Option<Box<dyn LayoutDriver>>,
    ) -> Result<(), CoreFault> {
        if cfg!(exact_text_root) {
            return Ok(());
        }
        let Some(para) = self.paragraph_root(was_child_of.unwrap_or(slot)) else {
            return Ok(());
        };
        if self.pending_paragraph.get() == Some(para) {
            return Ok(());
        }
        let row = self.row(para)?;
        #[cfg(exact_markdown_runs)]
        let plain = !row.markdown;
        #[cfg(not(exact_markdown_runs))]
        let plain = true;
        if plain && row.first.is_none() && was_child_of.is_none() {
            return Ok(());
        }
        self.flush_paragraph(j, driver)?;
        self.pending_paragraph = CompactSlot::some(para);
        self.needs_flush = true;
        Ok(())
    }

    pub(super) fn flush_paragraph(
        &mut self,
        _j: &mut TxnJournal,
        driver: &mut Option<Box<dyn LayoutDriver>>,
    ) -> Result<(), CoreFault> {
        if cfg!(exact_text_root) {
            return Ok(());
        }
        let Some(para) = core::mem::take(&mut self.pending_paragraph).get() else {
            return Ok(());
        };
        let Some(prow) = self.rows.get(para) else {
            return Ok(());
        };
        #[cfg(exact_markdown_runs)]
        if prow.markdown && prow.first.is_none() {
            if let Some(d) = driver.as_mut() {
                let runs = self.read_markdown(prow)?;
                d.set_text_runs(para, Some(runs.into_boxed_slice()))?;
            }
            return Ok(());
        }
        let para_ink = ink(&prow.style.get());
        let mut runs = Runs::default();
        #[cfg(exact_run_room)]
        {
            runs.turned = prow.style.get().direction == crate::style_ir::Direction::Rtl;
        }
        if prow.first.is_some() && !prow.formatted_time {
            self.collect_descendant_runs(para, para_ink, &mut runs)?;
        }
        #[cfg(exact_run_room)]
        {
            // An element can become a paragraph of its own.
            runs.rooms.push((para, [0; 2]));
            for leaf in runs.rooms.chunk_by(|a, b| a.0 == b.0) {
                let (id, sum) = (leaf[0].0, |side| leaf.iter().map(|r| r.1[side]).sum());
                let room = [sum(0), sum(1)];
                if self.row(id)?.room != room {
                    self.edit(id, _j)?.room = room;
                }
            }
        }
        let runs = runs.list;
        let payload = (!runs.is_empty()).then(|| runs.into_boxed_slice());
        if let Some(d) = driver.as_mut() {
            d.set_text_runs(para, payload)?;
        }
        Ok(())
    }
}

// The native measure callback takes one whitespace mode per paragraph. Resolve
// its runs here on Tier 1, leaving source strings and Tier 2 offsets intact.
#[cfg(exact_host_appkit)]
pub(super) fn mac_measure_text(
    runs: &[OwnedTextRun],
    mut paragraph: crate::style_ir::TypographyRows,
) -> (crate::style_ir::TypographyRows, Vec<String>) {
    const PRE_LINE: u8 = 3;
    if !runs
        .iter()
        .any(|r| r.text.bytes().any(|b| b.is_ascii_whitespace()))
    {
        return (paragraph, Vec::new());
    }
    let mut result: Vec<String> = Vec::with_capacity(runs.len());
    let mut pending: Option<usize> = None;
    let mut after_cr = false;
    let mut at_start = true;
    for (i, run) in runs.iter().enumerate() {
        let preserve = matches!(run.whitespace, WHITE_SPACE_PRE | WHITE_SPACE_PRE_WRAP);
        let lines = preserve || run.whitespace == PRE_LINE;
        result.push(String::with_capacity(run.text.len()));
        for ch in run.text.chars() {
            let pair = after_cr && ch == '\n';
            after_cr = ch == '\r';
            if pair {
                continue;
            }
            if lines && matches!(ch, '\r' | '\n') {
                pending = None;
                result[i].push('\n');
                at_start = true;
            } else if !preserve && ch.is_ascii_whitespace() {
                if !at_start {
                    pending.get_or_insert(i);
                }
            } else {
                if let Some(previous) = pending.take() {
                    result[previous].push(' ');
                }
                result[i].push(ch);
                at_start = false;
            }
        }
    }
    // Keep the paragraph's wrapping and clamp, but never trim a run again.
    if paragraph.whitespace == WHITE_SPACE_NOWRAP {
        paragraph.clamp = 1;
    }
    paragraph.whitespace = match paragraph.whitespace {
        WHITE_SPACE_NOWRAP | WHITE_SPACE_PRE => WHITE_SPACE_PRE,
        _ => WHITE_SPACE_PRE_WRAP,
    };
    (paragraph, result)
}
