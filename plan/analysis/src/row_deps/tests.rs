use super::{row_dependencies, Input, RowDependencies};
use exact_plan::{
    asm::Asm, builder::PlanBuilder, ArmsId, BindingKind, BindingsRow, Code, NodesId, Opcode,
    RegionKind, RegionsId, TypeKind, Value,
};

fn each(
    plan: &mut PlanBuilder,
    parent: Option<NodesId>,
    arm: Option<ArmsId>,
    order: u32,
) -> (RegionsId, ArmsId) {
    let subject = plan.constant(&Value::list(vec![Value::Number(1.)]));
    let mut key = Asm::new();
    key.load_item(0);
    let key = plan.code(key);
    let (region, arms) = plan.region(RegionKind::Each, parent, arm, order, subject, key, 1);
    (region, arms[0])
}

fn bind(plan: &mut PlanBuilder, arm: ArmsId, expr: Code) {
    let binding = BindingsRow {
        kind: BindingKind::Style,
        id: 0,
        written: true,
        expr,
    };
    plan.node(0, None, Some(arm), 1, &[binding], &[], None);
}

#[test]
fn executable_reads_follow_the_owning_row_from_each_caller() {
    let mut plan = PlanBuilder::new(0, 0);
    let ty = plan.primitive(TypeKind::Number);
    let init = plan.constant(&Value::Number(1.));
    let slot = plan.slot("gap", ty, init);
    let settled = plan.derive("base", ty, init);
    let (outer, owner) = each(&mut plan, None, None, 0);
    let node = plan.node(0, None, Some(owner), 0, &[], &[], None);
    let (inner, caller) = each(&mut plan, Some(node), Some(owner), 0);
    let (middle, forwarder) = each(&mut plan, Some(node), Some(owner), 1);
    let (leaf, child) = each(&mut plan, None, Some(forwarder), 0);
    let (sibling, other) = each(&mut plan, Some(node), Some(owner), 2);

    let mut sum = Asm::new();
    sum.load_item(0)
        .load_slot(slot)
        .simple(Opcode::Add)
        .load_derive(settled)
        .simple(Opcode::Add);
    let body = plan.code(sum);
    let value = plan.derive("sum", ty, body);
    plan.set_derive_unsettled(value, Some(owner));
    let mut read = Asm::new();
    read.load_derive(value);
    let direct = plan.code(read);
    bind(&mut plan, caller, direct);

    let alias = plan.derive("alias", ty, direct);
    plan.set_derive_unsettled(alias, Some(forwarder));
    let mut add = Asm::new();
    add.load_derive(alias).load_item(0).simple(Opcode::Add);
    let indirect = plan.code(add);
    bind(&mut plan, child, indirect);
    let item = plan.plan().region(sibling).key;
    bind(&mut plan, other, item);

    let plan = plan.finish().unwrap();
    for (region, mask) in [(outer, 0), (inner, 1), (middle, 1), (leaf, 2)] {
        let deps = row_dependencies(&plan, region);
        assert_eq!(deps.inputs, [Input::Slot(0), Input::Derive(0)]);
        assert_eq!(deps.outer_frames, mask, "{region:?}");
        assert!(!deps.opaque);
    }
    assert_eq!(row_dependencies(&plan, sibling), RowDependencies::default());
}

#[test]
fn nested_keys_and_conditions_count_their_own_frames() {
    let mut plan = PlanBuilder::new(0, 0);
    let value = plan.constant(&Value::some(Value::Number(1.)));
    let unit = plan.constant(&Value::Unit);
    let (outer, arms) = plan.region(RegionKind::Match, None, None, 0, value, unit, 2);
    let (group, owner) = each(&mut plan, None, Some(arms[0]), 0);
    let (inner, arm) = each(&mut plan, None, Some(owner), 0);

    let subject = plan.plan().region(inner).subject;
    let mut index = Asm::new();
    index.load_index(2);
    let key = plan.code(index);
    plan.region(RegionKind::Each, None, Some(arm), 0, subject, key, 1);
    let test = plan.constant(&Value::Bool(true));
    let (_, branches) = plan.region(RegionKind::When, None, Some(arm), 1, test, unit, 2);
    let mut bound = Asm::new();
    bound.load_bound(3);
    let expr = plan.code(bound);
    bind(&mut plan, branches[0], expr);

    let plan = plan.finish().unwrap();
    assert_eq!(row_dependencies(&plan, inner).outer_frames, 0b11);
    assert_eq!(row_dependencies(&plan, group).outer_frames, 1);
    assert_eq!(row_dependencies(&plan, outer), RowDependencies::default());
}

#[test]
fn only_distant_outer_reads_share_the_last_bit() {
    let mut plan = PlanBuilder::new(0, 0);
    let mut arm = None;
    let mut rows = Vec::new();
    for _ in 0..=65 {
        let (region, child) = each(&mut plan, None, arm, 0);
        rows.push(region);
        arm = Some(child);
    }
    let mut read = Asm::new();
    read.load_item(65);
    let expr = plan.code(read);
    bind(&mut plan, arm.unwrap(), expr);

    let plan = plan.finish().unwrap();
    for (i, mask) in [(0, 0), (1, 1), (63, 1 << 62), (64, 1 << 63), (65, 1 << 63)] {
        assert_eq!(
            row_dependencies(&plan, rows[i]).outer_frames,
            mask,
            "row {i}"
        );
    }
}

#[test]
fn surface_arguments_read_only_available_frames() {
    let mut plan = PlanBuilder::new(0, 0);
    let (_, parent) = each(&mut plan, None, None, 0);
    let (inner, child) = each(&mut plan, None, Some(parent), 0);
    let (top, other) = each(&mut plan, None, None, 1);
    let mut read = Asm::new();
    read.load_item(1);
    let expr = plan.code(read);
    let surface = plan.surface("plot", &[("offset", expr)]);
    for arm in [child, other] {
        plan.node(0, None, Some(arm), 0, &[], &[], Some(surface));
    }

    let plan = plan.finish().unwrap();
    let deps = row_dependencies(&plan, inner);
    assert_eq!(deps.outer_frames, 1);
    assert!(!deps.opaque);
    assert!(row_dependencies(&plan, top).opaque);
}

#[test]
fn a_seen_derive_is_still_out_of_scope_in_a_sibling() {
    let mut plan = PlanBuilder::new(0, 0);
    let (outer, parent) = each(&mut plan, None, None, 0);
    let (left, owner) = each(&mut plan, None, Some(parent), 0);
    let (_, sibling) = each(&mut plan, None, Some(parent), 1);
    let ty = plan.primitive(TypeKind::Number);
    let item = plan.plan().region(left).key;
    let local = plan.derive("local", ty, item);
    plan.set_derive_unsettled(local, Some(owner));
    let mut read = Asm::new();
    read.load_derive(local);
    let expr = plan.code(read);
    bind(&mut plan, owner, expr);
    bind(&mut plan, sibling, expr);

    let plan = plan.finish().unwrap();
    assert_eq!(row_dependencies(&plan, left), RowDependencies::default());
    assert!(row_dependencies(&plan, outer).opaque);
}

#[test]
fn page_status_reads_make_the_row_opaque() {
    use exact_plan::asm::Arg;

    let mut plan = PlanBuilder::new(0, 0);
    let cursor = plan.primitive(TypeKind::String);
    let page = plan.option(cursor);
    let pages = plan.list_with_maximum(page, core::num::NonZeroU32::new(2));
    let mut param = Asm::new();
    param.load_param(0);
    let param = plan.code(param);
    let feed = plan.resource("feed", "read", &[param], pages, None);
    let key = plan.constant(&Value::list(vec![]));
    plan.resource_pages(feed, cursor, key, param, 2);

    let mut rows = Vec::new();
    for op in [
        Opcode::HasMoreResource,
        Opcode::CappedResource,
        Opcode::PendingMoreResource,
        Opcode::FailedMoreResource,
        Opcode::FailureMoreResource,
    ] {
        let (row, arm) = each(&mut plan, None, None, rows.len() as u32);
        let mut read = Asm::new();
        read.op(op, &[Arg::Idx(feed.0)]);
        let expr = plan.code(read);
        bind(&mut plan, arm, expr);
        rows.push((row, op));
    }

    let plan = plan.finish().unwrap();
    for (row, op) in rows {
        assert!(row_dependencies(&plan, row).opaque, "{op:?}");
    }
}
