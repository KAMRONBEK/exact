//! A share reaches the app as a route (LLP 1172.016 E1, E10).
use super::*;
use exact_apple_stamp::plist::{share_group, Entitlements, PlistOptions};
use serde_json::{json, Value};

pub(super) const EXTENSION: &str = "PlugIns/ExactShare.appex";

/// The parts of a share, in the order that apple/share/Page.swift writes them.
const PARTS: [&str; 3] = ["url", "title", "text"];

fn parameter(target: &Value, part: &str) -> Option<String> {
    let name = target["params"][part].as_str()?;
    Some(exact_core_route::encode_uri_component(name))
}

/// The parts that Page.swift takes, or none for an app that takes text alone. With parts, the
/// extension also takes a link, and runs Page.js in the page that a reader shares.
fn parts(target: &Value) -> Vec<&'static str> {
    let named = PARTS
        .into_iter()
        .filter(|p| target["params"][p].is_string());
    let parts: Vec<_> = named.collect();
    if parts == ["text"] {
        vec![]
    } else {
        parts
    }
}

pub(crate) fn check(
    manifest: &Value,
    plan: &exact_plan::Plan,
    standalone: bool,
) -> std::result::Result<(), String> {
    let_or_return!(Some(target) = manifest.get("share_target") => Ok(()));
    let refuse = |why: &str| {
        format!(
            "The iOS share extension needs {why}. \
             Remove `share_target` from app.json to build the app alone."
        )
    };
    reject_if!(!standalone || publication::supports_multiple_scenes(plan) =>
        refuse("a standalone, single-window app without collections, Canvas drawers or worlds"));
    let action = target["action"].as_str().unwrap_or_default();
    reject_if!(!action.starts_with('/') || action.starts_with("//") ||
        action.contains(['?', '#', '\\']) || action.chars().any(char::is_control) =>
        refuse("a local share_target.action path without a query or fragment"));
    let params = target["params"].as_object();
    reject_if!(target.get("method").is_some_and(|m| m != "GET")
        || target.get("enctype").is_some_and(|e| e != "application/x-www-form-urlencoded")
        || target.get("apple").is_some()
        || !params.is_some_and(|p| !p.is_empty() && p.iter().all(|(part, name)| {
            PARTS.contains(&part.as_str()) && name.as_str().is_some_and(|n| !n.is_empty())
        })) =>
        refuse("GET with only url, title or text in share_target.params and no share_target.apple overrides"));
    let named: Vec<_> = params.into_iter().flatten().collect();
    reject_if!(named.iter().map(|(_, name)| name.as_str()).collect::<std::collections::BTreeSet<_>>().len() < named.len() =>
        refuse("a different query parameter for each name in share_target.params"));
    reject_if!(exact_core_route::route_table(plan).matches_pattern(action).is_none() =>
        refuse("a share_target.action that matches a declared route and its published pages"));
    for (part, name) in named {
        let probe = format!("{action}?{}=a%2Bb", parameter(target, part).unwrap());
        exact_core_route::canonical_url(plan, Some(&probe)).map_err(|e| {
            refuse(&format!(
                "a {part} query parameter on {action}. Read searchParam(top(nav), {name}) on that route. {e}"
            ))
        })?;
    }
    Ok(())
}

pub(super) fn link(manifest: &Value, id: &str, registry: &mut String, sources: &mut Vec<PathBuf>) {
    let_or_return!(Some(target) = manifest.get("share_target") => ());
    sources.group("share", &["Inbox", "Receive"]);
    let mut prefix = target["action"].as_str().unwrap().to_owned();
    if parts(target).is_empty() {
        prefix += &format!("?{}=", parameter(target, "text").unwrap());
    } else {
        sources.group("share", &["Query"]);
        let names = PARTS.map(|part| parameter(target, part).unwrap_or_default());
        *registry += &format!("let shareNames = {names:?}\n");
    }
    *registry += &format!(
        "let shareGroup = {:?}\nlet sharePrefix = {prefix:?}\n",
        share_group(id),
    );
}

pub(super) fn info(target: &Value, opts: &PlistOptions, app: &Entitlements) -> Value {
    let parts = parts(target);
    let mut rule = json!({});
    if parts.is_empty() || parts.contains(&"text") {
        rule["NSExtensionActivationSupportsText"] = true.into();
    }
    if !parts.is_empty() {
        rule["NSExtensionActivationSupportsWebURLWithMaxCount"] = 1.into();
        rule["NSExtensionActivationSupportsWebPageWithMaxCount"] = 1.into();
    }
    let mut info = json!({
        "CFBundleIdentifier": format!("{}.share", opts.bundle_id),
        "CFBundleName": "ExactShare",
        "CFBundleDisplayName": opts.display_name.as_ref().unwrap_or(&opts.bundle_name),
        "CFBundlePackageType": "XPC!",
        "CFBundleExecutable": "ExactShare",
        "CFBundleShortVersionString": opts.short_version,
        "CFBundleVersion": opts.build_version,
        "MinimumOSVersion": opts.minimum_os,
        "UIDeviceFamily": opts.device_family,
        "ExactShareGroup": app.application_groups[0],
        "NSExtension": {
            "NSExtensionPointIdentifier": "com.apple.share-services",
            "NSExtensionPrincipalClass": "ExactShare.Controller",
            "NSExtensionAttributes": {"NSExtensionActivationRule": rule}
        }
    });
    if !parts.is_empty() {
        info["ExactShareParts"] = json!(parts);
        info["NSExtension"]["NSExtensionAttributes"]["NSExtensionJavaScriptPreprocessingFile"] =
            "Page".into();
    }
    info
}

pub(super) fn package(
    ctx: &swift_link::SwiftLinkInputs<'_>,
    opts: &PlistOptions,
    app: &Entitlements,
) -> Result<()> {
    let bundle = ctx.bundle.join(EXTENSION);
    fs::create_dir_all(&bundle)?;
    let target = &ctx.manifest.json["share_target"];
    let info = info(target, opts, app);
    let plist = bundle.join("Info.plist");
    fs::write(&plist, serde_json::to_vec(&info).unwrap())?;
    run(
        "/usr/bin/plutil",
        &strings(&["-convert", "binary1", &plist.display().to_string()]),
    )?;
    let mut args = swift_link::optimized_module("ExactShare", "5", ctx.sdk, ctx.triple);
    source_paths(&mut args, ctx.swift_cache_root, ctx.sdk);
    args.extend(strings(&[
        "-application-extension",
        "-emit-executable",
        "-Xlinker",
        "-e",
        "-Xlinker",
        "_NSExtensionMain",
    ]));
    let mut files = vec!["Inbox", "Controller"];
    if !parts(target).is_empty() {
        fs::copy(root().join("apple/share/Page.js"), bundle.join("Page.js"))?;
        files.extend(["Page", "Parts"]);
    }
    let executable = bundle.join("ExactShare");
    for file in files {
        args.push(
            root()
                .join(format!("apple/share/{file}.swift"))
                .display()
                .to_string(),
        );
    }
    args.extend(["-o".into(), executable.display().to_string()]);
    let simulator = ctx.options.simulator;
    let extension = app.share_extension();
    let sections = swift_link::entitle_simulator(&mut args, &bundle, simulator, &extension)?;
    run_swift(&args, ctx.swift_cache_root)?;
    sections.remove()?;
    run(
        "xcrun",
        &strings(&["strip", &executable.display().to_string()]),
    )?;
    if simulator {
        publication::sign_simulator(&bundle)?;
    }
    Ok(())
}

pub(super) fn signing_inputs(
    out: &Path,
    app: &Entitlements,
) -> Result<BTreeMap<PathBuf, Entitlements>> {
    let mut extensions = BTreeMap::new();
    let file = out.join("share-entitlements.plist");
    if !app.application_groups.is_empty() {
        let extension = app.share_extension();
        fs::write(file, extension.plist(false))?;
        extensions.insert(EXTENSION.into(), extension);
    } else if file.try_exists()? {
        fs::remove_file(file)?;
    }
    Ok(extensions)
}
