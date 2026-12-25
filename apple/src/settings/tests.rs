use super::*;

struct Cleanup(CFString);

impl Drop for Cleanup {
    fn drop(&mut self) {
        // SAFETY: A null value removes this test's process-specific preference.
        unsafe {
            CFPreferencesSetAppValue(
                self.0.as_concrete_TypeRef(),
                std::ptr::null(),
                kCFPreferencesCurrentApplication,
            );
        }
    }
}

#[test]
fn a_kept_record_returns_only_under_the_same_fields() {
    let open = |fields: &str| {
        let mut plan = contract::compile(&format!(
            "type Game = {{ {fields} }}\ncomponent App\n  state last: option<Game> = none persist\n  view\n    text \"a\"\n"
        ))
        .unwrap();
        plan.app_id = format!("test.settings.record.{}", std::process::id());
        plan
    };
    let (plan, id) = (open("title: string, by: string"), SlotsId(0));
    let store = Preferences {
        bundle: plan.app_id.clone(),
    };
    let _key = Cleanup(store.key(&plan, id).unwrap());
    let game = Value::Record(vec![Value::str("t"), Value::str("b")].into());
    let value = Value::Option(Some(game.into()));
    store.save(&plan, id, &value);
    assert_eq!(store.load(&plan, id), Some(value));
    assert_eq!(store.load(&open("by: string, title: string"), id), None);
    // A component that edits the state through a binding reads the same record.
    let mut bound = contract::compile(
        "type Game = { title: string, by: string }\ncomponent App\n  state last: option<Game> = none persist\n  view\n    Edit(bind=last)\ncomponent Edit(shown: option<Game>, setShown: action(option<Game>)):\n  bind shown = setShown\n  view:\n    button \"Clear\" press=setShown(none)\n",
    )
    .unwrap();
    bound.app_id = plan.app_id.clone();
    assert_eq!(store.load(&bound, id), store.load(&plan, id));
    assert!(store.load(&bound, id).is_some());
}

#[test]
fn a_sheet_edits_the_preference_saved_by_the_original_root_control() {
    let store = Preferences {
        bundle: "app.example".into(),
    };
    let app = format!("test.settings.{}", std::process::id());
    let compile = |source| {
        let mut plan = contract::compile(source).unwrap();
        plan.app_id = app.clone();
        let slot = plan.slots.iter().position(|s| s.persist).unwrap();
        (plan, SlotsId(slot as u32))
    };
    let (old, root) = compile(include_str!(
        "../../../engine/core-plan/tests/fixtures/readings-root.contract"
    ));
    let (updated, bound) = compile(include_str!(
        "../../../engine/core-plan/tests/fixtures/readings.contract"
    ));
    let key = Cleanup(store.key(&old, root).unwrap());
    assert_eq!(
        store.key(&updated, bound).unwrap().to_string(),
        key.0.to_string()
    );
    store.save(&old, root, &Value::Bool(true));
    assert_eq!(store.load(&updated, bound), Some(Value::Bool(true)));
    store.save(&updated, bound, &Value::Bool(false));
    assert_eq!(store.load(&old, root), Some(Value::Bool(false)));
}

#[test]
fn settings_read_only_the_current_app_and_keep_the_last_bounded_value() {
    let mut plan = contract::compile(
        "component App\n  state items: string[2] = [] persist\n  view\n    text `${items.length}`\n",
    )
    .unwrap();
    let id = SlotsId(0);
    let store = Preferences {
        bundle: "app.example".into(),
    };
    plan.app_id = store.bundle.clone();
    assert_eq!(
        store.key(&plan, id).unwrap().to_string(),
        "exact.state.items"
    );
    plan.app_id.clear();
    assert!(store.key(&plan, id).is_none());
    plan.app_id = format!("test.settings.{}", std::process::id());
    let key = Cleanup(store.key(&plan, id).unwrap());
    let value = Value::List(vec![Value::str("🌱"), Value::str("day")].into());
    store.save(&plan, id, &value);
    assert_eq!(store.load(&plan, id).as_ref(), Some(&value));
    let oversized = Value::List(vec![Value::str(&"ø".repeat(PERSIST_LIMIT))].into());
    store.save(&plan, id, &oversized);
    assert_eq!(store.load(&plan, id).as_ref(), Some(&value));
    let wrong = CFString::new("false");
    // SAFETY: Both CFStrings are live for this call.
    unsafe {
        CFPreferencesSetAppValue(
            key.0.as_concrete_TypeRef(),
            wrong.as_CFTypeRef(),
            kCFPreferencesCurrentApplication,
        );
    }
    assert_eq!(store.load(&plan, id), None);
    store.save(&plan, id, &value);
    plan.app_id.push_str(".other");
    assert_eq!(store.load(&plan, id), None);
}
