//! Compiled iOS extensions bring their own executable, plist and resources.
use super::*;
use exact_apple_stamp::fs_confined::{join_confined, read_no_follow, write_file_mode};
use exact_apple_stamp::plist::apfs_fold;
use exact_apple_stamp::{
    plist::{self as signing, Entitlements, PlistOptions},
    SdkTarget,
};
use exact_module_schema::{local::IosBundles, BundleContribution, GrantSpec};
use exact_toolchain_api::macho;
use plist::Value;
use serde_json::{json, Value as Json};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

fn plain_files(path: &Path, output: Option<&Path>, hash: &mut Sha256) -> Result<()> {
    let mut entries = fs::read_dir(path)?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = entry.file_name();
        let bytes = name.as_encoded_bytes();
        hash.update((bytes.len() as u64).to_be_bytes());
        hash.update(bytes);
        let kind = entry.file_type()?;
        let to = output.map(|dir| dir.join(entry.file_name()));
        if kind.is_dir() {
            if let Some(dir) = &to {
                fs::create_dir(dir)?;
            }
            hash.update(b"d");
            plain_files(&entry.path(), to.as_deref(), hash)?;
            hash.update(0u64.to_be_bytes());
        } else if kind.is_file() {
            if let Some(file) = to {
                let bytes = read_no_follow(&entry.path()).map_err(|e| e.to_string())?;
                let executable = macho::executable_bit(&entry.metadata()?);
                hash.update([u8::from(executable)]);
                hash.update((bytes.len() as u64).to_be_bytes());
                hash.update(&bytes);
                write_file_mode(&file, &bytes, executable).map_err(|e| e.to_string())?;
            }
        } else {
            return Err(format!(
                "Supply regular files and directories only. Replace {}.",
                entry.path().display()
            )
            .into());
        }
    }
    Ok(())
}

#[derive(Debug)]
pub struct Compiled {
    root: PathBuf,
    name: String,
    pub(super) path: PathBuf,
    pub(super) id: String,
    pub(super) executable: String,
    info: Value,
    binary_digest: [u8; 32],
}

fn inspect(path: &Path, simulator: bool) -> Result<(String, String, Value, [u8; 32])> {
    plain_files(path, None, &mut Sha256::new())?;
    let bytes = read_no_follow(&path.join("Info.plist")).map_err(|e| e.to_string())?;
    let info = Value::from_reader(std::io::Cursor::new(bytes))
        .map_err(|e| format!("Supply a valid Info.plist. {e}"))?;
    let field = |key: &str| {
        key.split('.')
            .try_fold(&info, |dict, part| dict.as_dictionary()?.get(part))
            .and_then(Value::as_string)
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| format!("Set {key} in Info.plist."))
    };
    field("NSExtension.NSExtensionPointIdentifier")?;
    let id = field("CFBundleIdentifier")?;
    let executable = field("CFBundleExecutable")?;
    if Path::new(executable).file_name() != Some(executable.as_ref()) {
        return Err("Set CFBundleExecutable to a file name in the extension.".into());
    }
    let file = path.join(executable);
    let binary = read_no_follow(&file).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    if !macho::executable_bit(&fs::metadata(&file)?) {
        return Err(format!("Give {executable} execute permission.").into());
    }
    macho::verify_ios_extension(&binary, executable, simulator)
        .map_err(|error| error.to_string())?;
    Ok((
        id.to_owned(),
        executable.to_owned(),
        info,
        Sha256::digest(binary).into(),
    ))
}

/// A source check passes None to validate named IDs before their products exist.
/// Builds pass Some, even with no options, and must resolve every declaration.
pub fn check(
    root: &Path,
    manifest: &contract::Manifest,
    app: &str,
    simulator: bool,
    products: Option<&[String]>,
) -> Result<Vec<Compiled>> {
    let mut supplied = BTreeMap::new();
    for value in products.unwrap_or_default() {
        let (id, path) = value
            .split_once('=')
            .filter(|(id, path)| !id.is_empty() && Path::new(path).is_absolute())
            .ok_or_else(|| {
                Failure::check("Use --extension-product bundleId=/absolute/path/to/Product.appex.")
            })?;
        if supplied.insert(id, Path::new(path)).is_some() {
            return Err(Failure::check(format!(
                "Supply --extension-product for {id} only once."
            )));
        }
    }
    let mut compiled = Vec::new();
    let json = &manifest.json;
    let mut names = BTreeSet::new();
    let mut ids = BTreeSet::new();
    for (present, file, suffix) in [
        (
            actor::has_widget_bundle(manifest),
            widgets::EXTENSION,
            "widgets",
        ),
        (
            json.get("share_target").is_some(),
            share_target::EXTENSION,
            "share",
        ),
    ] {
        if present {
            names.insert(apfs_fold(file));
            ids.insert(format!("{app}.{suffix}").to_ascii_lowercase());
        }
    }
    if json.get("watch").is_some() {
        ids.insert(manifest.watch_bundle_id(app).to_ascii_lowercase());
    }
    let mut validate = |id: &str| -> std::result::Result<(), String> {
        if !id.starts_with(&format!("{app}."))
            || exact_apple_stamp::plist::validate_bundle_id(id).is_err()
        {
            return Err(format!(
                "Change CFBundleIdentifier {id} to a valid ID beginning with {app}."
            ));
        }
        if !ids.insert(id.to_ascii_lowercase()) {
            return Err(format!(
                "Another bundle uses {id}. Choose a unique CFBundleIdentifier."
            ));
        }
        Ok(())
    };
    let sdk = if simulator { "simulator" } else { "device" };
    for row in json["host"]["ios"]["extensions"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let expected = row["bundleId"].as_str();
        let (root, name) = if let Some(id) = expected {
            if products.is_none() {
                validate(id)
                    .map_err(|why| Failure::check(format!("host.ios.extensions: {why}")))?;
                continue;
            }
            let path = supplied.remove(id).ok_or_else(|| Failure::check(format!(
                "Supply --extension-product {id}=/absolute/path/to/Product.appex with exact build ios --sdk {sdk}. Use --plan to check it."
            )))?;
            let file = path.file_name().and_then(|s| s.to_str()).ok_or_else(|| {
                Failure::check("Name an .appex directory with --extension-product.")
            })?;
            (path.parent().unwrap(), file)
        } else {
            (
                root,
                row[sdk]
                    .as_str()
                    .ok_or_else(|| Failure::check(format!("Name the {sdk} extension product.")))?,
            )
        };
        let problem = |why: String| Failure::check(format!("host.ios.extensions: {name}: {why}"));
        let path = join_confined(root, name).map_err(|e| problem(e.to_string()))?;
        if path.extension().is_none_or(|ext| ext != "appex") || !path.is_dir() {
            return Err(problem("Name a compiled .appex folder.".into()));
        }
        let file = format!("PlugIns/{}", path.file_name().unwrap().to_string_lossy());
        if !names.insert(apfs_fold(&file)) {
            return Err(problem(format!(
                "Another extension uses {file}. Rename the product."
            )));
        }
        let (id, executable, info, binary_digest) =
            inspect(&path, simulator).map_err(|e| problem(e.to_string()))?;
        if let Some(required) = expected {
            if required != id {
                return Err(problem(format!("Expected CFBundleIdentifier {required}, found {id}. Supply the matching product.")));
            }
        }
        validate(&id).map_err(problem)?;
        compiled.push(Compiled {
            root: root.into(),
            name: name.into(),
            path: file.into(),
            id,
            executable,
            info,
            binary_digest,
        });
    }
    if let Some(id) = supplied.keys().next() {
        return Err(Failure::check(format!(
            "Declare {id} in host.ios.extensions or remove its --extension-product."
        )));
    }
    Ok(compiled)
}

fn named_ids(manifest: &contract::Manifest) -> impl Iterator<Item = &str> {
    manifest.json["host"]["ios"]["extensions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| row["bundleId"].as_str())
}

pub fn scoped_groups(manifest: &contract::Manifest) -> bool {
    manifest.json["host"]["ios"]["appGroups"]
        .as_array()
        .is_some_and(|entries| entries.iter().any(Json::is_object))
}

/// Retain the selection made by admission until the CLI has checked the watch app.
pub struct Bundles {
    pub(crate) modules: IosBundles,
    pub(crate) packages: native_views::local::Packages,
    sdk: SdkTarget,
    compiled: Vec<Compiled>,
    alarm: bool,
    bytecode_grants: Option<Vec<String>>,
    manifest: contract::Manifest,
}

#[derive(Serialize)]
struct Requirements {
    grants: BTreeSet<String>,
    entitlements: Json,
    info_plist: Json,
}

impl Bundles {
    pub fn new(
        manifest: &contract::Manifest,
        id: &str,
        sdk: SdkTarget,
        compiled: Vec<Compiled>,
        alarm: bool,
        plan: &exact_plan::Plan,
        origin: bool,
    ) -> Self {
        let source = manifest.clone().for_ios();
        let manifest = activities::for_plan(&source, plan, origin);
        let mut extensions: BTreeSet<_> = compiled.iter().map(|c| c.id.clone()).collect();
        extensions.extend(named_ids(&manifest).map(str::to_owned));
        if actor::has_widget_bundle(&manifest) || alarm {
            extensions.insert(format!("{id}.widgets"));
        }
        if manifest.json.get("share_target").is_some() {
            extensions.insert(format!("{id}.share"));
        }
        if manifest.json.get("watch").is_some() {
            extensions.insert(manifest.watch_bundle_id(id));
        }
        Self {
            modules: IosBundles {
                app_id: id.into(),
                extensions,
                requirements: vec![],
            },
            packages: Default::default(),
            sdk,
            compiled,
            alarm,
            bytecode_grants: None,
            manifest: match manifest {
                std::borrow::Cow::Borrowed(_) => source,
                std::borrow::Cow::Owned(m) => m,
            },
        }
    }

    /// Reuse the admitted module when a check compiles app.ts before reporting the bundles.
    pub fn check_module(
        &mut self,
        plan: &exact_plan::Plan,
        map: &contract::SourceMap,
        release: bool,
    ) -> std::result::Result<(), String> {
        let bytes = app_bytecode::resolve(map.compiled_app_root(), plan, map, !release, false)?;
        let lines = bytes
            .as_deref()
            .map(exact_js_ibex::grant_lines)
            .transpose()
            .map_err(|e| {
                format!("Cannot verify app.ibc ({e:?}). Recompile the app's TypeScript.")
            })?;
        self.bytecode_grants = Some(lines.unwrap_or_default());
        Ok(())
    }

    fn linked_plist(
        &self,
        root: &Path,
        plan: &exact_plan::Plan,
        versions: (String, String),
    ) -> Result<PlistOptions> {
        let manifest = &self.manifest;
        let names = publication::ProductNames::for_build(manifest, false)?;
        let mut opts = publication::plist_options(
            &self.modules.app_id,
            &names.product,
            draws_with_gpu(manifest, plan) || crate::selection::frame_timers(plan),
            signing::supports_multiple_scenes(plan),
            signing::collect_bundled_fonts(root, plan),
            manifest,
        )?
        .with_handoff(manifest, plan.publishes_handoff())
        .and_then(|o| o.with_languages(root, manifest))
        .map_err(|e| e.message)?
        .with_accent(plan);
        names.apply(&mut opts);
        (opts.short_version, opts.build_version) = versions;
        opts.minimum_os =
            signing::minimum_os(manifest, Some(signing::LINKED_MINIMUM)).map_err(|e| e.message)?;
        Ok(opts)
    }

    pub fn checked(
        mut self,
        map: &contract::SourceMap,
        plan: &exact_plan::Plan,
        watch: Option<&watch::Product>,
        account: bool,
        development: bool,
        overrides: signing::BundleOverrides<'_>,
    ) -> Result<Json> {
        let manifest = &self.manifest;
        let root = map.compiled_app_root();
        let id = &self.modules.app_id;
        let mut opts = if self.alarm {
            // Only the module SDK can build a countdown, even when the check names no pack.
            let sdk = exact_apple_stamp::host_manifest::SdkMetadata::default_for(self.sdk);
            PlistOptions::for_host(root, manifest, plan, overrides, &manifest.name, Some(sdk))
                .map_err(|e| e.message)?
                .with_module_link(manifest)
        } else {
            let versions = overrides.versions(manifest).map_err(|e| e.message)?;
            self.linked_plist(root, plan, versions)?
        };
        let activities = manifest.live_activities()?;
        if !activities.is_empty() {
            self.packages.show_activities(
                manifest.takes_activity_pushes(),
                activities.iter().any(|a| a.push && a.frequent),
            );
        }
        opts.live_activities |= manifest.json.get("controls").is_some();
        let private = account
            || keeps_secrets(root)
            || queries::ios(root, manifest, plan, map.collection_source().is_some())?
                .is_some_and(|q| q.keeps_secrets());
        let app = self
            .packages
            .ios_entitlements(manifest, id, self.sdk, development, private);
        self.report(map, plan, watch, account, development, &app, opts)
    }

    /// Only a development pack uses the stamper's plist and entitlement templates.
    pub fn for_host(
        compiled: &exact_apple_stamp::classify::ClassifiedCompiled,
        report: bool,
    ) -> Result<Option<Json>> {
        use exact_module_schema::{local, Target};
        let manifest = &compiled.manifest;
        let plan = &compiled.plan;
        let root = compiled.map.compiled_app_root();
        let mut bundles = Self::new(
            manifest,
            &compiled.plist.bundle_id,
            compiled.classification.sdk,
            vec![],
            compiled
                .classification
                .grants
                .iter()
                .any(|name| name == local::ALARMS),
            plan,
            compiled.map.collection_source().is_some(),
        );
        let requests = native_views::local::legacy_requests(plan, Target::Ios);
        bundles.packages = native_views::local::check_with_requests(
            plan,
            root,
            Target::Ios,
            requests,
            None,
            Some(&mut bundles.modules),
        )
        .map_err(|errors| errors[0].message.clone())?;
        if !report {
            return bundles.validate_groups().map(|()| None);
        }
        let mut opts = compiled.plist.clone();
        if compiled.classification.module_link {
            opts = opts.with_module_link(manifest);
        }
        bundles
            .report(
                &compiled.map,
                plan,
                None,
                false,
                true,
                &compiled.entitlements,
                opts,
            )
            .map(Some)
    }

    /// Validate a link without rendering plists or compiling the watch and app again.
    pub fn validate_groups(mut self) -> Result<()> {
        let app = Entitlements::new(
            &self.manifest,
            &self.modules.app_id,
            self.sdk,
            false,
            false,
            false,
        );
        self.signing(&app, false).map(drop)
    }

    fn signing(
        &mut self,
        app: &Entitlements,
        reads: bool,
    ) -> Result<BTreeMap<String, Entitlements>> {
        let manifest = &self.manifest;
        let id = app.bundle_id();
        let mut signing = BTreeMap::new();
        for extension in
            publication::declared_extensions(app, manifest, reads, &self.compiled, self.sdk)
                .into_values()
        {
            let e = extension.entitlements;
            signing.insert(e.bundle_id().to_owned(), e);
        }
        for id in named_ids(manifest) {
            signing
                .entry(id.to_owned())
                .or_insert_with(|| app.compiled_extension(manifest, id, self.sdk));
        }
        if self.alarm {
            signing.insert(format!("{id}.widgets"), app.alarm_extension(manifest));
        }
        if manifest.json.get("watch").is_some() {
            signing.insert(manifest.watch_bundle_id(id), app.watch_app(manifest));
        }
        signing.insert(id.into(), app.clone());
        for row in &self.modules.requirements {
            let id = &row.artifact_id;
            let e = signing
                .get(id)
                .ok_or_else(|| format!("No signing inputs for {id}."))?;
            for group in manifest.json["host"]["ios"]["appGroups"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|row| row["id"].as_str())
            {
                let granted = row.grants.contains(&GrantSpec::Capability {
                    name: format!("group:{group}/"),
                });
                let signed = e.application_groups.iter().any(|g| g == group);
                if granted != signed {
                    return Err(format!("{id} cannot use the requested scope of {group}. Choose a separate group for the module or change its extensions in host.ios.appGroups.").into());
                }
            }
        }
        Ok(signing)
    }

    fn report(
        mut self,
        map: &contract::SourceMap,
        plan: &exact_plan::Plan,
        watch: Option<&watch::Product>,
        account: bool,
        development: bool,
        app: &Entitlements,
        mut opts: PlistOptions,
    ) -> Result<Json> {
        let root = map.compiled_app_root();
        let mut missing_tools = false;
        if self.bytecode_grants.is_none() {
            let selected = if root.join("app.ts").is_file() {
                let used = exact_core_plan::has_app_sources(plan);
                missing_tools = used && exact_js_ts_build::Tools::resolve().is_err();
                used && !missing_tools
            } else {
                root.join("app.ibc").is_file()
            };
            if selected && queries::package(root, &self.manifest).is_none() {
                self.check_module(plan, map, !development)?;
            }
        }
        let handler = share_target::handler(&self.manifest.json, map)?;
        let reads = handler.as_ref().is_some_and(|h| !h.secrets.is_empty());
        let mut info = BTreeMap::new();
        for product in &self.compiled {
            info.insert(product.id.clone(), serde_json::to_value(&product.info)?);
        }
        // A source check knows the child ID before Xcode produces its plist.
        for id in named_ids(&self.manifest) {
            info.entry(id.to_owned())
                .or_insert_with(|| json!({"CFBundleIdentifier": id}));
        }
        let mut signing = self.signing(app, reads)?;
        let manifest = &self.manifest;
        let simulator = self.sdk == SdkTarget::Simulator;
        let mut grants = BTreeMap::new();
        self.packages.apply_plist(&mut opts);
        if self.alarm {
            widgets::alarms::declare(&mut opts);
        }
        let id = &opts.bundle_id;
        if let Some(target) = manifest.json.get("share_target") {
            let mut keys = share_target::info(target, &opts, app, simulator);
            if let Some(handler) = handler {
                let record = if account {
                    manifest
                        .auth_on("ios")?
                        .map(|auth| {
                            account_origin::record(&auth, &contract::kept_secret_names(root))
                        })
                        .transpose()?
                } else {
                    None
                };
                grants.insert(
                    format!("{id}.share"),
                    handler.requirements(&mut keys, manifest, id, record.as_deref()),
                );
            }
            info.insert(format!("{id}.share"), keys);
        }
        if actor::has_widget_bundle(manifest) || self.alarm {
            let widget = format!("{id}.widgets");
            let declared = widgets::declared::options(manifest, &opts);
            let widget_opts = declared.as_ref().unwrap_or(&opts);
            info.insert(widget, widgets::extension_info(widget_opts, simulator));
        }
        if let Some(entry) = manifest.watch()? {
            if !entry.secrets.is_empty() {
                if missing_tools {
                    return Err("Cannot compare watch.sync.secrets with the secret.keep grants in app.ts because the TypeScript tools are missing.".into());
                }
                let lines = self.bytecode_grants.as_deref().unwrap_or_default();
                contract::Manifest::admit_watch_secrets(&entry.secrets, lines)?;
            }
            let key = manifest.watch_bundle_id(id);
            let e = signing
                .get_mut(&key)
                .ok_or_else(|| format!("No signing inputs for {key}."))?;
            let product;
            let watch = match watch {
                Some(watch) => watch,
                None => {
                    product = watch::compile(map.compiled_app_root(), &entry, development)
                        .map_err(|errors| errors[0].message.clone())?;
                    &product
                }
            };
            let (properties, required) =
                watch::requirements(watch, &entry, &opts, manifest, simulator, e);
            grants.insert(key.clone(), required);
            info.insert(key, properties);
        }
        let properties = |xml: String| -> Result<Json> {
            let plist = Value::from_reader_xml(xml.as_bytes()).map_err(|e| e.to_string())?;
            Ok(serde_json::to_value(plist)?)
        };
        info.insert(id.clone(), properties(signing::render_info_plist(&opts))?);
        let mut app_grants = signing::derive_plan_grants(plan);
        app_grants.extend(self.bytecode_grants.into_iter().flatten());
        grants.insert(id.clone(), app_grants);
        let mut rows = BTreeMap::new();
        for required in self.modules.requirements {
            let id = required.artifact_id;
            let e = signing
                .remove(&id)
                .ok_or_else(|| format!("No signing inputs for {id}."))?;
            let mut names = grants.remove(&id).unwrap_or_default();
            for grant in required.grants {
                let name = match grant {
                    GrantSpec::Capability { name } => name,
                    GrantSpec::PathPrefix { capability, arg }
                    | GrantSpec::UrlOrigin { capability, arg } => format!("{capability} {arg}"),
                };
                names.insert(name);
            }
            let mut entitlements = if simulator {
                properties(e.plist(true))?
            } else {
                serde_json::to_value(&e)?
            };
            let mut info_plist = info
                .remove(&id)
                .ok_or_else(|| format!("No Info.plist for {id}."))?;
            for part in required.contributions {
                match part {
                    BundleContribution::AppGroup { group_id }
                        if !e.application_groups.contains(&group_id) =>
                    {
                        return Err(format!("{id} cannot share {group_id}. Remove this bundle from host.ios.appGroups.").into());
                    }
                    // The selected provider supplies the typed value and the app's purpose.
                    BundleContribution::Entitlement { key, value, .. }
                        if entitlements.get(&key).is_none() =>
                    {
                        entitlements[key] = value.into()
                    }
                    BundleContribution::InfoPlist { key, value }
                        if info_plist.get(&key).is_none() =>
                    {
                        info_plist[key] = value.into()
                    }
                    _ => {}
                }
            }
            rows.insert(
                id,
                Requirements {
                    grants: names,
                    entitlements,
                    info_plist,
                },
            );
        }
        Ok(json!(rows))
    }
}

/// Resolve aliases before creating the output or its lock file.
pub(super) fn check_output(out: &Path, products: &[Compiled]) -> Result<()> {
    if products.is_empty() {
        return Ok(());
    }
    let absolute = std::path::absolute(out)?;
    let mut ancestor = absolute.as_path();
    let resolved = loop {
        match ancestor.canonicalize() {
            Ok(path) => break path,
            Err(e)
                if e.kind() == std::io::ErrorKind::NotFound && ancestor.file_name().is_some() =>
            {
                ancestor = ancestor.parent().unwrap();
            }
            Err(e) => return Err(e.into()),
        }
    };
    for product in products {
        let input = product.root.join(&product.name).canonicalize()?;
        if resolved.starts_with(&input) || (ancestor == absolute && input.starts_with(&resolved)) {
            return Err(Failure::check(format!(
                "Choose an output directory separate from {}.",
                product.name
            )));
        }
    }
    Ok(())
}

fn copy_product(root: &Path, name: &str, to: &Path) -> Result<String> {
    let from = join_confined(root, name).map_err(|e| e.to_string())?;
    fs::create_dir(to)?;
    if to.canonicalize()?.starts_with(from.canonicalize()?) {
        return Err("Choose an output directory outside the extension.".into());
    }
    let mut hash = Sha256::new();
    plain_files(&from, Some(to), &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

#[derive(Serialize)]
pub(super) struct Receipt {
    pub id: String,
    pub sha256: String,
}

pub(super) type Staged = BTreeMap<PathBuf, Receipt>;

pub(super) fn package(bundle: &Path, products: &[Compiled], simulator: bool) -> Result<Staged> {
    check_output(bundle, products)?;
    let mut staged = Staged::new();
    for product in products {
        let to = bundle.join(&product.path);
        fs::create_dir_all(to.parent().unwrap())?;
        let sha256 = copy_product(&product.root, &product.name, &to)?;
        let (id, executable, info, binary_digest) = inspect(&to, simulator)?;
        if id != product.id
            || executable != product.executable
            || info != product.info
            || binary_digest != product.binary_digest
        {
            return Err(Failure::check(format!(
                "{} changed during the build. Rebuild with a stable product.",
                product.name
            )));
        }
        if simulator {
            publication::sign_simulator(&to)?;
        }
        staged.insert(product.path.clone(), Receipt { id, sha256 });
    }
    Ok(staged)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn copying_rechecks_the_product_and_its_contents() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let name = "Keyboard.appex";
        let product = root.join(name);
        fs::create_dir(&product)?;
        symlink(&product, root.join("Link.appex"))?;
        let link = copy_product(root, "Link.appex", &root.join("one"));
        symlink("absent", product.join("dictionary"))?;
        let resource = copy_product(root, name, &root.join("two"));
        fs::remove_file(product.join("dictionary"))?;
        let _socket = std::os::unix::net::UnixListener::bind(product.join("s"))?;
        let socket = copy_product(root, name, &root.join("three"));
        assert!(
            link.is_err() && resource.is_err() && socket.is_err(),
            "{link:?} {resource:?} {socket:?}"
        );
        Ok(())
    }
}
