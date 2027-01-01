//! Swift providers of the watch plan (LLP 1126.002 D9).
use super::*;
use exact_module_schema::{codegen, local, ModuleSchema, Target};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

#[derive(Default)]
pub(super) struct Modules {
    workouts: bool,
    pub(super) development: bool,
    service_types: BTreeSet<String>,
    image_folders: Option<BTreeSet<String>>,
    sign_in: String,
    callbacks: BTreeSet<String>,
    providers: BTreeMap<String, (ModuleSchema, Vec<PathBuf>)>,
    pub(super) purposes: BTreeMap<String, String>,
}

impl Modules {
    pub fn select(
        &mut self,
        app: &Path,
        plan: &exact_plan::Plan,
        id: &str,
    ) -> std::result::Result<(), String> {
        if self.providers.contains_key(id) {
            return Ok(());
        }
        if !local::app_owned(id) {
            let package = local::provider_interface(id);
            let supported = local::watchos_calls(package);
            for row in plan
                .modules
                .iter()
                .filter(|row| plan.str(row.package) == id)
            {
                let operation = plan.str(row.declared);
                if !supported.contains(&operation) {
                    return Err(format!("{package}.{operation} has no watchOS provider. Move this call to the phone entry."));
                }
            }
            if matches!(
                package,
                local::auth_session::PACKAGE_ID
                    | local::passkeys::PACKAGE_ID
                    | local::local_auth::PACKAGE_ID
            ) {
                return self.authentication(app, plan, id, package);
            }
            let provider = native_views::local::apple_provider(app, Target::Ios, plan, id)
                .map_err(|e| format!("{package} on watchOS: {}", e.message))?;
            if !provider.schema.views.is_empty() || provider.sources.is_empty() {
                return Err(format!("{package} needs a view or has no Swift provider. Move this call to the phone entry."));
            }
            if package == local::vision::PACKAGE_ID {
                self.image_folders = Some(local::vision::folders(app)?);
            }
            if package == local::SIGN_IN {
                native_views::local::sign_in_bindings(
                    app,
                    &provider.schema,
                    "ExactSignInModule",
                    &mut self.sign_in,
                )?;
            }
            self.service_types.extend(provider.access.service_types);
            self.purposes.extend(provider.access.optional_purposes);
            self.purposes.extend(provider.access.purposes);
            self.providers
                .insert(id.into(), (provider.schema, provider.sources));
            return Ok(());
        }
        let slug = local::slug(id)?;
        let path = format!("modules/{slug}/watchos");
        let missing = || format!("Add the Swift provider for {id} in {path}/.");
        let mut files = Vec::new();
        let dir = app.join(&path);
        if dir.canonicalize().map_err(|_| missing())?
            != app.canonicalize().map_err(|e| e.to_string())?.join(&path)
        {
            return Err(format!(
                "Use a directory inside the app without symlinks for {path}."
            ));
        }
        for file in fs::read_dir(dir).map_err(|_| missing())? {
            let file = file.map_err(|e| e.to_string())?;
            if file.path().extension().is_some_and(|ext| ext == "swift") {
                if !file.file_type().map_err(|e| e.to_string())?.is_file() {
                    return Err(format!("Use a regular Swift file in {path}."));
                }
                files.push(file.path());
            }
        }
        if files.is_empty() {
            return Err(missing());
        }
        files.sort();
        let schema = local::interface(app, id)?;
        local::check_operation_modes(plan, &schema)?;
        if !schema.views.is_empty() {
            return Err(format!(
                "Move the native views of {id} to a phone-only module."
            ));
        }
        let grants: Vec<_> = schema
            .slices
            .iter()
            .flat_map(|s| s.grants.iter().cloned())
            .collect();
        let access = local::apple_access(app, id, Target::Ios, &grants).map_err(|e| e.message)?;
        for name in access.names {
            match name.as_str() {
                "device.health-read" | "device.health-write" => {}
                "device.workout-processing" if access.purposes.is_empty() => {
                    return Err(format!(
                        "Declare requires device.health-read or requires device.health-write alongside requires device.workout-processing in {id}."
                    ));
                }
                "device.workout-processing" => self.workouts = true,
                _ => return Err(format!(
                    "Move {name} to a phone-only module. Watch providers support only HealthKit grants."
                )),
            }
        }
        self.purposes.extend(access.purposes);
        self.providers.insert(id.into(), (schema, files));
        Ok(())
    }

    // A Watch device owner check needs neither a Face ID purpose nor a relying party domain.
    fn authentication(
        &mut self,
        app: &Path,
        plan: &exact_plan::Plan,
        id: &str,
        package: &str,
    ) -> std::result::Result<(), String> {
        let manifest = contract::Manifest::read(app).map_err(|e| e.to_string())?;
        let folder = root()
            .join("modules/packages")
            .join(package.trim_start_matches("@exact/"));
        let (schema, sources) = if package == local::auth_session::PACKAGE_ID {
            let schema = local::auth_session::linked(plan, id, exact_pkg_auth_session::schema())?;
            self.callbacks = manifest.json["grants"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|line| line.as_str()?.strip_prefix("auth.callback "))
                .filter(|url| !url.is_empty())
                .map(str::to_owned)
                .collect();
            if self.callbacks.is_empty() {
                return Err(
                    "Grant auth.callback with the callback URL for openAuthSession.".into(),
                );
            }
            (
                schema,
                vec![
                    folder.join("swift/ExactAuthSession.swift"),
                    folder.join("swift/WatchProvider.swift"),
                ],
            )
        } else {
            let schema = if package == local::passkeys::PACKAGE_ID {
                local::passkeys_provider(plan, id, exact_pkg_passkeys::schema())?
            } else {
                local::local_auth_provider(plan, id, exact_pkg_local_auth::schema())?
            };
            let mut files = BTreeSet::new();
            for slice in &schema.slices {
                for grant in &slice.grants {
                    let exact_module_schema::GrantSpec::Capability { name } = grant else {
                        return Err(format!("{package} requires a scoped grant"));
                    };
                    if !local::approves(&manifest.json, name) {
                        return Err(format!(
                            "Add {name} to app.json grants before selecting {package}"
                        ));
                    }
                }
                let paths = slice
                    .adapter_sources(Target::Ios)
                    .ok_or_else(|| format!("Missing Swift sources for {package}"))?;
                files.extend(paths.iter().map(|path| folder.join(path)));
            }
            (schema, files.into_iter().collect())
        };
        self.providers.insert(id.into(), (schema, sources));
        Ok(())
    }

    pub fn grants(&self) -> impl Iterator<Item = &exact_module_schema::GrantSpec> {
        self.providers
            .values()
            .flat_map(|(schema, _)| &schema.slices)
            .flat_map(|slice| &slice.grants)
    }

    fn has(&self, package: &str, slice: &str) -> bool {
        self.providers
            .values()
            .any(|(schema, _)| schema.package_id == package && schema.slice(slice).is_some())
    }

    pub fn properties(&self, info: &mut Value) {
        if self.has(local::NOTIFICATIONS, "push") || self.has(local::calls::PACKAGE_ID, "core") {
            info["ExactWatchAPNs"] = json!(if self.development {
                "sandbox"
            } else {
                "production"
            });
        }
        if self.has(local::SIGN_IN, "apple") {
            info["ExactWatchAppleSignIn"] = json!(true);
        }
        for (key, purpose) in &self.purposes {
            info[key] = json!(purpose);
        }
        if !self.service_types.is_empty() {
            let mut types = self.service_types.clone();
            types.extend(
                info["NSBonjourServices"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|ty| ty.as_str().map(str::to_owned)),
            );
            info["NSBonjourServices"] = json!(types);
        }
        if self.workouts {
            info["WKBackgroundModes"] = json!(["workout-processing"]);
        }
    }

    pub fn features(&self, args: &mut Vec<String>, plan: &exact_plan::Plan) {
        if self.providers.is_empty() {
            return;
        }
        args.extend(strings(&["--features", "exact-apple-session/app-modules"]));
        if plan.modules.iter().any(|m| m.live) {
            args.extend(strings(&[
                "--features",
                "exact-apple-session/event-streams",
            ]));
        }
    }

    pub fn inputs(&self) -> impl Iterator<Item = &PathBuf> {
        self.providers.values().flat_map(|(_, files)| files)
    }

    pub fn link(
        &self,
        work: &Path,
        cache: &Path,
        sdk: &str,
        triple: &str,
        args: &mut Vec<String>,
    ) -> crate::Result<()> {
        if self.providers.is_empty() {
            return Ok(());
        }
        args.extend(strings(&["-D", "WATCH_MODULES"]));
        if self.has(local::NOTIFICATIONS, "push") {
            args.extend(strings(&["-D", "WATCH_PUSH"]));
        }
        args.push(
            root()
                .join("apple/watch/WatchModules.swift")
                .display()
                .to_string(),
        );
        let mut compile = |name: &str, files: &[PathBuf]| -> crate::Result<()> {
            let mut command = strings(&["--sdk", sdk]);
            command.extend(swift_link::optimized_module(name, "5", sdk, triple));
            swift_link::emit_module(&mut command, work, name);
            if name == "ExactAppModules" && self.image_folders.is_some() {
                command.extend(strings(&["-D", "WATCH_IMAGES"]));
            }
            let object = work.join(format!("{name}.o")).display().to_string();
            command.extend([
                "-I".into(),
                work.display().to_string(),
                "-c".into(),
                "-o".into(),
                object.clone(),
            ]);
            command.extend(files.iter().map(|p| p.display().to_string()));
            run_swift(&command, cache)?;
            args.push(object);
            Ok(())
        };
        compile(
            "ExactModules",
            &[root().join("modules/apple-runtime/ExactModules.swift")],
        )?;
        let mut context = vec![
            root().join("apple/watch/ModuleContext.swift"),
            root().join("modules/apple-runtime/UnsafeInteger.swift"),
        ];
        if let Some(folders) = &self.image_folders {
            let config = work.join("WatchImageFolders.swift");
            fs::write(
                &config,
                format!(
                    "let watchImageFolders: [String] = {}\n",
                    serde_json::to_string(folders)?
                ),
            )?;
            context.extend([
                config,
                root().join("apple/watch/WatchImages.swift"),
                root().join("modules/apple-runtime/ExactImageFiles.swift"),
                root().join("apple/image-pipeline/ExactAppFiles.swift"),
            ]);
        }
        compile("ExactAppModules", &context)?;
        let mut imports =
            String::from("import Foundation\nimport ExactModules\nimport ExactAppModules\n");
        let mut cases = String::new();
        for (id, (schema, files)) in &self.providers {
            let module = codegen::pascal_slug(&schema.package_id);
            let name = format!("Watch{module}");
            let mut bindings = String::new();
            let provider = native_views::calls::provider_type(schema, &module, &mut bindings);
            native_views::local::swift_bindings(schema, files, &mut bindings)?;
            if schema.package_id == local::SIGN_IN {
                bindings.push_str(&self.sign_in);
            }
            if schema.package_id == local::auth_session::PACKAGE_ID {
                writeln!(
                    bindings,
                    "let watchCallbacks: Set<String> = {}",
                    serde_json::to_string(&self.callbacks)?
                )
                .unwrap();
            }
            writeln!(bindings,"@MainActor public func {module}Provider() -> ExactModule.Type {{ {provider}.self }}").unwrap();
            native_views::calls::adapter(schema, &module, &provider, &mut bindings);
            if bindings.contains("ExactByteLayout.") {
                bindings.push_str(include_str!("../../../native-views/NativeBytes.swift"));
            }
            let file = work.join(format!("{name}Bindings.swift"));
            fs::write(&file, bindings)?;
            let mut sources = files.clone();
            sources.push(file);
            compile(&name, &sources).map_err(|why|Failure::check(format!(
                "{} cannot build for watchOS. Move the call to the phone entry or supply a watchOS provider.\n{why}", schema.package_id
            )))?;
            writeln!(imports, "import {name}").unwrap();
            writeln!(cases,"case {id:?}: return try await {module}Invoke(instance({module}Provider()), operation, context, bytes, publish)").unwrap();
        }
        let registry = work.join("WatchProviders.swift");
        fs::write(
            &registry,
            format!(
                r#"{imports}
extension WatchProviders {{
  func invoke(_ target: String, _ context: CallContext, _ bytes: Data, _ publish: @MainActor (Data) async -> Bool) async throws -> Data {{
    let parts = target.split(separator: ".", maxSplits: 1)
    guard parts.count == 2 else {{ throw ModuleCallError.declaredRefusal(reason: target) }}
    let operation = String(parts[1])
    switch String(parts[0]) {{
    {cases}
    default: throw ModuleCallError.declaredRefusal(reason: target)
    }}
  }}
}}
"#
            ),
        )?;
        args.push(registry.display().to_string());
        Ok(())
    }
}
