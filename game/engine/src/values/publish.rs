use super::Stored;
use crate::{Data, Writer};
use std::collections::{btree_map, BTreeMap, BTreeSet};

// One Data traversal: compare streamed values directly against `World::published`
// with inline container frames, materializing only fields whose values diverge.
// Unchanged publishes allocate only past `INLINE_FRAMES` nesting depth, in an
// object of more than 128 keys whose fields come out of sorted order or repeat,
// or while `presenting` (which panics).
const INLINE_FRAMES: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq)]
enum RootState {
    ExpectRoot,
    InRootStruct,
    DoneStruct,
    NonStruct,
}

#[derive(Clone, Copy)]
enum Mode {
    Match,
    Build,
    Discard,
}

enum TopField<'a> {
    Idle,
    Matching {
        key: &'a str,
        old: &'a Stored,
    },
    BuildingExisting {
        key: String,
        old: &'a Stored,
        // Set by any BuildObject or BuildOption overwrite, the only way a built
        // value can equal `old` again; otherwise it differs and needs no full compare.
        overwrote: bool,
    },
    BuildingNew {
        key: String,
    },
}

#[derive(Clone, Copy)]
enum ActiveMark {
    Ordered,
    Bit(u8),
    Set,
}

struct ActiveField<'a> {
    key: &'a str,
    old_val: &'a Stored,
    mark: ActiveMark,
}

// Track distinct matched keys in a nested `Stored::Object` without allocating:
// `Ordered` walks sorted maps (`BTreeMap`) in O(N), `Bitset` handles out-of-order
// structs up to 128 fields without 16-byte `u128` padding, and `Set` covers wider objects.
enum SeenKeys<'a> {
    Ordered {
        iter: btree_map::Iter<'a, String, Stored>,
        prefix: usize,
    },
    Bitset {
        bits: [u64; 2],
        count: u8,
    },
    Set(BTreeSet<&'a str>),
}

fn prefix_mask(prefix: usize) -> [u64; 2] {
    debug_assert!(prefix <= 128);
    if prefix == 0 {
        [0, 0]
    } else if prefix < 64 {
        [(1u64 << prefix) - 1, 0]
    } else if prefix == 64 {
        [u64::MAX, 0]
    } else if prefix < 128 {
        [u64::MAX, (1u64 << (prefix - 64)) - 1]
    } else {
        [u64::MAX, u64::MAX]
    }
}

fn find_indexed<'a>(old: &'a BTreeMap<String, Stored>, name: &str) -> Option<ActiveField<'a>> {
    let (idx, (k, v)) = old
        .iter()
        .enumerate()
        .find(|(_, (k, _))| k.as_str() == name)?;
    Some(ActiveField {
        key: k.as_str(),
        old_val: v,
        mark: ActiveMark::Bit(idx as u8),
    })
}

fn find_named<'a>(old: &'a BTreeMap<String, Stored>, name: &str) -> Option<ActiveField<'a>> {
    let (k, v) = old.get_key_value(name)?;
    Some(ActiveField {
        key: k.as_str(),
        old_val: v,
        mark: ActiveMark::Set,
    })
}

impl<'a> SeenKeys<'a> {
    fn new(old: &'a BTreeMap<String, Stored>) -> Self {
        Self::Ordered {
            iter: old.iter(),
            prefix: 0,
        }
    }
    fn len(&self) -> usize {
        match self {
            Self::Ordered { prefix, .. } => *prefix,
            Self::Bitset { count, .. } => usize::from(*count),
            Self::Set(set) => set.len(),
        }
    }
    fn lookup(&mut self, old: &'a BTreeMap<String, Stored>, name: &str) -> Option<ActiveField<'a>> {
        match self {
            Self::Ordered { iter, prefix } => {
                let mut probe = iter.clone();
                if let Some((k, v)) = probe.next() {
                    if k.as_str() == name {
                        *iter = probe;
                        return Some(ActiveField {
                            key: k.as_str(),
                            old_val: v,
                            mark: ActiveMark::Ordered,
                        });
                    }
                }
                if old.len() <= 128 {
                    let found = find_indexed(old, name)?;
                    let done = *prefix;
                    *self = Self::Bitset {
                        bits: prefix_mask(done),
                        count: done as u8,
                    };
                    Some(found)
                } else {
                    let found = find_named(old, name)?;
                    let set = old.keys().take(*prefix).map(String::as_str).collect();
                    *self = Self::Set(set);
                    Some(found)
                }
            }
            Self::Bitset { .. } => find_indexed(old, name),
            Self::Set(_) => find_named(old, name),
        }
    }
    fn mark(&mut self, mark: ActiveMark, key: &'a str) {
        match (self, mark) {
            (Self::Ordered { prefix, .. }, ActiveMark::Ordered) => {
                *prefix += 1;
            }
            (Self::Bitset { bits, count }, ActiveMark::Bit(idx)) => {
                let word = &mut bits[usize::from(idx >> 6)];
                let bit = 1u64 << (idx & 63);
                if (*word & bit) == 0 {
                    *word |= bit;
                    *count += 1;
                }
            }
            (Self::Set(set), ActiveMark::Set) => {
                set.insert(key);
            }
            _ => unreachable!(),
        }
    }
    fn materialize(
        &self,
        old: &'a BTreeMap<String, Stored>,
        skip: Option<&str>,
    ) -> BTreeMap<String, Stored> {
        let mut map = BTreeMap::new();
        match self {
            Self::Ordered { prefix, .. } => {
                for (k, v) in old.iter().take(*prefix) {
                    if skip != Some(k.as_str()) {
                        map.insert(k.clone(), v.clone());
                    }
                }
            }
            Self::Bitset { bits, .. } => {
                for (i, (k, v)) in old.iter().enumerate() {
                    if (bits[i >> 6] & (1u64 << (i & 63))) != 0 && skip != Some(k.as_str()) {
                        map.insert(k.clone(), v.clone());
                    }
                }
            }
            Self::Set(set) => {
                for &k in set {
                    if skip != Some(k) {
                        if let Some((old_k, old_v)) = old.get_key_value(k) {
                            map.insert(old_k.clone(), old_v.clone());
                        }
                    }
                }
            }
        }
        map
    }
}

enum Frame<'a> {
    Empty,
    MatchSeq {
        old: &'a [Stored],
        index: usize,
        hint: usize,
    },
    MatchObject {
        old: &'a BTreeMap<String, Stored>,
        seen: SeenKeys<'a>,
        active: Option<ActiveField<'a>>,
    },
    MatchOption {
        old: Option<&'a Stored>,
        saw_value: bool,
        saw_unit: bool,
    },
    BuildSeq(Vec<Stored>),
    BuildObject {
        map: BTreeMap<String, Stored>,
        key: Option<String>,
    },
    BuildOption(Option<Box<Stored>>),
    DiscardSeq,
    DiscardStruct {
        has_field: bool,
    },
    DiscardOption {
        saw_unit: bool,
    },
}

struct FrameStack<'a> {
    inline: [Frame<'a>; INLINE_FRAMES],
    len: usize,
    spill: Vec<Frame<'a>>,
}

impl<'a> FrameStack<'a> {
    fn new() -> Self {
        Self {
            inline: [const { Frame::Empty }; INLINE_FRAMES],
            len: 0,
            spill: Vec::new(),
        }
    }
    fn is_empty(&self) -> bool {
        self.len == 0
    }
    fn push(&mut self, frame: Frame<'a>) {
        if self.len < INLINE_FRAMES {
            self.inline[self.len] = frame;
        } else {
            self.spill.push(frame);
        }
        self.len += 1;
    }
    fn pop(&mut self) -> Option<Frame<'a>> {
        if self.len == 0 {
            return None;
        }
        self.len -= 1;
        if self.len < INLINE_FRAMES {
            Some(std::mem::replace(&mut self.inline[self.len], Frame::Empty))
        } else {
            self.spill.pop()
        }
    }
    fn last(&self) -> Option<&Frame<'a>> {
        if self.len == 0 {
            None
        } else if self.len <= INLINE_FRAMES {
            Some(&self.inline[self.len - 1])
        } else {
            self.spill.last()
        }
    }
    fn last_mut(&mut self) -> Option<&mut Frame<'a>> {
        if self.len == 0 {
            None
        } else if self.len <= INLINE_FRAMES {
            Some(&mut self.inline[self.len - 1])
        } else {
            self.spill.last_mut()
        }
    }
    fn promote_all(&mut self) {
        let inline_len = self.len.min(INLINE_FRAMES);
        for frame in &mut self.inline[..inline_len] {
            promote_frame(frame);
        }
        for frame in &mut self.spill {
            promote_frame(frame);
        }
    }
}

fn promote_frame(frame: &mut Frame<'_>) {
    let next = match std::mem::replace(frame, Frame::Empty) {
        Frame::MatchSeq { old, index, hint } => {
            let mut items = Vec::with_capacity(hint.max(index + 1));
            items.extend_from_slice(&old[..index]);
            Frame::BuildSeq(items)
        }
        Frame::MatchObject { old, seen, active } => {
            let skip = active.as_ref().map(|a| a.key);
            let map = seen.materialize(old, skip);
            let key = active.map(|a| a.key.to_owned());
            Frame::BuildObject { map, key }
        }
        Frame::MatchOption { .. } => Frame::BuildOption(None),
        _ => unreachable!("non-Match frame in Matching mode"),
    };
    *frame = next;
}

fn checked_number(v: crate::Number) -> f64 {
    use crate::Number::*;
    match v {
        Unsigned(n) => {
            assert!(
                n <= 9_007_199_254_740_991,
                "publish_record: integer outside Contract safe range"
            );
            n as f64
        }
        Signed(n) => {
            assert!(
                (-9_007_199_254_740_991..=9_007_199_254_740_991).contains(&n),
                "publish_record: integer outside Contract safe range"
            );
            n as f64
        }
        F32(n) => n as f64,
        F64(n) => n,
    }
}

fn bulk_matches(value: crate::data::Bulk<'_>, old: &Stored) -> bool {
    let Stored::List(items) = old else {
        return false;
    };
    if items.len() != value.len() {
        return false;
    }
    use crate::data::{f64_bits, Bulk};
    macro_rules! match_ints {
        ($slice:expr) => {
            items
                .iter()
                .zip($slice)
                .all(|(s, &n)| matches!(s, Stored::Number(x) if f64_bits(*x) == (n as f64).to_bits()))
        };
    }
    match value {
        Bulk::U8(v) => match_ints!(v),
        Bulk::U16(v) => match_ints!(v),
        Bulk::U32(v) => match_ints!(v),
        Bulk::F32(v) => items
            .iter()
            .zip(v)
            .all(|(s, &n)| matches!(s, Stored::Number(x) if f64_bits(*x) == f64_bits(n as f64))),
    }
}

fn bulk_to_stored(value: crate::data::Bulk<'_>) -> Stored {
    use crate::data::Bulk;
    macro_rules! collect_ints {
        ($slice:expr) => {
            $slice.iter().map(|&n| Stored::Number(n as f64)).collect()
        };
    }
    let values = match value {
        Bulk::U8(v) => collect_ints!(v),
        Bulk::U16(v) => collect_ints!(v),
        Bulk::U32(v) => collect_ints!(v),
        Bulk::F32(v) => v
            .iter()
            .map(|&n| Stored::Number(f32::from_bits(crate::data::f32_bits(n)) as f64))
            .collect(),
    };
    Stored::List(values)
}

struct RecordDiff<'a> {
    published: &'a BTreeMap<String, Stored>,
    presenting: bool,
    root: RootState,
    top_field: TopField<'a>,
    stack: FrameStack<'a>,
    staged: BTreeMap<String, Stored>,
    saw_presented: bool,
    min_key: Option<String>,
}

impl<'a> RecordDiff<'a> {
    fn new(published: &'a BTreeMap<String, Stored>, presenting: bool) -> Self {
        Self {
            published,
            presenting,
            root: RootState::ExpectRoot,
            top_field: TopField::Idle,
            stack: FrameStack::new(),
            staged: BTreeMap::new(),
            saw_presented: false,
            min_key: None,
        }
    }
    fn value_mode(&self) -> Mode {
        match self.stack.last() {
            Some(
                Frame::MatchSeq { .. } | Frame::MatchObject { .. } | Frame::MatchOption { .. },
            ) => Mode::Match,
            Some(Frame::BuildSeq(_) | Frame::BuildObject { .. } | Frame::BuildOption(_)) => {
                Mode::Build
            }
            Some(Frame::DiscardSeq | Frame::DiscardStruct { .. } | Frame::DiscardOption { .. }) => {
                Mode::Discard
            }
            None => match self.root {
                RootState::InRootStruct => match self.top_field {
                    TopField::Matching { .. } => Mode::Match,
                    TopField::BuildingExisting { .. } | TopField::BuildingNew { .. } => Mode::Build,
                    TopField::Idle => panic!("record field"),
                },
                RootState::ExpectRoot | RootState::DoneStruct | RootState::NonStruct => {
                    Mode::Discard
                }
            },
            Some(Frame::Empty) => unreachable!(),
        }
    }
    fn match_target(&self) -> Option<&'a Stored> {
        match self.stack.last() {
            Some(Frame::MatchSeq { old, index, .. }) => old.get(*index),
            Some(Frame::MatchObject { active, .. }) => {
                Some(active.as_ref().expect("record field").old_val)
            }
            Some(Frame::MatchOption { old, .. }) => *old,
            None => match &self.top_field {
                TopField::Matching { old, .. } => Some(*old),
                _ => unreachable!(),
            },
            _ => unreachable!(),
        }
    }
    fn complete_match_value(&mut self, is_unit: bool) {
        match self.stack.last_mut() {
            Some(Frame::MatchSeq { index, .. }) => *index += 1,
            Some(Frame::MatchObject { seen, active, .. }) => {
                let field = active.take().expect("record field");
                seen.mark(field.mark, field.key);
            }
            Some(Frame::MatchOption {
                saw_value,
                saw_unit,
                ..
            }) => {
                *saw_value = true;
                *saw_unit = is_unit;
            }
            None => {
                debug_assert!(matches!(self.top_field, TopField::Matching { .. }));
                self.top_field = TopField::Idle;
            }
            _ => unreachable!(),
        }
    }
    fn complete_discard_value(&mut self, is_unit: bool) {
        match self.stack.last_mut() {
            Some(Frame::DiscardSeq) => {}
            Some(Frame::DiscardStruct { has_field }) => {
                assert!(*has_field, "record field");
                *has_field = false;
            }
            Some(Frame::DiscardOption { saw_unit }) => {
                *saw_unit = is_unit;
            }
            None => {
                self.root = RootState::NonStruct;
            }
            _ => unreachable!(),
        }
    }
    fn promote_to_build(&mut self) {
        match std::mem::replace(&mut self.top_field, TopField::Idle) {
            TopField::Matching { key, old } => {
                self.top_field = TopField::BuildingExisting {
                    key: key.to_owned(),
                    old,
                    overwrote: false,
                };
            }
            _ => unreachable!("promote_to_build outside Matching mode"),
        }
        self.stack.promote_all();
    }
    fn mark_overwrote(&mut self) {
        if let TopField::BuildingExisting { overwrote, .. } = &mut self.top_field {
            *overwrote = true;
        }
    }
    fn push_built(&mut self, value: Stored) {
        match self.stack.last_mut() {
            Some(Frame::BuildSeq(items)) => items.push(value),
            Some(Frame::BuildObject { map, key }) => {
                if map
                    .insert(key.take().expect("record field"), value)
                    .is_some()
                {
                    self.mark_overwrote();
                }
            }
            Some(Frame::BuildOption(slot)) => {
                if slot.replace(Box::new(value)).is_some() {
                    self.mark_overwrote();
                }
            }
            None => match std::mem::replace(&mut self.top_field, TopField::Idle) {
                TopField::BuildingExisting {
                    key,
                    old,
                    overwrote,
                } => {
                    if !overwrote || *old != value {
                        self.staged.insert(key, value);
                    }
                }
                TopField::BuildingNew { key } => {
                    self.staged.insert(key, value);
                }
                _ => unreachable!(),
            },
            _ => unreachable!(),
        }
    }
    fn finish(self, world: &crate::World) -> BTreeMap<String, Stored> {
        assert!(
            self.root == RootState::DoneStruct && self.stack.is_empty(),
            "publish_record expects a named record"
        );
        if self.presenting {
            if let Some(key) = self.min_key {
                assert!(key != "presented", "{}", crate::world::PRESENTED_KEY_ERROR);
                world.sim_writes(format_args!("published `{key}`"));
            }
        } else if self.saw_presented {
            panic!("{}", crate::world::PRESENTED_KEY_ERROR);
        }
        self.staged
    }
}

impl Writer for RecordDiff<'_> {
    fn unit(&mut self) {
        match self.value_mode() {
            Mode::Match => {
                if matches!(self.match_target(), Some(Stored::Unit)) {
                    self.complete_match_value(true);
                } else {
                    self.promote_to_build();
                    self.push_built(Stored::Unit);
                }
            }
            Mode::Build => self.push_built(Stored::Unit),
            Mode::Discard => self.complete_discard_value(true),
        }
    }
    fn boolean(&mut self, v: bool) {
        match self.value_mode() {
            Mode::Match => {
                if matches!(self.match_target(), Some(Stored::Bool(current)) if *current == v) {
                    self.complete_match_value(false);
                } else {
                    self.promote_to_build();
                    self.push_built(Stored::Bool(v));
                }
            }
            Mode::Build => self.push_built(Stored::Bool(v)),
            Mode::Discard => self.complete_discard_value(false),
        }
    }
    fn number(&mut self, v: crate::Number) {
        let n = checked_number(v);
        match self.value_mode() {
            Mode::Match => {
                if matches!(
                    self.match_target(),
                    Some(Stored::Number(current))
                        if crate::data::f64_bits(*current) == crate::data::f64_bits(n)
                ) {
                    self.complete_match_value(false);
                } else {
                    self.promote_to_build();
                    self.push_built(Stored::Number(n));
                }
            }
            Mode::Build => self.push_built(Stored::Number(n)),
            Mode::Discard => self.complete_discard_value(false),
        }
    }
    fn string(&mut self, v: &str) {
        match self.value_mode() {
            Mode::Match => {
                if matches!(
                    self.match_target(),
                    Some(Stored::Str(current)) if current.as_str() == v
                ) {
                    self.complete_match_value(false);
                } else {
                    self.promote_to_build();
                    self.push_built(Stored::Str(v.into()));
                }
            }
            Mode::Build => self.push_built(Stored::Str(v.into())),
            Mode::Discard => self.complete_discard_value(false),
        }
    }
    fn bytes(&mut self, value: crate::data::Bulk<'_>) {
        match self.value_mode() {
            Mode::Match => {
                if self
                    .match_target()
                    .is_some_and(|old| bulk_matches(value, old))
                {
                    self.complete_match_value(false);
                } else {
                    self.promote_to_build();
                    self.push_built(bulk_to_stored(value));
                }
            }
            Mode::Build => self.push_built(bulk_to_stored(value)),
            Mode::Discard => self.complete_discard_value(false),
        }
    }
    fn begin_seq(&mut self, len: usize) {
        match self.value_mode() {
            Mode::Match => {
                if let Some(Stored::List(old)) = self.match_target() {
                    self.stack.push(Frame::MatchSeq {
                        old,
                        index: 0,
                        hint: len,
                    });
                } else {
                    self.promote_to_build();
                    self.stack.push(Frame::BuildSeq(Vec::with_capacity(len)));
                }
            }
            Mode::Build => {
                self.stack.push(Frame::BuildSeq(Vec::with_capacity(len)));
            }
            Mode::Discard => {
                if self.stack.is_empty() {
                    self.root = RootState::NonStruct;
                }
                self.stack.push(Frame::DiscardSeq);
            }
        }
    }
    fn item(&mut self) {}
    fn end_seq(&mut self) {
        match self.stack.pop().expect("Data container") {
            Frame::MatchSeq { old, index, .. } => {
                if index == old.len() {
                    self.complete_match_value(false);
                } else {
                    let built = Stored::List(old[..index].to_vec());
                    self.promote_to_build();
                    self.push_built(built);
                }
            }
            Frame::BuildSeq(items) => {
                self.push_built(Stored::List(items));
            }
            Frame::DiscardSeq => {
                self.complete_discard_value(false);
            }
            _ => panic!("Data container"),
        }
    }
    fn begin_struct(&mut self) {
        if self.stack.is_empty() && self.root != RootState::InRootStruct {
            if self.root != RootState::ExpectRoot {
                self.staged.clear();
                self.saw_presented = false;
                self.min_key = None;
            }
            self.root = RootState::InRootStruct;
            return;
        }
        match self.value_mode() {
            Mode::Match => {
                if let Some(Stored::Object(old)) = self.match_target() {
                    self.stack.push(Frame::MatchObject {
                        old,
                        seen: SeenKeys::new(old),
                        active: None,
                    });
                } else {
                    self.promote_to_build();
                    self.stack.push(Frame::BuildObject {
                        map: BTreeMap::new(),
                        key: None,
                    });
                }
            }
            Mode::Build => {
                self.stack.push(Frame::BuildObject {
                    map: BTreeMap::new(),
                    key: None,
                });
            }
            Mode::Discard => {
                self.stack.push(Frame::DiscardStruct { has_field: false });
            }
        }
    }
    fn field(&mut self, name: &str) {
        match self.stack.last_mut() {
            None => {
                assert!(
                    self.root == RootState::InRootStruct,
                    "record field outside struct"
                );
                assert!(matches!(self.top_field, TopField::Idle), "record field");
                if name == "presented" {
                    self.saw_presented = true;
                }
                if self.presenting && self.min_key.as_deref().is_none_or(|current| name < current) {
                    self.min_key = Some(name.into());
                }
                self.staged.remove(name);
                self.top_field = match self.published.get_key_value(name) {
                    Some((key, old)) => TopField::Matching {
                        key: key.as_str(),
                        old,
                    },
                    None => TopField::BuildingNew { key: name.into() },
                };
            }
            Some(Frame::MatchObject { old, seen, active }) => {
                assert!(active.is_none(), "record field");
                if let Some(found) = seen.lookup(old, name) {
                    *active = Some(found);
                } else {
                    self.promote_to_build();
                    let Some(Frame::BuildObject { key, .. }) = self.stack.last_mut() else {
                        unreachable!();
                    };
                    *key = Some(name.into());
                }
            }
            Some(Frame::BuildObject { key, .. }) => {
                assert!(key.is_none(), "record field");
                *key = Some(name.into());
            }
            Some(Frame::DiscardStruct { has_field }) => {
                assert!(!*has_field, "record field");
                *has_field = true;
            }
            _ => panic!("record field outside struct"),
        }
    }
    fn end_struct(&mut self) {
        match self.stack.pop() {
            None => {
                assert!(
                    self.root == RootState::InRootStruct
                        && matches!(self.top_field, TopField::Idle),
                    "Data container"
                );
                self.root = RootState::DoneStruct;
            }
            Some(Frame::MatchObject { old, seen, active }) => {
                assert!(active.is_none(), "record field");
                if seen.len() == old.len() {
                    self.complete_match_value(false);
                } else {
                    let built = Stored::Object(seen.materialize(old, None));
                    self.promote_to_build();
                    self.push_built(built);
                }
            }
            Some(Frame::BuildObject { map, key }) => {
                assert!(key.is_none(), "record field");
                self.push_built(Stored::Object(map));
            }
            Some(Frame::DiscardStruct { has_field }) => {
                assert!(!has_field, "record field");
                self.complete_discard_value(false);
            }
            _ => panic!("Data container"),
        }
    }
    fn variant(&mut self, _: &str, _: u32) {
        panic!("publish_record expects ordinary records, not enum variants");
    }
    fn end_variant(&mut self) {}
    fn option(&mut self, _: bool) {
        match self.value_mode() {
            Mode::Match => {
                if let Some(Stored::Option(old)) = self.match_target() {
                    self.stack.push(Frame::MatchOption {
                        old: old.as_deref(),
                        saw_value: false,
                        saw_unit: false,
                    });
                } else {
                    self.promote_to_build();
                    self.stack.push(Frame::BuildOption(None));
                }
            }
            Mode::Build => {
                self.stack.push(Frame::BuildOption(None));
            }
            Mode::Discard => {
                if self.stack.is_empty() {
                    self.root = RootState::NonStruct;
                }
                self.stack.push(Frame::DiscardOption { saw_unit: false });
            }
        }
    }
    fn end_option(&mut self) {
        match self.stack.pop().expect("Data container") {
            Frame::MatchOption {
                old,
                saw_value,
                saw_unit,
            } => {
                assert!(
                    !saw_unit,
                    "publish_record: Some(()) is ambiguous with None in Contract JSON"
                );
                if saw_value == old.is_some() {
                    self.complete_match_value(false);
                } else {
                    self.promote_to_build();
                    self.push_built(Stored::Option(None));
                }
            }
            Frame::BuildOption(slot) => {
                assert!(
                    !matches!(slot.as_deref(), Some(Stored::Unit)),
                    "publish_record: Some(()) is ambiguous with None in Contract JSON"
                );
                self.push_built(Stored::Option(slot));
            }
            Frame::DiscardOption { saw_unit } => {
                assert!(
                    !saw_unit,
                    "publish_record: Some(()) is ambiguous with None in Contract JSON"
                );
                self.complete_discard_value(false);
            }
            _ => panic!("Data container"),
        }
    }
}

impl crate::World {
    /// Publish named Data fields together. Records, lists, options and scalars use
    /// Contract JSON; the app validates field types against its declared shape.
    /// Typed numeric vectors become arrays; enum variants are not Contract values
    /// and panic. The argument itself must be a named record.
    pub fn publish_record(&self, record: &impl Data) {
        let staged = {
            let published = self.published_ref();
            let mut writer = RecordDiff::new(&published, self.presenting.get());
            record.write(&mut writer);
            writer.finish(self)
        };
        self.commit_published(staged);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_stack_fits_in_one_page_and_prefix_mask_covers_word_boundaries() {
        assert!(
            std::mem::size_of::<FrameStack<'_>>() < 4096,
            "FrameStack is {} bytes",
            std::mem::size_of::<FrameStack<'_>>()
        );
        assert_eq!(prefix_mask(0), [0, 0]);
        assert_eq!(prefix_mask(1), [1, 0]);
        assert_eq!(prefix_mask(63), [u64::MAX >> 1, 0]);
        assert_eq!(prefix_mask(64), [u64::MAX, 0]);
        assert_eq!(prefix_mask(65), [u64::MAX, 1]);
        assert_eq!(prefix_mask(127), [u64::MAX, u64::MAX >> 1]);
        assert_eq!(prefix_mask(128), [u64::MAX, u64::MAX]);
    }
}
