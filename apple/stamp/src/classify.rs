//! Zero-subprocess in-process iOS stampability classifier (`exact build ios --plan`,
//! `LLP 1242` D4, `LLP 1172.010` Q1).

use crate::fs_confined::sorted_entries;
use crate::host_manifest::{sha256_hex, HostPackManifest, HostPartPin, HostTemplate};
use crate::manifest_impact::{self, ManifestImpact};
use crate::plist::{
    derive_plan_grants, options_from_manifest, render_privacy_manifest, requires_healthkit,
    strings, BundleOverrides, Entitlements, PlistOptions, APPLE_SIGN_IN,
};
use crate::{Flavor, SdkTarget, StampError};
use contract::PortCompiled;
use exact_core_plan::{
    node_bindings, AdmissionHost, BindingKey, ComponentCache, Mounts, StyleOptOuts,
};
use exact_module_schema::closure::{
    check_ota_containment, ArtifactKind, ArtifactSurfaceSet, SurfaceEntry,
};
use exact_module_schema::{local, GrantSpec};
use exact_plan::{BindingKind, BindingsRow, NodesId, NodesRow, Plan};
use exact_schema::StyleId;
use exact_toolchain_api::{plan_ios_build_mode, HostBuildMode};
pub use exact_toolchain_api::{HostEnvironment, Target};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeReason {
    pub kind: String,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

pub fn standalone_sdk(sdk: Option<&str>, unsigned: bool) -> Result<SdkTarget, String> {
    let sdk = SdkTarget::parse(sdk.unwrap_or("simulator")).map_err(|e| e.message)?;
    if (sdk == SdkTarget::Device) != unsigned {
        return Err("For a standalone build use `exact build ios --sdk simulator` or `exact build ios --sdk device --unsigned` and sign the device bundle separately.".into());
    }
    Ok(sdk)
}

/// The standalone linker uses the manifest's identity and leaves device signing to the caller.
pub fn standalone_plan(
    request: &exact_op::Request,
) -> Result<(SdkTarget, exact_op::Outcome), String> {
    let sdk = standalone_sdk(request.string("sdk"), request.flag("unsigned"))?;
    if [
        "bundle-id",
        "version",
        "build-number",
        "sign-identity",
        "store-input",
        "expect",
        "notary-profile",
    ]
    .iter()
    .any(|key| request.arg(key).is_some())
        || request.flag("dmg")
    {
        return Err("Standalone builds use the app.json identity. Run `exact build ios --sdk simulator` or `exact build ios --sdk device --unsigned` and sign the device bundle separately.".into());
    }
    let mut result = serde_json::json!({
        "target":"ios","release":false,"profile":"direct","flavor":"development","sdk":sdk.as_str(),
        "build_mode":"local-xcode","stampable":false,"distributable":false,
        "permits_native_code_ota":false,"privacy_manifest":null,"symbol_archive":null
    });
    if request.flag("plan") {
        result["state"] = serde_json::json!("prepared");
    }
    let text = format!(
        "Link a standalone {} development bundle locally with Xcode.",
        sdk.as_str()
    );
    Ok((sdk, exact_op::Outcome::new(result, text)))
}

fn push(
    out: &mut Vec<NativeReason>,
    kind: &str,
    detail: impl Into<String>,
    path: Option<&str>,
    key: Option<String>,
) {
    out.push(NativeReason {
        kind: kind.into(),
        detail: detail.into(),
        path: path.map(str::to_string),
        key,
    });
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassifiedHost {
    pub part: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part_sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part_bytes: Option<u64>,
    pub host_id: String,
    pub engine: String,
    pub style_column: String,
    pub host_digest: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub core_admission_digest: Option<String>,
    pub commit: String,
    pub target: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanClassification {
    pub flavor: Flavor,
    pub sdk: SdkTarget,
    pub stampable: bool,
    pub module_link: bool,
    pub build_mode: Option<HostBuildMode>,
    pub plan_digest: String,
    pub host: Option<ClassifiedHost>,
    pub native_reasons: Vec<NativeReason>,
    pub grants: Vec<String>,
    pub entitlements: String,
    pub privacy_manifest: String,
    pub symbol_archive: Option<String>,
}

#[derive(Clone, Copy)]
pub struct DevelopmentHost<'a> {
    pub manifest: &'a HostPackManifest,
    pub part_pin: Option<&'a HostPartPin>,
}

pub struct ClassifyRequest<'a> {
    pub app_dir: &'a Path,
    pub overrides: BundleOverrides<'a>,
    pub sdk: SdkTarget,
    pub host_target: Target,
    pub host_env: HostEnvironment,
    /// A release links its own host and has no development template.
    pub development_host: Option<DevelopmentHost<'a>>,
}

pub(crate) struct ClassifiedCompiled {
    pub classification: PlanClassification,
    pub manifest: contract::Manifest,
    pub plan: Plan,
    pub plan_bytes: Vec<u8>,
    pub plist: PlistOptions,
    pub entitlements: Entitlements,
    pub map: contract::SourceMap,
}

/// A Simulator template cannot add entitlement sections after linking.
pub fn simulator_link_fields(
    manifest: &contract::Manifest,
) -> impl Iterator<Item = (&'static str, &'static str)> + '_ {
    [
        ("associatedDomains", "associated_domains_unlinked"),
        ("keychainGroups", "keychain_groups_unlinked"),
    ]
    .into_iter()
    .filter(|(key, _)| manifest.json["host"]["ios"][key].get(0).is_some())
}

pub fn classify(req: &ClassifyRequest<'_>) -> Result<PlanClassification, StampError> {
    classify_with_manifest(req).map(|(classification, _)| classification)
}

/// Let the source builder check native inputs against the same manifest as the stamp plan.
pub fn classify_with_manifest(
    req: &ClassifyRequest<'_>,
) -> Result<(PlanClassification, contract::Manifest), StampError> {
    let compiled = classify_and_compile(req)?;
    Ok((compiled.classification, compiled.manifest))
}

/// A second session owner could replace the call's play-and-record category.
pub fn check_call_audio(plan: &Plan) -> Result<(), String> {
    let recorder = plan.modules.iter().any(|op| {
        local::provider_interface(plan.str(op.package)) == local::media::PACKAGE_ID
            && matches!(
                plan.str(op.declared),
                local::media::START | local::media::STOP
            )
    });
    let owner = if recorder {
        local::media::PACKAGE_ID
    } else if exact_core_link::plan_uses_video(plan) {
        "UIKit video"
    } else {
        return Ok(());
    };
    Err(format!("{owner} also configures AVAudioSession. Remove it or the provider that requires device.calls."))
}

pub(crate) fn classify_and_compile(
    req: &ClassifyRequest<'_>,
) -> Result<ClassifiedCompiled, StampError> {
    let contract_path = req.app_dir.join("app.contract");
    if !contract_path.is_file() {
        return Err(StampError::new(
            "stamp.no-contract",
            format!("no app.contract found at `{}`", contract_path.display()),
        ));
    }
    let manifest = contract::Manifest::read(req.app_dir)
        .map_err(|e| StampError::new("stamp.manifest-invalid", format!("invalid app.json: {e}")))?;
    manifest
        .admit_data_actor(false, true)
        .map_err(|why| StampError::new("stamp.manifest-invalid", why))?;
    let mut reasons = Vec::new();
    if crate::icons::has_alternates(&manifest.json) {
        crate::icons::catalog(req.app_dir, &manifest.json, false)
            .map_err(|why| StampError::new("stamp.manifest-invalid", why))?;
        if req.development_host.is_some()
            && (req.host_target != Target::MacArm64 || !req.host_env.has_xcode)
        {
            push(
                &mut reasons,
                "icon_compiler_required",
                "Build alternate_icons on macOS with Xcode or remove alternate_icons.",
                Some("app.json"),
                Some("/alternate_icons".into()),
            );
        }
    }
    let compiled = contract::CompileSession::new()
        .compile_path_ported_for_target(&contract_path, "ios")
        .map_err(|errors| {
            let messages = contract::format_compile_errors(&errors);
            StampError::new(
                "stamp.compile-failed",
                format!("Contract compile failed: {messages}"),
            )
        })?;
    let (plan, map, is_collection, account) = match compiled {
        PortCompiled::Ordinary(p, m) => (p, m, false, false),
        PortCompiled::Collection(c) => {
            if req.development_host.is_some() {
                contract_reason(
                    &mut reasons,
                    "origin_collection_unsupported",
                    format!(
                        "prebuilt hosts do not yet carry origin collection `{}`",
                        c.plan.declaration().name
                    ),
                );
            }
            let account = c.plan.account_partition().is_some();
            (c.plan.plan().clone(), c.map, true, account)
        }
    };
    let invalid = |why| StampError::new("stamp.manifest-invalid", why);
    if local::ios_calls_requested(&manifest.json).map_err(invalid)? {
        local::check_ios_calls(req.app_dir, &plan).map_err(invalid)?;
        check_call_audio(&plan).map_err(invalid)?;
    }
    if let Err(errors) = contract::check_plan_target(&plan, "ios", Some(&map), &contract_path) {
        for err in errors {
            contract_reason(&mut reasons, "target_unsupported", err.to_string());
        }
    }
    let writer = crate::clipboard_writer(&plan, &manifest.json);
    if let Err(message) = &writer {
        contract_reason(&mut reasons, "clipboard_writer_invalid", message);
    }
    let plan_bytes = plan.encode();
    let plan_digest = sha256_hex(&plan_bytes);
    let packages = plan.package_extensions();
    let mut stock_copy = false;
    let (host, template, flavor) = if let Some(dev) = req.development_host {
        let template = dev.manifest.select_template(req.sdk)?;
        let unused = unused_local_packages(req.app_dir, &manifest, &packages);
        stock_copy = writer == Ok(true)
            && template.supports_copy_text(req.sdk)
            && packages.is_empty()
            && (unused || manifest.json.get("packages").is_none());
        if writer == Ok(true) && !stock_copy {
            contract_reason(
                &mut reasons,
                "clipboard_writer_unlinked",
                "Use a host with the built-in copyText writer or a per-app link.",
            );
        }
        classify_manifest(
            &manifest,
            template,
            unused,
            plan.router.is_some(),
            stock_copy,
            &mut reasons,
        );
        if req.app_dir.join("delivery.json").is_file() {
            push(
                &mut reasons,
                "ota_store_requires_native_binary",
                "delivery.json selects the signed update runtime, which needs a per-app iOS link",
                Some("delivery.json"),
                None,
            );
        }
        scan_dir(req.app_dir, req.app_dir, template, unused, &mut reasons)?;
        if !is_collection {
            let prior = reasons.len();
            if let Some((full, sites)) = map.unpruned() {
                classify_plan(full, sites, req.app_dir, template, &mut reasons)?;
            }
            if reasons.len() == prior {
                classify_plan(&plan, &map, req.app_dir, template, &mut reasons)?;
            }
        }
        let host = ClassifiedHost {
            part: req.sdk.part_name().into(),
            part_sha256: dev.part_pin.map(|p| p.sha256.clone()),
            part_bytes: dev.part_pin.map(|p| p.archive_bytes),
            host_id: template.id.clone(),
            engine: template.engine.clone(),
            style_column: template.style_column.clone(),
            host_digest: template.executable_sha256.clone(),
            core_admission_digest: template.core_admission_digest.clone(),
            commit: dev.manifest.commit.clone(),
            target: dev.manifest.target.clone(),
        };
        (Some(host), Some(template), Flavor::Development)
    } else {
        push(
            &mut reasons,
            "release_requires_catalogue_link",
            "release builds use per-app dead-stripped catalogue linking (LLP 1242 §1)",
            None,
            None,
        );
        (None, None, Flavor::Release)
    };

    let grants: Vec<String> = derive_plan_grants(&plan).into_iter().collect();
    let grant_refs: Vec<&str> = grants.iter().map(String::as_str).collect();
    let privacy_manifest = render_privacy_manifest(
        &grant_refs,
        template.map_or(&[], |t| t.required_privacy_apis.as_slice()),
    );
    let development = flavor == Flavor::Development;
    let plist = options_from_manifest(
        &manifest,
        req.overrides,
        template.map_or(&manifest.name, |t| &t.executable_name),
        req.development_host.map(|dev| dev.manifest.sdk.clone()),
    )?;
    let local = packages.values().any(|id| id.starts_with("local/"));
    let mut entitlements = Entitlements::new(
        &manifest,
        &plist.bundle_id,
        req.sdk,
        development,
        local || exact_core_link::plan_uses_native_views(&plan),
        account,
    );
    let approved: BTreeSet<_> = strings(&manifest.json["grants"])
        .filter(|g| *g == APPLE_SIGN_IN || requires_healthkit(g))
        .collect();
    if local && !approved.is_empty() {
        for id in packages.values().filter(|id| local::slug(id).is_ok()) {
            let schema = local::interface(req.app_dir, id)
                .map_err(|e| StampError::new("stamp.compile-failed", e))?;
            for grant in schema.slices.iter().flat_map(|s| &s.grants) {
                let GrantSpec::Capability { name } = grant else {
                    continue;
                };
                if !approved.contains(name.as_str()) {
                    continue;
                }
                if name == APPLE_SIGN_IN {
                    entitlements.enable_apple_sign_in();
                } else {
                    entitlements.healthkit = true;
                }
            }
        }
    }
    let mut needs_entitlements = false;
    if development && req.sdk == SdkTarget::Simulator {
        for (field, kind) in simulator_link_fields(&manifest) {
            needs_entitlements = true;
            push(
                &mut reasons,
                kind,
                format!("Use a per-app Simulator link on macOS with Xcode for host.ios.{field}."),
                Some("app.json"),
                Some(format!("/host/ios/{field}")),
            );
        }
    }
    let custom_scheme = development
        && check_protocols(req.app_dir, &manifest, &plan)
            .map_err(|e| StampError::new("stamp.manifest-invalid", e))?;
    let links_writer = writer == Ok(true) && !(stock_copy && reasons.is_empty());
    let needs_link = local || links_writer || needs_entitlements || custom_scheme;
    if let Some(host) = template {
        let full = map.unpruned().map_or(&plan, |(full, _)| full);
        let part = if needs_link { "module SDK" } else { "template" };
        let lacks = |ready| !needs_link.then_some(host.module_readers).unwrap_or(ready);
        let linked = |package, symbol| {
            !needs_link && (host.engine != "core" || host.supports_surface(package, symbol))
        };
        let mut standalone = |kind: &str, feature: &str| {
            let detail =
                format!("The {part} lacks native {feature}. Build a standalone app from source.");
            contract_reason(&mut reasons, kind, detail);
        };
        if exact_core_link::plan_uses_video(full) && !linked("exact/video", "video") {
            standalone("video_unsupported", "video playback");
        }
        if exact_core_link::plan_uses_native_tab_bar(full) && !linked("exact/tab-bar", "tab-bar") {
            standalone("tab_bar_unsupported", "UITabBarController support");
        }
        let mut unsupported = |kind: &str, feature: &str| {
            let detail = format!(
                "The host pack's {part} lacks {feature} support. Update the pack or build from source."
            );
            contract_reason(&mut reasons, kind, detail);
        };
        use exact_plan::EventKind::Scrollend;
        use exact_schema::{safe_area, PropId};
        if lacks(host.scroll_policy) && uses_any_prop(full, &safe_area::SCROLL_PROPERTIES) {
            unsupported("scroll_policy_unlinked", "UIKit scroll policy");
        }
        if lacks(host.view_margins)
            && (uses_any_prop(full, &safe_area::MARGIN_PROPERTIES)
                || uses_any_prop(full, &[PropId::RespectsSystemMinimumLayoutMargins]))
        {
            unsupported("view_margins_unlinked", "UIKit margins");
        }
        if !host.system_bars && system_bars(full) {
            unsupported("system_bars_unlinked", "UIKit system bar");
        }
        if !needs_link && !host.has_vector_reader() && crate::vectors::needed(full) {
            unsupported("svg_vectors_unsupported", "SVG vector");
        }
        // The interim template has always linked these readers.
        if lacks(host.plan_readers || host.engine == "interim") {
            if exact_core_link::plan_uses_dialogs(full) {
                unsupported("dialogs_unsupported", "menu and dialog");
            }
            if exact_core_plan::back_guards_required(full) {
                unsupported("back_guards_unsupported", "navigationBack");
            }
            if uses_any_prop(full, &[PropId::Href]) {
                unsupported("href_unsupported", "link href");
            }
        }
        if needs_link && !host.module_readers {
            if full.handlers.iter().any(|h| h.event == Scrollend) {
                unsupported("scrollend_unsupported", "scrollend");
            }
            if let Some(fetch) = full.fetches.iter().next() {
                let name = full.str(full.source(fetch.source).name);
                unsupported("http_unsupported", &format!("HTTP source `{name}`"));
            }
        }
        if lacks(host.gesture_bridge) && needs_gesture_readers(full) {
            unsupported("gesture_bridge_unsupported", "gesture and layout pan");
        }
        if lacks(host.has_materials()) && exact_core_link::plan_uses_material(full) {
            unsupported("material_unsupported", "UIKit glass and blur");
        }
        if lacks(host.has_image_reader()) && exact_core_link::plan_uses_images(full) {
            unsupported("images_unsupported", "image");
        }
        if lacks(host.has_font_reader())
            && (exact_core_link::plan_uses_custom_fonts(full)
                || !crate::plist::collect_bundled_fonts(req.app_dir, full).is_empty())
        {
            unsupported("custom_fonts_unsupported", "custom font");
        }
    }
    let stampable = development && reasons.is_empty();
    let build_mode =
        plan_ios_build_mode(req.host_target, !development, stampable, req.host_env).ok();
    Ok(ClassifiedCompiled {
        classification: PlanClassification {
            flavor,
            sdk: req.sdk,
            stampable,
            module_link: module_link(
                &plan,
                &reasons,
                needs_link,
                local,
                &packages,
                &manifest.json,
            ),
            build_mode,
            plan_digest,
            host,
            native_reasons: reasons,
            grants,
            entitlements: entitlements.plist(false),
            privacy_manifest,
            symbol_archive: template.and_then(|t| t.symbols_id.clone()),
        },
        manifest,
        entitlements,
        plist,
        plan,
        plan_bytes,
        map,
    })
}

/// Return whether any navigation schemes need registration after reserving authentication callbacks.
pub fn check_protocols(
    app: &Path,
    manifest: &contract::Manifest,
    plan: &Plan,
) -> Result<bool, String> {
    if manifest.json.get("protocol_handlers").is_none() {
        return Ok(false);
    }
    let mut routes = local::protocol_routes(app)?;
    if !routes.is_empty() && strings(&manifest.json["grants"]).any(|g| g == "auth.redirect") {
        let grant = GrantSpec::Capability {
            name: "auth.redirect".into(),
        };
        for id in local::provider_ids(plan).filter(|id| local::app_owned(id)) {
            let schema = local::interface(app, id)?;
            if schema.slices.iter().any(|s| s.grants.contains(&grant)) {
                let access =
                    local::apple_access(app, id, exact_module_schema::Target::Ios, &[grant])
                        .map_err(|e| e.message)?;
                routes.retain(|scheme, _| !access.schemes.contains(scheme));
                break;
            }
        }
    }
    contract::native::check_protocol_routes(plan, &routes)?;
    Ok(!routes.is_empty())
}

/// Listing a local package only makes it available. Ignore the modules directory
/// only when the plan selects no packages and the manifest accounts for every entry.
pub fn unused_local_packages(
    root: &Path,
    manifest: &contract::Manifest,
    selected: &BTreeMap<&str, &str>,
) -> bool {
    if !selected.is_empty() {
        return false;
    }
    use serde_json::Value;
    let ids: Option<Vec<_>> = match &manifest.json["packages"] {
        Value::Array(list) => list.iter().map(Value::as_str).collect(),
        Value::Object(map) => Some(map.keys().map(String::as_str).collect()),
        _ => None,
    };
    let Some(ids) = ids else { return false };
    let mut declared = BTreeSet::new();
    for id in ids {
        let Ok(name) = local::slug(id) else {
            return false;
        };
        if local::interface(root, id).is_err() {
            return false;
        }
        declared.insert(name);
    }
    if declared.is_empty() {
        return matches!(root.join("modules").try_exists(), Ok(false));
    }
    let Ok(entries) = sorted_entries(&root.join("modules")) else {
        return false;
    };
    entries.iter().all(|entry| {
        let Ok(kind) = entry.file_type() else {
            return false;
        };
        let name = entry.file_name();
        (kind.is_dir() && name.to_str().is_some_and(|s| declared.contains(s)))
            || (kind.is_file() && name == "Package.resolved")
    })
}

fn unknown_key(reasons: &mut Vec<NativeReason>, scope: &str, key: &str) {
    push(
        reasons,
        "unknown_manifest_key",
        format!("unclassified key `{scope}{key}` fails closed"),
        Some("app.json"),
        Some(format!("/{}{key}", scope.replace('.', "/"))),
    );
}

fn manifest_entries(value: &serde_json::Value) -> BTreeMap<&String, &serde_json::Value> {
    value.as_object().into_iter().flatten().collect()
}

fn classify_manifest(
    manifest: &contract::Manifest,
    template: &HostTemplate,
    unused_local_packages: bool,
    routed: bool,
    stock_copy: bool,
    reasons: &mut Vec<NativeReason>,
) {
    use ManifestImpact::*;
    for (key, value) in manifest_entries(&manifest.json) {
        match manifest_impact::top_level(key) {
            None => unknown_key(reasons, "", key),
            Some(Scoped) if key == "app" => {
                for (k, _) in manifest_entries(value) {
                    if manifest_impact::app_key(k).is_none() {
                        unknown_key(reasons, "app.", k);
                    }
                }
            }
            Some(Scoped) if key == "host" => classify_host(value, reasons),
            Some(StampPayload) => match key.as_str() {
                "deploy" => {
                    if let Some(mode) = value.pointer("/store/ios").and_then(|v| v.as_str()) {
                        if mode != "0" {
                            push(
                                reasons,
                                "ota_store_requires_native_binary",
                                format!(
                                    "deploy.store.ios = {mode:?} links the OTA store (LLP 1172.014 E1)"
                                ),
                                Some("app.json"),
                                Some("/deploy/store/ios".into()),
                            );
                        }
                    }
                }
                "typescript" if !template.has_ibex_runtime() => {
                    push(
                        reasons,
                        "ibex_runtime_unlinked",
                        format!("`{key}` requires runtime/ibex3 in host surface_set (LLP 1208)"),
                        Some("app.json"),
                        Some(format!("/{key}")),
                    );
                }
                _ => {}
            },
            Some(NativeBinary)
                if key == "start_url" && (!routed || matches!(value.as_str(), Some("" | "/"))) => {}
            Some(NativeBinary) if key == "packages" && unused_local_packages => {}
            Some(NativeBinary)
                if stock_copy
                    && key == "grants"
                    && value == &serde_json::json!(["clipboard.write"]) => {}
            Some(NativeBinary) => classify_native_key(manifest, key, value, reasons),
            Some(Scoped | MetadataOnly | StampPlist | StampEntitlements) => {}
        }
    }
}

fn classify_host(value: &serde_json::Value, reasons: &mut Vec<NativeReason>) {
    for (platform, settings) in manifest_entries(value) {
        match manifest_impact::host_platform(platform) {
            None => unknown_key(reasons, "host.", platform),
            Some(ManifestImpact::Scoped) if platform == "ios" => {
                for (key, value) in manifest_entries(settings) {
                    match manifest_impact::host_ios_key(key) {
                        None => unknown_key(reasons, "host.ios.", key),
                        Some(ManifestImpact::NativeBinary) => classify_ios_key(key, value, reasons),
                        Some(_) => {}
                    }
                }
            }
            Some(_) => {}
        }
    }
}

fn classify_ios_key(key: &str, value: &serde_json::Value, reasons: &mut Vec<NativeReason>) {
    let (kind, detail) = match key {
        "backgroundModes" if value.as_array().is_some_and(Vec::is_empty) => return,
        "webBrowser" if value == false => return,
        "infoPlist" | "entitlements" => (
            "raw_plist_or_entitlements_refused",
            format!("raw `host.ios.{key}` dictionaries are refused"),
        ),
        _ => (
            "manifest_native_binary",
            format!("`host.ios.{key}` requires a native iOS binary"),
        ),
    };
    let pointer = format!("/host/ios/{key}");
    push(reasons, kind, detail, Some("app.json"), Some(pointer));
}

fn classify_native_key(
    manifest: &contract::Manifest,
    key: &str,
    value: &serde_json::Value,
    reasons: &mut Vec<NativeReason>,
) {
    let list = value.as_array();
    let (kind, detail) = match key {
        "frame_health" if !manifest.frame_health_core() => return,
        "rust" if manifest.rust_mode("ios", true).ok() == Some("off") => return,
        "color_scheme_dark" if value.get("icons").is_none() => return,
        "worlds" if value.as_object().is_some_and(|m| m.is_empty()) => return,
        "worlds" if value.is_object() => (
            "world_unlinked",
            "build a standalone app on macOS to link the Rust game crates in `worlds`".into(),
        ),
        "link" | "modules" | "launch" | "widgets" | "live_activities" | "shortcuts"
        | "file_handlers" | "protocol_handlers" | "data" | "background_tasks"
            if list.is_some_and(Vec::is_empty) =>
        {
            return
        }
        "link" if list.is_some_and(|links| links.iter().any(|v| v == "sqlite")) => (
            "sqlite_unlinked",
            "`link` requests `sqlite`, excluded from prebuilt hosts (rules/DEFERRED.md)".into(),
        ),
        "link" => (
            "manifest_native_binary",
            format!("`link` requests native capabilities: {value}"),
        ),
        _ => (
            "manifest_native_binary",
            format!("`{key}` requires a native iOS binary"),
        ),
    };
    let pointer = format!("/{key}");
    push(reasons, kind, detail, Some("app.json"), Some(pointer));
}

fn scan_dir(
    root: &Path,
    dir: &Path,
    template: &HostTemplate,
    unused_local_packages: bool,
    reasons: &mut Vec<NativeReason>,
) -> Result<(), StampError> {
    for entry in sorted_entries(dir)? {
        let name = entry.file_name();
        let Some(s) = name.to_str() else { continue };
        if s.starts_with('.') || matches!(s, "target" | "node_modules") {
            continue;
        }
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)
            .map_err(|e| StampError::new("stamp.io", format!("stat `{}`: {e}", path.display())))?;
        if meta.file_type().is_symlink() {
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let mut refuse = |kind: &str, detail: String| {
            push(reasons, kind, detail, Some(&rel), None);
        };
        if meta.is_dir() {
            if dir == root && s == "modules" && unused_local_packages {
                continue;
            }
            if dir == root && matches!(s, "modules" | "worlds") {
                refuse("native_module_dir", format!("native directory `{rel}/`"));
            } else {
                scan_dir(root, &path, template, unused_local_packages, reasons)?;
            }
        } else if meta.is_file() {
            if dir == root && s == "app.ts" && !template.has_ibex_runtime() {
                refuse(
                    "ibex_runtime_unlinked",
                    "app.ts requires runtime/ibex3 in host surface_set".into(),
                );
            }
            if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| matches!(e, "swift" | "m" | "mm" | "c" | "cpp"))
            {
                refuse("native_source_file", format!("native source file `{rel}`"));
            }
        }
    }
    Ok(())
}

fn needs_gesture_readers(plan: &Plan) -> bool {
    crate::gesture::needs_gesture_bridge(plan) || exact_core_plan::presentation::hears_pan(plan)
}

// A local link can satisfy only the named gaps in the stamp template. In particular
// the simulator template has a different engine from the module host.
fn module_link(
    plan: &Plan,
    reasons: &[NativeReason],
    needs_link: bool,
    local: bool,
    packages: &BTreeMap<&str, &str>,
    manifest: &serde_json::Value,
) -> bool {
    if !needs_link
        || packages.values().any(|id| {
            !id.starts_with("local/") && *id != exact_core_plan::clipboard_identity::PACKAGE_ID
        })
        || exact_core_link::admit_ios(plan, true).is_err()
        || exact_core_plan::native_tables::uses_audio(plan)
    {
        return false;
    }
    reasons.iter().all(|r| match r.kind.as_str() {
        "native_module_dir" => local && r.path.as_deref() == Some("modules"),
        "manifest_native_binary" => match r.key.as_deref() {
            Some("/grants" | "/protocol_handlers") => true,
            Some("/apple" | "/packages") => local,
            Some("/host/ios/backgroundModes") => {
                local::ios_background_audio(manifest, packages.values().copied(), false) == Ok(true)
            }
            _ => false,
        },
        "native_views_unsupported" => local,
        "surface_not_linked"
        | "associated_domains_unlinked"
        | "keychain_groups_unlinked"
        | "clipboard_writer_unlinked"
        | "core_engine_unsupported" => true,
        _ => false,
    })
}

pub fn unlinked_delivery(plan: &Plan) -> Option<(&'static str, &'static str)> {
    let key = exact_core_plan::delivery_check_key(plan)?;
    Some((key, "To use deliveryCheck() or checkStatus on iOS, add a signed delivery.json beside app.contract and build a standalone app."))
}

/// An initial end position requires a host that answers placement requests
/// (LLP 1172.002.001). Following later appends is independent.
pub fn unlinked_list_placement(plan: &Plan) -> Option<(&'static str, &'static str)> {
    exact_core_plan::lists::starts_at_end(plan).then_some((
        "list.window-policy",
        r#"Opening a list with scroll-start="end" requires a per-app UIKit link with list placement. Use scroll-start="start" on this host."#,
    ))
}

pub fn unlinked_list_selection(plan: &Plan) -> Option<(&'static str, &'static str)> {
    exact_core_plan::lists::uses_selection(plan).then_some((
        "list.bind",
        "List `bind` requires a standalone UIKit app. On this host remove `bind` and use row buttons to toggle selected IDs.",
    ))
}

pub fn unlinked_split_reader(plan: &Plan) -> Option<(&'static str, &'static str)> {
    plan.reads_split().then_some((
        "splitCollapsed",
        "To use splitCollapsed, build a standalone UIKit app with the split presenter.",
    ))
}

pub fn unlinked_intersect(plan: &Plan) -> Option<(&'static str, &'static str)> {
    plan.handlers.iter().any(|h| h.event == exact_plan::EventKind::Intersect).then_some((
        "handlers.event.intersect",
        "Build a standalone UIKit app for `intersect`. For paging alone use `reachend=` on a virtualized list.",
    ))
}

pub fn unlinked_video_policy(plan: &Plan) -> Option<(&'static str, &'static str)> {
    plan.bindings
        .iter()
        .any(|b| b.is_prop(exact_schema::PropId::AudiovisualBackgroundPlaybackPolicy))
        .then_some((
            "prop.audiovisualBackgroundPlaybackPolicy",
            "Remove audiovisualBackgroundPlaybackPolicy or build a standalone iOS app.",
        ))
}

pub fn unlinked_audio(plan: &Plan) -> Option<(&'static str, &'static str)> {
    exact_core_plan::native_tables::uses_audio(plan)
        .then_some(("node.Audio", "Omit audio or build a standalone UIKit app."))
}

fn is_video(plan: &Plan, node: &exact_plan::NodesRow) -> bool {
    node.node_type == exact_schema::NodeType::Video as u8
        && !exact_core_plan::native_tables::is_audio(plan, node)
}

/// A shared host moves no video for a command.
pub fn unlinked_video_seek(plan: &Plan) -> Option<(&'static str, &'static str)> {
    let seeks = exact_core_plan::any_command(plan, |name, _| name == "fastSeek");
    (seeks && plan.nodes.iter().any(|n| is_video(plan, &n))).then_some((
        "command.fastSeek",
        "Build a standalone UIKit app to move a video with fastSeek.",
    ))
}

/// A shared host reports no playback of a video.
pub fn unlinked_video_events(plan: &Plan) -> Option<(&'static str, &'static str)> {
    let hears = |n: &_| exact_core_plan::native_tables::hears_player(plan, n) && is_video(plan, n);
    plan.nodes.iter().any(|n| hears(&n)).then_some((
        "handlers.player-unlinked",
        "Build a standalone UIKit app to receive playback events from a video.",
    ))
}

/// A shared host has no session wake reader (LLP 1172.008.001 D2).
pub fn unlinked_wakelock(plan: &Plan) -> Option<(&'static str, &'static str)> {
    exact_core_plan::wakelock_required(plan).then_some((
        "prop.wakelock",
        "Omit `wakelock` or build a standalone UIKit app with a wake reader.",
    ))
}

/// A shared host has no sound player (LLP 1096 D8).
pub fn unlinked_sounds(plan: &Plan) -> Option<(&'static str, &'static str)> {
    exact_core_plan::sounds_required(plan).then_some((
        "table.sounds",
        "Omit the sounds or build a standalone UIKit app, which links a sound player.",
    ))
}

pub fn unlinked_field_decorations(plan: &Plan) -> Option<(&'static str, &'static str)> {
    exact_core_plan::field_decorations(plan).then_some((
        "prop.decorations",
        "Omit `decorations` or build a standalone UIKit app with field decorations linked.",
    ))
}

/// A host without a face reader would show a link's text in place of its label (LLP 1045.000 D2).
pub fn unlinked_atom_faces(plan: &Plan) -> Option<(&'static str, &'static str)> {
    exact_core_plan::atom_faces(plan).then_some((
        "prop.atomFaces",
        "Omit `atoms` and `atomFaces` to show each link's text, or build a standalone app.",
    ))
}

/// Tier-2 text lays out glyphs of its own, with no attachment among them.
pub fn tier2_atom_faces(plan: &Plan) -> Option<(&'static str, &'static str)> {
    exact_core_plan::atom_faces(plan).then_some((
        "prop.atomFaces",
        "Tier-2 text cannot draw `atomFaces`. Remove them, or the styles that need Tier-2 text.",
    ))
}

/// The shared shell has no per-window orientation reader (LLP 1172.008.001 D3).
pub fn unlinked_orientationlock(plan: &Plan) -> Option<(&'static str, &'static str)> {
    exact_core_plan::orientationlock_required(plan).then_some((
        "prop.orientationlock",
        "Omit `orientationlock` or build a standalone UIKit app with an orientation reader.",
    ))
}

/// Whether the plan binds any of these native properties.
pub fn uses_any_prop(plan: &Plan, props: &[exact_schema::PropId]) -> bool {
    plan.bindings
        .iter()
        .any(|b| b.kind == BindingKind::Prop && props.iter().any(|&prop| prop as u16 == b.id))
}

/// A style or visibility binding selects controller preferences (LLP 1105).
pub fn system_bars(plan: &Plan) -> bool {
    use exact_schema::PropId;
    uses_any_prop(plan, &[PropId::StatusBarStyle, PropId::SystemBarsHidden])
}

fn contract_reason(out: &mut Vec<NativeReason>, kind: &str, detail: impl Into<String>) {
    push(out, kind, detail, Some("app.contract"), None);
}

pub const TOUCH_ACTION_HINT: &str = r#"Use a literal `touch-action` value. "auto" leaves scrolling to UIKit, "none" blocks it, "pan-x" allows left and right, and "pan-y" allows up and down."#;

/// Keep the binding so a host refusal can replace the engine's generic computed-style error.
pub fn touch_action_refusal(
    plan: &Plan,
    node: u32,
    style: &str,
) -> Option<(exact_plan::BindingsId, String)> {
    let action = StyleId::TouchAction;
    if style != action.name() {
        return None;
    }
    let id = plan.node(NodesId(node)).bindings.iter().find(|&id| {
        let b = plan.binding(id);
        b.kind == BindingKind::Style
            && b.id == action as u16
            && !exact_core_plan::presentation::carries(plan, &b)
    })?;
    let b = plan.binding(id);
    if let Some(value) = exact_core_plan::literal_value(plan, &b) {
        let word = value.as_str()?;
        let message = format!("UIKit does not support `touch-action={word:?}`.");
        return Some((id, message));
    }
    let mut choices = BTreeSet::new();
    let closed = exact_core_plan::closed_string_words(plan, &b, |word| {
        if let Some(action) = exact_schema::TouchAction::from_name(word) {
            choices.insert(format!("{:?}", action.name()));
        }
    });
    let mut message = String::from("UIKit cannot use a computed `touch-action`.");
    if closed && !choices.is_empty() {
        let values = choices.into_iter().collect::<Vec<_>>().join(" or ");
        message.push_str(&format!(" This expression can select {values}."));
    }
    Some((id, message))
}

fn classify_plan(
    plan: &Plan,
    map: &contract::SourceMap,
    app_dir: &Path,
    template: &HostTemplate,
    reasons: &mut Vec<NativeReason>,
) -> Result<(), StampError> {
    if let Some(message) = crate::popovers::inspect(plan, |_, _| false).message() {
        contract_reason(reasons, "uikit_popover_unsupported", message);
    }
    for refusal in crate::kinds::kind_refusals(plan, true) {
        contract_reason(reasons, "uikit_kind_unsupported", refusal.message());
    }
    for (kind, check) in [
        ("delivery_check_unlinked", unlinked_delivery(plan)),
        ("intersect_unlinked", unlinked_intersect(plan)),
        ("audio_unlinked", unlinked_audio(plan)),
        ("video_policy_unlinked", unlinked_video_policy(plan)),
        ("video_seek_unlinked", unlinked_video_seek(plan)),
        ("video_events_unlinked", unlinked_video_events(plan)),
        ("list_placement_unlinked", unlinked_list_placement(plan)),
        ("list_selection_unlinked", unlinked_list_selection(plan)),
        ("split_reader_unlinked", unlinked_split_reader(plan)),
        ("decorations_unlinked", unlinked_field_decorations(plan)),
        ("atom_faces_unlinked", unlinked_atom_faces(plan)),
        ("orientationlock_unlinked", unlinked_orientationlock(plan)),
        ("wakelock_unlinked", unlinked_wakelock(plan)),
        ("sounds_unlinked", unlinked_sounds(plan)),
    ] {
        if let Some((_, message)) = check {
            contract_reason(reasons, kind, message);
        }
    }
    let app_sources: Vec<&str> = plan
        .sources
        .iter()
        .map(|s| plan.str(s.name))
        .filter(|n| {
            plan.fetch_named(n).is_none()
                && plan.module_named(n).is_none()
                && !exact_plan::runner_owned_source(n)
        })
        .collect();
    if !app_sources.is_empty() {
        let path = app_dir
            .join("data/Cargo.toml")
            .is_file()
            .then_some("data/Cargo.toml");
        push(
            reasons,
            "app_data_source",
            format!("The plan queries custom data sources {app_sources:?}. Build a standalone app from source."),
            path,
            None,
        );
    }
    if plan
        .nodes
        .iter()
        .any(|n| n.node_type == exact_schema::NodeType::Canvas as u8)
    {
        contract_reason(
            reasons,
            "canvas_surface",
            "plan uses Canvas nodes requiring an app-linked drawer or world crate",
        );
    }
    let core = template.engine == "core";
    let linked = |package, symbol| !core || template.supports_surface(package, symbol);
    if template.has_vector_reader() && crate::vectors::needed(plan) {
        if let Err(err) = crate::vectors::bake(plan) {
            contract_reason(
                reasons,
                "svg_bake_refused",
                format!("SVG bake refused: {err}"),
            );
        }
    }
    if exact_core_link::plan_uses_native_views(plan)
        && !linked("exact/native-views", "native-views")
    {
        push(
            reasons,
            "native_views_unsupported",
            format!(
                "host `{}` cannot stamp app-owned Swift native views; build from source with `modules/apple/*.swift`",
                template.id
            ),
            Some("modules/apple"),
            None,
        );
    }
    if exact_core_plan::needs_button_metrics(plan) {
        contract_reason(reasons, "button_metrics_required", "A literal -exact-control-size needs a per-app archive with the button metrics for this plan.");
    }
    for h in &plan.hatches {
        contract_reason(
            reasons,
            "native_hatch",
            format!("plan declares native hatch `{}`", plan.str(h.word)),
        );
    }
    check_surfaces(plan, template, reasons);
    let binding_detail = |node: u32, id, detail: String| {
        let b = plan.binding(id);
        let Some((file, span)) = map.binding_source(node as usize, b.kind, b.id) else {
            return ("app.contract", detail);
        };
        let path = file
            .strip_prefix(map.compiled_app_root())
            .ok()
            .and_then(Path::to_str)
            .unwrap_or("app.contract");
        (path, format!("{path}:{}:{}: {detail}", span.line, span.col))
    };
    for (node, style) in uikit_style_refusals(plan) {
        let (path, detail) = if let Some((id, message)) = touch_action_refusal(plan, node, style) {
            binding_detail(node, id, format!("{message} {TOUCH_ACTION_HINT}"))
        } else {
            (
                "app.contract",
                format!("UIKit cannot present style `{style}` on plan node {node}"),
            )
        };
        push(reasons, "uikit_style_unsupported", detail, Some(path), None);
    }
    let column = template.parse_style_column()?;
    let links = exact_core_link::dynamic_window(column, template.has_image_reader())
        .with_clipboard_writer(template.clipboard_writer);
    // Both templates use the UIKit player and the same style values.
    let relevant = |key: &str| core || key.starts_with("value.style.");
    let mut style_sites = BTreeSet::new();
    let admission = links
        .admit_on(AdmissionHost::UIKit, plan, |site, key| {
            if let Some(repair) = exact_core_plan::native_tables::video_repair(key, "ios") {
                let (path, detail) = match site {
                    exact_core_plan::AdmissionSite::NodeBinding(node, id) => {
                        binding_detail(node.0, id, repair)
                    }
                    _ => ("app.contract", repair),
                };
                push(
                    reasons,
                    "video_setting_unsupported",
                    detail,
                    Some(path),
                    Some(key.into()),
                );
            } else if relevant(key) && contract::percentages::applies(key) {
                style_sites.insert(site);
            }
        })
        .and_then(|mut report| {
            report
                .missing
                .retain(|key, _| relevant(key) && !key.starts_with("video."));
            exact_core_plan::require_supported::<
                { exact_core_link::dynamic(exact_core_plan::StyleColumn::Web).selection() },
            >(&report)
        });
    if let Err(mut err) = admission {
        let repair = contract::percentages::repair(plan, map, &style_sites);
        let path = repair.and_then(|r| r.append_to(&mut err));
        let file = path.as_deref().unwrap_or("app.contract");
        let kind = if core {
            "core_engine_unsupported"
        } else {
            "uikit_style_unsupported"
        };
        push(reasons, kind, err, Some(file), None);
    }
    Ok(())
}

fn check_surfaces(plan: &Plan, template: &HostTemplate, reasons: &mut Vec<NativeReason>) {
    let mut entries = BTreeSet::new();
    let mut add = |package, kind: &str, symbol, digest: &str| {
        let pkg = plan.str(package);
        if !pkg.is_empty() {
            entries.insert(SurfaceEntry {
                package_id: pkg.into(),
                provider: "ios".into(),
                slice: "default".into(),
                symbol_kind: kind.into(),
                view_commands: vec![],
                symbol_name: plan.str(symbol).into(),
                target_schema_digest: digest.into(),
            });
        }
    };
    for m in &plan.modules {
        add(m.package, "operation", m.extension, plan.str(m.declared));
    }
    for e in &plan.module_events {
        add(e.package, "event", e.extension, plan.str(e.declared));
    }
    for v in &plan.views {
        add(v.package, "view", v.tag, "");
    }
    if entries.is_empty() {
        return;
    }
    let cand = ArtifactSurfaceSet {
        artifact_kind: ArtifactKind::MainExecutable,
        artifact_id: template.surface_set.artifact_id.clone(),
        entries,
        surface_digest: String::new(),
    };
    if let Err(violations) =
        check_ota_containment(std::slice::from_ref(&template.surface_set), &[cand])
    {
        for v in violations {
            contract_reason(reasons, "surface_not_linked", v.reason);
        }
    }
}

pub use exact_core_plan::ancestor_nodes;

/// All plan node indices that are SVG roots lowered by `exact_vector` or descendants of one,
/// crossing conditional arms, `component_uses`, and `component_slots`.
pub fn vector_sites(plan: &Plan) -> BTreeSet<u32> {
    let (records, _) = exact_vector::lower::lower_plan(plan, None);
    vector_descendants(plan, records.into_iter().map(|r| r.site).collect())
}

/// At admission every SVG subtree answers to the vector compiler, including a refused drawing.
pub fn authored_vector_sites(plan: &Plan) -> BTreeSet<u32> {
    let roots = plan.nodes.iter().enumerate().filter_map(|(i, node)| {
        (node.node_type == exact_schema::NodeType::Svg as u8).then_some(i as u32)
    });
    vector_descendants(plan, roots.collect())
}

fn vector_descendants(plan: &Plan, mut sites: BTreeSet<u32>) -> BTreeSet<u32> {
    if sites.is_empty() {
        return sites;
    }
    // Propagate in plan order. An arm can only enter a marked subtree
    // through a region, a component use or a slot rooted in that subtree.
    let mut ordered = true;
    for (i, node) in plan.nodes.iter().enumerate() {
        if let Some(parent) = node.parent {
            if parent.0 as usize >= i {
                ordered = false;
                break;
            }
            if sites.contains(&parent.0) {
                sites.insert(i as u32);
            }
        }
    }
    if ordered && !exact_core_plan::mount_parents(plan).any(|p| sites.contains(&p.0)) {
        return sites;
    }
    let mut index = ComponentCache::default();
    let mounts = Mounts::new(plan, &mut index);
    (0..plan.nodes.len() as u32)
        .filter(|id| {
            sites.contains(id)
                || mounts
                    .ancestors(&plan.node(NodesId(*id)))
                    .into_iter()
                    .any(|nid| sites.contains(&nid.0))
        })
        .collect()
}

pub fn node_props<'p>(plan: &'p Plan, node: &NodesRow) -> impl Iterator<Item = BindingsRow> + 'p {
    node_bindings(plan, node).filter(|b| b.kind == BindingKind::Prop)
}

pub fn node_styles<'p>(plan: &'p Plan, node: &NodesRow) -> impl Iterator<Item = BindingsRow> + 'p {
    node_bindings(plan, node).filter(|b| b.kind == BindingKind::Style)
}

pub fn has_heading(plan: &Plan, node: &NodesRow) -> bool {
    node_props(plan, node).any(|b| u32::from(b.id) == exact_scene::UIKIT_HEADING_PROPERTY)
}

pub fn container_nodes(plan: &Plan) -> impl Iterator<Item = NodesId> + '_ {
    plan.nodes
        .iter()
        .filter_map(|node| node.parent)
        .chain(exact_core_plan::mount_parents(plan))
}

pub fn leaf_test(plan: &Plan) -> impl Fn(NodesId) -> bool + '_ {
    let parents = std::cell::LazyCell::new(|| container_nodes(plan).collect::<BTreeSet<_>>());
    move |id| !parents.contains(&id)
}

// UIKit takes each run’s paragraph settings from the enclosing label.
// Selection supports automatic hyphenation but takes over the baselines used for trimming.
fn owns_paragraph(mounts: &Mounts, node: &NodesRow, style: StyleId) -> bool {
    use exact_schema::NodeType;
    let plan = mounts.plan();
    let selected = |id| exact_core_plan::selection_binding(plan, &plan.binding(id));
    mounts.ancestors(node).into_iter().all(|id| {
        let parent = plan.node(id);
        match NodeType::from_wire(parent.node_type) {
            Some(NodeType::Text | NodeType::Control | NodeType::TextInput) => false,
            _ if style == StyleId::TextBoxTrim => !parent.bindings.iter().any(selected),
            _ => !exact_core_plan::button_box(plan, &parent),
        }
    })
}

/// The vector record draws the contents of an SVG. Its root view still
/// owns rotation, the scale pivot and layout transitions.
pub fn uikit_style_nodes(
    plan: &Plan,
    vectors: BTreeSet<u32>,
) -> impl Iterator<Item = (usize, NodesRow, impl Iterator<Item = BindingsRow> + '_)> + '_ {
    plan.nodes.iter().enumerate().filter_map(move |(i, n)| {
        let vector = vectors.contains(&(i as u32));
        if vector && n.node_type != exact_schema::NodeType::Svg as u8 {
            return None;
        }
        let styles = node_styles(plan, &n).filter(move |b| {
            !vector
                || exact_core_plan::presentation::rotates(b)
                || b.id == StyleId::TransformOrigin as u16
                || b.id == StyleId::LayoutTransition as u16
        });
        Some((i, n, styles))
    })
}

/// Both UIKit preflights reuse a node’s rotation check for its angle and axis.
pub fn uikit_node_style<'p, 'plan>(
    site: NodesId,
    opt_outs: &'p StyleOptOuts<'plan, { u32::MAX }>,
    leaf: &'p dyn Fn(NodesId) -> bool,
    anchored: &'p dyn Fn(NodesId) -> bool,
) -> impl FnMut(&BindingsRow, bool) -> (&'static str, bool) + use<'p, 'plan> {
    use exact_core_plan::presentation;
    let mounts = &opt_outs.mounts;
    let plan = mounts.plan();
    let node = plan.node(site);
    let opt_out = opt_outs.for_node(node);
    let mut rotation = None;
    move |binding, glyph_conflict| {
        let id = binding.id.into();
        let (name, carried, heading_only, _) =
            exact_scene_images::uikit_style(id).expect("plan style row");
        let presented = if presentation::rotates(binding) {
            *rotation.get_or_insert_with(|| presentation::rotation_on_node::<true>(plan, &node))
        } else {
            (binding.id != StyleId::LayoutTransition as u16
                || !presentation::may_have_gesture(plan, &node))
                && presentation::carries(plan, binding)
        };
        let carried = carried
            // Only an anchored panel can prefer a side. UIKit places menus itself.
            || (id == StyleId::PositionArea as u32 && anchored(site))
            || presented
            || presentation::scale_origin(plan, &node, binding)
            || exact_scene::uikit_style(id).is_some_and(|r| r.1)
            || row_default(mounts, &node, binding, glyph_conflict)
            || (id == StyleId::TextBoxTrim as u32
                && !glyph_conflict
                && node.node_type == exact_schema::NodeType::Text as u8
                && !exact_core_plan::selectable_text::<{ u32::MAX }>(plan, site, AdmissionHost::UIKit)
                && leaf(site)
                && owns_paragraph(mounts, &node, StyleId::TextBoxTrim))
            || opt_out(binding) == Some(true)
            || exact_core_plan::selectable_group(plan, site, binding)
            || (exact_core_plan::selection_binding(plan, binding)
                && exact_core_plan::selectable_text::<{ u32::MAX }>(plan, site, AdmissionHost::UIKit))
            || (exact_core_plan::visibility::declaration(binding)
                && opt_outs.mounts.hidden_content(site, leaf))
            || (heading_only && has_heading(plan, &node));
        (name, carried)
    }
}

pub fn uikit_style_refusals(plan: &Plan) -> Vec<(u32, &'static str)> {
    let mut index = ComponentCache::default();
    let opt_outs = StyleOptOuts::new(Mounts::new(plan, &mut index), AdmissionHost::UIKit);
    let leaf = leaf_test(plan);
    let anchored = crate::popovers::anchored(&opt_outs.mounts, |_, _| false);
    uikit_style_nodes(plan, authored_vector_sites(plan))
        .flat_map(|(i, _, styles)| {
            let mut style = uikit_node_style(NodesId(i as u32), &opt_outs, &leaf, &anchored);
            styles.filter_map(move |b| {
                let (name, carried) = style(&b, false);
                (!carried).then_some((i as u32, name))
            })
        })
        .chain(exact_core_plan::presentation::invalid_handles(plan))
        .collect()
}

/// A label can request the same wrapping and hyphenation as a standard row.
fn row_default(mounts: &Mounts, node: &NodesRow, b: &BindingsRow, glyph_conflict: bool) -> bool {
    use exact_schema::{metrics, MetricValue, NodeType};
    let plan = mounts.plan();
    if b.kind != BindingKind::Style {
        return false;
    }
    let Some(value) = b.direct_text(plan) else {
        return false;
    };
    let label = || {
        node.node_type == NodeType::Text as u8
            && exact_core_plan::theme_fixed_literal(plan, value).is_none()
    };
    match (StyleId::from_bit(u32::from(b.id)), b.written) {
        (Some(StyleId::OverflowWrap), written) => match value {
            // A run cannot restore the minimum width of a paragraph that breaks anywhere.
            "break-word" => {
                let anywhere = |b: BindingsRow| {
                    b.is_style(StyleId::OverflowWrap) && b.direct_text(plan) == Some("anywhere")
                };
                let above = mounts.ancestors(node);
                let within = |&id| node_styles(plan, &plan.node(id)).any(anywhere);
                !written || (label() && !above.iter().any(within))
            }
            // A label splits an overlong token by character, and its measurement
            // offers one character as the minimum width of the whole paragraph.
            "anywhere" => label() && owns_paragraph(mounts, node, StyleId::OverflowWrap),
            _ => false,
        },
        (Some(StyleId::Hyphens), written) if !glyph_conflict => match value {
            "auto" => !written || (label() && owns_paragraph(mounts, node, StyleId::Hyphens)),
            "none" => written && label(),
            _ => false,
        },
        (Some(StyleId::CornerShape), false) => metrics::named(value).is_some_and(|metric| {
            matches!(
                metrics::value(metric, metrics::Column::Web),
                MetricValue::Text("unset")
            )
        }),
        _ => false,
    }
}
