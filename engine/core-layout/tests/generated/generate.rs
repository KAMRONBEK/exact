use super::*;

/// One to three edits of a generated turn, each against the state the last one left,
/// with each state before its edit.
pub fn generate(
    bits: &mut Bits,
    items: &[Item],
    table: &[(StylePropId, StyleValue)],
    draw: Draw,
    coverage: &mut Coverage,
) -> (Vec<(Op, Vec<Item>)>, Vec<Item>) {
    if draw == Draw::Lists && items.is_empty() {
        return lists::mount(bits);
    }
    let pages = draw == Draw::Pages;
    let mut after = items.to_vec();
    let mut replay = Vec::new();
    for _ in 0..1 + bits.next(3) {
        let alive: Vec<usize> = (0..after.len()).filter(|&i| after[i].alive).collect();
        // An app goes on to edit a page that a host has covered or set aside.
        let unseen = pages && bits.next(2) == 0;
        let of = |want: &dyn Fn(&Item) -> bool| -> Vec<usize> {
            let mut found = alive.clone();
            found.retain(|&i| want(&after[i]));
            let within = found.iter().copied().filter(|&i| pages::unseen(&after, i));
            let within: Vec<usize> = within.filter(|_| unseen).collect();
            if within.is_empty() {
                found
            } else {
                within
            }
        };
        let roots = of(&|item| item.parent.is_none() && item.width != 0);
        let holders = of(&|item| !item.kind.is_leaf() && !item.holder);
        let keyed = of(&|item| item.holder);
        let rows = of(&|item| item.row.is_some());
        let texts = of(&|item| item.kind.is_text());
        let present = of(&|item| matches!(item.kind, LayoutKind::Text | LayoutKind::AbsentText));
        let fields = of(&|item| matches!(item.kind, LayoutKind::Field | LayoutKind::TextArea));
        let modal = of(&|item| {
            matches!(item.kind, LayoutKind::Container | LayoutKind::Dialog)
                && item.parent.is_some()
                && !item.holder
                && !item.covered
                && !item.aside
        });
        let buttons = of(&|item| item.kind == LayoutKind::Button);
        let removable = of(&|item| !item.holder);
        let pick = |list: &[usize], bits: &mut Bits| list.get(bits.next(list.len())).copied();
        // Pages and their headers are plain boxes and often hold a button. Plain boxes have lines.
        let plain = pages || draw == Draw::Lines;
        let kind = |bits: &mut Bits| match if plain { bits.next(4) } else { 4 } {
            0 | 1 => LayoutKind::Container,
            2 => LayoutKind::ButtonBox,
            _ => LayoutKind::ALL[bits.next(LayoutKind::ALL.len())],
        };
        let choices = if pages { 26 } else { 20 };
        let choice = if alive.len() < 3 {
            0
        } else if draw == Draw::Lists && bits.next(8) != 0 {
            10
        } else if draw == Draw::Moves && bits.next(4) != 0 {
            usize::MAX
        } else {
            bits.next(choices)
        };
        let rank = after.len() as u64 * 2 + 1;
        let mut made = None;
        let op = match choice {
            0 if roots.len() < 3 => {
                let kind = kind(bits);
                made = Some(Item {
                    kind,
                    style: declarations(bits, table, coverage, true),
                    text: bits.next(TEXTS.len()),
                    parent: None,
                    width: [90, 120, 200][bits.next(3)],
                    alive: true,
                    rank,
                    holder: false,
                    row: None,
                    covered: false,
                    aside: false,
                });
                Some(Op::Add(after.len()))
            }
            0..=3 => pick(&holders, bits).map(|parent| {
                let kind = within(after[parent].kind, kind(bits));
                let caption = after[parent].kind == LayoutKind::Button;
                coverage.edits[usize::from(caption)] += 1;
                made = Some(Item {
                    kind,
                    style: declarations(bits, table, coverage, false),
                    text: bits.next(TEXTS.len()),
                    parent: Some(parent),
                    width: 0,
                    alive: true,
                    rank,
                    holder: false,
                    row: None,
                    covered: false,
                    aside: false,
                });
                Op::Add(after.len())
            }),
            4 => pick(&holders, bits).map(|parent| {
                let tables = [
                    LayoutKind::Table,
                    LayoutKind::TableBody,
                    LayoutKind::TableRow,
                ];
                let kind = *tables.get(bits.next(6)).unwrap_or(&LayoutKind::Container);
                made = Some(Item {
                    kind: within(after[parent].kind, kind),
                    style: shape([0, 1, 10][bits.next(3)]),
                    text: 0,
                    parent: Some(parent),
                    width: 0,
                    alive: true,
                    rank,
                    holder: true,
                    row: None,
                    covered: false,
                    aside: false,
                });
                Op::AddHolder(after.len())
            }),
            5 => pick(&keyed, bits).map(|holder| {
                coverage.edits[12] += 1;
                let siblings = children(&after, holder);
                let place = bits.next(siblings.len() + 1);
                // Ranks between its neighbours: the rows are re-ranked on a move.
                let mut order = siblings.clone();
                order.insert(place, after.len());
                made = Some(Item {
                    kind: LayoutKind::Text,
                    style: Vec::new(),
                    text: bits.next(TEXTS.len()),
                    parent: Some(holder),
                    width: 0,
                    alive: true,
                    rank: 0,
                    holder: false,
                    row: Some(after.len() as u32 + 1),
                    covered: false,
                    aside: false,
                });
                for (r, c) in order.iter().enumerate() {
                    if *c < after.len() {
                        after[*c].rank = r as u64 * 2;
                    }
                }
                if let Some(m) = made.as_mut() {
                    m.rank = place as u64 * 2;
                }
                Op::KeyedInsert(after.len(), place as u32)
            }),
            6 => pick(&rows, bits).map(|row| {
                coverage.edits[13] += 1;
                let n = children(&after, after[row].parent.unwrap()).len();
                Op::KeyedMove(row, bits.next(n) as u32)
            }),
            7..=9 => pick(&of(&|_| true), bits).map(|at| {
                coverage.edits[5] += 1;
                let root = after[at].parent.is_none();
                Op::Restyle(at, declarations(bits, table, coverage, root))
            }),
            10 => pick(&texts, bits).map(|at| {
                coverage.edits[6] += 1;
                Op::Retext(at, bits.next(TEXTS.len()))
            }),
            11 => pick(&present, bits).map(|at| {
                let present = after[at].kind == LayoutKind::AbsentText;
                coverage.edits[if present { 8 } else { 7 }] += 1;
                Op::Present(at, present)
            }),
            12 => pick(&fields, bits).map(|at| {
                let multiline = after[at].kind == LayoutKind::Field;
                coverage.edits[if multiline { 9 } else { 10 }] += 1;
                Op::Multiline(at, multiline)
            }),
            13 => {
                // A native button with a caption and a keyed row are removed more often than chance.
                let with_caption = buttons
                    .iter()
                    .copied()
                    .filter(|&b| !children(&after, b).is_empty())
                    .collect::<Vec<_>>();
                let list = match bits.next(4) {
                    0 | 1 if !with_caption.is_empty() => &with_caption,
                    2 if !rows.is_empty() => &rows,
                    _ => &removable,
                };
                pick(list, bits).map(|at| {
                    let left = children(&after, at);
                    // The engine removes a box with everything in it. The core alone is asked for
                    // less, but not to leave the parts of a table without the box around them, or
                    // boxes without the column that spaces them as SwiftUI does.
                    let part = |&c: &usize| {
                        after[c].kind.is_table_part() && after[c].kind != LayoutKind::Table
                    };
                    let spaces = (StylePropId::ROW_GAP, StyleValue::SYSTEM_GAP);
                    if pages || after[at].style.contains(&spaces) || left.iter().any(part) {
                        coverage.edits[4] += 1;
                        return Op::RemoveTree(at);
                    }
                    if after[at].row.is_some() {
                        coverage.edits[14] += 1;
                    } else if !left.is_empty() {
                        let caption = after[at].kind == LayoutKind::Button;
                        coverage.edits[if caption { 3 } else { 2 }] += 1;
                    }
                    Op::Remove(at)
                })
            }
            14 => pick(&removable, bits).map(|at| {
                coverage.edits[4] += 1;
                Op::RemoveTree(at)
            }),
            15 => pick(&keyed, bits).map(|at| {
                coverage.edits[4] += 1;
                Op::RemoveTree(at)
            }),
            16 | 17 => pick(&modal, bits).map(|at| {
                let modal = after[at].kind == LayoutKind::Container;
                coverage.edits[if modal { 15 } else { 16 }] += 1;
                Op::Modal(at, modal)
            }),
            usize::MAX => moves::edit(bits, &after, coverage),
            20..=22 => pages::edit(bits, &after, true, coverage),
            23.. => pages::edit(bits, &after, false, coverage),
            _ => pick(&roots, bits).map(|at| {
                coverage.edits[11] += 1;
                Op::Resize(at, [90, 120, 200][bits.next(3)])
            }),
        };
        let Some(op) = op else { continue };
        replay.push((op.clone(), after.clone()));
        apply(&mut after, &op, made);
    }
    (replay, after)
}
