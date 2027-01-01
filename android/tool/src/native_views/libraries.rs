mod approvals;
mod assets;
mod defaults;
mod native;
use super::resources::Resources;
use crate::Result;
use approvals::{Approvals, APP};
use exact_module_schema::local::{self, kotlin_package};
use exact_module_schema::{android::Metadata, BundleContribution, ModuleSchema};
use serde::{Deserialize, Serialize};
use sha2::Digest;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
pub(super) struct Pin {
    key: String,
    version: Option<String>,
    pub(super) digest: String,
    pub(super) via: String,
}

#[derive(Deserialize, Serialize)]
struct Artifact {
    path: String,
    module: Option<String>,
    version: Option<String>,
    digest: String,
    via: String,
    jars: BTreeMap<String, String>,
}

// Keep every import path, even when several providers share one physical JAR.
#[derive(Default, Deserialize, Serialize)]
pub(super) struct Runtime {
    artifacts: Vec<Artifact>,
    classes: BTreeMap<String, Vec<String>>,
    rules: Vec<Rules>,
    pub(super) services: super::Services,
    /// The SHA-256 of each native library and asset that the package takes from an archive.
    #[serde(skip)]
    files: BTreeMap<String, String>,
    #[serde(skip_serializing)]
    origins: BTreeMap<String, String>,
}

#[derive(Deserialize, Serialize)]
struct Rules {
    source: String,
    scope: Vec<String>,
    /// An option with its class kind, the classes, the same two of its `-if`, and the line.
    directives: Vec<(String, String, Option<(String, String)>, u32)>,
    /// The assumptions and the options without effect, which no build applies.
    omitted: Vec<String>,
}

impl Runtime {
    /// Give each library the R classes that AAPT2 generated for its package.
    pub(super) fn add_resources(&mut self, dir: &Path, resources: &Resources) -> Result<()> {
        if resources.0.is_empty() || self.rules.is_empty() {
            return Ok(());
        }
        let jar = std::fs::read(dir.join("resources.jar")).map_err(|e| e.to_string())?;
        for entry in crate::verify::library_entries(&jar)?.keys() {
            let Some(class) = entry.strip_suffix(".class") else {
                continue;
            };
            let class = class.replace('/', ".");
            let owner = class.rsplit_once('.').and_then(|(p, _)| resources.0.get(p));
            if let Some(pin) = owner {
                self.classes
                    .entry(pin.digest.clone())
                    .or_default()
                    .push(class);
            }
        }
        for pin in resources.0.values() {
            self.classes.entry(pin.digest.clone()).or_default().sort();
        }
        Ok(())
    }

    pub(super) fn receipt(&self, dir: &Path) -> Result<Option<Vec<u8>>> {
        if self.artifacts.is_empty() {
            return Ok(None);
        }
        super::write(
            dir,
            "ExactLibraries.json",
            serde_json::to_vec(self).map_err(|e| e.to_string())?,
        )?;
        if self.rules.is_empty() && self.files.is_empty() {
            return Ok(None);
        }
        // R8 resolves member, inheritance and conditional matches. A direct
        // unconditional keep also gives the verifier a required class name.
        let mut required = BTreeSet::<&str>::new();
        let mut flagged = BTreeMap::<_, Vec<_>>::new();
        for group in &self.rules {
            for (head, spec, condition, _) in &group.directives {
                if condition.is_some() {
                    continue;
                }
                let Some((mut options, kind)) = head.trim_end().rsplit_once(char::is_whitespace)
                else {
                    continue;
                };
                // R8 matches every kind with `class`, and annotations with `interface`.
                let (mut mask, mut want) = match kind {
                    "interface" => (0x200, 0x200),
                    "@interface" => (0x2000, 0x2000),
                    "enum" => (0x4000, 0x4000),
                    _ => (0, 0),
                };
                while let Some((rest, word)) = options.trim_end().rsplit_once(char::is_whitespace) {
                    let bit = match word.trim_start_matches('!') {
                        "public" => 1,
                        "final" => 0x10,
                        "abstract" => 0x400,
                        "synthetic" => 0x1000,
                        _ => break,
                    };
                    mask |= bit;
                    if !word.starts_with('!') {
                        want |= bit;
                    }
                    options = rest;
                }
                let mut options = options.split(',').map(str::trim);
                let names = spec.split('{').next().unwrap();
                if !matches!(kind, "class" | "interface" | "@interface" | "enum")
                    || options.next() != Some("-keep")
                    || !options.all(|s| {
                        matches!(
                            s,
                            "allowoptimization"
                                | "allowobfuscation"
                                | "allowaccessmodification"
                                | "includecode"
                                | "includedescriptorclasses"
                        )
                    })
                    || names.contains('!')
                    || names
                        .split_whitespace()
                        .any(|s| matches!(s, "extends" | "implements"))
                {
                    continue;
                }
                for name in names.split(',').map(str::trim) {
                    if let Some(id) = group.scope.iter().find(|id| {
                        self.classes[*id]
                            .binary_search_by(|class| class.as_str().cmp(name))
                            .is_ok()
                    }) {
                        if mask == 0 {
                            required.insert(name);
                        } else {
                            flagged.entry(id).or_default().push((name, mask, want));
                        }
                    }
                }
            }
        }
        for (id, requests) in flagged {
            let jar = self.jar(dir, id)?;
            let entries = crate::verify::library_entries(&jar)?;
            for (name, mask, want) in requests {
                let (flags, _) = class_info(&entries, name).ok_or_else(|| {
                    format!("Cannot check access flags on {name}. Supply a valid class file.")
                })?;
                if flags & mask == want {
                    required.insert(name);
                }
            }
        }
        let rules = serde_json::to_vec(&self.rules).map_err(|e| e.to_string())?;
        let digest = format!("{:x}", sha2::Sha256::digest(rules));
        let omitted = self.rules.iter().flat_map(|r| r.omitted.clone()).collect();
        let required = required.into_iter().map(String::from).collect();
        let receipt = super::Receipt(digest, required, omitted, self.files.clone());
        let bytes = serde_json::to_vec(&receipt).map_err(|e| e.to_string())?;
        super::write(dir, "ExactKeep.json", &bytes)?;
        Ok(Some(bytes))
    }

    fn jar(&self, dir: &Path, digest: &str) -> Result<Vec<u8>> {
        let mut path = dir.join(format!("{digest}.jar"));
        if !path.exists() {
            path = dir.join("resources.jar");
        }
        if self
            .artifacts
            .iter()
            .any(|a| a.digest == digest && a.module.as_deref() == Some(KOTLIN))
        {
            path = std::env::var_os("KOTLIN_STDLIB")
                .ok_or("Supply the host Kotlin runtime.")?
                .into();
        }
        std::fs::read(path).map_err(|e| e.to_string())
    }

    fn check_services(&self, errors: &mut Vec<String>) {
        if self.services.is_empty() {
            return;
        }
        let classes = self.classes.values().flatten().collect::<BTreeSet<_>>();
        for (service, providers) in &self.services {
            for name in std::iter::once(service).chain(providers) {
                if !classes.contains(name) {
                    errors.push(format!("{}: missing service class {name}. Supply its JAR or remove the service declaration.", self.origins[name]));
                }
            }
        }
    }

    fn validate(
        &self,
        dir: &Path,
        selected: &BTreeSet<BundleContribution>,
        errors: &mut Vec<String>,
    ) -> String {
        let mut seen = BTreeSet::new();
        let mut owners = BTreeMap::new();
        let kotlin = |a: &&Artifact| a.module.as_deref() == Some(KOTLIN);
        let host = self.artifacts.iter().find(kotlin).map_or("", |a| &a.digest);
        for artifact in &self.artifacts {
            for (member, digest) in &artifact.jars {
                if !seen.insert(digest) {
                    continue;
                }
                let jar = self.jar(dir, digest).ok();
                let entries = jar
                    .as_deref()
                    .and_then(|jar| crate::verify::library_entries(jar).ok());
                for class in &self.classes[digest] {
                    let named = |jar| class_info(jar, class).is_some();
                    if digest != host && !entries.as_ref().is_some_and(named) {
                        errors.push(format!("{} ({member}): the file of {class} does not define that class. Supply a valid JAR.", artifact.via));
                    }
                    if let Some((first, path, _)) =
                        owners.insert(class, (&artifact.via, member, digest))
                    {
                        errors.push(format!("duplicate Android class {class} in {first} ({path}) and {} ({member}). Use one shared JAR or mark the host runtime compileOnly.", artifact.via));
                    }
                }
            }
        }
        let mut keep = String::new();
        let mut constructors = BTreeMap::<_, Vec<String>>::new();
        let mut retain = |kind: &str, name: &String| {
            if let Some(&(via, member, digest)) = owners.get(name) {
                if matches!(
                    kind,
                    "provider"
                        | "receiver"
                        | "service"
                        | "component factory"
                        | "initializer"
                        | "service provider"
                ) {
                    constructors
                        .entry((via, member, digest))
                        .or_default()
                        .push(name.clone());
                }
            } else if !matches!(
                kind,
                "service interface" | "service provider" | "module class"
            ) {
                errors.push(format!("Missing Android {kind} {name}. Supply its class in a selected library or remove its declaration."));
            }
            keep.push_str(&format!("-keep class {name} {{ public <init>(); }}\n"));
        };
        for item in selected {
            match item {
                BundleContribution::AndroidApplication { attribute, value }
                    if attribute == "appComponentFactory" =>
                {
                    retain("component factory", value);
                }
                BundleContribution::AndroidComponent(c)
                    if !matches!(
                        c.element.as_str(),
                        "activity-alias" | "permission" | "uses-library"
                    ) =>
                {
                    // The class of a module's own component is compiled later, with the release class.
                    let own = approvals::module_type(c).is_some();
                    // Android never creates a disabled service. A library reads its metadata.
                    let holder = c.element == "service"
                        && c.attributes.get("enabled").is_some_and(|v| v == "false");
                    let kind = match (own, holder) {
                        (true, _) => "module class",
                        (_, true) => "disabled service",
                        _ => &c.element,
                    };
                    retain(kind, &c.name);
                    if c.element == "provider" && c.name == approvals::STARTUP {
                        for (name, value) in &c.metadata {
                            if matches!(value, Metadata::Value(v) if v == "androidx.startup") {
                                retain("initializer", name);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        for (service, providers) in &self.services {
            retain("service interface", service);
            for name in providers {
                retain("service provider", name);
            }
        }
        for ((via, member, digest), names) in constructors {
            let jar = self.jar(dir, digest);
            let entries = jar
                .as_deref()
                .ok()
                .and_then(|data| crate::verify::library_entries(data).ok());
            for name in names {
                let valid = entries.as_ref().and_then(|jar| class_info(jar, &name));
                if !matches!(valid, Some((_, true))) {
                    errors.push(format!("{via} ({member}): supply a valid class with a public no-argument constructor for {name}."));
                }
            }
        }
        keep
    }
}

/// The release class. It creates each component of a module, so the compiler checks their classes.
pub(super) fn release_source(marker: &str, selected: &[BundleContribution]) -> String {
    let mut types = BTreeMap::<_, Vec<_>>::new();
    for item in selected {
        if let BundleContribution::AndroidComponent(c) = item {
            if let Some(kind) = approvals::module_type(c) {
                let create = format!("`{}`()", c.name.replace(['.', '$'], "`.`"));
                types.entry(kind).or_default().push(create);
            }
        }
    }
    let mut source = format!("package exact.android.app\n\ninternal class {marker}");
    if !types.is_empty() {
        source.push_str(" {\n");
        for (kind, created) in types {
            let created = created.join(", ");
            let class = kind.rsplit('.').next().unwrap_or_default();
            source.push_str(&format!(
                "    fun new{class}() = listOf<{kind}>({created})\n"
            ));
        }
        source.push('}');
    }
    source.push('\n');
    source
}

// JVMS 4.1, 4.4 and 4.6. Only a method declared on this concrete class
// counts. A constant pool can also name constructors of unrelated classes.
fn class_info(
    entries: &std::collections::HashMap<&str, crate::verify::Entry<'_>>,
    name: &str,
) -> Option<(usize, bool)> {
    let class = name.replace('.', "/");
    let mut bytes = Vec::new();
    entries
        .get(format!("{class}.class").as_str())?
        .extract(&mut bytes)
        .ok()?;
    let mut data = bytes.as_slice();
    fn index(data: &mut &[u8]) -> Option<usize> {
        Some(u16::from_be_bytes(data.split_off(..2)?.try_into().ok()?) as usize)
    }
    if data.split_off(..4)? != b"\xca\xfe\xba\xbe" {
        return None;
    }
    data.split_off(..4)?;
    let count = index(&mut data)?;
    let mut utf8 = vec![&[][..]; count];
    let mut classes = BTreeMap::new();
    let mut i = 1;
    while i < count {
        match *data.split_off_first()? {
            1 => {
                let len = index(&mut data)?;
                utf8[i] = data.split_off(..len)?;
            }
            7 => {
                classes.insert(i, index(&mut data)?);
            }
            tag => {
                let len = match tag {
                    3 | 4 | 9..=12 | 17 | 18 => 4,
                    5 | 6 => {
                        i += 1;
                        8
                    }
                    8 | 16 | 19 | 20 => 2,
                    15 => 3,
                    _ => return None,
                };
                data.split_off(..len)?;
            }
        }
        i += 1;
    }
    let flags = index(&mut data)?;
    let name = classes.get(&index(&mut data)?)?;
    if *utf8.get(*name)? != class.as_bytes() {
        return None;
    }
    if flags & 0x601 != 1 {
        return Some((flags, false));
    }
    index(&mut data)?; // superclass
    let interfaces = index(&mut data)?;
    data.split_off(..2 * interfaces)?;
    for methods in [false, true] {
        for _ in 0..index(&mut data)? {
            let access = index(&mut data)?;
            let name = *utf8.get(index(&mut data)?)?;
            let descriptor = *utf8.get(index(&mut data)?)?;
            if methods && access & 1 != 0 && name == b"<init>" && descriptor == b"()V" {
                return Some((flags, true));
            }
            for _ in 0..index(&mut data)? {
                index(&mut data)?;
                let len = u32::from_be_bytes(data.split_off(..4)?.try_into().ok()?);
                data.split_off(..len as usize)?;
            }
        }
    }
    Some((flags, false))
}

#[derive(Default, Deserialize)]
struct Contribution {
    runtime: Runtime,
    manifests: Vec<Manifest>,
    refusals: Vec<String>,
    pins: Vec<Pin>,
    notices: Vec<String>,
    natives: Vec<native::Native>,
    assets: Vec<assets::Asset>,
}

#[derive(Default)]
pub(super) struct Libraries {
    approvals: Approvals,
    natives: native::Natives,
    assets: assets::Assets,
    pub(super) runtime: Runtime,
    pins: BTreeMap<String, Pin>,
    seen_notices: BTreeSet<String>,
    pub(super) notices: Vec<u8>,
    pub(super) resources: Resources,
    pub(super) refusals: Vec<String>,
    car_service: bool,
    wear_service: bool,
    pub(super) has_wear_library: bool,
    pub(super) has_car_library: bool,
}

/// Before Gradle runs, check the configurations that the SDK export can select.
fn locked(lock: &str, library: &str) -> bool {
    lock.lines().any(|row| {
        let Some((module, configurations)) = row.split_once('=') else {
            return false;
        };
        module
            .rsplit_once(':')
            .is_some_and(|(id, version)| id == library && !version.is_empty())
            && configurations
                .split(',')
                .any(|name| matches!(name, "releaseRuntimeClasspath" | "runtimeClasspath"))
    })
}

impl Libraries {
    fn merge(&mut self, package: &str, mut pin: Pin) -> Result<()> {
        let key = &pin.key;
        pin.via = format!("{package} -> {}", pin.via);
        // Maven coordinates pin a version and digest. A resource namespace pins only the archive.
        let (pins, subject) = if let Some(version) = &pin.version {
            pin.via
                .push_str(&format!(" ({version} sha256 {})", pin.digest));
            (&mut self.pins, format!("SDK pins for {key}:"))
        } else {
            (&mut self.resources.0, format!("namespace {key} in"))
        };
        if let Some(first) = pins.get(key) {
            if first.version != pin.version || first.digest != pin.digest {
                let (a, b) = (&first.via, &pin.via);
                bail!("conflicting Android {subject} {a} and {b}");
            }
        } else {
            pins.insert(key.clone(), pin);
        }
        Ok(())
    }

    pub(super) fn check(&mut self, package: &str) -> Result<()> {
        self.approvals.check(package, &mut self.refusals);
        if !self.approvals.pending_sdk {
            self.runtime.check_services(&mut self.refusals);
            self.natives.check(&mut self.refusals);
        }
        self.report()
    }

    fn report(&self) -> Result<()> {
        self.refusals
            .is_empty()
            .then_some(())
            .ok_or_else(|| self.refusals.join("\n"))
    }

    pub(super) fn for_app(
        app: &Path,
        routes: &BTreeMap<String, String>,
        web: &[super::protocol::Filter],
        car_service: bool,
        wear_service: bool,
    ) -> Result<Self> {
        let mut libs = Self {
            car_service,
            wear_service,
            natives: native::Natives::for_app(app)?,
            ..Self::default()
        };
        if let Some(xml) = local::android_manifest(app)? {
            libs.approvals.protocols.extend(routes.keys().cloned());
            let hosts = super::protocol::hosts(web);
            libs.approvals.hosts.extend(hosts.cloned());
            let mut requests = Requests::new();
            manifest(
                (APP.into(), xml, None),
                0,
                &mut requests,
                &mut libs.refusals,
                &mut libs.approvals,
            );
            match local::approved_android_permissions(app, "app", &requests) {
                Ok(names) => libs.approvals.selected.extend(
                    names
                        .into_iter()
                        .map(|name| BundleContribution::AndroidPermission { name }),
                ),
                Err(error) => libs.refusals.push(error),
            }
        }
        Ok(libs)
    }

    /// An SDK's app-specific identifier is supplied by the app, never by its published archive.
    pub(super) fn metadata(&mut self, settings: &serde_json::Value) -> Result<()> {
        let Some(entries) = settings["metadata"].as_object() else {
            return Ok(());
        };
        for (name, entry) in entries {
            let value = entry
                .as_str()
                .ok_or_else(|| format!("Set host.android.metadata.{name} to a string."))?;
            reject_if!(!approvals::identifier(name) || !approvals::literal(name) =>
                "Use a dot-separated identifier for host.android.metadata.{name}, such as sdk.APP_ID.");
            reject_if!(!approvals::literal(value) =>
                "Set host.android.metadata.{name} to a nonempty literal string without references, escapes or placeholders.");
            let item = BundleContribution::AndroidMetadata {
                name: name.clone(),
                value: Metadata::Value(value.into()),
            };
            if self.names(name) && !self.approvals.selected.contains(&item) {
                bail!("Remove host.android.metadata.{name} or match the value approved in android/AndroidManifest.xml.");
            }
            self.approvals.selected.insert(item);
        }
        Ok(())
    }

    /// Whether a selected library declares metadata of the application with this name.
    pub(super) fn names(&self, wanted: &str) -> bool {
        self.approvals.selected.iter().any(
            |item| matches!(item, BundleContribution::AndroidMetadata { name, .. } if name == wanted),
        )
    }

    /// Adds a component whose class is in the Kotlin of a standard package.
    pub(super) fn declare(&mut self, component: exact_module_schema::android::Component) {
        let component = BundleContribution::AndroidComponent(component);
        self.approvals.selected.insert(component);
    }

    pub(super) fn publish(
        &mut self,
        dir: &Path,
        permissions: BTreeSet<String>,
        playback: bool,
        rtl: bool,
    ) -> Result<(Vec<BundleContribution>, Option<String>, bool)> {
        self.approvals.selected.extend(
            permissions
                .into_iter()
                .map(|name| BundleContribution::AndroidPermission { name }),
        );
        // Packaging supplies and verifies the shared permissions with the video service.
        if playback {
            self.approvals
                .selected
                .retain(|item| !approvals::playback_permission(item));
        }
        // The host declares this one itself for an app with a right-to-left language.
        if rtl {
            self.approvals.selected.retain(|item| {
                !matches!(item, BundleContribution::AndroidApplication { attribute, .. } if attribute == "supportsRtl")
            });
        }
        let components = self.approvals.has_components();
        let package =
            (components || self.approvals.names_task()).then(crate::hybrid_verify::build_package);
        let resolved = package.as_ref().and_then(|value| value.as_deref().ok());
        self.approvals
            .check(resolved.unwrap_or("${applicationId}"), &mut self.refusals);
        self.runtime.check_services(&mut self.refusals);
        self.natives.check(&mut self.refusals);
        let keep = self
            .runtime
            .validate(dir, &self.approvals.selected, &mut self.refusals);
        self.report()?;
        self.natives.publish(&mut self.runtime);
        self.assets.publish(&mut self.runtime);
        defaults::publish(&mut self.runtime);
        if !keep.is_empty() {
            super::write(dir, "activities.pro", &keep)?;
        }
        if !self.runtime.services.is_empty() {
            let services = dir.join("META-INF/services");
            std::fs::create_dir_all(&services).map_err(|e| e.to_string())?;
            for (name, providers) in &self.runtime.services {
                let mut file =
                    std::fs::File::create_new(services.join(name)).map_err(|e| e.to_string())?;
                use std::io::Write;
                writeln!(file, "{}", providers.join("\n")).map_err(|e| e.to_string())?;
            }
        }
        Ok((
            std::mem::take(&mut self.approvals.selected)
                .into_iter()
                .collect(),
            package.transpose()?,
            components,
        ))
    }

    /// With no output directory, inspect adjacent archives without executing Gradle.
    pub(super) fn inspect(
        &mut self,
        app: &Path,
        module: &Path,
        out: Option<&Path>,
        schema: &mut ModuleSchema,
        min_sdk: u32,
    ) -> Result<Vec<String>> {
        let id = schema.package_id.clone();
        let inputs = local::inputs(app, &id)?;
        let requests = self.link(&id, &module.join("android"), &inputs, out, min_sdk)?;
        if local::records_location(app, schema)? {
            self.approvals.recorder = Some(id);
        }
        let names = local::android_permissions(app, schema, &requests)?;
        manifest::check_prompts(module, schema, &names)?;
        Ok(names)
    }

    fn reviewed(&mut self, xml: &str, allowed: &mut Requests) -> Approvals {
        let mut approvals = Approvals::default();
        manifest(
            (APP.into(), xml.into(), None),
            0,
            allowed,
            &mut self.refusals,
            &mut approvals,
        );
        approvals
    }

    pub(super) fn check_package_removals(&mut self, xml: &str) {
        let package = self.reviewed(xml, &mut Requests::new());
        self.approvals.cover_permissions(&package);
    }

    /// Link the locked project of a standard package. The package approves what its libraries
    /// declare in `reviewed`, so the app does not have to.
    pub(super) fn link_package(
        &mut self,
        id: &str,
        files: &[(&str, &str)],
        reviewed: &str,
        native: Option<(&str, &str)>,
        out: &Path,
        min_sdk: u32,
    ) -> Result<()> {
        self.link_packages(id, files, &[(reviewed, native)], out, min_sdk)
    }

    /// Standard packages that resolve a shared dependency together keep their own approvals.
    pub(super) fn link_packages(
        &mut self,
        id: &str,
        files: &[(&str, &str)],
        packages: &[(&str, Option<(&str, &str)>)],
        out: &Path,
        min_sdk: u32,
    ) -> Result<()> {
        let project = tempfile::tempdir_in(out).map_err(|e| e.to_string())?;
        let sdk = project.path().join("SDK");
        std::fs::create_dir_all(sdk.join("gradle")).map_err(|e| e.to_string())?;
        let mut inputs = Vec::new();
        for (name, text) in files {
            super::write(&sdk, name, text)?;
            inputs.push(sdk.join(name));
        }
        let mut allowed = Requests::new();
        let mut keys = Vec::new();
        for &(reviewed, native) in packages {
            let approvals = self.reviewed(reviewed, &mut allowed);
            keys.extend(self.approvals.adopt(approvals));
            if let Some(entry) = native {
                self.natives.allow(entry);
            }
        }
        for (name, source) in self.link(id, project.path(), &inputs, Some(out), min_sdk)? {
            if !allowed.iter().any(|(known, _)| *known == name) {
                self.refusals.push(format!(
                    "{id} -> {source}: {name} is not in the package's reviewed manifest."
                ));
            }
        }
        self.approvals.complete(keys);
        Ok(())
    }

    /// Return the permissions that the manifests request, each with its source.
    fn link(
        &mut self,
        id: &str,
        android: &Path,
        inputs: &[PathBuf],
        out: Option<&Path>,
        min_sdk: u32,
    ) -> Result<Requests> {
        let sdk = android.join("SDK");
        let artifact = |ext: &std::ffi::OsStr| ext != "kt";
        let artifacts: Vec<_> = inputs
            .iter()
            .filter(|p| p.parent() == Some(android) && p.extension().is_some_and(artifact))
            .collect();
        let has_sdk = inputs.iter().any(|p| p.starts_with(&sdk));
        if has_sdk && out.is_none() {
            self.approvals.pending_sdk = true;
            // At staging only the classes Gradle resolved count.
            let lock = std::fs::read_to_string(sdk.join("gradle.lockfile")).unwrap_or_default();
            self.has_car_library |= locked(&lock, super::car::LIBRARY);
            self.has_wear_library |= locked(&lock, super::wear::LIBRARY);
        }
        let has_binary = has_sdk && out.is_some()
            || artifacts
                .iter()
                .any(|p| !p.ends_with("AndroidManifest.xml"));
        let mut result = Contribution::default();
        if has_binary {
            let scratch = out
                .map(tempfile::tempdir_in)
                .transpose()
                .map_err(|e| e.to_string())?;
            let work = scratch.as_ref().map_or(Path::new(""), |dir| dir.path());
            if has_sdk && out.is_some() {
                super::gradle::resolve(&sdk, inputs, work, local::app_owned(id))
                    .map_err(|e| format!("{id}: {e}"))?;
            }
            let mut stage = std::process::Command::new("python3");
            stage
                .args(["-I", "-c", STAGE])
                .arg(work)
                .arg(KOTLIN)
                .arg(self.pins.get(KOTLIN).map_or("", |p| &p.digest))
                .arg(match (self.car_service, self.wear_service) {
                    (true, true) => "car,wear",
                    (true, false) => "car",
                    (false, true) => "wear",
                    _ => "",
                })
                .args(artifacts);
            let bytes = super::output(&mut stage, id)?;
            result = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            for asset in result.assets {
                if let Err(e) = self.assets.add(id, asset, work, out) {
                    self.refusals.push(e);
                }
            }
            for digest in result.notices {
                let entry = work.join(&digest);
                if self.seen_notices.insert(digest) {
                    std::fs::File::open(entry)
                        .and_then(|mut file| file.read_to_end(&mut self.notices))
                        .map_err(|e| format!("{id} license text: {e}"))?;
                }
            }
        } else {
            for path in artifacts {
                let name = path.file_name().unwrap().to_string_lossy();
                let data = std::fs::read(path).map_err(|e| format!("{id} -> {name}: {e}"))?;
                result.manifests.push((name.into_owned(), data, None));
            }
        }
        let mut requests = Requests::new();
        self.approvals.module = id.trim_start_matches("local/").into();
        for input in result.manifests {
            manifest(
                input,
                min_sdk,
                &mut requests,
                &mut result.refusals,
                &mut self.approvals,
            );
        }
        self.refusals
            .extend(result.refusals.into_iter().map(|r| format!("{id} -> {r}")));
        let mut classes = result.runtime.classes.values().flatten();
        self.has_wear_library |= classes
            .clone()
            .any(|name| name == "com.google.android.gms.wearable.WearableListenerService");
        self.has_car_library |= classes.any(|name| name == "androidx.car.app.CarAppService");
        self.runtime.classes.extend(result.runtime.classes);
        self.runtime.rules.extend(result.runtime.rules);
        for (name, member) in result.runtime.origins {
            self.runtime
                .origins
                .insert(name, format!("{id} -> {member}"));
        }
        for (name, providers) in result.runtime.services {
            let selected = self.runtime.services.entry(name).or_default();
            for provider in providers {
                if !selected.contains(&provider) {
                    selected.push(provider);
                }
            }
        }
        for mut artifact in result.runtime.artifacts {
            let owner = if artifact.via == "KOTLIN_STDLIB" {
                "host"
            } else {
                id
            };
            if let Some(key) = &artifact.module {
                let pin = Pin {
                    key: key.clone(),
                    version: artifact.version.clone(),
                    digest: artifact.digest.clone(),
                    via: artifact.via.clone(),
                };
                if let Err(e) = self.merge(owner, pin) {
                    self.refusals.push(format!("{e}. Align the locked versions and checksums or use compileOnly for the host runtime."));
                    // Without it, every class of the second version would be reported too.
                    continue;
                }
            }
            artifact.via = format!("{owner} -> {}", artifact.via);
            self.runtime.artifacts.push(artifact);
        }
        for native in result.natives {
            if let Err(e) = self.natives.add(id, native, out) {
                self.refusals.push(e);
            }
        }
        for pin in result.pins {
            if let Err(e) = self.merge(id, pin) {
                self.refusals.push(e);
            }
        }
        Ok(requests)
    }
}

type Requests = BTreeSet<(String, String)>;

type Manifest = (String, Vec<u8>, Option<String>);

const ANDROID: &str = "http://schemas.android.com/apk/res/android";

fn speech_query(intent: roxmltree::Node) -> Option<&'static str> {
    let action = intent.first_element_child()?;
    if intent.tag_name() != "intent".into()
        || intent.attributes().len() != 0
        || action.tag_name() != "action".into()
        || action.next_sibling_element().is_some()
        || action.first_element_child().is_some()
        || action.attributes().len() != 1
    {
        return None;
    }
    let name = action.attribute((ANDROID, "name"))?;
    [
        "android.intent.action.TTS_SERVICE",
        "android.speech.RecognitionService",
    ]
    .into_iter()
    .find(|allowed| *allowed == name)
}

/// Read generated settings and validate the fields that supply app-owned manifest entries.
pub(super) fn settings(app: &Path, config: &serde_json::Value) -> Result<serde_json::Value> {
    let android = &config["host"]["android"];
    if android.get("metadata").is_none()
        && android.get("backupExcludes").is_none()
        && !app.join(".shells/app.json").is_file()
    {
        return Ok(serde_json::Value::Null);
    }
    Ok(crate::hybrid_verify::app_manifest(app)?.json["host"]["android"].take())
}

pub(super) fn staging_setting(settings: &serde_json::Value, icons: bool) -> Option<&'static str> {
    if settings["backupExcludes"]
        .as_array()
        .is_some_and(|v| !v.is_empty())
    {
        Some("host.android.backupExcludes")
    } else if settings["metadata"]
        .as_object()
        .is_some_and(|m| !m.is_empty())
    {
        Some("host.android.metadata")
    } else {
        icons.then_some("alternate_icons")
    }
}

mod manifest;
use manifest::manifest;

const KOTLIN: &str = "org.jetbrains.kotlin:kotlin-stdlib";

const STAGE: &str = r#"
from pathlib import Path
import fnmatch, hashlib, io, json, os, re, subprocess, sys, zipfile, zlib
import xml.etree.ElementTree as ET

scratch = Path(sys.argv[1]) if sys.argv[1] else None
out = scratch.parent if scratch else None
rules = []
services = {}
origins = {}
manifests = []
refusals = []
pins = []
artifacts = []
natives = []
assets = []
classes = {}
kotlin, host, bindings = sys.argv[2:5]
notices = []

def refuse(source, problem, remedy):
    line = f'{source}: {problem}. {remedy}.'
    refusals.append(line if line.isprintable() else repr(line))

# A rule consists of an optional condition and a class specification. The builder
# replaces the classes of both with the names that they match in the library's scope.
modifier = r'(?:allow(?:optimization|obfuscation|shrinking|accessmodification|repackage)|includecode|includedescriptorclasses)'
keep = r'-keep(?:names|classmembers|classmembernames|classeswithmembers|classeswithmembernames)?'
# A Dalvik name can hold a hyphen, as in the $-CC that desugaring adds.
pattern = r'[\w$.*?<>-]+'
kind = rf'(?:!?@{pattern}\s+|!?(?:public|final|abstract|synthetic)\s+)*!?(?:class|interface|@interface|enum)\s+'
names = rf'!?{pattern}(?:\s*,\s*!?{pattern})*(?:\s+(?:extends|implements)\s+(?:@{pattern}\s+)?{pattern})?\s*'
spec = names + r'(?:\{[\w$.*?<>@!,;()\[\]\s%-]*\})?'
class_rule = re.compile(rf'((?:{keep}|-if)(?:\s*,\s*{modifier})*\s+{kind})({spec})')

# These permit R8 to change more, adapt resources and strings to new names, or do nothing in R8.
# An @ in one of them must start an annotation: R8 reads a file for any other.
specific = r'-(?:assume[a-z]+|identifiernamestring|alwaysinline|maximumremovedandroidloglevel)\s'
spare = re.compile(rf'{specific}(?:\s*\d+\s)?\s*{kind}{names}(?:\{{[^{{}}]*\}})?|-(?:' + '|'.join((
    r'maximumremovedandroidloglevel\s+\d+',
    r'(?:keeppackagenames|adaptresourcefilenames|adaptresourcefilecontents|adaptclassstrings)(?![\w-])[\w\s$.,*?!/<>-]*',
    r'optimizations\s[\w\s,*!/]+', r'optimizationpasses\s+\d+', r'renamesourcefileattribute(?:\s+\w+)?',
    r'(?:repackageclasses|flattenpackagehierarchy)(?:\s+(?:[\w$.-]+|\'[\w$.-]*\'|"[\w$.-]*"))?',
    'allowaccessmodification|overloadaggressively|mergeinterfacesaggressively|keepparameternames|verbose',
    'dontpreverify|dontusemixedcaseclassnames|dontskipnonpubliclibraryclass(?:es|members)')) + ')', re.S)

annotations = [f'Runtime{v}isible{on}Annotations' for v in ('V', 'Inv') for on in ('', 'Parameter', 'Type')]
# The two lists hold every attribute of a class file (JVMS 4.7) except SourceFile and
# LineNumberTable. R8 writes the same lines and file names without those when it renames nothing.
attributes = ['Signature', 'InnerClasses', 'EnclosingMethod', 'Exceptions', 'MethodParameters', 'AnnotationDefault', *annotations,
              'PermittedSubclasses', 'Record', 'NestHost', 'NestMembers', 'Deprecated', 'Synthetic', 'BootstrapMethods',
              'ConstantValue', 'Code', 'Module', 'ModulePackages', 'ModuleMainClass']
other_attributes = ['SourceDebugExtension', 'LocalVariableTable', 'LocalVariableTypeTable', 'StackMapTable']

def attribute(name):
    """The attributes that a name or a pattern selects, or None if a library cannot keep one of them."""
    if name in ('*Annotation*', *attributes):
        return name
    return None if fnmatch.filter(other_attributes, name) else ','.join(fnmatch.filter(attributes, name))

def consumer(source, data):
    try:
        lines = data.decode('utf-8-sig').splitlines()
    except UnicodeError:
        refuse(source, 'invalid consumer rules', 'Supply UTF-8 text')
        return [], []
    text = '\n'.join(line.partition('#')[0] for line in lines)
    result = []
    omitted = []
    condition = None
    # R8 accepts multiple options per line. Never pass an unparsed option or
    # an @file include to the compiler, including after a closing brace.
    # It reads a hyphen after a part of a name, or after another hyphen there, as more of that name.
    part = r'(?:[^{}-]|(?<=[\w$*?>.-])-)*'
    for match in re.finditer(rf'{specific}{part}(?:\{{[^{{}}]*\}})?|-?(?:[^-]|(?<=[\w$*?>.-])-)+|-', text):
        rule = match[0].strip()
        if not rule:
            continue
        number = text.count('\n', 0, match.start() + match[0].index(rule)) + 1
        line = f'{source}:{number}'
        valid = class_rule.fullmatch(rule)
        if valid and (not condition or rule.startswith('-keep')):
            if rule.startswith('-if'):
                condition = valid.groups()
                origin = line
            else:
                result.append((*valid.groups(), condition, number))
                condition = None
            continue
        if not condition and spare.fullmatch(rule):
            # An assumption reaches subclasses and superclasses outside the library, too.
            omitted.append(line + ' ' + rule.split()[0])
            continue
        filters = re.fullmatch(r'(-dont(?:warn|note))(?:\s+([\w$.*?-]+(?:\s*,\s*[\w$.*?-]+)*))?', rule)
        kept = re.fullmatch(r'-keepattributes\s+([\w*]+(?:\s*,\s*[\w*]+)*)', rule)
        kept = kept and {name: attribute(name) for name in re.findall(r'[\w*]+', kept[1])}
        if not condition and filters:
            # These filters name missing types, which have no program class owner. An entry that
            # names nothing stands for the classes of the library, which are known at the end.
            entries = re.split(r'\s*,\s*', filters[2] or '')
            named = [name for name in entries if re.search(r'[\w$]', name)]
            if named:
                result.append((filters[1] + ' ' + ','.join(named), '', None, number))
            if len(named) < len(entries):
                result.append((filters[1], '', None, number))
        elif not condition and kept and None not in kept.values():
            names = ','.join(filter(None, kept.values()))
            if 'EnclosingMethod' in names and 'InnerClasses' not in names:
                # R8 needs both. Libraries count on Android's default rules for the second one.
                names += ',InnerClasses'
            if names:
                result.append(('-keepattributes ' + names, '', None, number))
            if '' in kept.values():
                idle = [name for name in kept if not kept[name]]
                omitted.append(f"{line} -keepattributes {','.join(idle)}")
        else:
            unsupported = ','.join(name for name in kept or () if kept[name] is None)
            refuse(line, f'unsupported consumer rule {rule.split()[0]} {unsupported}'.rstrip(), 'Remove it or use a library-scoped keep rule')
            condition = None
            for i, extra in enumerate(rule.splitlines()[1:], 1):
                if extra.lstrip().startswith('@'):
                    refuse(f'{source}:{number + i}',
                           'unsupported consumer rule ' + extra.strip(), 'Remove the file include')
    if condition:
        refuse(origin, 'unpaired -if', 'Follow it with a keep rule')
    return result, omitted

def read_text(z, entry):
    """The bytes of an entry that this script parses.

    A small archive can hold a very large entry and declare a false size for it. A refusal ends the
    reading of the archive, as damaged data does.
    """
    limit = 1 << 20
    if entry.file_size > limit:
        raise ValueError(f'{entry.filename} is {entry.file_size} bytes, more than the limit of 1 MiB')
    # Some versions of zipfile unpack data of other methods whole, whatever the limit of the read.
    if entry.compress_type not in (zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED):
        raise ValueError(f'{entry.filename} has the compression method {entry.compress_type}, which Java cannot read')
    with z.open(entry) as f:
        # Without a limit, zipfile unpacks all the data before it compares the size.
        return f.read(limit)

rule_dirs = ('META-INF/proguard/', 'META-INF/com.android.tools/')
service_dir = 'META-INF/services/'
binary = re.compile(r'[a-zA-Z_$][\w$]*(?:\.[a-zA-Z_$][\w$]*)*')

def add_rules(source, data, jars):
    directives, omitted = consumer(source, data)
    if directives or omitted:
        rules.append(dict(source=source, scope=jars, directives=directives, omitted=omitted))

def targeted_rule(source, name):
    number = r'(\d+(?:\.\d+)*)'
    tag = re.fullmatch(rf'r8(?:-from-{number})?(?:-upto-{number})?', name)
    if not tag:
        if name.startswith('r8'):
            refuse(source, 'invalid R8 version folder', 'Name it r8, r8-from-<version> or r8-upto-<version>')
        return False
    if name == 'r8':
        return True
    if not version:
        jar = Path(os.environ.get('R8_JAR') or '/Applications/Android Studio.app/Contents/plugins/android/lib/r8.jar')
        if not jar.is_file():
            default = 'Library/Android/sdk' if sys.platform == 'darwin' else 'Android/Sdk'
            sdk = os.environ.get('ANDROID_HOME') or os.environ.get('ANDROID_SDK_ROOT')
            jar = Path(sdk or Path.home() / default) / 'cmdline-tools/latest/lib/r8.jar'
        found = None
        if jar.is_file():
            try:
                tool = subprocess.run(['java', '-cp', jar, 'com.android.tools.r8.R8', '--version'], capture_output=True)
                found = re.search(rb'R8 (\d+\.\d+\.\d+)', tool.stdout)
            except OSError:
                pass
            if not found:
                refuse(str(jar), 'cannot read the version of R8', 'Install a JDK or set R8_JAR to a valid R8')
        # Without R8 nothing shrinks. Every command then reads the rules for the newest one.
        version.extend(map(int, found[1].split(b'.')) if found else [float('inf')])
    low, high = tag.groups()
    return ((not low or version >= list(map(int, low.split('.'))))
            and (not high or version < list(map(int, high.split('.')))))

def open_bind(source, data, car):
    """Clear ACC_FINAL only on the binding methods the host overrides (JVMS 4.1 and 4.6)."""
    names = {}
    at = 10
    def number(offset, size=2):
        if offset + size > len(data):
            raise ValueError
        return int.from_bytes(data[offset:offset + size], 'big')

    required = {(b'onBind', b'(Landroid/content/Intent;)Landroid/os/IBinder;')}
    if car:
        required.add((b'onUnbind', b'(Landroid/content/Intent;)Z'))
    data = bytearray(data)
    try:
        indexes = iter(range(1, number(8)))
        for i in indexes:
            tag = number(at, 1)
            at += 1
            if tag == 1:
                size = number(at)
                names[i] = bytes(data[at + 2:at + 2 + size])
                at += 2 + size
            else:
                at += {3:4, 4:4, 5:8, 6:8, 7:2, 8:2, 9:4, 10:4, 11:4, 12:4,
                       15:3, 16:2, 17:4, 18:4, 19:2, 20:2}[tag]
                if tag in (5, 6):
                    next(indexes)
        at += 8 + 2 * number(at + 6)
        for methods in (False, True):
            count = number(at)
            at += 2
            for _ in range(count):
                if methods:
                    method = names[number(at + 2)], names[number(at + 4)]
                    if method in required and number(at) & 0x0409 == 1:
                        data[at + 1] &= ~0x10
                        required.remove(method)
                attributes = number(at + 6)
                at += 8
                for _ in range(attributes):
                    at += 6 + number(at + 2, 4)
        number(at)
        if required:
            refuse(source, 'missing public ' + min(required)[0].decode(), 'Use androidx.car.app:app 1.7.0 or 1.8.0' if car else 'Use play-services-wearable 19.0.0')
    except (ValueError, KeyError, StopIteration):
        refuse(source, 'truncated or invalid class', 'Supply a complete Car App Library' if car else 'Supply a complete Wear library')
    return data

version = []
def metadata(z, source, jars):
    legacy = []
    targeted = []
    for e in z.infolist():
        n = e.filename
        if e.is_dir():
            continue
        if n.startswith(rule_dirs):
            if n.startswith(rule_dirs[0]):
                legacy.append(e)
            elif targeted_rule(source + '!/' + n, n.split('/')[2]):
                targeted.append(e)
        if n.startswith(service_dir):
            interface = n[len(service_dir):]
            member = source + '!/' + n
            if not binary.fullmatch(interface):
                refuse(member, 'invalid service name', 'Use a Java binary name')
                continue
            try:
                lines = read_text(z, e).decode().splitlines()
            except UnicodeError:
                refuse(member, 'invalid service descriptor', 'Supply UTF-8 text')
                continue
            for i, line in enumerate(lines, 1):
                name = line.partition('#')[0].strip()
                if not name:
                    continue
                if not binary.fullmatch(name):
                    refuse(f'{member}:{i}', 'invalid provider name', 'Use a Java binary name')
                else:
                    services.setdefault(interface, []).append(name)
                    origins[interface] = member
                    origins[name] = member
    for entry in targeted or legacy:
        add_rules(source + '!/' + entry.filename, read_text(z, entry), jars)

def notice(source, text):
    digest = hashlib.sha256(text).hexdigest()
    entry = scratch / digest
    if not entry.exists():
        notices.append(digest)
        with entry.open('xb') as f:
            f.writelines((source.encode(), b'\n', text, b'\n'))

# javac compiles this library's R class in its package (JLS 3.9).
reserved = '''abstract assert boolean break byte case catch char class const continue default do double else enum
extends final finally float for goto if implements import instanceof int interface long native new package private
protected public return short static strictfp super switch synchronized this throw throws transient try void volatile
while true false null _'''.split()

def resources(z, source, digest, xml, jars):
    entries = [e for e in z.infolist() if e.filename.startswith('res/') and not e.is_dir()]
    if not entries:
        return
    try:
        namespace = ET.fromstring(xml).get('package', '')
    except (ET.ParseError, ValueError, LookupError):
        return
    if (not re.fullmatch(r'[a-zA-Z_][a-zA-Z0-9_]*(?:[.][a-zA-Z_][a-zA-Z0-9_]*)+',namespace)
            or not set(reserved).isdisjoint(namespace.split('.'))):
        found = f'package {namespace!r}' if namespace else 'no package'
        refuse(source + '!/AndroidManifest.xml', 'expected an Android library package, found ' + found,
               'Set a qualified package name without Java keywords')
    pins.append(dict(key=namespace, digest=digest, via=source))
    # AAPT2 generates this library's R classes after staging.
    jars['res'] = digest
    classes[digest] = []
    base = out and out / '.resources' / digest
    extract = base and not base.exists() and not refusals
    for e in entries:
        name = e.filename
        if not (re.fullmatch(r'res/(?:values|anim|animator|color|drawable|font|interpolator|layout|menu|mipmap|navigation|raw|transition)(?:-[a-zA-Z0-9_+-]+)?/[a-zA-Z0-9_+-]+(?:[.]9)?[.](?:xml|png|jpg|jpeg|webp|gif|ttf|otf|json|txt|ogg|wav|mp3)', name)
                or re.fullmatch(r'res/xml(?:-[a-zA-Z0-9_+-]+)?/[a-zA-Z0-9_+-]+[.]xml', name)
                or re.fullmatch(r'res/raw(?:-[a-zA-Z0-9_+-]+)?/[a-zA-Z0-9_]+(?:[.](?:binarypb|glsl))?', name)):
            refuse(source + '!/' + name, 'unsupported Android resource path', 'Use a library with supported resource paths')
            continue
        if not extract:
            continue
        target = base / name
        target.parent.mkdir(parents=True, exist_ok=True)
        with target.open('xb') as f:
            f.write(z.read(e))

def library(source, data, via, module=None, version=None, digest=None, product=False):
    jars = {}
    digest = digest or hashlib.sha256(data).hexdigest()
    artifacts.append(dict(path=source, module=module, version=version, via=via,
                          digest=digest, jars=jars))
    stage(source, data, jars, digest, product or module)
    return jars

# Archives repeat a library for each ABI. An app has the arm64-v8a one.
def native(source, entry, data):
    name = entry.rpartition('/')[2]
    if not re.fullmatch(r'jni/arm64-v8a/lib[\w.+-]+\.so', entry, re.ASCII) or name.lower().startswith('libexact_'):
        return refuse(source + '!/' + entry, 'unsupported native library name', 'Use a library with files named jni/arm64-v8a/lib<name>.so. The prefix libexact_ is reserved')
    owner = artifacts[-1]
    key = f"{owner['module']}:{owner['version']}" if owner['module'] else owner['via']
    natives.append(dict(source=source + '!/' + entry, owner=key, entry=entry, digest=hashlib.sha256(data).hexdigest()))
    target = out and out / 'jni' / name
    if target and not target.exists():
        target.parent.mkdir(exist_ok=True)
        target.write_bytes(data)

def asset(source, entry, data):
    digest = hashlib.sha256(data).hexdigest()
    assets.append(dict(source=source + '!/' + entry, entry=entry, digest=digest))
    if scratch:
        (scratch / ('asset-' + digest)).write_bytes(data)

def stage(source, data, jars, digest=None, product=False, member=None):
    if not member and Path(source).suffix not in ('.jar', '.aar'):
        return refuse(source, 'unsupported Android runtime artifact', 'Supply a JAR or AAR')
    try:
        archive = zipfile.ZipFile(io.BytesIO(data))
    except (zipfile.BadZipFile, ValueError) as error:
        return refuse(source, str(error), 'Supply a valid JAR or AAR')
    try:
        with archive as z:
            extract(z, source, data, jars, digest, product, member)
    except (zipfile.BadZipFile, RuntimeError, zlib.error, EOFError, ValueError) as error:
        refuse(source, str(error), 'Supply a valid JAR or AAR')

def extract(z, source, data, jars, digest, product, member):
    names = z.namelist()
    metadata(z, source, jars)
    if source.endswith('.jar'):
        # R8 reads an extension in any case.
        definitions = sorted(n[:-6].replace('/', '.') for n in names
                             if n.lower().endswith('.class') and n != 'module-info.class'
                             and not n.startswith('META-INF/'))
        if not definitions:
            used = member and names or any(n.startswith(rule_dirs + (service_dir,)) for n in names)
            if (product or used) and all(n.startswith('META-INF/') for n in names):
                return
            return refuse(source, 'expected a compiled Android library', 'Supply a JAR with compiled classes')
        digest = digest or hashlib.sha256(data).hexdigest()
        jars[member or source] = digest
        classes[digest] = definitions
        car = 'androidx/car/app/CarAppService.class'
        wear = 'com/google/android/gms/wearable/WearableListenerService.class'
        opened = {}
        for kind, entry in [('car', car), ('wear', wear)]:
            if kind in bindings.split(',') and entry in names:
                opened[entry] = open_bind(source + "!/" + entry, z.read(entry), entry == car)
        if not out or digest == host:
            return
        target = out / (digest+'.jar')
        if not target.exists():
            # Another reader could find other entries in the original bytes. R8 also finds
            # embedded options by itself, and only the resolved ones may reach it.
            with zipfile.ZipFile(target, 'x') as jar:
                for name, entry in {e.filename: e for e in z.infolist()}.items():
                    if not name.startswith(rule_dirs + (service_dir,)):
                        code = opened[name] if name in opened else z.read(entry)
                        jar.writestr(entry, code, zipfile.ZIP_STORED)
        return
    if len(names) != len(set(names)) or 'AndroidManifest.xml' not in names:
        refuse(source, 'expected unique Android library entries and manifest', 'Supply a valid AAR with AndroidManifest.xml')
    else:
        xml = read_text(z, z.getinfo('AndroidManifest.xml'))
        manifests.append((source + '!/AndroidManifest.xml', list(xml), digest))
        resources(z, source, digest, xml, jars)
    declared = {}
    abis = {e.filename.split('/')[1] for e in z.infolist() if e.file_size and e.filename.startswith('jni/') and e.filename.endswith('.so')}
    if abis and 'arm64-v8a' not in abis:
        refuse(source, 'no native library for arm64-v8a, only ' + ', '.join(sorted(abis)), 'Use a library that supports 64-bit Arm')
    for entry in z.infolist():
        n = entry.filename
        if n.startswith('assets/') and not entry.is_dir():
            # Android's packager drops hidden files and folders.
            if not re.search(r'/\.[^./]', n):
                asset(source, n, z.read(entry))
            continue
        if entry.is_dir() or n.startswith(('META-INF/', 'res/')) or not entry.file_size:
            continue
        # Prefab files are for the C++ builds of other libraries.
        if n.startswith(('prefab/', 'jni/')) and not n.startswith('jni/arm64-v8a/'):
            continue
        # The JSON file only tells where each license starts in the text.
        if n in ('AndroidManifest.xml', 'R.txt', 'public.txt', 'lint.jar', 'annotations.zip', 'third_party_licenses.json'):
            continue
        # Installation profiles, layout inspection and configuration for a shrinker other than R8.
        if n in ('baseline-prof.txt', 'inspector.jar', 'dexguard.txt'):
            continue
        member = source + '!/' + n
        if n == 'proguard.txt':
            add_rules(member, read_text(z, entry), jars)
        elif re.fullmatch(r'third_party_licenses\.txt|(?:LICENSE|NOTICE)(?:\.txt)?', n):
            if out:
                notice(source, z.read(entry))
        elif n == 'classes.jar' or n.startswith('libs/') and n.endswith('.jar'):
            stage(member, z.read(entry), jars, product=product, member=n)
        elif n.startswith('aidl/') and (names := parcelables(read_text(z, entry))):
            declared[member] = names
        elif n.startswith('jni/'):
            native(source, n, z.read(entry))
        else:
            kind = 'AIDL files that define an interface or fields' if n.startswith('aidl/') else 'this entry'
            refuse(member, 'unsupported Android library contribution', 'Use a library without ' + kind)
    compiled = {name for jar in jars.values() for name in classes[jar]}
    for member, names in declared.items():
        for name in names:
            if name not in compiled:
                refuse(member, f'no class {name} in this archive', 'Use a library that includes the classes of its AIDL files')

def parcelables(data):
    """The classes that an AIDL file declares as parcelable, if it declares nothing else.

    Such a file only helps to compile other AIDL files, and the build compiles none.
    """
    text = re.sub(r'//[^\n]*|/\*.*?\*/', ' ', data.decode('utf-8', 'replace'), flags=re.S)
    file = re.fullmatch(r'\s*package\s+([\w.]+)\s*;((?:\s*(?:@\w+\s+)*parcelable\s+[\w.]+\s*;)+)\s*', text)
    return file and [f'{file[1]}.{name.replace(".", "$")}' for name in re.findall(r'parcelable\s+([\w.]+)', file[2])]

def locked(graph):
    root = ET.parse(scratch/'SDK/gradle/verification-metadata.xml')
    if root.findtext('{*}configuration/{*}verify-metadata') != 'true' or root.find('{*}configuration/{*}trusted-artifacts/{*}trust') is not None:
        raise ValueError('enable verification of all Android SDK dependency metadata')
    hashes = {}
    metadata = set()
    for c in root.findall('{*}components/{*}component'):
        key = (c.get('group') + ':' + c.get('name'), c.get('version'))
        for artifact in c.findall('{*}artifact'):
            name = artifact.get('name')
            digest = artifact.find('{*}sha256')
            if digest is None:
                continue
            hashes[key, name] = digest.get('value')
            if name.endswith(('.module','.pom')):
                metadata.add(key)
    for dep in graph['dependencies']:
        path = Path(dep['file'])
        data = path.read_bytes()
        digest = hashlib.sha256(data).hexdigest()
        key = (dep['module'], dep['version'])
        if key not in metadata or hashes.get((key, path.name)) != digest:
            raise ValueError('expected locked SHA-256 for metadata and binary of ' + dep['via'])
        if dep['module'] == kotlin and not host:
            raise ValueError(dep['via'] + ' requires KOTLIN_STDLIB. Supply the host runtime.')
        library(path.name, data, dep['via'], *key, digest=digest)
    product = Path(graph['product'])
    library(product.name, product.read_bytes(), 'android/SDK/' + product.name, product=True)

def reach(key, edges):
    found = set()
    pending = [key]
    while pending:
        key = pending.pop()
        if key not in found:
            found.add(key)
            pending.extend(edges.get(key, []))
    return found

runtime = os.environ.get('KOTLIN_STDLIB')
if out and runtime and not host:
    if not Path(runtime).is_file():
        sys.exit('Missing kotlin-stdlib.jar. Install Kotlin or set KOTLIN_STDLIB to the host runtime JAR.')
    data = Path(runtime).read_bytes()
    host = hashlib.sha256(data).hexdigest()
    with zipfile.ZipFile(io.BytesIO(data)) as jar:
        manifest = jar.read('META-INF/MANIFEST.MF').decode()
        kotlin_version = re.search(r'^Implementation-Version: (\S+)', manifest, re.M)
    library('kotlin-stdlib.jar', data, 'KOTLIN_STDLIB', kotlin,
            kotlin_version.group(1).split('-release-')[0] if kotlin_version else 'unknown', digest=host)
for path in map(Path, sys.argv[5:]):
    if path.name == 'AndroidManifest.xml':
        manifests.append((path.name, list(path.read_bytes()), None))
    else:
        library(path.name, path.read_bytes(), 'android/' + path.name)
uses = {}
if scratch and (scratch/'graph.json').is_file():
    graph = json.loads((scratch/'graph.json').read_text())
    locked(graph)
    uses = graph['edges']
users = {}
for user, used in uses.items():
    for key in used:
        users.setdefault(key, []).append(user)
# A rule reaches what its library depends on and what depends on it. The SDK product uses every
# library of its project. An archive beside it names no dependencies, so it counts as using all.
owners = {id(a['jars']): a['module'] for a in artifacts}
for rule in rules:
    # R8 also takes the class that refers to a missing one. The rest of the app still reports its own.
    # It reads a hyphen right after the option as the next option, so no such class can be named here.
    own = ','.join(sorted({name for digest in rule['scope'].values() for name in classes[digest] if name[0] != '-'}))
    for i, (head, *_, line) in reversed(list(enumerate(rule['directives']))):
        if head in ('-dontwarn', '-dontnote'):
            if own:
                rule['directives'][i] = (head + ' ' + own, '', None, line)
            else:
                del rule['directives'][i]
                rule['omitted'].append(f"{rule['source']}:{line} {head}")
    key = owners[id(rule['scope'])]
    near = key and reach(key, uses) | reach(key, users)
    digests = {d for a in artifacts if not (near and a['module']) or a['module'] in near for d in a['jars'].values()}
    rule['scope'] = sorted(digests if near else digests | ({host} - {''}))
print(json.dumps(dict(manifests=manifests, refusals=refusals, pins=pins, notices=notices, natives=natives, assets=assets,
                      runtime=dict(artifacts=artifacts, classes=classes, rules=rules, services=services, origins=origins))))
"#;

#[cfg(test)]
mod tests;
