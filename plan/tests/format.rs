//! The plan format: canonical bytes round-trip, loading is a validation pass,
//! and values conform to their shapes or are refused.

use exact_plan::asm::Asm;
use exact_plan::builder::{Face, PlanBuilder};
use exact_plan::bytes::Reader;
use exact_plan::{
    BindingKind, BindingsRow, Code, CodeError, EventKind, Opcode, Plan, PlanError, RegionKind,
    StackMemberKind, Stdlib, TypeKind, Value, FORMAT_DIGEST,
};

/// Exercise state, derivation, a resource, a timed write, a text binding
/// and both arms of a conditional in one plan.
fn sample() -> Plan {
    let mut b = PlanBuilder::new(0xdead_beef, 0x1234);
    let number = b.primitive(TypeKind::Number);
    let string = b.primitive(TypeKind::String);
    let station = b.record("Station", &[("id", string), ("name", string)]);
    let stations = b.list(station);
    let zero = b.constant(&Value::Number(0.0));
    let count = b.slot("count", number, zero);
    let mut body = Asm::new();
    body.load_slot(count).number(2.0).simple(Opcode::Mul);
    let body = b.code(body);
    let doubled = b.derive("doubled", number, body);
    let arg = b.constant(&Value::str("mv"));
    let initial = Value::list(vec![Value::record(vec![
        Value::str("mv"),
        Value::str("Mountain View"),
    ])]);
    let res = b.resource("nearby", "stations_near", &[arg], stations, Some(&initial));
    b.set_resource_initial_args(res, &[Value::str("mv")]);
    let mut inc = Asm::new();
    inc.load_slot(count)
        .number(1.0)
        .simple(Opcode::Add)
        .store_slot(count);
    let inc = b.code(inc);
    let tick = b.action("tick", &[], &[count], inc);
    b.timer(1000, tick, false);
    let mut text = Asm::new();
    text.load_derive(doubled).call(Stdlib::ToString);
    let text = b.code(text);
    let root = b.node(0, None, None, 0, &[], &[], None);
    let _label = b.node(
        1,
        Some(root),
        None,
        0,
        &[BindingsRow {
            kind: BindingKind::Prop,
            id: 0,
            expr: text,
            written: true,
        }],
        &[(EventKind::Press, tick, &[])],
        None,
    );
    let mut cond = Asm::new();
    cond.load_slot(count).number(3.0).simple(Opcode::Gt);
    let cond = b.code(cond);
    let unit = b.constant(&Value::Unit);
    let (_region, arms) = b.region(RegionKind::When, Some(root), None, 1, cond, unit, 2);
    b.node(1, None, Some(arms[0]), 0, &[], &[], None);
    b.finish().unwrap()
}

#[test]
fn a_plan_round_trips_and_its_bytes_are_canonical() {
    let plan = sample();
    let bytes = plan.encode();
    assert_eq!(&bytes[..4], b"EXPL");
    let decoded = Plan::decode(&bytes).unwrap();
    assert_eq!(decoded, plan);
    assert_eq!(decoded.encode(), bytes, "re-encoding is byte-identical");
    assert_eq!(sample().encode(), bytes, "building twice is byte-identical");
}

#[test]
fn structure_remaps_table_and_bytecode_strings_independently_of_interning_order() {
    let plan = |words: [&str; 2], literal: &str| {
        let mut b = PlanBuilder::new(0, 0);
        for word in words {
            b.str(word);
        }
        let string = b.primitive(TypeKind::String);
        let mut body = Asm::new();
        body.str(b.str(literal));
        let body = b.code(body);
        b.derive("first", string, body);
        b.finish().unwrap()
    };
    let a = plan(["first", "second"], "second");
    let b = plan(["second", "first"], "second");
    assert_ne!(a.encode(), b.encode());
    assert_eq!(a.structure(), b.structure());
    let other = plan(["first", "second"], "first");
    assert_ne!(a.structure(), other.structure());
}

#[test]
fn a_formula_over_a_dial_is_a_design_value_and_another_property_is_structure() {
    let plan = |value: &str| {
        let mut b = PlanBuilder::new(0, 0);
        b.theme_entry("ink", "", value);
        b.finish().unwrap()
    };
    let dial = |name: &str| plan(&format!("oklch(0.6 0.1 var(--{name}hue))"));
    let fixed = plan("#112233");
    let edited = dial("exact-dial-");
    let live = fixed.with_design(&edited).unwrap();
    assert_eq!(
        live.str(live.theme[0].value),
        edited.str(edited.theme[0].value)
    );
    assert!(fixed.with_design(&dial("")).is_none());
}

#[test]
fn design_edits_cannot_replace_a_string_in_an_overlapping_body() {
    let mut b = PlanBuilder::new(0, 0);
    let ty = b.primitive(TypeKind::String);
    let code = b.constant(&Value::str("#112233"));
    b.derive("label", ty, code);
    b.theme_entry("ink", "", "#112233");
    let mut plan = b.finish().unwrap();
    // The pooled scan sees one number. The derive starts inside its operand.
    let body = plan.code(code).to_vec();
    assert_eq!(body.len(), 6);
    let mut pool = vec![Opcode::Number as u8];
    pool.extend(body);
    pool.extend([0, 0]);
    *plan.code.to_mut() = pool;
    plan.derives[0].body.offset = 1;
    let plan = Plan::decode(&plan.encode()).unwrap();
    let mut edited = plan.clone();
    edited
        .strings
        .set(plan.theme[0].value.0 as usize, "#445566");
    assert!(plan.with_design(&edited).is_none());
}

#[test]
fn design_edits_keep_the_live_programs_string_ids() {
    let build = |words: [&str; 2], colour: &str, slices: &[&str]| {
        let mut b = PlanBuilder::new(0, 0);
        for word in words {
            b.str(word);
        }
        let string = b.primitive(TypeKind::String);
        let code = b.constant(&Value::str("#112233"));
        b.derive("label", string, code);
        b.theme_token("ink", "", colour, 0, slices);
        b.finish().unwrap()
    };
    let a = build(["label", "#112233"], "#112233", &["#112233", "#112233"]);
    let b = build(["#112233", "label"], "#224466", &["#224466", "#6688aa"]);
    let split = build(["#112233", "label"], "#113355", &["#224466", "#6688aa"]);
    assert_ne!(a.code, b.code);
    let mut live = a.clone();
    for next in [&b, &b, &split, &a, &b] {
        live = live.with_design(next).unwrap().into_owned();
        assert_eq!(live.code, a.code);
        assert_eq!(live.structure(), next.structure());
        assert_eq!(live.str(live.theme[0].value), next.str(next.theme[0].value));
        for (old, new) in live.theme_slices.iter().zip(&next.theme_slices) {
            assert_eq!(live.str(old.value), next.str(new.value));
        }
        assert_eq!(live.strings.len(), next.strings.len());
    }
    assert!(live.with_design(&sample()).is_none());
}

#[test]
fn resource_context_defaults_to_zero_and_decoding_refuses_an_oversized_tail() {
    let plan = sample();
    assert_eq!(plan.resources[0].context, 0);
    let mut b = PlanBuilder::from_plan(plan);
    let resource = exact_plan::ResourcesId(0);
    b.set_resource_context(resource, 1);
    let plan = b.finish().unwrap();
    assert_eq!(plan.resources[0].context, 1, "an empty identity is valid");
    assert_eq!(Plan::decode(&plan.encode()).unwrap(), plan);

    let mut bad = plan.clone();
    bad.resources[0].context = 2;
    assert!(matches!(
        Plan::decode(&bad.encode()),
        Err(PlanError::BadReference {
            table: "resources",
            row: 0,
            field: "context",
        })
    ));
    let mut b = PlanBuilder::from_plan(plan);
    let string = b.primitive(TypeKind::String);
    let empty = b.resource("empty", "empty", &[], string, None);
    b.set_resource_context(empty, 1);
    assert!(matches!(
        b.finish(),
        Err(PlanError::BadReference {
            table: "resources",
            row: 1,
            field: "context",
        })
    ));
}

/// A bool is 0 or 1. Any other byte is refused, not read as `true`: a
/// binding's `written` is a claim about its author (LLP 1115.000 D2).
#[test]
fn a_bool_is_zero_or_one_and_nothing_else() {
    let written = sample();
    let mut implied = sample();
    implied.bindings.to_mut()[0].written = false;
    let (a, b) = (written.encode(), implied.encode());
    let differing: Vec<usize> = (0..a.len()).filter(|&i| a[i] != b[i]).collect();
    assert_eq!(differing.len(), 1, "the bit is one byte of the plan");
    let at = differing[0];
    assert_eq!((a[at], b[at]), (1, 0));
    let mut corrupt = a.clone();
    corrupt[at] = 2;
    assert_eq!(
        Plan::decode(&corrupt),
        Err(PlanError::UnknownEnum {
            table: "bindings",
            field: "written",
            value: 2
        })
    );
}

#[test]
fn host_event_kinds_round_trip_through_the_enum_codec() {
    for event in [
        EventKind::Load,
        EventKind::Message,
        EventKind::Contextmenu,
        EventKind::Dblclick,
        EventKind::Swiperight,
        EventKind::Swipeleft,
        EventKind::Scrolldragstart,
        EventKind::Scrolldragend,
        EventKind::Keyboardgeometrychange,
        EventKind::Dragstart,
        EventKind::Dragend,
        EventKind::Dragover,
        EventKind::Pancancel,
        EventKind::Compositionend,
        EventKind::Compositionstart,
        EventKind::Pointercancel,
        EventKind::Scrollsnapchange,
        EventKind::Delete,
        EventKind::Accessibilityfocuschange,
        EventKind::Truncationchange,
        EventKind::Pinch,
        EventKind::Pinchrelease,
        EventKind::ExactDetentChange,
        EventKind::Pointerdowncapture,
        EventKind::Zoomend,
    ] {
        let mut plan = sample();
        plan.handlers[0].event = event;
        let decoded = Plan::decode(&plan.encode()).unwrap();
        assert_eq!(decoded.handlers[0].event, event);
    }
}

#[test]
fn fixed_text_checks_the_header_stacks_nodes_and_types_like_a_full_plan() {
    use exact_plan::input::TEXT_ROOT_TABLES;
    let mut b = PlanBuilder::new(1, 2);
    let string = b.primitive(TypeKind::String);
    let root = b.node(1, None, None, 0, &[], &[], None);
    let plan = b.finish().unwrap();
    plan.validate_admitted::<TEXT_ROOT_TABLES>().unwrap();
    let rejects = |bad: Plan| {
        let why = bad.validate().unwrap_err();
        assert_eq!(bad.validate_admitted::<TEXT_ROOT_TABLES>(), Err(why));
    };
    let mut bad = plan.clone();
    bad.snapshot_entry = "preview".into();
    rejects(bad);
    let mut bad = plan.clone();
    bad.locale = Some(exact_plan::SlotsId(0));
    rejects(bad);
    let mut bad = plan.clone();
    bad.stack_members[0].kind = StackMemberKind::Serif;
    rejects(bad);
    let mut bad = plan.clone();
    bad.nodes.to_mut()[0].parent = Some(root);
    rejects(bad);
    let mut bad = plan;
    bad.types[string.0 as usize].elem = Some(string);
    rejects(bad);
    assert!(matches!(
        sample().validate_admitted::<TEXT_ROOT_TABLES>(),
        Err(PlanError::UnadmittedTable { .. })
    ));
}

#[test]
fn loading_is_a_validation_pass() {
    let plan = sample();
    let good = plan.encode();

    // A different format digest is refused before any table is read.
    let mut bad = good.clone();
    bad[8..16].copy_from_slice(&(FORMAT_DIGEST ^ 1).to_le_bytes());
    assert!(matches!(
        Plan::decode(&bad),
        Err(PlanError::FormatDigestMismatch { .. })
    ));

    // Plans compiled by exact2 use its prose-inclusive digest and are refused.
    bad[8..16].copy_from_slice(&0xafe3eb0915491423u64.to_le_bytes());
    assert!(matches!(
        Plan::decode(&bad),
        Err(PlanError::FormatDigestMismatch { .. })
    ));

    // Truncation anywhere is a typed refusal, never a partial plan.
    for cut in [0, 3, 20, good.len() / 2, good.len() - 1] {
        assert!(Plan::decode(&good[..cut]).is_err(), "cut at {cut}");
    }

    // Trailing bytes after the sparse table rows are refused.
    let mut long = good.clone();
    long.push(0);
    assert_eq!(Plan::decode(&long), Err(PlanError::TrailingBytes(1)));

    // A dangling row reference is named by table, row, and field.
    let mut dangling = plan.clone();
    dangling.derives[0].ty = exact_plan::TypesId(999);
    assert_eq!(
        dangling.validate(),
        Err(PlanError::BadReference {
            table: "derives",
            row: 0,
            field: "ty"
        })
    );
    let bytes = dangling.encode();
    assert!(
        Plan::decode(&bytes).is_err(),
        "encoded dangling reference is refused on load"
    );

    assert_eq!(
        plan.check_code(Code { offset: 0, len: 0 }),
        Err(CodeError::Empty)
    );

    // A code body that indexes a missing slot is refused by pc and table.
    let mut bad_code = plan.clone();
    let start = bad_code.code.len() as u32;
    bad_code.code.to_mut().extend_from_slice(&[
        Opcode::LoadSlot as u8,
        7,
        0,
        0,
        0,
        Opcode::Return as u8,
    ]);
    bad_code.derives[0].body = Code {
        offset: start,
        len: 6,
    };
    assert_eq!(
        bad_code.validate(),
        Err(PlanError::BadCode {
            table: "derives",
            row: 0,
            field: "body",
            error: CodeError::BadIndex {
                pc: 0,
                table: "slots",
                index: 7
            }
        })
    );

    // A body without a terminating Return is refused.
    let mut no_return = plan.clone();
    let start = no_return.code.len() as u32;
    no_return.code.to_mut().push(Opcode::Unit as u8);
    no_return.derives[0].body = Code {
        offset: start,
        len: 1,
    };
    assert!(matches!(
        no_return.validate(),
        Err(PlanError::BadCode {
            error: CodeError::NoReturn,
            ..
        })
    ));

    // An unknown opcode byte is refused.
    let mut unknown = plan.clone();
    let start = unknown.code.len() as u32;
    unknown
        .code
        .to_mut()
        .extend_from_slice(&[250, Opcode::Return as u8]);
    unknown.derives[0].body = Code {
        offset: start,
        len: 2,
    };
    assert!(matches!(
        unknown.validate(),
        Err(PlanError::BadCode {
            error: CodeError::UnknownOpcode { pc: 0, byte: 250 },
            ..
        })
    ));
}

#[test]
fn raw_instruction_consumes_only_complete_operands() {
    let code = [Opcode::Unit as u8, Opcode::Command as u8, 1, 2, 3, 4, 5, 6];
    for end in 1..=code.len() {
        let mut r = Reader::new(&code[..end]);
        assert_eq!(Opcode::read_raw(&mut r), Some((Opcode::Unit, [0; 3])));
        let command = (Opcode::Command, [0x04030201, 0x0605, 0]);
        assert_eq!(
            Opcode::read_raw(&mut r),
            (end == code.len()).then_some(command)
        );
        assert_eq!(r.position(), [1, 2, 2, 2, 2, 6, 6, 8][end - 1]);
    }

    let mut r = Reader::new(&[250, Opcode::Unit as u8]);
    assert_eq!(Opcode::read_raw(&mut r), None);
    assert_eq!(r.position(), 1);
    assert_eq!(Opcode::read_raw(&mut r), Some((Opcode::Unit, [0; 3])));
}

#[test]
fn command_checks_its_name_before_reading_the_argument_count() {
    let mut plan = Plan::default();
    plan.replace_code(vec![Opcode::Unit as u8, Opcode::Command as u8, 0, 0, 0, 0]);
    let code = Code { offset: 0, len: 6 };
    assert_eq!(
        plan.check_code(code),
        Err(CodeError::BadIndex {
            pc: 1,
            table: "strings",
            index: 0,
        })
    );
    plan.strings.push("open");
    assert_eq!(plan.check_code(code), Err(CodeError::Truncated { pc: 1 }));
}

#[path = "format/mutations.rs"]
mod mutations;

#[test]
fn value_text_validates_utf8_across_blocks_and_at_the_declared_end() {
    let broken: &[&[u8]] = &[
        &[0x80],
        &[0xc0, 0xaf],
        &[0xe0, 0x9f, 0xbf],
        &[0xed, 0xa0, 0x80],
        &[0xf0, 0x8f, 0xbf, 0xbf],
        &[0xf4, 0x90, 0x80, 0x80],
        &[0xf5, 0x80, 0x80, 0x80],
        &[0xf0, 0x9f, 0x92],
    ];
    for pad in 0..192 {
        let prefix = "x".repeat(pad);
        let text = format!("{prefix}é日📬\u{10ffff}{}", "🦉".repeat(40));
        let value = Value::str(&text);
        assert_eq!(Value::from_bytes(&value.to_bytes()).unwrap(), value);
        for bad in broken {
            for tail in [0, 128] {
                let mut bytes = Value::str(&"x".repeat(pad + bad.len() + tail)).to_bytes();
                let start = bytes.len() - tail - bad.len();
                bytes[start..start + bad.len()].copy_from_slice(bad);
                // Even a continuation just beyond a truncated value belongs to the next read.
                bytes.push(0x80);
                let mut reader = Reader::new(&bytes);
                assert_eq!(Value::decode(&mut reader), Err(PlanError::BadUtf8));
                assert_eq!(reader.u8(), Ok(0x80));
            }
        }
    }
}

#[test]
fn values_round_trip_and_conform_to_shapes() {
    let plan = sample();
    let station = exact_plan::TypesId(2);
    let stations = exact_plan::TypesId(3);
    let v = Value::list(vec![
        Value::record(vec![Value::str("a"), Value::str("A")]),
        Value::record(vec![Value::str("b"), Value::str("B")]),
    ]);
    let bytes = v.to_bytes();
    assert_eq!(Value::from_bytes(&bytes).unwrap(), v);
    assert!(v.conforms(&plan, stations));
    assert!(!v.conforms(&plan, station), "a list is not a record");
    let wrong = Value::list(vec![Value::record(vec![
        Value::Number(1.0),
        Value::str("A"),
    ])]);
    assert!(
        !wrong.conforms(&plan, stations),
        "a number where a string field is declared"
    );
    assert!(!Value::some(Value::Number(1.0)).conforms(&plan, exact_plan::TypesId(0)));

    // The resource's compiled initial value decodes from the data pool and conforms.
    let res = plan.resource(exact_plan::ResourcesId(0));
    let initial = Value::from_bytes(plan.bytes(res.initial)).unwrap();
    assert!(initial.conforms(&plan, res.ty));

    // Hostile value bytes are refused, never trusted.
    assert_eq!(Value::from_bytes(&[9]), Err(PlanError::UnknownValueTag(9)));
    assert!(
        Value::from_bytes(&[0, 0, 0, 0, 0, 0, 0, 0xf8, 0x7f]).is_err(),
        "NaN is refused"
    );
    let mut deep = Vec::new();
    deep.resize(100, 5);
    deep.push(3);
    assert_eq!(Value::from_bytes(&deep), Err(PlanError::ValueTooDeep));
    let mut r = Reader::new(&[6, 0xff, 0xff, 0xff, 0x7f]);
    assert!(
        matches!(Value::decode(&mut r), Err(PlanError::BadCount(_))),
        "a huge count is refused before allocation"
    );
}

#[test]
fn the_assembler_resolves_forward_jumps() {
    let mut asm = Asm::new();
    let else_ = asm.label();
    let end = asm.label();
    asm.bool(false)
        .jump_if_false(else_)
        .number(1.0)
        .jump(end)
        .place(else_)
        .number(2.0)
        .place(end);
    let bytes = asm.finish();
    // Bool(0) = 2 bytes; JumpIfFalse = 5; Number = 9; Jump = 5; -> else_ at 21, end at 30.
    assert_eq!(bytes[2], Opcode::JumpIfFalse as u8);
    assert_eq!(u32::from_le_bytes(bytes[3..7].try_into().unwrap()), 21);
    assert_eq!(bytes[16], Opcode::Jump as u8);
    assert_eq!(u32::from_le_bytes(bytes[17..21].try_into().unwrap()), 30);
    assert_eq!(*bytes.last().unwrap(), Opcode::Return as u8);
}

#[test]
fn control_flow_is_forward_only_and_instruction_aligned() {
    let plan = sample();
    // A backward jump (`Jump 0; Return`) would loop forever at boot.
    let mut looping = plan.clone();
    let start = looping.code.len() as u32;
    looping.code.to_mut().extend_from_slice(&[
        Opcode::Jump as u8,
        0,
        0,
        0,
        0,
        Opcode::Return as u8,
    ]);
    looping.slots[0].init = Code {
        offset: start,
        len: 6,
    };
    assert!(matches!(
        looping.validate(),
        Err(PlanError::BadCode {
            error: CodeError::BadJump { pc: 0, target: 0 },
            ..
        })
    ));
    // A jump into the middle of an instruction.
    let mut misaligned = plan.clone();
    let start = misaligned.code.len() as u32;
    // Jump 7 lands inside the Number operand (Number is at 5, 9 bytes long).
    let mut body = vec![Opcode::Jump as u8, 7, 0, 0, 0, Opcode::Number as u8];
    body.extend_from_slice(&1.0f64.to_le_bytes());
    body.push(Opcode::Return as u8);
    let len = body.len() as u32;
    misaligned.code.to_mut().extend_from_slice(&body);
    misaligned.slots[0].init = Code { offset: start, len };
    assert!(matches!(
        misaligned.validate(),
        Err(PlanError::BadCode {
            error: CodeError::BadJump { pc: 0, target: 7 },
            ..
        })
    ));
    // A forward jump to the Return is fine.
    let mut fine = plan.clone();
    let start = fine.code.len() as u32;
    fine.code
        .to_mut()
        .extend_from_slice(&[Opcode::Jump as u8, 5, 0, 0, 0, Opcode::Return as u8]);
    fine.slots[0].init = Code {
        offset: start,
        len: 6,
    };
    assert_eq!(fine.validate(), Ok(()));
}

#[test]
fn region_topology_and_timer_progress_are_validated() {
    let plan = sample();
    let mut no_arms = plan.clone();
    no_arms.regions[0].arms.len = 0;
    assert!(matches!(
        no_arms.validate(),
        Err(PlanError::RegionArms {
            region: 0,
            kind: RegionKind::When,
            arms: 0
        })
    ));
    let mut stolen = plan.clone();
    stolen.arms[0].region = exact_plan::RegionsId(0);
    stolen.regions.push(exact_plan::RegionsRow {
        kind: RegionKind::Each,
        parent: None,
        arm: None,
        order: 9,
        subject: plan.regions[0].subject,
        key: plan.regions[0].key,
        arms: exact_plan::ArmsRange { start: 0, len: 1 },
    });
    assert!(matches!(
        stolen.validate(),
        Err(PlanError::ArmOwner { arm: 0 })
    ));
    let mut stuck = plan.clone();
    stuck.timers[0].interval_ms = 0;
    assert_eq!(stuck.validate(), Err(PlanError::ZeroInterval { timer: 0 }));
    // A one-shot timer is refused the same way: `after(0, x)` would fire at boot.
    stuck.timers[0].once = true;
    assert_eq!(stuck.validate(), Err(PlanError::ZeroInterval { timer: 0 }));
    // A frame timer (LLP 1073) carries no interval and repeats.
    stuck.timers[0].once = false;
    stuck.timers[0].frame = true;
    assert!(stuck.validate().is_ok());
    stuck.timers[0].interval_ms = 16;
    assert_eq!(stuck.validate(), Err(PlanError::FrameTimer { timer: 0 }));
    stuck.timers[0].interval_ms = 0;
    stuck.timers[0].once = true;
    assert_eq!(stuck.validate(), Err(PlanError::FrameTimer { timer: 0 }));
}

#[test]
fn a_huge_announced_count_reserves_little_before_it_is_refused() {
    // A header announcing 16M strings over a few bytes: refused by count
    // (count > remaining), and never reserved 16M entries first.
    let plan = sample();
    let mut bytes = plan.encode();
    // Format-7 layout for `sample()` (empty app_id, non-zero compiler_identity, no optional headers):
    // 24 B prefix + 4 B app_id len + 1 B header_mask + 8 B compiler_identity + 1 B pool_mask = 38 B.
    bytes[38..42].copy_from_slice(&(1u32 << 24).to_le_bytes());
    assert!(matches!(Plan::decode(&bytes), Err(PlanError::BadCount(_))));
}

#[test]
fn a_read_that_wraps_keeps_the_next_byte() {
    let mut r = Reader::new(&[1, 2]);
    assert_eq!(r.u8(), Ok(1));
    assert_eq!(
        r.bytes(usize::MAX),
        Err(PlanError::Truncated {
            needed: usize::MAX,
            available: 1,
        })
    );
    assert_eq!(r.u8(), Ok(2));
}

#[test]
fn a_count_is_bounded_by_max_count_and_the_bytes_left() {
    use exact_plan::bytes::MAX_COUNT;
    // Leave enough bytes for every count so only the format limit can reject it.
    let mut bytes = vec![0; 4 + MAX_COUNT + 1];
    let mut at = |n: usize| {
        bytes[..4].copy_from_slice(&(n as u32).to_le_bytes());
        Reader::new(&bytes).count()
    };
    assert_eq!(at((1 << 24) + 1908), Ok((1 << 24) + 1908));
    assert_eq!(at(MAX_COUNT), Ok(MAX_COUNT));
    assert_eq!(
        at(MAX_COUNT + 1),
        Err(PlanError::BadCount(MAX_COUNT as u32 + 1))
    );
}

// @ref LLP 1038 D2/D3/D5 — new rows, header link, cache key, and typed roster.
#[test]
fn a_placeholder_is_another_row_of_the_same_type_without_its_own() {
    // @ref LLP 1048.003 D6
    let mut b = PlanBuilder::from_plan(sample());
    let nearby = exact_plan::ResourcesId(0);
    let ty = b.plan().resources[0].ty;
    let other = b.resource("nearby#else", "no_stations", &[], ty, None);
    b.set_resource_placeholder(nearby, other);
    let plan = b.finish().unwrap();
    assert_eq!(Plan::decode(&plan.encode()).unwrap(), plan);
    assert_eq!(plan.resources[0].placeholder, Some(other));
    let refused = |bad: &Plan| {
        matches!(
            bad.validate(),
            Err(PlanError::BadReference {
                table: "resources",
                field: "placeholder",
                ..
            })
        )
    };
    let mut own = plan.clone();
    own.resources[0].placeholder = Some(nearby);
    assert!(refused(&own));
    let mut chained = plan.clone();
    chained.resources[1].placeholder = Some(nearby);
    assert!(refused(&chained));
    let mut typed = plan.clone();
    typed.resources[1].ty = plan.slots[0].ty;
    assert!(refused(&typed));
}

#[test]
fn router_format_round_trips_and_checks_semantic_links() {
    let mut b = PlanBuilder::from_plan(sample());
    let string = b.primitive(TypeKind::String);
    let ty = b.record("Router", &[("tab", string)]);
    let init = b.constant(&Value::Unit);
    let nav = b.slot("nav", ty, init);
    b.set_router(nav);
    let root = b.route("home", "/", None, true, false);
    b.route("thread", "/t/:thread", Some(root), false, false);
    b.route("notfound", "", None, false, true);
    let plan = b.finish().unwrap();
    assert_eq!(Plan::decode(&plan.encode()).unwrap(), plan);
    assert_eq!(plan.router, Some(nav));
    assert_eq!(
        Value::from_bytes(plan.bytes(plan.resources[0].initial_args)).unwrap(),
        Value::list(vec![Value::str("mv")])
    );
    for (parent, field) in [
        (Some(exact_plan::RoutesId(1)), "parent"),
        (Some(exact_plan::RoutesId(2)), "parent"),
    ] {
        let mut bad = plan.clone();
        bad.routes[1].parent = parent;
        assert!(
            matches!(Plan::decode(&bad.encode()), Err(PlanError::BadReference {table:"routes", row:1, field:f}) if f == field)
        );
    }
    let mut bad = plan.clone();
    bad.routes[1].notfound = true;
    assert!(matches!(
        bad.validate(),
        Err(PlanError::BadReference {
            table: "routes",
            field: "notfound",
            ..
        })
    ));
    let mut bad = plan.clone();
    bad.router = Some(exact_plan::SlotsId(999));
    assert!(matches!(
        Plan::decode(&bad.encode()),
        Err(PlanError::BadReference {
            table: "header",
            field: "router",
            ..
        })
    ));
    let mut bad = plan.clone();
    bad.router = Some(exact_plan::SlotsId(0));
    assert!(matches!(
        bad.validate(),
        Err(PlanError::BadReference {
            table: "header",
            field: "router",
            ..
        })
    ));
    let mut bad = plan.clone();
    bad.resources[0].initial_args.len = 0;
    assert!(matches!(
        bad.validate(),
        Err(PlanError::BadReference {
            table: "resources",
            field: "initial_args",
            ..
        })
    ));
    for (name, params, result) in [
        ("open", vec!["Router", "string"], "Router"),
        ("push", vec!["Router", "string"], "Router"),
        ("replace", vec!["Router", "string"], "Router"),
        (
            "replaceCovered",
            vec!["Router", "number", "string"],
            "Router",
        ),
        ("back", vec!["Router"], "Router"),
        ("select", vec!["Router", "string"], "Router"),
        ("go", vec!["Router", "string"], "Router"),
        ("stack", vec!["Router"], "list<Entry>"),
        ("top", vec!["Router"], "Entry"),
        ("depth", vec!["Router"], "number"),
        ("params", vec!["Router", "string"], "list<string>"),
        ("searchParam", vec!["Entry", "string"], "string"),
        ("sharedFiles", vec!["Entry", "string"], "SharedFiles"),
        ("fragment", vec!["Entry"], "string"),
        ("encodeURIComponent", vec!["string"], "string"),
        ("includes", vec!["any", "any"], "bool"),
        ("slice", vec!["any", "number", "number"], "any"),
        ("concat", vec!["any", "any"], "any"),
        ("indexOf", vec!["any", "any"], "number"),
        ("split", vec!["string", "string"], "list<string>"),
        ("startsWith", vec!["string", "string"], "bool"),
        ("endsWith", vec!["string", "string"], "bool"),
    ] {
        let f = Stdlib::from_name(name).unwrap();
        assert_eq!(f.params(), params);
        assert_eq!(f.returns(), result);
        assert_eq!(Stdlib::from_wire(f as u8), Some(f));
    }
    assert_eq!(Stdlib::PerformanceNow as u8, 0);
    assert_eq!(Stdlib::Min as u8, 7);
}

#[test]
fn sites_nest_at_most_max_site_depth_and_types_never_contain_themselves() {
    use exact_plan::MAX_SITE_DEPTH;
    let deep = |levels: usize| {
        let mut b = PlanBuilder::new(0, 1);
        let mut parent = None;
        for _ in 0..levels {
            parent = Some(b.node(0, parent, None, 0, &[], &[], None));
        }
        b.finish()
    };
    assert!(deep(MAX_SITE_DEPTH).is_ok());
    assert!(matches!(
        deep(MAX_SITE_DEPTH + 1),
        Err(PlanError::SiteTooDeep { table: "nodes", .. })
    ));
    let mut cycle = deep(2).unwrap();
    cycle.nodes.to_mut()[0].parent = Some(exact_plan::NodesId(1));
    assert!(matches!(
        cycle.validate(),
        Err(PlanError::SiteTooDeep { .. })
    ));

    let mut b = PlanBuilder::new(0, 1);
    let number = b.primitive(TypeKind::Number);
    let list = b.list(number);
    let row = b.record("Row", &[("n", number), ("items", list)]);
    let mut plan = b.finish().unwrap();
    plan.types[list.0 as usize].elem = Some(row);
    assert!(matches!(plan.validate(), Err(PlanError::TypeCycle { .. })));
}

/// A site with a parent sits in its parent's arm, so the arms around a site
/// (`frame_cut`'s walk outward) end: a region inside its own arm is refused
/// at load, not looped on by the first reader of its frames.
#[test]
fn a_site_is_in_its_parents_arm() {
    let arm = exact_plan::ArmsId(0);
    assert_eq!(sample().frame_cut(Some(arm), None), Some(1));
    let mut own = sample();
    own.regions[0].arm = Some(arm);
    assert_eq!(
        Plan::decode(&own.encode()).err(),
        Some(PlanError::BadReference {
            table: "regions",
            row: 0,
            field: "arm"
        })
    );
    let mut stray = sample();
    stray.nodes.to_mut()[1].arm = Some(arm);
    assert_eq!(
        stray.validate().err(),
        Some(PlanError::BadReference {
            table: "nodes",
            row: 1,
            field: "arm"
        })
    );
}

/// LLP 1017.003 D5: a `Map`/`Filter` callback body is a region no jump
/// leaves or enters, though a branch around it may land on its end.
#[test]
fn a_callback_body_is_entered_and_left_only_at_its_ends() {
    let plan = sample();
    let with = |body: Vec<u8>| {
        let mut p = plan.clone();
        let start = p.code.len() as u32;
        let len = body.len() as u32;
        p.code.to_mut().extend_from_slice(&body);
        p.slots[0].init = Code { offset: start, len };
        p.validate()
    };
    let u32le = |v: u32| v.to_le_bytes();
    let bad = |pc: usize, target: u32| {
        Err(PlanError::BadCode {
            table: "slots",
            row: 0,
            field: "init",
            error: CodeError::BadJump { pc, target },
        })
    };
    // Unit@0; Map@1 end 12 [Unit@6; Jump@7 12 (its end, from inside)]; Return@12.
    let mut fine = vec![Opcode::Unit as u8, Opcode::Map as u8];
    fine.extend(u32le(12));
    fine.push(Opcode::Unit as u8);
    fine.push(Opcode::Jump as u8);
    fine.extend(u32le(12));
    fine.push(Opcode::Return as u8);
    assert_eq!(with(fine.clone()), Ok(()));
    // The same jump past the end leaves the body.
    let mut leaves = fine.clone();
    leaves[8..12].copy_from_slice(&u32le(13));
    leaves.push(Opcode::Return as u8);
    assert_eq!(with(leaves), bad(7, 13));
    // Jump@0 11 into Filter@6's body [Unit@11], which ends at 12.
    let mut enters = vec![Opcode::Jump as u8];
    enters.extend(u32le(11));
    enters.push(Opcode::Unit as u8);
    enters.push(Opcode::Filter as u8);
    enters.extend(u32le(12));
    enters.push(Opcode::Unit as u8);
    enters.push(Opcode::Return as u8);
    assert_eq!(with(enters), bad(0, 11));
    // A branch around the whole body lands on its end: fine.
    let mut around = vec![Opcode::Jump as u8];
    around.extend(u32le(12));
    around.push(Opcode::Unit as u8);
    around.push(Opcode::Filter as u8);
    around.extend(u32le(12));
    around.push(Opcode::Unit as u8);
    around.push(Opcode::Return as u8);
    assert_eq!(with(around), Ok(()));
    // Bodies nest: an inner one may not end past its outer one.
    // Map@1 ends at 13, Map@7 inside it at 14.
    let mut crossed = vec![Opcode::Unit as u8, Opcode::Map as u8];
    crossed.extend(u32le(13));
    crossed.push(Opcode::Unit as u8);
    crossed.push(Opcode::Map as u8);
    crossed.extend(u32le(14));
    crossed.push(Opcode::Unit as u8);
    crossed.push(Opcode::Unit as u8);
    crossed.push(Opcode::Return as u8);
    assert_eq!(with(crossed), bad(7, 14));
    // An earlier jump spans one body and lands inside the next.
    let mut later = Asm::new();
    let first = later.label();
    let inside = later.label();
    let last = later.label();
    later
        .jump(inside)
        .each_item(Opcode::Map, first)
        .simple(Opcode::Unit)
        .place(first)
        .each_item(Opcode::Filter, last)
        .place(inside)
        .simple(Opcode::Unit)
        .place(last);
    assert_eq!(with(later.finish()), bad(0, 16));
    // A jump after the body with the same target cannot hide an earlier escape.
    let mut escape = Asm::new();
    let end = escape.label();
    let past = escape.label();
    let last = escape.label();
    escape
        .each_item(Opcode::Map, end)
        .jump(past)
        .place(end)
        .jump(past)
        .place(past)
        .jump(last)
        .place(last);
    assert_eq!(with(escape.finish()), bad(5, 15));
}

#[test]
fn a_plan_without_compiled_values_keeps_every_other_data_range() {
    let mut b = PlanBuilder::from_plan(sample());
    let ty = b.plan().resources[0].ty;
    let other = b.resource("nearby#else", "no_stations", &[], ty, None);
    b.set_resource_placeholder(exact_plan::ResourcesId(0), other);
    let empty = Value::list(Vec::new());
    b.set_resource_placeholder_value(other, &empty);
    let plan = b.finish().unwrap();
    let bare = plan.without_compiled_values();
    // Decoding is the validation pass, so the rewritten plan is a valid one.
    assert_eq!(Plan::decode(&bare.encode()).unwrap(), bare);
    for row in &bare.resources {
        assert_eq!((row.initial.len, row.initial_args.len), (0, 0));
    }
    assert!(bare.data.len() < plan.data.len());
    let kept = &bare.resources[other.0 as usize];
    assert_eq!(
        Value::from_bytes(bare.bytes(kept.placeholder_value)).unwrap(),
        empty
    );
    // Nothing else changes.
    let mut same = bare.clone();
    same.resources = plan.resources.clone();
    same.data = plan.data.clone();
    assert_eq!(same, plan);
}

/// The roster appends `formatShortcut` with its hidden platform argument, then `firstGraphemes`,
/// `formatDateRange`, `scrollMetrics`, `timestampAt`, `formatDuration`, `relativeTime`,
/// `canonicalLocale`, `langOf` with its hidden page language, `normalize`, `foldAccents`,
/// `graphemes`, `isIdeographic`, `foldLatinAccents` and `replaceCovered`.
/// The opcode roster holds `CallActionProp`, which every reader has, before the opcodes of extensions.
/// The event roster appends `zoomend` after `pointerdowncapture`.
/// All Format 7 readers and writers share this core digest (LLP 1248 D4).
#[test]
fn the_format_digest_is_pinned() {
    assert_eq!(
        FORMAT_DIGEST, 0x0a1617087bbea983,
        "the plan format digest moved: if intended, name the break and the hosts that move"
    );
}

#[test]
fn invalid_timer_wait_rows_are_refused_by_the_decoder() {
    for (wait, maximum, frame, tolerance) in [
        (5, 0, false, 0),
        (255, 0, false, 0),
        (0, 1, false, 0),
        (1, 1, false, 0),
        (2, 1, false, 0),
        (1, 0, true, 0),
        (2, 0, true, 0),
        (3, 0, true, 0),
        (4, 0, true, 0),
        (0, 0, true, 1),
        (1, 0, false, 1),
        (2, 0, false, 1),
        (3, 0, false, 1),
        (4, 0, false, 1),
    ] {
        let mut plan = sample();
        let row = &mut plan.timers[0];
        row.wait = wait;
        row.max_ms = maximum;
        row.frame = frame;
        row.tolerance_ms = tolerance;
        if frame {
            row.interval_ms = 0;
            row.once = false;
        }
        assert!(
            matches!(
                Plan::decode(&plan.encode()),
                Err(PlanError::TimerWait { timer: 0 })
            ),
            "wait={wait} max={maximum} frame={frame} tolerance={tolerance}"
        );
    }
}

#[test]
fn equal_types_share_the_first_row_also_in_a_resumed_plan() {
    let members = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    let kind = members(&["saved", "kept"]);
    let mut b = PlanBuilder::new(0, 0);
    let string = b.primitive(TypeKind::String);
    let record = b.record("enum", &[("saved", string), ("kept", string)]);
    let first = b.string_enum(&kind);
    assert_ne!(first, record);
    let (list, option) = (b.list(first), b.option(first));
    let rows = (b.plan().types.len(), b.plan().fields.len());
    let again = b.string_enum(&kind);
    assert_eq!(again, first);
    assert_eq!((b.list(again), b.option(again)), (list, option));
    assert_eq!((b.plan().types.len(), b.plan().fields.len()), rows);
    // The first member is a default, so the order is part of the type.
    assert_ne!(b.string_enum(&members(&["kept", "saved"])), first);
    assert_ne!(b.string_enum(&members(&["saved"])), first);

    let mut plan = b.finish().unwrap();
    for id in [string, first] {
        plan.types.push(plan.types[id.0 as usize].clone());
    }
    let mut resumed = PlanBuilder::from_plan(plan);
    assert_eq!(resumed.string_enum(&kind), first);
    assert_eq!(resumed.primitive(TypeKind::String), string);
}

/// LLP 1101.003 D9: the header names the plan's surface, and each decoder
/// refuses the other's by name before reading a table. A plan no compiler
/// wrote (an empty surface) is a GUI plan.
#[test]
fn each_decoder_takes_only_its_own_surface() {
    let mut terminal = sample();
    terminal.surface = "terminal".into();
    let bytes = terminal.encode();
    let refused = PlanError::WrongSurface {
        plan: "terminal".into(),
        host: "gui",
    };
    assert_eq!(Plan::decode(&bytes).unwrap_err(), refused);
    assert_eq!(
        Plan::decode_static(bytes.clone().leak()).unwrap_err(),
        refused
    );
    assert_eq!(Plan::decode_terminal(&bytes).unwrap(), terminal);
    assert_eq!(terminal.redecode().unwrap(), terminal);
    for surface in ["gui", ""] {
        let mut gui = sample();
        gui.surface = surface.into();
        let bytes = gui.encode();
        assert_eq!(Plan::decode(&bytes).unwrap(), gui);
        assert_eq!(gui.redecode().unwrap(), gui);
        assert_eq!(
            Plan::decode_terminal(&bytes).unwrap_err(),
            PlanError::WrongSurface {
                plan: "gui".into(),
                host: "terminal",
            }
        );
    }
}

/// W1 seeded Format-7 admission tests (`LLP 1248` D4):
/// - An unadmitted optional table (such as `component_def_frames` or `component_defs`)
///   decoded with `BASE_MASK` fails closed with `PlanError::UnadmittedTable`, never silently skipped.
/// - Malformed sparse directory entries (unknown table_id, zero rows, out-of-order/duplicate IDs)
///   and corrupted `EXT_FEATURES` table digests fail closed.
#[test]
fn seeded_format7_unadmitted_tables_and_malformed_directory_fail_closed() {
    use exact_plan::{
        table_id, ActionsRange, ArmsRange, ComponentDefFramesRow, ComponentDefsId,
        ComponentDefsRow, DerivesRange, RegionsRow, SlotsRange,
    };

    let mut framed = sample();
    let unit = framed.regions[0].subject;
    let arm_id = exact_plan::ArmsId(framed.arms.len() as u32);
    let region_id = exact_plan::RegionsId(framed.regions.len() as u32);
    framed.arms.push(exact_plan::ArmsRow { region: region_id });
    framed.regions.push(RegionsRow {
        kind: RegionKind::Each,
        parent: None,
        arm: None,
        order: 0,
        subject: unit,
        key: unit,
        arms: ArmsRange {
            start: arm_id.0,
            len: 1,
        },
    });
    let name = exact_plan::StrId(0);
    framed.component_defs.push(ComponentDefsRow {
        name,
        arm: arm_id,
        props: DerivesRange { start: 0, len: 0 },
    });
    framed.component_def_frames.push(ComponentDefFramesRow {
        def: ComponentDefsId(0),
        slots: SlotsRange { start: 0, len: 0 },
        action_props: ActionsRange { start: 0, len: 0 },
    });
    framed.validate().unwrap();

    let bytes = framed.encode();
    // Full mask decodes and round-trips identically.
    assert_eq!(Plan::decode(&bytes).unwrap(), framed);
    assert_eq!(
        Plan::decode_admitted::<
            { table_id::BASE_MASK | table_id::COMPONENT_MASK | table_id::FRAMES_MASK },
        >(&bytes)
        .unwrap(),
        framed
    );

    // Seed 1: BASE_MASK refuses component_defs fail-closed.
    assert_eq!(
        Plan::decode_admitted::<{ table_id::BASE_MASK }>(&bytes),
        Err(PlanError::UnadmittedTable {
            id: table_id::COMPONENT_DEFS,
            table: "component_defs",
        })
    );

    // Seed 2: BASE_MASK | COMPONENT_MASK refuses component_def_frames fail-closed.
    assert_eq!(
        Plan::decode_admitted::<{ table_id::BASE_MASK | table_id::COMPONENT_MASK }>(&bytes),
        Err(PlanError::UnadmittedTable {
            id: table_id::COMPONENT_DEF_FRAMES,
            table: "component_def_frames",
        })
    );

    // Seed 3: corrupted directory entries (unknown table id, duplicate id, zero row count) fail closed.
    let base = sample();
    let base_bytes = base.encode();
    // Locate `table_count` by walking prefix + header + pools.
    let mut r = Reader::new(&base_bytes);
    r.bytes(24).unwrap();
    let _ = r.str().unwrap();
    let hm = r.u8().unwrap();
    assert_eq!(hm, exact_plan::HEADER_COMPILER_IDENTITY);
    let _ = r.u64().unwrap();
    let pm = r.u8().unwrap();
    if pm & 1 != 0 {
        for _ in 0..r.count().unwrap() {
            let _ = r.str().unwrap();
        }
    }
    if pm & 2 != 0 {
        let n = r.count().unwrap();
        r.bytes(n).unwrap();
    }
    if pm & 4 != 0 {
        let n = r.count().unwrap();
        r.bytes(n).unwrap();
    }
    let dir_at = r.position();
    let tc = base_bytes[dir_at] as usize;
    assert!(tc >= 2);
    let first_entry_at = dir_at + 1;
    let second_entry_at = first_entry_at + 4;

    // Unknown table_id >= COUNT.
    let mut bad_tid = base_bytes.clone();
    bad_tid[first_entry_at + 3] = table_id::COUNT as u8;
    assert_eq!(
        Plan::decode(&bad_tid),
        Err(PlanError::UnadmittedTable {
            id: table_id::COUNT as u8,
            table: "unknown",
        })
    );

    // Out-of-order / duplicate table_id.
    let mut dup_tid = base_bytes.clone();
    dup_tid[second_entry_at + 3] = dup_tid[first_entry_at + 3];
    assert_eq!(
        Plan::decode(&dup_tid),
        Err(PlanError::BadReference {
            table: "directory",
            row: dup_tid[first_entry_at + 3] as u32,
            field: "table_id",
        })
    );

    // Zero row_count in sparse directory.
    let mut zero_rows = base_bytes.clone();
    zero_rows[first_entry_at] = 0;
    zero_rows[first_entry_at + 1] = 0;
    zero_rows[first_entry_at + 2] = 0;
    assert_eq!(Plan::decode(&zero_rows), Err(PlanError::BadCount(0)));
}

#[path = "format/paged.rs"]
mod paged;

#[path = "format/fonts.rs"]
mod fonts;

#[path = "format/static_plans.rs"]
mod static_plans;

#[test]
fn a_repeated_list_must_fit_the_new_reply() {
    let mut decoder = exact_plan::value::ReplyDecoder::default();
    let mut list = Value::list(vec![Value::Bool(true); 256]).to_bytes();
    let Value::List(first) = decoder.decode(&list).unwrap() else {
        panic!()
    };
    let Value::List(next) = decoder.decode(&list).unwrap() else {
        panic!()
    };
    assert!(exact_plan::Items::ptr_eq(&first, &next));

    *list.last_mut().unwrap() = 0;
    assert_eq!(decoder.decode(&list), Value::from_bytes(&list));
    for depth in [63, 64] {
        let mut nested = vec![5; depth];
        nested.extend_from_slice(&list);
        assert_eq!(decoder.decode(&nested), Value::from_bytes(&nested));
    }
    decoder.decode(&list).unwrap();
    list.push(3);
    assert_eq!(decoder.decode(&list), Err(PlanError::TrailingBytes(1)));
}

#[test]
fn an_edit_can_move_the_bytes_of_an_unchanged_group() {
    let mut decoder = exact_plan::value::ReplyDecoder::default();
    let page = |name: &str| {
        let mut rows = vec![Value::record(vec![Value::Number(1.)]); 257];
        rows[0] = Value::record(vec![Value::str(name)]);
        Value::list(rows).to_bytes()
    };
    let Value::List(before) = decoder.decode(&page("A")).unwrap() else {
        panic!()
    };
    let bytes = page("New name");
    let after = decoder.decode(&bytes).unwrap();
    assert_eq!(after.to_bytes(), bytes);
    let Value::List(after) = after else { panic!() };
    let (Value::Record(a), Value::Record(b)) = (&before[256], &after[256]) else {
        panic!()
    };
    assert!(exact_plan::Items::ptr_eq(a, b));
    drop(after);
    decoder.release_unused();
    let Value::List(reloaded) = decoder.decode(&bytes).unwrap() else {
        panic!()
    };
    let Value::Record(c) = &reloaded[256] else {
        panic!()
    };
    assert!(!exact_plan::Items::ptr_eq(a, c));
}
