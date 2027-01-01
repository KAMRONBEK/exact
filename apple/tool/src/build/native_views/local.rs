//! App-owned packages (LLP 1172.008.003 D2–D5).
use super::calls::{at_class, declares_controller, swift_errors};
use super::library::Library;
use super::sdk::captures_source_location;
use crate::build::swift_link::{self, SimulatorJobs};
pub use crate::build::widgets::own::Files as WidgetFiles;
use crate::{root, strings};
pub use exact_apple_stamp::plist::APPLE_SIGN_IN;
use exact_apple_stamp::{plist::Entitlements, SdkTarget};
pub use exact_module_schema::local::passkeys::GRANT as PASSKEYS;
pub use exact_module_schema::local::{
    approves, check_apple_client, mounts_routes, protocol_routes,
};
pub use exact_module_schema::Target;
use exact_module_schema::{codegen, local};
use exact_plan::Plan;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

#[cfg(target_os = "macos")]
#[path = "editor.rs"]
mod editor;
#[cfg(target_os = "macos")]
pub use editor::clear_ios_editor;
#[cfg(target_os = "macos")]
pub(in crate::build) use editor::publish as publish_commands;

#[path = "provider_inputs.rs"]
mod provider_inputs;
pub use provider_inputs::fixture;

#[path = "local_mac.rs"]
mod mac;
pub use mac::{macos, macos_mapped, MacWidgets};

#[derive(Debug, Default)]
pub struct Packages {
    preview_report: bool,
    preview_rate: bool,
    providers: Vec<Provider>,
    preview_database: Option<String>,
    pub(crate) call_transport: Option<String>,
    #[cfg(target_os = "macos")]
    pub(in crate::build) editor: Option<PathBuf>,
    #[cfg(target_os = "macos")]
    editor_sources: BTreeMap<String, Vec<PathBuf>>,
    #[cfg(test)]
    capture_access: Option<PathBuf>,
    temporary_files: bool,
    share_claim: bool,
    pub picked_files: bool,
    pub playback_level: bool,
    documents: bool,
    pub launch_file: bool,
    pub(super) mac_viewers: bool,
    safari_services: bool,
    pub apple_sign_in: bool,
    /// The domain whose passkeys the app may use.
    pub passkey_domain: Option<String>,
    /// The Bonjour services that the app can search for.
    service_types: BTreeSet<String>,
    /// Each signing grant and its optional iCloud container.
    signing_grants: BTreeMap<String, Option<String>>,
    pub(in crate::build) receipt: Option<Vec<u8>>,
    graph: super::sdk::Graph,
    lock: PathBuf,
    operations: Vec<super::calls::Operation>,
    commands: String,
    bindings: String,
    pub(in crate::build) legacy: Vec<PathBuf>,
    pub(super) legacy_root: Option<PathBuf>,
    pub purposes: BTreeMap<String, String>,
    background_modes: BTreeSet<String>,
    flags: BTreeSet<&'static str>,
    /// Entitlements that a signed Mac app needs for its device grants.
    pub entitlements: BTreeSet<&'static str>,
    live_activities: bool,
    /// A server starts a Live Activity of the app by push.
    push_start: bool,
    pub mac_widgets: Option<Box<MacWidgets>>,
    pub(super) routes: BTreeMap<String, String>,
    pub callbacks: BTreeSet<String>,
    pub(super) installed_abi: bool,
    pub(super) resident: bool,
    pub slots: bool,
    pub views: bool,
    pub calls: bool,
    pub(crate) script_streams: bool,
    pub background_calls: bool,
    /// A notification tap can open a page.
    pub reminder_paths: bool,
    notification_clicks: bool,
    notification_shows: bool,
    push_wakes: bool,
    /// Swift that runs the providers granted `app.launch`.
    launch: String,
    call_launch: String,
    push_handlers: String,
    /// The only package allowed to resolve a Spotlight selection.
    pub(super) spotlight: Option<String>,
    /// Swift that makes the providers that work from the start of a window.
    start: String,
    pub hatches: Vec<String>,
}

#[derive(Debug)]
pub(super) struct Provider {
    package: String,
    pub(super) bindings: String,
    pub(super) module: String,
    directory: PathBuf,
    pub(super) sources: Vec<PathBuf>,
    /// A provider written in Rust has this and no Swift sources.
    library: Option<Library>,
}

impl Provider {
    fn headers(&self) -> Option<PathBuf> {
        let headers = self.directory.with_file_name("swift/include");
        (!local::app_owned(&self.package) && headers.is_dir()).then_some(headers)
    }
}

/// The calls of the app's own modules and of the packages whose Swift the build links.
pub(crate) fn calls(plan: &Plan) -> impl Iterator<Item = &exact_plan::ModulesRow> {
    plan.modules
        .iter()
        .filter(|m| plan.str(m.package).starts_with("local/"))
}

/// The views of the same modules and packages.
pub(crate) fn views(plan: &Plan) -> impl Iterator<Item = &exact_plan::ViewsRow> {
    plan.views
        .iter()
        .filter(|v| plan.str(v.package).starts_with("local/"))
}

pub fn has_calls(plan: &Plan) -> bool {
    calls(plan).next().is_some()
}

/// Whether a Mac app with an account collection can answer every call.
pub fn runs_beside_collection(plan: &Plan) -> bool {
    calls(plan).all(|row| {
        let package = local::provider_interface(plan.str(row.package));
        package == local::login_item::PACKAGE_ID
    })
}

pub fn has_view_commands(plan: &Plan) -> bool {
    calls(plan).any(|row| plan.str(row.declared).contains('.'))
}

pub fn has_views(plan: &Plan) -> bool {
    views(plan).next().is_some()
}

/// Whether the Mac shows definitions beside the words of its views.
pub fn shows_definitions(plan: &Plan) -> bool {
    use local::dictionary::{LOOK_UP, PROVIDER};
    plan.modules
        .iter()
        .any(|m| plan.str(m.package) == PROVIDER && plan.str(m.declared) == LOOK_UP)
}

pub fn pastes_private_items(plan: &Plan) -> bool {
    exact_core_plan::paste_items_required(plan)
        && exact_core_plan::lists::uses_paste(plan)
        && calls(plan).any(|m| {
            local::provider_interface(plan.str(m.package)) == local::clipboard::PACKAGE_ID
                && plan.str(m.declared) == local::clipboard::WRITE_ITEMS
        })
}

pub fn needs_clipboard_sanitizer(plan: &Plan) -> bool {
    [
        local::clipboard::WRITE_HTML,
        local::clipboard::WRITE_PNG,
        local::clipboard::READ_IMAGE,
    ]
    .into_iter()
    .any(|call| local::sanitizes_clipboard(plan, call))
}

/// The engine of a collection has no entry for the commands of a browser tab.
pub fn has_browser(plan: &Plan) -> bool {
    plan.views
        .iter()
        .any(|v| plan.str(v.package) == local::BROWSER_PROVIDER)
}

pub(crate) struct LegacyRequests<'a> {
    pub(crate) uses: Vec<(exact_plan::NodesId, Option<&'a str>)>,
    pub(crate) hatches: Vec<String>,
}

pub(crate) fn legacy_requests(plan: &Plan, target: Target) -> LegacyRequests<'_> {
    let ios = exact_plan::Plan::hatch_platform_bit("ios");
    let declared: BTreeSet<&str> = if target == Target::Ios {
        plan.hatches
            .iter()
            .filter_map(|h| {
                let w = plan.str(h.word);
                ((h.platforms & ios) != 0 && !w.is_empty() && w != "arranged-panes").then_some(w)
            })
            .collect()
    } else {
        BTreeSet::new()
    };
    let (mut seen, mut uses, mut used_hatches, mut dynamic) =
        (BTreeSet::new(), Vec::new(), BTreeSet::new(), false);
    for (index, node) in plan.nodes.iter().enumerate() {
        for id in node.bindings.iter() {
            let b = plan.binding(id);
            if b.kind != exact_plan::BindingKind::Prop {
                continue;
            }
            if b.id == exact_schema::PropId::NativeViewModuleName as u16 {
                let tag = crate::selection::literal_string(plan, b.expr);
                let is_local = tag
                    .and_then(|name| plan.view_named(name))
                    .is_some_and(|v| plan.str(v.package).starts_with("local/"));
                if !is_local && seen.insert(tag) {
                    uses.push((exact_plan::NodesId(index as u32), tag));
                }
            } else if !declared.is_empty() && b.id == exact_schema::PropId::Hatch as u16 {
                match crate::selection::literal_string(plan, b.expr) {
                    Some(w) if declared.contains(w) => {
                        used_hatches.insert(w.to_owned());
                    }
                    Some(_) => {}
                    None => dynamic = true,
                }
            }
        }
    }
    let hatches = if dynamic {
        declared.into_iter().map(str::to_owned).collect()
    } else {
        used_hatches.into_iter().collect()
    };
    LegacyRequests { uses, hatches }
}

#[cfg(test)]
pub(crate) fn reachable_ios_app_hatches(plan: &Plan) -> Vec<String> {
    legacy_requests(plan, Target::Ios).hatches
}

pub fn ios(plan: &Plan, app: &Path) -> Result<Packages, String> {
    resolve(plan, app, Target::Ios)
}

pub fn inspect(app: &Path, plan: &Plan, target: Target) -> Result<local::Release, String> {
    match resolve(plan, app, target)?.receipt {
        Some(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string()),
        None => local::inspect(app, plan, target),
    }
}

fn resolve(plan: &Plan, app: &Path, target: Target) -> Result<Packages, String> {
    check(plan, app, target).map_err(messages)
}

fn messages(errors: Vec<ViewRefusal>) -> String {
    errors
        .into_iter()
        .map(|error| error.message)
        .collect::<Vec<_>>()
        .join("\n")
}

pub struct ViewRefusal {
    pub node: Option<exact_plan::NodesId>,
    pub message: String,
    pub(crate) cause: RefusalCause,
}

pub(crate) enum RefusalCause {
    MissingProvider,
    MissingPurpose(&'static str),
    ProtocolHandler,
    Configuration,
}

impl From<String> for ViewRefusal {
    fn from(message: String) -> Self {
        Self {
            node: None,
            message,
            cause: RefusalCause::Configuration,
        }
    }
}

impl From<local::AppleAccessError> for ViewRefusal {
    fn from(error: local::AppleAccessError) -> Self {
        Self {
            node: None,
            message: error.message,
            cause: error
                .missing_purpose
                .map_or(RefusalCause::Configuration, RefusalCause::MissingPurpose),
        }
    }
}

pub fn check_macos(
    plan: &Plan,
    app: &Path,
    map: Option<&contract::SourceMap>,
) -> Result<Packages, Vec<ViewRefusal>> {
    check_with_requests(
        plan,
        app,
        Target::Macos,
        legacy_requests(plan, Target::Macos),
        map,
        None,
    )
}

pub(crate) fn check(plan: &Plan, app: &Path, target: Target) -> Result<Packages, Vec<ViewRefusal>> {
    check_with_requests(plan, app, target, legacy_requests(plan, target), None, None)
}

pub(crate) fn check_with_requests(
    plan: &Plan,
    app: &Path,
    target: Target,
    LegacyRequests {
        uses,
        hatches: reachable_hatches,
    }: LegacyRequests<'_>,
    map: Option<&contract::SourceMap>,
    bundles: Option<&mut local::IosBundles>,
) -> Result<Packages, Vec<ViewRefusal>> {
    let general = |message: String| vec![ViewRefusal::from(message)];
    if target == Target::Ios {
        super::calls::check_window_resize(plan, app).map_err(general)?;
    }
    let mut result = Packages {
        calls: has_calls(plan),
        script_streams: map.is_some_and(contract::SourceMap::imports_module_stream),
        slots: exact_core_link::plan_uses_native_slots(plan),
        routes: protocol_routes(app).map_err(general)?,
        lock: app.join("modules/Package.resolved"),
        views: has_views(plan) || !uses.is_empty(),
        reminder_paths: local::routed_reminders(plan) || local::notification_clicks(plan),
        notification_clicks: local::notification_clicks(plan),
        push_wakes: local::push_messages(plan),
        notification_shows: local::hears_reminders(plan).is_some(),
        ..Packages::default()
    };
    if target == Target::Macos {
        result
            .select_mac_handlers(app, plan, map)
            .map_err(general)?;
    }
    if !uses.is_empty() || !reachable_hatches.is_empty() {
        let legacy = super::discover_swift_sources(app).map_err(general)?;
        if !legacy.is_empty() {
            result.legacy_root = Some(app.join("modules/apple"));
            result.legacy = legacy;
            result.hatches = reachable_hatches;
        } else if !uses.is_empty() {
            const FIX: &str =
                "Define an `ExactModule` subclass and `let exactModule: ExactModule.Type = ...`.";
            return Err(uses
                .into_iter()
                .map(|(node, tag)| {
                    let view = tag.map_or_else(
                        || "A native view".into(),
                        |name| format!("Native view `{name}`"),
                    );
                    ViewRefusal {
                        node: Some(node),
                        cause: RefusalCause::MissingProvider,
                        message: format!(
                            "{view} requires an implementation in `modules/apple/*.swift`. {FIX}"
                        ),
                    }
                })
                .collect());
        }
    }
    let result =
        resolve_packages(plan, app, target, result, bundles).map_err(|error| vec![error])?;
    result
        .check_widget_scheme("host.macos.urlSchemes", result.callbacks.iter())
        .map_err(general)?;
    Ok(result)
}

// A collection plan keeps the public package ID of a call without a provider there.
pub(in crate::build) fn check_unbound_calls(plan: &Plan) -> Result<(), String> {
    if let Some((call, id)) =
        local::standalone_apple_calls(plan).find(|(_, id)| !id.starts_with("local/"))
    {
        return Err(format!(
            "Use {call} from {id} in a standalone app without collections."
        ));
    }
    Ok(())
}

#[path = "local_notifications.rs"]
mod notifications;

#[path = "local_packages.rs"]
mod packages;
#[path = "local_sharing.rs"]
mod sharing;
use packages::resolve_packages;
pub(in crate::build) use packages::{apple_provider, sign_in_bindings, swift_bindings};

/// The app links one defining image for shared SDK types. A package is its own
/// Swift target, so names of app authors' private helpers and files can repeat.
pub struct Build<'a> {
    pub out: &'a Path,
    pub cache: &'a Path,
    pub resources: &'a Path,
    pub sdk: &'a str,
    pub sdk_name: &'a str,
    pub triple: &'a str,
    pub has_exact_modules: bool,
}

#[derive(Clone, Copy)]
enum Product {
    Archive,
    PublicAPI,
    InstalledProvider,
    InstalledRegistration,
}

/// The flags of the SDK modules and of each provider that links with them. Swift copies
/// `withCheckedContinuation` into both. The linker can pair the code of one copy with the
/// frame size of the other, and unoptimized code needs a larger frame.
fn development_flags(sdk: &str, cache: &Path, help: &str) -> Vec<String> {
    if sdk == "macosx" {
        let mut flags = strings(&["-Onone"]);
        let combined = "-no-emit-module-separately-wmo";
        if help.split_whitespace().any(|arg| arg == combined) {
            flags.push(combined.into());
        }
        return flags;
    }
    let mut flags = strings(&["-Osize"]);
    flags.extend(super::reuse::swift_cache_options(cache, help));
    flags
}

fn swift_archive(out: &Path, name: &str) -> PathBuf {
    out.join(format!("lib{name}.a"))
}

impl Build<'_> {
    fn compile_registration(
        &self,
        registry: String,
        search: &[String],
        product: Product,
        flags: &[String],
    ) -> Result<PathBuf, String> {
        let source = self.out.join("ExactRegistration.swift");
        fs::write(&source, registry).map_err(|e| e.to_string())?;
        self.compile("ExactRegistration", &[source], search, product, flags)
    }

    fn compile(
        &self,
        name: &str,
        sources: &[PathBuf],
        search: &[String],
        product: Product,
        compiler_flags: &[String],
    ) -> Result<PathBuf, String> {
        let mut command = swift_link::module_command(
            name,
            "6",
            self.sdk,
            self.triple,
            compiler_flags.iter().cloned(),
        );
        let archive = matches!(product, Product::Archive | Product::PublicAPI);
        let output = if archive {
            command.extend(strings(&[
                "-I",
                &self.out.display().to_string(),
                "-emit-library",
                "-static",
            ]));
            swift_archive(self.out, name)
        } else {
            command.push("-emit-object".into());
            self.out.join(format!("{name}.o"))
        };
        if !matches!(product, Product::InstalledRegistration) {
            swift_link::emit_module(&mut command, self.out, name);
        }
        if matches!(product, Product::PublicAPI | Product::InstalledRegistration) {
            command.push("-enable-library-evolution".into());
        }
        if matches!(product, Product::PublicAPI) {
            swift_link::emit_interface(&mut command, self.out, name);
        }
        command.extend_from_slice(search);
        let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
        command.extend(sources.iter().map(|p| match p.strip_prefix(&cwd) {
            Ok(relative) if !archive => Path::new(".").join(relative).display().to_string(),
            _ => p.display().to_string(),
        }));
        command.extend(["-o".into(), output.display().to_string()]);
        let directory = if archive { root() } else { ".".into() };
        crate::run_swift_in(&directory, &command, self.cache)
            .map(|_| output)
            .map_err(|e| format!("compile Swift package {name}: {e}"))
    }
}

#[derive(Clone, Copy)]
enum Composition<'a> {
    Embedded,
    Tests,
    Development(&'a str),
    Installed(&'a Path),
}

impl Composition<'_> {
    fn separate(self) -> bool {
        matches!(self, Self::Development(_) | Self::Installed(_))
    }
}

impl Packages {
    /// The app.json field and a warning for each HealthKit purpose that may end the app.
    /// A short purpose has done so during authorization. The length is a heuristic.
    pub(crate) fn short_purposes(&self) -> Vec<(String, String)> {
        [
            "NSHealthShareUsageDescription",
            "NSHealthUpdateUsageDescription",
        ]
        .into_iter()
        .filter(|key| {
            self.purposes
                .get(*key)
                .is_some_and(|purpose| purpose.trim().chars().count() < 20)
        })
        .map(|key| {
            let field = format!("apple.permissions.{key}");
            let message = format!("app.json {field} is very short. HealthKit may end the app when it asks for access. Write a full sentence explaining how the app uses the data.");
            (field, message)
        })
        .collect()
    }

    /// For a build, which reports no findings. `exact check ios` reports the same warnings.
    pub(crate) fn warn_short_purposes(&self) {
        for (_, message) in self.short_purposes() {
            eprintln!("warning: {message}");
        }
    }

    pub(crate) fn check_widget_product(&self, manifest: &contract::Manifest) -> Result<(), String> {
        if let Some(name) = crate::build::widgets::own::product(manifest) {
            self.graph.widget(name)?;
        }
        Ok(())
    }

    pub(in crate::build) fn attach_widget_product(
        &self,
        name: &str,
        ctx: &Build<'_>,
        args: &mut Vec<String>,
    ) -> Result<(), String> {
        let mut graph = self.graph.widget(name)?;
        let (search, plugins) = graph.build(ctx, &self.lock, args)?;
        args.extend(search);
        args.extend(plugins);
        graph.copy_bundles(ctx.resources)
    }

    pub(in crate::build) fn ios_entitlements(
        &self,
        manifest: &contract::Manifest,
        identifier: &str,
        sdk: SdkTarget,
        development: bool,
        account: bool,
    ) -> Entitlements {
        let mut entitlements = Entitlements::new(
            manifest,
            identifier,
            sdk,
            development,
            self.views || self.calls,
            account,
        );
        let development = sdk == SdkTarget::Simulator || development;
        for (name, container) in &self.signing_grants {
            entitlements.enable_device(name, container.as_deref(), development);
        }
        if self.apple_sign_in {
            entitlements.enable_apple_sign_in();
        }
        if let Some(domain) = &self.passkey_domain {
            entitlements.enable_passkeys(domain);
        }
        if self.push_registration()
            || self.background_modes.contains(local::REMOTE_NOTIFICATION)
            || self.push_start
            || self.signing_grants.contains_key(local::calls::PUSH)
        {
            entitlements.enable_push(development);
        }
        entitlements
    }

    pub(in crate::build) fn show_activities(&mut self, push: bool, frequent: bool) {
        self.live_activities = true;
        self.push_start = push;
        if frequent {
            self.flags.insert("NSSupportsLiveActivitiesFrequentUpdates");
        }
    }

    pub(in crate::build) fn writes_clipboard_image(&self) -> bool {
        self.operations
            .iter()
            .any(|op| op.module == "ExactClipboard" && op.name == local::clipboard::WRITE_IMAGE)
    }

    pub(in crate::build) fn only_call_providers(&self, plan: &Plan) -> bool {
        self.call_transport.as_deref().is_some_and(|transport| {
            !has_views(plan)
                && calls(plan).all(|row| {
                    let id = local::provider_interface(plan.str(row.package));
                    id == local::calls::PACKAGE_ID || id == transport
                })
        })
    }

    pub(in crate::build) fn has_module(&self, name: &str) -> bool {
        self.providers.iter().any(|p| p.module == name)
    }

    /// Publish a fixed registration surface even when the sample app does not use every entry.
    pub(in crate::build) fn enable_installed_abi(&mut self) {
        self.installed_abi = true;
        self.calls = true;
        self.views = true;
    }

    /// The inputs of the link, by a name that a person can look for, or why each build links.
    pub(in crate::build) fn simulator_inputs(
        &mut self,
        app: &Path,
        work: &Path,
    ) -> crate::Result<Result<Vec<(String, String)>, String>> {
        use exact_apple_stamp::host_manifest::sha256_hex;
        let named = |path: &Path| path.strip_prefix(app).unwrap_or(path).display().to_string();
        let place = |path: &Path| super::reuse::place(app, path);
        // A reused link restores nothing that a module itself adds to the app.
        if self.providers.is_empty() {
            return Ok(Err("the app has no Swift module".into()));
        }
        if !self.can_register() || self.launches() {
            let uses =
                "slot, app.launch, app.spotlight, push registration, notificationshow, notifications that open a page, background tasks, launch files, temporary files or the playback level";
            return Ok(Err(format!("a module uses {uses}")));
        }
        if let Some(shader) = self.graph.shaders.first() {
            return Ok(Err(format!("{} is a Metal shader", named(shader))));
        }
        for provider in &self.providers {
            // Decide for the whole graph before redirecting any source to the snapshot. Only the
            // complete build checks what Cargo reads for a Rust provider.
            if provider.library.is_some() {
                return Ok(Err(format!("{} is written in Rust", provider.package)));
            }
            let mut files = provider.sources.iter().chain([&provider.directory]);
            if files.any(|path| place(path).is_err()) {
                let package = &provider.package;
                return Ok(Err(format!("the files of {package} are outside the app")));
            }
            if provider.headers().is_some() {
                return Ok(Err(format!(
                    "{} uses C headers outside the Swift snapshot",
                    provider.package
                )));
            }
            let frameworks = provider.directory.join("Frameworks");
            if frameworks.is_symlink() || frameworks.try_exists()? {
                return Ok(Err(format!(
                    "{} has frameworks",
                    named(&provider.directory)
                )));
            }
        }

        let mut inputs = Vec::new();
        let snapshot = work.join("inputs");
        let stage = |path: &Path, inputs: &mut Vec<_>| -> crate::Result<PathBuf> {
            let relative = place(path).map_err(|e| e.to_string())?;
            let bytes =
                exact_apple_stamp::fs_confined::read_no_follow(path).map_err(|e| e.to_string())?;
            inputs.push((relative.display().to_string(), sha256_hex(&bytes)));
            // Compile the bytes we compared even if the author saves again.
            let copy = snapshot.join(&relative);
            fs::create_dir_all(copy.parent().unwrap())?;
            fs::write(&copy, bytes)?;
            Ok(copy)
        };
        if self.graph.has_packages() {
            if self.lock.is_symlink() {
                return Ok(Err(format!("{} is a symbolic link", named(&self.lock))));
            }
            let lock = if self.lock.try_exists()? {
                stage(&self.lock, &mut inputs)?
            } else {
                self.lock.clone()
            };
            let staged = self
                .graph
                .stage_library(app, &snapshot, &lock, |path| stage(path, &mut inputs));
            match staged {
                Ok(manifest) => inputs.push(("Swift package manifest".into(), manifest)),
                Err(why) => {
                    if snapshot.try_exists()? {
                        fs::remove_dir_all(&snapshot)?;
                    }
                    return Ok(Err(why));
                }
            }
        }
        for provider in &mut self.providers {
            let declaration = provider.directory.with_file_name("module.contract");
            if declaration.is_file() {
                stage(&declaration, &mut inputs)?;
            }
            for path in &mut provider.sources {
                *path = stage(path, &mut inputs)?;
            }
            provider.directory =
                snapshot.join(place(&provider.directory).map_err(|e| e.to_string())?);
            inputs.push((
                format!("{} bindings", provider.module),
                sha256_hex(provider.bindings.as_bytes()),
            ));
        }
        self.lock = snapshot.join("modules/Package.resolved");
        let mut registry = String::new();
        self.register_routes(&mut registry);
        self.emit_registration(&mut registry, Composition::Installed(work));
        // Each build copies the files. A new name can be that of a Swift package's bundle.
        inputs.push((
            "resource bundles".into(),
            format!("{:?}", self.bundle_names()),
        ));
        inputs.push((
            "module registration".into(),
            sha256_hex(registry.as_bytes()),
        ));
        Ok(Ok(inputs))
    }

    /// Compile only the selected app code. The caller supplies the matching host
    /// object and links the two SDK archives once in the final executable.
    pub fn attach_installed(&self, ctx: &Build<'_>, sdk_dir: &Path) -> Result<Vec<String>, String> {
        reject_if!(!self.can_register() =>
            "the installed host supports only local providers without slot, background tasks, launch files, temporary files, notificationshow, reminder paths, push registration, callEvents, playback levels or app.spotlight");
        fs::create_dir_all(ctx.out).map_err(|e| e.to_string())?;
        let mode = Composition::Installed(sdk_dir);
        let mut flags = development_flags(ctx.sdk_name, ctx.cache, "");
        // Swift otherwise embeds absolute provider paths in runtime diagnostics.
        if let Some(root) = self.lock.parent().and_then(Path::parent) {
            for arg in ["-file-prefix-map", "-debug-prefix-map"] {
                flags.extend([arg.into(), format!("{}=app", root.display())]);
            }
            flags.extend(strings(&["-file-compilation-dir", "app"]));
        }
        let mut registry = String::new();
        self.register_routes(&mut registry);
        let (mut args, mut search) = self.compile_providers(ctx, mode, &flags, &mut registry)?;
        self.emit_registration(&mut registry, mode);
        // Providers see only the SDKs. Only registration imports the selected
        // providers, so a removed provider cannot leak into a later build.
        search.extend(["-I".into(), ctx.out.display().to_string()]);
        let object =
            ctx.compile_registration(registry, &search, Product::InstalledRegistration, &flags)?;
        args.insert(0, object.display().to_string());
        self.write_receipt(ctx)?;
        Ok(args)
    }

    pub(in crate::build) fn apply_plist(&self, opts: &mut exact_apple_stamp::plist::PlistOptions) {
        opts.usage_descriptions.extend(self.purposes.clone());
        opts.add_background_modes(self.background_modes.iter().cloned());
        opts.flags.extend(&self.flags);
        opts.live_activities |= self.live_activities;
        self.list_service_types(&mut opts.info_keys);
        opts.authentication_schemes = self.callbacks.iter().cloned().collect();
        for scheme in self.url_schemes() {
            opts.add_url_scheme(&scheme);
        }
    }

    /// Adds the types that a package looks for to those that the app lists for its own modules.
    pub fn list_service_types(&self, keys: &mut BTreeMap<String, serde_json::Value>) {
        if self.service_types.is_empty() {
            return;
        }
        let listed = keys.entry("NSBonjourServices".into()).or_default();
        let own = listed.as_array().into_iter().flatten();
        let own = own.filter_map(|ty| ty.as_str().map(str::to_owned));
        *listed = self
            .service_types
            .iter()
            .cloned()
            .chain(own)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
    }

    pub fn has_hatches(&self) -> bool {
        !self.hatches.is_empty()
    }

    /// Whether a provider runs at launch.
    pub fn launches(&self) -> bool {
        !self.launch.is_empty()
    }

    pub(in crate::build) fn local_auth(&self) -> bool {
        self.providers
            .iter()
            .any(|p| p.package == local::local_auth::PACKAGE_ID)
    }

    fn reads_hinge(&self) -> bool {
        let mut packages = self.providers.iter().map(|p| p.package.as_str());
        packages.any(|name| name == local::sensors::PACKAGE_ID)
    }

    pub fn rust_streams(&self) -> bool {
        self.providers
            .iter()
            .any(|provider| provider.library.as_ref().is_some_and(Library::has_streams))
    }

    pub(in crate::build) fn may_embed_controller(&self) -> bool {
        self.may_supply(declares_controller)
    }

    pub(in crate::build) fn may_supply_history(&self) -> bool {
        self.may_supply(super::calls::declares_history)
    }

    /// Binaries and macros can supply a view hook. Frameworks and legacy SDK
    /// packages join the graph after the host selects its hooks.
    fn may_supply(&self, declares: fn(&str) -> bool) -> bool {
        self.views
            && (self.installed_abi
                || self.has_swift_packages()
                || self
                    .legacy_root
                    .iter()
                    .any(|root| root.join("SDK").is_dir())
                || self
                    .providers
                    .iter()
                    .map(|p| &p.directory)
                    .chain(&self.legacy_root)
                    .any(|root| root.join("Frameworks").is_dir())
                || self
                    .providers
                    .iter()
                    .flat_map(|p| &p.sources)
                    .chain(&self.legacy)
                    .any(|path| fs::read_to_string(path).map_or(true, |s| declares(&s))))
    }

    pub fn local_views(&self) -> bool {
        self.installed_abi || !self.bindings.is_empty()
    }

    fn needs_capture_permission(&self) -> bool {
        self.installed_abi
            || self.purposes.contains_key("NSCameraUsageDescription")
            || self.purposes.contains_key("NSMicrophoneUsageDescription")
    }

    /// Within the first package, prefer platform sources over shared Apple sources.
    /// Break ties by path.
    /// Name a toolchain provider by package because its sources live outside the app.
    pub(in crate::build) fn first_ios_provider(&self, app: &Path) -> Option<String> {
        self.providers.first().map(|p| {
            let entry = p.directory.with_file_name("rust").join("lib.rs");
            let library = p.library.as_ref().map(|_| entry);
            p.sources
                .iter()
                .chain(&library)
                .filter(|path| path.starts_with(app))
                .min_by_key(|path| (!path.starts_with(&p.directory), *path))
                .and_then(|path| path.strip_prefix(app).ok())
                .map(|path| path.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|| p.package.clone())
        })
    }

    pub(crate) fn select_share_claim(
        &mut self,
        plan: &Plan,
        manifest: &serde_json::Value,
        origin: bool,
    ) -> Result<(), String> {
        self.share_claim = manifest["share_target"]["claim"] == "acknowledged";
        // The view holds the claim, and a change of login replaces the view.
        if self.share_claim && origin {
            return Err("An app with an account collection cannot use share_target.claim. Remove claim to take a share out of the inbox when its route opens.".into());
        }
        if self.share_claim
            && !calls(plan).any(|row| {
                let id = plan.str(row.package);
                row.send
                    && local::app_owned(id)
                    && self
                        .providers
                        .iter()
                        .any(|p| p.package == id && p.library.is_none())
            })
        {
            return Err("For share_target.claim, send the save to an app-owned Swift provider or remove claim.".into());
        }
        Ok(())
    }

    pub fn selected(&self) -> bool {
        !self.providers.is_empty() || !self.legacy.is_empty()
    }

    pub(in crate::build) fn provider_archives(&self, out: &Path) -> Vec<PathBuf> {
        self.providers
            .iter()
            .map(|p| swift_archive(out, &p.module))
            .collect()
    }

    pub fn attach(
        &self,
        ctx: &Build<'_>,
        sources: &mut Vec<PathBuf>,
    ) -> Result<Vec<String>, String> {
        self.attach_swift(ctx, sources, None, false)
    }

    pub(in crate::build) fn simulator_jobs(
        &self,
        out: &Path,
        id: &str,
    ) -> crate::Result<Option<SimulatorJobs>> {
        #[cfg(unix)]
        if let (Some(cache), Some(root)) = (out.parent(), &self.legacy_root) {
            if self.providers.is_empty()
                && !root.join("SDK").exists()
                && !root.join("Frameworks").exists()
            {
                // A default argument in one file can capture another file's
                // location. Keep the whole provider on real paths in that case.
                for source in &self.legacy {
                    let text = fs::read_to_string(source)?;
                    return_if!(captures_source_location(&text) => Ok(None));
                }
                return Ok(Some(SimulatorJobs::share(cache, id, root, out)?));
            }
        }
        Ok(None)
    }

    pub fn attach_development(
        &self,
        ctx: &Build<'_>,
        sources: &mut Vec<PathBuf>,
    ) -> Result<Vec<String>, String> {
        crate::stage("compiling the app's Swift modules", || {
            return_if!(!self.can_reuse_host() => self.attach(ctx, sources));
            let help = crate::run("xcrun", &strings(&["swiftc", "-help-hidden"]))?;
            self.attach_swift(ctx, sources, Some(&help), false)
        })
    }

    /// The names of the resource bundles in the providers' folders.
    pub(in crate::build) fn bundle_names(&self) -> BTreeSet<&OsStr> {
        self.graph.bundle_names().collect()
    }

    pub(in crate::build) fn copy_bundles(&self, app: &Path) -> Result<(), String> {
        self.graph.copy_bundles(app)
    }

    pub(in crate::build) fn write_receipt(&self, ctx: &Build<'_>) -> Result<(), String> {
        if let Some(bytes) = &self.receipt {
            fs::write(ctx.resources.join("ExactModules.json"), bytes).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    // A provider can import an earlier provider from the same output
    // directory. Preserve that order if a source names a sibling.
    fn independent_providers(&self) -> bool {
        self.shares_compiler_work()
            && self.providers.len() > 1
            && self.providers.iter().all(|p| {
                p.sources.iter().all(|path| {
                    fs::read_to_string(path).is_ok_and(|source| {
                        self.providers.iter().all(|other| {
                            p.module == other.module || !source.contains(&other.module)
                        })
                    })
                })
            })
    }

    pub(in crate::build) fn local_swift(&self) -> impl Iterator<Item = (&str, &[PathBuf])> {
        self.providers
            .iter()
            .filter(|p| local::app_owned(&p.package) && p.library.is_none())
            .map(|p| (p.module.as_str(), p.sources.as_slice()))
    }

    fn compile_providers(
        &self,
        ctx: &Build<'_>,
        mode: Composition<'_>,
        flags: &[String],
        registry: &mut String,
    ) -> Result<(Vec<String>, Vec<String>), String> {
        if self.reads_hinge() {
            let (major, minor) =
                crate::build::paths::sdk_version(ctx.sdk).map_err(|e| e.to_string())?;
            reject_if!((major, minor) < (27, 1) => format!(
                "hingeChanges from {} needs the iOS 27.1 SDK or later. The selected Xcode has the iOS {major}.{minor} SDK. Select Xcode 27.1 or later.",
                local::sensors::PACKAGE_ID
            ));
        }
        let mut graph = self.graph.clone();
        let readable = |error| swift_errors(error, &self.lock);
        let mut args = Vec::new();
        if let Some(root) = &self.legacy_root {
            graph.select(root)?;
            graph.frameworks(root, ctx.sdk_name)?;
        }
        if self.providers.is_empty() && !matches!(mode, Composition::Installed(_)) {
            let (search, _) = graph.build(ctx, &self.lock, &mut args).map_err(readable)?;
            args.extend_from_slice(&search);
            graph.link(ctx.resources, ctx.triple, &mut args)?;
            graph.shade(ctx.resources, ctx.sdk_name, ctx.triple)?;
            return Ok((args, search));
        }
        let mut search = Vec::new();
        let separate = mode.separate();
        let product = if let Composition::Installed(sdk) = mode {
            search.extend(["-I".into(), sdk.display().to_string()]);
            Product::InstalledProvider
        } else {
            Product::Archive
        };
        if separate {
            registry.push_str("import ExactAppModules\n");
        } else {
            registry.push_str("@_exported import ExactAppModules\n");
        }
        for provider in &self.providers {
            // The C interface of the package's Rust, which the app's engine archive links.
            if let Some(headers) = provider.headers() {
                search.extend(["-I".into(), headers.display().to_string()]);
            }
            graph.frameworks(&provider.directory, ctx.sdk_name)?;
        }
        let mut libs = vec![];
        #[cfg(target_os = "macos")]
        let deps = &self.dependency_build(ctx);
        #[cfg(not(target_os = "macos"))]
        let deps = ctx;
        let (paths, plugins) = graph.build(deps, &self.lock, &mut libs).map_err(readable)?;
        search.extend(paths);
        for provider in &self.providers {
            if let Some(library) = &provider.library {
                let built = library.build(&provider.module, deps)?;
                search.extend(["-I".into(), built.interface.display().to_string()]);
                libs.extend(built.link);
            }
        }
        let mut frameworks = vec![];
        graph.link(ctx.resources, ctx.triple, &mut frameworks)?;
        graph.shade(ctx.resources, ctx.sdk_name, ctx.triple)?;
        if !separate {
            args.extend_from_slice(&search);
        }
        search.extend(
            frameworks
                .chunks_exact(2)
                .filter(|x| x[0] == "-F")
                .flatten()
                .cloned(),
        );
        // The test target can expand the provider's macros. App links never need the tools.
        if matches!(mode, Composition::Tests) {
            args.extend_from_slice(&plugins);
        }
        let plugin_inputs = if flags.iter().any(|arg| arg == "-cache-compile-job") {
            super::reuse::plugin_inputs(&plugins)?
        } else {
            String::new()
        };
        let imports = search.len();
        search.extend(plugins);
        let inputs = self.provider_inputs(ctx, mode, &search, &plugin_inputs)?;
        let compile = |(provider, files): &(&Provider, Vec<PathBuf>)| {
            let mut options = provider.compiler_flags(ctx, flags)?;
            if provider.module == "ExactMedia" {
                if self.preview_report {
                    options.extend(strings(&["-D", "EXACT_PREVIEW_REPORT"]));
                }
                if self.preview_rate {
                    options.extend(strings(&["-D", "EXACT_PREVIEW_RATE"]));
                }
            }
            ctx.compile(&provider.module, files, &search, product, &options)
                .map_err(|error| readable(at_class(error, provider)))
        };
        let parallel = matches!(mode, Composition::Development(_))
            && ctx.sdk_name == "macosx"
            && self.independent_providers();
        let batch = if parallel { 6 } else { 1 };
        for group in inputs.chunks(batch) {
            let outputs = std::thread::scope(|scope| {
                let jobs: Vec<_> = group.iter().map(|p| scope.spawn(|| compile(p))).collect();
                jobs.into_iter()
                    .map(|job| job.join().map_err(|_| "Swift provider build panicked")?)
                    .collect::<Result<Vec<_>, String>>()
            })?;
            for ((provider, _), output) in group.iter().zip(outputs) {
                let name = &provider.module;
                #[cfg(target_os = "macos")]
                self.snapshot_provider(ctx, mode, name)?;
                if separate {
                    registry.push_str("internal ");
                }
                writeln!(registry, "import {name}").unwrap();
                args.push(if matches!(product, Product::InstalledProvider) {
                    output.display().to_string()
                } else {
                    format!("-l{name}")
                });
            }
        }
        if self.safari_services {
            args.extend(strings(&["-framework", "SafariServices"]));
        }
        args.extend(libs);
        args.extend(frameworks);
        search.truncate(imports);
        Ok((args, search))
    }

    fn emit_registration(&self, registry: &mut String, mode: Composition<'_>) {
        let installed = matches!(mode, Composition::Installed(_));
        if installed || self.installed_abi || self.preview_database.is_some() {
            let prepare = if self.preview_database.is_some() {
                "preparePreviewDatabase(owner, context, type)"
            } else {
                ""
            };
            writeln!(registry, "@MainActor public func prepareRegisteredPreview(_ owner: AnyObject, _ context: ExactModuleContext, _ type: ExactModule.Type) {{ {prepare} }}").unwrap();
        }
        let separate = mode.separate();
        if self.calls || installed {
            super::calls::registry(
                &self.operations,
                &self.commands,
                &self.start,
                separate,
                self.script_streams,
                registry,
            );
        }
        if self.views || installed {
            registry.push_str("@MainActor ");
            if separate {
                registry.push_str("@inline(never) public ");
            }
            registry.push_str("func exactAppModule(_ tag: String) -> (ExactModule.Type, String)? {\n  switch tag {\n");
            registry.push_str(&self.bindings);
            if self.legacy.is_empty() {
                registry.push_str("  default: return nil\n");
            } else {
                registry.push_str("  default: return (exactModule, tag)\n");
            }
            registry.push_str("  }\n}\n");
        }
        if installed || self.installed_abi || self.launches() {
            let visibility = if separate {
                "@inline(never) public "
            } else {
                ""
            };
            writeln!(
                registry,
                "@MainActor {visibility}func launchRegisteredModules(_ resolve: @MainActor (ExactModule.Type) -> ExactModule?) {{\n{}}}",
                self.launch
            )
            .unwrap();
            if !separate {
                if self.call_launch.is_empty() {
                    registry.push_str(LAUNCH_HOST);
                } else {
                    writeln!(registry, "@MainActor func launchAppModules(_ host: AppModuleHost) {{\n  let resolve = host.module\n  launchRegisteredModules(resolve)\n{}}}", self.call_launch).unwrap();
                }
            }
        }
        if self.push_registration() {
            let visibility = if separate { "public " } else { "" };
            writeln!(registry, "import Foundation\n@MainActor {visibility}func deliverPushRegistration(_ resolve: (ExactModule.Type) -> ExactModule?, _ result: Result<Data, Error>, _ environment: String) {{").unwrap();
            if self.push_notifications() {
                registry.push_str("  if let module = resolve(ExactNotificationsProvider()) { exactAnswerPush(module, result, environment) }\n");
            }
            registry.push_str(&self.push_handlers);
            registry.push_str("}\n");
        }
        if let Some(module) = &self.spotlight {
            writeln!(registry, "@MainActor func appSpotlightRoute(_ id: String) -> String {{ {module}SpotlightRoute(id) }}").unwrap();
        }
        if self.has_hatches() {
            registry.push_str(
                "@MainActor func exactAppHatch(_ name: String) -> ExactModule.Type? {\n  switch name {\n",
            );
            for word in &self.hatches {
                writeln!(registry, "  case {word:?}: return exactModule").unwrap();
            }
            registry.push_str("  default: return nil\n  }\n}\n");
        }
    }

    /// Only the parts of the module host that a selected provider uses.
    fn add_host_sources(&self, sdk: &str, sources: &mut Vec<PathBuf>) {
        let host = root().join("apple/native-views");
        sources.push(host.join("NativeProviders.swift"));
        if self.notification_shows {
            sources
                .push(root().join("modules/packages/notifications/swift/NotificationShows.swift"));
        }
        if self.spotlight.is_some() {
            let folder = root().join("apple/spotlight");
            sources.push(folder.join("Spotlight.swift"));
            sources.push(folder.join(if sdk == "macosx" {
                "MacSpotlight.swift"
            } else {
                "SceneSpotlight.swift"
            }));
        }
        if self.calls {
            sources.push(host.join("NativeCalls.swift"));
        }
        if sdk != "macosx" && (self.installed_abi || self.launches()) {
            sources.push(host.join("ModuleLaunch.swift"));
        }
        if self.views {
            sources.push(host.join("NativeMount.swift"));
            if self.slots {
                sources.push(host.join("NativeSlots.swift"));
            }
        }
        if !self.legacy.is_empty() && sdk != "macosx" {
            sources.push(host.join("ExactHatchProvider.swift"));
        }
    }

    /// Pass the active driver's help to select separate development targets.
    pub fn attach_swift(
        &self,
        ctx: &Build<'_>,
        sources: &mut Vec<PathBuf>,
        development_help: Option<&str>,
        mac_release: bool,
    ) -> Result<Vec<String>, String> {
        let mode = development_help
            .filter(|_| self.can_reuse_host())
            .map_or(Composition::Embedded, Composition::Development);
        self.build_swift(ctx, sources, mode, mac_release)
    }

    pub fn attach_tests(&self, ctx: &Build<'_>) -> Result<Vec<String>, String> {
        self.build_swift(ctx, &mut Vec::new(), Composition::Tests, false)
    }

    fn build_swift(
        &self,
        ctx: &Build<'_>,
        sources: &mut Vec<PathBuf>,
        mode: Composition<'_>,
        mac_release: bool,
    ) -> Result<Vec<String>, String> {
        let separate = mode.separate();
        let mut registry = String::new();
        if let Some(swift) =
            self.route_source(ctx.sdk_name == "macosx", separate.then_some(&mut registry))
        {
            let path = ctx.out.join("ProtocolRoutes.swift");
            fs::write(&path, swift).map_err(|e| e.to_string())?;
            sources.push(path);
        }
        if self.notification_clicks && ctx.sdk_name == "macosx" {
            sources
                .push(root().join("modules/packages/notifications/swift/NotificationClicks.swift"));
        }
        if self.reminder_paths && ctx.sdk_name == "macosx" {
            sources.push(root().join("modules/packages/notifications/swift/MacReminderTap.swift"));
        }
        return_if!(!self.selected() => self.write_receipt(ctx).map(|()| Vec::new()));
        let sdk = root().join("modules/apple-runtime");
        let mut args = Vec::new();
        // Embedded release SDK modules link statically into one executable; app-owned
        // provider archives keep reflection metadata so Mirror sees their stored fields.
        let (mut flags, sdk_product, mut sdk_flags) = match mode {
            Composition::Development(help) => {
                let flags = development_flags(ctx.sdk_name, ctx.cache, help);
                (flags.clone(), Product::PublicAPI, flags)
            }
            Composition::Tests => {
                let flags = development_flags(ctx.sdk_name, ctx.cache, "");
                (flags.clone(), Product::Archive, flags)
            }
            _ => (
                strings(&["-Osize", "-Xfrontend", "-mergeable-traps"]),
                Product::Archive,
                strings(&[
                    "-Osize",
                    "-Xfrontend",
                    "-disable-reflection-metadata",
                    "-Xfrontend",
                    "-mergeable-traps",
                ]),
            ),
        };
        if self.providers.is_empty() {
            sources.push(sdk.join("ExactAppModules.swift"));
        } else {
            if !ctx.has_exact_modules {
                ctx.compile(
                    "ExactModules",
                    &swift_link::module_runtime(ctx.triple),
                    &[],
                    sdk_product,
                    &sdk_flags,
                )?;
            }
            let mut runtime = vec![
                sdk.join("ExactAppModules.swift"),
                sdk.join("ExactSDK.swift"),
                sdk.join("UnsafeInteger.swift"),
            ];
            // The published SDK must support later grants, independent of the
            // example app. Each service checks the current call and manifest.
            if self.has_module("ExactVision") {
                runtime.push(sdk.join("ExactImageFiles.swift"));
                if self
                    .operations
                    .iter()
                    .any(|op| op.module == "ExactMedia" && op.name == local::media::PHOTO)
                {
                    runtime.push(sdk.join("ExactCameraShots.swift"));
                    flags.extend(strings(&["-D", "EXACT_CAMERA_SHOTS"]));
                }
            }
            if self.slots {
                runtime.push(sdk.join("ExactSlotted.swift"));
            }
            if self.needs_capture_permission() {
                runtime.push(sdk.join("ExactCapturePermission.swift"));
                #[cfg(test)]
                runtime.extend(self.capture_access.iter().cloned());
            }
            if self.share_claim {
                runtime.push(sdk.join("ExactShare.swift"));
            }
            if self.temporary_files {
                runtime.push(sdk.join("ExactTemporaryFiles.swift"));
            }
            if self.picked_files || self.launch_file {
                runtime.push(sdk.join("ExactFileSnapshot.swift"));
            }
            if self.picked_files {
                runtime.push(sdk.join("ExactPickedFiles.swift"));
                runtime.push(root().join("apple/image-pipeline/ExactAppFiles.swift"));
            }
            let mac = ctx.sdk_name == "macosx";
            if self.reads_hinge() || self.installed_abi && !mac {
                runtime.push(sdk.join("ExactHinge.swift"));
            }
            if !mac && (self.local_auth() || self.installed_abi) {
                runtime.push(sdk.join("ExactSecrets.swift"));
            }
            if self.playback_level {
                runtime.push(sdk.join("ExactPlayback.swift"));
            }
            if self.launch_file {
                runtime.push(sdk.join("ExactLaunchFile.swift"));
            }
            if self.documents {
                runtime.push(sdk.join("ExactDocuments.swift"));
            }
            if self.installed_abi || !self.callbacks.is_empty() {
                runtime.push(sdk.join("ExactAuthentication.swift"));
            }
            if mac && !mac_release {
                sdk_flags.extend(strings(&["-D", "EXACT_MAC_DEVELOPMENT"]));
            } else if self.installed_abi && ctx.sdk_name == "iphonesimulator" {
                sdk_flags.extend(strings(&["-D", "EXACT_SIMULATOR_DEVELOPMENT"]));
            }
            ctx.compile("ExactAppModules", &runtime, &[], sdk_product, &sdk_flags)?;
            args.extend(strings(&["-L", &ctx.out.display().to_string()]));
            if separate {
                args.push("-lExactRegistration".into());
            }
        }
        if mac_release
            || (ctx.sdk_name == "iphoneos" && std::env::var_os("EXACT_DEVICE_DSYM").is_some())
        {
            flags.push("-gline-tables-only".into());
        }
        let (links, search) = self.compile_providers(ctx, mode, &flags, &mut registry)?;
        args.extend(links);
        if !self.providers.is_empty() {
            args.push("-lExactAppModules".into());
            if !ctx.has_exact_modules {
                args.push("-lExactModules".into());
            }
        }
        if matches!(mode, Composition::Tests) {
            return Ok(args);
        }
        self.add_host_sources(ctx.sdk_name, sources);
        sources.extend(self.legacy.iter().cloned());
        self.emit_registration(&mut registry, mode);
        if separate {
            ctx.compile_registration(registry, &search, Product::PublicAPI, &flags)?;
            registry =
                "@_exported import ExactAppModules\n@_exported import ExactRegistration\n".into();
            if self.calls {
                registry.push_str(&super::calls::host(self.script_streams));
            }
            if self.installed_abi {
                registry.push_str(LAUNCH_HOST);
            }
        }
        if self.script_streams {
            sources.push(root().join("apple/native-views/ScriptStreams.swift"));
        }
        if self.preview_database.is_some()
            || self.installed_abi && ctx.sdk_name == "iphonesimulator"
        {
            registry.push_str("@MainActor func prepareProviderPreview(_ host: AppModuleHost, _ context: ExactModuleContext, _ type: ExactModule.Type) { prepareRegisteredPreview(host, context, type) }\n");
        }
        if self.has_module("ExactLoginItem") {
            registry.push_str(
                r#"
import AppKit
import ExactLoginItem
@MainActor func waitsForLoginItem(_: ExactMacAppDelegate) -> Bool { true }
@MainActor func captureLoginItemLaunch(_: ExactMacAppDelegate) {
  recordLoginItemLaunch(NSApp, NSAppleEventManager.shared().currentAppleEvent)
}
"#,
            );
        }
        let path = ctx.out.join("AppModules.swift");
        fs::write(&path, registry).map_err(|e| e.to_string())?;
        sources.push(path);
        self.write_receipt(ctx)?;
        Ok(args)
    }
}

#[cfg(test)]
#[path = "local_tests.rs"]
mod tests;

#[cfg(all(test, target_os = "macos"))]
#[path = "registration_tests.rs"]
mod registration_tests;

const LAUNCH_HOST: &str = "@MainActor func launchAppModules(_ host: AppModuleHost) { launchRegisteredModules(host.module) }\n";
