//! Native update authority stored inside each signed artifact (LLP 1172.008.003 D6).
use super::*;
use crate::closure::{
    check_ota_containment, solve_closure, AppModulePlan, ArtifactKind, ArtifactPlan,
    ArtifactRequirements, ArtifactSurfaceSet, EmbedMode,
};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Release {
    pub target: Target,
    pub surface: ArtifactSurfaceSet,
    pub grants: BTreeSet<GrantSpec>,
    pub implementations: BTreeMap<String, String>,
    /// What the grant of `process.run` names.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub programs: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub swift_pins: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub protocol_routes: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub background_audio: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub remote_notification: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub push_wakes: bool,
    /// Older delegates encode only the data field of PushMessage.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub push_action: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub info_keys: BTreeMap<String, Value>,
}

impl Release {
    pub const CAPABILITY_PREFIX: &'static str = "exact.module.v1.";

    /// Delivery compares sets, so hash each requirement separately. Removing a
    /// package drops its requirements without changing the remaining identities.
    pub fn delivery_capabilities(&self) -> BTreeSet<String> {
        let mut capabilities = BTreeSet::new();
        let mut add = |kind: &str, value: serde_json::Value| {
            let encoded = serde_json::json!([
                self.target,
                self.surface.artifact_kind,
                self.surface.artifact_id,
                kind,
                value
            ]);
            capabilities.insert(format!(
                "{}{:x}",
                Self::CAPABILITY_PREFIX,
                Sha256::digest(encoded.to_string())
            ));
        };
        for entry in &self.surface.entries {
            add("entry", serde_json::json!(entry));
        }
        for item in &self.implementations {
            add("provider", serde_json::json!(item));
        }
        for grant in &self.grants {
            add("grant", serde_json::json!(grant));
        }
        for program in &self.programs {
            add(PROCESS_RUN, serde_json::json!(program));
        }
        if self.background_audio {
            add("UIBackgroundModes", serde_json::json!("audio"));
        }
        if self.remote_notification {
            add("UIBackgroundModes", serde_json::json!(REMOTE_NOTIFICATION));
        }
        if self.push_action {
            add("event", serde_json::json!([PUSH_MESSAGE, "data", "action"]));
        } else if self.push_wakes {
            add("event", serde_json::json!(PUSH_MESSAGE));
        }
        for item in &self.info_keys {
            add("Info.plist", serde_json::json!(item));
        }
        for item in &self.protocol_routes {
            add("route", serde_json::json!(item));
        }
        for item in &self.swift_pins {
            add("pin", serde_json::json!(item));
        }
        capabilities
    }

    /// A candidate can drop a package or use a public sibling. Native changes
    /// always require a fresh artifact, even with an unchanged public schema.
    pub fn check(&self, candidate: &Self) -> Result<(), String> {
        let id = &self.surface.artifact_id;
        if self.target == Target::Web {
            return Err("web providers require a new immutable publication".into());
        }
        if candidate.target != self.target {
            return Err(format!("{id}: target changed"));
        }
        check_ota_containment(
            std::slice::from_ref(&self.surface),
            std::slice::from_ref(&candidate.surface),
        )
        .map_err(|errors| format!("{id}: {}", errors[0].reason))?;
        if let Some(grant) = candidate.grants.difference(&self.grants).next() {
            return Err(format!("{id}: new grant {grant:?} requires a new binary"));
        }
        if let Some(program) = candidate.programs.difference(&self.programs).next() {
            return Err(format!(
                "{id}: adding {program} to {PROCESS_RUN} requires a new binary"
            ));
        }
        if candidate.remote_notification && !self.remote_notification {
            return Err(format!(
                "{id}: adding remote-notification requires a new binary"
            ));
        }
        if candidate.push_wakes && !self.push_wakes {
            return Err(format!("{id}: adding pushmessage requires a new binary"));
        }
        if candidate.push_wakes && candidate.push_action != self.push_action {
            return Err(format!(
                "{id}: changing the pushmessage action field requires a new binary"
            ));
        }
        if candidate.background_audio && !self.background_audio {
            return Err(format!(
                "{id}: adding audio to host.ios.backgroundModes requires a new binary"
            ));
        }
        for (key, value) in &candidate.info_keys {
            if self.info_keys.get(key) != Some(value) {
                return Err(format!(
                    "{id}: changed infoPlist.{key} requires a new binary"
                ));
            }
        }
        for (scheme, route) in &candidate.protocol_routes {
            if self.protocol_routes.get(scheme) != Some(route) {
                return Err(format!(
                    "{id}: changed protocol handler for {scheme} requires a new binary"
                ));
            }
        }
        for (identity, digest) in &candidate.swift_pins {
            if self.swift_pins.get(identity) != Some(digest) {
                return Err(format!(
                    "{id}: changed Swift dependency {identity} requires a new binary"
                ));
            }
        }
        for pkg in candidate
            .surface
            .entries
            .iter()
            .map(|e| &e.package_id)
            .chain(candidate.implementations.keys())
        {
            let hash = candidate
                .implementations
                .get(pkg)
                .ok_or_else(|| format!("{id}: no implementation for {pkg}"))?;
            if self.implementations.get(pkg) != Some(hash) {
                return Err(format!(
                    "{id}: changed {pkg} implementation requires a new binary"
                ));
            }
        }
        Ok(())
    }
}

/// App navigation owns cold entries. A scheme never chooses a pending
/// provider call. Distribution-only and browser roles require separate builds.
pub fn protocol_routes(app: &Path) -> Result<BTreeMap<String, String>, String> {
    routes(&read_manifest(app)?)
}

pub(super) fn read_manifest(app: &Path) -> Result<Value, String> {
    let path = app.join("app.json");
    let mut json = if path.try_exists().map_err(|e| e.to_string())? {
        let bytes = fs::read(child(app, "app.json")?).map_err(|e| e.to_string())?;
        serde_json::from_slice(&bytes).map_err(|e| e.to_string())?
    } else {
        Value::Null
    };
    super::variant::apply_variant(&mut json)?;
    Ok(json)
}

fn routes(manifest: &Value) -> Result<BTreeMap<String, String>, String> {
    let mut schemes = BTreeSet::new();
    let mut routes = BTreeMap::new();
    let Some(handlers) = manifest.get("protocol_handlers") else {
        return Ok(routes);
    };
    for (i, handler) in handlers
        .as_array()
        .ok_or("app.json protocol_handlers must be an array")?
        .iter()
        .enumerate()
    {
        let invalid = || {
            format!("app.json protocol_handlers[{i}]: use a unique scheme and an absolute app path with one %s")
        };
        let scheme = handler["protocol"]
            .as_str()
            .ok_or_else(invalid)?
            .to_ascii_lowercase();
        let url = handler["url"].as_str().ok_or_else(invalid)?;
        if !valid_scheme(&scheme)
            || !schemes.insert(scheme.clone())
            || !url.starts_with('/')
            || url.starts_with("//")
            || url.matches("%s").count() != 1
            || url.contains(['#', '\\', '\u{2028}', '\u{2029}'])
            || url.chars().any(char::is_control)
        {
            return Err(invalid());
        }
        let archive_only = handler
            .get("distribution_only")
            .map(|v| v.as_bool().ok_or_else(invalid))
            .transpose()?
            .unwrap_or(false);
        if !archive_only && !matches!(scheme.as_str(), "http" | "https") {
            routes.insert(scheme, url.to_owned());
        }
    }
    Ok(routes)
}

fn implementation(
    app: &Path,
    id: &str,
    target: Target,
    files: Vec<PathBuf>,
) -> Result<String, String> {
    let mut digest = Sha256::new();
    let root = Path::new("modules").join(slug(id)?);
    let provider = root.join(target.as_str());
    let shared = root.join("apple");
    for file in files {
        let path = relative(app, &file);
        if !path.starts_with(&provider) && !(target.is_apple() && path.starts_with(&shared)) {
            continue;
        }
        let name = path
            .to_str()
            .ok_or("module path is not UTF-8")?
            .replace('\\', "/");
        digest.update((name.len() as u64).to_be_bytes());
        digest.update(name.as_bytes());
        if target.is_apple() && file.is_symlink() {
            let link = mac_framework_alias(&file)?;
            digest.update(b"framework-alias\0");
            digest.update(Sha256::digest(link.as_os_str().as_encoded_bytes()));
        } else if file.is_dir() {
            digest.update(b"folder\0");
        } else {
            let bytes = fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            digest.update(Sha256::digest(bytes));
        }
    }
    Ok(format!("{:x}", digest.finalize()))
}

/// Name a file by its place beside the app, which two checkouts share.
fn relative(app: &Path, file: &Path) -> PathBuf {
    let common = app
        .components()
        .zip(file.components())
        .take_while(|(a, b)| a == b)
        .count();
    let up = app.components().skip(common).map(|_| Path::new(".."));
    let down = file
        .components()
        .skip(common)
        .map(|c| Path::new(c.as_os_str()));
    up.chain(down).collect()
}

// SwiftPM locks the combined graph once. Dropping a library may remove
// its pins, but cannot change the identity or revision of any surviving pin.
fn swift_pins(app: &Path) -> Result<BTreeMap<String, String>, String> {
    let path = child(&app.join("modules"), "Package.resolved")?;
    let doc: Value = serde_json::from_slice(&fs::read(&path).map_err(|e| e.to_string())?)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let mut pins = BTreeMap::new();
    for pin in doc["pins"]
        .as_array()
        .ok_or("Package.resolved: expected SwiftPM v2 or v3 pins")?
    {
        let id = pin["identity"]
            .as_str()
            .ok_or("missing Swift package identity")?;
        let digest =
            crate::digest::sha256_hex(&serde_json::to_vec(pin).map_err(|e| e.to_string())?);
        if pins.insert(id.to_lowercase(), digest).is_some() {
            return Err(format!("duplicate Swift pin {id}"));
        }
    }
    Ok(pins)
}

#[cfg(test)]
pub(super) fn release_for(
    app: &Path,
    target: Target,
    artifact: &str,
    packages: &[&str],
) -> Result<Release, String> {
    selected_release(
        app,
        &exact_plan::Plan::default(),
        target,
        artifact,
        packages,
        vec![],
        None,
    )
}

type LinkedCalls = Vec<(ModuleSchema, BTreeMap<String, String>)>;

/// Only the app's surface and grants belong in its update receipt.
pub struct IosBundles {
    pub app_id: String,
    pub extensions: BTreeSet<String>,
    pub requirements: Vec<ArtifactRequirements>,
}

impl IosBundles {
    fn select(
        &self,
        manifest: &Value,
        schemas: &mut [ModuleSchema],
        artifacts: &mut Vec<ArtifactPlan>,
    ) -> Result<(), String> {
        for id in &self.extensions {
            artifacts.push(ArtifactPlan {
                kind: ArtifactKind::Extension,
                id: id.clone(),
                reached_symbols: vec![],
                link_ahead_slices: vec![],
                opted_in_activation_roots: vec![],
            });
        }
        let mut seen = BTreeSet::new();
        for entry in manifest["host"]["ios"]["appGroups"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let group = entry
                .as_str()
                .or_else(|| entry["id"].as_str())
                .ok_or("Set the group id in host.ios.appGroups.")?;
            if !seen.insert(group) {
                return Err(format!("List {group} only once in host.ios.appGroups."));
            }
            let Some(module) = entry["module"].as_str() else {
                continue;
            };
            let name = format!("group:{group}/");
            let grant = GrantSpec::Capability { name: name.clone() };
            let Some(schema) = schemas.iter_mut().find(|schema| {
                schema.package_id == module
                    && schema
                        .slices
                        .first()
                        .is_some_and(|core| core.grants.contains(&grant))
            }) else {
                return Err(format!(
                    "host.ios.appGroups requires a selected {module} with `requires {name}`. Select that module or remove {group}."
                ));
            };
            // Sharing the container links neither the module's calls nor its other grants.
            let slice = format!("group-{}", schema.slices.len());
            schema.slices.push(SliceDecl {
                name: slice.clone(),
                grants: vec![grant],
                contributions: vec![BundleContribution::AppGroup {
                    group_id: group.into(),
                }],
                link_unit: String::new(),
                shared_rust_core: None,
                host_services: vec![],
                required_config_keys: vec![],
                doc: String::new(),
            });
            let link = (module.to_owned(), slice);
            artifacts[0].link_ahead_slices.push(link.clone());
            for id in entry["extensions"].as_array().into_iter().flatten() {
                let Some(extension) = artifacts[1..].iter_mut().find(|a| id == &a.id) else {
                    return Err(format!("host.ios.appGroups names {id} for {group}. Use the bundle ID of an extension in this build."));
                };
                extension.link_ahead_slices.push(link.clone());
            }
        }
        Ok(())
    }
}

fn selected_release(
    app: &Path,
    plan: &exact_plan::Plan,
    target: Target,
    artifact: &str,
    packages: &[&str],
    providers: LinkedCalls,
    bundles: Option<&mut IosBundles>,
) -> Result<Release, String> {
    let app = dunce::canonicalize(app).map_err(|e| e.to_string())?;
    let mut schemas = Vec::new();
    let mut implementations = BTreeMap::new();
    let mut slices = vec![];
    let manifest = read_manifest(&app)?;
    let mut config_values = BTreeMap::<String, BTreeMap<_, _>>::new();
    for (schema, digests) in providers {
        let id = &schema.package_id;
        let provider = schema.default_provider(target).into_iter();
        for key in (schema.slices.iter().flat_map(|s| &s.required_config_keys))
            .chain(provider.flat_map(|p| &p.required_config_keys))
        {
            if let Some(value) = manifest["config"][id][key].as_str() {
                let values = config_values.entry(id.clone()).or_default();
                values.insert(key.clone(), value.into());
            }
        }
        for slice in &schema.slices {
            if target == Target::Linux {
                for grant in &slice.grants {
                    approved_capability(&manifest, id, grant)?;
                }
            }
            slices.push((id.clone(), slice.name.clone()));
        }
        implementations.extend(digests);
        schemas.push(schema);
    }
    let mut uses_swift_sdk = false;
    let mut protocol_routes = routes(&manifest)?;
    let approvals = if target == Target::Android && !packages.is_empty() {
        android_manifest(&app)?
    } else {
        None
    };
    let mut transport = None;
    let mut speech = None;
    for id in packages {
        if *id == MAPS_PROVIDER {
            let level = maps::Level::of(plan);
            let layers = level >= maps::Level::Layers;
            // Apple updates can drop the separately recorded overlay implementation.
            let schema = maps::projected(match target {
                Target::Web => level,
                _ => maps::Level::Layers,
            });
            let digest = if target == Target::Web {
                let url = manifest["config"][MAPS]["styleUrl"]
                    .as_str()
                    .unwrap_or_default();
                config_values.insert(
                    MAPS.into(),
                    BTreeMap::from([("styleUrl".into(), url.into())]),
                );
                crate::digest::sha256_hex(maps::web(level).as_bytes())
            } else {
                if level.has_points() {
                    implementations.insert(
                        format!("{MAPS}/points"),
                        crate::digest::sha256_hex(maps::SWIFT_POINTS),
                    );
                }
                if layers {
                    implementations.insert(
                        format!("{MAPS}/layers"),
                        crate::digest::sha256_hex(maps::LAYERS),
                    );
                }
                if level.has_user() {
                    implementations.insert(
                        format!("{MAPS}/user"),
                        crate::digest::sha256_hex(maps::USER),
                    );
                }
                crate::digest::sha256_hex(maps::SWIFT)
            };
            implementations.insert(MAPS.into(), digest);
            slices.push((MAPS.into(), schema.slices[0].name.clone()));
            schemas.push(schema);
            continue;
        }
        if !app_owned(id) {
            let name = provider_interface(id);
            if !implementations.contains_key(name) {
                return Err(format!(
                    "Select the Apple provider for {name} before recording its calls"
                ));
            }
            continue;
        }
        let (unit, files) = Workspace::read_inputs(&app, id, &[target])?;
        check_operation_modes(plan, &unit.schema)?;
        if target.is_apple() {
            let root = app.join("modules").join(slug(id)?);
            uses_swift_sdk |= [target.as_str(), "apple"].iter().any(|folder| {
                let sdk = root.join(folder).join("SDK");
                files.iter().any(|file| file.starts_with(&sdk))
            });
        }
        let pkg = id.to_string();
        let mut implementation = implementation(&app, id, target, files)?;
        if let Some(xml) = &approvals {
            implementation = crate::digest::sha256_hex(&[implementation.as_bytes(), xml].concat());
        }
        let grants = &unit.schema.slices[0].grants;
        if target == Target::Linux {
            linux_access(&unit.schema)?;
        }
        if target == Target::Android {
            records_location(&app, &unit.schema)?;
            launches(&app, &unit.schema)?;
        }
        if matches!(target, Target::Linux | Target::Windows) {
            for grant in grants {
                approved_capability(&manifest, id, grant)?;
            }
        }
        if target.is_apple() {
            let approvals = apple_access(&app, id, target, grants).map_err(|e| e.message)?;
            let requires = |grant| approvals.names.iter().any(|name| name == grant);
            if requires(apple::CALLS) {
                if let Some(first) = transport.replace(id) {
                    return Err(format!("Both {first} and {id} require device.calls. Keep call handling in one iOS provider."));
                }
            } else if requires("speech.recognize") && requires("media.microphone") {
                speech = Some(id);
            }
            for scheme in &approvals.schemes {
                protocol_routes.remove(scheme);
            }
            if !grants.is_empty() {
                let bytes =
                    serde_json::to_vec(&(implementation, approvals)).map_err(|e| e.to_string())?;
                implementation = crate::digest::sha256_hex(&bytes);
            }
        }
        let projection = serde_json::to_vec(&(implementation, unit.defaults, unit.origins))
            .map_err(|e| e.to_string())?;
        implementations.insert(pkg.clone(), crate::digest::sha256_hex(&projection));
        slices.push((pkg, "core".to_string()));
        schemas.push(unit.schema);
    }
    if let (Some(calls), Some(capture)) = (transport, speech) {
        return Err(format!("{capture} uses speech.recognize with the microphone and can replace the audio session for {calls}. Remove {capture} or the provider requiring device.calls."));
    }

    let push_wakes = target == Target::Ios && push_messages(plan);
    let remote_notification = target == Target::Ios && ios_remote_notification(&manifest, plan)?;
    let background_audio = if target == Target::Ios {
        // `inspect` has the plan and refuses a request that nothing plays for.
        ios_background_audio(&manifest, [], true)?
    } else {
        false
    };
    let swift_pins = if uses_swift_sdk && app.join("modules/Package.resolved").exists() {
        swift_pins(&app)?
    } else {
        BTreeMap::new()
    };
    let mut plan = AppModulePlan {
        app_id: artifact.into(),
        target,
        profile: DistributionProfile::Direct,
        embed_mode: EmbedMode::Standalone,
        selected_providers: Default::default(),
        config_values,
        acknowledged_privileged: Default::default(),
        artifacts: vec![ArtifactPlan {
            kind: ArtifactKind::MainExecutable,
            id: artifact.into(),
            reached_symbols: vec![],
            link_ahead_slices: slices,
            opted_in_activation_roots: vec![],
        }],
    };
    if let Some(bundles) = &bundles {
        bundles.select(&manifest, &mut schemas, &mut plan.artifacts)?;
    }
    let result =
        solve_closure(&schemas.iter().collect::<Vec<_>>(), &plan).map_err(|e| e[0].to_string())?;
    let main = |kind| kind == ArtifactKind::MainExecutable;
    let grants = result
        .artifact_requirements
        .iter()
        .find(|row| main(row.artifact_kind))
        .ok_or("missing app requirements")?
        .grants
        .clone();
    if target.is_apple() {
        apple::check_apple_grants(&manifest, &grants, target)?;
    }
    if let Some(bundles) = bundles {
        for row in &result.artifact_requirements {
            if row.artifact_kind != ArtifactKind::Extension {
                continue;
            }
            let id = &row.artifact_id;
            for grant in &row.grants {
                let name = approved_capability(&manifest, id, grant)?;
                let permitted = install::group_id(name).is_some_and(|group| {
                    row.contributions.contains(&BundleContribution::AppGroup {
                        group_id: group.into(),
                    })
                });
                if !permitted {
                    return Err(format!("Remove {name} from {id}. An extension can use only its own host.ios.appGroups grants."));
                }
            }
        }
        bundles.requirements = result.artifact_requirements;
    }
    let surface = result
        .artifact_surfaces
        .into_iter()
        .find(|row| main(row.artifact_kind))
        .ok_or("missing app surface")?;
    let mut programs = BTreeSet::new();
    let runs =
        |grant: &GrantSpec| matches!(grant, GrantSpec::Capability { name } if name == PROCESS_RUN);
    if grants.iter().any(runs) {
        programs.extend(self::programs(&manifest).map(str::to_owned));
    }
    Ok(Release {
        target,
        surface,
        programs,
        grants,
        implementations,
        swift_pins,
        protocol_routes,
        background_audio,
        remote_notification,
        push_wakes,
        push_action: push_wakes,
        info_keys: info_keys(&manifest, target)?,
    })
}

fn recorded_providers(plan: &exact_plan::Plan, target: Target) -> impl Iterator<Item = &str> {
    // An Android build links the map as it links a provider with a library.
    let maps = target != Target::Android;
    provider_ids(plan)
        .filter(move |id| target.is_apple() || (maps && *id == MAPS_PROVIDER) || app_owned(id))
}

/// Admission decides which of these elements can play in the background.
fn plays_media(plan: &exact_plan::Plan) -> bool {
    let media = exact_schema::NodeType::Video as u8;
    plan.nodes.iter().any(|node| node.node_type == media)
}

/// No release record and no file for an app without a recorded provider, an
/// `infoPlist` key, a protocol handler or a background mode.
pub fn release(
    app: &Path,
    plan: &exact_plan::Plan,
    target: Target,
) -> Result<Option<Vec<u8>>, String> {
    release_record(app, plan, target, vec![])?
        .map(|record| serde_json::to_vec_pretty(&record))
        .transpose()
        .map_err(|e| e.to_string())
}

pub fn release_record(
    app: &Path,
    plan: &exact_plan::Plan,
    target: Target,
    providers: LinkedCalls,
) -> Result<Option<Release>, String> {
    release_with_bundles(app, plan, target, providers, None)
}

pub fn release_with_bundles(
    app: &Path,
    plan: &exact_plan::Plan,
    target: Target,
    providers: LinkedCalls,
    bundles: Option<&mut IosBundles>,
) -> Result<Option<Release>, String> {
    if bundles.is_none()
        && providers.is_empty()
        && recorded_providers(plan, target).next().is_none()
    {
        if !target.is_apple() {
            return Ok(None);
        }
        let manifest = read_manifest(app)?;
        let mut fixed = !info_keys(&manifest, target)?.is_empty() || !routes(&manifest)?.is_empty();
        apple::check_apple_grants(&manifest, &BTreeSet::new(), target)?;
        if target == Target::Ios {
            fixed |= ios_remote_notification(&manifest, plan)?;
            fixed |= ios_background_audio(&manifest, [], plays_media(plan))?;
        }
        // An update cannot change what the build fixed, so that needs a record too.
        if !fixed {
            return Ok(None);
        }
    }
    inspect_selected(app, plan, target, providers, bundles).map(Some)
}

/// The empty candidate remains inspectable when an update removes its last use.
pub fn inspect(app: &Path, plan: &exact_plan::Plan, target: Target) -> Result<Release, String> {
    inspect_selected(app, plan, target, vec![], None)
}

/// Check an app's call provider before the Apple builder links the platform
/// packages. Only an app-owned provider can require `device.calls`.
pub fn check_ios_calls(app: &Path, plan: &exact_plan::Plan) -> Result<(), String> {
    let packages = provider_ids(plan)
        .filter(|id| app_owned(id))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let providers = standalone_apple_calls(plan)
        .any(|(_, id)| provider_interface(id) == calls::PACKAGE_ID)
        .then(|| (calls::schema(), BTreeMap::new()))
        .into_iter()
        .collect();
    selected_release(app, plan, Target::Ios, "calls", &packages, providers, None).map(drop)
}

fn inspect_selected(
    app: &Path,
    plan: &exact_plan::Plan,
    target: Target,
    providers: LinkedCalls,
    bundles: Option<&mut IosBundles>,
) -> Result<Release, String> {
    let packages = recorded_providers(plan, target)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let manifest = read_manifest(app)?;
    let id = bundles
        .as_ref()
        .map(|b| b.app_id.as_str())
        .or_else(|| manifest["app"]["id"].as_str())
        .or_else(|| manifest["id"].as_str())
        .ok_or("set app.id in app.json; a release record needs it")?
        .to_owned();
    if target == Target::Ios {
        ios_background_audio(&manifest, packages.iter().copied(), plays_media(plan))?;
    }
    selected_release(app, plan, target, &id, &packages, providers, bundles)
}

/// Leave a schema whose slices were selected in the form that the app reads when it starts.
pub fn finish_selection(id: &str, schema: &mut ModuleSchema) -> Result<(), String> {
    // Another target's rule can name a slice that this executable leaves out.
    let slices: BTreeSet<_> = schema.slices.iter().map(|s| &s.name).collect();
    for target in schema.providers.iter_mut().flat_map(|p| &mut p.targets) {
        for rule in &mut target.predicates {
            if rule.field == crate::SLICE_PREDICATE {
                rule.allowed_values.retain(|name| slices.contains(name));
            }
        }
    }
    // The app checks the schema again when it starts. Refuse a bad one in the build.
    schema
        .validate()
        .map_err(|errors| format!("{id}: {}", errors[0]))
}

/// Keep each provider's schema, grants and reachable symbols bound to the same executable.
/// Returns the schemas of the standard packages, in the order of the release.
pub fn linux_providers(
    app: &Path,
    plan: &exact_plan::Plan,
    source: &[u8],
    declared: impl Fn(&str) -> Option<ModuleSchema>,
) -> Result<(Release, Vec<ModuleSchema>), String> {
    let mut standard = vec![];
    for id in provider_ids(plan) {
        let mut schema = match provider_interface(id) {
            app_icon::PACKAGE_ID => app_icon::desktop_provider(plan, id)?,
            login_item::PACKAGE_ID => login_item::desktop_provider(plan, id)?,
            interface => {
                let Some(schema) = declared(interface) else {
                    continue;
                };
                match interface {
                    clipboard::PACKAGE_ID => clipboard_provider(plan, id, schema, Target::Linux)?,
                    local_network::PACKAGE_ID => local_network_provider(plan, id, schema)?,
                    _ => reminder_provider(plan, id, schema)?,
                }
            }
        };
        finish_selection(id, &mut schema)?;
        standard.push(schema);
    }
    standard.sort_by(|a, b| a.package_id.cmp(&b.package_id));
    let digest = crate::digest::sha256_hex(source);
    let providers = standard
        .iter()
        .map(|schema| {
            let implementation = if schema.package_id == app_icon::PACKAGE_ID {
                crate::digest::sha256_hex(app_icon::DESKTOP.as_bytes())
            } else {
                digest.clone()
            };
            let implementation = (schema.package_id.clone(), implementation);
            (schema.clone(), BTreeMap::from([implementation]))
        })
        .collect();
    let release = inspect_selected(app, plan, Target::Linux, providers, None)?;
    Ok((release, standard))
}
