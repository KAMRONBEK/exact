//! Records: a whole one, an update of one, and the fields either writes.

use super::compile;
use crate::{err, LowerError, Lowerer};
use contract_syntax::{Expr, Span};
use contract_types::{Scope, Ty};
use exact_plan::asm::Asm;

/// `Shape(field=expr, …)` (LLP 1035.005.000 D3) and `base with { field: expr, … }`
/// (LLP 1249 D3), checked already: each field's value in declaration order, then
/// `Record`. An update binds its base once as a local and reads each kept field
/// from there, compiling `base` once without re-inferring.
pub(super) fn record(
    l: &mut Lowerer<'_>,
    asm: &mut Asm,
    shape: &str,
    args: &[Expr],
    scope: &Scope,
    locals: &mut u16,
) -> Result<Ty, LowerError> {
    let base = match contract_types::records::base(args) {
        Some(b) => {
            compile(l, asm, b, scope, locals)?;
            asm.bind_local();
            Some((crate::next_local(locals, b.span())?, b.span()))
        }
        None => None,
    };
    emit_record_fields(l, asm, shape, args, base, scope, locals)
}

#[inline(never)]
pub(super) fn compile_record_update(
    l: &mut Lowerer<'_>,
    asm: &mut Asm,
    base_expr: &Expr,
    fields: &[Expr],
    span: Span,
    scope: &Scope,
    locals: &mut u16,
) -> Result<Ty, LowerError> {
    let base_ty = compile(l, asm, base_expr, scope, locals)?;
    let Ty::Record(shape) = base_ty else {
        return err(
            "lower-record-base",
            format!("`with {{ … }}` updates a record value, given `{base_ty}`"),
            span,
        );
    };
    asm.bind_local();
    let local = crate::next_local(locals, base_expr.span())?;
    emit_record_fields(
        l,
        asm,
        &shape,
        fields,
        Some((local, base_expr.span())),
        scope,
        locals,
    )
}

#[cfg(test)]
std::thread_local! {
    /// Named-argument visits and field lookups performed by `emit_record_fields`.
    static RECORD_FIELD_LOOKUPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn emit_record_fields(
    l: &mut Lowerer<'_>,
    asm: &mut Asm,
    shape: &str,
    args: &[Expr],
    base: Option<(u16, Span)>,
    scope: &Scope,
    locals: &mut u16,
) -> Result<Ty, LowerError> {
    let fields: Vec<(String, Ty)> = l.types.shapes.map[shape].clone();
    // Resolve every supplied argument to its declared field slot once, then
    // emit values in declaration order (`LLP 1184`).
    let mut overrides: Vec<Option<&Expr>> = vec![None; fields.len()];
    for arg in args {
        let Expr::NamedArg(name, value, _) = arg else {
            continue;
        };
        #[cfg(test)]
        RECORD_FIELD_LOOKUPS.with(|count| count.set(count.get() + 1));
        if let Some((index, _)) = l.types.shapes.field(shape, name) {
            overrides[index].get_or_insert(value.as_ref());
        }
    }
    for (i, ((field, want_ty), named)) in fields.iter().zip(overrides).enumerate() {
        #[cfg(test)]
        RECORD_FIELD_LOOKUPS.with(|count| count.set(count.get() + 1));
        match (named, base) {
            (Some(value), _) => {
                let have = compile(l, asm, value, scope, locals)?;
                crate::tagged_enums::coerce_id(asm, &have, want_ty);
            }
            (None, Some((local, base_span))) => {
                asm.load_local(local);
                asm.field(field_operand(i, field, base_span)?);
            }
            (None, None) => {
                return err(
                    "lower-record-field",
                    format!("`{shape}(…)` has no `{field}`"),
                    args.first().map(Expr::span).unwrap_or_default(),
                )
            }
        }
    }
    let ty = Ty::Record(shape.to_owned());
    let id = l.ty_id(&ty)?;
    asm.record(id);
    if base.is_some() {
        *locals -= 1;
        asm.drop_local();
    }
    Ok(ty)
}

#[cfg(test)]
mod wide_record_tests {
    use super::RECORD_FIELD_LOOKUPS;
    use std::fmt::Write as _;

    fn wide_record_program(field_count: usize, partial_update: bool) -> String {
        let mut src = String::from("type Wide = {\n");
        for i in 0..field_count {
            writeln!(src, "  f{i}: number,").unwrap();
        }
        src.push_str("}\ncomponent App:\n  state w = Wide(");
        for (idx, i) in (0..field_count).rev().enumerate() {
            if idx > 0 {
                src.push_str(", ");
            }
            write!(src, "f{i}={i}").unwrap();
        }
        src.push_str(")\n  derive u = w with { ");
        if partial_update {
            write!(src, "f{}: 999, f0: 777", field_count - 1).unwrap();
        } else {
            for (idx, i) in (0..field_count).rev().enumerate() {
                if idx > 0 {
                    src.push_str(", ");
                }
                write!(src, "f{i}: {}", i + 1000).unwrap();
            }
        }
        src.push_str(" }\n  view:\n    text `${u.f0}`\n");
        src
    }

    fn seeded_quadratic_update_comparisons(field_count: usize) -> usize {
        // Scanning all N overrides from the start once per declared field for
        // one reverse-ordered constructor and one reverse-ordered full update.
        field_count * (field_count + 1)
    }

    #[test]
    fn wide_record_lowering_work_scales_linearly_and_emits_declaration_order() {
        for field_count in [64usize, 128, 256, 512] {
            let src = wide_record_program(field_count, false);
            let file = contract_syntax::parse(&src).unwrap();
            let checked = contract_types::check(&file, crate::tags::style).unwrap();
            let analysis = contract_analyze::check(&checked).unwrap();

            RECORD_FIELD_LOOKUPS.with(|count| count.set(0));
            let plan = crate::lower(&checked, &analysis, None)
                .unwrap_or_else(|e| panic!("field_count={field_count} lower failed: {e}"));
            let lookups = RECORD_FIELD_LOOKUPS.with(|count| count.get());

            // Constructor + full update: each visits N named args and N declared fields = 4N.
            let linear_bound = 4 * field_count;
            assert_eq!(
                lookups, linear_bound,
                "field_count={field_count}: expected exact linear work {linear_bound}, got {lookups}"
            );
            let seeded = seeded_quadratic_update_comparisons(field_count);
            assert!(
                seeded > linear_bound,
                "field_count={field_count}: seeded quadratic count {seeded} must exceed {linear_bound}"
            );

            // Verify bytecode emits numeric constants strictly in declaration order
            // (0..field_count for `w`, 1000..1000+field_count for `u`) despite reverse source order.
            let decoded = exact_plan::Plan::decode(&plan.encode()).unwrap();
            let extract_nums = |code: exact_plan::Code| -> Vec<f64> {
                let mut reader = exact_plan::bytes::Reader::new(decoded.code(code));
                let mut nums = Vec::new();
                while !reader.is_empty() {
                    let opcode = exact_plan::Opcode::from_wire(reader.u8().unwrap()).unwrap();
                    match opcode {
                        exact_plan::Opcode::Number => nums.push(reader.f64().unwrap()),
                        exact_plan::Opcode::LoadSlot
                        | exact_plan::Opcode::LoadDerive
                        | exact_plan::Opcode::Record => {
                            let _ = reader.u32().unwrap();
                        }
                        exact_plan::Opcode::LoadLocal | exact_plan::Opcode::Field => {
                            let _ = reader.u16().unwrap();
                        }
                        exact_plan::Opcode::BindLocal
                        | exact_plan::Opcode::DropLocal
                        | exact_plan::Opcode::Return => {}
                        other => panic!("unexpected opcode in wide record body: {other:?}"),
                    }
                }
                nums
            };
            let ctor_nums = extract_nums(decoded.slots[0].init);
            let expected_ctor: Vec<f64> = (0..field_count).map(|i| i as f64).collect();
            assert_eq!(ctor_nums, expected_ctor);

            let update_nums = extract_nums(decoded.derives[0].body);
            let expected_update: Vec<f64> = (0..field_count).map(|i| (i + 1000) as f64).collect();
            assert_eq!(update_nums, expected_update);
        }

        // Also verify partial `with` update preserves declaration order:
        // field 0 gets override 777, middle fields read Field(i) from local, last gets 999.
        let src = wide_record_program(64, true);
        let file = contract_syntax::parse(&src).unwrap();
        let checked = contract_types::check(&file, crate::tags::style).unwrap();
        let analysis = contract_analyze::check(&checked).unwrap();
        let plan = crate::lower(&checked, &analysis, None).unwrap();
        let decoded = exact_plan::Plan::decode(&plan.encode()).unwrap();
        let mut reader = exact_plan::bytes::Reader::new(decoded.code(decoded.derives[0].body));
        let mut fields_read = Vec::new();
        let mut nums = Vec::new();
        while !reader.is_empty() {
            let opcode = exact_plan::Opcode::from_wire(reader.u8().unwrap()).unwrap();
            match opcode {
                exact_plan::Opcode::Number => nums.push(reader.f64().unwrap()),
                exact_plan::Opcode::Field => fields_read.push(reader.u16().unwrap()),
                exact_plan::Opcode::LoadSlot
                | exact_plan::Opcode::LoadDerive
                | exact_plan::Opcode::Record => {
                    let _ = reader.u32().unwrap();
                }
                exact_plan::Opcode::LoadLocal => {
                    let _ = reader.u16().unwrap();
                }
                exact_plan::Opcode::BindLocal
                | exact_plan::Opcode::DropLocal
                | exact_plan::Opcode::Return => {}
                other => panic!("unexpected opcode in partial wide record update: {other:?}"),
            }
        }
        assert_eq!(nums, vec![777.0, 999.0]);
        assert_eq!(fields_read, (1u16..63).collect::<Vec<_>>());
    }
}

/// A record field's index as the `Field` operand, refused at `span` past the
/// last index one instruction addresses.
pub(crate) fn field_operand(index: usize, field: &str, span: Span) -> Result<u16, LowerError> {
    crate::operand(index, span, |most| {
        format!("field `{field}` is at index {index} of its record, past {most}, the last a field read addresses: move it and the fields after it into a nested shape")
    })
}
