use super::{can_unify, Ty};

#[test]
fn compatibility_preserves_unknowns_nested_types_and_action_wildcards() {
    let atoms = vec![
        Ty::Number,
        Ty::String,
        Ty::Bool,
        Ty::Unit,
        Ty::Unknown,
        Ty::Record("A".into()),
        Ty::Record("B".into()),
        Ty::Action(vec![]),
    ];
    let mut types = atoms.clone();
    for t in &atoms {
        types.push(Ty::Option(Box::new(t.clone())));
        types.push(Ty::List(Box::new(t.clone())));
        types.push(Ty::Action(vec![t.clone()]));
        types.push(Ty::Option(Box::new(Ty::List(Box::new(t.clone())))));
        for u in &atoms {
            types.push(Ty::Action(vec![t.clone(), u.clone()]));
        }
    }
    for a in &types {
        for b in &types {
            assert_eq!(can_unify(a, b), a.unify(b).is_some(), "{a:?} / {b:?}");
        }
    }
}
