use super::*;

#[path = "check_app_code_tests.rs"]
mod app_code;

#[test]
fn seeked_names_the_unsupported_target_and_its_repair() {
    let app = tempfile::tempdir().unwrap();
    for (host, element, key) in [
        ("ios", "audio", "handlers.seeked-target"),
        ("ios", "column", "handlers.seeked-target"),
        ("macos", "column", "handlers.seeked-target"),
        ("android", "video", "handlers.event.seeked"),
    ] {
        let source = format!(
            "component App:\n  state n = 0\n  action arrived:\n    n = n + 1\n  view:\n    {element} seeked=arrived\n"
        );
        std::fs::write(app.path().join("app.contract"), source).unwrap();
        let out = crate::run(&["check".into(), host.into()], app.path());
        let [issue] = out.findings.as_slice() else {
            panic!("{host} {element}: {:?}", out.findings)
        };
        assert_eq!(issue.actual.as_deref(), Some(key), "{issue:?}");
        assert_eq!(issue.range.as_ref().unwrap().line, 6);
        assert!(issue.expected.as_deref().unwrap().contains("`seeked`"));
    }
}

#[test]
fn a_check_without_a_host_names_the_hosts_that_it_left_out() {
    let app = tempfile::tempdir().unwrap();
    let write = |file: &str, text: &str| std::fs::write(app.path().join(file), text).unwrap();
    write("app.contract", "component App:\n  view:\n    text \"Hi\"\n");
    let next = |hosts: &str, args: &[&str]| {
        let id = r#""app":{"id":"org.example.hosts","name":"Hosts"}"#;
        write("app.json", &format!(r#"{{{id},"host":{{{hosts}}}}}"#));
        let args: Vec<_> = args.iter().map(|arg| arg.to_string()).collect();
        let out = crate::run(&args, app.path());
        assert!(out.findings.is_empty(), "{:?}", out.findings);
        out.next
    };
    let [left] = &next("", &["check"])[..] else {
        panic!("one line names the hosts")
    };
    assert_eq!(left.argv, ["exact", "check", "web"]);
    let all = "Not checked: ios, macos, android, web, linux, windows, tvos.";
    assert!(left.why.starts_with(all), "{}", left.why);
    let [left] = &next(r#""web":{},"android":{}"#, &["check"])[..] else {
        panic!("one line names the hosts")
    };
    assert_eq!(left.argv, ["exact", "check", "ios"]);
    assert!(
        left.why
            .starts_with("Not checked: ios, macos, linux, windows, tvos."),
        "{}",
        left.why
    );
    assert!(next("", &["check", "web"]).is_empty());
}

#[test]
fn a_buffering_handler_gets_one_repair_on_each_unsupported_target() {
    let app = tempfile::tempdir().unwrap();
    let path = app.path().join("app.contract");
    for (host, element, event, key) in [
        ("ios", "video", "waiting", "handlers.audio-target"),
        ("android", "column", "waiting", "handlers.event.waiting"),
        ("macos", "video", "waiting", "handlers.audio-target"),
        ("macos", "column", "playing", "handlers.player-target"),
    ] {
        let source = format!(
            "component App:\n  state busy = false\n  action wait:\n    busy = true\n  view:\n    {element} {event}=wait\n"
        );
        std::fs::write(&path, source).unwrap();
        let out = crate::run(&["check".into(), host.into()], app.path());
        let [issue] = out.findings.as_slice() else {
            panic!("{host} {element}: {:?}", out.findings)
        };
        assert_eq!(issue.actual.as_deref(), Some(key), "{issue:?}");
        assert_eq!(issue.range.as_ref().unwrap().line, 6);
        if event == "waiting" {
            assert_eq!(issue.expected.as_deref(), Some(ios::AUDIO_BUFFER_HINT));
        }
    }
}

#[test]
fn an_unattached_filter_does_not_borrow_a_valid_siblings_range() {
    let source = r#"component App:
  view:
    column:
      text "First" filter="blur(65px)"
      text "Second" filter="blur(2px)"
"#;
    let app = tempfile::tempdir().unwrap();
    let path = app.path().join("app.contract");
    let (mut plan, map) = contract::compile_path_source_mapped(&path, source).unwrap();
    plan.nodes.to_mut()[1].bindings.len = 0;
    let plan = exact_plan::Plan::decode(&plan.encode()).unwrap();
    let errors = ios::check_ios_plan(&plan, app.path(), false, true).unwrap_err();
    let [error] = errors.as_slice() else {
        panic!("{errors:?}")
    };
    assert_eq!(error.key.as_deref(), Some("value.style.filter"));
    let ctx = admit::AdmissionContext {
        plan: &plan,
        map: &map,
        cwd: app.path(),
        host: "ios",
    };
    let ranges = admit::refusal_ranges(&ctx, error.key.as_deref(), &error.sites().collect());
    assert!(ranges.is_empty(), "{ranges:?}");
}

#[test]
fn a_shared_filter_keeps_the_repair_on_the_supported_label() {
    use exact_plan::NodesId;
    let mut plan = contract::compile(
        r#"component App:
  state query = "none"
  view:
    column:
      text "Lake" filter=(query.trim())
"#,
    )
    .unwrap();
    let label = NodesId(1);
    let bindings = plan.node(label).bindings;
    plan.nodes.to_mut()[0].bindings = bindings;
    let plan = exact_plan::Plan::decode(&plan.encode()).unwrap();
    let mut sites = admit::Sites::new();
    let mut missing = exact_core_link::ios_target()
        .admit_on(AdmissionHost::UIKit, &plan, |site, key| {
            sites.entry(key.into()).or_default().insert(site);
        })
        .unwrap()
        .missing;
    let key = "style-binding.computed";
    let AdmissionSite::Binding(id) = *sites[key].first().unwrap() else {
        panic!("{sites:?}");
    };
    let rejected = AdmissionSite::NodeBinding(NodesId(0), id);
    let supported = AdmissionSite::NodeBinding(label, id);
    assert_eq!(sites["value.style.filter"], [rejected].into());
    let mut refusals = Vec::new();
    admit::prefer_style_refusals(&plan, &mut missing, &mut sites, &mut refusals);
    assert_eq!(refusals.len(), 1);
    assert_eq!(refusals[0].sites().collect::<Vec<_>>(), [rejected]);
    assert!(!missing.contains_key("value.style.filter"));
    assert_eq!(missing[key], 1);
    assert_eq!(sites[key], [supported].into());
    let refusal = ios::IosAdmissionRefusal {
        key: Some("host.ios.node.0.style.filter".into()),
        nodes: vec![NodesId(0)],
        binding: Some(id),
        ..Default::default()
    };
    sites.remove("value.style.filter");
    for group in [vec![AdmissionSite::Binding(id)], vec![rejected, supported]] {
        missing.insert(key.into(), group.len());
        sites.insert(key.into(), group.into_iter().collect());
        let mut refusals = vec![refusal.clone()];
        admit::prefer_style_refusals(&plan, &mut missing, &mut sites, &mut refusals);
        assert_eq!(refusals, [refusal.clone()]);
        assert_eq!(missing[key], 1);
        assert_eq!(sites[key], [supported].into());
    }
}

#[test]
fn read_bounded_stdin_enforces_limit() {
    assert_eq!(read_bounded_stdin(&b"ok"[..], 2).unwrap(), "ok");
    let err = read_bounded_stdin(&b"too"[..], 2).expect_err("must reject oversized stdin");
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
}

#[test]
fn locale_admission_points_to_the_translation_calls_and_catalog_files() {
    let source = r#"use Caption from "./ui/caption.contract"
component App:
  view:
    column:
      text t("note")
      text "t is a translation function"
      Caption()
      Caption()
"#;
    let child = "component Caption:\n  view:\n    text t(\"save\")\n";
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    std::fs::create_dir(root.join("ui")).unwrap();
    std::fs::create_dir(root.join("strings")).unwrap();
    std::fs::write(root.join("ui/caption.contract"), child).unwrap();
    std::fs::write(
        root.join("strings/en.json"),
        r#"{"note":"Note","save":"Save"}"#,
    )
    .unwrap();
    std::fs::write(
        root.join("strings/fr.json"),
        r#"{"note":"Note","save":"Enregistrer"}"#,
    )
    .unwrap();

    // Preview admits translations. Supply the refusals directly to test their locations.
    let check = |entry: &str, calls: &[(&str, usize, usize)]| {
        let path = root.join("app.contract");
        let mut session = contract::CompileSession::new();
        session.set_contract_overlay(&path, entry);
        let Ordinary(plan, map) = session.compile_path_ported(&path).unwrap() else {
            panic!("expected a plan without a collection");
        };
        let ctx = admit::AdmissionContext {
            plan: &plan,
            map: &map,
            cwd: root,
            host: "test",
        };
        let missing = ["stdlib.t", "table.texts", "header.locale", "table.locales"]
            .map(|key| (key.to_string(), 1))
            .into();
        let mut findings = Vec::new();
        admit::push_admission_missing(
            &ctx,
            &missing,
            &admit::Sites::new(),
            |_, _, _| None,
            &mut findings,
        );
        let sites = |key: &str| {
            let finding = findings
                .iter()
                .find(|d| d.actual.as_deref() == Some(key))
                .unwrap();
            finding
                .range
                .iter()
                .chain(finding.related.iter().map(|r| &r.range))
                .map(|r| (r.file.as_str(), r.line, r.column))
                .collect::<Vec<_>>()
        };
        for key in ["stdlib.t", "table.texts"] {
            assert_eq!(sites(key), calls, "{key}");
        }
        for key in ["header.locale", "table.locales"] {
            assert_eq!(
                sites(key),
                [("strings/en.json", 1, 1), ("strings/fr.json", 1, 1)],
                "{key}"
            );
        }
    };
    check(
        source,
        &[("app.contract", 5, 12), ("ui/caption.contract", 3, 10)],
    );
    check("component App:\n  view:\n    text \"Hello\"\n", &[]);
}

#[test]
fn a_watch_only_call_needs_no_phone_provider() {
    let app = tempfile::TempDir::new().unwrap();
    let write = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
    std::fs::create_dir_all(app.path().join("modules/pulse/watchos")).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"org.example.pulse","name":"Pulse"},
        "grants":["device.health-read"],
        "apple":{"permissions":{"NSHealthShareUsageDescription":"Show your heart rate."}},
        "packages":["local/pulse"],"watch":{"source":"watch.contract","component":"Workout"}}"#,
    );
    write(
        "modules/pulse/module.contract",
        "module:\n  requires device.health-read\n  read sampleBpm() -> number\n",
    );
    write(
        "modules/pulse/watchos/Pulse.swift",
        "final class PulseModule: ExactModule {}",
    );
    let call = r#"use sampleBpm from "local/pulse"
component Workout:
  resource bpm = sampleBpm() as shape number
  view:
    text `${bpm}`
"#;
    write("watch.contract", call);
    write(
        "app.contract",
        "component App:\n  view:\n    text \"Camera\"\n",
    );
    let check = || {
        crate::run(
            &["check".into(), "ios".into(), "--strict".into()],
            app.path(),
        )
    };
    let watch = check();
    assert!(watch.findings.is_empty(), "{watch:?}");
    write("app.contract", call);
    assert!(check()
        .findings
        .iter()
        .any(|f| f.message.contains("modules/pulse/ios")));
}

#[test]
fn a_watch_app_needs_a_source_build_and_a_profile_of_its_own() {
    let app = tempfile::TempDir::new().unwrap();
    let write = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
    write(
        "app.json",
        r#"{"app": {"id": "org.example.gym", "name": "Gym"},
            "watch": {"source": "watch.contract", "component": "Workout"}}"#,
    );
    write("app.contract", "component Gym\n  view\n    text \"Gym\"\n");
    let entry = |view: &str| {
        let text = format!("component Workout\n  view\n    {view}\n");
        write("watch.contract", &text);
    };
    let run = |cmd: &str| {
        let args: Vec<_> = cmd.split_whitespace().map(str::to_string).collect();
        crate::run(&args, app.path())
    };
    entry("text \"Set 1\"");
    assert!(run("check ios --strict").findings.is_empty());
    let plan = run("build ios --plan --sdk simulator");
    assert_eq!(plan.result["build_mode"], "local-xcode", "{plan:?}");
    for (cmd, said) in [
        ("check ios --host-pack pack", "an Exact checkout"),
        (
            "build ios --sdk device --sign-identity me --provisioning-profile gym",
            "`org.example.gym.watchkitapp` needs its own provisioning profile",
        ),
    ] {
        let findings = run(cmd).findings;
        let named = findings.iter().any(|f| f.message.contains(said));
        assert!(named, "{cmd}: {findings:?}");
    }
    let file = app.path().join("app.json");
    let original = std::fs::read_to_string(&file).unwrap();
    write(
        "app.json",
        &original.replace(
            r#""component": "Workout""#,
            r#""component": "Workout", "bundleIdSuffix": "watch""#,
        ),
    );
    let refusal = run("build ios --sdk device --sign-identity me --provisioning-profile gym");
    assert!(refusal.findings.iter().any(|f| f
        .message
        .contains("`org.example.gym.watch` needs its own provisioning profile")));
    write("app.json", &original);
    write(
        "watch.contract",
        "type Set = { reps: number }\ncomponent Workout\n  resource set = currentSet() as shape Set\n  view\n    text `${set.reps}`\n",
    );
    let findings = run("check ios").findings;
    assert!(
        findings.iter().any(|f| f.message.contains("`currentSet`")
            && f.message.contains("watch.sync")
            && f.range
                .as_ref()
                .is_some_and(|r| r.file == "watch.contract" && r.line == 3)),
        "{findings:?}"
    );
    entry("slider value=1 max=2");
    assert!(run("check web").findings.is_empty());
    let findings = run("check ios").findings;
    let range = findings[0].range.as_ref().unwrap();
    assert_eq!((range.file.as_str(), range.line), ("watch.contract", 3));
    write(
        "watch.contract",
        "component Rest\n  view\n    text \"Rest\"\n",
    );
    let findings = run("check ios").findings;
    assert!(
        matches!(&findings[..], [one] if one.message.contains("not the first component")),
        "{findings:?}"
    );
    write(
        "app.json",
        r#"{"app": {"id": "org.example.gym", "name": "Gym"},
            "background_tasks": [{"id": "refresh", "kind": "refresh", "handler": "refresh"}],
            "watch": {"source": "watch.contract", "component": "Rest", "sync": {"state": ["plan"]}}}"#,
    );
    let findings = run("check ios").findings;
    let named = |f: &Diagnostic| f.message.contains("both background_tasks and watch.sync");
    assert!(findings.iter().any(named), "{findings:?}");
}

const REST: &str = r#"component Rest
  props
    set: string
  view
    view slot="lockScreen"
      text set
    view slot="compactLeading"
      text set
    view slot="compactTrailing"
      text set
    view slot="minimal"
      text set
    view slot="expanded"
      view slot="leading"
        text set
      view slot="trailing"
        text set
      view slot="center"
        text set
      view slot="bottom"
        text set
"#;

#[test]
fn a_shader_that_android_cannot_draw_is_refused_at_its_canvas() {
    let app = tempfile::TempDir::new().unwrap();
    let write = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
    write(
        "app.json",
        r#"{"app": {"id": "org.example.fog", "name": "Fog"}, "packages": ["@exact/shader"]}"#,
    );
    std::fs::create_dir(app.path().join("assets")).unwrap();
    write(
        "assets/fog.wgsl",
        "struct Uniforms { tint: vec3f }\n@group(0) @binding(0) var<uniform> u: Uniforms;\n@fragment fn fog() -> @location(0) vec4f { return vec4f(u.tint, 1); }\n",
    );
    let check = |tint: &str| {
        write(
            "app.contract",
            &format!("use shader from \"@exact/shader\"\ncomponent Fog\n  view\n    canvas surface=shader(src=\"assets/fog.wgsl\", tint={tint}) height=80\n"),
        );
        crate::run(&["check", "android"].map(str::to_string), app.path()).findings
    };
    let findings = check("[1, 0, 0]");
    assert!(findings.is_empty(), "{findings:?}");
    let findings = check("[1, 0]");
    let [refused] = &findings[..] else {
        panic!("{findings:?}")
    };
    assert_eq!(
        refused.message,
        "shader: `tint: vec3f` takes a list of 3 numbers"
    );
    assert_eq!(refused.range.as_ref().unwrap().line, 4);
}

#[test]
fn an_empty_widget_bundle_is_refused_by_the_check() {
    let app = tempfile::TempDir::new().unwrap();
    let write = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
    write(
        "app.json",
        r#"{"app": {"id": "org.example.gym", "name": "Gym"}, "host": {"ios": {"widgetBundle": "ios"}}}"#,
    );
    write("app.contract", "component Gym\n  view\n    text \"Gym\"\n");
    let args = ["check", "ios"].map(str::to_string);
    let findings = crate::run(&args, app.path()).findings;
    assert!(
        matches!(&findings[..], [one] if one.message.contains("`ios`, which holds no Swift file")),
        "{findings:?}"
    );
}

#[test]
fn a_widget_is_checked_for_the_iphone_and_other_hosts_name_the_build_that_has_it() {
    let app = tempfile::TempDir::new().unwrap();
    let write = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
    write(
        "app.json",
        r#"{"app": {"id": "org.example.gym", "name": "Gym"},
            "widgets": [{"kind": "next", "component": "Next", "props": "NextProps", "refresh": "next",
                "families": ["systemSmall"], "preview": {"set": "Set 1"}}]}"#,
    );
    let source = |next: &str, view: &str| {
        let text = format!(
            "type NextProps = {{ set: string }}\ntype Entry = {{ date: number, props: NextProps }}\ncomponent Gym\n  state set = \"Set 1\"\n  {next}\n  view\n    text set\ncomponent Next\n  props\n    set: string\n  view\n    {view}\n"
        );
        write("app.contract", &text);
    };
    let run = |cmd: &str| {
        let args: Vec<_> = cmd.split_whitespace().map(str::to_string).collect();
        crate::run(&args, app.path()).findings
    };
    write(
        "app.contract",
        r#"type Placement = { family: string }
type Placed = { readAt: number?, placements: Placement[] }
component Gym:
  resource placed = placedWidgets(kind="next") as shape Placed
  view:
    text "${placed.placements.length}"
"#,
    );
    let refused = |host: &str, said: &str| {
        let findings = run(&format!("check {host}"));
        let refused = findings.iter().any(|f| f.message.contains(said));
        assert!(refused, "{host}: {findings:?}");
    };
    for host in ["web", "macos", "linux", "windows"] {
        refused(host, "`placedWidgets` is unavailable");
    }
    refused("android", "has the kind `next` and a `configuration`");
    write("delivery.json", r#"{"target": "android-arm64"}"#);
    refused("android", "`placedWidgets` needs the widgets of the app");
    std::fs::remove_file(app.path().join("delivery.json")).unwrap();
    let next = "derive next = [Entry(date=0, props=NextProps(set=set))]";
    source(next, "text set");
    write("delivery.json", "{}");
    refused("macos", "Remove delivery.json or the Mac widgets");
    std::fs::remove_file(app.path().join("delivery.json")).unwrap();
    for cmd in ["check ios --strict", "check macos --strict"] {
        let findings = run(cmd);
        assert!(findings.is_empty(), "{cmd}: {findings:?}");
    }
    for (cmd, said) in [
        (
            "check web",
            "no effect on web. Build widgets with `exact build ios`, `exact build macos`",
        ),
        (
            "build ios --host-pack pack --sdk device --sign-identity me --provisioning-profile gym",
            "widgets needs a standalone iOS development build",
        ),
    ] {
        let findings = run(cmd);
        let named = findings.iter().any(|f| f.message.contains(said));
        assert!(named, "{cmd}: {findings:?}");
    }
    for (next, said) in [
        ("derive other = 1", "it shows only the app's name"),
        (
            "derive next = set",
            "`{ date: number, props: NextProps }[]`",
        ),
    ] {
        source(next, "text set");
        let findings = run("check ios");
        assert!(
            matches!(&findings[..], [one] if one.message.contains(said)),
            "{next}: {findings:?}"
        );
    }
    let declared = std::fs::read_to_string(app.path().join("app.json")).unwrap();
    source(next, "text set");
    let findings = run("check android --strict");
    assert!(findings.is_empty(), "{findings:?}");
    source("derive other = 1", "text set");
    let findings = run("check android");
    assert!(
        matches!(&findings[..], [one] if one.message.contains("it shows only the app's name")),
        "{findings:?}"
    );
    source(next, "video \"assets/a.mp4\"");
    let findings = run("check android");
    let at = |f: &Diagnostic| f.range.as_ref().map(|range| range.line);
    assert!(
        matches!(&findings[..], [one] if one.message.contains("`video`") && at(one) == Some(12)),
        "{findings:?}"
    );
    // An APK with signed updates leaves the widgets out, and an iOS file has none for Android.
    for (target, said) in [
        ("android-arm64", "a signed update"),
        ("ios-arm64", "`video`"),
    ] {
        write("delivery.json", &format!(r#"{{"target": "{target}"}}"#));
        let findings = run("check android");
        assert!(
            matches!(&findings[..], [one] if one.message.contains(said)),
            "{target}: {findings:?}"
        );
    }
    std::fs::remove_file(app.path().join("delivery.json")).unwrap();
    let left_out = |installed| super::widgets::no_android_widgets(app.path(), installed);
    assert!(left_out(true).unwrap().contains("installed toolchain"));
    assert_eq!(left_out(false), None);
    source(next, "text set");
    write(
        "app.json",
        &declared.replace("systemSmall", "accessoryCircular"),
    );
    let findings = run("check android");
    assert!(
        matches!(&findings[..], [one] if one.message.contains("Android does not offer it")),
        "{findings:?}"
    );
    write("app.json", &declared);
    let warned = |collection, account| {
        let manifest = contract::Manifest::read(app.path()).unwrap();
        let plan = contract::compile_path(&app.path().join("app.contract")).unwrap();
        let findings = widgets(app.path(), &manifest, &plan, collection, account).unwrap();
        findings.into_iter().map(|f| f.message).collect::<String>()
    };
    source(next, "text set");
    assert_eq!(warned(false, false), "");
    assert_eq!(warned(true, false), "");
    assert!(warned(true, true).contains("an account collection"));
    std::fs::create_dir(app.path().join("data")).unwrap();
    write("data/Cargo.toml", "");
    assert_eq!(warned(false, false), "");
    let text = std::fs::read_to_string(app.path().join("app.contract")).unwrap();
    let canvas = text.replacen(
        "    text set\n",
        "    canvas surface=tile width=40 height=40\n",
        1,
    );
    write("app.contract", &canvas);
    assert_eq!(warned(false, false), "");
    // An activity needs the same build, and takes the extension's rules.
    let activity = r#"{"app": {"id": "org.example.gym", "name": "Gym"},
        "live_activities": [{"kind": "rest", "component": "Rest", "state": "NextProps",
            "preview": {"set": "Set 1"}}]}"#;
    let widgets_json = std::fs::read_to_string(app.path().join("app.json")).unwrap();
    write("app.json", activity);
    let gym = r#"type NextProps = { set: string }
type Started = { id: string }
component Gym:
  mutation started as shape Started
  action start:
    send started = startActivity("rest", NextProps(set="Set 1"))
  view:
    button "Start" press=start
"#;
    write("app.contract", &format!("{gym}{REST}"));
    let findings = run("check ios --strict");
    assert!(findings.is_empty(), "{findings:?}");
    assert!(warned(true, false).contains("live activity rest: an iPhone app with a collection"));
    // Android takes the parts of its notification from the state.
    for (field, said) in [
        ("set", None),
        (
            "rest",
            Some("`android.title` names \"rest\", which is no field of `NextProps`"),
        ),
    ] {
        let part = format!(r#""kind": "rest", "android": {{"title": "{field}"}}"#);
        write("app.json", &activity.replace(r#""kind": "rest""#, &part));
        let findings = run("check android --strict");
        match said {
            None => assert!(findings.is_empty(), "{findings:?}"),
            Some(said) => assert!(
                matches!(&findings[..], [one] if one.message.contains(said)),
                "{findings:?}"
            ),
        }
    }
    write("app.json", activity);
    let findings = run(
        "build ios --host-pack pack --sdk device --sign-identity me --provisioning-profile gym",
    );
    let said = "live_activities needs a standalone iOS development build";
    assert!(
        findings
            .iter()
            .any(|f| f.message.contains(said) && f.message.contains("--sign-identity")),
        "{findings:?}"
    );
    #[cfg(target_os = "macos")]
    {
        let findings = run("build ios --sdk device --sign-identity me --provisioning-profile gym");
        assert!(
            findings
                .iter()
                .any(|f| f.message.contains("org.example.gym.widgets")
                    && f.message.contains("one --provisioning-profile per bundle")),
            "{findings:?}"
        );
    }
    write("app.json", &widgets_json);
    source(next, "video \"set.mp4\"");
    let findings = run("check ios");
    let range = findings[0].range.as_ref().unwrap();
    assert_eq!(
        (range.file.as_str(), range.line),
        ("app.contract", 12),
        "{findings:?}"
    );
}

#[test]
fn region_repairs_distinguish_leaf_parents_from_paragraph_runs() {
    use exact_schema::NodeType::*;
    let source = r#"component App:
  state on = true
  view:
    column:
      if on:
        text "Fine"
      view:
        if on:
          image "https://example.com/image.png"
"#;
    let app = tempfile::tempdir().unwrap();
    let path = app.path().join("app.contract");
    let (mut plan, map) = contract::compile_path_source_mapped(&path, source).unwrap();
    // Source checking normally rejects children of a leaf before admission.
    let parent = plan.regions.iter().last().unwrap().parent.unwrap();
    let repairs = [TextInput, Image, Head, Text].map(|kind| {
        plan.nodes.to_mut()[parent.0 as usize].node_type = kind as u8;
        let mut sites = admit::Sites::new();
        let missing = exact_core_link::ios_target()
            .admit_on(AdmissionHost::UIKit, &plan, |site, key| {
                sites.entry(key.into()).or_default().insert(site);
            })
            .unwrap()
            .missing;
        // Template admission can return only the key. Its common parent also holds a valid region.
        if kind == Head {
            sites.remove("regions.container");
        }
        let ctx = admit::AdmissionContext {
            plan: &plan,
            map: &map,
            cwd: app.path(),
            host: "ios",
        };
        let mut findings = Vec::new();
        admit::push_admission_missing(&ctx, &missing, &sites, |_, _, _| None, &mut findings);
        let issue = findings
            .iter()
            .find(|f| f.actual.as_deref() == Some("regions.container"))
            .unwrap_or_else(|| panic!("{kind:?} {findings:?}"));
        let hint = issue.expected.as_deref().unwrap();
        assert!(
            hint.contains("column") && issue.related.is_empty(),
            "{issue:?}"
        );
        (
            issue.range.as_ref().unwrap().line,
            hint.contains("paragraph"),
        )
    });
    assert_eq!(repairs, [(8, false), (8, false), (8, false), (9, true)]);
}

#[test]
fn translated_collections_need_no_language_picker() {
    let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/notes");
    for sample in ["fixtures/local", "release"] {
        let app = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
        let read = |name: &str| std::fs::read_to_string(samples.join(sample).join(name)).unwrap();
        let source = read("app.contract")
            .replace(
                "input value=draft",
                "input placeholder=\"New note\" value=draft",
            )
            .replacen(
                "    column gap=8:",
                "    column gap=8:\n      text t(\"title\")",
                1,
            );
        write("app.json", &read("app.json"));
        write("app.contract", &source);
        std::fs::create_dir(app.path().join("strings")).unwrap();
        write("strings/en.json", r#"{"title":"Notes"}"#);
        write("strings/de.json", r#"{"title":"Notizen"}"#);
        for host in ["ios", "macos", "linux"] {
            let out = crate::run(&["check".into(), host.into()], app.path());
            assert!(
                out.result["ok"] == true && out.findings.is_empty(),
                "{sample} on {host}: {:?}",
                out.findings
            );
        }
    }
}

fn run_with_manifest(command: &str, manifest: Option<Value>) -> exact_op::Envelope {
    let app = tempfile::tempdir().unwrap();
    let source = "component App:\n  state units = \"metric\" persist\n  action flip:\n    units = \"imperial\"\n  view:\n    button units press=flip\n";
    std::fs::write(app.path().join("app.contract"), source).unwrap();
    if let Some(manifest) = manifest {
        std::fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    }
    let picture = std::fs::File::create(app.path().join("icon.png")).unwrap();
    let mut picture = png::Encoder::new(picture, 1, 1).write_header().unwrap();
    picture.write_image_data(&[0]).unwrap();
    picture.finish().unwrap();
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg"/>"#;
    std::fs::write(app.path().join("icon.svg"), svg).unwrap();
    let argv: Vec<_> = command.split_whitespace().map(String::from).collect();
    crate::run(&argv, app.path())
}

fn warns(host: &str, key: &str, manifest: Option<Value>) -> bool {
    let out = run_with_manifest(&format!("check {host}"), manifest);
    assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    out.findings
        .iter()
        .any(|d| d.id == ids::CHECK_WARNING.name && d.actual.as_deref() == Some(key))
}

#[test]
fn a_saved_state_without_an_app_id_is_named_on_macos() {
    let manifest = json!({"app": {"id": "org.example.units", "name": "Units"}});
    assert!(warns("macos", "app.id", None));
    assert!(!warns("macos", "app.id", Some(manifest)));
}

#[test]
fn every_host_can_forget_a_kept_value() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        "component App:\n  state units = \"C\" persist\n  action reset:\n    forget units\n  view:\n    button units press=reset\n",
    )
    .unwrap();
    let app_json = json!({"app": {"id": "org.example.units", "name": "Units"}});
    std::fs::write(app.path().join("app.json"), app_json.to_string()).unwrap();
    for host in ["android", "ios", "linux", "macos", "web", "windows"] {
        let argv = ["check", host].map(String::from);
        let (op, request) = crate::parse::parse(&crate::grammar(), &argv, app.path()).unwrap();
        let mut findings = (op.handler)(&request).findings;
        findings.retain(|d| d.severity == exact_diag::Severity::Error);
        assert!(findings.is_empty(), "{host}: {findings:?}");
    }
}

#[test]
fn an_icon_that_ios_does_not_take_is_named() {
    let app = json!({"id": "org.example.units", "name": "Units"});
    let warns = |icons: Value| warns("ios", "icons", Some(json!({"app": app, "icons": icons})));
    let sized = json!({"src": "icon.png", "sizes": "1024x1024"});
    assert!(warns(json!([{"src": "icon.png"}])));
    assert!(warns(json!([{"src": "icon.svg", "sizes": "1024x1024"}])));
    // A picture of another size than it says is the build's to refuse.
    assert!(!warns(json!([{"src": "icon.svg"}, sized])));
    assert!(!warns(json!([])));
}

#[test]
fn icons_without_a_png_for_a_local_build_are_named() {
    let app = json!({"id": "org.example.units", "name": "Units"});
    let warns_for =
        |host: &str, icons: Value| warns(host, "icons", Some(json!({"app": app, "icons": icons})));
    let svg = json!({"src": "icon.svg", "sizes": "any", "purpose": "any maskable"});
    let png = |purpose: &str| json!({"src": "icon.png", "purpose": purpose});
    for host in ["android", "macos", "windows"] {
        assert!(!warns(host, "icons", Some(json!({"app": app}))), "{host}");
        assert!(warns_for(host, json!([svg, png("monochrome")])), "{host}");
        assert!(!warns_for(host, json!([svg, png("any")])), "{host}");
        assert!(!warns_for(host, json!([png("maskable")])), "{host}");
        assert!(!warns_for(host, json!([])), "{host}");
    }
}

fn svg_app(command: &str) -> exact_op::Envelope {
    let app = json!({"id": "org.example.units", "name": "Units"});
    let icons = json!([{"src": "icon.svg", "sizes": "any", "purpose": "any maskable"}]);
    run_with_manifest(command, Some(json!({"app": app, "icons": icons})))
}

#[test]
fn local_checks_and_builds_warn_once_for_an_svg_icon_and_fail_under_strict() {
    for host in ["android", "macos", "windows"] {
        for command in [format!("check {host}"), format!("build {host} --plan")] {
            for (flags, exit) in [("", 0), (" --strict", 1)] {
                let command = format!("{command}{flags}");
                let out = svg_app(&command);
                let [warning] = &out.findings[..] else {
                    panic!("{command}: {:?}", out.findings);
                };
                assert_eq!(warning.id, ids::CHECK_WARNING.name, "{command}");
                assert_eq!(warning.actual.as_deref(), Some("icons"), "{command}");
                assert_eq!(out.exit_code, exit, "{command}");
                if command.starts_with("build") {
                    assert_eq!(out.result.is_null(), exit == 1, "{command}");
                }
            }
        }
    }
}

#[test]
fn gles_fallback_is_available_only_in_direct_apks() {
    let run = |command, enabled| {
        let manifest = json!({
            "app": {"id":"org.example.cup","name":"Cup"},
            "worlds": {"world":"chronobounce"},
            "host": {"android":{"glesFallback":enabled}}
        });
        run_with_manifest(command, Some(manifest))
    };
    assert_eq!(run("check android", true).exit_code, 0);
    for command in [
        "check android --profile play",
        "build android --release --profile PlAy --plan",
    ] {
        assert_eq!(run(command, false).exit_code, 0);
        let out = run(command, true);
        assert_eq!(out.exit_code, 1, "{command}: {:?}", out.findings);
        assert!(out
            .findings
            .iter()
            .any(|d| d.message.contains("host.android.glesFallback")
                && d.message.contains("direct APK")));
    }
}

#[test]
fn a_play_export_uses_its_own_icon() {
    for command in [
        "release android --strict",
        "check android --profile play --strict",
        "check android --profile PLAY --strict",
        "build android --release --profile PlAy --plan --strict",
    ] {
        let out = svg_app(command);
        assert_eq!(out.exit_code, 0, "{command}: {:?}", out.findings);
    }
}

#[test]
fn a_strict_build_skipping_target_checks_keeps_ellipsis_advisory() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        r#"component App
  view
    text "Title" white-space="nowrap" text-overflow="ellipsis"
"#,
    )
    .unwrap();
    let argv = ["build", "macos", "--strict"].map(String::from);
    let (_, request) = crate::parse::parse(&crate::grammar(), &argv, app.path()).unwrap();
    let warnings = build_source_warnings(&request);
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn macos_explains_why_it_ignores_a_text_size_limit() {
    let app = tempfile::tempdir().unwrap();
    let source = "component App:\n  view:\n    row -exact-max-text-size=\"xxx-large\":\n      text \"Speed\"\n";
    std::fs::write(app.path().join("app.contract"), source).unwrap();
    for host in ["ios", "macos"] {
        let out = crate::run(&["check".into(), host.into()], app.path());
        assert_eq!(out.result["ok"], true, "{:?}", out.findings);
        let warning = out
            .findings
            .iter()
            .find(|d| d.message.contains("-exact-max-text-size"));
        assert_eq!(warning.is_some(), host == "macos", "{:?}", out.findings);
        if let Some(warning) = warning {
            assert_eq!(warning.id, ids::CHECK_WARNING.name);
            assert_eq!(warning.range.as_ref().unwrap().line, 3);
        }
    }
}

fn release_refusal(
    host: &str,
    source: &str,
    manifest: Option<&str>,
    reasons: &[&str],
    lines: &[usize],
) {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(app.path().join("app.contract"), source).unwrap();
    if let Some(json) = manifest {
        std::fs::write(app.path().join("app.json"), json).unwrap();
    }
    let run = |verb: &str, release| {
        let mut args = vec![verb.to_owned(), host.to_owned()];
        if release {
            args.push("--release".into());
        }
        crate::run(&args, app.path())
    };
    let plain = run("check", false);
    assert_eq!(plain.exit_code, 0, "{host}: {:?}", plain.findings);
    let refused = |out: exact_op::Envelope| {
        assert_ne!(out.exit_code, 0, "{host}: {:?}", out.findings);
        let [finding] = out.findings.as_slice() else {
            panic!("{host}: {:?}", out.findings);
        };
        for reason in reasons {
            assert!(finding.message.contains(reason), "{host}: {finding:?}");
        }
        finding.clone()
    };
    let finding = refused(run("check", true));
    // The Mac builder checks for macOS before reading the app.
    if host != "macos" || cfg!(target_os = "macos") {
        let built = refused(run("build", true));
        assert_eq!(built.message, finding.message);
        assert_eq!(built.range, finding.range);
        assert_eq!(built.related, finding.related);
        if host == "macos" {
            let planned = refused(crate::run(
                &[
                    "build".into(),
                    host.into(),
                    "--plan".into(),
                    "--release".into(),
                ],
                app.path(),
            ));
            assert_eq!(planned.message, finding.message);
            assert_eq!(planned.range, finding.range);
        }
    }
    let sites = finding
        .range
        .iter()
        .chain(finding.related.iter().map(|r| &r.range));
    let actual: Vec<_> = sites
        .map(|range| {
            assert_eq!(range.file, "app.contract");
            range.line
        })
        .collect();
    assert_eq!(actual, lines);
}

#[test]
fn release_refuses_unanswered_mobile_calls() {
    let source = include_str!("../../../apple/tool/tests/unanswered.contract");
    for host in ["ios", "android"] {
        release_refusal(host, source, None, &["board", "nearest", "app.ts"], &[4, 5]);
    }
}

const SOCKET_APP: &str = r#"type Page = { platform: string }
source updates() -> string:
  url "ws://127.0.0.1/updates"
component App:
  resource page = exactPage() as shape Page
  resource value = updates() when page.platform == "ios" as shape string else empty()
  state count = 0
  action record:
    count = count + 1
  view:
    column:
      if page.platform == "ios":
        text `${count} ${value}`
      else:
        Label(show=true)
component Label(show: bool):
  view:
    column:
      if show:
        text "Mac"
      else:
        text "Other"
"#;
const SOCKET_MANIFEST: &str = r#"{"app":{"id":"dev.exact.live","name":"Live"},"grants":["net.websocket ws://127.0.0.1"],"event_streams":{"value":{"on_event":"record"}}}"#;

#[test]
fn release_refuses_a_development_socket() {
    for host in ["ios", "macos"] {
        release_refusal(
            host,
            SOCKET_APP,
            Some(SOCKET_MANIFEST),
            &["needs wss://"],
            &[6],
        );
    }
}

#[test]
fn release_refuses_a_debian_package_without_a_manifest() {
    let supported = cfg!(all(target_os = "linux", target_arch = "x86_64"));
    let reason = if supported {
        "set a unique app id"
    } else {
        "Linux x86-64"
    };
    release_refusal(
        "linux",
        "component App:\n  view:\n    text \"Hello\"\n",
        None,
        &[reason],
        &[],
    );
    let app = tempfile::tempdir().unwrap();
    std::fs::write(app.path().join("app.contract"), "component App:\n  bad").unwrap();
    for verb in ["check", "build"] {
        let out = crate::run(
            &[verb.into(), "linux".into(), "--release".into()],
            app.path(),
        );
        assert_ne!(out.exit_code, 0);
        let message = &out.findings[0].message;
        assert!(!message.contains("set a unique app id"), "{message}");
        assert_eq!(message.contains("Linux x86-64"), !supported, "{message}");
    }
}

#[test]
fn release_compiles_the_production_branch_of_app_ts() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        "component App:\n  resource title = readTitle() as shape string\n  view:\n    text title\n",
    )
    .unwrap();
    std::fs::write(
        app.path().join("app.ts"),
        r#"declare const process: { env: { NODE_ENV: string } };
export function readTitle(): string {
  return process.env.NODE_ENV === "development" ? "Preview" : eval("title");
}"#,
    )
    .unwrap();
    for host in ["ios", "android"] {
        let mut args = vec!["check".into(), host.into()];
        let plain = crate::run(&args, app.path());
        assert_eq!(plain.exit_code, 0, "{host}: {:?}", plain.findings);
        args.push("--release".into());
        let release = crate::run(&args, app.path());
        assert_ne!(release.exit_code, 0, "{host}: {:?}", release.findings);
        assert!(
            release
                .findings
                .iter()
                .any(|f| f.message.contains("refused `eval`")),
            "{host}: {:?}",
            release.findings
        );
    }

    if cfg!(target_os = "macos") {
        let source = SOCKET_APP
            .replace(
                "  state count",
                "  resource title = readTitle() as shape string\n  state count",
            )
            .replace("${count}", "${title} ${count}");
        std::fs::write(app.path().join("app.contract"), source).unwrap();
        std::fs::write(app.path().join("app.json"), SOCKET_MANIFEST).unwrap();
        // Both builds must check app.ts in release mode before they reach the socket.
        for command in [
            "check macos --release",
            "build macos --plan --release",
            "build macos --release",
        ] {
            let args: Vec<_> = command.split_whitespace().map(str::to_owned).collect();
            let out = crate::run(&args, app.path());
            assert_eq!(out.exit_code, 1, "{command}: {:?}", out.findings);
            assert!(
                out.findings[0].message.contains("refused `eval`"),
                "{command}: {:?}",
                out.findings
            );
        }
    }
}

#[test]
fn local_widget_survives_an_unavailable_activity() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(app.path().join("app.json"), r#"{"app":{"name":"Shelf","id":"org.example.shelf"},
      "widgets":[{"kind":"reading","families":["systemSmall"],"component":"Reading",
        "props":"Props","refresh":"values","preview":{"title":"empty"}}],
      "live_activities":[{"kind":"rest","component":"Rest","state":"NextProps","preview":{"set":"One"}}]}"#).unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        r#"type Props = { title: string }
type Entry = { date: number, props: Props }
type Note = { id: string, title: string, updatedAt: number }
collection notes: Note key id origin:
  order (updatedAt desc)
component App:
  state label = "First"
  derive values = [Entry(date=1, props=Props(title=label))]
  view:
    list virtualized=true height=384 estimated-item-height=48:
      for n in notes:
        text n.title
component Reading:
  props:
    title: string
  view:
    text title
type NextProps = { set: string }
"#
        .to_owned()
            + REST,
    )
    .unwrap();
    let result = crate::run(&["check".into(), "ios".into()], app.path());
    assert!(
        matches!(&result.findings[..], [one] if one.message.contains("live activity rest")),
        "{:?}",
        result.findings
    );
}

#[test]
fn native_hosts_accept_fixed_and_computed_touch_callout() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        r#"component App:
  state on = false
  view:
    column -webkit-touch-callout="none":
      text "Hold" -webkit-touch-callout=(on ? "none" : "default")
"#,
    )
    .unwrap();
    for host in ["ios", "macos", "android", "linux", "windows"] {
        let out = crate::run(&["check".into(), host.into()], app.path());
        assert!(out.findings.is_empty(), "{host} {:?}", out.findings);
    }
}

#[test]
fn restart_session_needs_a_presenter_that_can_replace_the_session() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"org.example.restart","name":"Restart"},"host":{"web":{}}}"#,
    )
    .unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        r#"routes nav:
  home "/" render=build
  login "/login" render=build
component App:
  action leave:
    restartSession(path("login"))
  view:
    button "Leave" press=leave
"#,
    )
    .unwrap();
    for host in crate::operation("check").unwrap().hosts {
        // A tvOS app shows a game, and the check refuses this page before its action.
        if *host == "tvos" {
            continue;
        }
        let out = crate::run(&["check".into(), host.to_string()], app.path());
        if matches!(*host, "ios" | "macos") {
            assert!(out.findings.is_empty(), "{host}: {:?}", out.findings);
            continue;
        }
        let [issue] = out.findings.as_slice() else {
            panic!("{host}: {:?}", out.findings)
        };
        assert!(
            issue.message.contains("restartSession"),
            "{host}: {issue:?}"
        );
        assert!(
            issue.message.contains("close and reopen"),
            "{host}: {issue:?}"
        );
        assert!(!issue.message.contains("other hosts"), "{host}: {issue:?}");
    }
}

#[test]
fn web_jobs_reaches_each_admission_and_retry() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let mut source = String::from(
        r#"font "Book":
  400 = "assets/Regular.ttf"
  500 = "assets/Medium.ttf"
  700 = "assets/Bold.ttf"
routes nav:
  home "/" render=build
"#,
    );
    for n in 0..20 {
        source += &format!("  page{n} \"/p{n}\" render=build\n");
    }
    source += r#"  notfound render=build
component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=top(nav).id.toString() navigate=follow:
      text "Book" font-family="Book"
"#;
    let entry = root.join("app.contract");
    std::fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"dev.exact.test","name":"Test"}}"#,
    )
    .unwrap();
    std::fs::create_dir(root.join("assets")).unwrap();
    let square = include_bytes!("../../../layout/corpus/data/flow-square.ttf");
    for name in ["Regular", "Medium", "Bold"] {
        std::fs::write(root.join(format!("assets/{name}.ttf")), square).unwrap();
    }
    let argv = ["check", "web", "app.contract", "--jobs", "2"].map(String::from);
    let (_, request) = crate::parse::parse(&crate::grammar(), &argv, root).unwrap();
    let check = |source: &str, expected: &[(&str, usize)]| {
        std::fs::write(&entry, source).unwrap();
        let counts = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let jobs = exact_static_web::CheckJobs {
            counts: Some(counts.clone()),
            ..Default::default()
        };
        let findings = check_web(&request, &entry, &mut contract::CompileSession::new(), jobs);
        assert!(findings.is_empty(), "{findings:?}");
        assert_eq!(counts.lock().unwrap().as_slice(), expected);
    };
    // The small release retries without splitting and reuses its encoded faces.
    // The development pages follow.
    let encode = ("encode", 2);
    let project = ("project", 2);
    check(&source, &[encode, project, project, encode, project]);

    // With an omitted arm each pass checks the unpruned page too.
    source += r#"      Notice(shown=false)
component Notice(shown: bool):
  view:
    column:
      text "N"
      if shown:
        text "Shown"
"#;
    check(&source, &[encode, encode, encode, project, encode, project]);
}

#[test]
fn apple_bakes_shader_canvases_in_standalone_apps() {
    let app = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
    std::fs::create_dir(app.path().join("assets")).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"org.example.fog","name":"Fog"},"packages":["@exact/shader"]}"#,
    );
    write(
        "app.contract",
        r#"use shader from "@exact/shader"
component Fog:
  view:
    canvas surface=shader(src="assets/fog.wgsl",renderScale=0.5) width=200 height=100 aria-hidden=true
"#,
    );
    let fixture = "struct U { resolution: vec2f }\n@group(0) @binding(0) var<uniform> u: U;\n@fragment fn fog(@builtin(position) p: vec4f) -> @location(0) vec4f { return vec4f(p.xy/u.resolution,0,1); }";
    let run = |args: &str| {
        crate::run(
            &args
                .split_whitespace()
                .map(str::to_string)
                .collect::<Vec<_>>(),
            app.path(),
        )
    };
    write("assets/fog.wgsl", fixture);
    let plan = run("build ios --plan --sdk simulator");
    assert_eq!(
        plan.result["build_mode"], "local-xcode",
        "{:?}",
        plan.findings
    );
    let refuses = |cmd: &str, reason: &str| {
        let out = run(cmd);
        assert_eq!(out.exit_code, 1, "{cmd}: {:?}", out.findings);
        assert!(
            out.findings.iter().any(|f| f.message.contains(reason)),
            "{cmd}: {:?}",
            out.findings
        );
    };
    let pack = "host packs need a single Core archive";
    refuses("build macos --plan --host-pack pack", pack);
    if cfg!(target_os = "macos") {
        refuses("build macos --host-pack pack", pack);
    }
    for host in ["ios", "macos"] {
        let check = |file: &str| {
            write("assets/fog.wgsl", file);
            run(&format!("check {host}")).findings
        };
        let good = check(fixture);
        assert!(good.is_empty(), "{host}: {good:?}");
        let moving = check(&fixture.replace("resolution: ", "time: f32, resolution: "));
        assert!(moving.is_empty(), "{host}: {moving:?}");
        let missing = check(&fixture.replace("resolution: ", "level: f32, resolution: "));
        assert!(
            missing.iter().any(|f| f.message.contains("level")),
            "{host}: {missing:?}"
        );
    }
    write("assets/fog.wgsl", fixture);
    write(
        "app.json",
        r#"{"app":{"id":"org.example.fog","name":"Fog"},"packages":["@exact/shader"],"grants":["fs.read app:/data"]}"#,
    );
    write(
        "app.contract",
        r#"use shader from "@exact/shader"
component App:
  action show:
    showFile("app:/data/plan.pdf")
  view:
    column:
      canvas surface=shader(src="assets/fog.wgsl") width=80 height=40 aria-hidden=true
      button "Show" press=show
"#,
    );
    for cmd in ["check macos", "build macos --plan"] {
        refuses(cmd, "`showFile`");
    }
    if cfg!(target_os = "macos") {
        refuses("build macos", "`showFile`");
    }
    // The window of an iOS app keeps its own features beside a shader canvas.
    for cmd in ["check ios", "build ios --plan"] {
        let out = run(cmd);
        assert_eq!(out.exit_code, 0, "{cmd}: {:?}", out.findings);
    }
}

#[test]
fn windows_checks_and_builds_refuse_the_same_resources() {
    let run = |command: &str, version: &str, icon: &str| {
        run_with_manifest(
            command,
            Some(json!({
                "app": {"id": "org.example.meter", "name": "Meter", "version": version},
                "icons": [{"src": icon}]
            })),
        )
    };
    for command in [
        "check windows",
        "build windows --plan",
        "build windows --release --plan",
    ] {
        let out = run(command, "65535.2.3", "icon.png");
        assert_eq!(out.exit_code, 0, "{command}: {:?}", out.findings);
        let out = run(command, "65536.2.3", "missing.png");
        assert_eq!(out.exit_code, 1, "{command}");
        for field in ["app.version", "missing.png"] {
            let named = out.findings.iter().any(|f| f.message.contains(field));
            assert!(named, "{command}: {field}: {:?}", out.findings);
        }
    }
}

#[test]
fn windows_warns_when_no_icon_is_square() {
    let app = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
    write("app.contract", "component App:\n  view:\n    text \"Hi\"\n");
    write(
        "app.json",
        r#"{"app":{"id":"org.example.meter","name":"Meter"},"icons":[{"src":"wide.png"}]}"#,
    );
    let picture = std::fs::File::create(app.path().join("wide.png")).unwrap();
    let mut picture = png::Encoder::new(picture, 2, 1).write_header().unwrap();
    picture.write_image_data(&[0, 0]).unwrap();
    picture.finish().unwrap();
    for command in ["check windows", "build windows --release --plan"] {
        let argv: Vec<_> = command.split_whitespace().map(String::from).collect();
        let out = crate::run(&argv, app.path());
        assert_eq!(out.exit_code, 0, "{command}: {:?}", out.findings);
        let [warning] = &out.findings[..] else {
            panic!("{command}: {:?}", out.findings);
        };
        assert!(warning.message.contains("square PNG"), "{warning:?}");
    }
}

#[test]
fn locale_follows_the_target_even_when_the_development_cache_is_warm() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        "component App:\n  resource title = region() as shape string\n  view:\n    text title\n",
    )
    .unwrap();
    std::fs::write(
        app.path().join("app.ts"),
        "export function region() { return new Intl.Locale('ja').maximize().region ?? '' }",
    )
    .unwrap();
    let check = |host: &str| crate::run(&["check".into(), host.into()], app.path());
    let ios = check("ios");
    assert_eq!(ios.exit_code, 0, "{:?}", ios.findings);
    let android = check("android");
    assert_ne!(android.exit_code, 0);
    assert!(android
        .findings
        .iter()
        .any(|f| f.message.contains("Intl.Locale")));
}
