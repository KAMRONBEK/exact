//! App-owned, single-slice module interfaces (LLP 1172.008.003 D1–D3).
use super::*;
pub use exact_plan_analysis::device::ICLOUD_DOCUMENTS;
pub use exact_plan_analysis::device::ICLOUD_GRANTS;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

#[path = "../../packages/age-range/src/schema.rs"]
pub mod age_range;
#[path = "../../packages/background/src/identity.rs"]
pub mod background;
#[path = "../../packages/bluetooth/src/schema.rs"]
pub mod bluetooth;
#[path = "../../packages/in-app-browser/src/identity.rs"]
pub mod browser;
#[path = "../../packages/clipboard/src/identity.rs"]
pub mod clipboard;
#[path = "../../packages/contacts/src/identity.rs"]
pub mod contacts;
#[path = "../../packages/device/src/identity.rs"]
pub mod device;
#[path = "../../packages/language-model/src/schema.rs"]
pub mod language_model;
#[path = "../../packages/local-auth/src/identity.rs"]
pub mod local_auth;
#[path = "../../packages/local-network/src/identity.rs"]
pub mod local_network;
#[path = "../../packages/location/src/identity.rs"]
pub mod location;
#[path = "../../packages/media/src/identity.rs"]
pub mod media;
#[path = "../../packages/passkeys/src/identity.rs"]
pub mod passkeys;
#[path = "../../packages/photos/src/identity.rs"]
pub mod photos;
#[path = "../../packages/notifications/src/test_permission.rs"]
pub mod test_permission;

mod apple;
#[path = "../../packages/auth-session/src/watchos.rs"]
pub mod auth_session;
#[path = "../../packages/notifications/src/watchos.rs"]
mod notifications;
#[path = "../../packages/sign-in/src/watchos.rs"]
mod sign_in;
pub use apple::{
    alarm_countdown, apple_access, apple_provider, check_ios_background, icloud_container,
    ios_background_audio, ios_calls_requested, ios_entitlements, ios_remote_notification,
    mounts_routes, refused_background_modes, requests_background_audio,
    requests_remote_notification, signs_entitlements, AppleAccess, AppleAccessError, AppleProvider,
    ALARMS, ALARM_PROVIDER, BACKGROUND_URL_SESSION, LAUNCH, REMOTE_NOTIFICATION, SPOTLIGHT,
};
mod info_keys;
pub use info_keys::{check_mac_containers, info_keys, LOCALIZATIONS};
pub mod install;
pub mod linked;
mod linux;
pub use linux::{linux_access, LinuxAccess};
mod parse;
mod release;
pub mod rust;
pub mod variant;
#[cfg(test)]
use release::release_for;
pub use release::{
    check_ios_calls, finish_selection, inspect, linux_providers, protocol_routes, release,
    release_record, release_with_bundles, IosBundles, Release,
};

/// URI scheme syntax (RFC 3986 §3.1). Each host checks which schemes it can handle.
pub fn valid_scheme(scheme: &str) -> bool {
    scheme
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphabetic)
        && scheme
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'.' | b'-'))
}

/// A Kotlin package segment may need quoting even for a valid module slug.
pub fn kotlin_package(slug: &str) -> String {
    let ident = slug.replace('-', "_");
    format!("exact.local.{}", codegen::names::kotlin(&ident))
}
#[cfg(test)]
mod tests;

struct Interface {
    schema: ModuleSchema,
    origins: BTreeMap<String, String>,
    defaults: BTreeMap<String, BTreeMap<String, Value>>,
    push_line: Option<u32>,
}

#[path = "../../packages/app-icon/src/schema.rs"]
pub mod app_icon;
#[path = "../../packages/calls/schema.rs"]
pub mod calls;
#[path = "../../packages/dictionary/src/schema.rs"]
pub mod dictionary;
#[path = "../../packages/login-item/src/schema.rs"]
pub mod login_item;
#[path = "../../packages/maps/src/schema.rs"]
pub mod maps;
#[path = "../../packages/pencil/src/schema.rs"]
pub mod pencil;
#[path = "../../packages/barcode-scanner/src/schema.rs"]
pub mod scanner;
#[path = "../../packages/sensors/src/schema.rs"]
pub mod sensors;
#[path = "../../packages/shader/src/schema.rs"]
pub mod shader;
#[path = "../../packages/translation/src/schema.rs"]
pub mod translation;
#[path = "../../packages/vision/src/schema.rs"]
pub mod vision;
pub use maps::PACKAGE_ID as MAPS;
#[path = "../../packages/webview/src/schema.rs"]
pub mod webview;
pub const BROWSER_PROVIDER: &str = "local/@exact/webview";
pub const MEDIA_PROVIDER: &str = "local/@exact/media";
pub const MAPS_PROVIDER: &str = "local/@exact/maps";
const PENCIL_PROVIDER: &str = "local/@exact/pencil";
pub const SCANNER_PROVIDER: &str = "local/@exact/barcode-scanner";

/// A standard view whose plan row pins the package's declaration as `schema:<slice>:<digest>`.
/// The map has prefixes of its own, which also say whether its layers are linked.
pub struct StandardView {
    pub package: &'static str,
    pub provider: &'static str,
    pub slice: &'static str,
    pub name: &'static str,
}

const STANDARD_VIEWS: [StandardView; 4] = [
    StandardView {
        package: media::PACKAGE_ID,
        provider: MEDIA_PROVIDER,
        slice: media::CAMERA,
        name: media::VIEW,
    },
    StandardView {
        package: pencil::PACKAGE_ID,
        provider: PENCIL_PROVIDER,
        slice: "core",
        name: "pencil-interaction",
    },
    StandardView {
        package: webview::PACKAGE_ID,
        provider: BROWSER_PROVIDER,
        slice: webview::BROWSER,
        name: webview::VIEW,
    },
    StandardView {
        package: scanner::PACKAGE_ID,
        provider: SCANNER_PROVIDER,
        slice: "core",
        name: "barcode-scanner",
    },
];

/// The standard view of a package, by its public or its provider name.
pub fn standard_view(id: &str) -> Option<&'static StandardView> {
    STANDARD_VIEWS
        .iter()
        .find(|v| v.package == provider_interface(id))
}

impl StandardView {
    pub fn request(&self, digest: &str) -> String {
        format!("schema:{}:{digest}", self.slice)
    }

    pub fn digest<'a>(&self, request: &'a str) -> Option<&'a str> {
        let pinned = request.strip_prefix("schema:")?;
        pinned.strip_prefix(self.slice)?.strip_prefix(':')
    }

    /// Whether the plan places the view, and it and its commands pin this declaration.
    fn placed(&self, plan: &exact_plan::Plan, declaration: &[u8]) -> bool {
        let expected = self.request(&crate::digest::sha256_hex(declaration));
        self.matches_view(plan, &expected)
            && plan
                .modules
                .iter()
                .filter(|m| plan.str(m.package) == self.provider)
                .all(|m| plan.str(m.request) == expected && m.send && !m.live)
    }

    fn matches_view(&self, plan: &exact_plan::Plan, expected: &str) -> bool {
        let mut views = plan
            .views
            .iter()
            .filter(|v| plan.str(v.package) == self.provider);
        views.next().is_some_and(|v| {
            plan.str(v.extension) == expected
                && plan.str(v.tag) == view_tag(self.provider, self.name)
        }) && views.next().is_none()
    }
}

/// A stored plan may reach staging without source admission. An unbound browser
/// operation would otherwise disappear when the host selects local providers.
pub fn native_packages(plan: &exact_plan::Plan) -> Result<BTreeMap<&str, &str>, String> {
    let packages = plan.package_extensions();
    if packages.values().any(|id| *id == browser::PACKAGE_ID) {
        return Err(format!(
            "Use openBrowser from {} in a standalone app without collections.",
            browser::PACKAGE_ID
        ));
    }
    Ok(packages)
}

/// Both app-owned packages and linked standard providers use this namespace.
pub fn provider_ids(plan: &exact_plan::Plan) -> impl Iterator<Item = &str> {
    // The view and the calls of one provider are two extensions.
    let mut seen = BTreeSet::new();
    plan.package_extensions()
        .into_values()
        .filter(move |id| id.starts_with("local/") && seen.insert(*id))
}

pub const PUSH_REGISTRATION: &str = "notifications.push";
pub const PUSH_REQUIREMENT: &str = "requires notifications.push";
pub const PUSH_REFUSAL: &str = "Only a Swift provider in a standalone iOS app can receive push registration events. Remove `requires notifications.push` on this host. For one registration result on Android or the web, call `subscribePush()` from `@exact/notifications`.";

pub fn refuses_local_push(target: &str) -> bool {
    target != "ios"
}

/// Map a local export to a host tag without collisions between hyphenated slugs.
pub fn view_tag(id: &str, declared: &str) -> String {
    if matches!(
        id,
        MAPS_PROVIDER | BROWSER_PROVIDER | SCANNER_PROVIDER | MEDIA_PROVIDER | PENCIL_PROVIDER
    ) {
        return format!("exact-{}", declared.to_ascii_lowercase());
    }
    let slug = id.strip_prefix("local/").unwrap_or(id);
    format!("local-s{}-{slug}-{declared}", slug.len())
}

pub fn slug(id: &str) -> Result<&str, String> {
    id.strip_prefix("local/")
        .filter(|s| s.split('-').all(is_slug))
        .ok_or_else(|| format!("invalid local module {id:?}, expected local/<lowercase-slug>"))
}

/// Only a Finder viewer can receive a document in its launch window.
pub fn permits_launch_file(manifest: &Value) -> bool {
    manifest["file_handlers"].get(0).is_some() && approves(manifest, "fs.read doc:/")
}

/// A path grant can constrain a host operation, but Swift writes directly as the app.
pub fn check_macos_write(manifest: &Value, id: &str) -> Result<(), String> {
    if grant_lines(manifest).any(|line| line == "fs.write") {
        return Ok(());
    }
    Err(format!(
        "Add `fs.write` without a path to grants in app.json for `{id}`. \
         Exact cannot restrict a macOS provider’s own writes to a path. \
         To release a picked file, replace `requires fs.write` with `requires fs.read`, \
         grant `fs.read app:/tmp` and call `releasePickedFile`."
    ))
}

/// Whether an app grants its provider access to the session's temporary files.
pub fn permits_temporary_files(manifest: &Value, name: &str) -> bool {
    use exact_grants::{GrantSet, Operation};
    let path = "app:/tmp".to_owned();
    let access = match name {
        "fs.read" => Operation::FsRead { path },
        "fs.write" => Operation::FsWrite { path },
        _ => return false,
    };
    grant_lines(manifest)
        .any(|line| !line.contains('\n') && GrantSet::parse(line).is_ok_and(|g| g.permits(&access)))
}

/// Whether the app grants this capability. An iCloud line can name a container, and a search for
/// services names each type.
pub fn approves(manifest: &Value, name: &str) -> bool {
    if name == local_network::GRANT {
        return service_types(manifest).next().is_some();
    }
    if name == PROCESS_RUN {
        return programs(manifest).next().is_some();
    }
    // A grant line for files names a path, and a provider's picked files are in the app's `tmp`.
    permits_temporary_files(manifest, name)
        || grant_lines(manifest).any(|line| {
            line == name
                || (ICLOUD_GRANTS.contains(&name) && line.split_whitespace().next() == Some(name))
        })
}

/// The service types that the app may search for, as in `net.dns-sd _example._tcp`.
pub fn service_types(manifest: &Value) -> impl Iterator<Item = &str> {
    grant_lines(manifest)
        .filter_map(|line| line.strip_prefix(local_network::GRANT)?.strip_prefix(' '))
        .filter(|ty| exact_grants::is_service_type(ty))
}

/// Lets a module start the programs that the app's grant names, as in `process.run git node`.
pub const PROCESS_RUN: &str = "process.run";
/// The module of `exact module install process`.
pub const PROCESS: &str = "local/process";
/// The argument that says which program a call starts.
pub const PROGRAM: &str = "command";

/// The names and absolute paths of the programs that the app may start.
pub fn programs(manifest: &Value) -> impl Iterator<Item = &str> {
    grant_lines(manifest).flat_map(programs_in)
}

/// Programs granted by one line of the packaged manifest.
pub fn programs_in(line: &str) -> impl Iterator<Item = &str> {
    line.strip_prefix(PROCESS_RUN)
        .and_then(|rest| rest.strip_prefix(' '))
        .into_iter()
        .flat_map(str::split_whitespace)
}

pub(crate) fn runs_programs(schema: &ModuleSchema) -> bool {
    schema
        .slices
        .iter()
        .flat_map(|slice| &slice.grants)
        .any(|grant| matches!(grant, GrantSpec::Capability { name } if name == PROCESS_RUN))
}

pub(crate) fn check_program_arguments(schema: &ModuleSchema) -> Result<(), String> {
    let id = &schema.package_id;
    let operations = schema.operations.iter().map(|op| (&op.name, &op.args));
    let streams = schema.streams.iter().map(|st| (&st.name, &st.args));
    for (name, args) in operations.chain(streams) {
        let names =
            |arg: &FieldDecl| arg.name == PROGRAM && matches!(arg.ty, TypeRef::String { .. });
        if !args.iter().any(names) {
            return Err(format!(
                "`{name}` of {id} requires {PROCESS_RUN}. Give it the argument `{PROGRAM}: string` so the host can check the grant."
            ));
        }
    }
    Ok(())
}

fn grant_lines(manifest: &Value) -> impl Iterator<Item = &str> {
    let lines = manifest["grants"].as_array().into_iter().flatten();
    lines.filter_map(Value::as_str)
}

fn approved_capability<'a>(
    manifest: &Value,
    id: &str,
    grant: &'a GrantSpec,
) -> Result<&'a String, String> {
    let GrantSpec::Capability { name } = grant else {
        return Err(format!("{id} requires an unsupported scoped grant"));
    };
    if !approves(manifest, name) {
        return Err(format!(
            "Add {name} to app.json grants before selecting {id}"
        ));
    }
    Ok(name)
}

fn listed(manifest: &Value, id: &str) -> bool {
    match &manifest["packages"] {
        Value::Array(ids) => ids.iter().any(|v| v.as_str() == Some(id)),
        Value::Object(map) => map.contains_key(id),
        _ => false,
    }
}

fn child(base: &Path, name: &str) -> Result<PathBuf, String> {
    let next = base.join(name);
    let info = next
        .symlink_metadata()
        .map_err(|e| format!("{}: {e}", next.display()))?;
    if info.is_symlink() || !(info.is_dir() || info.is_file()) {
        return Err(format!(
            "{}: expected a regular file or directory inside the app",
            next.display()
        ));
    }
    Ok(next)
}

// Walk the physical version once. Pin each alias separately so a change
// of version counts even when the bytes match.
pub fn mac_framework_alias(path: &Path) -> Result<PathBuf, String> {
    let invalid = || format!("{}: invalid versioned framework alias", path.display());
    let dir = path.parent().ok_or_else(invalid)?;
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(invalid)?;
    let current = name == "Current" && dir.ends_with("Versions");
    let framework = if current {
        dir.parent().ok_or_else(invalid)?
    } else {
        dir
    };
    let stem = framework
        .file_name()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_suffix(".framework"))
        .filter(|s| !s.is_empty())
        .ok_or_else(invalid)?;
    let versions = child(framework, "Versions")?;
    let version = versions
        .join("Current")
        .read_link()
        .map_err(|_| invalid())?;
    let key = version
        .to_str()
        .filter(|key| !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric()))
        .ok_or_else(invalid)?;
    let physical = child(&versions, key)?;
    if !physical.is_dir() {
        return Err(invalid());
    }
    if current {
        return Ok(version);
    }
    let alias = path.read_link().map_err(|_| invalid())?;
    let target = child(&physical, name)?;
    let directory = matches!(name, "Resources" | "Headers" | "PrivateHeaders" | "Modules");
    if alias.as_os_str() != Path::new("Versions/Current").join(name).as_os_str()
        || (name == stem && !target.is_file())
        || (directory && !target.is_dir())
    {
        return Err(invalid());
    }
    Ok(alias)
}

pub mod page_script;
mod provider_sources;
use provider_sources::add_sources;
mod providers;
pub use providers::*;

mod workspace;
use workspace::Workspace;

/// Read and validate types and exports independently of the installed SDKs.
pub fn interface(app: &Path, package_id: &str) -> Result<ModuleSchema, String> {
    Workspace::read_inputs(app, package_id, &[]).map(|(unit, _)| unit.schema)
}

/// A reader supplies the last argument. The normal options map loses declaration order.
fn illustration(schema: &ModuleSchema, op: &OperationDecl) -> bool {
    let TypeRef::Named { name } = &op.result else {
        return false;
    };
    let Some(shape) = schema.shapes.iter().find(|s| s.name == *name) else {
        return false;
    };
    !op.read_only
        && !op.requires_user_activation
        && op
            .args
            .last()
            .is_some_and(|f| matches!(f.ty, TypeRef::String { .. }) && !f.optional)
        && shape.fields.len() == 2
        && shape.fields.iter().all(|f| {
            !f.optional
                && matches!(
                    (f.name.as_str(), &f.ty),
                    ("type", TypeRef::String { .. }) | ("body", TypeRef::Bytes { .. })
                )
        })
}

/// Public compiler declaration. Provider source is compiled separately by its target.
pub fn declaration(app: &Path, package_id: &str) -> Result<String, String> {
    let (mut unit, _) = Workspace::read(app, package_id)?;
    install::restrict_declaration(&mut unit.schema);
    // The plan holds a digest of this text. A new Swift file for macOS must not change the
    // plan of a running iPhone app.
    for slice in &mut unit.schema.slices {
        slice
            .contributions
            .retain(|c| !matches!(c, BundleContribution::AdapterSources { .. }));
    }
    let mut doc: Value = serde_json::from_str(&export::export_declaration_json(&unit.schema)?)
        .map_err(|e| e.to_string())?;
    if let Some(rows) = doc["operations"].as_array_mut() {
        for op in unit
            .schema
            .operations
            .iter()
            .filter(|op| illustration(&unit.schema, op))
        {
            if let Some(row) = rows.iter_mut().find(|v| v["name"] == op.name) {
                row["readerArguments"] = op
                    .args
                    .iter()
                    .map(|f| Value::from(f.name.as_str()))
                    .collect();
            }
        }
    }
    doc["shapeOrigins"] = serde_json::json!(unit.origins);
    if let Some(line) = unit.push_line {
        doc["pushRequirementLine"] = line.into();
    }
    for (tag, props) in unit.defaults {
        doc["views"][tag]["defaults"] = serde_json::json!(props);
    }
    for v in &unit.schema.published_values {
        doc["publishedValues"][&v.name] = serde_json::json!(v);
    }
    serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())
}

/// Includes the imported interfaces even for type-only dependencies.
pub fn inputs(app: &Path, package_id: &str) -> Result<Vec<PathBuf>, String> {
    inputs_within(app, package_id, None)
}

/// The [`inputs`] for a reader that stays in the folder `bound`, which holds the app.
pub fn inputs_within(
    app: &Path,
    package_id: &str,
    bound: Option<&Path>,
) -> Result<Vec<PathBuf>, String> {
    Workspace::read_within(app, package_id, &Target::ALL, bound).map(|(_, files)| files)
}

/// Only the app root can authorize a selected Android library.
pub fn android_manifest(app: &Path) -> Result<Option<Vec<u8>>, String> {
    if !app
        .join("android/AndroidManifest.xml")
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        return Ok(None);
    }
    let file = child(&child(app, "android")?, "AndroidManifest.xml")?;
    fs::read(file).map(Some).map_err(|e| e.to_string())
}

/// Record only permissions explicitly approved by the app, before manifest merging.
pub fn android_permissions(
    app: &Path,
    schema: &mut ModuleSchema,
    requests: &BTreeSet<(String, String)>,
) -> Result<Vec<String>, String> {
    let names = approved_android_permissions(app, &schema.package_id, requests)?;
    let slice = schema
        .slices
        .first_mut()
        .ok_or("missing app capability slice")?;
    for name in &names {
        let contribution = BundleContribution::AndroidPermission { name: name.clone() };
        if !slice.contributions.contains(&contribution) {
            slice.contributions.push(contribution);
        }
    }
    Ok(names)
}

/// Whether an Android module records the location after the user leaves the app. The app grants
/// that as it does on iOS.
pub fn records_location(app: &Path, schema: &ModuleSchema) -> Result<bool, String> {
    approved_together(app, schema, &[apple::RECORDING, "geolocation"])
}

/// Whether an Android module runs at each start of the process. The app grants that as on iOS.
pub fn launches(app: &Path, schema: &ModuleSchema) -> Result<bool, String> {
    approved_together(app, schema, &[LAUNCH])
}

/// Whether the module requires the first of these capabilities. The app must then approve each one
/// that the module requires.
fn approved_together(app: &Path, schema: &ModuleSchema, names: &[&str]) -> Result<bool, String> {
    let grants = &schema.slices[0].grants;
    let named = |grant: &GrantSpec, names: &[&str]| matches!(grant, GrantSpec::Capability { name } if names.contains(&name.as_str()));
    if !grants.iter().any(|grant| named(grant, &names[..1])) {
        return Ok(false);
    }
    let manifest = release::read_manifest(app)?;
    for grant in grants.iter().filter(|grant| named(grant, names)) {
        approved_capability(&manifest, &schema.package_id, grant)?;
    }
    Ok(true)
}

/// The archive entries that the app approves in `android.contributions`: each with the Maven
/// coordinate of its library, or the library's path in its module.
pub fn android_contributions(app: &Path) -> Result<BTreeSet<(String, String)>, String> {
    let file = child(app, "app.json")?;
    let manifest: Value = serde_json::from_slice(&fs::read(file).map_err(|e| e.to_string())?)
        .map_err(|e| format!("app.json: {e}"))?;
    let entries = &manifest["android"]["contributions"];
    if entries.is_null() {
        return Ok(BTreeSet::new());
    }
    let entries: BTreeMap<String, Vec<String>> =
        serde_json::from_value(entries.clone()).map_err(|e| {
            format!(
                "app.json android.contributions: {e}. List the approved entries of each library."
            )
        })?;
    Ok(entries
        .into_iter()
        .flat_map(|(owner, names)| names.into_iter().map(move |name| (owner.clone(), name)))
        .collect())
}

pub fn approved_android_permissions(
    app: &Path,
    owner: &str,
    requests: &BTreeSet<(String, String)>,
) -> Result<Vec<String>, String> {
    if requests.is_empty() {
        return Ok(Vec::new());
    }
    let file = child(app, "app.json")?;
    let manifest: Value = serde_json::from_slice(&fs::read(file).map_err(|e| e.to_string())?)
        .map_err(|e| format!("app.json: {e}"))?;
    let allowed = manifest["android"]["permissions"].as_array();
    let mut missing = Vec::new();
    let mut names = BTreeSet::new();
    for (name, source) in requests {
        if name.is_empty() || !allowed.is_some_and(|a| a.iter().any(|v| v.as_str() == Some(name))) {
            missing.push(format!(
                "{owner} -> {source}: missing approval for {name}. Approve it in app.json android.permissions or use a library without it."
            ));
        }
        names.insert(name.clone());
    }
    if !missing.is_empty() {
        return Err(missing.join("\n"));
    }
    Ok(names.into_iter().collect())
}

pub fn load(app: &Path, package_id: &str, target: Target) -> Result<ModuleSchema, String> {
    let (unit, _) = Workspace::read_inputs(app, package_id, &[target])?;
    let support = unit.schema.providers[0]
        .targets
        .iter()
        .find(|t| t.target == target)
        .unwrap();
    if let Some(reason) = support.refusal_for_slice("core") {
        return Err(reason);
    }
    Ok(unit.schema)
}

/// A stored resource must never restart a provider operation declared as a send.
pub fn check_operation_modes(plan: &exact_plan::Plan, schema: &ModuleSchema) -> Result<(), String> {
    let package = &schema.package_id;
    for row in plan
        .modules
        .iter()
        .filter(|m| plan.str(m.package) == package)
    {
        let name = plan.str(row.declared);
        let matches = if row.live {
            schema.streams.iter().any(|s| s.name == name)
        } else if row.send {
            if name.contains('.') {
                continue; // View commands have their own binding.
            }
            schema
                .operations
                .iter()
                .any(|op| op.name == name && !op.read_only)
        } else {
            // Published values and one-shot reads both use non-live source rows.
            let metadata: Value = serde_json::from_str(plan.str(row.substitute))
                .map_err(|e| format!("{package}.{name}: {e}"))?;
            if metadata["publishedValue"] == true {
                schema.published_values.iter().any(|v| v.name == name)
            } else {
                schema
                    .operations
                    .iter()
                    .any(|op| op.name == name && op.read_only)
            }
        };
        if !matches {
            return Err(format!(
                "{package}.{name} is missing or has a different call mode. Recompile the app with its current module.contract"
            ));
        }
    }
    Ok(())
}

pub const WEB_VAPID: &str = "web.vapidPublicKey";
pub const VAPID_FORMAT: &str =
    "an uncompressed 65-byte P-256 public key encoded as unpadded base64url";
pub const PUSH_EVENTS: &str = "pushEvents";
pub const NOTIFICATION_SHOW: &str = "notificationshow";
pub const SHOW_REFUSAL: &str = "iOS, macOS and the web report when a reminder appears. On Android, Linux and Windows, pass `tapUrl` to scheduleLocal to open a page when the person taps the reminder.";

/// The uncompressed P-256 point is 65 bytes starting with 04. Check the
/// base64url prefix and unused final bits. The browser checks the point.
pub fn vapid_encoding(key: &str) -> bool {
    key.len() == 87
        && matches!(key.as_bytes(), [b'B', b'A'..=b'P', ..])
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        && b"AEIMQUYcgkosw048".contains(&key.as_bytes()[86])
}

pub const NOTIFICATIONS: &str = "@exact/notifications";

pub fn clipboard_items_refusal(target: &str) -> String {
    format!("`writeItems` works on iOS and macOS. On `{target}`, use `copyText` and paste plain text into a text field.")
}

impl ModuleSchema {
    /// Use a slice-specific remedy when a target excludes several different features.
    pub fn slice_refusal(&self, row: &TargetSupport, slice: &str) -> Option<String> {
        let reason = row.refusal_for_slice(slice)?;
        if self.package_id == clipboard::PACKAGE_ID && slice == clipboard::ITEMS {
            return Some(clipboard_items_refusal(row.target.as_str()));
        }
        if self.package_id == device::PACKAGE_ID && slice == device::PIN {
            return Some(device::pin_refusal(row.target.as_str()));
        }
        if self.package_id != local::NOTIFICATIONS || !row.supported {
            return Some(reason);
        }
        Some(match slice {
            "settings" => "Remove notificationSettings() or use iOS, macOS or Android.",
            "dismiss" => "Remove cancelLocal() on the web. iOS, macOS, Android, Linux and Windows support it.",
            "badge" => "Android has no call that sets the number on an icon. A launcher counts the notifications.",
            "push" => "Use iOS, Android or the web for push registration.",
            "events" => "Remove pushEvents() or use Android or the web.",
            "show" => SHOW_REFUSAL,
            "wake" => PUSH_MESSAGE_REFUSAL,
            _ => return Some(reason),
        }.into())
    }
}

/// The options of `scheduleLocal` that only some hosts take. A plan records whether a call
/// passes them.
pub const REMINDER_ACTIONS: &str = "actions";
/// Recorded beside `actions` when a button takes text. No option has this name.
pub const REMINDER_REPLIES: &str = "replies";
pub const REMINDER_PATH: &str = "tapUrl";
pub const REMINDER_TIMES: [&str; 2] = ["at", "daily"];

/// The clipboard writes' options that only some hosts honor. The compiler records their presence.
pub const CLIPBOARD_OPTIONS: [&str; 3] = [
    clipboard::SENSITIVE,
    clipboard::EXPIRES_IN,
    clipboard::LOCAL_ONLY,
];

/// Whether only some hosts take this option of a package's calls, so that target admission needs
/// its presence even when the app computes the value.
pub fn records_presence(package: &str, option: &str) -> bool {
    match package {
        clipboard::PACKAGE_ID => CLIPBOARD_OPTIONS.contains(&option),
        passkeys::PACKAGE_ID => option == passkeys::IMMEDIATE,
        NOTIFICATIONS => {
            matches!(option, REMINDER_PATH | REMINDER_ACTIONS) || REMINDER_TIMES.contains(&option)
        }
        _ => false,
    }
}

/// Whether a call that built this substitute passes an option whose presence the compiler records.
pub fn passes(substitute: &str, option: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(substitute)
        .is_ok_and(|v| v["declared"][option][0] == true)
}

/// Keep declared options for target admission when a provider omits them from its record.
pub fn without_options(substitute: &str, omitted: &[&str]) -> String {
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(substitute) else {
        return substitute.into();
    };
    for part in ["bounds", "schemaWire"] {
        if let Some(fields) = value.get_mut(part).and_then(|v| v.as_object_mut()) {
            fields.retain(|name, _| !omitted.contains(&name.as_str()));
        }
    }
    value.to_string()
}

/// Whether a call of the plan passes this option of `scheduleLocal`.
pub fn reminds_with(plan: &exact_plan::Plan, option: &str) -> bool {
    plan.modules.iter().any(|m| {
        provider_interface(plan.str(m.package)) == NOTIFICATIONS
            && passes(plan.str(m.substitute), option)
    })
}

/// A package binding supplies its options at run time. Link every service it
/// can call, but apply static target refusals only to explicit Contract values.
pub fn reminder_may_use(plan: &exact_plan::Plan, option: &str) -> bool {
    reminds_with(plan, option)
        || plan.modules.iter().any(|m| {
            provider_interface(plan.str(m.package)) == NOTIFICATIONS
                && plan.str(m.declared) == SCHEDULE
                && serde_json::from_str::<serde_json::Value>(plan.str(m.substitute))
                    .is_ok_and(|v| v["dynamicOptions"] == true)
        })
}

pub const PUSH_MESSAGE_REFUSAL: &str =
    "Remove pushmessage or build a standalone iOS app with one window to handle silent pushes and push button replies.";
pub const PUSH_MESSAGE: &str = "pushmessage";
pub const NOTIFICATION_CLICK: &str = "notificationclick";

pub fn push_messages(plan: &exact_plan::Plan) -> bool {
    notification_event(plan, PUSH_MESSAGE).is_some()
}

pub fn notification_clicks(plan: &exact_plan::Plan) -> bool {
    notification_event(plan, NOTIFICATION_CLICK).is_some()
}

fn notification_event<'a>(
    plan: &'a exact_plan::Plan,
    event: &str,
) -> Option<&'a exact_plan::ModuleEventsRow> {
    plan.module_events
        .iter()
        .find(|e| plan.str(e.package) == NOTIFICATIONS && plan.str(e.declared) == event)
}

pub fn routed_reminders(plan: &exact_plan::Plan) -> bool {
    reminder_may_use(plan, REMINDER_PATH)
}

/// Whether some of the app's reminders have a time.
pub fn timed_reminders(plan: &exact_plan::Plan) -> bool {
    REMINDER_TIMES
        .iter()
        .any(|time| reminder_may_use(plan, time))
}

/// Whether a click on one of the app's reminders opens a page or runs an action.
pub fn answers_reminders(plan: &exact_plan::Plan) -> bool {
    routed_reminders(plan) || notification_clicks(plan)
}

/// Where the app hears that one of its reminders appeared.
pub fn hears_reminders(plan: &exact_plan::Plan) -> Option<&exact_plan::ModuleEventsRow> {
    plan.module_events.iter().find(|e| {
        provider_interface(plan.str(e.package)) == NOTIFICATIONS
            && plan.str(e.declared) == NOTIFICATION_SHOW
    })
}

pub fn subscribes_to_push(plan: &exact_plan::Plan) -> bool {
    plan.modules.iter().any(|m| {
        provider_interface(plan.str(m.package)) == NOTIFICATIONS
            && plan.str(m.declared) == SUBSCRIBE
    })
}

pub const SIGN_IN: &str = "@exact/sign-in";
pub const SCHEDULE: &str = "scheduleLocal";
pub const CANCEL: &str = "cancelLocal";
pub const SUBSCRIBE: &str = "subscribePush";
pub const PUSH_SUBSCRIPTION: &str = "pushSubscription";
pub const STATUS: &str = "notificationStatus";
pub const REQUEST_PERMISSION: &str = "requestNotificationPermission";

/// Whether the app that this schema was selected for reads or requests permission.
pub fn asks_permission(schema: &ModuleSchema) -> bool {
    let mut calls = schema.operations.iter();
    calls.any(|op| matches!(&*op.name, STATUS | REQUEST_PERMISSION))
}

const UNSUBSCRIBE: &str = "unsubscribePush";
const NOTIFICATION_SETTINGS: &str = "notificationSettings";
const BADGE: (&str, &[&str]) = ("badge", &["setAppBadge", "clearAppBadge"]);

/// A scoped name after `local/` is reserved for a linked provider.
/// It cannot collide with an app-owned slug. Keep the declaration identity
/// for target checks and exclude the provider from app source discovery.
pub fn provider_interface(id: &str) -> &str {
    match id.strip_prefix("local/") {
        Some(
            name @ (auth_session::PACKAGE_ID
            | media::PACKAGE_ID
            | NOTIFICATIONS
            | MAPS
            | webview::PACKAGE_ID
            | app_icon::PACKAGE_ID
            | background::PACKAGE_ID
            | browser::PACKAGE_ID
            | clipboard::PACKAGE_ID
            | contacts::PACKAGE_ID
            | device::PACKAGE_ID
            | bluetooth::PACKAGE_ID
            | sensors::PACKAGE_ID
            | local_auth::PACKAGE_ID
            | local_network::PACKAGE_ID
            | location::PACKAGE_ID
            | language_model::PACKAGE_ID
            | calls::PACKAGE_ID
            | login_item::PACKAGE_ID
            | vision::PACKAGE_ID
            | age_range::PACKAGE_ID
            | dictionary::PACKAGE_ID
            | SIGN_IN
            | passkeys::PACKAGE_ID
            | pencil::PACKAGE_ID
            | photos::PACKAGE_ID
            | scanner::PACKAGE_ID
            | translation::PACKAGE_ID),
        ) => name,
        _ => id,
    }
}

pub fn app_owned(id: &str) -> bool {
    provider_interface(id).starts_with("local/")
}

pub const GOOGLE_IOS_CLIENT: &str = "google.iosClientId";
pub const GOOGLE_ANDROID_LEGACY: &str = "google.androidLegacy";

pub fn legacy_google(manifest: &serde_json::Value) -> Result<bool, String> {
    match manifest["config"][SIGN_IN].get(GOOGLE_ANDROID_LEGACY) {
        None => Ok(false),
        Some(value) if value == "play-services" => Ok(true),
        Some(_) => Err(format!(
            "Set config[{SIGN_IN}][{GOOGLE_ANDROID_LEGACY}] to play-services or omit it."
        )),
    }
}

/// Only client IDs with a reversible scheme can receive the native callback.
pub fn google_clients(manifest: &serde_json::Value) -> Result<(&str, &str), String> {
    let config = &manifest["config"][SIGN_IN];
    let client = |key: &str| config[key].as_str().unwrap_or_default();
    let server = client("google.serverClientId");
    let ios = client(GOOGLE_IOS_CLIENT);
    for (key, id) in [("google.serverClientId", server), (GOOGLE_IOS_CLIENT, ios)] {
        if !id
            .strip_suffix(".apps.googleusercontent.com")
            .is_some_and(|prefix| {
                !prefix.is_empty()
                    && prefix
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        {
            return Err(format!("Set config[{SIGN_IN}][{key}] in app.json to a Google client ID ending in .apps.googleusercontent.com."));
        }
    }
    if ios == server {
        return Err(format!("Set {GOOGLE_IOS_CLIENT} to the iOS client ID for this bundle, distinct from google.serverClientId."));
    }
    Ok((server, ios))
}

pub fn uses_sign_in(plan: &exact_plan::Plan, slice: &str) -> bool {
    plan.modules.iter().any(|row| {
        provider_interface(plan.str(row.package)) == SIGN_IN
            && request_slice(plan.str(row.request)) == Some(slice)
    })
}

/// Compare the token audience with the identifier selected for signing.
pub fn check_apple_client(
    plan: &exact_plan::Plan,
    manifest: &serde_json::Value,
    bundle_id: &str,
) -> Result<bool, String> {
    if !uses_sign_in(plan, "apple") {
        return Ok(false);
    }
    let client = manifest["config"][SIGN_IN]["apple.clientId"]
        .as_str()
        .unwrap_or_default();
    if client.is_empty() || client != bundle_id {
        return Err(format!("{SIGN_IN} apple.clientId is `{client}`, but this build uses bundle identifier `{bundle_id}`. Set apple.clientId to `{bundle_id}` or change the build identifier."));
    }
    Ok(true)
}

/// Declared operation and package ID for calls that require a standalone Apple provider.
/// Collection plans retain the public ID. Bound calls use the local provider namespace.
pub fn standalone_apple_calls(plan: &exact_plan::Plan) -> impl Iterator<Item = (&str, &str)> {
    plan.modules.iter().filter_map(|m| {
        let id = plan.str(m.package);
        let name = plan.str(m.declared);
        match provider_interface(id) {
            app_icon::PACKAGE_ID
            | background::PACKAGE_ID
            | browser::PACKAGE_ID
            | contacts::PACKAGE_ID
            | device::PACKAGE_ID
            | bluetooth::PACKAGE_ID
            | sensors::PACKAGE_ID
            | local_auth::PACKAGE_ID
            | local_network::PACKAGE_ID
            | location::PACKAGE_ID
            | language_model::PACKAGE_ID
            | calls::PACKAGE_ID
            | login_item::PACKAGE_ID
            | vision::PACKAGE_ID
            | age_range::PACKAGE_ID
            | dictionary::PACKAGE_ID
            | passkeys::PACKAGE_ID
            | photos::PACKAGE_ID
            | scanner::PACKAGE_ID
            | translation::PACKAGE_ID
            | SIGN_IN => Some((name, id)),
            media::PACKAGE_ID
                if media::VIDEO_CALLS.contains(&name)
                    || matches!(name, media::PLAYBACK_LEVEL | media::PHOTO) =>
            {
                Some((name, id))
            }
            // The host writes a text without options in every product.
            clipboard::PACKAGE_ID if name == clipboard::WRITE_TEXT => {
                let passed = |option: &&str| passes(plan.str(m.substitute), option);
                let option = CLIPBOARD_OPTIONS.iter().any(|option| passed(&option));
                option.then_some(("writeText with an option", id))
            }
            clipboard::PACKAGE_ID => Some((name, id)),
            _ => None,
        }
    })
}

/// The refusal of each such call, with the remedy for other iOS products.
pub fn standalone_ios_refusals(
    plan: &exact_plan::Plan,
) -> impl Iterator<Item = (String, String)> + '_ {
    standalone_apple_calls(plan)
        .filter(|(_, id)| !id.starts_with("local/") || provider_interface(id) != calls::PACKAGE_ID)
        .map(|(name, id)| {
            (
                format!(
                    "{name} from {} requires a standalone UIKit app",
                    provider_interface(id)
                ),
                format!("Use {name} without collections, Canvas drawers or worlds."),
            )
        })
}

/// Whether an Apple app links the provider of this package beside its collection. Every provider
/// of a Linux app can run there.
pub fn runs_beside_collection(package: &str, target: &str) -> bool {
    match target {
        "ios" => package == calls::PACKAGE_ID,
        "macos" => matches!(
            package,
            login_item::PACKAGE_ID | vision::PACKAGE_ID | NOTIFICATIONS
        ),
        _ => false,
    }
}

/// Send a standard package's call to its linked provider.
pub fn bind_provider(m: &mut contract_syntax::ModuleDecl) {
    // The host writes plain text itself. A plan keeps one package for each extension, so the
    // provider needs its own.
    if m.package == clipboard::PACKAGE_ID {
        m.extension = "clipboard-calls".into();
    }
    m.package.insert_str(0, "local/");
}

pub fn bind_native_calls(file: &mut contract_syntax::File, target: &str) {
    for m in &mut file.modules {
        let slice = request_slice(&m.request);
        // The compiler leaves a write of the text alone to the host.
        let host_write = (m.package.as_str(), m.declared.as_str(), m.options.len())
            == (clipboard::PACKAGE_ID, clipboard::WRITE_TEXT, 1);
        if !host_write
            && slice.is_some_and(|slice| links_call(&m.package, slice, &m.declared, target))
        {
            bind_provider(m);
        }
    }
}

/// The slice that a package call's `schema:<slice>:<digest>` request names.
pub fn request_slice(request: &str) -> Option<&str> {
    let (slice, _) = request.strip_prefix("schema:")?.split_once(':')?;
    Some(slice)
}

/// Whether this call reads how loud an `audio` plays.
pub fn reads_level(package: &str, declared: &str) -> bool {
    provider_interface(package) == media::PACKAGE_ID && declared == media::PLAYBACK_LEVEL
}

/// Whether the target's host links a provider for this call of a standard package.
pub fn links_call(package: &str, slice: &str, declared: &str, target: &str) -> bool {
    match (package, slice, declared) {
        (SIGN_IN, "apple", "signInWithApple" | "getAppleCredentialState") => {
            matches!(target, "ios" | "macos")
        }
        (SIGN_IN, "google", "signInWithGoogle") => matches!(target, "android" | "ios" | "macos"),
        (background::PACKAGE_ID, background::SYNC, _) => target == "ios",
        (bluetooth::PACKAGE_ID, "core", _) | (sensors::PACKAGE_ID, "core", sensors::HINGE) => {
            matches!(target, "ios" | "android")
        }
        (language_model::PACKAGE_ID, language_model::DOWNLOAD, _)
        | (media::PACKAGE_ID, media::STILL, media::STILL_PHOTO) => target == "android",
        (media::PACKAGE_ID, media::CAMERA, media::PHOTO) => {
            matches!(target, "ios" | "android")
        }
        (media::PACKAGE_ID, media::AUDIO, media::START | media::STOP | media::LEVEL)
        | (
            media::PACKAGE_ID,
            media::VIDEO,
            media::START_VIDEO | media::STOP_VIDEO | media::MUTE_VIDEO,
        )
        | (media::PACKAGE_ID, media::PLAYBACK, media::PLAYBACK_LEVEL)
        | (browser::PACKAGE_ID, browser::CORE, browser::OPEN)
        | (device::PACKAGE_ID, device::CORE, _)
        | (device::PACKAGE_ID, device::EXITS, device::EXIT_REASONS)
        | (local_auth::PACKAGE_ID, local_auth::CORE, _)
        | (photos::PACKAGE_ID, photos::PICKER, photos::PICK_MEDIA)
        | (vision::PACKAGE_ID, "faces" | "crop" | "resize", _)
        | (language_model::PACKAGE_ID, _, _)
        | (passkeys::PACKAGE_ID, _, _) => {
            matches!(target, "ios" | "macos" | "android")
        }
        (local_network::PACKAGE_ID, local_network::CORE, _) => {
            matches!(target, "ios" | "macos" | "android" | "linux")
        }
        (contacts::PACKAGE_ID, contacts::CORE, contacts::SELECT)
        | (photos::PACKAGE_ID, photos::LIBRARY, photos::QUERY_LIBRARY | photos::OPEN_PHOTO)
        | (location::PACKAGE_ID, location::CORE, location::POSITION | location::PERMISSION) => {
            matches!(target, "ios" | "android")
        }
        (clipboard::PACKAGE_ID, clipboard::CORE, clipboard::WRITE_PNG) => {
            matches!(target, "ios" | "macos" | "android" | "linux")
        }
        (device::PACKAGE_ID, device::PIN, device::REQUEST_PIN_WIDGET) => target == "android",
        (clipboard::PACKAGE_ID, clipboard::CORE, clipboard::WRITE_TEXT) => {
            matches!(target, "ios" | "macos" | "android")
        }
        (clipboard::PACKAGE_ID, clipboard::LINK, clipboard::WRITE_URL)
        | (clipboard::PACKAGE_ID, clipboard::KINDS, clipboard::CHANGES)
        | (clipboard::PACKAGE_ID, clipboard::CORE, clipboard::READ_TEXT | clipboard::WRITE_HTML)
        | (clipboard::PACKAGE_ID, clipboard::IMAGE, clipboard::WRITE_IMAGE)
        | (clipboard::PACKAGE_ID, clipboard::PASTE, clipboard::READ_IMAGE) => {
            matches!(target, "ios" | "macos" | "android" | "linux" | "windows")
        }
        (clipboard::PACKAGE_ID, clipboard::ITEMS, clipboard::WRITE_ITEMS)
        | (clipboard::PACKAGE_ID, clipboard::DETECT, _) => matches!(target, "ios" | "macos"),
        (webview::PACKAGE_ID, webview::BROWSER, _) => target == "macos",
        (app_icon::PACKAGE_ID, app_icon::CORE, app_icon::READ | app_icon::SET) => {
            matches!(target, "ios" | "android" | "macos" | "linux" | "windows")
        }
        (scanner::PACKAGE_ID, _, _) => matches!(target, "ios" | "macos" | "android" | "web"),
        (login_item::PACKAGE_ID, _, _) => matches!(target, "macos" | "windows" | "linux"),
        (age_range::PACKAGE_ID, "play", _) => target == "android",
        (age_range::PACKAGE_ID | calls::PACKAGE_ID, _, _) => target == "ios",
        (vision::PACKAGE_ID | dictionary::PACKAGE_ID | translation::PACKAGE_ID, _, _) => {
            matches!(target, "ios" | "macos")
        }
        (NOTIFICATIONS, "local", SCHEDULE)
        | (NOTIFICATIONS, "dismiss", CANCEL)
        | (NOTIFICATIONS, "status", STATUS)
        | (NOTIFICATIONS, "permission", REQUEST_PERMISSION) => {
            matches!(target, "ios" | "macos" | "android" | "linux" | "windows")
        }
        (NOTIFICATIONS, "push", SUBSCRIBE | UNSUBSCRIBE | PUSH_SUBSCRIPTION) => {
            matches!(target, "ios" | "android")
        }
        (NOTIFICATIONS, "events", PUSH_EVENTS) => target == "android",
        (NOTIFICATIONS, "settings", NOTIFICATION_SETTINGS) => {
            matches!(target, "ios" | "macos" | "android")
        }
        (NOTIFICATIONS, slice, name) if slice == BADGE.0 && BADGE.1.contains(&name) => {
            matches!(target, "ios" | "macos" | "linux" | "windows")
        }
        _ => false,
    }
}

/// Completes the interface of a toolchain package that only the Apple hosts provide.
fn apple_only(schema: &mut ModuleSchema, (binding, min_os): (&str, Option<&str>), elsewhere: &str) {
    native_targets(
        schema,
        |target| matches!(target, Target::Ios | Target::Macos).then_some((binding, min_os)),
        elsewhere,
    );
}

fn native_targets<'a>(
    schema: &mut ModuleSchema,
    binding: impl Fn(Target) -> Option<(&'a str, Option<&'a str>)>,
    elsewhere: &str,
) {
    schema.kind = ModuleKind::FirstParty;
    schema.version = env!("CARGO_PKG_VERSION").into();
    let provider = &mut schema.providers[0];
    provider.default_for_targets = Target::ALL
        .into_iter()
        .filter(|&t| binding(t).is_some())
        .collect();
    provider.targets = Target::ALL
        .into_iter()
        .map(|target| {
            let sdk = binding(target);
            let supported = sdk.is_some();
            TargetSupport {
                target,
                supported,
                min_os: sdk.and_then(|(_, min)| min.map(str::to_owned)),
                binding: sdk.map(|(name, _)| name.into()),
                refusal_reason: (!supported).then(|| elsewhere.into()),
                predicates: vec![],
                receipt_class: ReceiptClass::Unattended,
            }
        })
        .collect();
}
