use super::refused;
use exact_plan::{bytecode::instructions, Opcode, Plan, TypeKind};

const ARCHIVE: &str = r#"type Reply = { ok: bool }

source archive(id: string) -> Reply:
  url "https://example.invalid/archive"
  method "POST"
  body json

component App:
  state error = ""
  mutation archived as shape Reply parallel on failed(e, id):
    error = id + e.message
  action remove(id: string):
    send archived = archive(id) key=id
  view:
    column:
      for id in ["a", "b"] key=id:
        button `Archive ${id}` press=remove(id)
        if pending(archived, id):
          text "Saving"
      text `${error} ${pending(archived)}`
"#;

#[test]
fn archive_keeps_the_local_key_out_of_the_source_signature() {
    let formatted =
        contract_syntax::fmt::format_canonical(&ARCHIVE.replace("archived", "key")).unwrap();
    assert!(
        formatted.contains("send key = archive(id) key=id"),
        "{formatted}"
    );
    let p = contract::compile(ARCHIVE).unwrap();
    let p = Plan::decode(&p.encode()).unwrap();
    assert_eq!(p.sources[0].params.len, 1);
    let params = p.action(p.failure_action(0).unwrap()).params;
    assert_eq!(params.len, 2);
    assert_eq!(
        p.type_(p.param(params.iter().last().unwrap()).ty).kind,
        TypeKind::String
    );
    let mut ops = Vec::new();
    p.each_code(&mut |c| {
        for step in instructions(p.code(c)) {
            let ins = step.unwrap();
            if ins.op == Opcode::Send {
                assert_eq!(ins.args[2], 1);
            }
            ops.push(ins.op);
        }
    });
    for op in [
        Opcode::PendingMutation,
        Opcode::PendingKey,
        Opcode::SendKey,
        Opcode::Send,
    ] {
        assert!(ops.contains(&op), "{ops:?}");
    }
    for target in ["ios", "macos", "android", "linux", "windows", "web"] {
        let errors =
            contract::check_plan_target(&p, target, None, "app.contract".as_ref()).unwrap_err();
        assert!(
            errors.iter().any(|e| e.id == "send-key-target"
                && e.message.contains("archived")
                && e.message.contains("distinct mutations")
                && e.message.contains("app-owned write store")),
            "{errors:?}"
        );
    }
}

#[test]
fn every_send_and_pending_read_uses_the_same_scalar_type() {
    let single = ARCHIVE
        .replace("failed(e, id)", "failed(e)")
        .replace("id + ", "");
    for key in ["id", "3", "false"] {
        let source = single
            .replace("archive(id) key=id", &format!("archive(id) key={key}"))
            .replace(
                "pending(archived, id)",
                &format!("pending(archived, {key})"),
            );
        contract::compile(&source).unwrap();
    }
    for (from, to) in [
        ("archive(id) key=id", "archive(id)"),
        ("archive(id) key=id", "archive(id) key=[id]"),
        (
            "archive(id) key=id",
            "archive(id) key=id\n    send archived = archive(id)",
        ),
        (
            "archive(id) key=id",
            "archive(id)\n    send archived = archive(id) key=id",
        ),
        (
            "archive(id) key=id",
            "archive(id) key=id\n    send archived = archive(id) key=1",
        ),
        ("pending(archived, id)", "pending(archived, false)"),
        ("parallel", "queue"),
        ("parallel", ""),
    ] {
        let e = refused(&ARCHIVE.replace(from, to));
        assert_eq!(e.id, "type-send-key", "{to}: {e}");
    }
    let source = single.replace("archive(id) key=id", "archive(id)");
    assert_eq!(refused(&source).id, "type-pending-argument");
    assert_eq!(
        refused(&single.replace("parallel", "parallel then done")).id,
        "type-parallel-then"
    );
    let plain = source.replace("pending(archived, id)", "pending(archived)");
    let plain = contract::compile(&plain).unwrap();
    assert!(Plan::decode_runtime(&plain.encode())
        .unwrap()
        .send_keys
        .is_empty());
}

#[test]
fn decoding_checks_key_rows_send_pairing_and_failure_parameters() {
    let plan = contract::compile(ARCHIVE).unwrap();
    assert!(matches!(
        Plan::decode_runtime(&plan.encode()),
        Err(exact_plan::PlanError::UnadmittedTable {
            table: "send_keys",
            ..
        })
    ));
    let mut bad = plan.clone();
    bad.send_keys.push(bad.send_keys[0].clone());
    assert!(Plan::decode(&bad.encode()).is_err());
    let mut bad = plan.clone();
    bad.mutations[0].mode = exact_plan::MutationMode::Queue;
    assert!(Plan::decode(&bad.encode()).is_err());
    let mut bad = plan.clone();
    bad.send_keys[0].ty = bad.mutations[0].ty;
    assert!(Plan::decode(&bad.encode()).is_err());
    let mut bad = plan.clone();
    let second = bad.action(bad.failure_action(0).unwrap()).params.start + 1;
    bad.params[second as usize].ty = bad
        .types
        .iter()
        .position(|t| t.kind == TypeKind::Bool)
        .map(|i| exact_plan::TypesId(i as u32))
        .unwrap();
    assert!(Plan::decode(&bad.encode()).is_err());
    let mut bad = plan.clone();
    bad.send_keys.clear();
    assert!(Plan::decode_runtime(&bad.encode()).is_err());
    assert!(Plan::decode(&bad.encode()).is_err());
    let mut bad = plan;
    let key = instructions(&bad.code_bytes())
        .flatten()
        .find(|i| i.op == Opcode::SendKey)
        .unwrap();
    bad.code_mut()[key.pc] = Opcode::PendingMutation as u8;
    assert!(Plan::decode(&bad.encode()).is_err());
}

#[test]
fn a_jump_cannot_skip_the_key_of_a_send() {
    use exact_plan::{
        asm::{Arg, Asm},
        builder::PlanBuilder,
        CodeError, MutationsId,
    };
    let mut b = PlanBuilder::from_plan(contract::compile(ARCHIVE).unwrap());
    let mut asm = Asm::new();
    let send = asm.label();
    let id = b.str("a");
    asm.str(id)
        .jump(send)
        .str(id)
        .op(Opcode::SendKey, &[Arg::Idx(0)])
        .place(send)
        .send(MutationsId(0), b.str("archive"), 1);
    let code = b.code(asm);
    assert!(matches!(
        b.plan().check_code(code),
        Err(CodeError::BadJump { .. })
    ));
}

const INFERRED: &str = r#"component App:
  mutation archived as shape number parallel on failed(e, id):
    busy = id == "a"
  action remove(id):
    send archived = archive(id) key=id
  resource badge = load(pending(archived, "a")) as shape number
  state busy = false
  action report(status):
    busy = status
  view:
    column:
      for id in ["a", "b"] key=id:
        button "Check" press=report(pending(archived, id))
        button "Archive" press=remove(id)
        Badge(active=pending(archived, id))

component Badge(active: bool):
  state initial = active
  view:
    text `${initial}`
"#;

#[test]
fn handler_arguments_resources_and_child_state_see_the_inferred_send_key() {
    let plan = contract::compile(INFERRED).unwrap();
    assert_eq!(plan.type_(plan.send_keys[0].ty).kind, TypeKind::String);
    for (site, key) in [
        ("load(", "\"a\""),
        ("report(", "id"),
        ("Badge(active=", "id"),
    ] {
        let invalid = INFERRED.replace(
            &format!("{site}pending(archived, {key})"),
            &format!("{site}pending(archived, 1)"),
        );
        assert_eq!(refused(&invalid).id, "type-send-key", "{site}");
    }
}

#[test]
fn lean_refuses_a_keyed_pending_read_even_when_only_emitting_child_arguments() {
    let e = contract::lean::shared_expressions(INFERRED, None).unwrap_err();
    assert_eq!(e.id, "lean-unexpanded");
    assert!(e.message.contains("pending"), "{e}");
}

#[test]
fn each_child_keeps_its_own_send_key_and_failure_handler() {
    let src = r#"component App:
  view:
    column:
      Row(title="Hello")
      Row(title="World")

component Row(title: string):
  state error = ""
  mutation archived as shape number parallel on failed(e, id):
    error = title + id + e.message
  action remove:
    let k = title + "!"
    send archived = archive() key=k
  view:
    column:
      button "Send" press=remove
      text `${pending(archived, title + "!")}${error}`
"#;
    let plan = Plan::decode(&contract::compile(src).unwrap().encode()).unwrap();
    assert_eq!(plan.send_keys.len(), 2);
    let mut unsorted = plan.clone();
    unsorted.send_keys.reverse();
    assert!(Plan::decode(&unsorted.encode()).is_err());
    let errors =
        contract::check_plan_target(&plan, "web", None, "app.contract".as_ref()).unwrap_err();
    let refusal = errors.iter().find(|e| e.id == "send-key-target").unwrap();
    assert!(refusal.message.contains("`archived`"), "{refusal}");
    for row in &plan.send_keys {
        let action = plan.action(plan.failure_action(row.mutation.0 as usize).unwrap());
        assert_eq!(action.params.len, 2);
        assert_eq!(plan.param(action.params.iter().last().unwrap()).ty, row.ty);
    }
}

#[test]
fn branches_disclose_their_keys_before_the_handler_types_the_subject() {
    let send = "send archived = archive(id) key=id";
    let matched = INFERRED
        .replace("remove(id):", "remove(choice):")
        .replace("press=remove(id)", "press=remove(some(id))")
        .replace(send, &format!("match choice:\n      case some(id):\n        {send}\n      case none:\n        refresh badge"));
    for source in [
        INFERRED.replace(send, &format!("if id == \"a\":\n      {send}")),
        matched.replace(send, &format!("if id == \"a\":\n          {send}")),
        matched,
    ] {
        let plan = contract::compile(&source).unwrap();
        assert_eq!(plan.type_(plan.send_keys[0].ty).kind, TypeKind::String);
        let wrong = source.replace(
            "load(pending(archived, \"a\"))",
            "load(pending(archived, 1))",
        );
        assert_eq!(refused(&wrong).id, "type-send-key");
    }
}

#[test]
fn pending_exempts_only_the_mutation_from_snapshot_reads() {
    let src = r#"component App:
  mutation archived as shape number parallel
  state selected = ""
  state busy = false
  action remove(id: string):
    send archived = archive(id) key=id
    selected = id
    busy = pending(archived, selected)
  view:
    button "Archive" press=remove("a")
"#;
    let e = refused(src);
    assert_eq!(e.id, "analyze-read-after-assign");
    assert!(e.message.contains("selected"), "{e}");
    contract::compile(&src.replace("archived, selected", "archived, id")).unwrap();
}

#[test]
fn lean_refuses_a_keyed_send_without_a_status_read() {
    let src = r#"component App:
  mutation archived as shape number parallel
  action remove(id: string):
    send archived = archive(id) key=id
  view:
    button "Archive" press=remove("a")
"#;
    for emit in [contract::lean::lean, contract::lean::lean_plain] {
        let e = emit(src, "archive").unwrap_err();
        assert_eq!(e.id, "lean-unexpanded");
        assert!(e.message.contains("keyed sends"), "{e}");
    }
}

#[test]
fn an_untyped_key_parameter_needs_a_type_or_a_caller() {
    let src = r#"component App:
  mutation archived as shape number parallel on failed(e, id):
    busy = true
  state busy = false
  action remove(id):
    send archived = archive() key=id
  view:
    text `${busy}`
"#;
    let e = refused(src);
    assert_eq!(e.id, "type-cannot-infer", "{e}");
    assert_eq!(e.span.line, 6, "{e}");
    assert!(e.message.contains("id"), "{e}");
    contract::compile(&src.replace("remove(id)", "remove(id: string)")).unwrap();
}
