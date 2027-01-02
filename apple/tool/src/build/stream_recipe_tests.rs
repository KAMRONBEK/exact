use super::*;

#[test]
fn stream_delivery_flags_follow_the_live_stream_kind() {
    let source = "component App:\n  resource v = weight() as shape number\n  state total = 0\n  task collect when current(v) key=v:\n    change(add)\n  action add:\n    total = total + v\n  view:\n    text v\n";
    for (stream, links) in [("", false), ("lossless", false), ("latest-value", true)] {
        let plan = contract::compile(source).unwrap();
        let mut plan = exact_plan::builder::PlanBuilder::from_plan(plan);
        let kind = format!(r#"{{"other":{{"kind":"lossless"}},"stream":{{"kind":"{stream}"}}}}"#);
        let (live, name) = (!stream.is_empty(), ("scale", "local/scale"));
        plan.module(
            exact_plan::SourcesId(0),
            name,
            "weight",
            false,
            live,
            "",
            "",
            &kind,
        );
        let target = ("rust-native", "aarch64-apple-ios", "session");
        let mut core =
            Selected::of(&BuildAction::LinkOwn(Own::Core)).ios_plan(false, target, false);
        core.app_modules = true;
        let plan = plan.finish().unwrap();
        assert_eq!(
            exact_core_plan::lossless_stream(&plan, &plan.modules[0]),
            stream == "lossless"
        );
        core.lossless_changes = exact_core_plan::lossless_changes(&plan);
        core.shared_streams = exact_core_plan::shares_streams(&plan);
        let has = |core: &CoreArchivePlan, flag: &str| {
            let args = core_archive_recipe("rust-core", core, Some("links.rs")).unwrap();
            args.iter().any(|a| a.contains(flag))
        };
        assert_eq!(
            has(&core, "exact_no_lossless_changes"),
            stream != "lossless"
        );
        assert_eq!(has(&core, "exact_no_shared_streams"), !links, "{stream}");
        // A stream of compiled app code is known only when it opens, and stays open as an
        // iterator of `app.ts` does.
        core.app_services.streams = true;
        assert!(!has(&core, "exact_no_lossless_changes"));
        assert!(has(&core, "exact_data_actor"));
        core.app_services.streams = false;
        assert!(!has(&core, "exact_data_actor"));
        core.ibex_carrier = true;
        assert!(!has(&core, "script-streams"));
        core.script_streams = true;
        assert!(has(&core, "script-streams"));
        assert!(has(&core, "exact_data_actor"));
        core.script_streams = false;
        core.development = true;
        assert!(!has(&core, "exact_no_shared_streams"));
        assert!(!has(&core, "exact_no_lossless_changes"));
    }
}

#[test]
fn stream_delivery_flags_follow_the_called_ios_method() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("app.rs"),
        r#"use exact_app::{Error, Stream};
#[derive(Default)]
struct Rooms;
impl Rooms {
    async fn title(&self) -> Result<String, Error> { Ok("Room".into()) }
    async fn caption(&self, out: Stream <String>) -> Result<(), Error> {
        out.send("Ready".into()).await?;
        Ok(())
    }
}
exact_app::export!(Rooms: title, caption);
"#,
    )
    .unwrap();
    let target = ("rust-native", "aarch64-apple-ios", "session");
    let mut core = Selected::of(&BuildAction::LinkOwn(Own::Core)).ios_plan(false, target, false);
    core.app_code = true;
    for (name, stream) in [("title", false), ("caption", true)] {
        let plan = contract::compile(&format!(
            "component App:\n  resource v = {name}() as shape string\n  view:\n    text v\n"
        ))
        .unwrap();
        core.app_services = exact_library_build::services_for_plan(
            dir.path(),
            &serde_json::Value::Null,
            &plan,
            target.1,
        )
        .unwrap();
        let args = core_archive_recipe("rust-core", &core, Some("links.rs")).unwrap();
        assert_eq!(
            args.iter().any(|a| a.contains("exact_app_streams")),
            stream,
            "{name}"
        );
    }
}
