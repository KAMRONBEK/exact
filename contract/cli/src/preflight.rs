//! Package requirements evaluated over the compiler's admitted imports.

use crate::{CompileError, Manifest, MODULE_TARGETS};
use contract_syntax::Span;
use exact_diag::{ids, Diagnostic, Range};
use exact_module_schema::{local, GrantSpec};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const MODULE_REQUIREMENT: &str = "contract-module-requirement-unsupported";

impl CompileError {
    /// A local requirement belongs to the module source, whose compiled declaration
    /// contains JSON instead of the text the author wrote.
    pub fn module_finding(&self) -> Option<Diagnostic> {
        if self.id != MODULE_REQUIREMENT {
            return None;
        }
        let code = format!("[{}]", self.id);
        let mut finding =
            Diagnostic::new(ids::CHECK_FINDING, format!("{code} {}", self.message)).actual(code);
        let path = self.file.as_deref()?;
        let root = path.ancestors().nth(3)?;
        let file = path
            .strip_prefix(root)
            .ok()?
            .to_string_lossy()
            .replace('\\', "/");
        // The folder of the module can be a link, which its reader has checked.
        let (module, name) = (path.parent()?.canonicalize(), path.file_name()?);
        let text = module.and_then(|dir| crate::resolve::read_under(&dir, &dir.join(name)));
        if let Ok(text) = text {
            if let Some((start, end)) = crate::edits::span_byte_range(&text, self.span) {
                finding.range = Some(Range::in_text(file, &text, start, end));
            }
        }
        Some(finding)
    }
}

/// Recover source findings for packagers that otherwise report only a string.
pub fn module_findings(app: &Path, host: &str) -> Option<Vec<Diagnostic>> {
    if !local::refuses_local_push(host) || !app.join("modules").is_dir() {
        return None;
    }
    let errors = preflight(app, Some(host)).err()?;
    let findings: Vec<_> = errors
        .into_iter()
        .filter_map(|error| error.compile_error().module_finding())
        .collect();
    (!findings.is_empty()).then_some(findings)
}

/// A refusal from the offline package preflight.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PreflightDiagnostic {
    /// Stable diagnostic code.
    pub code: String,
    /// Source file or manifest holding the refusal.
    pub file: PathBuf,
    /// JSON Pointer into the named manifest or declaration, empty for source diagnostics.
    pub pointer: String,
    /// The change that can resolve the refusal.
    pub remedy: String,
    /// The missing or refused member when the pointer does not identify it.
    pub name: Option<String>,
    // Keep the manifest pointer for preflight and the authored call for the compiler.
    call: Option<Box<(PathBuf, Span)>>,
    /// Where `file` holds a refusal that the source loader located.
    span: Option<Span>,
}

impl PreflightDiagnostic {
    pub(crate) fn unsupported_slot(
        file: &Path,
        span: Span,
        tag: &str,
        package: &str,
        target: &str,
    ) -> Self {
        Self {
            code: "contract-module-target-unsupported".into(),
            file: file.into(),
            pointer: String::new(),
            name: Some(package.into()),
            remedy: format!("`{target}` cannot place children in the `slot` of `{tag}`. Use a column around the view and its children on this target or build for Android, iOS or macOS."),
            call: Some(Box::new((file.into(), span))),
            span: None,
        }
    }

    /// The refusal at `span` in `file` of an import of `package`.
    #[cfg(feature = "ts-imports")]
    pub(crate) fn unsupported_import(
        file: &Path,
        span: Span,
        package: String,
        remedy: String,
    ) -> Self {
        let file = file.canonicalize().unwrap_or_else(|_| file.into());
        Self {
            code: "contract-module-target-unsupported".into(),
            file: file.clone(),
            pointer: String::new(),
            name: Some(package),
            remedy,
            call: Some(Box::new((file, span))),
            span: None,
        }
    }

    /// A refusal in authored source has a span in place of a manifest pointer.
    pub fn source_span(&self) -> Option<Span> {
        self.call_span().or(self.span)
    }

    pub(crate) fn call_span(&self) -> Option<Span> {
        let (_, span) = self.call.as_deref()?;
        self.pointer.is_empty().then_some(*span)
    }

    /// Render this refusal with the build CLI's diagnostic fields.
    pub fn to_json(&self) -> Value {
        let mut row = json!({"code": self.code, "id": self.code, "file": self.file,
            "pointer": self.pointer, "remedy": self.remedy, "message": self.remedy, "severity": "error"});
        if let Some(name) = &self.name {
            row["name"] = json!(name);
        }
        if let Some(span) = self.source_span() {
            row["line"] = span.line.into();
            row["col"] = span.col.into();
            row["end_col"] = span.end_col.into();
        }
        row
    }

    pub(crate) fn compile_error(self) -> CompileError {
        if let Some(call) = self.call {
            let (file, span) = *call;
            let mut error = crate::sources::name_error(&self.code, self.remedy, span);
            error.file = Some(file.into_boxed_path());
            return error;
        }
        CompileError {
            pass: "app",
            id: self.code,
            message: if self.pointer.is_empty() {
                self.remedy
            } else {
                format!("{}: {}", self.pointer, self.remedy)
            },
            file: Some(self.file.into_boxed_path()),
            span: self.span.unwrap_or_default(),
            related: Box::new([]),
        }
    }
}

/// Check the app's Contract package imports and manifest without compiling.
pub fn preflight(app: &Path, target: Option<&str>) -> Result<(), Vec<PreflightDiagnostic>> {
    crate::sources::preflight_entries(app, target)
}

pub(crate) fn source_diagnostic(error: CompileError, path: &Path) -> PreflightDiagnostic {
    let span = (error.file.is_some() && error.span.line > 0).then_some(error.span);
    let file = error.file.map_or_else(|| path.into(), PathBuf::from);
    PreflightDiagnostic {
        span,
        code: error.id,
        file: file.canonicalize().unwrap_or(file),
        pointer: String::new(),
        remedy: error.message,
        name: None,
        call: None,
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ModuleRequirements {
    #[serde(default)]
    push_requirement_line: Option<u32>,
    pub(crate) operations: Vec<ModuleOperation>,
    #[serde(default)]
    config: LegacyConfig,
    slices: BTreeMap<String, Requirements>,
    target_refusals: BTreeMap<String, String>,
    #[serde(default)]
    target_requirements: BTreeMap<String, Requirements>,
}

#[derive(Clone, Deserialize)]
pub(crate) struct ModuleOperation {
    #[serde(flatten)]
    operation: Operation,
    slice: String,
}

#[derive(Clone, Deserialize)]
pub(crate) struct Operation {
    #[serde(alias = "event")]
    pub(crate) name: String,
    #[serde(default)]
    grants: Vec<GrantSpec>,
    #[serde(skip)]
    alternatives: Vec<String>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Requirements {
    #[serde(default)]
    grants: Vec<GrantSpec>,
    #[serde(default)]
    required_config_keys: Vec<String>,
    #[serde(default)]
    usage_descriptions: Vec<String>,
    #[serde(default)]
    android_permissions: Vec<String>,
    #[serde(default)]
    target_refusals: BTreeMap<String, String>,
}

#[derive(Clone)]
pub(crate) enum PackageRequirements {
    Module(ModuleRequirements),
    Interface(InterfaceRequirements),
}

#[derive(Clone, Deserialize)]
pub(crate) struct InterfaceRequirements {
    #[serde(default)]
    config: LegacyConfig,
    #[serde(default)]
    operations: Vec<Operation>,
}

type LegacyConfig = BTreeMap<String, BTreeMap<String, LegacySetting>>;

#[derive(Clone, Deserialize)]
pub(crate) struct LegacySetting {
    #[serde(default)]
    required: Value,
    #[serde(default)]
    missing: Option<String>,
    #[serde(rename = "type")]
    kind: String,
}

impl LegacySetting {
    fn accepts(&self, value: &Value) -> bool {
        match self.kind.as_str() {
            "string" => value.is_string(),
            "number" => value.is_number(),
            "bool" | "boolean" => value.is_boolean(),
            "integer" => value.as_i64().is_some() || value.as_u64().is_some(),
            "object" => value.is_object(),
            "array" => value.is_array(),
            "env" => {
                value.as_object().is_some_and(|v| v.len() == 1) && nonempty(&value["env"]).is_some()
            }
            _ => false,
        }
    }
}

impl PackageRequirements {
    /// The watch shares the app's grants. Only the watch build checks the
    /// Swift provider. A watch call needs no provider on any phone or desktop host.
    pub(crate) fn for_watch(&mut self) {
        if let Self::Module(module) = self {
            module.target_refusals.clear();
        }
    }

    pub(crate) fn interface(declaration: &Value) -> Result<Self, String> {
        let mut requirements = InterfaceRequirements::deserialize(declaration)
            .map_err(|error| format!("repair the interface requirements: {error}"))?;
        for entry in declaration["names"].as_array().into_iter().flatten() {
            let Some(name) = ["source", "send", "event"]
                .into_iter()
                .find_map(|kind| entry[kind].as_str())
            else {
                continue;
            };
            // An entry without its own `grants` has the interface's; an
            // explicit empty list opts out.
            let grants = entry.get("grants").unwrap_or(&declaration["grants"]);
            // Only an unqualified wildcard applies to every call.
            let unconditional = if grants.is_object() {
                &grants["*"]
            } else {
                grants
            };
            let alternatives: Vec<_> = unconditional
                .as_str()
                .into_iter()
                .chain(unconditional.as_object().and_then(|object| {
                    if ["matches", "when", "omitted", "refuse"]
                        .iter()
                        .any(|key| object.contains_key(*key))
                    {
                        return None;
                    }
                    object.get("line").and_then(Value::as_str)
                }))
                .chain(
                    unconditional
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str),
                )
                .map(str::to_owned)
                .collect();
            if !alternatives.is_empty() {
                requirements.operations.push(Operation {
                    name: name.into(),
                    grants: Vec::new(),
                    alternatives,
                });
            }
        }
        Ok(Self::Interface(requirements))
    }

    /// A selected provider's requirements for the operations its interface
    /// reaches. Its settings are the interface's, which the packager passes.
    pub(crate) fn provider(declaration: &Value) -> Result<Self, String> {
        let mut requirements = Self::interface(declaration)?;
        if let Self::Interface(interface) = &mut requirements {
            interface.config.clear();
        }
        Ok(requirements)
    }

    pub(crate) fn operations(&self) -> impl Iterator<Item = &Operation> {
        let (module, interface) = match self {
            Self::Module(module) => (module.operations.as_slice(), &[][..]),
            Self::Interface(interface) => (&[][..], interface.operations.as_slice()),
        };
        module.iter().map(|row| &row.operation).chain(interface)
    }

    /// The reason of a package that the web does not have, and the hosts that have it.
    #[cfg(feature = "ts-imports")]
    pub(crate) fn lacks_web(&self) -> Option<(&str, Vec<&'static str>)> {
        let Self::Module(module) = self else {
            return None;
        };
        let why = module.target_refusals.get("web")?;
        let has = |host: &&&str| !module.target_refusals.contains_key(**host);
        Some((why, MODULE_TARGETS.iter().filter(has).copied().collect()))
    }

    /// Whether the package's declaration refuses the slice on the target.
    pub(crate) fn refuses(&self, slice: &str, target: &str) -> bool {
        let Self::Module(module) = self else {
            return false;
        };
        let slice = module.slices.get(slice);
        module.target_refusals.contains_key(target)
            || slice.is_some_and(|slice| slice.target_refusals.contains_key(target))
    }

    fn config(&self) -> &LegacyConfig {
        match self {
            Self::Module(module) => &module.config,
            Self::Interface(interface) => &interface.config,
        }
    }
}

pub(crate) fn admits_source(package: &str, group: &str, name: &str) -> bool {
    package.starts_with("local/")
        || group == "views"
            && (package == local::MAPS
                || local::standard_view(package).is_some_and(|v| v.name == name))
        || (package, group, name) == (local::shader::PACKAGE_ID, "views", local::shader::SURFACE)
        || group == "streams"
            && matches!(
                (package, name),
                (local::clipboard::PACKAGE_ID, local::clipboard::CHANGES)
                    | (
                        local::device::PACKAGE_ID,
                        local::device::CHANGES | local::device::EXIT_REASONS
                    )
                    | (local::bluetooth::PACKAGE_ID, _)
                    | (local::sensors::PACKAGE_ID, local::sensors::HINGE)
                    | (local::login_item::PACKAGE_ID, "loginItem")
                    | (
                        local::language_model::PACKAGE_ID,
                        local::language_model::STREAM
                    )
                    | (
                        local::local_network::PACKAGE_ID,
                        local::local_network::NEARBY
                    )
                    | (
                        local::media::PACKAGE_ID,
                        local::media::LEVEL | local::media::PLAYBACK_LEVEL
                    )
                    | (local::calls::PACKAGE_ID, "callEvents")
                    | (
                        local::NOTIFICATIONS,
                        local::PUSH_EVENTS | local::NOTIFICATION_SHOW
                    )
            )
}

impl ModuleRequirements {
    pub(crate) fn read(value: &Value) -> Result<Self, String> {
        let refuse = |error| format!("repair the module-schema admission metadata: {error}");
        let mut metadata = Self::deserialize(value).map_err(refuse)?;
        let package = value["name"].as_str().unwrap_or_default();
        for event in value["events"].as_array().into_iter().flatten() {
            metadata
                .operations
                .push(ModuleOperation::deserialize(event).map_err(refuse)?);
        }
        for field in ["streams", "publishedValues", "views"] {
            for (name, row) in value[field].as_object().into_iter().flatten() {
                if admits_source(package, field, name) {
                    metadata
                        .operations
                        .push(ModuleOperation::deserialize(row).map_err(refuse)?);
                }
            }
        }
        Ok(metadata)
    }
}

pub(crate) fn declaration_issues(
    path: &Path,
    declaration: &Value,
    shape_error: Option<&String>,
) -> Vec<PreflightDiagnostic> {
    let mut diagnostics = Vec::new();
    let mut issues = Issues::new(path, &mut diagnostics);
    if let Some(message) = shape_error {
        issues.add("contract-use-declaration", "/shapes", message.clone());
    }
    for (index, operation) in declaration["operations"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let slice = &operation["slice"];
        if !slice
            .as_str()
            .is_some_and(|slice| declaration["slices"].get(slice).is_some())
        {
            issues.add(
                "contract-use-declaration",
                format!("/operations/{index}/slice"),
                format!(
                    "Name a declared slice for operation {} instead of {slice}.",
                    operation["name"]
                ),
            );
        }
    }
    diagnostics
}

/// A roster entry keeps its authored position even though both spellings
/// mean a package name with per-target settings.
struct PackageEntry<'a> {
    pointer: String,
    settings: Option<&'a Value>,
}

fn roster(packages: &Value) -> BTreeMap<&str, PackageEntry<'_>> {
    if let Some(names) = packages.as_array() {
        return names
            .iter()
            .enumerate()
            .filter_map(|(index, name)| {
                Some((
                    name.as_str()?,
                    PackageEntry {
                        pointer: format!("/packages/{index}"),
                        settings: None,
                    },
                ))
            })
            .collect();
    }
    packages
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, settings)| {
            (
                name.as_str(),
                PackageEntry {
                    pointer: format!("/packages/{}", segment(name)),
                    settings: Some(settings),
                },
            )
        })
        .collect()
}

pub(crate) fn lists_package(manifest: &Manifest, name: &str) -> bool {
    roster(&manifest.json["packages"]).contains_key(name)
}

/// The targets whose requirements apply: the selected one, else the declared
/// hosts. None means every platform that carries one.
pub(crate) fn selected_targets<'a>(manifest: &Value, target: Option<&'a str>) -> Vec<&'a str> {
    let hosts = manifest["host"].as_object();
    target.map_or_else(
        || {
            MODULE_TARGETS
                .iter()
                .copied()
                .filter(|target| hosts.is_some_and(|host| host.contains_key(*target)))
                .collect()
        },
        |target| vec![target],
    )
}

/// Says that the `host` in the `app.json` that `entry` compiles with names platforms and leaves
/// out `target`.
pub fn undeclared_host(entry: &Path, target: &str) -> Option<String> {
    let (manifest, ..) = Manifest::inspect(&crate::app_root(entry).ok()?);
    let named = selected_targets(&manifest.json, None);
    (!named.is_empty() && !named.contains(&target)).then(|| {
        format!(
            "`host` in app.json names {}, not {target}. If the app ships there, add \"{target}\": {{}} to `host`",
            named.join(", ")
        )
    })
}

#[derive(Clone)]
pub(crate) struct PackageUse<'a> {
    pub(crate) name: &'a str,
    pub(crate) metadata: Option<&'a PackageRequirements>,
    pub(crate) operations: BTreeMap<&'a str, Option<(&'a Path, Span)>>,
}

/// The listed packages outside `used`. A `local/` package can be listed without a use.
pub(crate) fn unused_packages(manifest: &Manifest, used: &BTreeSet<&str>) -> BTreeSet<String> {
    let packages = roster(&manifest.json["packages"]).into_keys();
    packages
        .filter(|name| !name.starts_with("local/") && !used.contains(name))
        .map(str::to_owned)
        .collect()
}

pub(crate) fn check_packages<'a>(
    app: &Path,
    issues: &mut Issues<'_>,
    manifest: &Manifest,
    target: Option<&str>,
    used: &[PackageUse<'a>],
    saved: &[PackageUse<'a>],
    unused: &BTreeSet<String>,
) {
    let json = &manifest.json;
    let packages = roster(&json["packages"]);
    let targets = selected_targets(json, target);
    let names: BTreeSet<_> = used
        .iter()
        .chain(saved)
        .map(|package| package.name)
        .collect();
    for (name, entry) in &packages {
        if name.starts_with("local/") {
            if let Err(why) = exact_module_schema::local::slug(name) {
                issues.named("contract-use-local", &entry.pointer, name, why);
            }
        } else if unused.contains(*name) {
            issues.named(
                "manifest-package-unused",
                &entry.pointer,
                name,
                format!("Remove `{name}` or add a Contract use of it."),
            );
        }
    }
    for name in &names {
        if !packages.contains_key(name) {
            let at = match json.get("packages") {
                Some(Value::Object(_)) => format!("/packages/{}", segment(name)),
                Some(Value::Array(_)) => "/packages/-".into(),
                _ => "/packages".into(),
            };
            issues.named(
                "manifest-package-unlisted",
                at,
                name,
                format!("Add `{name}` to packages."),
            );
        }
    }
    if let Some(config) = json["config"].as_object() {
        for name in config
            .keys()
            .filter(|name| !names.contains(name.as_str()) && !packages.contains_key(name.as_str()))
        {
            issues.unknown(
                name,
                names.iter().chain(packages.keys()).copied(),
                "/config",
            );
        }
    }
    let mut known_settings = BTreeMap::<_, BTreeMap<_, BTreeSet<_>>>::new();
    for package in used.iter().chain(saved) {
        let name = package.name;
        let entry = packages.get(name);
        let pointer = entry.map_or("/packages", |entry| entry.pointer.as_str());
        if let Some(metadata) = package.metadata {
            let known = known_settings.entry(name).or_default();
            for (target, fields) in metadata.config() {
                known
                    .entry(target.as_str())
                    .or_default()
                    .extend(fields.keys().map(String::as_str));
            }
            check_legacy_config(issues, metadata.config(), name, entry, &targets);
            for op in metadata
                .operations()
                .filter(|op| package.operations.contains_key(op.name.as_str()))
            {
                let refused_everywhere = match metadata {
                    PackageRequirements::Module(module) => {
                        module.operation_refused_on_all(name, &op.name, &targets)
                    }
                    PackageRequirements::Interface(_) => false,
                };
                if refused_everywhere {
                    continue;
                }
                let call = package.operations[op.name.as_str()];
                for grant in &op.grants {
                    check_grant(issues, name, (&op.name, call), json, grant);
                }
                if !op.alternatives.is_empty()
                    && !op.alternatives.iter().any(|name| has_grant(json, name))
                {
                    issues.grant(
                        "manifest-grant-missing",
                        call,
                        &op.alternatives[0],
                        format!(
                            "Add one of {} to grants in app.json.",
                            op.alternatives
                                .iter()
                                .map(|name| format!("`{name}`"))
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                    );
                }
            }
        }
        if let Some(PackageRequirements::Module(metadata)) = package.metadata {
            metadata.check(app, issues, package, pointer, json, &targets);
        }
    }
    for (name, known) in known_settings {
        let Some((entry, given)) = packages
            .get(name)
            .and_then(|entry| Some((entry, entry.settings?.as_object()?)))
        else {
            continue;
        };
        for (target, settings) in given {
            let at = format!("{}/{}", entry.pointer, segment(target));
            let fields = known.get(target.as_str());
            for key in settings
                .as_object()
                .into_iter()
                .flatten()
                .map(|(key, _)| key)
            {
                if !fields.is_some_and(|fields| fields.contains(key.as_str())) {
                    issues.unknown(
                        key,
                        fields.into_iter().flat_map(|fields| fields.iter().copied()),
                        &at,
                    );
                }
            }
        }
    }
}

fn check_legacy_config(
    issues: &mut Issues<'_>,
    config: &LegacyConfig,
    name: &str,
    entry: Option<&PackageEntry<'_>>,
    targets: &[&str],
) {
    if let Some((entry, given)) =
        entry.and_then(|entry| Some((entry, entry.settings?.as_object()?)))
    {
        for (target, settings) in given {
            let at = format!("{}/{}", entry.pointer, segment(target));
            let fields = config.get(target);
            for (key, value) in settings.as_object().into_iter().flatten() {
                let Some(field) = fields.and_then(|fields| fields.get(key)) else {
                    continue;
                };
                if !field.accepts(value) {
                    issues.named(
                        "manifest-value",
                        format!("{at}/{}", segment(key)),
                        key,
                        format!("Set `{key}` to a {}.", field.kind),
                    );
                }
            }
        }
    }
    for (target, fields) in config
        .iter()
        .filter(|(target, _)| targets.is_empty() || targets.contains(&target.as_str()))
    {
        for (key, field) in fields {
            if field.required != true || (field.kind == "env" && target != "web") {
                continue;
            }
            let missing = entry
                .and_then(|entry| entry.settings)
                .and_then(|settings| settings.get(target))
                .and_then(|settings| settings.get(key))
                .is_none_or(|value| value == "");
            if missing {
                let at = entry.filter(|entry| entry.settings.is_some()).map_or_else(
                    || "/packages".into(),
                    |entry| format!("{}/{}/{}", entry.pointer, segment(target), segment(key)),
                );
                issues.named(
                    field
                        .missing
                        .as_deref()
                        .unwrap_or("manifest-config-missing"),
                    at,
                    key,
                    format!(
                        r#"Set packages["{name}"]["{target}"]["{key}"] to {}."#,
                        if field.kind == "env" {
                            r#"{"env": "<VARIABLE>"}"#.to_owned()
                        } else {
                            format!("a {}", field.kind)
                        },
                    ),
                );
            }
        }
    }
}

impl ModuleRequirements {
    pub(crate) fn web_config_keys<'a>(
        &'a self,
        slices: &'a BTreeSet<&str>,
    ) -> impl Iterator<Item = &'a String> {
        self.rows(slices.iter().copied(), &["web"])
            .flat_map(|row| &row.required_config_keys)
    }

    fn rows<'a>(
        &'a self,
        slices: impl Iterator<Item = &'a str> + 'a,
        targets: &'a [&str],
    ) -> impl Iterator<Item = &'a Requirements> {
        slices.filter_map(|slice| self.slices.get(slice)).chain(
            self.target_requirements
                .iter()
                .filter(|(target, _)| targets.is_empty() || targets.contains(&target.as_str()))
                .map(|(_, row)| row),
        )
    }

    fn operation_refused_on_all(&self, package: &str, op_name: &str, targets: &[&str]) -> bool {
        if targets.is_empty() {
            return false;
        }
        let Some(op) = self.operations.iter().find(|o| o.operation.name == op_name) else {
            return false;
        };
        let Some(slice) = self.slices.get(&op.slice) else {
            return false;
        };
        targets.iter().all(|target| {
            self.target_refusals.contains_key(*target)
                || slice.target_refusals.contains_key(*target)
                || crate::module_targets::call_refusal(package, op_name, target).is_some()
        })
    }

    /// How an app keeps a call for the platforms that `refused` does not name. One that the app
    /// builds for is the example.
    fn on_other_platforms(manifest: &Value, refused: impl Fn(&str) -> bool) -> String {
        let supported = |targets: &[&'static str]| {
            let mut targets = targets.iter().copied();
            targets.find(|target| *target != "tvos" && !refused(target))
        };
        let declared: Vec<_> = (MODULE_TARGETS.iter().copied())
            .filter(|target| !manifest["host"][*target].is_null())
            .collect();
        supported(&declared)
            .or_else(|| supported(MODULE_TARGETS))
            .map_or_else(String::new, |host| {
                format!(" To keep it on other platforms, put the call or a component with it under `if page.platform == \"{host}\":` in Contract, where `page` is the resource `exactPage()`. Declare a resource in such a component, because its `when` keeps the call.")
            })
    }

    fn check(
        &self,
        app: &Path,
        issues: &mut Issues<'_>,
        package: &PackageUse<'_>,
        pointer: &str,
        manifest: &Value,
        targets: &[&str],
    ) {
        let name = package.name;
        // A shared type's owner contributes its shape without a provider.
        if let Some(slug) = name.strip_prefix("local/") {
            if package.operations.is_empty() {
                return;
            }
            if let Some(line) = self
                .push_requirement_line
                .filter(|_| targets.iter().any(|t| local::refuses_local_push(t)))
            {
                let file = app.join("modules").join(slug).join("module.contract");
                let span = Span::at(line, 3, 3 + local::PUSH_REQUIREMENT.len() as u32, 0);
                issues.diagnostics.push(PreflightDiagnostic {
                    code: MODULE_REQUIREMENT.into(),
                    file: file.clone(),
                    pointer: String::new(),
                    name: Some(name.into()),
                    remedy: local::PUSH_REFUSAL.into(),
                    call: Some(Box::new((file, span))),
                    span: None,
                });
                return;
            }
        }
        let browser = name == local::webview::PACKAGE_ID
            && package.operations.contains_key(local::webview::VIEW);
        let missing = |target: &str, reason: &str| {
            exact_library_build::supplies_missing(app, target, name, reason)
        };
        for target in targets {
            let host = exact_library_build::Host::for_target(Some(target));
            if let Some(reason) = exact_library_build::provider_root(app, host, name)
                .and_then(|dir| exact_library_build::provider_conflict(&dir, host))
            {
                issues.diagnostics.push(PreflightDiagnostic {
                    code: "contract-module-target-unsupported".into(),
                    file: issues.path.into(),
                    pointer: pointer.into(),
                    remedy: reason,
                    name: Some(name.into()),
                    call: None,
                    span: None,
                });
                continue;
            }
            if let Some(reason) = self
                .target_refusals
                .get(*target)
                .filter(|reason| !missing(target, reason))
            {
                let mut remedy = if browser {
                    crate::module_targets::browser_refusal(target)
                } else if name == local::media::PACKAGE_ID
                    && package.operations.contains_key(local::media::LEVEL)
                {
                    format!(
                        "`audioLevel` is unavailable on `{target}`. Remove `{name}` and its imports for this target or use iOS, macOS, Android or the web."
                    )
                } else {
                    let usage = crate::module_targets::package_usage(
                        name,
                        package.operations.keys().copied(),
                    );
                    let reason = crate::module_targets::refusal_for_calls(
                        name,
                        package.operations.keys().copied(),
                        reason,
                        target,
                    );
                    let reason = reason.trim_end_matches('.');
                    format!("Remove {usage} for `{target}` or choose a supported target. {reason}.")
                };
                // A platform that has the package can still refuse the calls of this app.
                let slices: Vec<_> = self
                    .operations
                    .iter()
                    .filter(|op| package.operations.contains_key(op.operation.name.as_str()))
                    .filter_map(|op| self.slices.get(&op.slice))
                    .collect();
                let refused = |target: &str| {
                    self.target_refusals.contains_key(target)
                        || slices
                            .iter()
                            .any(|slice| slice.target_refusals.contains_key(target))
                };
                remedy += &Self::on_other_platforms(manifest, refused);
                let call = package.operations.values().find_map(|call| *call);
                issues.diagnostics.push(PreflightDiagnostic {
                    code: "contract-module-target-unsupported".into(),
                    file: issues.path.into(),
                    pointer: pointer.into(),
                    remedy,
                    name: Some(name.into()),
                    call: call.map(|(file, span)| Box::new((file.into(), span))),
                    span: None,
                });
            }
            for (operation, call) in &package.operations {
                let refusal = crate::module_targets::call_refusal(name, operation, target);
                let Some(remedy) = refusal else {
                    continue;
                };
                issues.diagnostics.push(PreflightDiagnostic {
                    code: "contract-module-target-unsupported".into(),
                    file: issues.path.into(),
                    pointer: pointer.into(),
                    remedy,
                    name: Some(name.into()),
                    call: call.map(|(file, span)| Box::new((file.into(), span))),
                    span: None,
                });
            }
        }
        let mut reached = BTreeSet::new();
        let mut refused_slices = BTreeSet::new();
        for operation in &self.operations {
            let Some(&call) = package.operations.get(operation.operation.name.as_str()) else {
                continue;
            };
            let refused = |target: &&str| {
                let op = &operation.operation.name;
                crate::module_targets::call_refusal(name, op, target).is_some()
            };
            // A call that no target answers needs no permission.
            if !targets.is_empty() && targets.iter().all(refused) {
                continue;
            }
            let slice_name = operation.slice.as_str();
            let first_visit = reached.insert(slice_name);
            if let Some(slice) = self.slices.get(&operation.slice) {
                if first_visit {
                    let refused = |target: &str| {
                        self.target_refusals
                            .get(target)
                            .or_else(|| slice.target_refusals.get(target))
                            .is_some_and(|reason| !missing(target, reason))
                    };
                    for target in targets {
                        if let Some(reason) = slice
                            .target_refusals
                            .get(*target)
                            .filter(|reason| !missing(target, reason))
                        {
                            let op = &operation.operation.name;
                            if crate::module_targets::call_refusal(name, op, target).is_some() {
                                continue;
                            }
                            // The outermost node, which hears an event, is in no branch.
                            let kept = match (name, slice_name) {
                                (local::NOTIFICATIONS, "show") => String::new(),
                                _ => Self::on_other_platforms(manifest, refused),
                            };
                            issues.diagnostics.push(PreflightDiagnostic {
                                code: "contract-module-target-unsupported".into(),
                                file: issues.path.into(),
                                pointer: pointer.into(),
                                remedy: if browser && slice_name == local::webview::BROWSER {
                                    crate::module_targets::browser_refusal(target) + &kept
                                } else if crate::module_targets::name_operation_in_refusal(name, slice_name)
                                    || matches!((name, slice_name), (local::NOTIFICATIONS, "show" | "status" | "permission"))
                                {
                                    format!("Remove `{op}` from `{name}` on `{target}`. {reason}{kept}")
                                } else {
                                    format!("`{name}` does not support the `{slice_name}` slice on `{target}`. {reason}{kept}")
                                },
                                name: Some(name.into()),
                                call: call.map(|(file, span)| Box::new((file.into(), span))),
                                span: None,
                            });
                        }
                    }
                    if !targets.is_empty() && targets.iter().all(|target| refused(target)) {
                        refused_slices.insert(slice_name);
                    }
                }
                if !refused_slices.contains(slice_name) {
                    for grant in &slice.grants {
                        match grant {
                            GrantSpec::Capability { name: access }
                                if name.starts_with("local/")
                                    && access == "fs.write"
                                    && targets.contains(&"macos") =>
                            {
                                if let Err(remedy) = local::check_macos_write(manifest, name) {
                                    issues.grant("manifest-grant-missing", call, access, remedy);
                                }
                                if targets.iter().any(|t| matches!(*t, "ios" | "web")) {
                                    check_temporary_files(issues, call, manifest, access);
                                }
                            }
                            GrantSpec::Capability { name: access }
                                if name.starts_with("local/")
                                    && !targets.is_empty()
                                    && targets.iter().all(|target| {
                                        matches!(
                                            (*target, access.as_str()),
                                            ("web" | "ios", "fs.read" | "fs.write")
                                                | ("macos", "fs.read")
                                        )
                                    }) =>
                            {
                                if access != "fs.read"
                                    || targets != ["macos"]
                                    || !local::permits_launch_file(manifest)
                                {
                                    check_temporary_files(issues, call, manifest, access);
                                }
                            }
                            _ => check_grant(
                                issues,
                                name,
                                (&operation.operation.name, call),
                                manifest,
                                grant,
                            ),
                        }
                    }
                }
            }
        }
        if name == local::contacts::PACKAGE_ID {
            check_contacts_access(issues, manifest);
        }
        let config_path = format!("/config/{}", segment(name));
        if name == local::NOTIFICATIONS {
            let key = local::WEB_VAPID;
            let required =
                targets.contains(&"web") && self.web_config_keys(&reached).any(|k| k == key);
            let error = match manifest["config"][name].get(key) {
                Some(v) if !v.as_str().is_some_and(local::vapid_encoding) => Some("manifest-value"),
                None if required => Some("manifest-config-missing"),
                _ => None,
            };
            if let Some(code) = error {
                issues.named(
                    code,
                    format!("{config_path}/{}", segment(key)),
                    key,
                    format!(
                        r#"Set config["{name}"]["{key}"] to {}."#,
                        local::VAPID_FORMAT
                    ),
                );
            }
        }
        if name == local::SIGN_IN {
            if let Err(message) = local::legacy_google(manifest) {
                let key = local::GOOGLE_ANDROID_LEGACY;
                issues.named(
                    "manifest-value",
                    format!("{config_path}/{}", segment(key)),
                    key,
                    message,
                );
            }
        }
        if let Some(config) = manifest["config"][name].as_object() {
            let known: BTreeSet<_> = self
                .slices
                .values()
                .chain(self.target_requirements.values())
                .flat_map(|row| row.required_config_keys.iter().map(String::as_str))
                .chain((name == local::SIGN_IN).then_some(local::GOOGLE_IOS_CLIENT))
                .chain((name == local::SIGN_IN).then_some(local::GOOGLE_ANDROID_LEGACY))
                .collect();
            for key in config.keys().filter(|key| !known.contains(key.as_str())) {
                issues.unknown(key, known.iter().copied(), &config_path);
            }
        }
        // A module without operations (views and shapes) is used whole.
        if reached.is_empty() && !self.operations.is_empty() {
            return;
        }
        let active_reached: Vec<&str> = reached
            .into_iter()
            .filter(|slice| !refused_slices.contains(slice))
            .collect();
        if active_reached.is_empty() && !refused_slices.is_empty() {
            return;
        }
        let apple = targets.is_empty()
            || targets
                .iter()
                .any(|target| matches!(*target, "ios" | "macos" | "tvos"));
        let android = targets.is_empty() || targets.contains(&"android");
        for row in self.rows(active_reached.into_iter(), targets) {
            for key in &row.required_config_keys {
                if name == local::NOTIFICATIONS && key == local::WEB_VAPID {
                    continue;
                }
                if nonempty(&manifest["config"][name][key]).is_none() {
                    issues.named(
                        "manifest-config-missing",
                        format!("{config_path}/{}", segment(key)),
                        key,
                        format!("Set `{key}` for `{name}` to a nonempty string."),
                    );
                }
            }
            if apple {
                for permission in &row.usage_descriptions {
                    if nonempty(&manifest["apple"]["permissions"][permission]).is_none() {
                        issues.named(
                            "manifest-usage-description-missing",
                            format!("/apple/permissions/{}", segment(permission)),
                            permission,
                            format!("Write a nonempty usage description for `{permission}`."),
                        );
                    }
                }
            }
            if android {
                for permission in &row.android_permissions {
                    if Manifest::requires_android_permission(manifest, name, permission)
                        && nonempty(&manifest["permissions"][permission]).is_none()
                    {
                        issues.named(
                            "manifest-android-permission-missing",
                            format!("/permissions/{}", segment(permission)),
                            permission,
                            format!(
                                "Declare the Android permission `{permission}` in permissions."
                            ),
                        );
                    }
                }
            }
        }
    }
}

fn check_temporary_files(
    issues: &mut Issues<'_>,
    call: Option<(&Path, Span)>,
    manifest: &Value,
    name: &str,
) {
    if !exact_module_schema::local::permits_temporary_files(manifest, name) {
        issues.grant(
            "manifest-grant-missing",
            call,
            name,
            format!("Add `{name} app:/tmp` to grants in app.json."),
        );
    }
}

/// The system's picker needs no access to the address book. An app-owned module can need it.
fn check_contacts_access(issues: &mut Issues<'_>, manifest: &Value) {
    let packages = roster(&manifest["packages"]);
    if packages.keys().any(|name| name.starts_with("local/")) {
        return;
    }
    let keys = [
        ("/apple/permissions", "NSContactsUsageDescription"),
        ("/permissions", "android.permission.READ_CONTACTS"),
    ];
    let entries = keys.into_iter().filter_map(|(parent, name)| {
        manifest.pointer(parent)?.get(name)?;
        Some((format!("{parent}/{name}"), name))
    });
    let grants = manifest["grants"].as_array().into_iter().flatten();
    let grants = grants.enumerate().filter_map(|(index, grant)| {
        let name = grant.as_str()?;
        let line = name.split_whitespace().next()?;
        (matches!(line, "contacts" | "device.contacts") || line.starts_with("contacts."))
            .then(|| (format!("/grants/{index}"), name))
    });
    for (pointer, name) in entries.chain(grants) {
        issues.named(
            "manifest-value",
            pointer,
            name,
            format!(
                "Remove `{name}`. `{}` opens the system's picker, which gives the app only the contacts that a person chooses and needs no permission.",
                local::contacts::SELECT
            ),
        );
    }
}

fn has_grant(manifest: &Value, name: &str) -> bool {
    manifest["grants"]
        .as_array()
        .is_some_and(|grants| grants.iter().any(|grant| grant == name))
}

fn check_grant(
    issues: &mut Issues<'_>,
    package: &str,
    (called, call): (&str, Option<(&Path, Span)>),
    manifest: &Value,
    grant: &GrantSpec,
) {
    match grant {
        GrantSpec::Capability { name } => {
            // `modules::service_types` names the type that each search needs.
            if name != local::local_network::GRANT && !local::approves(manifest, name) {
                let remedy = match &**name {
                    local::PROCESS_RUN => format!(
                        "Add `{name}` and the programs that the app runs to grants in app.json, as in `{name} git node`."
                    ),
                    "fs.read" | "fs.write" => {
                        format!("Add `{name} app:/tmp` to grants in app.json.")
                    }
                    _ => format!("Add `{name}` to grants in app.json."),
                };
                issues.grant("manifest-grant-missing", call, name, remedy);
            }
        }
        GrantSpec::UrlOrigin { capability, arg } | GrantSpec::PathPrefix { capability, arg } => {
            let scope = match grant {
                GrantSpec::UrlOrigin { .. } => "origin",
                _ => "path prefix",
            };
            issues.grant("manifest-grant-scope-owed", call, capability, format!(
                "Remove `{called}` from `{package}`: it requires a `{capability}` grant scoped by {scope} for `{arg}`. Manifest syntax for this scope is owed."
            ));
        }
    }
}

pub(crate) struct Issues<'a> {
    pub(crate) path: &'a Path,
    pub(crate) diagnostics: &'a mut Vec<PreflightDiagnostic>,
}

impl<'a> Issues<'a> {
    pub(crate) fn new(path: &'a Path, diagnostics: &'a mut Vec<PreflightDiagnostic>) -> Self {
        Self { path, diagnostics }
    }

    pub(crate) fn add(
        &mut self,
        code: &str,
        pointer: impl Into<String>,
        remedy: impl Into<String>,
    ) {
        self.push(code, pointer.into(), remedy.into(), None);
    }

    pub(crate) fn named(
        &mut self,
        code: &str,
        pointer: impl Into<String>,
        name: &str,
        remedy: impl Into<String>,
    ) {
        self.push(code, pointer.into(), remedy.into(), Some(name.into()));
    }

    /// A grant that app.json lacks, at the first call that needs it.
    fn grant(&mut self, code: &str, call: Option<(&Path, Span)>, name: &str, remedy: String) {
        const POINTER: &str = "/grants/-";
        let call = call.map(|(file, span)| Box::new((file.into(), span)));
        let same = |d: &&mut PreflightDiagnostic| {
            d.code == code && d.pointer == POINTER && d.remedy == remedy
        };
        let Some(reported) = self.diagnostics.iter_mut().find(same) else {
            self.named(code, POINTER, name, remedy);
            self.diagnostics.last_mut().unwrap().call = call;
            return;
        };
        let place = |call: &Box<(PathBuf, Span)>| (call.1.source_id, call.1.line, call.1.col);
        let calls = reported.call.take().into_iter().chain(call);
        reported.call = calls.min_by_key(place);
    }

    fn push(&mut self, code: &str, pointer: String, remedy: String, name: Option<String>) {
        self.diagnostics.push(PreflightDiagnostic {
            code: code.into(),
            file: self.path.into(),
            pointer,
            remedy,
            name,
            call: None,
            span: None,
        });
    }

    pub(crate) fn unknown<'b>(
        &mut self,
        name: &str,
        known: impl Iterator<Item = &'b str> + Clone,
        pointer: &str,
    ) {
        let nearest = contract_syntax::suggestion(name, known.clone());
        let mut remedy = nearest.map_or_else(
            || format!("Remove unknown key `{name}`."),
            |nearest| format!("Replace unknown key `{name}` with `{nearest}` or remove it."),
        );
        if pointer == "/watch/sync" {
            let keys = known.collect::<Vec<_>>().join(", ");
            remedy.push_str(&format!(" Supported keys for watch.sync are {keys}."));
        }
        self.named(
            "manifest-unknown-key",
            format!("{pointer}/{}", segment(name)),
            name,
            remedy,
        );
    }
}

fn nonempty(value: &Value) -> Option<&str> {
    value.as_str().filter(|value| !value.trim().is_empty())
}

pub(crate) fn segment(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}
