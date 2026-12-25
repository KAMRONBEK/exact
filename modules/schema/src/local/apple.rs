//! Project only the app approvals used by a selected Apple provider.
use super::*;

#[derive(Default, serde::Serialize)]
pub struct AppleAccess {
    pub names: Vec<String>,
    pub purposes: BTreeMap<String, String>,
    pub schemes: BTreeSet<String>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub background_modes: BTreeSet<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub live_activities: bool,
}

#[derive(Debug)]
pub struct AppleAccessError {
    pub message: String,
    pub missing_purpose: Option<&'static str>,
}

impl From<String> for AppleAccessError {
    fn from(message: String) -> Self {
        Self {
            message,
            missing_purpose: None,
        }
    }
}

pub(super) const CALLS: &str = "device.calls";
pub(super) const PUSH: &str = "device.calls-push";
const LIVE_ACTIVITIES: &str = "device.live-activities";
pub(super) const NO_PUSH: &str =
    "Remove device.calls-push. Exact cannot wake the app for a VoIP push. \
    On iOS, use device.calls only for calls while the app is running.";
const RECORDING: &str = "geolocation.background-updates";
const PURPOSE: &str = "NSLocationWhenInUseUsageDescription";

pub(super) fn check_background_requirements(
    grants: &[GrantSpec],
    target: Target,
) -> Result<(), String> {
    let requires = |key| {
        grants
            .iter()
            .any(|grant| matches!(grant, GrantSpec::Capability { name } if name == key))
    };
    for (capability, base) in [(RECORDING, "geolocation"), (CALLS, "media.microphone")] {
        if !requires(capability) {
            continue;
        }
        if target != Target::Ios {
            return Err(format!(
                "{capability} is iOS only. Select a provider without {capability} on {}.",
                target.as_str()
            ));
        }
        if !requires(base) {
            return Err(format!(
                "Declare requires {base} alongside requires {capability} in module.contract."
            ));
        }
    }
    Ok(())
}

fn location_keys(manifest: &Value) -> Result<(), String> {
    fn refuse(field: &str) -> String {
        format!(
            "Remove {field}. iOS local modules use When In Use authorization. \
             For foreground use, remove allowsBackgroundLocationUpdates = true from Swift too, \
             or iOS terminates the app. To keep recording after lock, declare requires geolocation \
             and requires {RECORDING} in module.contract, approve both in app.json grants and \
             explain locked-screen recording in apple.permissions.{PURPOSE}. \
             Leave location out of host.ios.backgroundModes. The builder adds it automatically."
        )
    }
    for key in [
        "NSLocationAlwaysAndWhenInUseUsageDescription",
        "NSLocationAlwaysUsageDescription",
    ] {
        if manifest["apple"]["permissions"].get(key).is_some() {
            return Err(refuse(&format!("apple.permissions.{key}")));
        }
    }
    if background_modes(manifest)
        .iter()
        .any(|mode| mode == "location")
    {
        return Err(refuse("location from host.ios.backgroundModes"));
    }
    Ok(())
}

fn background_modes(manifest: &Value) -> &[Value] {
    manifest["host"]["ios"]["backgroundModes"]
        .as_array()
        .map_or(&[], Vec::as_slice)
}

pub fn requests_background_audio(manifest: &Value) -> bool {
    background_modes(manifest)
        .iter()
        .any(|mode| mode == "audio")
}

/// Standard Swift providers also use the local/ prefix. A recording control
/// needs background audio even if the app has no playback element.
pub fn ios_background_audio<'a>(
    manifest: &Value,
    providers: impl IntoIterator<Item = &'a str>,
    elements: bool,
) -> Result<bool, String> {
    if !requests_background_audio(manifest) {
        return Ok(false);
    }
    if let Some(other) = background_modes(manifest)
        .iter()
        .find(|mode| *mode != "audio")
    {
        location_keys(manifest)?;
        return Err(format!("Remove {other} from host.ios.backgroundModes. Only audio can be set here. Declare scheduled work in background_tasks."));
    }
    if !elements
        && !providers.into_iter().any(|id| {
            app_owned(id)
                || (manifest.get("controls").is_some()
                    && provider_interface(id) == media::PACKAGE_ID)
        })
    {
        return Err("Remove audio from host.ios.backgroundModes, link a local/ package that plays audio, or use audio or a video with audiovisualBackgroundPlaybackPolicy.".into());
    }
    Ok(true)
}

fn device(name: &str) -> &'static exact_plan_analysis::device::Device {
    exact_plan_analysis::device::DEVICES
        .iter()
        .find(|device| device.name == name)
        .expect("known device grant")
}

pub fn ios_calls_requested(manifest: &Value) -> Result<bool, String> {
    let mut requested = false;
    for line in manifest["grants"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        let Some(name) = line.split_whitespace().next() else {
            continue;
        };
        if name == PUSH {
            return Err(NO_PUSH.into());
        }
        if name == CALLS && line != CALLS {
            return Err(format!(
                "Use {CALLS} without a purpose key. Explain microphone use in \
                 apple.permissions.NSMicrophoneUsageDescription."
            ));
        }
        requested |= name == CALLS;
    }
    if requested && requests_background_audio(manifest) {
        return Err("Remove audio from host.ios.backgroundModes. The device.calls provider already supplies audio and voip.".into());
    }
    Ok(requested)
}

/// App approvals cover the union of selected providers, including an empty selection.
pub fn check_ios_background(
    manifest: &Value,
    selected: &BTreeSet<GrantSpec>,
) -> Result<(), String> {
    location_keys(manifest)?;
    if background_modes(manifest).iter().any(|mode| mode == "voip") {
        return Err("Remove voip from host.ios.backgroundModes. Require media.microphone and device.calls in the iOS provider and approve both in app.json grants.".into());
    }
    let recording = manifest["grants"]
        .as_array()
        .is_some_and(|grants| grants.iter().any(|grant| grant == RECORDING));
    for (name, requested) in [
        (RECORDING, recording),
        (CALLS, ios_calls_requested(manifest)?),
    ] {
        if requested && !selected.contains(&GrantSpec::Capability { name: name.into() }) {
            return Err(format!(
                "Remove {name} from app.json grants or select a provider that requires it."
            ));
        }
    }
    Ok(())
}

pub fn apple_access(
    app: &Path,
    id: &str,
    target: Target,
    required: &[GrantSpec],
) -> Result<AppleAccess, AppleAccessError> {
    let mut result = AppleAccess::default();
    if required.is_empty() {
        return Ok(result);
    }
    check_background_requirements(required, target)?;
    let manifest = release::read_manifest(app)?;
    let permissions = &manifest["apple"]["permissions"];
    for grant in required {
        if let (Target::Ios, GrantSpec::Capability { name }) = (target, grant) {
            if matches!(name.as_str(), "fs.read" | "fs.write") {
                if !permits_temporary_files(&manifest, name) {
                    return Err(format!("{id} requires {name} app:/tmp in app.json grants").into());
                }
                result.names.push(name.clone());
                continue;
            }
        }
        let name = approved_capability(&manifest, id, grant)?;
        result.names.push(name.clone());
        let key = match name.as_str() {
            "auth.redirect" => {
                let settings = &manifest["host"][target.as_str()];
                let field = format!("host.{}.urlSchemes", target.as_str());
                if target == Target::Macos && settings.get("urlSchemes").is_none() {
                    // Older Mac apps register callback schemes as protocol handlers.
                    result.schemes.extend(protocol_routes(app)?.into_keys());
                } else if let Some(items) = settings["urlSchemes"].as_array() {
                    for value in items {
                        let scheme = value.as_str().unwrap_or_default().to_ascii_lowercase();
                        if !valid_scheme(&scheme) || matches!(scheme.as_str(), "http" | "https") {
                            return Err(format!("{id} needs a custom callback scheme in app.json {field} for {name}").into());
                        }
                        result.schemes.insert(scheme);
                    }
                }
                if result.schemes.is_empty() {
                    return Err(format!(
                        "{id} needs an app callback scheme in app.json {field} for {name}"
                    )
                    .into());
                }
                continue;
            }
            "local-auth" if target == Target::Ios => device(&name).ios[0],
            "media.camera" => "NSCameraUsageDescription",
            "contacts.read" => "NSContactsUsageDescription",
            "reminders.write" => "NSRemindersFullAccessUsageDescription",
            "speech.recognize" => "NSSpeechRecognitionUsageDescription",
            "photos.library" => "NSPhotoLibraryUsageDescription",
            "media.microphone" => "NSMicrophoneUsageDescription",
            "device.health-read" if target == Target::Ios => "NSHealthShareUsageDescription",
            "device.health-write" if target == Target::Ios => "NSHealthUpdateUsageDescription",
            "device.photos-add" if target == Target::Ios => "NSPhotoLibraryAddUsageDescription",
            "geolocation" if target == Target::Ios => {
                location_keys(&manifest)?;
                PURPOSE
            }
            CALLS => {
                result
                    .background_modes
                    .extend(device("calls").ios_modes.iter().copied().map(String::from));
                continue;
            }
            LIVE_ACTIVITIES => {
                result.live_activities = target == Target::Ios;
                continue;
            }
            RECORDING => {
                result.background_modes.insert("location".into());
                continue;
            }
            "geolocation-background"
            | "geolocation-always"
            | "geolocation.background"
            | "geolocation.always"
                if target == Target::Ios =>
            {
                return Err(format!("{id} cannot request {name} on iOS. Use geolocation for When In Use location only.").into());
            }
            _ => continue,
        };
        let purpose = permissions[key]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| AppleAccessError {
                message: format!(
                    "{id} requires a purpose for {name} in app.json apple.permissions.{key}"
                ),
                missing_purpose: Some(key),
            })?;
        result.purposes.insert(key.into(), purpose.into());
    }
    Ok(result)
}

pub struct AppleProvider {
    pub schema: ModuleSchema,
    pub access: AppleAccess,
    pub temporary_files: bool,
    pub picked_files: bool,
    pub directory: PathBuf,
    pub sources: Vec<PathBuf>,
    /// What a provider written in Rust builds from. It has no Swift sources.
    pub library: BTreeSet<PathBuf>,
    pub implementations: BTreeMap<String, String>,
}

/// Select sources and grants from the same slice. The tool supplies the
/// schemas because provider packages themselves depend on this crate.
pub fn apple_provider(
    app: &Path,
    target: Target,
    plan: &exact_plan::Plan,
    id: &str,
    root: &Path,
    (media_schema, notification_schema, browser_schema, device_schema, location_schema): (
        impl FnOnce() -> ModuleSchema,
        impl FnOnce() -> ModuleSchema,
        impl FnOnce() -> ModuleSchema,
        impl FnOnce() -> ModuleSchema,
        impl FnOnce() -> ModuleSchema,
    ),
) -> Result<AppleProvider, AppleAccessError> {
    let recording = matches!(target, Target::Ios | Target::Macos)
        && provider_interface(id) == media::PACKAGE_ID;
    let (schema, folder, mut sources) = if recording {
        let schema = recording_schema(plan, id, media_schema(), target)?;
        let folder = root.join("modules/packages/media/swift");
        let control =
            target == Target::Ios && release::read_manifest(app)?.get("controls").is_some();
        let mut sources = vec![folder.join("ExactMedia.swift")];
        sources.push(folder.join(if control {
            "ControlProvider.swift"
        } else {
            "RecordingProvider.swift"
        }));
        let audio = schema.slice(media::AUDIO).is_some();
        if audio {
            sources.push(folder.join("Voice.swift"));
            sources.push(folder.join("VoiceProvider.swift"));
        }
        if schema.slice(media::VIDEO).is_some() {
            sources.push(folder.join("Movie.swift"));
            sources.push(folder.join("VideoProvider.swift"));
            if !audio {
                sources.push(folder.join("MovieProvider.swift"));
            }
        } else if !control {
            sources.push(folder.join("AudioProvider.swift"));
        }
        if !schema.streams.is_empty() {
            sources.push(folder.join("RecordingLevel.swift"));
        }
        (schema, folder, sources)
    } else if provider_interface(id) == browser::PACKAGE_ID {
        let schema = browser_provider(plan, id, browser_schema())?;
        let folder = root.join("modules/packages/in-app-browser");
        if fs::read(folder.join("swift/Browser.swift")).as_deref().ok()
            != Some(
                include_bytes!("../../../packages/in-app-browser/swift/Browser.swift").as_slice(),
            )
        {
            return Err(format!("openBrowser needs the matching Browser.swift. Reinstall the Apple toolchain with {}.", browser::PACKAGE_ID).into());
        }
        let paths = schema.slices[0]
            .adapter_sources(target)
            .ok_or_else(|| format!("No browser provider for {}", target.as_str()))?;
        let sources = paths.iter().map(|path| folder.join(path)).collect();
        (schema, folder, sources)
    } else if let package @ (device::PACKAGE_ID | location::PACKAGE_ID) = provider_interface(id) {
        let schema = match package {
            device::PACKAGE_ID => device_provider(plan, id, device_schema()),
            _ => location_provider(plan, id, location_schema()),
        }?;
        let name = &package["@exact/".len()..];
        let folder = root.join("modules/packages").join(name);
        let paths = schema.slices[0]
            .adapter_sources(target)
            .ok_or_else(|| format!("No {name} provider for {}", target.as_str()))?;
        let sources = paths.iter().map(|path| folder.join(path)).collect();
        (schema, folder, sources)
    } else if matches!(target, Target::Ios | Target::Macos)
        && provider_interface(id) == translation::PACKAGE_ID
    {
        let schema = linked_slice(
            plan,
            id,
            translation::schema(),
            translation::CALLS,
            include_bytes!("../../../registry/declarations/translation.json"),
        )?;
        let folder = root.join("modules/packages/translation");
        let sources = schema
            .slices
            .iter()
            .flat_map(|s| s.adapter_sources(target).unwrap())
            .map(|name| folder.join(name))
            .collect::<BTreeSet<_>>();
        (schema, folder, sources.into_iter().collect())
    } else if matches!(target, Target::Ios | Target::Macos)
        && provider_interface(id) == NOTIFICATIONS
    {
        let mut allowed: Vec<(&str, &[&str])> = vec![("local", &[SCHEDULE])];
        if target == Target::Ios {
            allowed.push(("push", &[SUBSCRIBE, UNSUBSCRIBE]));
        }
        let schema = linked_slice(
            plan,
            id,
            notification_schema(),
            &allowed,
            include_bytes!("../../../registry/declarations/notifications.json"),
        )?;
        let folder = root.join("modules/packages/notifications/swift");
        let mut sources = if schema.operations.iter().any(|op| op.name == SCHEDULE) {
            vec![
                folder.join("ExactNotifications.swift"),
                folder.join("NotificationProvider.swift"),
            ]
        } else {
            vec![folder.join("PushOnly.swift")]
        };
        if schema.operations.iter().any(|op| op.name == SUBSCRIBE) {
            sources.push(folder.join("PushProvider.swift"));
        }
        (schema, folder, sources)
    } else {
        let (schema, folder) = if id == BROWSER_PROVIDER {
            (
                webview::provider(plan, target)?,
                root.join("modules/packages/webview"),
            )
        } else if id == MAPS_PROVIDER {
            use sha2::{Digest, Sha256};
            let digest = Sha256::digest(include_bytes!("../../../registry/declarations/maps.json"));
            let layers = maps::has_layers(plan);
            let prefix = if layers { maps::OVERLAYS } else { maps::CAMERA };
            let expected = format!("{prefix}{digest:x}");
            let mut views = plan.views.iter().filter(|v| plan.str(v.package) == id);
            if views
                .next()
                .is_none_or(|v| plan.str(v.extension) != expected)
                || views.next().is_some()
            {
                return Err(format!("Recompile {MAPS} with the installed camera schema").into());
            }
            let folder = root.join("modules/packages/maps");
            let source = fs::read(folder.join("swift/MapProvider.swift"));
            if source.as_deref().ok() != Some(maps::SWIFT) {
                return Err(format!(
                    "{MAPS} needs the matching MapProvider.swift. Reinstall the Apple toolchain with the MapKit provider."
                ).into());
            }
            if layers
                && fs::read(folder.join("swift/MapLayers.swift"))
                    .as_deref()
                    .ok()
                    != Some(maps::LAYERS)
            {
                return Err(format!("Reinstall {MAPS} with the matching MapLayers.swift.").into());
            }
            (maps::projected(layers), folder)
        } else {
            (load(app, id, target)?, app.join("modules").join(slug(id)?))
        };
        let sources = schema.slices[0]
            .adapter_sources(target)
            .ok_or_else(|| format!("{id} needs Swift sources for {}", target.as_str()))?
            .iter()
            .map(|path| folder.join(path))
            .collect();
        (schema, folder, sources)
    };
    let grants: Vec<_> = schema
        .slices
        .iter()
        .flat_map(|s| s.grants.iter().cloned())
        .collect();
    let access = apple_access(app, &schema.package_id, target, &grants)?;
    let mut implementations = BTreeMap::new();
    if !app_owned(id) && id != MAPS_PROVIDER {
        let package = &schema.package_id;
        let purposes = serde_json::to_vec(&access.purposes).map_err(|e| e.to_string())?;
        implementations.insert(package.clone(), crate::digest::sha256_hex(&purposes));
        // Pin files separately so an update can drop a slice and its sources.
        for file in &sources {
            let name = file
                .strip_prefix(&folder)
                .map_err(|e| e.to_string())?
                .display();
            let bytes = fs::read(file).map_err(|e| {
                format!("{package} needs {name} ({e}). Reinstall the Apple toolchain.")
            })?;
            implementations.insert(
                format!("{package}/{name}"),
                crate::digest::sha256_hex(&bytes),
            );
        }
    }
    let mut library = BTreeSet::new();
    if rust::selected(&schema, target) {
        library = rust::inputs(&folder)?;
        sources.clear();
    }
    let picked_files = target == Target::Ios
        && access
            .names
            .iter()
            .any(|g| matches!(g.as_str(), "fs.read" | "fs.write"));
    Ok(AppleProvider {
        implementations,
        schema,
        access,
        temporary_files: recording || picked_files,
        picked_files,
        directory: folder.join(target.as_str()),
        sources,
        library,
    })
}
