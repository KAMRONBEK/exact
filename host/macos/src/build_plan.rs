//! What `exact build macos --plan` checks without building.
use super::*;

/// The App Store sandbox rules out the grant even when the app makes no calls.
pub fn store_grant_refusal(manifest: &serde_json::Value) -> Option<&'static str> {
    let mut grants = manifest["grants"]
        .as_array()?
        .iter()
        .filter_map(|g| g.as_str());
    grants
        .any(|line| line.split_whitespace().next() == Some(exact_module_schema::local::PROCESS_RUN))
        .then_some("The Mac App Store sandbox restricts child programs. Remove process.run or build with --profile direct.")
}

/// The app's settings with the options that replace them.
pub(super) fn configured(
    app_dir: &Path,
    options: &MacosBuildOptions,
) -> Result<MacosAppConfig, BuildError> {
    let refused = |mut refusal: crate::MacosAdmissionRefusal| {
        refusal.range = fs::read_to_string(app_dir.join("app.json"))
            .ok()
            .and_then(|text| {
                crate::workspace::manifest_range("app.json", &text, refusal.key.as_deref()?)
            });
        BuildError::from(refusal)
    };
    let mut config = MacosAppConfig::load_mapped(app_dir, None).map_err(refused)?;
    if app_store(options) {
        config.mcp_relay = false;
        reject_if!(contract::delivery_file(app_dir).exists() => BuildError::Admission(
            "Remove delivery.json or use --profile direct. The Mac App Store supplies updates.".into()));
        let manifest = contract::Manifest::read(app_dir).map_err(BuildError::Admission)?;
        if let Some(reason) = store_grant_refusal(&manifest.json) {
            return Err(BuildError::Admission(reason.into()));
        }
    }
    if let Some(id) = &options.bundle_id_override {
        config.bundle_id = id.clone();
    }
    if let Some(v) = &options.version_override {
        config.version = v.clone();
    }
    if let Some(b) = &options.build_number_override {
        config.build_number = b.clone();
    }
    config.validate().map_err(BuildError::Admission)?;
    config
        .check_containers(app_dir)
        .map_err(|e| refused(crate::admit::keyed("host.macos.manifest", e)))?;
    Ok(config)
}

pub(super) fn app_store(options: &MacosBuildOptions) -> bool {
    options.profile == Some(exact_toolchain_api::DistributionProfile::AppStore)
}

/// Selected providers already contribute device permissions, including camera and microphone.
pub(super) fn sandbox(
    packages: &mut local::Packages,
    plan: &Plan,
    config: &MacosAppConfig,
    manifest: &contract::Manifest,
    ibc: Option<&[u8]>,
    online: bool,
) {
    let app = &manifest.json;
    let grants = app["grants"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|g| g.as_str());
    // The `app.ts` HTTP carrier listens on loopback to connect URLSession to the approved address.
    // Compiled app code uses URLSession directly without a relay and needs only network.client.
    let ibex_http = exact_apple_tool::build::app_http(ibc);
    let http = ibex_http || (config.app_code && app_code::sends(&manifest.json));
    let mut server = ibex_http || app.pointer("/host/macos/mcpHttp").is_some();
    let mut client = http
        || online
        || !plan.fetches.is_empty()
        || contract::needs_network_source(plan)
        || exact_apple_tool::build::downloads_models(plan, "macos")
        || exact_module_schema::local::uses_sign_in(plan, "google")
        || exact_apple_tool::build::app_socket(ibc, &manifest.data_actor());
    for grant in grants {
        match grant.split_whitespace().next() {
            Some("net.fetch" | "net.websocket") => client = true,
            Some("net.listen" | "net.listen.loopback") => server = true,
            _ => {}
        }
    }
    let files = config.workspace.is_some()
        || !config.documents.is_empty()
        || exact_core_plan::file_inputs(plan).next().is_some()
        || local::approves(app, "fs.read doc:/")
        || local::approves(app, "fs.write doc:/");
    let keys = &mut packages.entitlements;
    keys.insert("com.apple.security.app-sandbox");
    if client {
        keys.insert("com.apple.security.network.client");
    }
    if server {
        keys.insert("com.apple.security.network.server");
    }
    if files {
        keys.insert("com.apple.security.files.user-selected.read-write");
    }
}

pub(super) fn store_category(
    config: &mut MacosAppConfig,
    manifest: &contract::Manifest,
) -> Result<(), &'static str> {
    let key = "LSApplicationCategoryType";
    let category = exact_apple_stamp::plist::application_category(manifest).ok_or(
        r#"Set categories in app.json to include an Apple category, for example ["productivity"]."#,
    )?;
    // macOS reads LSApplicationCategoryType-macos in place of the plain key.
    let written = config.info_keys.keys().any(|k| k.starts_with(key));
    config.info_keys.insert(key.into(), category.into());
    if written {
        return Err("Remove LSApplicationCategoryType and its platform variants from infoPlist and use categories in app.json.");
    }
    Ok(())
}

fn permits_helper(options: &MacosBuildOptions) -> bool {
    use exact_toolchain_api::DistributionProfile::Direct;
    !options.unsigned && matches!(options.profile, None | Some(Direct))
}

/// Check a distribution mode that cannot sign a nested executable.
pub fn require_no_helper(app_dir: &Path) -> Result<(), String> {
    if let Some(reason) = crate::resources::helper_blocker(app_dir, false, false, false)? {
        return Err(reason.into());
    }
    Ok(())
}

pub(super) fn admit_helpers(
    app: &Path,
    options: &MacosBuildOptions,
    use_pack: bool,
) -> Result<(), BuildError> {
    let signed_direct = permits_helper(options);
    if signed_direct && !use_pack {
        return Ok(());
    }
    let reason = crate::resources::helper_blocker(app, signed_direct, options.release, use_pack)
        .map_err(BuildError::Admission)?;
    if let Some(reason) = reason {
        return Err(BuildError::Admission(reason.into()));
    }
    Ok(())
}

pub(super) fn account_signing() -> String {
    format!("{ACCOUNT_SIGNING_REMEDY} Supply --provisioning-profile for a signed release or use --unsigned and sign externally.")
}

/// The settings of signed updates, if this kind of product can have them. A host pack is one Core
/// archive, so it also refuses the other apps that need more.
pub(super) fn admit_updates(
    app_dir: &Path,
    (header, sources): (&mut String, &mut Vec<PathBuf>),
    packages: &local::Packages,
    origin: bool,
    use_pack: bool,
    gpu: bool,
) -> Result<Option<Vec<u8>>, String> {
    if packages.declared_widgets().is_some() {
        reject_if!(use_pack => "Contract widgets need a dedicated build. Omit the host pack options.".into());
    }
    reject_if!(use_pack && packages.mac_widgets.is_some() =>
        "host.macos.widgetBundle needs a dedicated build. Omit the host pack options.".into());
    let updates = delivery::prepare(app_dir, header, sources, packages)
        .map_err(|e| format!("configure Mac updates: {e}"))?;
    reject_if!(updates.is_some() && origin =>
        "macOS signed updates require an ordinary plan. Remove delivery.json from this Origin build.".into());
    reject_if!(use_pack && (origin || updates.is_some() || gpu) =>
        "macOS host packs need a single Core archive. Omit host-pack flags for Origin, delivery, worlds, surfaces or shader canvases.".into());
    Ok(updates)
}

/// Refuse what the build refuses in the source, and list what it needs to sign.
pub fn record_signing_plan(
    result: &mut serde_json::Value,
    app_dir: &Path,
    options: &MacosBuildOptions,
    use_pack: bool,
    blockers: &mut Vec<String>,
) -> Result<Option<&'static str>, BuildError> {
    let app_dir = &resolve(app_dir)?;
    let mut config = configured(app_dir, options)?;
    // Plans inspect destinations without opening any resource files.
    if let Some(reason) = crate::resources::helper_blocker(
        app_dir,
        permits_helper(options),
        options.release,
        use_pack,
    )
    .map_err(BuildError::Admission)?
    {
        blockers.push(reason.into());
    }
    let (plan, map, envelope, account) = compile_mapped_app(None, app_dir, None)?;
    let (whole, sites) = match map.unpruned() {
        Some((plan, map)) => (plan, map),
        None => (&plan, &map),
    };
    let origin = envelope.is_some();
    crate::admit::check_build_plan(
        whole,
        app_dir,
        sites,
        origin,
        account.is_some(),
        options.release,
    )
    .map_err(|refusals| presentation(whole.clone(), sites.clone(), refusals))?;
    let standalone = !use_pack && !origin;
    config
        .admit_document(&plan, origin, use_pack)
        .map_err(|r| presentation(plan.clone(), map.clone(), vec![r]))?;
    let (manifest, streams) = admit_manifest(
        mapped_manifest(app_dir, Some(&map)).map_err(BuildError::Admission)?,
        &plan,
        standalone,
        !use_pack && account.is_some(),
        options.release,
    )
    .map_err(BuildError::Admission)?;
    if app_store(options) {
        if let Err(reason) = store_category(&mut config, &manifest) {
            blockers.push(reason.into());
        }
    }
    result["info_plist"] = serde_json::json!(config.info_keys);
    if use_pack && crate::calls::live_queries(&plan, app_dir, &config) {
        return Err(BuildError::Admission(
            exact_apple_tool::build::queries::MAC_STANDALONE.into(),
        ));
    }
    if use_pack && config.app_code {
        let refusal = exact_apple_tool::build::app_code::standalone(
            exact_apple_tool::build::app_code::file_name_in(app_dir),
        );
        return Err(BuildError::Admission(refusal));
    }
    if use_pack && config.store {
        crate::calls::store_package(app_dir, &config, use_pack).map_err(BuildError::Admission)?;
    }
    let mut packages =
        local::macos_mapped(&plan, app_dir, Some(&map)).map_err(BuildError::Admission)?;
    if app_store(options) {
        let calls = crate::calls::compile_mapped(
            &plan,
            app_dir,
            Some(&map),
            &config,
            origin,
            options.release,
            packages.declared_widgets(),
        )?;
        sandbox(
            &mut packages,
            &plan,
            &config,
            &manifest,
            calls.ibc.as_deref(),
            account.is_some() || !streams.is_empty(),
        );
    }
    let unused = (&mut String::new(), &mut Vec::new());
    admit_updates(
        app_dir,
        unused,
        &packages,
        origin,
        use_pack,
        draws_with_gpu(&manifest, &plan),
    )
    .map_err(BuildError::Admission)?;
    local::check_apple_client(&plan, &manifest.json, &config.bundle_id)
        .map_err(BuildError::Admission)?;
    let widget_group = widgets::group(&manifest, &packages, &config.bundle_id);
    let groups = app_groups(&manifest, widget_group.as_deref());
    let missing_profile = app_store(options) && options.provisioning_profiles.is_empty();
    let signing = if missing_profile {
        check_nested(&groups, options, &packages)
    } else {
        check_signing(options, &packages, account.is_some())
            .and_then(|_| check_groups(&groups, widget_group.as_deref(), options, &packages))
    };
    if let Err(error) = signing {
        blockers.push(error.to_string());
    }
    if missing_profile {
        blockers.push(STORE_SIGNING.into());
    }
    if app_store(options)
        || packages.needs_profile()
        || !groups.is_empty()
        || !config.swift_entitlements.is_empty()
    {
        result["entitlements"] = crate::plist::module_entitlements_with_extra(
            &packages,
            &config.bundle_id,
            !options.release,
            &groups,
            &config.swift_entitlements,
        )
        .into();
    }
    if blockers.is_empty() && options.unsigned && (packages.needs_profile() || provisioned(&groups))
    {
        result["steps"] = serde_json::json!([EXTERNAL_PROFILE]);
        return Ok(Some(EXTERNAL_PROFILE));
    }
    Ok(None)
}

pub(super) fn check_widget_signing(
    options: &MacosBuildOptions,
    packages: &local::Packages,
) -> Result<(), BuildError> {
    if packages
        .declared_widgets()
        .is_some_and(|widget| widget.requires_secrets())
        && (!options.unsigned || !options.release)
    {
        return Err(BuildError::GroupProfile("A widget that reads the Keychain needs two profiles. Build with --release --unsigned and sign both bundles externally.".into()));
    }
    Ok(())
}

pub(super) fn check_signing(
    options: &MacosBuildOptions,
    packages: &local::Packages,
    account: bool,
) -> Result<(), BuildError> {
    check_widget_signing(options, packages)?;
    let identity = options.signing_identity.is_some();
    if app_store(options) && (!options.release || options.unsigned) {
        return Err(BuildError::Admission(
            "Use --release without --unsigned for a sandboxed Mac App Store build.".into(),
        ));
    }
    if !options.provisioning_profiles.is_empty() {
        if !options.release
            || (!app_store(options) && !permits_helper(options))
            || matches!(
                package::identity(options.signing_identity.as_deref()),
                None | Some("-")
            )
        {
            return Err(BuildError::Admission(
                "Use --provisioning-profile with a signed direct or app-store Mac release.".into(),
            ));
        }
        return Ok(());
    }
    if packages.needs_profile() && (!options.unsigned || identity) {
        return Err(BuildError::ExternalSigning);
    }
    if account && identity {
        return Err(BuildError::Admission(account_signing()));
    }
    Ok(())
}

pub(super) fn app_groups<'a>(
    manifest: &'a contract::Manifest,
    widget: Option<&'a str>,
) -> Vec<&'a str> {
    manifest.json["host"]["macos"]["appGroups"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|id| id.as_str())
        .filter(|id| Some(*id) != widget)
        .chain(widget)
        .collect()
}

pub(super) fn provisioned(groups: &[&str]) -> bool {
    groups.iter().any(|id| id.starts_with("group."))
}

/// What no signing option of this build can satisfy.
fn check_nested(
    groups: &[&str],
    options: &MacosBuildOptions,
    packages: &local::Packages,
) -> Result<(), BuildError> {
    reject_if!(app_store(options) && packages.mac_widgets.is_some() =>
        BuildError::Admission("A Mac App Store widget needs its own provisioning profile. Remove the widget declaration (widgets or host.macos.widgetBundle) or sign the app and widget separately outside Exact.".into()));
    let mut teams = groups
        .iter()
        .filter(|id| !id.starts_with("group."))
        .filter_map(|id| id.split_once('.').map(|(team, _)| team));
    if let Some(team) = teams.next() {
        if teams.any(|other| other != team) {
            return Err(BuildError::Admission(
                "Use one signing team for all entries in host.macos.appGroups.".into(),
            ));
        }
    }
    Ok(())
}

pub(super) fn check_groups(
    groups: &[&str],
    widget_group: Option<&str>,
    options: &MacosBuildOptions,
    packages: &local::Packages,
) -> Result<(), BuildError> {
    check_nested(groups, options, packages)?;
    let widget_groups = widgets::shared_groups(packages, groups, &widget_group);
    let shared = widget_groups.iter().find(|g| g.starts_with("group."));
    let count = options.provisioning_profiles.len();
    if count > 1 + usize::from(shared.is_some()) {
        return Err(BuildError::GroupProfile("Supply only the app's --provisioning-profile. This build has no widget sharing a provisioned group.".into()));
    }
    let Some(first) = groups.first() else {
        return Ok(());
    };
    let identity = package::identity(options.signing_identity.as_deref());
    if let Some(group) = shared {
        if count != 2 && (!options.unsigned || identity.is_some()) {
            let source = if widget_group.is_some() {
                "Contract widgets"
            } else {
                "host.macos.widgetBundle"
            };
            return Err(BuildError::GroupProfile(format!(
                "The app and {source} need two profiles for shared App Group {group}. Pass --release --sign-identity <identity> and --provisioning-profile once for the app and once for the widget, or use --release --unsigned and sign both externally."
            )));
        }
    } else if let Some(group) = groups.iter().find(|id| id.starts_with("group.")) {
        if count == 0 && (!options.unsigned || identity.is_some()) {
            return Err(BuildError::GroupProfile(format!("App Group {group} requires --provisioning-profile or external signing. Run exact build macos --release --unsigned, embed a provisioning profile authorizing the app's entitlements and sign with the emitted plist.")));
        }
    } else if !packages.needs_profile()
        && (options.unsigned || matches!(identity, None | Some("-")))
    {
        return Err(identity_required(first));
    }
    Ok(())
}

fn identity_required(group: &str) -> BuildError {
    BuildError::GroupIdentity(format!("App Group {group} requires its team's signature. Run exact build macos --release --sign-identity <identity> with that team's identity."))
}

pub(super) fn verify_team(group: &str, output: &str) -> Result<(), BuildError> {
    let team = group.split_once('.').unwrap().0;
    if package::signing_team(output) == Some(team) {
        Ok(())
    } else {
        Err(identity_required(group))
    }
}
