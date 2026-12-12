//! Bake-time authority for phone-owned watch replicas.
use crate::manifest::WatchSync;
use exact_plan::{Opcode, Operand, Plan, TypesId};

fn shape(plan: &Plan, ty: TypesId) -> String {
    let row = plan.type_(ty);
    let mut fields: Vec<_> = (row.fields.iter())
        .map(|f| {
            let f = plan.field(f);
            (plan.str(f.name), shape(plan, f.ty))
        })
        .collect();
    if row.kind == exact_plan::TypeKind::String {
        fields.sort_unstable();
    }
    let elem = row.elem.map(|e| shape(plan, e)).unwrap_or_default();
    format!("{:?}:{fields:?}:{elem}", row.kind)
}

/// What an installed binary fixes about replication: the allowlist in its
/// Info.plist, and the type each selected state has in its embedded watch plan,
/// which refuses a snapshot whose value is of another type. Either changing
/// needs a new binary.
pub fn identity(sync: &WatchSync, phone: Option<&Plan>) -> Result<serde_json::Value, String> {
    let mut identity = sync.json();
    let mut types = serde_json::Map::new();
    for name in &sync.state {
        let slot = phone
            .and_then(|p| {
                p.slots
                    .iter()
                    .find(|s| s.persist == exact_plan::PersistScope::App && p.str(s.name) == name)
            })
            .ok_or_else(|| format!("watch.sync.state `{name}` must be a root persist state"))?;
        types.insert(name.clone(), shape(phone.unwrap(), slot.ty).into());
    }
    // An app with no selected state keeps the identity it had.
    if !types.is_empty() {
        identity["types"] = types.into();
    }
    Ok(identity)
}

/// Both plans must agree on selected root slots; no watch action may assign one.
pub fn plans(sync: &WatchSync, phone: &Plan, watch: &Plan) -> Result<(), String> {
    let mut slots = Vec::new();
    for name in &sync.state {
        let find = |p: &Plan| {
            p.slots
                .iter()
                .position(|s| s.persist == exact_plan::PersistScope::App && p.str(s.name) == name)
        };
        let (Some(p), Some(w)) = (find(phone), find(watch)) else {
            return Err(format!(
                "watch.sync.state `{name}` must be a root persist state in both entries"
            ));
        };
        if shape(phone, phone.slots[p].ty) != shape(watch, watch.slots[w].ty) {
            return Err(format!(
                "watch.sync.state `{name}` must have the same type in both entries"
            ));
        }
        slots.push(w);
    }
    for action in watch.actions.iter() {
        for w in action.writes.iter() {
            let v = watch.write(w).slot.0 as usize;
            if slots.contains(&v) {
                return Err(format!(
                    "watch.sync.state `{}` is phone-owned; remove the watch assignment or forget",
                    watch.str(watch.slots[v].name)
                ));
            }
        }
        let code = watch.code(action.body);
        let mut r = exact_plan::bytes::Reader::new(watch.read_code(code).0);
        while !r.is_empty() {
            let op = Opcode::from_wire(r.u8().map_err(|_| "invalid watch action")?)
                .ok_or("invalid watch action")?;
            for operand in op.operands() {
                match operand {
                    Operand::U8 | Operand::Enum(_) => {
                        r.u8().map_err(|_| "invalid operand")?;
                    }
                    Operand::U16 => {
                        r.u16().map_err(|_| "invalid operand")?;
                    }
                    Operand::F64 => {
                        r.f64().map_err(|_| "invalid operand")?;
                    }
                    _ => {
                        let v = r.u32().map_err(|_| "invalid operand")? as usize;
                        if op == Opcode::StoreSlot && slots.contains(&v) {
                            return Err(format!(
                                "watch.sync.state `{}` is phone-owned; remove the watch assignment",
                                watch.str(watch.slots[v].name)
                            ));
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

/// Presence policies, including optional ones, are never export authority.
pub fn grants(sync: &WatchSync, grants: &str) -> Result<(), String> {
    let set = exact_runner::grants::parse(grants).map_err(|e| e.join("; "))?;
    for name in &sync.secrets {
        if !set.secrets().any(|n| n == name) || set.presence().any(|(n, _)| n == name) {
            return Err(format!("watch.sync.secrets `{name}` requires an ordinary secret.keep grant without a presence policy"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn plan(state: &str, action: &str) -> Plan {
        crate::compile(&format!(
            "component A\n  state liked = {state} persist\n{action}  view\n    text \"hello\"\n"
        ))
        .unwrap()
    }
    #[test]
    fn only_matching_phone_owned_persist_slots() {
        let sync = WatchSync {
            state: vec!["liked".into()],
            secrets: vec![],
        };
        let phone = plan("false", "");
        assert!(plans(&sync, &phone, &phone).is_ok());
        assert!(plans(&sync, &phone, &plan("0", "")).is_err());
        assert!(plans(
            &sync,
            &phone,
            &plan("false", "  action toggle\n    liked = !liked\n")
        )
        .is_err());
        assert!(plans(
            &sync,
            &phone,
            &plan("false", "  action reset\n    forget liked\n")
        )
        .is_err());
        let missing = crate::compile("component A\n  view\n    text \"hi\"\n").unwrap();
        assert!(plans(&sync, &phone, &missing).is_err());
    }
    #[test]
    fn ordinary_grants_only() {
        let sync = WatchSync {
            state: vec![],
            secrets: vec!["seed".into()],
        };
        assert!(grants(&sync, "secret.keep seed").is_ok());
        for line in [
            "",
            "secret.keep other",
            "secret.keep seed user-presence",
            "secret.keep seed user-presence optional",
        ] {
            assert!(grants(&sync, line).is_err(), "{line}");
        }
    }

    #[test]
    fn reordering_enum_members_keeps_watch_sync_plans_and_identity() {
        let sync = WatchSync {
            state: vec!["last".into()],
            secrets: vec![],
        };
        let with_enum = |members: &str| {
            crate::compile(&format!(
                "component A\n  state last: option<enum<{members}>> = none persist\n  view\n    text \"hello\"\n"
            ))
            .unwrap()
        };
        let neutral = with_enum(r#""unknown", "granted", "prompt", "denied""#);
        let original = with_enum(r#""granted", "prompt", "denied", "unknown""#);
        let widened = with_enum(r#""unknown", "granted", "prompt", "denied", "other""#);
        assert!(plans(&sync, &neutral, &original).is_ok());
        assert!(plans(&sync, &neutral, &widened).is_err());
        assert_eq!(
            identity(&sync, Some(&neutral)).unwrap(),
            identity(&sync, Some(&original)).unwrap()
        );
        assert_ne!(
            identity(&sync, Some(&neutral)).unwrap(),
            identity(&sync, Some(&widened)).unwrap()
        );

        // Enum members in watchSync identity sort lexicographically.
        let za = with_enum(r#""z", "a""#);
        let az = with_enum(r#""a", "z""#);
        let za_id = identity(&sync, Some(&za)).unwrap();
        assert_eq!(za_id, identity(&sync, Some(&az)).unwrap());
        let za_type = za_id["types"]["last"].as_str().unwrap();
        assert!(
            za_type.find("\"a\"").unwrap() < za_type.find("\"z\"").unwrap(),
            "watchSync identity should sort enum members: {za_type}"
        );

        // Record field order stays distinct while enum fields inside it sort.
        let with_record = |fields: &str| {
            let plan = crate::compile(&format!(
                "shape Pair\n{fields}component A\n  state p = Pair(a=\"x\", b=\"y\")\n  view\n    text p.a\n"
            ))
            .unwrap();
            let slot = plan.slots.iter().find(|s| plan.str(s.name) == "p").unwrap();
            shape(&plan, slot.ty)
        };
        let ab = with_record("  a: enum<\"y\", \"x\">\n  b: string\n");
        let ab_reordered_enum = with_record("  a: enum<\"x\", \"y\">\n  b: string\n");
        let ba = with_record("  b: string\n  a: enum<\"x\", \"y\">\n");
        assert_eq!(ab, ab_reordered_enum);
        assert_ne!(ab, ba);
    }
}
