use super::*;
use exact_apple_stamp::classify::STANDALONE_BUILD;

pub(super) fn is_standalone(request: &Request, host: &str) -> bool {
    matches!(host, "ios" | "macos" | "preview")
        && request
            .args
            .get("host-pack")
            .and_then(|_| request.string("host-pack"))
            .is_none()
        && request.flags.get("export-host-pack") != Some(&true)
        && request.flags.get("allow-unpinned-host-pack") != Some(&true)
        && std::env::var_os("EXACT_TOOLCHAIN_ROOT").is_none()
}

pub(super) fn check_standalone(
    request: &Request,
    host: &str,
    plan: &exact_plan::Plan,
    map: &contract::SourceMap,
    bundles: &mut Option<exact_apple_tool::build::extensions::Bundles>,
) -> Result<Option<Diagnostic>, String> {
    let arg = |name| request.args.get(name).and_then(|_| request.string(name));
    // A check that names no host pack also serves the store build of such an app.
    let linked = request.verb == "build" || arg("host-pack").is_some();
    let lists = |m: &contract::Manifest, key: &str| m.json[key].get(0).is_some();
    let bundle = |m: &contract::Manifest| m.json.pointer("/host/ios/widgetBundle").is_some();
    let flag = |name| request.flags.get(name) == Some(&true);
    let standalone = is_standalone(request, host);
    if host == "ios" && linked && !standalone && exact_core_plan::host_facts::reads_frames(plan) {
        return Err(
            "`exactFrames()` needs a window counter. Build from source without a host pack.".into(),
        );
    }
    let release = flag("release");
    let direct = direct_profile(request);
    let profile = arg("profile").unwrap_or("direct");
    let store_input = arg("store-input").is_some();
    let signed = arg("sign-identity").is_some();
    let direct_source_ios = standalone && direct;
    let source_ios =
        standalone && matches!(profile, "direct" | "app-drop" | "app-store") || store_input;
    let device_build = flag("unsigned") || signed;
    let prebuilt = |name: &str| {
        format!("{name} needs a standalone iOS development build with the direct profile. Omit host packs and build from source. {STANDALONE_BUILD}")
    };
    if matches!(host, "ios" | "macos")
        && exact_apple_tool::build::has_shader(plan)
        && (!standalone && !store_input || host == "ios" && !source_ios)
    {
        return Err(format!("@exact/shader needs a standalone {host} build. Build from a checkout with Xcode and omit host pack options."));
    }
    if host == "ios" && linked && !release && !direct_source_ios && uses_swift_provider(plan) {
        if let Some(key) = map
            .admitted_manifest()
            .and_then(|(m, _)| m.rust_drawing_keys().next())
        {
            return Err(prebuilt(&format!("A Swift provider alongside `{key}`")));
        }
    }
    let root = map.compiled_app_root();
    let products = match request.args.get("extension-product") {
        Some(Some(exact_op::Arg::Strings(values))) => values.as_slice(),
        _ => &[],
    };
    if !products.is_empty()
        && (!standalone
            || store_input
            || !map
                .admitted_manifest()
                .is_some_and(|(m, _)| m.json.pointer("/host/ios/extensions").is_some()))
    {
        return Err("Declare host.ios.extensions and use --extension-product with a standalone iOS build from source.".into());
    }
    if let Some((manifest, _)) = map.admitted_manifest().filter(|_| host == "ios") {
        use exact_apple_stamp::{plist, SdkTarget};
        use exact_apple_tool::build::extensions;
        if request.verb == "build" {
            manifest.admit_watch_build()?;
        }
        let has_products = manifest.json.pointer("/host/ios/extensions").is_some();
        if has_products && !source_ios {
            return Err(format!("host.ios.extensions needs a standalone iOS build. Omit host packs. {STANDALONE_BUILD}"));
        }
        let report = request.verb == "check" || flag("plan") || extensions::scoped_groups(manifest);
        if has_products || report {
            let sdk = if has_products && request.verb == "build" && direct && !store_input {
                exact_apple_stamp::classify::standalone_sdk(arg("sdk"), device_build)?
            } else {
                let default = if arg("host-pack").is_some()
                    || store_input
                    || matches!(profile, "app-drop" | "app-store")
                {
                    "device"
                } else {
                    "simulator"
                };
                SdkTarget::parse(arg("sdk").unwrap_or(default)).map_err(|e| e.message)?
            };
            let id = arg("bundle-id")
                .or_else(|| plist::bundle_id_override(manifest))
                .unwrap_or(&manifest.id);
            let compiled = if has_products {
                let id = plist::declared_bundle_id(manifest)
                    .ok_or("Set app.id before using host.ios.extensions.")?;
                extensions::check(
                    root,
                    manifest,
                    id,
                    sdk == SdkTarget::Simulator,
                    (request.verb != "check").then_some(products),
                )
                .map_err(|e| e.to_string())?
            } else {
                Vec::new()
            };
            if report {
                let alarm = exact_module_schema::local::alarm_countdown(root, plan)?;
                *bundles = Some(extensions::Bundles::new(
                    manifest,
                    id,
                    sdk,
                    compiled,
                    alarm,
                    plan,
                    map.collection_source().is_some(),
                ));
            }
        }
    }
    use exact_apple_tool::build::app_code;
    if app_code::file(root, exact_library_build::Host::for_target(Some(host))).is_some() {
        if host == "ios" {
            let lang = app_code::detect_all_for(root, app_code::Host::Ios)?[0].0;
            if !source_ios {
                return Err(app_code::ios_standalone(lang.file_name()));
            }
            if request.verb == "build" && !cfg!(windows) && direct && !store_input {
                exact_apple_stamp::classify::standalone_sdk(arg("sdk"), device_build)?;
            }
        }
        if host == "macos" {
            let lang = app_code::detect_all_for(root, app_code::Host::Macos)?[0].0;
            if !standalone {
                return Err(app_code::standalone(lang.file_name()));
            }
        }
    }
    if matches!(host, "ios" | "macos") && exact_core_plan::has_app_sources(plan) {
        if let Some((manifest, _)) = map
            .admitted_manifest()
            .filter(|(m, _)| exact_apple_tool::build::queries::package(root, m).is_some())
        {
            if host == "ios" && !source_ios {
                return Err(format!(
                    "{} {STANDALONE_BUILD}",
                    exact_apple_tool::build::queries::IOS_STANDALONE
                ));
            }
            if host == "macos" && !standalone && manifest.json["host"]["macos"]["store"] != true {
                return Err(exact_apple_tool::build::queries::MAC_STANDALONE.into());
            }
        }
    }
    if matches!(host, "ios" | "macos") {
        if let Some((manifest, _)) = map
            .admitted_manifest()
            .filter(|(m, _)| m.lists_package(exact_module_schema::local::SIGN_IN))
        {
            let id = match (arg("bundle-id"), host) {
                (Some(id), _) => id.to_owned(),
                (_, "ios") => exact_apple_stamp::plist::declared_bundle_id(manifest)
                    .unwrap_or(&manifest.id)
                    .to_owned(),
                _ => exact_macos::MacosAppConfig::load(root)?.bundle_id,
            };
            exact_module_schema::local::check_apple_client(plan, &manifest.json, &id)?;
        }
    }
    let keeps = host == "ios" && exact_apple_tool::build::keeps_secrets(root);
    if keeps {
        let named = map.admitted_manifest().map(|(manifest, _)| manifest);
        exact_apple_tool::build::check_secret_owner(named.unwrap_or(&Default::default()))?;
    }
    if host == "android" && exact_apple_tool::build::keeps_secrets(root) {
        exact_android_tool::check_secret_owner(map.admitted_manifest().map(|(m, _)| &m.json))?;
    }
    let Some((manifest, _)) = map.admitted_manifest().filter(|(m, _)| {
        m.json.get("controls").is_some()
            || !m.data_actor().is_empty()
            || m.frame_health_core()
            || m.json.get("share_target").is_some()
            || keeps
            || (host == "ios"
                && (m.json.get("watch").is_some()
                    || (linked
                        && (m.json.get("auth").is_some()
                            || m.json.get("event_streams").is_some()
                            || m.launch_needs_standalone()
                            || m.handles_background_url_sessions()
                            || m.maps_spotlight()
                            || lists(m, "widgets")
                            || lists(m, "live_activities")
                            || bundle(m)))))
    }) else {
        return Ok(None);
    };
    if manifest.json.get("controls").is_some()
        && host != "preview"
        && (host != "ios" || !direct_source_ios || release)
    {
        return Err(format!("Remove controls for this host or profile. Use a standalone iOS development build from source with the direct profile. {STANDALONE_BUILD}"));
    }
    if host == "ios" && !release && !direct_source_ios {
        // The prebuilt hosts link none of these features.
        let mut features = [
            ("exact:secrets", keeps),
            ("auth", manifest.json.get("auth").is_some()),
            (
                "event_streams",
                manifest.json.get("event_streams").is_some(),
            ),
            ("share_target", manifest.json.get("share_target").is_some()),
            ("widgets", lists(manifest, "widgets")),
            ("live_activities", lists(manifest, "live_activities")),
            ("host.ios.widgetBundle", bundle(manifest)),
            ("background_tasks", manifest.launch_needs_standalone()),
            (
                exact_module_schema::local::BACKGROUND_URL_SESSION,
                manifest.handles_background_url_sessions(),
            ),
            (
                exact_module_schema::local::SPOTLIGHT,
                manifest.maps_spotlight(),
            ),
        ]
        .into_iter();
        if let Some((name, _)) = features.find(|(_, used)| *used) {
            return Err(prebuilt(name));
        }
    }
    if host == "ios" && manifest.json.get("share_target").is_some() {
        exact_apple_tool::build::check_share_handler(
            &manifest.json,
            map,
            (request.verb == "check").then_some(plan),
            !release,
        )?;
    }
    if host == "ios" && !release && manifest.json.get("watch").is_some() {
        if !standalone || !direct {
            return Err("The iPhone app embeds its watch app only in a build from an Exact checkout. Run `exact build ios` there with the direct profile and no host pack, or remove `watch` from app.json.".into());
        }
        manifest.admit_watch_sync(map.collection_source().is_some())?;
        if arg("sign-identity").is_some() {
            let id = exact_apple_stamp::plist::bundle_id_override(manifest).unwrap_or(&manifest.id);
            let watch = manifest.watch_bundle_id(id);
            return Err(format!("The watch app `{watch}` needs its own provisioning profile, and local signing covers only iOS bundles. Run `exact build ios --sdk device --unsigned`. Sign `Watch/<Name>.app` with its profile and watch-entitlements.plist, then sign the iPhone app."));
        }
    }
    if host == "android" && !manifest.data_actor().is_empty() {
        if cfg!(windows)
            || std::env::var_os("EXACT_TOOLCHAIN_ROOT").is_some()
            || arg("host-pack").is_some()
            || flag("export-host-pack")
            || profile.eq_ignore_ascii_case("play")
        {
            return Err("Android dataActor requires a standalone APK. Run `exact build android` from a source checkout on macOS or Linux without a host pack or the Play profile, or remove dataActor from app.json.".into());
        }
        let module = exact_apple_tool::build::actor::check_android_module(plan, map, release)?;
        if let Some(module) = module {
            exact_android_tool::data_actor::admit(root, &module, !release)?;
        }
    } else if host != "linux" {
        let mac_release =
            host == "macos" && release && (direct || profile.eq_ignore_ascii_case("app-store"));
        let ios_profile = host == "ios" && source_ios;
        manifest.admit_data_actor(standalone, mac_release || ios_profile || !release && direct)?;
    }
    manifest
        .admit_frame_health_host(host == "ios" && direct_source_ios)
        .map_err(|why| format!("{why} {STANDALONE_BUILD}"))?;
    if host == "ios" {
        let windows_build = cfg!(windows) && request.verb == "build";
        if !windows_build && !release && direct {
            exact_apple_stamp::classify::standalone_sdk(arg("sdk"), device_build)?;
        }
        let actor = !manifest.data_actor().is_empty();
        // Collection checks skip `app_module`. Check their compiled grants here too.
        let check_collection = request.verb == "check" && map.collection_source().is_some();
        let kept = keeps
            && (!root.join("app.ts").is_file()
                || (flag("plan") || check_collection)
                    && exact_js_ts_build::Tools::resolve().is_ok());
        if kept || actor && (!windows_build || flag("plan")) {
            if let Err(why) = admit::check_module(plan, map, release, bundles.as_mut()) {
                if windows_build && why.starts_with("app.ts [contract-ts-tools-missing]:") {
                    return Ok(Some(Diagnostic::new(ids::CHECK_FINDING, why)));
                }
                return Err(why);
            }
        }
    }
    Ok(None)
}
