use super::*;

#[test]
fn stock_materials_require_a_linked_device_reader() {
    let app = TempDir::new().unwrap();
    write_hello_app(
        app.path(),
        serde_json::json!({"app":{"id":"com.example.glass","name":"Glass"}}),
    );
    for sdk in [SdkTarget::Device, SdkTarget::Simulator] {
        let current = HostPackManifest::default_for(sdk);
        let mut legacy = serde_json::to_value(&current).unwrap();
        legacy["hosts"][0]
            .as_object_mut()
            .unwrap()
            .remove("materials");
        let legacy: HostPackManifest = serde_json::from_value(legacy).unwrap();
        let mut surface = legacy.clone();
        surface.hosts[0]
            .surface_set
            .entries
            .insert(exact_module_schema::closure::SurfaceEntry {
                package_id: "exact/material".into(),
                provider: "ios".into(),
                slice: "default".into(),
                symbol_kind: "view".into(),
                symbol_name: "material".into(),
                view_commands: vec![],
                target_schema_digest: "0".repeat(64),
            });
        for (material, active) in [
            (r#""none""#, false),
            (r#""glass""#, true),
            (r#"(on ? "glass-clear" : "none")"#, true),
        ] {
            let source = format!(
                "component App:\n  state on = false\n  view:\n    column backgroundMaterial={material}:\n      text \"Row\"\n"
            );
            fs::write(app.path().join("app.contract"), source).unwrap();
            for (host, linked) in [
                (&current, true),
                (&legacy, sdk == SdkTarget::Simulator),
                (&surface, true),
            ] {
                let result = classify_template(app.path(), sdk, host);
                let blocked = active && !linked;
                assert_eq!(
                    result.stampable, !blocked,
                    "{sdk:?} {material} {:?}",
                    result.native_reasons
                );
                assert_eq!(
                    result
                        .native_reasons
                        .iter()
                        .any(|r| r.kind == "material_unsupported"),
                    blocked
                );
            }
        }
    }
}
