use crate::*;
#[path = "cases.rs"]
mod shared;

#[test]
fn persisted_records_read_by_name_in_json_and_windows() {
    for case in shared::cases() {
        let (plan, ty) = shared::plan(&case["type"]);
        let text = shared::saved(&case);
        let result = restore(&plan, ty, text.as_bytes());
        let expected = case
            .get("expected_value")
            .or_else(|| case.get("expected").filter(|v| !v.is_null()));
        let expected = expected.map(|v| decode(&plan, ty, v.to_string().as_bytes()).unwrap());
        assert_eq!(result, expected, "{}", case["name"]);
        let shape = persist::Shape::parse(case["shape"].as_str().unwrap());
        let value = binary_value(shape.as_ref(), &case["value"]);
        let mut bytes = format!("{}\n", case["shape"].as_str().unwrap()).into_bytes();
        let mut writer = exact_plan::bytes::Writer::default();
        value.encode(&mut writer);
        if case.get("extra").is_some() {
            Value::Number(99.0).encode(&mut writer);
        }
        bytes.extend(writer.into_vec());
        assert_eq!(
            restore_windows(&plan, ty, &bytes),
            expected,
            "Windows {}",
            case["name"]
        );
    }
}

#[test]
fn seeded_positional_and_missing_default_reads_are_caught() {
    let cases = shared::cases();
    let reorder = &cases[1];
    let (plan, ty) = shared::plan(&reorder["type"]);
    let by_position = decode(&plan, ty, reorder["value"].to_string().as_bytes());
    let expected = decode(&plan, ty, reorder["expected"].to_string().as_bytes());
    assert_ne!(
        by_position, expected,
        "position seed escapes the reorder case"
    );
    let required = &cases[4];
    let (plan, ty) = shared::plan(&required["type"]);
    let accepted_missing = Value::record(vec![Value::Number(7.0), Value::Number(0.0)]);
    let text = serde_json::json!([required["shape"], required["value"]]).to_string();
    assert_ne!(restore(&plan, ty, text.as_bytes()), Some(accepted_missing));
}

#[test]
fn publication_requires_both_directions() {
    for (name, old, new, allowed) in shared::publications() {
        let (old, _) = shared::plan(&old);
        let (mut new, _) = shared::plan(&new);
        let result = check_persisted_pair(&old, &new);
        assert_eq!(result.is_ok(), allowed, "{name}: {result:?}");
        if let Err(error) = result {
            assert!(
                error.contains("cart")
                    && error.contains("default")
                    && error.contains("keep the old field")
                    && error.contains("new state name"),
                "{error}"
            );
        }
        new.slots[0].persist = false;
        assert!(check_persisted_pair(&old, &new).is_ok(), "unshared {name}");
    }
}

#[test]
fn an_older_release_constrains_a_state_that_lost_a_default() {
    let plan = |fields| shared::plan(&serde_json::json!({ "record": fields })).0;
    let first = plan(serde_json::json!([["id", "n"]]));
    let newest = plan(serde_json::json!([["id", "n"], ["rating", "n", 4]]));
    let candidate = plan(serde_json::json!([["id", "n"], ["rating", "n"]]));
    check_persisted_change(&newest, &candidate, None).unwrap();
    assert!(check_persisted_change(&first, &candidate, Some(&newest)).is_err());
    check_persisted_change(&first, &candidate, Some(&candidate)).unwrap();
}

fn binary_value(shape: Option<&persist::Shape>, json: &serde_json::Value) -> Value {
    use persist::Shape;
    use serde_json::Value as Json;
    match (shape, json) {
        (Some(Shape::Option(_)), Json::Null) => Value::Option(None),
        (Some(Shape::Option(elem)), v) => Value::some(binary_value(Some(elem), v)),
        (Some(Shape::List(elem)), Json::Array(values)) => {
            Value::list(values.iter().map(|v| binary_value(Some(elem), v)).collect())
        }
        (Some(Shape::Record(fields)), Json::Array(values)) => Value::record(
            values
                .iter()
                .enumerate()
                .map(|(i, v)| binary_value(fields.get(i).map(|(_, ty)| ty), v))
                .collect(),
        ),
        (_, Json::Number(n)) => Value::Number(n.as_f64().unwrap()),
        (_, Json::Bool(b)) => Value::Bool(*b),
        (Some(Shape::Scalar(b'n')), Json::String(s)) if s == "NaN" => Value::Number(f64::NAN),
        (_, Json::String(s)) => Value::str(s),
        (_, Json::Null) => Value::Option(None),
        (_, Json::Array(values)) => {
            Value::record(values.iter().map(|v| binary_value(None, v)).collect())
        }
        _ => panic!("unsupported test value"),
    }
}

#[test]
fn malformed_container_types_are_refused_without_panicking() {
    for spec in [
        serde_json::json!({"list":"n"}),
        serde_json::json!({"option":"n"}),
    ] {
        let (mut reader, ty) = shared::plan(&spec);
        let writer = reader.clone();
        reader.types[ty.0 as usize].elem = None;
        assert!(check_persisted_pair(&reader, &writer).is_err());
        assert!(check_persisted_pair(&writer, &reader).is_err());
    }
}

#[test]
fn widget_snapshots_require_the_saved_shape() {
    let (mut plan, _) =
        shared::plan(&serde_json::json!({"record":[["id","n"],["note",{"option":"s"}]]}));
    let mut builder = exact_plan::builder::PlanBuilder::from_plan(plan);
    let name = builder.str("snapshot_props");
    plan = builder.finish().unwrap();
    plan.slots[0].name = name;
    assert!(restore_snapshot(&plan, br#"["{id:n,note:?s,}",[7,null]]"#).is_ok());
    assert!(restore_snapshot(&plan, br#"["{id:n,}",[7]]"#).is_err());
}

#[test]
fn kept_answers_require_readability_in_both_directions() {
    fn kept(spec: serde_json::Value) -> Plan {
        let (mut plan, ty) = shared::plan(&spec);
        plan.slots[0].persist = false;
        plan.mutations.push(exact_plan::MutationsRow {
            name: plan.slots[0].name,
            slot: exact_plan::SlotsId(0),
            ty,
            refreshes: exact_plan::MutationRefreshesRange { start: 0, len: 0 },
            then: None,
            mode: exact_plan::MutationMode::Newest,
        });
        plan.kept_mutations.push(exact_plan::KeptMutationsRow {
            mutation: exact_plan::MutationsId(0),
            keep_ms: 300_000.,
            operation: exact_plan::SlotsId(0),
            owner: exact_plan::Code { offset: 0, len: 0 },
            closes: None,
            within_ms: 0.,
        });
        plan
    }
    let short = kept(serde_json::json!({"record":[["id","s"]]}));
    let required = kept(serde_json::json!({"record":[["id","s"],["amount","n"]]}));
    let default = kept(serde_json::json!({"record":[["id","s"],["amount","n",0]]}));
    for (a, b) in [(&short, &required), (&required, &short)] {
        let error = check_persisted_pair(a, b).unwrap_err();
        assert!(error.contains("operation(cart).amount"), "{error}");
    }
    for (a, b) in [(&short, &default), (&default, &short)] {
        check_persisted_pair(a, b).unwrap();
    }
}
