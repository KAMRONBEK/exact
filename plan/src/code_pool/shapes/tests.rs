use super::*;
use crate::{asm::Asm, builder::PlanBuilder, code_pool, table_id, Plan, TypeKind, Value};
use alloc::{format, vec};

const DERIVES: usize = 24;
const ACTIONS: usize = 12;

/// Derives of one shape and actions of another, which send to a mutation of their own.
fn shared() -> Plan {
    shared_with(100)
}

fn shared_with(count: usize) -> Plan {
    let mut b = PlanBuilder::new(1, 2);
    let number = b.primitive(TypeKind::Number);
    let string = b.primitive(TypeKind::String);
    let init = b.constant(&Value::str("kind"));
    let kind = b.slot("kind", string, init);
    let arms = |b: &mut PlanBuilder, asm: &mut Asm, name: &str, by: usize| {
        asm.number(0.);
        for arm in 0..count {
            let (own, other) = (b.str(name), b.str(&format!("arm-{arm}")));
            let (skip, end) = (asm.label(), asm.label());
            asm.str(own).str(other).simple(Opcode::Eq);
            asm.jump_if_false(skip).number(arm as f64).jump(end);
            asm.place(skip)
                .number(by as f64)
                .place(end)
                .simple(Opcode::Add);
        }
    };
    for i in 0..DERIVES {
        let mut asm = Asm::new();
        arms(&mut b, &mut asm, &format!("derive-{i}"), i * 3);
        let body = b.code(asm);
        b.derive(&format!("d{i}"), number, body);
    }
    for i in 0..ACTIONS {
        let none = b.constant(&Value::NONE);
        let maybe = b.option(number);
        let answer = b.slot(&format!("answer{i}"), maybe, none);
        let mutation = b.mutation(&format!("m{i}"), answer, number);
        let source = b.str(&format!("source{i}"));
        let mut asm = Asm::new();
        arms(&mut b, &mut asm, &format!("action-{i}"), i * 5);
        asm.simple(Opcode::Pop).load_slot(kind);
        asm.send(mutation, source, 1);
        let body = b.code(asm);
        b.action(&format!("a{i}"), &[], &[answer], body);
    }
    b.node(0, None, None, 0, &[], &[], None);
    let mut plan = b.finish().unwrap();
    assert!(!plan.shares_code_shapes());
    plan.share_code_shapes();
    assert!(plan.shares_code_shapes());
    plan
}

fn in_full(plan: &Plan) -> Plan {
    let mut plan = plan.clone();
    plan.code_mut();
    plan
}

/// Where the wire form of the shapes is in an encoded plan.
fn section(plan: &Plan, bytes: &[u8]) -> Range<usize> {
    let wire = plan.code.shapes().unwrap();
    let at = bytes.windows(wire.len()).position(|w| w == wire).unwrap();
    at..at + wire.len()
}

fn shapes(plan: &Plan) -> &Shapes {
    match &plan.code.0 {
        super::super::Storage::Shaped(shapes) => shapes,
        other => panic!("{other:?}"),
    }
}

#[test]
fn every_reader_gives_the_bodies_in_full() {
    let plan = shared();
    let full = in_full(&plan);
    assert_eq!(shapes(&plan).shapes.len(), 2);
    assert_eq!(shapes(&plan).uses.len(), DERIVES + ACTIONS - 2);
    assert!(plan.code_stored_len() * 5 < plan.code_len());
    let wire = plan.encode();
    assert_eq!(
        full.encode(),
        Plan::decode(&full.encode()).unwrap().encode()
    );
    let lasting: &'static [u8] = wire.clone().leak();
    for read in [
        Plan::decode(&wire).unwrap(),
        Plan::decode_admitted::<{ table_id::ALL_MASK }>(&wire).unwrap(),
        Plan::decode_static(lasting).unwrap(),
        crate::input::PlanInput::decode_mapped::<{ table_id::ALL_MASK }>(lasting)
            .unwrap()
            .plan()
            .as_ref()
            .clone(),
    ] {
        assert!(read.shares_code_shapes());
        assert_eq!(read.encode(), wire);
        assert_eq!(read.code_len(), full.code_len());
        full.each_code(&mut |c| {
            assert_eq!(&*read.code_at(c), &*full.code_at(c));
            assert_eq!(&*read.code.reader().get(c).unwrap(), &*full.code_at(c));
        });
        assert!(!read.code.stored().is_empty() && !read.is_code_materialized());
        assert_eq!(read, full);
        assert_eq!(&*read.code, &*full.code);
        assert_eq!(read.structure(), full.structure());
    }
    // A range that starts or ends inside a use is no body, and one between uses is.
    let used = &shapes(&plan).uses[1];
    for (offset, len) in [(used.at, used.len - 1), (used.at + 1, 4), (used.at - 1, 2)] {
        assert!(plan.code.range(Code { offset, len }).is_none());
    }
    let last = plan.actions.last().unwrap().body;
    let after = Code {
        offset: last.offset + last.len,
        len: 1,
    };
    assert!(plan.code.range(after).is_none());
}

#[test]
fn an_edit_stores_the_bodies_in_full_and_a_continued_plan_shares_them_again() {
    let plan = shared();
    let mut edited = plan.clone();
    let body = edited.derives[3].body;
    edited.code_mut()[body.offset as usize] = u8::MAX;
    assert!(!edited.shares_code_shapes() && edited.validate().is_err());
    assert!(plan.shares_code_shapes() && plan.validate().is_ok());

    let mut builder = PlanBuilder::from_plan(plan.clone());
    let added = builder.constant(&Value::Number(12345.));
    let continued = builder.finish().unwrap();
    assert!(continued.shares_code_shapes());
    assert_eq!(continued.code_at(added).len(), 10);
    let plain = PlanBuilder::from_plan(in_full(&plan)).finish().unwrap();
    assert!(!plain.shares_code_shapes());
}

/// A use is checked by the instructions that it changes. One that sends is checked in full,
/// because a send is checked with the instructions before it.
#[test]
fn a_use_is_checked_by_what_it_changes() {
    let plan = shared();
    let mut code = plan.code.reader();
    let shape = plan.derives[0].body;
    assert!(code.changed(shape).is_none());
    let (of, changed) = code.changed(plan.derives[7].body).unwrap();
    assert_eq!(of, shape);
    assert!(changed.len() * 2 < shape.len as usize, "{}", changed.len());
    assert!(code.changed(plan.actions[7].body).is_none());
}

/// Every value of every use, each replaced by one that is out of range and by one of another
/// use, is refused or accepted as the same change to the body in full, with the same error.
#[test]
fn a_bad_value_has_the_error_of_the_body_in_full() {
    let plan = shared();
    let (wire, full) = (plan.encode(), in_full(&plan));
    let at = section(&plan, &wire).start;
    let shapes = shapes(&plan);
    let mut refused = 0;
    for used in &shapes.uses {
        let shape = &shapes.shapes[used.shape as usize];
        for value in 0..shape.values {
            for word in [u32::MAX, 1 << 16, 3, 0] {
                let mut wire = wire.clone();
                let place = at + used.values + value * 4;
                wire[place..place + 4].copy_from_slice(&word.to_le_bytes());
                let mut full = full.clone();
                for hole in shapes.holes(shape).filter(|h| h.value == value) {
                    let place = used.at as usize + hole.pc + hole.at;
                    full.code_mut()[place..place + hole.width]
                        .copy_from_slice(&word.to_le_bytes()[..hole.width]);
                }
                let expected = Plan::decode(&full.encode());
                refused += usize::from(expected.is_err());
                assert_eq!(Plan::decode(&wire), expected, "{used:?} {value} {word}");
            }
        }
    }
    assert!(refused > DERIVES + 2 * ACTIONS, "{refused}");
    let mut wire = wire;
    let place = at + shapes.uses[4].values;
    wire[place..place + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    let error = format!("{}", Plan::decode(&wire).unwrap_err());
    assert!(
        error.contains("derives") && error.contains("strings"),
        "{error}"
    );
}

#[test]
fn a_malformed_section_is_refused() {
    let plan = shared();
    let wire = plan.encode();
    let at = section(&plan, &wire).start;
    let shapes = shapes(&plan);
    let rows = at + 8;
    let uses = rows + shapes.shapes.len() * SHAPE_WORDS * 4;
    let holes = at + shapes.shapes[0].holes.start;
    let first = &shapes.shapes[0];
    let hole = shapes.holes(first).next().unwrap();
    let place = |at: usize, width: usize, value: usize| (at | width << 4 | value << 8) as u32;
    let jump = crate::bytecode::instructions(&plan.code_at(plan.derives[0].body))
        .map(Result::unwrap)
        .find(|ins| jumps(ins.op))
        .unwrap();
    let refuse = |name: &str, words: &[(usize, u32)]| {
        let mut bad = wire.clone();
        for (at, word) in words {
            bad[*at..at + 4].copy_from_slice(&word.to_le_bytes());
        }
        let error = Plan::decode(&bad).unwrap_err();
        let named = matches!(
            error,
            PlanError::BadReference {
                table: "code_shapes",
                ..
            } | PlanError::Truncated { .. }
        );
        assert!(named, "{name}: {error:?}");
    };

    refuse("more shapes than bytes", &[(at, u32::MAX)]);
    refuse("one shape more", &[(at, 3)]);
    refuse("one use less", &[(at + 4, shapes.uses.len() as u32 - 1)]);
    refuse("a shape past the pool", &[(rows, u32::MAX - 8)]);
    refuse(
        "a shape that ends early",
        &[(rows + 4, first.stored.len - 1)],
    );
    refuse("a shape of nothing", &[(rows + 4, 0)]);
    refuse("more values", &[(rows + 8, first.values as u32 + 1)]);
    refuse("more values than bytes", &[(rows + 8, u32::MAX)]);
    let second = &shapes.shapes[1].stored;
    refuse(
        "shapes out of order",
        &[
            (rows, second.offset),
            (rows + SHAPE_WORDS * 4, first.stored.offset),
        ],
    );
    refuse("more holes", &[(rows + 12, u32::MAX)]);
    refuse("a use of no shape", &[(uses + 4, 2)]);
    refuse("a use past the pool", &[(uses, u32::MAX - 8)]);
    refuse("a use in the shape", &[(uses, first.at + 4)]);
    refuse("uses out of order", &[(uses + 8, shapes.uses[0].at)]);
    refuse(
        "a hole on an opcode",
        &[(holes + 4, place(0, 4, hole.value))],
    );
    refuse("a wide hole", &[(holes + 4, place(hole.at, 8, hole.value))]);
    refuse(
        "a hole of no value",
        &[(holes + 4, place(hole.at, hole.width, first.values))],
    );
    refuse(
        "a hole between instructions",
        &[(holes, hole.pc as u32 + 1)],
    );
    refuse("a hole past the body", &[(holes, u32::MAX)]);
    refuse(
        "a hole on a jump",
        &[(holes, jump.pc as u32), (holes + 4, place(1, 4, 0))],
    );
    let end = section(&plan, &wire).end;
    let count = at - 4;
    let mut longer = wire.clone();
    longer.splice(end..end, [0; 4]);
    longer[count..at].copy_from_slice(&((end - at + 4) as u32).to_le_bytes());
    assert!(Plan::decode(&longer).is_err(), "a word after the values");
}

/// Packing an owned pool is most of the work of its decode. A damaged plan is refused before it.
#[test]
fn a_damaged_plan_is_refused_before_its_code_is_packed() {
    use super::super::tests::PACKED;
    let plan = shared_with(1000);
    assert!(plan.code.stored().len() >= super::super::PAGED_CODE_THRESHOLD);
    let decode = |bytes: &[u8]| {
        let before = PACKED.get();
        let read = Plan::decode_admitted::<{ table_id::ALL_MASK }>(bytes);
        (read.is_ok(), PACKED.get() - before)
    };
    for plan in [&plan, &in_full(&plan)] {
        let wire = plan.encode();
        assert_eq!(decode(&wire), (true, 1));
        assert_eq!(decode(&wire[..wire.len() - 1]), (false, 0), "a cut table");
        let mut bad = plan.clone();
        bad.derives[3].body.offset = u32::MAX - 8;
        assert_eq!(decode(&bad.encode()), (false, 0), "a body past the pool");
    }
    let wire = plan.encode();
    let at = section(&plan, &wire).start;
    let shapes = shapes(&plan);
    let holes = shapes.shapes[0].holes.start;
    for (name, place) in [
        ("a hole of no instruction", holes),
        ("a value of no text", shapes.uses[4].values),
    ] {
        let mut bad = wire.clone();
        bad[at + place..at + place + 4].fill(u8::MAX);
        assert_eq!(decode(&bad), (false, 0), "{name}");
    }
}

/// A body and the ones that repeat it have one shape, and the stored bytes hold it once.
#[test]
fn a_shape_stands_for_the_bodies_that_repeat_it() {
    let plan = shared();
    let first = plan.derives[0].body;
    for derive in &plan.derives {
        assert_eq!(plan.code_shape(derive.body), Some(first));
        assert_eq!(plan.code.stored_at(derive.body), plan.code.stored_at(first));
    }
    let used = plan.derives[7].body;
    let (offset, len) = (used.offset, used.len - 1);
    let init = plan.slots[0].init;
    for other in [init, Code { offset, len }] {
        assert_eq!(plan.code_shape(other), None);
        assert_eq!(plan.code_changes(other), None);
    }
    assert_eq!(plan.code.stored_at(Code { offset, len }), None);
    let at = plan.code.stored_at(init).unwrap();
    assert_eq!(plan.code.stored().range(at).unwrap(), plan.code_at(init));
    assert_eq!(plan.code_changes(first), None);
    assert_eq!(plan.code_changes(used).unwrap().0, first);
    assert_eq!(in_full(&plan).code_shape(used), None);
}

/// A use of an empty shape would have the address and length of the shape itself.
/// The step of a list callback depends on what the callback does, so the evaluator reads each such
/// body in full. Its types are still checked by what it changes.
#[test]
fn a_body_with_a_list_callback_is_not_judged_by_what_it_changes() {
    let (mut pool, mut bodies) = (Vec::new(), Vec::new());
    for i in 0..40 {
        let mut asm = Asm::new();
        for _ in 0..200 {
            asm.number(f64::from(i)).simple(Opcode::Pop);
        }
        let end = asm.label();
        asm.number(1.).list(1).each_item(Opcode::Map, end);
        asm.load_local(0).place(end);
        let body = asm.finish();
        bodies.push(Code {
            offset: pool.len() as u32,
            len: body.len() as u32,
        });
        pool.extend(body);
    }
    let shapes = share(&pool, bodies.clone()).unwrap();
    let mut plan = PlanBuilder::new(0, 0).finish().unwrap();
    plan.code = CodePool(code_pool::Storage::Shaped(code_pool::SharedShapes::new(
        shapes,
    )));
    assert_eq!(plan.code_shape(bodies[7]), Some(bodies[0]));
    assert_eq!(plan.code_changes(bodies[7]), None);
    let (shape, _) = plan.code.reader().changed(bodies[7]).unwrap();
    assert_eq!(shape, bodies[0]);
}

#[test]
fn an_empty_shape_is_refused() {
    let mut plan = in_full(&shared());
    plan.derives[0].body = Code { offset: 0, len: 0 };
    let words = [1u32, 1, 0, 0, 0, 0, 0, 0];
    let wire: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    plan.code = CodePool(super::super::Storage::Shaped(
        Shapes {
            len: plan.code_len(),
            stored: plan.code.clone(),
            wire: wire.into(),
            shapes: Vec::new(),
            uses: Vec::new(),
            last: LastLock::default(),
            materialized: OnceBox::new(),
        }
        .into(),
    ));
    assert_eq!(Plan::decode(&plan.encode()), Err(refuse(0, "code")));
}

/// Validation of a running plan leaves the body that was read last in its place.
#[test]
fn validation_leaves_the_last_body_of_a_running_plan() {
    let plan = Plan::decode(&shared().encode()).unwrap();
    let last = || with(&shapes(&plan).last, |last| last.as_ref().map(|(at, _)| *at));
    let body = plan.derives[5].body;
    plan.code_at(body);
    assert_eq!(last(), Some(body.offset));
    plan.validate().unwrap();
    assert_eq!(last(), Some(body.offset));
}

#[test]
fn a_continued_plan_refuses_a_body_outside_the_pool() {
    let plan = shared();
    let len = plan.code_len() as u32;
    for body in [
        Code {
            offset: len,
            len: 2048,
        },
        Code {
            offset: u32::MAX,
            len: 2048,
        },
    ] {
        // The new constant edits the pool, so finishing the plan shares its bodies again.
        let finish = |plan: Plan| {
            let mut builder = PlanBuilder::from_plan(plan);
            builder.constant(&Value::Number(12345.));
            builder.set_action_body(crate::ActionsId(3), body);
            builder.finish().unwrap_err()
        };
        assert_eq!(finish(plan.clone()), finish(in_full(&plan)));
    }
}

/// A pool that no plan can hold is left for the decoder to refuse.
#[test]
fn a_pool_past_the_size_limit_is_not_shared() {
    let len = 1 << 20;
    let mut pool = Vec::new();
    while pool.len() <= crate::bytes::MAX_COUNT {
        let mut asm = Asm::new();
        asm.number(pool.len() as f64);
        let mut body = asm.finish();
        body.pop();
        let word = body.clone();
        while body.len() + word.len() < len {
            body.extend_from_slice(&word);
        }
        body.resize(len - 1, Opcode::Unit as u8);
        body.push(Opcode::Return as u8);
        pool.extend(body);
    }
    let bodies = (0..pool.len() / len).map(|i| Code {
        offset: (i * len) as u32,
        len: len as u32,
    });
    assert!(share(&pool, bodies.collect()).is_none());
}

/// A few bytes cannot name more bytecode than a plan can hold.
#[test]
fn a_small_section_cannot_make_a_huge_pool() {
    let len = 1 << 20;
    let mut body = vec![Opcode::Unit as u8; len - 1];
    body.push(Opcode::Return as u8);
    let uses = crate::bytes::MAX_COUNT / len + 1;
    let mut words = vec![1, uses as u32, 0, len as u32, 0, 0];
    words.extend((0..uses).flat_map(|i| [((i + 1) * len) as u32, 0]));
    let wire: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    let refused = Shapes::new(&mut CodeReader::Flat(&body), wire.into()).unwrap_err();
    assert!(matches!(refused, PlanError::BadCount(_)), "{refused:?}");
}

#[test]
fn a_plan_that_would_save_little_keeps_its_bytes() {
    let mut small = in_full(&shared());
    small.actions.clear();
    small.derives.truncate(3);
    let bytes = small.encode();
    small.share_code_shapes();
    assert!(!small.shares_code_shapes());
    assert_eq!(small.encode(), bytes);
}

/// The host of a pool below the paging threshold links no reader of parts.
#[test]
fn a_small_pool_keeps_each_body_whatever_it_would_save() {
    let mut plan = in_full(&shared());
    plan.actions.clear();
    plan.derives.truncate(14);
    let last = plan.derives[13].body;
    plan.code_mut().truncate((last.offset + last.len) as usize);
    assert!(
        (48 * 1024..64 * 1024).contains(&plan.code_len()),
        "{}",
        plan.code_len()
    );
    let bodies = plan.derives.iter().map(|derive| derive.body).collect();
    assert!(share(&plan.code, bodies).is_some());
    plan.share_code_shapes();
    assert!(!plan.shares_code_shapes());
}
