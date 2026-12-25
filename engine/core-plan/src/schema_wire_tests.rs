//! The schema's names, and where the wire and the native readers take them.
use super::*;

#[test]
fn schema_mismatch_and_out_of_catalog_ordinals_are_named() {
    let mut p = hello();
    p.nodes.to_mut()[0].node_type = 255;
    p.bindings.to_mut()[0].id = u16::MAX;
    let gaps = admit(&p).unwrap().missing;
    assert_eq!(gaps.get("node.unknown-255"), Some(&1));
    assert_eq!(gaps.get("prop.unknown-65535"), Some(&1));
    p.kernel_schema_digest ^= 1;
    assert!(admit(&p).unwrap_err().contains("kernel schema digest"));
}

#[test]
fn shared_text_uses_one_wire_constant() {
    let mut plan = hello();
    let text = "a".repeat(32 * 1024);
    let binding = plan.bindings.get(0).unwrap();
    let code = plan.code(binding.expr);
    let string = u32::from_le_bytes(code[1..5].try_into().unwrap()) as usize;
    plan.strings.set(string, text.clone());
    let node = plan.nodes.get(0).unwrap();
    for n in [8, 128] {
        let mut candidate = plan.clone();
        let nodes = candidate.nodes.to_mut();
        nodes.resize(n, node);
        for (order, node) in nodes.iter_mut().enumerate() {
            node.order = order as u32;
        }
        let candidate = Plan::decode(&candidate.encode()).unwrap();
        let start = std::time::Instant::now();
        let bytes = translate(&candidate, Constraints::new(640, 640), DYNAMIC).unwrap();
        let pool = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
        assert_eq!(pool, text.len() + 5, "one constant for {n} references");
        assert_eq!(
            u32::from_le_bytes(bytes[16..20].try_into().unwrap()),
            10 * n as u32
        );
        println!(
            "{n} text references, {pool} pool bytes, {n} constant loads, {:?}",
            start.elapsed()
        );
    }
}

#[test]
fn decimal_percent_parses_exact_basis_points_and_admits() {
    let source = "component App\n  view\n    view width=\"0.29%\"\n";
    let inspect = |source: &str| {
        let plan = contract::compile(source).unwrap();
        admit(&Plan::decode(&plan.encode()).unwrap())
            .unwrap()
            .missing
    };
    for value in ["0.29%", ".2900%", "29e-2%", "21474836.47%"] {
        let missing = inspect(&source.replace("0.29%", value));
        assert!(missing.is_empty(), "{value}: {missing:?}");
    }
    for value in ["0.291%", "21474836.48%"] {
        assert!(
            inspect(&source.replace("0.29%", value)).contains_key("value.style.width"),
            "{value}"
        );
    }
}

#[test]
fn each_schema_property_reaches_its_wire_disposition() {
    use exact_core::scene_delta::columns::Kind;
    let mut plain = hello();
    // Native admission checks both the command word and its target.
    let mut command =
        contract::compile("component App:\n  view:\n    text \"close\" id=\"close\"").unwrap();
    let check = |plan: &Plan, id, name: &str, lookup: fn(&str) -> Option<Lower>| {
        let key = format!("prop.{name}");
        let report = inspect(plan, lookup, &mut code::Scan::default(), DYNAMIC).unwrap();
        assert_eq!(plan.bindings.get(0).unwrap().id, id);
        report.used.get(&key) == Some(&1)
            && report.missing.contains_key(&key)
                == (matches!(name, "navigationDetent" | "navigationGrabber")
                    || support::lookup(&key).is_none() && support::carried(id).is_none())
    };
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../../../kernel/tables/schema.json")).unwrap();
    let (mut carried, mut refused) = (0, vec![]);
    let props = schema["props"].as_array().unwrap();
    for row in props {
        let id = u16::try_from(row["id"].as_u64().unwrap()).unwrap();
        let name = row["name"].as_str().unwrap();
        let p = match name {
            "command" | "commandfor" => &mut command,
            _ => &mut plain,
        };
        p.bindings.to_mut()[0].id = id;
        let wire = Plan::decode(&p.encode()).unwrap();
        assert!(check(&wire, id, name, support::lookup), "{name}");
        // A carried property is a column of its own ordinal and of the schema's kind.
        match crate::rule_of(&wire.bindings.get(0).unwrap(), Some(&crate::COLUMNS)) {
            Some(Lower::Column(column, kind)) => {
                let named = match kind {
                    Kind::Str => "str",
                    Kind::Bool => "bool",
                    Kind::Int => "int",
                    Kind::Float => "float",
                };
                let expected = (id, row["kind"].as_str().unwrap());
                assert_eq!((column, named), expected, "{name}");
                assert_eq!(crate::carried_kind(id), Some(kind), "{name}");
                carried += 1;
            }
            Some(_) => assert_eq!(crate::carried_kind(id), None, "{name}"),
            None => refused.push(name),
        }
        if name == "accessibilityRole" {
            let omit_role =
                |key: &str| support::lookup(key).filter(|_| key != "prop.accessibilityRole");
            assert!(!check(&wire, id, name, omit_role));
        }
    }
    // Every refused property is named with its reason in the awaited record, by its own
    // row or in a row for its group; a property that joins the schema is carried unless a
    // row of the admission table refuses it.
    let awaited = include_str!("../tests/awaited.tsv");
    for name in &refused {
        let (key, word) = (format!("prop.{name}\t"), format!("`{name}`"));
        let stated = (awaited.lines().filter(|l| l.starts_with("prop.")))
            .any(|l| l.starts_with(&key) || l.contains(&word));
        assert!(stated, "{name} is refused for no stated reason");
    }
    assert_eq!(
        carried + refused.len() + 16,
        props.len() - usize::from(catalog::IMAGE_NODES)
    );
}

#[test]
fn catalog_roles_match_scene_role_ordinals() {
    let mut covered = std::collections::BTreeSet::new();
    for &(token, ordinal) in catalog::ROLES {
        let scene_role = exact_scene::Role::of(ordinal).unwrap_or_else(|| {
            panic!("core-plan role {token:?} ordinal {ordinal} missing in exact_scene::Role")
        });
        let expected = exact_scene::Role::named(token)
            .or_else(|| {
                exact_scene::ROLE_ALIASES
                    .iter()
                    .find(|(alias, _)| alias.eq_ignore_ascii_case(token))
                    .map(|(_, role)| *role)
            })
            .unwrap_or_else(|| panic!("core-plan role {token:?} is unknown to exact_scene::Role"));
        assert_eq!(
            scene_role, expected,
            "role {token:?}: core-plan ordinal {ordinal} decoded as {scene_role:?}, expected {expected:?} ({})",
            expected as u32
        );
        covered.insert(ordinal);
    }
    let mut expected_count = 0u32;
    while let Some(role) = exact_scene::Role::of(expected_count) {
        assert!(
            covered.contains(&expected_count),
            "exact_scene::Role::{role:?} (ordinal {expected_count}) missing from core-plan ROLES"
        );
        expected_count += 1;
    }
    assert_eq!(
        catalog::ROLES
            .iter()
            .find(|(n, _)| *n == "table")
            .map(|(_, i)| *i),
        Some(exact_scene::Role::Table as u32)
    );
    assert_eq!(
        catalog::ROLES
            .iter()
            .find(|(n, _)| *n == "tablist")
            .map(|(_, i)| *i),
        Some(exact_scene::Role::Tablist as u32)
    );
    assert_eq!(
        catalog::ROLES
            .iter()
            .find(|(n, _)| *n == "tabpanel")
            .map(|(_, i)| *i),
        Some(exact_scene::Role::Tabpanel as u32)
    );
    for token in ["image", "img"] {
        assert!(catalog::ROLES.contains(&(token, exact_scene::Role::Image as u32)));
    }
}

#[test]
fn shape_metrics_follow_the_vector_catalogue_in_app_products() {
    let enabled = cfg!(any(not(exact_core_product), exact_vectors));
    for name in ["r", "stroke_width", "stroke_opacity"] {
        assert!(crate::paint_field::field::<false>(name).is_none(), "{name}");
        assert_eq!(paint::field(name).is_some(), enabled, "{name}");
        assert_eq!(support::lookup(&format!("style.{name}")).is_some(), enabled);
    }
}

#[test]
fn spellcheck_selects_the_native_field_reader() {
    let readers = |attr| {
        let plan = contract::compile(&format!(
            "component App:\n  state draft = \"\"\n  view:\n    input bind=draft aria-label=\"Draft\" {attr}\n"
        ))
        .unwrap();
        native_tables::selection_for_native(&plan, false)
    };
    let default = readers("");
    let field = readers(r#"autocorrect="off""#);
    assert_ne!(default, field);
    assert_eq!(readers("spellcheck=false"), field);
    assert_eq!(readers(r#"spellcheck="true""#), field);
}
