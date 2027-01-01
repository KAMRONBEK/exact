//! Bodies that differ only in their operands, stored as one body and the operands of each use.
//!
//! A use keeps its place among the pool's addresses, so every [`Code`] reads as it would from a
//! pool that holds each body in full. The bytes of a use are made when they are read.
//!
//! The wire form is a run of little-endian `u32` words: the counts of shapes and uses, a row for
//! each shape, a row for each use, the holes of each shape and the values of each use.
use super::pages::{OnceBox, SharedPage};
use super::{CodePool, CodeReader, CodeSlice};
use crate::bytes::Reader;
use crate::{Code, Opcode, Operand, PlanError};
use alloc::{borrow::Cow, boxed::Box, vec::Vec};
use core::{mem::size_of_val, ops::Range};

#[cfg(all(test, not(exact_core_no_std)))]
mod tests;

/// A body that others repeat. It is stored in full and is a body of the plan itself.
#[derive(Debug)]
struct Shape {
    /// Where the pool has it, as the plan's rows name it.
    at: u32,
    /// Where the stored pool has it.
    stored: Code,
    /// The words that each use has.
    values: usize,
    /// Its holes, as a range of bytes of the wire form.
    holes: Range<usize>,
    fits: Fits,
}

/// How the instructions of a shape depend on the ones around them.
#[derive(Debug, Default, Clone, Copy)]
struct Fits {
    /// An instruction with a hole is checked together with the one before it.
    ordered: bool,
    /// The step that runs a list callback depends on what the callback does.
    lists: bool,
}

/// A body that repeats `shape` with other operands.
#[derive(Debug)]
struct Use {
    at: u32,
    len: u32,
    /// The bytes of the uses before it, which the stored pool lacks.
    before: u32,
    shape: u32,
    /// Its first value, as a byte of the wire form.
    values: usize,
}

impl Use {
    fn end(&self) -> u32 {
        self.at + self.len
    }

    /// The stored bytes before it.
    fn stored(&self) -> u32 {
        self.at - self.before
    }
}

/// A place in a shape that takes a value of the use.
struct Hole {
    /// The instruction that the place belongs to.
    pc: usize,
    /// The place inside that instruction, and its width in bytes.
    at: usize,
    width: usize,
    value: usize,
}

const SHAPE_WORDS: usize = 4;
const USE_WORDS: usize = 2;
const HOLE_WORDS: usize = 2;

impl Hole {
    fn read(words: &[u8]) -> Self {
        let place = word(words, 1);
        Self {
            pc: word(words, 0) as usize,
            at: (place & 0xf) as usize,
            width: (place >> 4 & 0xf) as usize,
            value: (place >> 8) as usize,
        }
    }

    fn write(&self, out: &mut Vec<u8>) {
        let place = self.at | self.width << 4 | self.value << 8;
        for word in [self.pc, place] {
            out.extend((word as u32).to_le_bytes());
        }
    }
}

fn word(bytes: &[u8], index: usize) -> u32 {
    let at = index * 4;
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

/// Whether the operands of `op` decide where the body goes next. Such a body has a shape of
/// its own.
fn jumps(op: Opcode) -> bool {
    use Opcode::*;
    matches!(op, Jump | JumpIfFalse | JumpIfNone | Map | Filter)
}

/// Whether the check of `op` depends on the instruction before it.
fn ordered(op: Opcode) -> bool {
    #[cfg(exact_send_keys)]
    if matches!(op, Opcode::SendKey | Opcode::PendingKey) {
        return true;
    }
    op == Opcode::Send
}

/// The places of an instruction that can take a value: each operand, a number as two halves.
fn places(op: Opcode) -> impl Iterator<Item = (usize, usize)> {
    let mut next = 1;
    let widths = op.operands().iter().flat_map(|operand| match operand {
        Operand::U8 | Operand::Enum(_) => [1, 0],
        Operand::U16 => [2, 0],
        Operand::U32 | Operand::Str | Operand::Idx(_) => [4, 0],
        Operand::F64 => [4, 4],
    });
    widths.filter(|&width| width != 0).map(move |width| {
        next += width;
        (next - width, width)
    })
}

/// The use that was read last and its body. The checks of one style read its body dozens of times.
type Last = Option<(u32, SharedPage)>;
#[cfg(not(exact_core_no_std))]
pub(super) type LastLock = std::sync::Mutex<Last>;
#[cfg(exact_core_no_std)]
pub(super) type LastLock = core::cell::RefCell<Last>;

/// A pool with shared shapes.
#[derive(Debug)]
pub(crate) struct Shapes {
    stored: CodePool,
    wire: Cow<'static, [u8]>,
    shapes: Vec<Shape>,
    uses: Vec<Use>,
    len: usize,
    last: LastLock,
    materialized: OnceBox,
}

fn with<R>(last: &LastLock, f: impl FnOnce(&mut Last) -> R) -> R {
    #[cfg(not(exact_core_no_std))]
    let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
    #[cfg(exact_core_no_std)]
    let mut last = last.borrow_mut();
    f(&mut last)
}

fn refuse(row: usize, field: &'static str) -> PlanError {
    PlanError::BadReference {
        table: "code_shapes",
        row: row as u32,
        field,
    }
}

impl Shapes {
    /// Read the wire form for a pool whose stored bytes `code` reads. Every shape is walked once:
    /// its holes have to be operands of its instructions. [`Self::store`] gives the bytes a place.
    pub(super) fn new(
        code: &mut CodeReader<'_>,
        wire: Cow<'static, [u8]>,
    ) -> Result<Self, PlanError> {
        let stored_len = code.len();
        let bytes = &wire[..];
        let mut r = Reader::new(bytes);
        let (shape_count, use_count) = (r.u32()? as usize, r.u32()? as usize);
        let mut rows = |count: usize, words: usize| {
            let len = count.checked_mul(words * 4).ok_or(refuse(0, "count"))?;
            let start = r.position();
            r.bytes(len).map(|rows| (start, rows))
        };
        let (_, shape_rows) = rows(shape_count, SHAPE_WORDS)?;
        let (_, use_rows) = rows(use_count, USE_WORDS)?;
        let mut shapes = Vec::with_capacity(shape_count);
        for row in shape_rows.chunks_exact(SHAPE_WORDS * 4) {
            let (start, holes) = rows(word(row, 3) as usize, HOLE_WORDS)?;
            shapes.push(Shape {
                at: 0,
                stored: Code {
                    offset: word(row, 0),
                    len: word(row, 1),
                },
                values: word(row, 2) as usize,
                holes: start..start + holes.len(),
                fits: Fits::default(),
            });
        }
        let (mut uses, mut before) = (Vec::<Use>::with_capacity(use_count), 0);
        for (i, row) in use_rows.chunks_exact(USE_WORDS * 4).enumerate() {
            let (at, shape) = (word(row, 0), word(row, 1));
            let row = shapes.get(shape as usize).ok_or(refuse(i, "shape"))?;
            // Uses are in the order of their addresses.
            let earlier = uses.last().map_or(0, Use::end);
            if at < earlier || (at - before) as usize > stored_len {
                return Err(refuse(i, "use"));
            }
            let (values, _) = rows(row.values, 1)?;
            let len = row.stored.len;
            uses.push(Use {
                at,
                len,
                before,
                shape,
                values,
            });
            let total = stored_len as u64 + u64::from(before) + u64::from(len);
            if total > crate::bytes::MAX_COUNT as u64 {
                return Err(PlanError::BadCount(total as u32));
            }
            before += len;
        }
        if !r.is_empty() {
            return Err(refuse(use_count, "values"));
        }
        let mut earlier = 0;
        for (i, shape) in shapes.iter_mut().enumerate() {
            // Shapes are in the order of their addresses, as uses are.
            if shape.stored.offset < earlier {
                return Err(refuse(i, "code"));
            }
            // A use of an empty shape could have the same range as the shape.
            let body = (code.get(shape.stored))
                .filter(|body| !body.is_empty())
                .ok_or(refuse(i, "code"))?;
            let next = uses.partition_point(|u| u.stored() <= shape.stored.offset);
            let end = shape.stored.offset + shape.stored.len;
            if uses.get(next).is_some_and(|u| u.stored() < end) {
                return Err(refuse(i, "code"));
            }
            earlier = end;
            shape.fits = holes_fit(&body, &bytes[shape.holes.clone()], shape.values)
                .ok_or(refuse(i, "holes"))?;
            let before = uses[..next].last().map_or(0, |u| u.before + u.len);
            shape.at = shape.stored.offset + before;
        }
        let len = stored_len + before as usize;
        Ok(Self {
            stored: CodePool::default(),
            wire,
            shapes,
            uses,
            len,
            last: LastLock::default(),
            materialized: OnceBox::new(),
        })
    }

    pub(super) fn len(&self) -> usize {
        self.len
    }

    pub(super) fn store(&mut self, stored: CodePool) {
        self.stored = stored;
    }

    pub(super) fn stored(&self) -> &CodePool {
        &self.stored
    }

    pub(super) fn wire(&self) -> &[u8] {
        &self.wire
    }

    pub(super) fn is_materialized(&self) -> bool {
        self.materialized.get().is_some()
    }

    pub(super) fn owned_bytes(&self) -> usize {
        let wire = match &self.wire {
            Cow::Borrowed(_) => 0,
            Cow::Owned(bytes) => bytes.len(),
        };
        let rows = size_of_val(&self.shapes[..]) + size_of_val(&self.uses[..]);
        let full = self.materialized.get().map_or(0, |bytes| bytes.len());
        let last = with(&self.last, |last| {
            last.as_ref().map_or(0, |(_, body)| body.len())
        });
        self.stored.owned_bytes() + wire + rows + full + last
    }

    fn values(&self, used: &Use) -> &[u8] {
        let len = self.shapes[used.shape as usize].values * 4;
        &self.wire[used.values..used.values + len]
    }

    fn holes(&self, shape: &Shape) -> impl Iterator<Item = Hole> + '_ {
        (self.wire[shape.holes.clone()].chunks_exact(HOLE_WORDS * 4)).map(Hole::read)
    }

    /// The number of uses that start at or before `at`.
    fn uses_to(&self, at: usize) -> usize {
        self.uses.partition_point(|u| u.at as usize <= at)
    }

    /// The body at `code`.
    pub(super) fn get(&self, code: Code) -> Option<CodeSlice<'_>> {
        self.get_with(code, &self.last, |c| self.stored.range(c))
    }

    /// The body at `code`, whose stored bytes come from `read`. `last` keeps the use that was
    /// read. A range that covers a part of a use is no body.
    pub(super) fn get_with<'a>(
        &'a self,
        code: Code,
        last: &LastLock,
        read: impl FnOnce(Code) -> Option<CodeSlice<'a>>,
    ) -> Option<CodeSlice<'a>> {
        let (start, len) = (code.offset as usize, code.len as usize);
        if len == 0 {
            return (start <= self.len).then(|| CodeSlice::borrowed(&[]));
        }
        let next = self.uses_to(start);
        let mut before = 0;
        if let Some(used) = next.checked_sub(1).map(|i| &self.uses[i]) {
            if code.offset < used.end() {
                if used.at != code.offset || used.len != code.len {
                    return None;
                }
                let held = with(last, |last| match last {
                    Some((at, body)) if *at == used.at => Some(body.clone()),
                    _ => None,
                });
                let body = match held {
                    Some(body) => body,
                    None => {
                        let body = self.fill(used, read)?;
                        with(last, |last| *last = Some((used.at, body.clone())));
                        body
                    }
                };
                return Some(CodeSlice::from_page(body, 0, used.len as usize));
            }
            before = used.before + used.len;
        }
        if (self.uses.get(next)).is_some_and(|u| u.at as usize - start < len) {
            return None;
        }
        read(Code {
            offset: code.offset - before,
            len: code.len,
        })
    }

    fn fill<'a>(
        &'a self,
        used: &Use,
        read: impl FnOnce(Code) -> Option<CodeSlice<'a>>,
    ) -> Option<SharedPage> {
        let shape = &self.shapes[used.shape as usize];
        let mut body = SharedPage::from(read(shape.stored)?.as_slice());
        let bytes = SharedPage::get_mut(&mut body).expect("a body that nothing else holds yet");
        let values = self.values(used);
        for hole in self.holes(shape) {
            let value = word(values, hole.value).to_le_bytes();
            let at = hole.pc + hole.at;
            bytes[at..at + hole.width].copy_from_slice(&value[..hole.width]);
        }
        Some(body)
    }

    fn used(&self, code: Code) -> Option<&Use> {
        let used = &self.uses[self.uses_to(code.offset as usize).checked_sub(1)?];
        (used.at == code.offset && used.len == code.len).then_some(used)
    }

    /// The shape of the body at `code`, which is `code` itself for a shape. None for any other
    /// body.
    pub(super) fn shape(&self, code: Code) -> Option<Code> {
        let shape = match self.used(code) {
            Some(used) => &self.shapes[used.shape as usize],
            None => {
                let found = self.shapes.binary_search_by_key(&code.offset, |s| s.at);
                let shape = &self.shapes[found.ok()?];
                (shape.stored.len == code.len).then_some(shape)?
            }
        };
        Some(Code {
            offset: shape.at,
            len: shape.stored.len,
        })
    }

    /// Where the stored pool has the instructions of `code`: those of its shape for a use.
    pub(super) fn stored_at(&self, code: Code) -> Option<Code> {
        if let Some(used) = self.used(code) {
            return Some(self.shapes[used.shape as usize].stored);
        }
        let mut at = None;
        self.get_with(code, &LastLock::default(), |c| {
            at = Some(c);
            None
        });
        at
    }

    /// The shape of the body at `code`, and the instructions that `code` changes, one after
    /// another with a `Return`. With a valid shape these decide whether the body is valid. None
    /// for any other body, and for one whose instructions have to be read in order. With `lists`,
    /// a callback of a list is such an instruction.
    #[cfg(not(exact_text_root))]
    pub(super) fn changed<'a>(
        &'a self,
        code: Code,
        lists: bool,
        read: impl FnOnce(Code) -> Option<CodeSlice<'a>>,
    ) -> Option<(Code, Vec<u8>)> {
        let used = self.used(code)?;
        let shape = &self.shapes[used.shape as usize];
        if shape.fits.ordered || lists && shape.fits.lists {
            return None;
        }
        let body = self.fill(used, read)?;
        let mut changed = Vec::new();
        let mut last = usize::MAX;
        for hole in self.holes(shape) {
            if hole.pc != last {
                last = hole.pc;
                let width = usize::from(Opcode::WIDTHS[body[last] as usize]);
                changed.extend_from_slice(&body[last..last + width]);
            }
        }
        changed.push(Opcode::Return as u8);
        let shape = Code {
            offset: shape.at,
            len: used.len,
        };
        Some((shape, changed))
    }

    /// Read the bodies while `stored` reads the stored pool.
    pub(super) fn reader<'a>(&'a self, stored: CodeReader<'a>) -> CodeReader<'a> {
        CodeReader::Shaped(self, Box::new((stored, LastLock::default())))
    }

    /// Append every body in full.
    pub(super) fn write_all(&self, out: &mut Vec<u8>) {
        let stored = self.stored.contiguous();
        let mut done = 0;
        for used in &self.uses {
            let next = used.stored() as usize;
            out.extend_from_slice(&stored[done..next]);
            done = next;
            let body = self.fill(used, |c| {
                let at = c.offset as usize;
                Some(CodeSlice::borrowed(&stored[at..at + c.len as usize]))
            });
            out.extend_from_slice(&body.expect("a shape is in the stored pool"));
        }
        out.extend_from_slice(&stored[done..]);
    }

    pub(super) fn materialize(&self) -> &[u8] {
        self.materialized.get_or_init(|| {
            let mut out = Vec::with_capacity(self.len);
            self.write_all(&mut out);
            out.into_boxed_slice()
        })
    }
}

/// Whether each hole is an operand of the body and takes one of `values`.
fn holes_fit(body: &[u8], holes: &[u8], values: usize) -> Option<Fits> {
    let mut holes = holes
        .chunks_exact(HOLE_WORDS * 4)
        .map(Hole::read)
        .peekable();
    let mut fits = Fits::default();
    for ins in crate::bytecode::instructions(body) {
        let ins = ins.ok()?;
        if jumps(ins.op) {
            fits.lists |= matches!(ins.op, Opcode::Map | Opcode::Filter);
            continue;
        }
        for (at, width) in places(ins.op) {
            let here = |h: &Hole| (h.pc, h.at, h.width) == (ins.pc, at, width) && h.value < values;
            if holes.next_if(here).is_some() {
                fits.ordered |= ordered(ins.op);
            }
        }
    }
    holes.next().is_none().then_some(fits)
}

/// The least bytes of a body worth sharing. A read of a use copies its shape, and a large plan
/// has many times more short bodies than long ones.
const LEAST_BODY: u32 = 1024;

/// The least bytes that sharing saves in one plan. A smaller saving is not worth a plan that a
/// host built before this form refuses.
const LEAST_SAVING: usize = 32 * 1024;

/// A shape and the bodies that repeat it, found in a pool that holds each in full.
struct Found {
    code: Code,
    holes: Vec<Hole>,
    /// The address of each use and its values.
    uses: Vec<(u32, Vec<u32>)>,
}

/// The body with each operand that a use may change set to zero.
fn skeleton(body: &[u8]) -> Option<Vec<u8>> {
    let mut out = body.to_vec();
    for ins in crate::bytecode::instructions(body) {
        let ins = ins.ok()?;
        if !jumps(ins.op) {
            let end = ins.pc + usize::from(Opcode::WIDTHS[ins.op as usize]);
            out[ins.pc + 1..end].fill(0);
        }
    }
    Some(out)
}

fn compare(pool: &[u8], bodies: &[Code]) -> Option<Found> {
    use alloc::collections::BTreeMap;
    let bytes = |c: &Code| &pool[c.offset as usize..(c.offset + c.len) as usize];
    let (first, rest) = bodies.split_first()?;
    let shape = bytes(first);
    let (mut holes, mut columns) = (Vec::new(), BTreeMap::new());
    for ins in crate::bytecode::instructions(shape) {
        let ins = ins.ok()?;
        for (at, width) in places(ins.op) {
            let place = ins.pc + at..ins.pc + at + width;
            if rest
                .iter()
                .all(|c| bytes(c)[place.clone()] == shape[place.clone()])
            {
                continue;
            }
            let column: Vec<u32> = (rest.iter())
                .map(|c| {
                    let mut value = [0; 4];
                    value[..width].copy_from_slice(&bytes(c)[place.clone()]);
                    u32::from_le_bytes(value)
                })
                .collect();
            // Places that change together take one value.
            let next = columns.len();
            holes.push(Hole {
                pc: ins.pc,
                at,
                width,
                value: *columns.entry(column).or_insert(next),
            });
        }
    }
    let mut uses: Vec<_> = (rest.iter())
        .map(|c| (c.offset, alloc::vec![0; columns.len()]))
        .collect();
    for (column, value) in columns {
        for (used, word) in uses.iter_mut().zip(column) {
            used.1[value] = word;
        }
    }
    let found = Found {
        code: *first,
        holes,
        uses,
    };
    // A value has 24 bits for its index in a hole.
    let fits = found.uses.first()?.1.len() < 1 << 24;
    (fits && found.saving() > 0).then_some(found)
}

impl Found {
    fn saving(&self) -> usize {
        let values = self.uses.first().map_or(0, |(_, values)| values.len());
        let each = (self.code.len as usize).saturating_sub(4 * (USE_WORDS + values));
        (self.uses.len() * each).saturating_sub(4 * (SHAPE_WORDS + HOLE_WORDS * self.holes.len()))
    }
}

/// Share the bodies at `ranges`, all the bodies of `pool`, or none if that saves too little or
/// no plan can hold them.
pub(super) fn share(pool: &[u8], mut ranges: Vec<Code>) -> Option<Shapes> {
    use alloc::collections::BTreeMap;
    let inside =
        |c: &Code| (c.offset.checked_add(c.len)).is_some_and(|end| end as usize <= pool.len());
    if pool.len() > crate::bytes::MAX_COUNT || !ranges.iter().all(inside) {
        return None;
    }
    ranges.retain(|c| c.len != 0);
    ranges.sort_unstable_by_key(|c| (c.offset, c.len));
    ranges.dedup();
    let mut groups = BTreeMap::<Vec<u8>, Vec<Code>>::new();
    let mut end = 0;
    for (i, c) in ranges.iter().enumerate() {
        // Another body can be a part of a long one, and would lose its bytes.
        let apart = c.offset >= end
            && ranges
                .get(i + 1)
                .is_none_or(|n| n.offset >= c.offset + c.len);
        end = end.max(c.offset + c.len);
        if apart && c.len >= LEAST_BODY {
            let body = &pool[c.offset as usize..(c.offset + c.len) as usize];
            groups.entry(skeleton(body)?).or_default().push(*c);
        }
    }
    let mut found: Vec<_> = (groups.values())
        .filter_map(|bodies| compare(pool, bodies))
        .collect();
    if found.iter().map(Found::saving).sum::<usize>() < LEAST_SAVING {
        return None;
    }
    found.sort_by_key(|f| f.code.offset);
    let mut uses: Vec<_> = (found.iter().enumerate())
        .flat_map(|(i, f)| {
            f.uses
                .iter()
                .map(move |(at, values)| (*at, f.code.len, i, values))
        })
        .collect();
    uses.sort_unstable_by_key(|u| u.0);
    let (mut stored, mut done) = (Vec::new(), 0);
    for (at, len, ..) in &uses {
        stored.extend_from_slice(&pool[done..*at as usize]);
        done = (at + len) as usize;
    }
    stored.extend_from_slice(&pool[done..]);
    let mut wire = Vec::new();
    let mut put = |words: &[u32]| wire.extend(words.iter().flat_map(|word| word.to_le_bytes()));
    put(&[found.len() as u32, uses.len() as u32]);
    for f in &found {
        let before: u32 = (uses.iter())
            .take_while(|u| u.0 < f.code.offset)
            .map(|u| u.1)
            .sum();
        let values = f.uses[0].1.len() as u32;
        put(&[
            f.code.offset - before,
            f.code.len,
            values,
            f.holes.len() as u32,
        ]);
    }
    for (at, _, shape, _) in &uses {
        put(&[*at, *shape as u32]);
    }
    for hole in found.iter().flat_map(|f| &f.holes) {
        hole.write(&mut wire);
    }
    for (.., values) in &uses {
        wire.extend(values.iter().flat_map(|word| word.to_le_bytes()));
    }
    let mut shapes = Shapes::new(&mut CodeReader::Flat(&stored), wire.into())
        .expect("the shapes that were just written");
    shapes.store(stored.into());
    Some(shapes)
}
