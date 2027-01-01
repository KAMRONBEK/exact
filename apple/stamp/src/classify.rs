//! Zero-subprocess in-process iOS stampability classifier (`exact build ios --plan`,
//! `LLP 1242` D4, `LLP 1172.010` Q1).

use crate::fs_confined::sorted_entries;
use crate::host_manifest::{sha256_hex, HostPackManifest, HostPartPin, HostTemplate};
use crate::manifest_impact::{self, ManifestImpact};
use crate::plist::{
    derive_plan_grants, render_host_privacy_manifest, strings, BundleOverrides, Entitlements,
    PlistOptions, APPLE_SIGN_IN,
};
use crate::{Flavor, SdkTarget, StampError};
use contract::PortCompiled;
use exact_core_plan::{
    native_tables::NativeTables, node_bindings, AdmissionHost, BindingKey, ComponentCache, Mounts,
    StyleOptOuts,
};
use exact_module_schema::closure::{
    check_ota_containment, ArtifactKind, ArtifactSurfaceSet, SurfaceEntry,
};
use exact_module_schema::{local, GrantSpec};
use exact_plan::{BindingKind, BindingsId, BindingsRow, NodesId, NodesRow, Plan};
use exact_schema::StyleId;
use exact_toolchain_api::{plan_ios_build_mode, HostBuildMode};
pub use exact_toolchain_api::{HostEnvironment, Target};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

mod links;
mod nodes;
mod selection;
mod standalone;
pub use links::*;
pub use nodes::*;
pub use selection::classify_and_compile;
pub use selection::classify_selection;
pub(crate) use selection::compile_selection;
pub use standalone::*;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeReason {
    pub kind: String,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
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
    #[serde(skip)]
    pub omits_split: bool,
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
    /// The app keeps secrets, so its link signs the app's private Keychain group.
    pub keeps_secrets: bool,
}

pub struct ClassifiedCompiled {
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
        ("appGroups", "app_groups_unlinked"),
        ("mailClient", "mail_client_unlinked"),
    ]
    .into_iter()
    .filter(|(key, _)| {
        let value = &manifest.json["host"]["ios"][key];
        value == true && *key == "mailClient" || value.get(0).is_some()
    })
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
pub fn check_call_audio(plan: &Plan, manifest: &serde_json::Value) -> Result<(), String> {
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
    } else if manifest.get("audio_session").is_some()
        && exact_core_plan::native_tables::uses_audio(plan)
    {
        return Err("The audio element and the device.calls provider both configure AVAudioSession. Omit audio_session from app.json or remove the call provider.".into());
    } else {
        return Ok(());
    };
    Err(format!("{owner} also configures AVAudioSession. Remove it or the provider that requires device.calls."))
}

pub const ALARM_HOST_REQUIRED: &str = "The countdown in local/alarms needs the iOS development host pack with module linking. Use that pack without a second WidgetKit bundle or remove local/alarms.";

pub fn alarm_countdown(app: &Path, plan: &Plan, module_host: bool) -> Result<bool, String> {
    let selected = local::alarm_countdown(app, plan)?;
    if selected && !module_host {
        return Err(ALARM_HOST_REQUIRED.into());
    }
    Ok(selected)
}

fn classify_compiled(
    req: &ClassifyRequest<'_>,
    manifest: contract::Manifest,
    compiled: PortCompiled,
    mut reasons: Vec<NativeReason>,
) -> Result<ClassifiedCompiled, StampError> {
    let contract_path = req.app_dir.join("app.contract");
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
        check_call_audio(&plan, &manifest.json).map_err(invalid)?;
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
    let native_views = exact_core_link::plan_uses_native_views(&plan);
    let mut stock_copy = false;
    let (host, template, flavor) = if let Some(dev) = req.development_host {
        let template = dev.manifest.select_template(req.sdk)?;
        if let Some((_, message)) = unlinked_template(&plan) {
            contract_reason(&mut reasons, "share_template_unlinked", message);
        }
        let unused = unused_local_packages(req.app_dir, &manifest, &packages, map.used_elsewhere());
        let pictures_missing =
            !template.clipboard_pictures && exact_core_plan::copy_image_required(&plan);
        stock_copy = writer == Ok(true)
            && !pictures_missing
            && template.supports_copy_text(req.sdk)
            && packages.is_empty()
            && (unused || manifest.json.get("packages").is_none());
        if pictures_missing {
            contract_reason(
                &mut reasons,
                "clipboard_pictures_unsupported",
                "For copyImage, update the iOS host pack or build a standalone app from source.",
            );
        } else if writer == Ok(true) && !stock_copy {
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
            stock_copy,
            native_views,
            &mut reasons,
        );
        if contract::delivery_file(&req.app_dir).is_file() {
            push(
                &mut reasons,
                "ota_store_requires_native_binary",
                "delivery.json selects the signed update runtime, which needs a per-app iOS link",
                Some("delivery.json"),
                None,
            );
        }
        scan_dir(req.app_dir, template, unused, &mut reasons)?;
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
            omits_split: !template.split_presenter && !plan.route_splits.is_empty(),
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

    let mut grants = derive_plan_grants(&plan);
    if alarm_countdown(req.app_dir, &plan, req.development_host.is_some()).map_err(invalid)? {
        grants.insert(local::ALARMS.into());
    }
    let grants: Vec<String> = grants.into_iter().collect();
    let development = flavor == Flavor::Development;
    let mut plist = PlistOptions::for_host(
        req.app_dir,
        &manifest,
        &plan,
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
        local || native_views,
        account || req.keeps_secrets,
    );
    let signs = |grant: &str| grant == APPLE_SIGN_IN || local::signs_entitlements(grant);
    if local && strings(&manifest.json["grants"]).any(signs) {
        for id in packages.values() {
            let schema = if local::provider_interface(id) == local::age_range::PACKAGE_ID {
                local::age_range::schema()
            } else if local::slug(id).is_ok() {
                local::interface(req.app_dir, id)
                    .map_err(|e| StampError::new("stamp.compile-failed", e))?
            } else {
                continue;
            };
            for grant in schema.slices.iter().flat_map(|s| &s.grants) {
                let GrantSpec::Capability { name } = grant else {
                    continue;
                };
                if !local::approves(&manifest.json, name) {
                    continue;
                }
                if name == APPLE_SIGN_IN {
                    entitlements.enable_apple_sign_in();
                } else {
                    let container = local::icloud_container(&manifest.json, name)
                        .map_err(|e| StampError::new("stamp.manifest-invalid", e))?;
                    let development = development || req.sdk == SdkTarget::Simulator;
                    entitlements.enable_device(name, container.as_deref(), development);
                }
            }
        }
    }
    for id in packages.values().filter(|id| local::app_owned(id)) {
        let schema = local::interface(req.app_dir, id)
            .map_err(|e| StampError::new("stamp.compile-failed", e))?;
        let files = |g: &GrantSpec| matches!(g, GrantSpec::Capability { name } if name == "fs.read" || name == "fs.write");
        if schema.slices.iter().flat_map(|s| &s.grants).any(files) {
            let detail = format!("{id} reads or writes files, which the module SDK does not link.");
            push(
                &mut reasons,
                "module_files_unlinked",
                detail,
                Some("modules"),
                None,
            );
        }
    }
    if local::check_apple_client(&plan, &manifest.json, &plist.bundle_id)
        .map_err(|e| StampError::new("stamp.manifest-invalid", e))?
        && local::approves(&manifest.json, APPLE_SIGN_IN)
    {
        entitlements.enable_apple_sign_in();
    }
    let remote_notification = local::ios_remote_notification(&manifest.json, &plan)
        .map_err(|e| StampError::new("stamp.manifest-invalid", e))?;
    if remote_notification {
        plist.add_background_modes([local::REMOTE_NOTIFICATION.into()]);
    }
    let local_push = local_push_registration(req.app_dir, &manifest, &plan)
        .map_err(|e| StampError::new("stamp.compile-failed", e))?;
    let incoming_calls = packages
        .values()
        .any(|id| local::provider_interface(id) == local::calls::PACKAGE_ID);
    if remote_notification || local_push || incoming_calls {
        entitlements.enable_push(development || req.sdk == SdkTarget::Simulator);
    }
    if packages
        .values()
        .any(|id| local::provider_interface(id) == local::passkeys::PACKAGE_ID)
    {
        let domain = local::passkeys::rp_id(&manifest.json)
            .map_err(|e| StampError::new("stamp.compile-failed", e))?;
        entitlements.enable_passkeys(domain);
    }
    let mut needs_entitlements = false;
    if !crate::plist::swift_code_dict(&manifest.json, "ios", "entitlements")
        .map_err(|e| StampError::new("stamp.manifest-invalid", e))?
        .is_empty()
    {
        needs_entitlements = true;
    }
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
    let app_code = ["app.ts", "app.ibc"]
        .iter()
        .any(|name| req.app_dir.join(name).is_file());
    let needs_link = local
        || remote_notification
        || links_writer
        || needs_entitlements
        || custom_scheme
        || app_code
            && reasons
                .iter()
                .any(|r| matches!(r.kind.as_str(), "ibex_runtime_unlinked" | "app_data_source"));
    if development && map.imports_module_stream() {
        contract_reason(
            &mut reasons,
            "target_unsupported",
            "Reading a module stream in app.ts needs a standalone iOS app. Build from an Exact checkout on a Mac.",
        );
    }
    let mut image_reader = false;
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
        let launch = manifest.runs_at_launch();
        if launch && !local {
            standalone("app_launch_unsupported", "app.launch support");
        }
        if manifest.maps_spotlight() {
            standalone("spotlight_unsupported", "app.spotlight support");
        }
        if incoming_calls {
            standalone("push_unsupported", "windowless delivery for `callEvents`");
        }
        if local_push {
            standalone(
                "push_unsupported",
                "support for `requires notifications.push`",
            );
        }
        if local::push_messages(&plan) {
            standalone("push_unsupported", "support for `pushmessage`");
        }
        if local::subscribes_to_push(&plan) {
            standalone("push_unsupported", "support for `subscribePush`");
        } else if plan.modules.iter().any(|row| {
            local::provider_interface(plan.str(row.package)) == local::NOTIFICATIONS
                && plan.str(row.declared) == local::PUSH_SUBSCRIPTION
        }) {
            standalone("push_unsupported", "support for `pushSubscription`");
        }
        if local::hears_reminders(&plan).is_some() {
            standalone(
                "reminder_path_unsupported",
                "support for `notificationshow`",
            );
        }
        if local::notification_clicks(&plan) {
            standalone(
                "reminder_path_unsupported",
                "support for `notificationclick`",
            );
        }
        if local::routed_reminders(&plan) {
            standalone(
                "reminder_path_unsupported",
                "support for a reminder's `tapUrl`",
            );
        }
        let mut unsupported = |kind: &str, feature: &str| {
            let detail = format!(
                "The host pack's {part} lacks {feature} support. Update the pack or build from source."
            );
            contract_reason(&mut reasons, kind, detail);
        };
        if launch && local && !host.module_launch {
            unsupported("app_launch_unsupported", "app.launch");
        }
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
        let older = needs_link || host.engine != "interim";
        if older && !host.native_tabs && exact_core_link::plan_uses_native_tab_bar(full) {
            unsupported("tab_bar_unsupported", "UITabBarController");
        }
        if !host.vertical_text
            && full
                .bindings
                .iter()
                .any(|b| b.is_style(StyleId::WritingMode))
        {
            unsupported("vertical_text_unlinked", "`writing-mode`");
        }
        if !host.vertical_selection && vertical_selection(full) {
            unsupported(
                "vertical_selection_unlinked",
                "`user-select` on vertical text",
            );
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
        if needs_link && app_code && !host.module_app_code {
            unsupported("app_code_unsupported", "`app.ts`");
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
        image_reader = !lacks(host.has_image_reader());
        if !image_reader && exact_core_link::plan_uses_images(full) {
            unsupported("images_unsupported", "image");
        }
        if lacks(host.has_font_reader())
            && (exact_core_link::plan_uses_custom_fonts(full)
                || !crate::plist::collect_bundled_fonts(req.app_dir, full).is_empty())
        {
            unsupported("custom_fonts_unsupported", "custom font");
        }
    }
    let grant_refs: Vec<&str> = grants.iter().map(String::as_str).collect();
    let privacy_manifest = render_host_privacy_manifest(
        &grant_refs,
        template.map_or(&[], |t| t.required_privacy_apis.as_slice()),
        image_reader,
    );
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
                app_code,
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

/// An app grant alone selects neither the registration delegate nor its entitlement.
pub fn local_push_registration(
    app: &Path,
    manifest: &contract::Manifest,
    plan: &Plan,
) -> Result<bool, String> {
    if local::approves(&manifest.json, local::PUSH_REGISTRATION) {
        let grant = GrantSpec::Capability {
            name: local::PUSH_REGISTRATION.into(),
        };
        for id in local::provider_ids(plan).filter(|id| local::app_owned(id)) {
            if local::interface(app, id)?
                .slices
                .iter()
                .any(|s| s.grants.contains(&grant))
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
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
/// when no package is selected and every entry is declared or belongs to another host.
/// `elsewhere` names the packages that only other targets use.
pub fn unused_local_packages(
    root: &Path,
    manifest: &contract::Manifest,
    selected: &BTreeMap<&str, &str>,
    elsewhere: &BTreeSet<String>,
) -> bool {
    if !selected.is_empty() {
        return false;
    }
    use serde_json::Value;
    let ids: Option<Vec<_>> = match manifest.json.get("packages") {
        None => Some(Vec::new()),
        Some(Value::Array(list)) => list.iter().map(Value::as_str).collect(),
        Some(Value::Object(map)) => Some(map.keys().map(String::as_str).collect()),
        _ => None,
    };
    let Some(ids) = ids else { return false };
    let mut declared = BTreeSet::new();
    for id in ids.into_iter().filter(|id| !elsewhere.contains(*id)) {
        let Ok(name) = local::slug(id) else {
            return false;
        };
        if local::interface(root, id).is_err() {
            return false;
        }
        declared.insert(name);
    }
    if declared.is_empty() && matches!(root.join("modules").try_exists(), Ok(false)) {
        return true;
    }
    let Ok(entries) = sorted_entries(&root.join("modules")) else {
        return false;
    };
    entries.iter().all(|entry| {
        let Ok(kind) = entry.file_type() else {
            return false;
        };
        let name = entry.file_name();
        if kind.is_dir() && matches!(name.to_str(), Some("android" | "linux" | "windows" | "web")) {
            return true;
        }
        // The interface above has checked where a link leads.
        (entry.path().is_dir() && name.to_str().is_some_and(|s| declared.contains(s)))
            || (!declared.is_empty() && kind.is_file() && name == "Package.resolved")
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
    stock_copy: bool,
    native_views: bool,
    reasons: &mut Vec<NativeReason>,
) {
    use ManifestImpact::*;
    let no_ios_hatches =
        contract::native::hatches_on(manifest, "ios").is_ok_and(|words| words.is_empty());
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
            Some(NativeBinary) if key == "hatches" && no_ios_hatches => {}
            Some(NativeBinary)
                if key == "data"
                    && no_ios_hatches
                    && !native_views
                    && contract::native::data_words(manifest).is_ok() => {}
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
        "entitlements" => (
            "raw_entitlements_refused",
            "raw `host.ios.entitlements` dictionaries are refused".into(),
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
        "quiet_push_when_shown" if value == false => return,
        "frame_health" if !manifest.frame_health_core() => return,
        "renderer" if value == "platform" => return,
        "rust" if manifest.rust_mode("ios", true).ok() == Some("off") => return,
        "color_scheme_dark" if value.get("icons").is_none() => return,
        "worlds" | "surfaces" if value.as_object().is_some_and(|m| m.is_empty()) => return,
        "worlds" | "surfaces" if value.is_object() => (
            "world_unlinked",
            format!("build a standalone app on macOS to link the Rust crates in `{key}`"),
        ),
        "grants" | "link" | "modules" | "launch" | "widgets" | "live_activities" | "protocol_handlers"
        | "data" | "background_tasks"
            // Only the web reads `app-sources`. Every other module is an element's tag.
            if list.is_some_and(|l| l.iter().all(|v| key == "modules" && v == "app-sources")) =>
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

/// Native code in the app's directory. Of its folders, only `modules` and `worlds` hold any
/// that a build links, so Swift in a folder of scripts is no concern of the host.
fn scan_dir(
    root: &Path,
    template: &HostTemplate,
    unused_local_packages: bool,
    reasons: &mut Vec<NativeReason>,
) -> Result<(), StampError> {
    for entry in sorted_entries(root)? {
        let name = entry.file_name();
        let Some(s) = name.to_str() else { continue };
        if s.starts_with('.') {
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
            if s == "worlds" || s == "modules" && !unused_local_packages {
                refuse("native_module_dir", format!("native directory `{rel}/`"));
            }
        } else if meta.is_file() {
            if matches!(
                s,
                "app.rs"
                    | "app.c"
                    | "app.cpp"
                    | "app.zig"
                    | "app.lsr"
                    | "app.blood"
                    | "app.swift"
                    | "app.kt"
                    | "app.aln"
            ) {
                refuse(
                    "rust_app_code_unsupported",
                    format!("An app with {s} needs a standalone iOS build. Run `exact build ios --sdk simulator`, `exact build ios --sdk device --unsigned`, `--profile app-drop`, or `--profile app-store --release` from source without a host pack."),
                );
                continue;
            }
            if s == "app.ts" && !template.has_ibex_runtime() {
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
    app_code: bool,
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
    reasons.iter().all(|r| {
        if !module_supplies(r, local, app_code) {
            return false;
        }
        if r.key.as_deref() != Some("/host/ios/backgroundModes") {
            return true;
        }
        match local::ios_background_audio(manifest, packages.values().copied(), false) {
            Ok(true) => true,
            Ok(false) => {
                local::requests_remote_notification(manifest)
                    && local::refused_background_modes(manifest).next().is_none()
            }
            Err(_) => false,
        }
    })
}

/// Whether a link with the module SDK can add what the template lacks. An SDK that cannot run
/// `app.ts` adds a reason of its own.
pub fn module_supplies(reason: &NativeReason, local: bool, app_code: bool) -> bool {
    match reason.kind.as_str() {
        "native_module_dir" => local && reason.path.as_deref() == Some("modules"),
        "manifest_native_binary" => match reason.key.as_deref() {
            Some("/grants" | "/protocol_handlers" | "/host/ios/backgroundModes") => true,
            Some("/apple" | "/config" | "/packages") => local,
            _ => false,
        },
        "native_views_unsupported" => local,
        "ibex_runtime_unlinked" | "app_data_source" => app_code,
        "surface_not_linked"
        | "associated_domains_unlinked"
        | "keychain_groups_unlinked"
        | "app_groups_unlinked"
        | "mail_client_unlinked"
        | "clipboard_writer_unlinked"
        | "core_engine_unsupported" => true,
        _ => false,
    }
}

fn contract_reason(out: &mut Vec<NativeReason>, kind: &str, detail: impl Into<String>) {
    push(out, kind, detail, Some("app.contract"), None);
}

pub const TOUCH_ACTION_HINT: &str = r#"Use a literal `touch-action`. "auto" leaves scrolling to UIKit and "none" blocks it. Choose "pan-x", "pan-left" or "pan-right" for horizontal scrolling and "pan-y", "pan-up" or "pan-down" for vertical scrolling. You can combine one from each axis."#;

pub const WRAP_HINT: &str = "Write a literal `overflow-wrap=\"anywhere\"` or `\"break-word\"` on the outermost `text` of the paragraph. In a button, that is a `text` inside it.";

fn uikit_carries(plan: &Plan, node: &NodesRow, binding: &BindingsRow) -> bool {
    if binding.is_style(StyleId::TouchAction) && binding.direct_text(plan) == Some("manipulation") {
        // A zoomable scroll uses this value to turn off double-tap zoom.
        return node_bindings(plan, node).any(|b| b.is_prop(exact_schema::PropId::MaxZoom));
    }
    exact_core_plan::presentation::uikit_carries(plan, binding)
}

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
    let node = plan.node(NodesId(node));
    let id = node.bindings.iter().find(|&id| {
        let b = plan.binding(id);
        b.kind == BindingKind::Style && b.id == action as u16 && !uikit_carries(plan, &node, &b)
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

pub fn url_results(plan: &Plan) -> bool {
    exact_core_plan::any_command(plan, |name, n| {
        name == "canOpenURL" || name == "openURL" && n == 2
    })
}

fn classify_plan(
    plan: &Plan,
    map: &contract::SourceMap,
    app_dir: &Path,
    template: &HostTemplate,
    reasons: &mut Vec<NativeReason>,
) -> Result<(), StampError> {
    if exact_core_plan::host_facts::reads_frames(plan) {
        contract_reason(
            reasons,
            "frame_counts_unlinked",
            "Build from source to link the window counter for `exactFrames()`.",
        );
    }
    for refusal in exact_core_link::uikit_vertical_refusals(plan) {
        contract_reason(
            reasons,
            "uikit_style_unsupported",
            format!("{}. {}", refusal.message, refusal.repair),
        );
    }
    if !template.scroll_phase_and_flash
        && (exact_core_plan::geometry_scroll_phase(plan)
            || exact_core_plan::any_command(plan, |name, _| name == "flashScrollIndicators"))
    {
        contract_reason(
            reasons,
            "scroll_features_unlinked",
            "For scroll.phase or flashScrollIndicators, update the iOS host pack or build the app from source.",
        );
    }
    if !template.list_placement && exact_core_plan::lists::starts_at_end(plan) {
        contract_reason(
            reasons,
            "list_placement_unlinked",
            "For scroll-start=\"end\" on a list, update the iOS host pack or build the app from source.",
        );
    }
    if !template.url_results && url_results(plan) {
        contract_reason(
            reasons,
            "url_results_unlinked",
            "For canOpenURL or openURL(url, id), update the iOS host pack or build the app from source.",
        );
    }
    if !template.show_picker && exact_core_plan::any_command(plan, |name, _| name == "showPicker") {
        contract_reason(
            reasons,
            "show_picker_unlinked",
            "For showPicker, update the iOS host pack or build the app from source.",
        );
    }
    if plan
        .nodes
        .iter()
        .any(|node| scrolling_material(plan, &node))
    {
        contract_reason(
            reasons,
            "scrolling_material_unsupported",
            format!("{SCROLLING_MATERIAL} {MATERIAL_HINT}"),
        );
    }
    let admission = crate::popovers::inspect(plan, |_, _| false);
    if let Some(message) = admission.message() {
        use crate::popovers::{last_prop, single_constant_word};
        use exact_schema::PropId::*;
        let kind = "uikit_popover_unsupported";
        let word = |id, key| single_constant_word(plan, &last_prop(plan, &plan.node(id), key)?);
        // A bad action also disqualifies its menu and opener. Point at the action first.
        let shows_menu = |&&id: &&NodesId| {
            word(id, Popovertargetaction)
                .is_some_and(|s| exact_core_plan::native_tables::is_popover_show_action(&s))
                && plan.node(id).parent.is_some_and(|parent| {
                    word(parent, AccessibilityRole).as_deref() == Some("menu")
                        && word(parent, Id)
                            .is_some_and(|name| word(id, Popovertarget) == Some(name))
                })
        };
        let site = if let Some(id) = admission.invalid_previews.first() {
            Some((id, message.as_str()))
        } else if let Some(id) = admission.refused.iter().find(shows_menu) {
            let rule = r#"A menu action cannot show its own menu. Use popovertargetaction="hide" on the action and "show" on the button that opens the menu."#;
            Some((id, rule))
        } else {
            admission.refused.first().map(|id| (id, message.as_str()))
        };
        let location = site.and_then(|(id, rule)| {
            let index = id.0 as usize;
            let (_, (span, _)) = map.node(index)?;
            let (path, element) = map.source_token(span)?;
            let component = map.node_component_name(index)?;
            let detail = format!(
                "{path}:{}:{} {component} {element}. {rule}",
                span.line, span.col
            );
            Some((path, detail))
        });
        if let Some((path, detail)) = location {
            push(reasons, kind, detail, Some(path), None);
        } else {
            contract_reason(reasons, kind, message);
        }
    }
    for refusal in crate::kinds::kind_refusals(plan, true) {
        contract_reason(reasons, "uikit_kind_unsupported", refusal.message());
    }
    for (kind, check) in [
        ("delivery_check_unlinked", unlinked_delivery(plan)),
        ("geometry_unlinked", unlinked_geometry(plan)),
        ("audio_unlinked", unlinked_audio(plan)),
        ("video_policy_unlinked", unlinked_video_policy(plan)),
        ("video_seek_unlinked", unlinked_video_seek(plan)),
        ("video_events_unlinked", unlinked_video_events(plan)),
        ("video_cuts_unlinked", unlinked_video_cuts(plan)),
        ("video_start_unlinked", unlinked_video_start(plan)),
        ("video_poster_unlinked", unlinked_video_poster(plan)),
        ("video_part_unlinked", unlinked_video_part(plan)),
        ("video_picture_unlinked", unlinked_video_picture(plan)),
        ("list_placement_unlinked", unlinked_list_strip(plan)),
        ("list_pins_unlinked", unlinked_list_pins(plan)),
        ("list_selection_unlinked", unlinked_list_selection(plan)),
        (
            "split_reader_unlinked",
            unlinked_split_reader(plan).filter(|_| !template.split_presenter),
        ),
        ("visible_visits_unlinked", unlinked_visible_visits(plan)),
        ("pane_choice_unlinked", unlinked_pane_choice(plan)),
        ("inspector_width_unlinked", unlinked_inspector_width(plan)),
        ("sidebar_unlinked", unlinked_sidebar(plan)),
        ("decorations_unlinked", unlinked_field_decorations(plan)),
        ("atom_faces_unlinked", unlinked_atom_faces(plan)),
        ("orientationlock_unlinked", unlinked_orientationlock(plan)),
        ("wakelock_unlinked", unlinked_wakelock(plan)),
        ("brightness_unlinked", unlinked_brightness(plan)),
        ("scene_capture_unlinked", unlinked_scene_capture(plan)),
        ("sounds_unlinked", unlinked_sounds(plan)),
        (
            "reader_unlinked",
            unlinked_reader(plan).or_else(|| unlinked_editor_find(plan)),
        ),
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
    if !core {
        for name in exact_core_plan::music_without_host(plan) {
            contract_reason(
                reasons,
                "music_unlinked",
                format!("Remove `{name}` from the Contract. The simulator host cannot run it."),
            );
        }
    }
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
    if exact_core_plan::needs_popup(plan) || exact_core_plan::needs_checkbox(plan) {
        contract_reason(
            reasons,
            "form_metrics_required",
            "Build from source to measure a select or checkbox before layout.",
        );
    }
    if !template.date_metrics && crate::kinds::date_button(plan) {
        contract_reason(
            reasons,
            "date_metrics_required",
            "This host lacks localized date button measurements. Update the iOS host pack or build from source.",
        );
    }
    if exact_core_plan::needs_button_metrics(plan) {
        contract_reason(reasons, "button_metrics_required", "A literal -exact-control-size needs a per-app archive with the button metrics for this plan.");
    }
    for h in &plan.hatches {
        if h.platforms & Plan::hatch_platform_bit("ios") == 0 {
            continue;
        }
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
        } else if let Some(id) = style_binding(plan, node, style) {
            let name = style.replace('_', "-");
            let fix = if name == "overflow-wrap" {
                WRAP_HINT
            } else {
                "Remove it."
            };
            let detail = format!("The prebuilt iOS host cannot present `{name}` here. {fix}");
            binding_detail(node, id, detail)
        } else {
            (
                "app.contract",
                format!("UIKit cannot present style `{style}` on plan node {node}"),
            )
        };
        push(reasons, "uikit_style_unsupported", detail, Some(path), None);
    }
    let column = template.parse_style_column()?;
    let mut links = exact_core_link::dynamic_window(column, template.has_image_reader())
        .with_clipboard_writer(template.clipboard_writer);
    links.columns = Some(exact_core_link::apple_columns(false));
    links.native = Some(&const { NativeTables::DYNAMIC.with_vertical_text() });
    // Both templates use the UIKit player and the same style values.
    let relevant = |key: &str| core || key.starts_with("value.style.");
    let mut style_sites = BTreeSet::new();
    let admission = links
        .admit_on(AdmissionHost::UIKit, plan, |site, key| {
            if let Some(repair) = exact_core_plan::native_tables::video_repair(key) {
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

#[cfg(test)]
mod push_tests;

pub fn vertical_selection(plan: &Plan) -> bool {
    plan.nodes.iter().any(|node| {
        node_bindings(plan, &node).any(|b| exact_core_plan::selection_binding(plan, &b))
            && node_bindings(plan, &node).any(|b| {
                b.is_style(StyleId::WritingMode) && b.direct_text(plan) != Some("horizontal-tb")
            })
    })
}
