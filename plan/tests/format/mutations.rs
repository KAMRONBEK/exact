use super::*;
use exact_plan::{ArgsRange, ComponentUsesRow, DerivesRange};

#[test]
fn mutations_require_status_slots_for_repeated_owners_and_an_option_of_their_result_type() {
    let mut b = PlanBuilder::new(0xdead_beef, 0x1234);
    let number = b.primitive(TypeKind::Number);
    let string = b.primitive(TypeKind::String);
    let optional_number = b.option(number);
    let none = b.constant(&Value::NONE);
    let slot = b.slot("result", optional_number, none);
    let unit = b.constant(&Value::Unit);
    let (_, each) = b.region(RegionKind::Each, None, None, 0, unit, unit, 1);
    let (_, optional) = b.region(RegionKind::Match, None, None, 0, unit, unit, 2);
    let (_, condition) = b.region(RegionKind::When, None, None, 0, unit, unit, 2);
    let (inner, nested) = b.region(RegionKind::When, None, Some(condition[0]), 0, unit, unit, 2);
    let (_, body) = b.region(RegionKind::When, None, None, 0, unit, unit, 2);
    let (_, fill) = b.region(RegionKind::When, None, None, 0, unit, unit, 2);
    let def = b.component_def("Editor", body[0], DerivesRange { start: 0, len: 0 });
    let caller = b.component_use(
        ComponentUsesRow {
            def,
            parent: None,
            arm: Some(each[0]),
            order: 0,
            args: ArgsRange { start: 0, len: 0 },
        },
        &[],
    );
    b.component_use_frame(caller, &[], Some(fill[0]));
    b.mutation("save", slot, number);
    let valid = b.finish().unwrap();

    let assert_refused = |plan: Plan, error: PlanError| {
        assert_eq!(plan.validate(), Err(error.clone()));
        assert_eq!(
            PlanBuilder::from_plan(plan.clone()).finish(),
            Err(error.clone()),
            "the builder gate must enforce the semantic relation"
        );
        assert_eq!(
            Plan::decode(&plan.encode()),
            Err(error),
            "the decoder gate must enforce the semantic relation"
        );
    };

    let mut wrong_inner = valid.clone();
    wrong_inner.mutations[0].ty = string;
    assert_refused(
        wrong_inner,
        PlanError::MutationSlotType {
            mutation: 0,
            slot: 0,
        },
    );

    let mut non_option = valid.clone();
    non_option.slots[0].ty = number;
    assert_refused(
        non_option,
        PlanError::MutationSlotType {
            mutation: 0,
            slot: 0,
        },
    );

    let mut plan = valid;
    plan.slots[0].owner = Some(nested[0]);
    assert_eq!(Plan::decode(&plan.encode()).unwrap(), plan);
    let owned = PlanError::MutationSlotOwned {
        mutation: 0,
        slot: 0,
    };
    plan.regions[inner.0 as usize].arm = Some(optional[0]);
    assert_eq!(Plan::decode(&plan.encode()).unwrap(), plan);
    for owner in [each[0], nested[0], body[0], fill[0]] {
        plan.regions[inner.0 as usize].arm = Some(owner);
        assert_refused(plan.clone(), owned.clone());
        plan.slots[0].owner = Some(owner);
        assert_refused(plan.clone(), owned.clone());
        plan.slots[0].owner = Some(nested[0]);
    }
}
