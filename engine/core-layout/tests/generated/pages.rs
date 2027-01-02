//! Pages that a host covers or sets aside, and what the kept session is compared with then.
use super::*;

/// The kept turns since a page was first set aside. A page aside keeps the box of the layout
/// before, which a session built in the final state cannot know. So the fresh session is built
/// in the state before, and takes the turns since in as few turns as leave each page the layout
/// that it was set aside from. Without a page aside there are none. With several pages set aside
/// one after another, both sessions take the same steps, so a fault of those steps can show in
/// both; the sequences with one page or none find it.
#[derive(Clone, Default)]
pub struct Since {
    before: Vec<Item>,
    turns: Vec<Vec<(Op, Vec<Item>)>>,
}

impl Since {
    /// Take a kept turn that leaves `after`. With `each`, every edit had a layout.
    pub fn keep(&mut self, replay: &[(Op, Vec<Item>)], after: &[Item], each: bool) {
        // A page that is aside already stays where it is.
        let again = |(op, state): &(Op, Vec<Item>)| match *op {
            Op::Aside(at, true) => state[at].aside,
            _ => false,
        };
        let mut replay = replay.to_vec();
        replay.retain(|edit| !again(edit));
        let edits = if each { 1 } else { replay.len().max(1) };
        for turn in replay.chunks(edits) {
            if turn.iter().any(|(op, _)| matches!(op, Op::Aside(_, true))) {
                if self.turns.is_empty() {
                    self.before = turn[0].1.clone();
                }
                self.turns.push(turn.to_vec());
            } else if let Some(last) = self.turns.last_mut() {
                last.extend_from_slice(turn);
            }
        }
        if !after.iter().any(|item| item.alive && item.aside) {
            self.turns.clear();
        }
    }

    /// A fresh session in the state `items`, which the kept turns leave.
    pub fn fresh(&self, items: &[Item], draw: Draw, measurer: usize) -> Fresh {
        let (mut session, seen) = session_of(draw, Seed::None, measurer);
        let mut ids = Vec::new();
        // Its keyed rows take edits only while a page is aside.
        let keyed = !self.turns.is_empty();
        let first = if keyed { &self.before[..] } else { items };
        let order = build_order(first, keyed);
        let mut built = turn(&mut session, &order, first, &mut ids, End::Keep, keyed);
        for (at, edits) in self.turns.iter().enumerate() {
            let after = self.turns.get(at + 1).map_or(items, |next| &next[0].1);
            built =
                built.and_then(|()| turn(&mut session, edits, after, &mut ids, End::Keep, true));
        }
        Fresh {
            session,
            seen,
            ids,
            built,
        }
    }
}

pub struct Fresh {
    pub session: CoreSession,
    pub seen: Rc<RefCell<Seen>>,
    pub ids: Vec<Option<SlotId>>,
    pub built: Result<(), CoreVerdict>,
}

/// Whether a box is in one that is covered or set aside.
pub fn unseen(items: &[Item], at: usize) -> bool {
    let mut around = core::iter::successors(Some(at), |&at| items[at].parent);
    around.any(|at| items[at].covered || items[at].aside)
}

/// Cover a page's header or a hidden pane, or show it again; set a page aside in its outlet, or
/// put it back. The engine does neither to a root, and sets no page aside that its own style
/// takes out of the flow.
pub fn edit(bits: &mut Bits, items: &[Item], cover: bool, coverage: &mut Coverage) -> Option<Op> {
    let on = |item: &Item| if cover { item.covered } else { item.aside };
    let boxes = |item: &Item| {
        let position = |(p, _): &&(StylePropId, StyleValue)| *p == StylePropId::POSITION;
        let position = item.style.iter().rev().find(position).map(|(_, v)| *v);
        let out = [2, 4].map(|at| Some(StyleValue::Keyword(at)));
        let around = item.parent.map(|parent| items[parent].kind);
        match item.kind {
            LayoutKind::Container if cover => around.is_some(),
            LayoutKind::Container | LayoutKind::Scroll if !cover => {
                around == Some(LayoutKind::Container) && !out.contains(&position)
            }
            _ => false,
        }
    };
    let of = |want: &dyn Fn(&Item) -> bool| -> Vec<usize> {
        let found = |&at: &usize| items[at].alive && want(&items[at]);
        (0..items.len()).filter(found).collect()
    };
    let back = of(&on);
    let choice = if back.is_empty() { 0 } else { bits.next(4) };
    let list = match choice {
        0 => of(&|item| !on(item) && boxes(item)),
        _ => back,
    };
    let at = *list.get(bits.next(list.len()))?;
    // The engine sets a page aside again on each turn of its router.
    let next = on(&items[at]) == (choice == 3);
    coverage.edits[17 + usize::from(!cover) * 2 + usize::from(!next)] += 1;
    Some(if cover {
        Op::Cover(at, next)
    } else {
        Op::Aside(at, next)
    })
}
