mod approvals;
mod native;
use super::resources::Resources;
use crate::Result;
use approvals::{Approvals, APP};
use exact_module_schema::local::{self, kotlin_package};
use exact_module_schema::{BundleContribution, ModuleSchema};
use serde::{Deserialize, Serialize};
use sha2::Digest;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::Path;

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
    #[serde(skip)]
    natives: BTreeMap<String, String>,
    #[serde(skip_serializing)]
    origins: BTreeMap<String, String>,
}

#[derive(Deserialize, Serialize)]
struct Rules {
    source: String,
    scope: Vec<String>,
    /// An option with its class kind, the classes, the same two of its `-if`, and the line.
    directives: Vec<(String, String, Option<(String, String)>, u32)>,
    /// The assumptions, which no build applies.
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
        if self.rules.is_empty() {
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
        let receipt = super::Receipt(digest, required, omitted, self.natives.clone());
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
                "service interface" | "service provider" | "module service"
            ) {
                errors.push(format!("Missing Android {kind} {name}. Supply its class in a selected library or remove its declaration."));
            }
            keep.push_str(&format!("-keep class {name} {{ public <init>(); }}\n"));
        };
        for item in selected {
            match item {
                BundleContribution::AndroidActivity { name, .. } => retain("activity", name),
                BundleContribution::AndroidApplication { attribute, value }
                    if attribute == "appComponentFactory" =>
                {
                    retain("component factory", value);
                }
                BundleContribution::AndroidComponent(c)
                    if !matches!(c.element.as_str(), "activity-alias" | "permission") =>
                {
                    // The class of a module's own service is compiled later, with the release class.
                    let own = approvals::module_service(c);
                    retain(if own { "module service" } else { &c.element }, &c.name);
                    if c.element == "provider" && c.name == approvals::STARTUP {
                        for (name, value) in &c.metadata {
                            if value == "androidx.startup" {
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

/// The release class. It creates each service of a module, so the compiler checks their classes.
pub(super) fn release_source(marker: &str, selected: &[BundleContribution]) -> String {
    let services: Vec<_> = selected
        .iter()
        .filter_map(|item| match item {
            BundleContribution::AndroidComponent(c) if approvals::module_service(c) => {
                Some(format!("`{}`()", c.name.replace(['.', '$'], "`.`")))
            }
            _ => None,
        })
        .collect();
    let mut source = format!("package exact.android.app\n\ninternal class {marker}");
    if !services.is_empty() {
        let services = services.join(", ");
        source.push_str(&format!(
            " {{\n    fun services() = listOf<android.app.Service>({services})\n}}"
        ));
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
}

#[derive(Default)]
pub(super) struct Libraries {
    approvals: Approvals,
    natives: native::Natives,
    pub(super) runtime: Runtime,
    pins: BTreeMap<String, Pin>,
    seen_notices: BTreeSet<String>,
    pub(super) notices: Vec<u8>,
    pub(super) resources: Resources,
    pub(super) refusals: Vec<String>,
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

    pub(super) fn for_app(app: &Path, routes: &BTreeMap<String, String>) -> Result<Self> {
        let mut libs = Self {
            natives: native::Natives::for_app(app)?,
            ..Self::default()
        };
        if let Some(xml) = local::android_manifest(app)? {
            libs.approvals.protocols.extend(routes.keys().cloned());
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

    pub(super) fn publish(
        &mut self,
        dir: &Path,
        permissions: BTreeSet<String>,
        playback: bool,
    ) -> Result<(Vec<BundleContribution>, Option<String>)> {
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
        let package = self
            .approvals
            .has_components()
            .then(crate::hybrid_verify::build_package);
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
        let id = &schema.package_id;
        let android = module.join("android");
        let sdk = android.join("SDK");
        let inputs = local::inputs(app, id)?;
        let artifact = |ext: &std::ffi::OsStr| ext != "kt";
        let artifacts: Vec<_> = inputs
            .iter()
            .filter(|p| p.parent() == Some(&android) && p.extension().is_some_and(artifact))
            .collect();
        let has_sdk = inputs.iter().any(|p| p.starts_with(&sdk));
        self.approvals.pending_sdk |= has_sdk && out.is_none();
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
                super::gradle::resolve(&sdk, &inputs, work).map_err(|e| format!("{id}: {e}"))?;
            }
            let mut stage = std::process::Command::new("python3");
            stage
                .args(["-I", "-c", STAGE])
                .arg(work)
                .arg(KOTLIN)
                .arg(self.pins.get(KOTLIN).map_or("", |p| &p.digest))
                .args(artifacts);
            let bytes = super::output(&mut stage, id)?;
            result = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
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
        local::android_permissions(app, schema, &requests)
    }
}

type Requests = BTreeSet<(String, String)>;

type Manifest = (String, Vec<u8>, Option<String>);

const ANDROID: &str = "http://schemas.android.com/apk/res/android";

const TTS: &str = "android.intent.action.TTS_SERVICE";

fn tts_query(intent: roxmltree::Node) -> bool {
    let Some(action) = intent.first_element_child() else {
        return false;
    };
    intent.tag_name() == "intent".into()
        && intent.attributes().len() == 0
        && action.tag_name() == "action".into()
        && action.next_sibling_element().is_none()
        && action.first_element_child().is_none()
        && action.attributes().len() == 1
        && action.attribute((ANDROID, "name")) == Some(TTS)
}

fn manifest(
    input: Manifest,
    api: u32,
    requests: &mut Requests,
    errors: &mut Vec<String>,
    approvals: &mut Approvals,
) {
    let (source, data, archive) = input;
    let mut refuse = |message: &str| {
        let line = format!("{source}: {message}");
        let unsafe_text = line.contains(char::is_control);
        errors.push(if unsafe_text {
            format!("{line:?}")
        } else {
            line
        });
    };
    let utf16 = |decode: fn([u8; 2]) -> u16| {
        let (units, tail) = data.as_chunks::<2>();
        let units = units.iter().copied().map(decode).collect::<Vec<_>>();
        String::from_utf16(&units).ok().filter(|_| tail.is_empty())
    };
    let text = match data.as_slice() {
        [0xff, 0xfe, ..] | [b'<', 0, ..] => utf16(u16::from_le_bytes),
        [0xfe, 0xff, ..] | [0, b'<', ..] => utf16(u16::from_be_bytes),
        _ => String::from_utf8(data).ok(),
    };
    let Some(text) = text else {
        return refuse("Invalid text encoding. Supply a valid Android manifest.");
    };
    let mut options = roxmltree::ParsingOptions::default();
    options.allow_dtd = true;
    let doc = match roxmltree::Document::parse_with_options(&text, options) {
        Ok(doc) => doc,
        Err(e) => return refuse(&format!("{e}. Supply a valid Android manifest.")),
    };
    let root = doc.root_element();
    if root.tag_name() != "manifest".into() {
        return refuse("expected a manifest root element. Supply a valid Android manifest.");
    }
    for attr in root.attributes() {
        let key = match (attr.namespace(), attr.name()) {
            (None, "package") | (Some(ANDROID), "versionCode" | "versionName") => continue,
            (Some(ns), name) => format!("{{{ns}}}{name}"),
            (None, name) => name.into(),
        };
        refuse(&format!(
            "unsupported Android manifest attribute {key}. Remove the attribute."
        ));
    }
    let mut check = |approvals: &mut Approvals, parent: &str, node: roxmltree::Node| {
        let mut origin = source.clone();
        if source == "AndroidManifest.xml" && !node.has_tag_name("uses-permission") {
            // The provider itself speaks, so its query needs no library approval.
            if parent == "queries/" && tts_query(node) {
                approvals
                    .selected
                    .insert(BundleContribution::AndroidQueryAction { name: TTS.into() });
                return Ok(());
            }
            let name = node.attribute((ANDROID, "name")).unwrap_or("");
            if parent != "application/" || !node.has_tag_name("service") {
                return Err(format!("unsupported Android contribution {parent}{:?} {name}. Remove this element from the module manifest (LLP 1172.008.003 D2–D3).", node.tag_name()));
            }
            origin = format!("modules/{}/android/{source}", approvals.module);
            let package = kotlin_package(&approvals.module).replace('`', "");
            if !name
                .strip_prefix(&package)
                .is_some_and(|class| class.starts_with('.'))
            {
                return Err(format!(
                    "Declare the service {name} in the module's package, as {package}.<Class> (LLP 1172.008.003 D2–D3)."
                ));
            }
        }
        approvals.element(&origin, archive.as_deref(), parent, node, requests)
    };
    for node in root.children().filter(roxmltree::Node::is_element) {
        let tag = node.tag_name();
        let attrs = node.attributes().len();
        let empty = node.first_element_child().is_none();
        match (tag.namespace(), tag.name()) {
            (None, "uses-sdk") if source != APP => {
                let min = node.attribute((ANDROID, "minSdkVersion"));
                let library = source.ends_with("!/AndroidManifest.xml");
                let target = library && node.has_attribute((ANDROID, "targetSdkVersion"));
                if !empty || attrs != usize::from(min.is_some()) + usize::from(target) {
                    refuse(if library {
                        "unsupported uses-sdk declaration. Keep only android:minSdkVersion and android:targetSdkVersion."
                    } else {
                        "unsupported uses-sdk declaration. Keep only android:minSdkVersion."
                    });
                }
                let raw = min.unwrap_or("1");
                let value = raw.trim();
                let digits = value.trim_start_matches(['+', '-']);
                let number = value
                    .replace('_', "")
                    .parse::<i64>()
                    .ok()
                    .filter(|_| digits.split('_').all(|part| !part.is_empty()));
                match number {
                    None => refuse(&format!("invalid minSdkVersion {raw}. Use a literal API level.")),
                    Some(n) if n > i64::from(api) => refuse(&format!("requires API {n} but the app selects API {api}. Choose a compatible library or raise host.android.minSdkVersion if supported.")),
                    _ => {}
                }
            }
            (None, "application" | "queries") => {
                let parent = if tag.name() == "application" {
                    "application/"
                } else {
                    "queries/"
                };
                for attr in node.attributes() {
                    let known = attr.namespace() == Some(ANDROID)
                        && match attr.name() {
                            "supportsRtl" => attr.value() == "true",
                            "appComponentFactory" => approvals::component_name(attr.value()),
                            _ => false,
                        };
                    if parent == "application/" && source != "AndroidManifest.xml" && known {
                        if let Err(error) =
                            approvals.application(&source, attr.name(), attr.value())
                        {
                            refuse(&error);
                        }
                    } else {
                        refuse(&format!("unsupported Android contribution {tag:?}/{}. Remove this container attribute.", attr.name()));
                    }
                }
                if parent == "queries/" && empty {
                    refuse("Remove the empty queries element.");
                }
                for child in node.children().filter(roxmltree::Node::is_element) {
                    if let Err(error) = check(approvals, parent, child) {
                        refuse(&error);
                    }
                }
            }
            _ => {
                if let Err(error) = check(approvals, "", node) {
                    refuse(&error);
                }
            }
        }
    }
}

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
classes = {}
kotlin, host = sys.argv[2:4]
notices = []

def refuse(source, problem, remedy):
    line = f'{source}: {problem}. {remedy}.'
    refusals.append(line if line.isprintable() else repr(line))

# A rule consists of an optional condition and a class specification. The builder
# replaces the classes of both with the names that they match in the library's scope.
modifier = r'(?:allow(?:optimization|obfuscation|shrinking|accessmodification|repackage)|includecode|includedescriptorclasses)'
keep = r'-keep(?:names|classmembers|classmembernames|classeswithmembers|classeswithmembernames)?'
pattern = r'[\w$.*?<>]+'
kind = rf'(?:!?@{pattern}\s+|!?(?:public|final|abstract|synthetic)\s+)*!?(?:class|interface|@interface|enum)\s+'
spec = rf'!?{pattern}(?:\s*,\s*!?{pattern})*(?:\s+(?:extends|implements)\s+(?:@{pattern}\s+)?{pattern})?\s*(?:\{{[\w$.*?<>@!,;()\[\]\s%]*\}})?'
class_rule = re.compile(rf'((?:{keep}|-if)(?:\s*,\s*{modifier})*\s+{kind})({spec})')

annotations = [f'Runtime{v}isible{on}Annotations' for v in ('V', 'Inv') for on in ('', 'Parameter', 'Type')]
attributes = ['Signature', 'InnerClasses', 'EnclosingMethod', 'Exceptions', 'MethodParameters', 'AnnotationDefault', *annotations]
other_attributes = ['SourceFile', 'SourceDebugExtension', 'LineNumberTable', 'LocalVariableTable', 'LocalVariableTypeTable',
                    'StackMapTable', 'BootstrapMethods', 'PermittedSubclasses', 'Synthetic']

def attribute(name):
    """The attributes that a name or a pattern selects, or nothing if a library cannot keep one of them."""
    if name in ('*Annotation*', *attributes):
        return name
    return '' if fnmatch.filter(other_attributes, name) else ','.join(fnmatch.filter(attributes, name))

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
    for match in re.finditer(r'-(?:assume[a-z]+|identifiernamestring)\s[^{}-]*(?:\{[^{}]*\})?|-?(?:module-info|[^-])+|-', text):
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
        if rule.startswith(('-assume', '-identifiernamestring')) and not condition:
            # An assumption allows R8 to remove more, in subclasses and superclasses outside the
            # library too. The other renames classes in strings, and Exact never renames a class.
            omitted.append(line + ' ' + rule.split()[0])
            continue
        warning = r'(?:module-info|[\w$]+(?:\.[\w$*?]+)+)'
        kept = re.fullmatch(r'(-keepattributes\s+)([\w*]+(?:\s*,\s*[\w*]+)*)', rule)
        if not condition and re.fullmatch(rf'-dont(?:warn|note)\s+{warning}(?:\s*,\s*{warning})*', rule):
            # These filters name missing types, which have no program class owner.
            result.append((rule, '', None, number))
        elif not condition and kept and all(map(attribute, re.findall(r'[\w*]+', kept[2]))):
            names = re.sub(r'[\w*]+', lambda m: attribute(m[0]), kept[2])
            if 'EnclosingMethod' in names and 'InnerClasses' not in names:
                # R8 needs both. Libraries count on Android's default rules for the second one.
                names += ',InnerClasses'
            result.append((kept[1] + names, '', None, number))
        else:
            refuse(line, 'unsupported consumer rule ' + rule.split()[0], 'Remove it or use a library-scoped keep rule')
            condition = None
            for i, extra in enumerate(rule.splitlines()[1:], 1):
                if extra.lstrip().startswith('@'):
                    refuse(f'{source}:{number + i}',
                           'unsupported consumer rule ' + extra.strip(), 'Remove the file include')
    if condition:
        refuse(origin, 'unpaired -if', 'Follow it with a keep rule')
    return result, omitted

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
                lines = z.read(e).decode().splitlines()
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
        add_rules(source + '!/' + entry.filename, z.read(entry), jars)

def notice(source, text):
    digest = hashlib.sha256(text).hexdigest()
    entry = scratch / digest
    if not entry.exists():
        notices.append(digest)
        with entry.open('xb') as f:
            f.writelines((source.encode(), b'\n', text, b'\n'))

def resources(z, source, digest, xml, jars):
    entries = [e for e in z.infolist() if e.filename.startswith('res/') and not e.is_dir()]
    if not entries:
        return
    try:
        namespace = ET.fromstring(xml).get('package', '')
    except (ET.ParseError, ValueError, LookupError):
        return
    if not re.fullmatch(r'[a-zA-Z_][a-zA-Z0-9_]*(?:[.][a-zA-Z_][a-zA-Z0-9_]*)+',namespace):
        refuse(source + '!/AndroidManifest.xml', 'expected an Android library package', 'Set a qualified package name')
    pins.append(dict(key=namespace, digest=digest, via=source))
    # AAPT2 generates this library's R classes after staging.
    jars['res'] = digest
    classes[digest] = []
    base = out and out / '.resources' / digest
    extract = base and not base.exists() and not refusals
    for e in entries:
        name = e.filename
        if not (re.fullmatch(r'res/(?:values|anim|animator|color|drawable|font|interpolator|layout|menu|mipmap|navigation|raw|transition|xml)(?:-[a-zA-Z0-9_+-]+)?/[a-zA-Z0-9_+-]+(?:[.]9)?[.](?:xml|png|jpg|jpeg|webp|gif|ttf|otf|json|txt|ogg|wav|mp3)', name)
                or re.fullmatch(r'res/raw(?:-[a-zA-Z0-9_+-]+)?/[a-zA-Z0-9_]+(?:[.]binarypb)?', name)):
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
        if not out or digest == host:
            return
        target = out / (digest+'.jar')
        if not target.exists():
            # Another reader could find other entries in the original bytes. R8 also finds
            # embedded options by itself, and only the resolved ones may reach it.
            with zipfile.ZipFile(target, 'x') as jar:
                for name, entry in {e.filename: e for e in z.infolist()}.items():
                    if not name.startswith(rule_dirs + (service_dir,)):
                        jar.writestr(entry, z.read(entry), zipfile.ZIP_STORED)
        return
    if len(names) != len(set(names)) or 'AndroidManifest.xml' not in names:
        refuse(source, 'expected unique Android library entries and manifest', 'Supply a valid AAR with AndroidManifest.xml')
    else:
        xml = z.read('AndroidManifest.xml')
        manifests.append((source + '!/AndroidManifest.xml', list(xml), digest))
        resources(z, source, digest, xml, jars)
    declared = {}
    abis = {e.filename.split('/')[1] for e in z.infolist() if e.file_size and e.filename.startswith('jni/') and e.filename.endswith('.so')}
    if abis and 'arm64-v8a' not in abis:
        refuse(source, 'no native library for arm64-v8a, only ' + ', '.join(sorted(abis)), 'Use a library that supports 64-bit Arm')
    for entry in z.infolist():
        n = entry.filename
        if entry.is_dir() or n.startswith(('META-INF/', 'res/')) or not entry.file_size:
            continue
        # Prefab files are for the C++ builds of other libraries.
        if n.startswith(('prefab/', 'jni/')) and not n.startswith('jni/arm64-v8a/'):
            continue
        # The JSON file only tells where each license starts in the text.
        if n in ('AndroidManifest.xml', 'R.txt', 'public.txt', 'lint.jar', 'annotations.zip', 'third_party_licenses.json'):
            continue
        # Hints for the compiler at installation, and code for the layout inspector.
        if n in ('baseline-prof.txt', 'inspector.jar'):
            continue
        member = source + '!/' + n
        if n == 'proguard.txt':
            add_rules(member, z.read(entry), jars)
        elif n == 'third_party_licenses.txt':
            if out:
                notice(source, z.read(entry))
        elif n == 'classes.jar' or n.startswith('libs/') and n.endswith('.jar'):
            stage(member, z.read(entry), jars, product=product, member=n)
        elif n.startswith('aidl/') and (names := parcelables(z.read(entry))):
            declared[member] = names
        elif n.startswith('jni/'):
            native(source, n, z.read(entry))
        else:
            kind = {
                'assets': 'embedded assets',
                'aidl': 'AIDL files that define an interface or fields'
            }.get(n.split('/')[0], 'this entry')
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
for path in map(Path, sys.argv[4:]):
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
    key = owners[id(rule['scope'])]
    near = key and reach(key, uses) | reach(key, users)
    digests = {d for a in artifacts if not (near and a['module']) or a['module'] in near for d in a['jars'].values()}
    rule['scope'] = sorted(digests if near else digests | ({host} - {''}))
print(json.dumps(dict(manifests=manifests, refusals=refusals, pins=pins, notices=notices, natives=natives,
                      runtime=dict(artifacts=artifacts, classes=classes, rules=rules, services=services, origins=origins))))
"#;

#[cfg(test)]
mod tests;
