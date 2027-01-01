//! Compile an app's Rust providers with the source of its host (LLP 1231.000 D29, 1271.008).
use exact_engine_carrier::{environment, live, query_inputs, Inputs, Supply};
use exact_module_schema::{
    local::{self, rust::desktop::Library},
    ModuleSchema, Target,
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// Whether the app chose the uniform renderer, which is in a program of its own
/// (LLP 1172.023.007 D18 and D19).
pub(super) fn uniform(root: &Path) -> Result<bool, String> {
    Ok(contract::Manifest::read(root)?.json["renderer"] == "uniform")
}

/// The flags of a program with the uniform renderer: the engine lays the text out, and the scene
/// keeps the pictures, vectors, gradients and shadows that the renderer reads. A host whose controls
/// are the platform's adds `exact_native`. With it the engine leaves a press on a checkbox to the
/// platform.
pub(super) const UNIFORM_FLAGS: &str = "--cfg exact_tier2_text --cfg exact_typography \
    --cfg exact_canvas_images --cfg exact_vectors --cfg exact_box_paint --cfg exact_background_layers";

/// Let Cargo rebuild just the engine and its dependents when a guard gains a reporter.
pub(super) fn select_reports(cargo: &mut Command, plan: &exact_plan::Plan) {
    let reads = exact_core_plan::native_tables::mounted_reports(plan);
    cargo.env("EXACT_DESKTOP_REPORTS", if reads { "1" } else { "0" });
}

/// The files of a generated program. It reads no others.
#[derive(Clone, Default)]
pub(super) struct Stage {
    pub files: BTreeMap<String, Vec<u8>>,
    pub packages: Vec<String>,
    pub custom_sidebar: bool,
    /// Link the share panel of Windows.
    pub share: bool,
    pub pull_refresh: bool,
    /// Link the store of `host.windows.pictureCache`.
    pub keeps_pictures: bool,
    /// Link the player of declared sounds.
    pub sounds: bool,
    pub provider_images: bool,
    /// A packaged picture that requires a decoder in a compiled Windows library.
    pub decoder_for: Option<String>,
    pub taskbar_badge: bool,
    pub toasts: bool,
    pub toast_identity: bool,
    pub toast_activation: bool,
    pub clipboard_rgba: bool,
    pub clipboard_read_text: bool,
    pub clipboard_rich: bool,
    pub clipboard_kinds: bool,
    pub clipboard_read_image: bool,
    pub clipboard_write_image: bool,
    pub queries: Option<(exact_engine_carrier::live::Selection, Vec<String>)>,
    originals: BTreeMap<String, PathBuf>,
    /// The providers that the program loads, with the names of their packages.
    pub libraries: Vec<(String, Library)>,
}

impl Stage {
    pub fn app_icon(&mut self, schema: &ModuleSchema, host: &str) -> Result<(), String> {
        let source = local::app_icon::DESKTOP;
        let module = format!("use {host} as host;\n{source}");
        self.files
            .insert("src/fixed_icon.rs".into(), module.into_bytes());
        self.files.insert(
            "src/icon.json".into(),
            serde_json::to_vec(schema).map_err(|e| e.to_string())?,
        );
        Ok(())
    }

    pub fn link_icon(&self, modules: &mut String, packages: &mut String) {
        if self.files.contains_key("src/fixed_icon.rs") {
            modules.push_str("mod fixed_icon;\n");
            packages.push_str("fixed_icon::package(include_bytes!(\"icon.json\"))?, ");
        }
    }

    /// Put the app's `lib.rs` for `schema` beside its generated interface.
    pub fn add(
        &mut self,
        root: &Path,
        schema: &ModuleSchema,
        target: Target,
        (package, api): (&str, String),
    ) -> Result<(), String> {
        let id = &schema.package_id;
        syn::parse_file(&api).map_err(|e| format!("{id} cannot generate its bindings: {e}"))?;
        let path = Path::new("modules")
            .join(local::slug(id)?)
            .join(target.as_str())
            .join("lib.rs");
        let source = fs::read(root.join(&path)).map_err(|e| format!("{id}: {e}"))?;
        let files = [
            ("implementation.rs", source),
            ("api.rs", api.into_bytes()),
            ("mod.rs", package.as_bytes().to_vec()),
        ];
        let name = self.place(schema, files.into())?;
        self.originals
            .insert(format!("src/{name}/implementation.rs"), path);
        Ok(())
    }

    /// Have the program load the provider in `rust/`, where `host` is the path of `Package`. False
    /// if the module has a provider for `target` alone.
    pub fn load(
        &mut self,
        schema: &ModuleSchema,
        target: Target,
        digest: &str,
        host: &str,
    ) -> Result<bool, String> {
        let Some(library) = Library::select(schema, target, digest)? else {
            return Ok(false);
        };
        let window = match target {
            Target::Windows => format!("Some({host}::window)"),
            _ => "None".into(),
        };
        let file = format!("{:?}", library.file());
        let (parameter, file) = if target == Target::Windows {
            ("file: &std::path::Path", "file".to_owned())
        } else {
            ("", file)
        };
        let package = format!(
            r#"use {host}::Package;
pub fn package({parameter}) -> Result<Package, String> {{
    Package::library(include_bytes!("schema.json"), {file}, {}, {window})
}}
"#,
            library.build
        );
        let name = self.place(schema, vec![("mod.rs", package.into_bytes())])?;
        self.libraries.push((name, library));
        Ok(true)
    }

    /// Compile the providers that a Linux program loads and put them in `output`. No picture loads
    /// one without a decoder.
    pub fn compile(&mut self, root: &Path, cache: &Path, output: &Path) -> Result<(), String> {
        for (name, library) in &self.libraries {
            library.build(root, cache, exact_toolchain_api::TARGET, output)?;
            let path = output.join(library.file());
            let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            if library.image_decoder(&bytes).is_none() {
                let file = self.files.get_mut(&format!("src/{name}/mod.rs"));
                let file = file.ok_or("a provider lost its package")?;
                let source = String::from_utf8_lossy(file);
                let plain = source.replace("::library(", "::library_without_decoder(");
                *file = plain.into_bytes();
            }
        }
        Ok(())
    }

    pub fn place(
        &mut self,
        schema: &ModuleSchema,
        mut files: Vec<(&str, Vec<u8>)>,
    ) -> Result<String, String> {
        let schema = serde_json::to_vec(schema).map_err(|e| e.to_string())?;
        files.push(("schema.json", schema));
        let name = format!("provider{}", self.packages.len());
        for (file, bytes) in files {
            self.files.insert(format!("src/{name}/{file}"), bytes);
        }
        self.packages.push(name.clone());
        Ok(name)
    }

    pub fn identity(&self, protocol: &str) -> [u8; 32] {
        let mut digest = Sha256::new();
        digest.update(protocol);
        if self.custom_sidebar {
            digest.update(b"custom-sidebar");
        }
        if self.share {
            digest.update(b"share");
        }
        if self.pull_refresh {
            digest.update(b"pull-refresh");
        }
        for (path, data) in &self.files {
            digest.update(Sha256::digest(path.as_bytes()));
            digest.update(Sha256::digest(data));
        }
        digest.finalize().into()
    }

    fn failure(&self, stdout: &str, stderr: &str) -> String {
        local::rust::build::compiler_errors(stdout, |name| {
            self.originals.get(&name.replace('\\', "/")).cloned()
        })
        .unwrap_or_else(|| stderr.to_owned())
    }

    fn verify_inputs(&self, file: &Path) -> Result<(), String> {
        let deps = fs::read_to_string(file).map_err(|e| format!("read compiler inputs: {e}"))?;
        let paths = deps
            .lines()
            .next()
            .and_then(|line| line.split_once(": "))
            .ok_or("missing compiler inputs")?
            .1
            .replace('\\', "/");
        let actual: BTreeSet<_> = paths.split_whitespace().collect();
        let expected: BTreeSet<_> = self.files.keys().map(String::as_str).collect();
        if let Some(path) = actual.difference(&expected).next() {
            return Err(format!(
                "Unexpected input {path:?}. A provider must be self-contained in lib.rs"
            ));
        }
        if let Some(path) = expected.difference(&actual).next() {
            return Err(format!("The compiler omitted the staged input {path:?}"));
        }
        Ok(())
    }
}

/// What the data crate alone brings, without the crates that the build generates.
pub(super) fn data_inputs(selected: &live::Selection) -> Result<Inputs, String> {
    let manifest = format!("[dependencies]\napp-data = {}\n", app_data(selected)?);
    brought(selected, manifest, String::new())
}

/// The dependency on the data crate in its own folder, under the name that the build uses.
pub(super) fn app_data(selected: &live::Selection) -> Result<toml::Value, String> {
    let dependency = BTreeMap::from([
        (
            "path",
            toml::Value::try_from(&selected.data).map_err(|e| e.to_string())?,
        ),
        ("package", selected.package.as_str().into()),
    ]);
    toml::Value::try_from(dependency).map_err(|e| e.to_string())
}

pub(super) fn brought(
    selected: &live::Selection,
    manifest: String,
    lock: String,
) -> Result<Inputs, String> {
    let supply = selected.supply;
    Inputs::read(
        &selected.data,
        &selected.sdk,
        environment(supply),
        supply,
        manifest,
        lock,
    )
}

/// The files and folders that decide the worker of the app at `root`, if it brings any beside its
/// data crate.
pub(super) fn query_files(root: &Path) -> Result<BTreeSet<PathBuf>, String> {
    let manifest = contract::Manifest::read(root)?;
    let package = manifest.json.pointer("/rust/module/package");
    let package = package.and_then(|name| name.as_str());
    let Some(package) = package.filter(|_| !root.join("rust").exists()) else {
        return Ok(BTreeSet::new());
    };
    let input = live::selection(root, package)?;
    if input.supply == Supply::Sdk {
        return Ok(BTreeSet::new());
    }
    query_inputs(&input.data, &input.package, &input.sdk, input.supply)
}

/// The host source that a program links, and where Cargo keeps its work.
pub(super) struct Sdk<'a> {
    /// The host's name in messages and folders.
    pub host: &'static str,
    pub root: &'a Path,
    pub lock: &'a [u8],
    pub manifest: &'a str,
    /// The app's plan, which selects parts of the engine.
    pub plan: &'a exact_plan::Plan,
    /// The folder for up to four builds, and the key of this one.
    pub builds: &'a Path,
    pub key: [u8; 32],
}

impl Sdk<'_> {
    /// Compile the stage alone and copy the program to `output`.
    pub fn build(
        &self,
        stage: &Stage,
        cargo: &Path,
        release: bool,
        (program, output): (&str, &Path),
        configure: impl FnOnce(&mut Command, &Path, Option<&Path>) -> Result<(), String>,
    ) -> Result<(), String> {
        let host = self.host;
        let io = |e: std::io::Error| format!("{host} module SDK {}: {e}", self.root.display());
        let toolchain = fs::read(self.root.join("rust-toolchain.toml")).map_err(io)?;
        if toolchain != include_bytes!("../../../rust-toolchain.toml") {
            return Err(format!("{host} SDK requires a different Rust toolchain"));
        }
        let tmp = tempfile::tempdir().map_err(io)?;
        let cwd = tmp.path();
        for (file, content) in &stage.files {
            let path = cwd.join(file);
            fs::create_dir_all(path.parent().unwrap()).map_err(io)?;
            fs::write(path, content).map_err(io)?;
        }
        fs::write(cwd.join("Cargo.toml"), self.manifest).map_err(io)?;
        let inputs = if let Some((query, _)) = &stage.queries {
            let inputs = brought(
                query,
                self.manifest.into(),
                String::from_utf8(self.lock.to_vec()).map_err(|e| e.to_string())?,
            )?;
            inputs.lock(cwd, self.builds)?;
            (query.supply != Supply::Sdk).then_some(inputs)
        } else {
            fs::write(cwd.join("Cargo.lock"), self.lock).map_err(io)?;
            None
        };
        fs::write(cwd.join("rust-toolchain.toml"), toolchain).map_err(io)?;
        let (target, _lease) =
            exact_native_cache::workspace(self.builds, self.key, 4).map_err(io)?;
        // The linker on Windows cannot read a canonical path.
        let target = std::path::absolute(target).map_err(io)?;
        let vendor = self
            .root
            .with_file_name(format!("{}-vendor", host.to_ascii_lowercase()));
        let vendor = (inputs.is_none() && vendor.is_dir()).then_some(vendor.as_path());
        let mut cargo = if let Some(inputs) = inputs {
            inputs.cargo("rustc", cwd, self.builds)?
        } else {
            let mut cargo = Command::new(cargo);
            cargo
                .current_dir(cwd)
                .env_remove("RUSTFLAGS")
                .env_remove("CARGO_ENCODED_RUSTFLAGS")
                .env_remove("RUSTC_WRAPPER")
                .env_remove("RUSTC_WORKSPACE_WRAPPER")
                .env_remove("CARGO_BUILD_TARGET")
                .env_remove("RUSTUP_TOOLCHAIN");
            if let Some(dir) = vendor {
                let path = quoted(dir)?;
                cargo
                    .arg("--config")
                    .arg(r#"source.crates-io.replace-with="vendored""#)
                    .arg("--config")
                    .arg(format!("source.vendored.directory={path}"));
            }
            cargo.args(["rustc", "--offline"]);
            cargo
        };
        cargo
            .arg("--message-format=json")
            .arg("--target-dir")
            .arg(&target);
        if release {
            cargo.arg("--release");
        }
        select_reports(&mut cargo, self.plan);
        configure(&mut cargo, &target, vendor)?;
        let result = cargo
            .args(["--", "--emit=dep-info=inputs.d"])
            .output()
            .map_err(io)?;
        if !result.status.success() {
            return Err(format!(
                "{host} module compilation failed: {}",
                stage.failure(
                    &String::from_utf8_lossy(&result.stdout),
                    &String::from_utf8_lossy(&result.stderr)
                )
            ));
        }
        stage.verify_inputs(&cwd.join("inputs.d"))?;
        let program = format!("{program}{}", std::env::consts::EXE_SUFFIX);
        let built = target.join(if release { "release" } else { "debug" });
        fs::copy(built.join(program), output).map_err(io)?;
        Ok(())
    }
}

/// A path as a TOML string.
pub(super) fn quoted(path: &Path) -> Result<String, String> {
    let path = path.to_str().ok_or("the SDK path needs UTF-8")?;
    Ok(toml::Value::String(path.into()).to_string())
}

/// Cargo checks vendored sources against the lock file. The SDK owns the
/// remaining sources, including the shared engine and kernel tables.
pub(super) fn sdk_identity(root: &Path) -> std::io::Result<[u8; 32]> {
    let mut entries = fs::read_dir(root)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    let mut digest = Sha256::new();
    for entry in entries {
        let name = entry.file_name();
        let kind = entry.file_type()?;
        let path = entry.path();
        digest.update(Sha256::digest(name.as_encoded_bytes()));
        if kind.is_dir() {
            digest.update([0]);
            digest.update(sdk_identity(&path)?);
        } else if kind.is_file() {
            digest.update([1]);
            digest.update(Sha256::digest(fs::read(path)?));
        } else {
            return Err(std::io::Error::other(format!(
                "unexpected SDK entry {}",
                path.display()
            )));
        }
    }
    Ok(digest.finalize().into())
}

#[cfg(test)]
mod tests;
