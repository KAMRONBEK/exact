use super::*;

#[test]
fn stock_copy_requires_the_writer_and_only_its_grant() {
    let app = TempDir::new().unwrap();
    let root = app.path();
    for sdk in [SdkTarget::Device, SdkTarget::Simulator] {
        let mut current = HostPackManifest::default_for(sdk);
        current.hosts[0].clipboard_writer = true;
        let classify_copy = |manifest: &HostPackManifest, grants: &[&str]| {
            write_hello_app(
                root,
                serde_json::json!({"app":{"id":"org.example.copy","name":"Copy"},"grants":grants}),
            );
            fs::write(
                root.join("app.contract"),
                "component App:\n  action copy:\n    copyText(\"Diary\")\n  view:\n    button \"Copy\" press=copy\n",
            )
            .unwrap();
            classify_template(root, sdk, manifest)
        };
        let grant = &["clipboard.write"];
        let plan = classify_copy(&current, grant);
        assert!(plan.stampable && !plan.module_link, "{sdk:?} {plan:?}");
        assert_eq!(plan.grants, grant);
        // An empty package list declares nothing.
        let listed = r#"{"app":{"id":"org.example.copy","name":"Copy"},"grants":["clipboard.write"],"packages":[]}"#;
        fs::write(root.join("app.json"), listed).unwrap();
        assert!(classify_template(root, sdk, &current).stampable);
        let mut old = serde_json::to_value(&current).unwrap();
        old["hosts"][0]
            .as_object_mut()
            .unwrap()
            .remove("clipboard_writer");
        let mut other = current.clone();
        other.hosts[0].engine = "unknown".into();
        for (plan, kind) in [
            (
                classify_copy(&serde_json::from_value(old).unwrap(), grant),
                "clipboard_writer_unlinked",
            ),
            (classify_copy(&other, grant), "clipboard_writer_unlinked"),
            (classify_copy(&current, &[]), "clipboard_writer_invalid"),
            (
                classify_copy(&current, &["clipboard.write", "camera"]),
                "manifest_native_binary",
            ),
        ] {
            assert!(
                !plan.stampable && plan.native_reasons.iter().any(|r| r.kind == kind),
                "{sdk:?} {kind} {plan:?}"
            );
        }
        let modules = root.join("modules");
        fs::create_dir(&modules).unwrap();
        fs::write(modules.join("Extra.swift"), "").unwrap();
        let plan = classify_copy(&current, grant);
        assert!(
            !plan.stampable
                && plan
                    .native_reasons
                    .iter()
                    .any(|r| r.kind == "native_module_dir")
        );
        fs::remove_dir_all(modules).unwrap();
    }
}
