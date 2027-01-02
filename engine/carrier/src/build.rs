//! The carrier built from an app's data crate: a generated `main` over [`crate::serve`],
//! compiled against this tree, and kept by the digest of its inputs, so that a second
//! session of an unchanged app starts it without building.
use exact_module_schema::local::rust;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;

mod lock;

/// What every refusal here says to do.
const FIX: &str = "an app's sources are answered by its data crate: a Cargo package at `data/` whose src/lib.rs has one line `impl DataSource for <type>`, or whose Cargo.toml names the type under [package.metadata.exact], such as data-source = \"feeds::Feeds\"";

/// The carrier of the app at `app`, built from `<app>/data` if no build of these inputs is
/// kept under `<app>/.exact/carrier`. Building is long work: a first build compiles the
/// runner in `sdk`, the exact3 checkout the crate is written against.
pub fn built(app: &Path, sdk: &Path) -> Result<PathBuf, String> {
    let root = app.join(".exact/carrier");
    let module = drawing_module(app)?;
    compile(module, false, &root, sdk, Supply::Checkout, false)
}

/// Build the worker selected by a plan that declares Canvas 2D surfaces.
pub fn built_drawing(app: &Path, sdk: &Path) -> Result<PathBuf, String> {
    built_drawing_from(app, sdk, None, drawing_module(app)?)
}

/// Build a Canvas worker from the app's data, keeping its outputs under a private target.
pub fn built_drawing_in(app: &Path, sdk: &Path, target: &Path) -> Result<PathBuf, String> {
    built_drawing_from(app, sdk, Some(target), drawing_module(app)?)
}

/// Build the roster with the same source the host links for drawing.
pub fn built_drawing_from(
    app: &Path,
    sdk: &Path,
    target: Option<&Path>,
    module: (PathBuf, String, String),
) -> Result<PathBuf, String> {
    let root = match target {
        Some(target) => private_drawing_cache(app, &module.0, target)?,
        None => app.join(".exact/drawing"),
    };
    compile(module, true, &root, sdk, Supply::Checkout, false)
}

fn private_drawing_cache(app: &Path, data: &Path, target: &Path) -> Result<PathBuf, String> {
    let app = app.canonicalize().map_err(|e| e.to_string())?;
    let key = Sha256::new()
        .chain_update(app.as_os_str().as_encoded_bytes())
        .chain_update([0])
        .chain_update(data.as_os_str().as_encoded_bytes())
        .finalize();
    Ok(target
        .join("canvas-workers")
        .join(format!("{key:x}"))
        .join(".exact/drawing"))
}

/// Where the crates and the settings of a build come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Supply {
    /// Exact's checkout, the app and the developer's shell.
    Checkout,
    /// An installed SDK alone.
    Sdk,
    /// An installed SDK, and the app's lock and Cargo configuration.
    SdkAndApp,
}

/// Build the data source selected by the app's declaration against
/// a relocatable SDK. The SDK and application are trusted build inputs. A `release` is optimized.
pub fn built_queries(
    data: &Path,
    package: &str,
    source: &str,
    sdk: &Path,
    root: &Path,
    supply: Supply,
    release: bool,
) -> Result<PathBuf, String> {
    if !type_path(source) {
        return Err("expected the path of a data source".into());
    }
    let module = (data.to_owned(), package.into(), source.into());
    compile(module, false, root, sdk, supply, release)
}

/// The files and folders that decide what [`built_queries`] builds, beside Exact's own. The lock can
/// be missing.
pub fn query_inputs(
    data: &Path,
    package: &str,
    sdk: &Path,
    supply: Supply,
) -> Result<BTreeSet<PathBuf>, String> {
    let inputs = Inputs::carrier(data, package, &real(sdk), environment(supply), supply)?;
    let lock = inputs.lock_folder.join("Cargo.lock");
    let paths = inputs.own_crates().chain(&inputs.files).cloned();
    Ok(paths.chain([lock]).collect())
}

fn compile(
    (data, package, source): (PathBuf, String, String),
    drawing: bool,
    root: &Path,
    tree: &Path,
    supply: Supply,
    release: bool,
) -> Result<PathBuf, String> {
    let installed = supply != Supply::Checkout;
    let toolchain = std::env::current_exe().and_then(std::fs::metadata);
    let toolchain = toolchain.map_err(|e| format!("the session's own executable: {e}"))?;
    let tree = tree
        .canonicalize()
        .map_err(|e| format!("Rust SDK {}: {e}", tree.display()))?;
    let mut inputs = Inputs::carrier(&data, &package, &tree, environment(supply), supply)?;
    if release {
        inputs.manifest.push_str(RELEASE);
    }
    let digest = carrier_digest(
        &inputs,
        &source,
        drawing,
        Some((toolchain.len(), toolchain.modified().ok())),
    )?;
    // Cargo runs in another folder than the session.
    let root = &std::path::absolute(root).map_err(|e| e.to_string())?;
    let digest = if installed {
        let version = inputs
            .program("rustc", root)?
            .arg("-vV")
            .output()
            .map_err(|e| e.to_string())?;
        if !version.status.success() {
            return Err(String::from_utf8_lossy(&version.stderr).into_owned());
        }
        let mut hash = Sha256::new();
        hash.update(b"queries-v1");
        hash.update(digest);
        hash.update(version.stdout);
        hash.update(
            std::fs::read(tree.join("kernel/tables/schema.json")).map_err(|e| e.to_string())?,
        );
        format!("{:x}", hash.finalize())
    } else {
        digest
    };
    let dir = root.join(&digest);
    build_cached(root, &dir, |dir, target| {
        let write = |name: &str, text: &str| {
            std::fs::write(dir.join(name), text)
                .map_err(|e| format!("{}: {e}", dir.join(name).display()))
        };
        write("Cargo.toml", &inputs.manifest)?;
        let serve = if drawing { "serve_drawing" } else { "serve" };
        write(
            "main.rs",
            &format!(
                "#![allow(warnings)]\nfn main() {{\n    exact_engine_carrier::{serve}({});\n}}\n",
                construct(&source)
            ),
        )?;
        inputs.lock(dir, root)?;
        let mut cargo = inputs.cargo("build", dir, root)?;
        if installed {
            cargo.env("CARGO_PROFILE_DEV_DEBUG", "0");
        }
        if release {
            cargo.arg("--release");
        }
        if drawing {
            inputs.configure(&mut cargo, &["exact_canvas_draw"])?;
        }
        cargo
            .args(["--message-format=json-render-diagnostics", "--target-dir"])
            .arg(target)
            .env_remove("CARGO_TARGET_DIR");
        let messages =
            run(&mut cargo).map_err(|said| format!("the data crate did not build:\n{said}"))?;
        let product = messages
            .lines()
            .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
            .filter(|artifact| {
                artifact["reason"] == "compiler-artifact"
                    && artifact["target"]["name"] == "exact-carrier"
            })
            .find_map(|artifact| artifact["executable"].as_str().map(PathBuf::from))
            .ok_or("Cargo did not report the exact-carrier executable")?;
        let others = inputs.others(&product, [dir, target])?;
        Ok((product, others))
    })
}

/// The profile of the drawing presenter.
const RELEASE: &str = "\n[profile.release]\nopt-level = 2\nstrip = true\n";

/// The path by which the data crate in `data` takes Exact's crates in `tree`. It can lead through
/// a link, and Cargo takes two paths to one crate for two crates.
fn named_tree(data: &Path, tree: &Path) -> Result<PathBuf, String> {
    let seam = rust::dependency(data, "exact-data-seam")?;
    let named = seam.filter(|seam| seam.ends_with(SEAM));
    let named = named.as_deref().and_then(|seam| seam.ancestors().nth(2));
    let link = |named: &&Path| *named != plain(tree) && real(named) == tree;
    Ok(named.filter(link).unwrap_or(tree).to_owned())
}

const SEAM: &str = "data/seam";

/// Cargo splits these flags at the unit separator, and those of the other variables at spaces.
const ENCODED_RUSTFLAGS: &str = "CARGO_ENCODED_RUSTFLAGS";

/// Run Cargo or the compiler for what it prints, or for the end of its complaint.
fn run(command: &mut Command) -> Result<String, String> {
    let output = command
        .output()
        .map_err(|e| format!("cargo did not run: {e}"))?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    let tail: Vec<&str> = said.lines().rev().take(20).collect();
    let tail: Vec<&str> = tail.into_iter().rev().collect();
    Err(tail.join("\n"))
}

/// The variables that decide a build. A package leaves out the developer's own.
pub fn environment(supply: Supply) -> BTreeMap<OsString, OsString> {
    let vars = std::env::vars_os();
    if supply == Supply::SdkAndApp {
        return rust::build::variables(vars, cfg!(windows));
    }
    #[cfg(windows)]
    let vars = vars.map(|(name, value)| (name.to_ascii_uppercase(), value));
    vars.collect()
}

/// What decides a generated package that links an app's data crate, but for the sources of its
/// local crates.
pub struct Inputs {
    data: PathBuf,
    tree: PathBuf,
    env: BTreeMap<OsString, OsString>,
    supply: Supply,
    manifest: String,
    exact_lock: String,
    /// The app's own lock, unless its data crate is in Exact's workspace or the SDK alone builds it.
    app_lock: Option<String>,
    /// The folder of `app_lock`, or where it is missing.
    lock_folder: PathBuf,
    /// The folder of each local crate.
    crates: BTreeSet<PathBuf>,
    /// The manifests of the crates' workspaces, Cargo's configuration and the toolchain file.
    files: BTreeSet<PathBuf>,
    /// Those of `files` that set up Cargo. Of two, Cargo prefers the first.
    settings: Vec<PathBuf>,
    own_toolchain: bool,
}

/// The file that pins what the data crate in `data` uses, there or missing, unless that is the lock
/// of Exact's own workspace in `tree`.
pub fn app_lock(data: &Path, tree: &Path) -> Result<Option<PathBuf>, String> {
    let folder = rust::lock_folder(data)?;
    Ok((folder != tree).then(|| folder.join("Cargo.lock")))
}

/// The patches of the workspace of the data crate in `data`, which apply only in a root package.
pub fn app_patches(data: &Path, tree: &Path) -> Result<String, String> {
    let folder = rust::lock_folder(data)?;
    if folder == tree {
        return Ok(String::new());
    }
    patches(&read(&folder.join("Cargo.toml"))?, &folder)
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// The folder that the variable `name` gives a tool, or `folder` in the home of the user.
fn tool_home(
    data: &Path,
    env: &BTreeMap<OsString, OsString>,
    name: &str,
    folder: &str,
) -> Option<PathBuf> {
    env.get(OsStr::new(name))
        .filter(|path| !path.is_empty())
        .map(|path| data.join(path))
        .or_else(|| std::env::home_dir().map(|home| home.join(folder)))
}

/// Where `path` is without its links and `..`, also if nothing is there.
fn real(path: &Path) -> PathBuf {
    let above = || Some(real(path.parent()?).join(path.file_name()?));
    let found = path.canonicalize().ok();
    found.or_else(above).unwrap_or_else(|| path.to_owned())
}

impl Inputs {
    fn carrier(
        data: &Path,
        package: &str,
        tree: &Path,
        env: BTreeMap<OsString, OsString>,
        supply: Supply,
    ) -> Result<Self, String> {
        Self::linked(data, package, tree, env, supply, &CARRIER)
    }

    fn linked(
        data: &Path,
        package: &str,
        tree: &Path,
        env: BTreeMap<OsString, OsString>,
        supply: Supply,
        generated: &Generated,
    ) -> Result<Self, String> {
        // Cargo also runs in the folder without links, so the paths from it start there.
        let data = &real(data);
        let folder = rust::lock_folder(data)?;
        let named = &named_tree(data, tree)?;
        let mut patched = vec![(read(&tree.join("Cargo.toml"))?, named.as_path())];
        if supply != Supply::Sdk && folder != tree {
            patched.push((read(&folder.join("Cargo.toml"))?, &folder));
        }
        let manifest = generated.manifest((data, package), named, &patched)?;
        let lock = read(&tree.join("Cargo.lock"))?;
        Self::read(data, named, env, supply, manifest, lock)
    }

    /// The inputs of the package `generated` for the data crate in `data`, with Exact's checkout in
    /// `tree` and the developer's shell.
    pub fn checkout(
        data: &Path,
        package: &str,
        tree: &Path,
        generated: &Generated,
    ) -> Result<Self, String> {
        let supply = Supply::Checkout;
        Self::linked(
            data,
            package,
            &real(tree),
            environment(supply),
            supply,
            generated,
        )
    }

    /// The text of the generated `Cargo.toml`.
    pub fn manifest(&self) -> &str {
        &self.manifest
    }

    /// The inputs of the package with `manifest`, whose crates of Exact in `tree` are pinned by
    /// `exact_lock`. Refuse a crate of the app that takes them by another path than `tree`.
    pub fn read(
        data: &Path,
        tree: &Path,
        env: BTreeMap<OsString, OsString>,
        supply: Supply,
        manifest: String,
        exact_lock: String,
    ) -> Result<Self, String> {
        // The crates are named without links, and they are compared with these folders.
        let (named, data, tree) = (tree, &real(data), &real(tree));
        // Match the drive paths that rust::crates and rust::lock_folder return.
        #[cfg(windows)]
        let (data, tree) = (plain(data), plain(tree));
        let lock_folder = rust::lock_folder(data)?;
        let app_lock = app_lock(data, tree)?
            .filter(|file| supply != Supply::Sdk && file.exists())
            .map(|file| read(&file))
            .transpose()?;
        let mut settings = rust::settings(data, Path::new(""))?;
        let own_toolchain = settings
            .iter()
            .any(|file| rust::TOOLCHAINS.iter().any(|name| file.ends_with(name)));
        let cargo_home = tool_home(data, &env, "CARGO_HOME", ".cargo");
        for file in ["config.toml", "config"] {
            if let Some(home) = &cargo_home {
                rust::configuration(&home.join(file), &mut settings)?;
            }
        }
        let mut files = settings.iter().cloned().collect();
        let crates = rust::crates(data, &manifest, &mut files)?;
        let inputs = Self {
            data: data.to_owned(),
            tree: tree.to_owned(),
            env,
            supply,
            manifest,
            exact_lock,
            app_lock,
            lock_folder,
            crates,
            files,
            settings,
            own_toolchain,
        };
        inputs.one_tree(named)?;
        Ok(inputs)
    }

    fn one_tree(&self, named: &Path) -> Result<(), String> {
        let (seam, exact) = (plain(named).join(SEAM), real(&self.tree.join(SEAM)));
        for folder in self.own_crates() {
            let Some(other) = rust::dependency(folder, "exact-data-seam")? else {
                continue;
            };
            if other != seam && real(&other) == exact {
                let manifest = folder.join("Cargo.toml");
                return Err(format!(
                    "{} takes exact-data-seam from {}, a second path to one crate. Write exact-data-seam = {{ path = {} }} there",
                    manifest.display(),
                    other.display(),
                    toml_path(&seam)?
                ));
            }
        }
        Ok(())
    }

    /// Run `command` in the folder where the app's configuration and toolchain file apply.
    pub fn place(&self, command: &mut Command) -> Result<(), String> {
        command
            .current_dir(plain(&self.data))
            .env_remove("RUSTUP_TOOLCHAIN");
        if !self.own_toolchain {
            command.env("RUSTUP_TOOLCHAIN", channel(&self.tree)?);
        }
        Ok(())
    }

    /// `program` where [`Inputs::place`] runs it. `root` keeps Cargo's own files when the SDK builds alone.
    fn program(&self, program: &str, root: &Path) -> Result<Command, String> {
        if self.supply == Supply::Sdk {
            return isolated(program, &self.tree, root);
        }
        let mut command = Command::new(program);
        if self.supply == Supply::SdkAndApp {
            command.env_clear().envs(&self.env);
        }
        self.place(&mut command)?;
        Ok(command)
    }

    fn tool(&self, command: &str, dir: &Path, root: &Path) -> Result<Command, String> {
        let mut cargo = self.program("cargo", root)?;
        cargo
            .args([command, "--quiet", "--manifest-path"])
            .arg(dir.join("Cargo.toml"));
        let vendor = self.tree.join("vendor");
        // The crates of the SDK are not enough for a lock of the app.
        if self.supply != Supply::Checkout && self.app_lock.is_none() && vendor.is_dir() {
            cargo
                .args([
                    "--config",
                    "source.crates-io.replace-with='sdk'",
                    "--config",
                ])
                .arg(format!("source.sdk.directory={}", toml_path(&vendor)?));
        }
        Ok(cargo)
    }

    /// Cargo's `command` on the package in `dir`, with the crates that [`Inputs::lock`] pinned.
    pub fn cargo(&self, command: &str, dir: &Path, root: &Path) -> Result<Command, String> {
        let mut cargo = self.tool(command, dir, root)?;
        cargo.args(self.options());
        Ok(cargo)
    }

    /// Cargo's options for a build with those crates.
    pub fn options(&self) -> Vec<String> {
        // [`crate::Adapter`] catches a panic, and the app's configuration can ask for an abort.
        let unwind = |profile| {
            let setting = format!("profile.{profile}.panic=\"unwind\"");
            ["--config".into(), setting]
        };
        let mut options: Vec<String> = ["dev", "release"].into_iter().flat_map(unwind).collect();
        if self.supply != Supply::Sdk {
            options.push("--locked".into());
        }
        if self.app_lock.is_none() {
            options.push("--offline".into());
        }
        options
    }

    /// The variables of the shell with flags that Cargo takes instead of `build.rustflags`.
    /// `CARGO_ENCODED_RUSTFLAGS`, or else `RUSTFLAGS`, also replaces the flags of every target.
    fn shell_rustflags(&self) -> Vec<(&str, &str)> {
        let set = |name| Some((name, self.env.get(OsStr::new(name))?.to_str()?));
        if let Some(all) = set(ENCODED_RUSTFLAGS).or_else(|| set("RUSTFLAGS")) {
            return vec![all];
        }
        let vars = self.env.iter();
        vars.filter_map(|(name, flags)| Some((name.to_str()?, flags.to_str()?)))
            .filter(|(name, _)| name.starts_with("CARGO_TARGET_") && name.ends_with("_RUSTFLAGS"))
            // Cargo passes over an empty list for a target, but not over an empty `RUSTFLAGS`.
            .filter(|(_, flags)| !flags.trim().is_empty())
            .collect()
    }

    /// Whether the shell or Cargo's configuration has flags that `--config build.rustflags` can
    /// lose or not join.
    pub fn sets_rustflags(&self) -> Result<bool, String> {
        if !self.shell_rustflags().is_empty() {
            return Ok(true);
        }
        for file in &self.files {
            let settings = read(file)?.parse::<toml::Table>().unwrap_or_default();
            let targets = settings.get("target").and_then(|t| t.as_table());
            let mut tables = targets.into_iter().flat_map(|targets| targets.values());
            let build = settings.get("build");
            if build.is_some_and(|table| table.get("rustflags").is_some())
                || tables.any(|table| table.get("rustflags").is_some())
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Compile every crate with `cfgs` and with the flags of the shell and the app's Cargo
    /// configuration.
    pub fn configure(&self, cargo: &mut Command, cfgs: &[&str]) -> Result<(), String> {
        let ours: Vec<&str> = cfgs.iter().flat_map(|cfg| ["--cfg", cfg]).collect();
        let options = self.rustflags(cargo, &ours)?;
        cargo.args(options);
        Ok(())
    }

    /// The options that compile every crate with the flags `ours`, none with a space, and with
    /// those of the shell and the app's Cargo configuration. They belong after Cargo's subcommand:
    /// a `--config` there replaces each one before it.
    pub fn rustflags(&self, cargo: &mut Command, ours: &[&str]) -> Result<Vec<String>, String> {
        let name = "CARGO_BUILD_RUSTFLAGS";
        let text = ours.join(" ");
        let mut all = self.env.get(OsStr::new(name)).cloned().unwrap_or_default();
        all.push(" ");
        all.push(&text);
        cargo.env(name, all);
        for (name, theirs) in self.shell_rustflags() {
            let separator = if name == ENCODED_RUSTFLAGS {
                "\u{1f}"
            } else {
                " "
            };
            let theirs = Some(theirs).filter(|flags| !flags.is_empty());
            let all: Vec<&str> = theirs.into_iter().chain(ours.iter().copied()).collect();
            cargo.env(name, all.join(separator));
        }
        let (mut options, mut seen) = (Vec::new(), BTreeSet::new());
        // Cargo leaves out `build.rustflags` where a table for the target has flags.
        for file in &self.settings {
            let settings = read(file)?.parse::<toml::Table>().unwrap_or_default();
            let targets = settings.get("target").and_then(|t| t.as_table());
            for (target, table) in targets.into_iter().flatten() {
                let Some(theirs) = table.get("rustflags") else {
                    continue;
                };
                // Cargo joins the lists of two files, and of two strings it takes the first here.
                if !seen.insert(target.clone()) {
                    continue;
                }
                let flags = match theirs.as_str() {
                    Some(theirs) => toml::Value::from(format!("{theirs} {text}")),
                    None => toml::Value::from(ours.to_vec()),
                };
                let target = toml::Value::from(target.as_str());
                options.push("--config".into());
                options.push(format!("target.{target}.rustflags={flags}"));
            }
        }
        Ok(options)
    }

    /// Write the lock of the package in `dir`.
    pub fn lock(&self, dir: &Path, root: &Path) -> Result<(), String> {
        if self.supply == Supply::Sdk {
            let file = dir.join("Cargo.lock");
            return std::fs::write(&file, &self.exact_lock)
                .map_err(|e| format!("{}: {e}", file.display()));
        }
        self.complete_lock(dir, |offline| {
            let mut cargo = self.tool("update", dir, root)?;
            cargo.arg("--workspace");
            if offline {
                cargo.arg("--offline");
            }
            run(&mut cargo).map(drop)
        })
    }

    /// The files outside the local crates that the build of `product` in the `built` folders read.
    pub fn others(&self, product: &Path, built: [&Path; 2]) -> Result<BTreeSet<PathBuf>, String> {
        let record = read(&product.with_extension("d"))?;
        let whole = built.map(real);
        Ok(rust::build::recorded(&record)
            .filter(|path| !built.iter().any(|folder| path.starts_with(folder)))
            .filter(|path| !whole.iter().any(|folder| path.starts_with(folder)))
            .filter(|path| !self.cover(path) && !self.cover(&real(path)))
            .collect())
    }

    /// The files that the build of `product` in the `built` folders read and that can change while
    /// [`Inputs::sources`] stays the same. Exact, the toolchain and the locks pin the others.
    pub fn uncovered(
        &self,
        product: &Path,
        built: [&Path; 2],
    ) -> Result<BTreeSet<PathBuf>, String> {
        let own: BTreeSet<_> = self.own_files()?.collect();
        let folder = |name, folder| tool_home(&self.data, &self.env, name, folder);
        let cargo = folder("CARGO_HOME", ".cargo");
        let cargo = cargo.map(|cargo| [cargo.join("registry"), cargo.join("git")]);
        let mut pinned = vec![self.tree.clone()];
        pinned.extend(built.map(Path::to_owned));
        pinned.extend(cargo.into_iter().flatten());
        pinned.extend(folder("RUSTUP_HOME", ".rustup").map(|home| home.join("toolchains")));
        let pinned: Vec<_> = pinned.iter().map(|folder| real(folder)).collect();
        let record = read(&product.with_extension("d"))?;
        Ok(rust::build::recorded(&record)
            .filter(|path| {
                let real = real(path);
                let compared = own.contains(&real);
                let inside = self.inside(path) || self.inside(&real);
                !compared && !inside && !pinned.iter().any(|folder| real.starts_with(folder))
            })
            .collect())
    }

    /// The data crate, which can be in Exact's checkout, and the local crates that are not Exact's.
    fn own_crates(&self) -> impl Iterator<Item = &PathBuf> + Clone {
        let crates = self.crates.iter();
        crates.filter(|folder| **folder == self.data || !folder.starts_with(&self.tree))
    }

    /// The nearest folder that holds the app and its crates, which can be the root.
    fn home(&self) -> Result<&Path, String> {
        let mut above = self.data.ancestors().skip(1);
        let holds = |folder: &&Path| {
            let mut inside = self.own_crates().chain([&self.lock_folder]);
            inside.all(|path| path.starts_with(folder))
        };
        above
            .find(holds)
            .ok_or_else(|| format!("{} and its crates share no folder", self.data.display()))
    }

    /// Those of `files` that the app brings. The others belong to Exact or to the computer, as
    /// everything above the app's home does. In the root, the app has only its workspace and the
    /// top folders of its crates.
    fn own_files(&self) -> Result<impl Iterator<Item = &PathBuf>, String> {
        let home = self.home()?;
        let top = move |path: &Path| Some(path.strip_prefix(home).ok()?.iter().next()?.to_owned());
        let tops: BTreeSet<_> = self.own_crates().filter_map(|folder| top(folder)).collect();
        Ok(self.files.iter().filter(move |file| {
            let own = home.parent().is_some()
                || file.parent() == Some(&self.lock_folder)
                || top(file).is_some_and(|top| tops.contains(&top));
            own && file.starts_with(home) && !file.starts_with(&self.tree)
        }))
    }

    /// The digest of what the app brings: its lock, its local crates and Cargo's files beside
    /// them. A copy of the app in another folder has the same one.
    pub fn sources(&self) -> Result<[u8; 32], String> {
        let home = self.home()?;
        let mut hash = CacheKey::default();
        hash.frame(self.app_lock.as_deref().unwrap_or_default().as_bytes());
        hash_inputs(self.own_files()?, self.own_crates(), home, &mut hash)?;
        Ok(hash.0.finalize().into())
    }

    /// Whether the key of the cache has the file or folder at `path`.
    fn cover(&self, path: &Path) -> bool {
        self.files.contains(path) || self.inside(path)
    }

    /// Whether [`walk`] reads `path` in a local crate.
    fn inside(&self, path: &Path) -> bool {
        // Cargo can record a verbatim drive path for a crate found by its ordinary path.
        #[cfg(windows)]
        let path = plain(path);
        self.crates.iter().any(|folder| {
            #[cfg(windows)]
            let folder = plain(folder);
            path.strip_prefix(folder)
                .is_ok_and(|inner| inner.iter().all(|name| !unread(&name.to_string_lossy())))
        })
    }

    /// Write the lock of the package in `dir`, which `cargo` completes, offline or not. Each
    /// crate in it comes from the app's lock or from Exact's.
    fn complete_lock(
        &self,
        dir: &Path,
        cargo: impl Fn(bool) -> Result<(), String>,
    ) -> Result<(), String> {
        let (file, app) = (dir.join("Cargo.lock"), self.app_lock.as_deref());
        std::fs::write(&file, lock::joined(app, &self.exact_lock)?)
            .map_err(|e| format!("{}: {e}", file.display()))?;
        let said = cargo(true).or_else(|why| match app {
            Some(_) => cargo(false),
            None => Err(why),
        });
        let complete = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
        let left = lock::unpinned(&complete, app, &self.exact_lock)?;
        self.lock_refusal(said, left)
    }

    fn lock_refusal(&self, cargo: Result<(), String>, left: lock::Unpinned) -> Result<(), String> {
        let manifest = self.lock_folder.join("Cargo.toml");
        let manifest = manifest.display();
        let write = format!("cargo generate-lockfile --manifest-path {manifest}");
        if let Err(said) = cargo {
            return Err(match self.app_lock {
                Some(_) => format!("Cargo cannot use {manifest}:\n{said}"),
                None => format!("Cargo cannot use {manifest}:\n{said}\nA crate that Exact does not use needs a Cargo.lock of the app. Run {write}"),
            });
        }
        if let Some((name, old, new)) = left.moved {
            return Err(format!("the lock beside {manifest} holds {name} {old}, and this build needs {name} {new}. Run cargo update --manifest-path {manifest} {name}@{old} --precise {new}"));
        }
        let Some(first) = left.absent.first() else {
            return Ok(());
        };
        let more = left.absent.len() - 1;
        let names = match more {
            0 => first.clone(),
            _ => format!("{first} and {more} more"),
        };
        Err(match self.app_lock {
            Some(_) => format!("the lock beside {manifest} does not have {names}. Run cargo update --workspace --manifest-path {manifest}"),
            None => format!("{manifest} needs a lock, because Exact does not use {names}. Run {write}"),
        })
    }
}

// Keep the application directory and its Cargo configuration out of
// SDK builds. The checkout builder keeps its original environment.
fn isolated(program: &str, tree: &Path, root: &Path) -> Result<Command, String> {
    let mut cmd = Command::new(program);
    cmd.current_dir(tree.ancestors().last().unwrap())
        .env_clear()
        .arg(format!("+{}", channel(tree)?));
    for key in ["PATH", "HOME", "RUSTUP_HOME", "LD_LIBRARY_PATH", "TMPDIR"] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    if tree.join("vendor").is_dir() {
        cmd.env("CARGO_HOME", root.join("cargo-home"));
    }
    Ok(cmd)
}

/// `path` without the prefix that Windows puts on a resolved path and few programs take as their
/// working directory.
fn plain(path: &Path) -> &Path {
    let plain = path.to_str().and_then(|path| path.strip_prefix(r"\\?\"));
    plain
        .filter(|path| !path.starts_with("UNC"))
        .map_or(path, Path::new)
}

/// The toolchain that Exact is built with.
fn channel(tree: &Path) -> Result<String, String> {
    let file =
        std::fs::read_to_string(tree.join("rust-toolchain.toml")).map_err(|e| e.to_string())?;
    let spec = file.parse::<toml::Table>().map_err(|e| e.to_string())?;
    let channel = spec.get("toolchain").and_then(|t| t.get("channel"));
    let channel = channel.and_then(|t| t.as_str());
    Ok(channel.ok_or("missing SDK toolchain")?.to_owned())
}

/// The expression that makes the data source at the path `source` of the crate. The glob brings
/// in the value of a unit struct, which comes before the outer `()` of the same name.
pub fn construct(source: &str) -> String {
    let path = format!("app_data::{source}");
    let (folder, name) = path.rsplit_once("::").unwrap_or(("app_data", source));
    format!(
        "{{ use exact_engine_carrier::source::*; const {name}: () = (); (&Of::<{path}>::new()).make({{ use {folder}::*; {name} }}) }}"
    )
}

/// A package that links an app's data crate, as `app_data`, with crates of Exact.
pub struct Generated<'a> {
    /// The tables of the manifest above the dependencies.
    pub head: &'a str,
    /// The name, the folder in Exact's tree and the features of each crate.
    pub crates: &'a [(&'a str, &'a str, &'a [&'a str])],
}

const CARRIER: Generated = Generated {
    head: "[package]\nname = \"exact-carrier\"\nversion = \"0.0.0\"\nedition = \"2021\"\npublish = false\n\n\
           [[bin]]\nname = \"exact-carrier\"\npath = \"main.rs\"\n",
    crates: &[("exact-engine-carrier", "engine/carrier", &[])],
};

impl Generated<'_> {
    /// `patched` has the text and folder of each manifest whose patches apply. An earlier one wins.
    fn manifest(
        &self,
        (data, package): (&Path, &str),
        tree: &Path,
        patched: &[(String, &Path)],
    ) -> Result<String, String> {
        let mut patches = BTreeMap::<String, toml::Table>::new();
        for (manifest, folder) in patched {
            for (registry, entries) in absolute_patches(manifest, folder)? {
                let kept = patches.entry(registry).or_default();
                for (name, patch) in entries {
                    kept.entry(name).or_insert(patch);
                }
            }
        }
        let (data, package) = (toml_path(data)?, toml::Value::from(package));
        let mut text = format!(
            "{}\n[dependencies]\napp-data = {{ path = {data}, package = {package} }}\n",
            self.head
        );
        for (name, folder, features) in self.crates {
            let path = toml_path(&tree.join(folder))?;
            let features = toml::Value::from(features.to_vec());
            text += &format!("{name} = {{ path = {path}, features = {features} }}\n");
        }
        Ok(text + "\n[workspace]\n\n" + &patch_sections(patches)?)
    }
}

fn toml_path(path: &Path) -> Result<toml::Value, String> {
    toml::Value::try_from(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn build_cached(
    root: &Path,
    dir: &Path,
    compile: impl FnOnce(&Path, &Path) -> Result<(PathBuf, BTreeSet<PathBuf>), String>,
) -> Result<PathBuf, String> {
    if let Some(exe) = kept(dir)? {
        return Ok(exe);
    }
    std::fs::create_dir_all(root).map_err(|e| format!("{}: {e}", root.display()))?;
    let lock_path = root.join("build.lock");
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lock_path)
        .map_err(|e| format!("{}: {e}", lock_path.display()))?;
    // Keep ownership after Cargo releases its target lock and until the executable is copied.
    lock.lock()
        .map_err(|e| format!("{}: {e}", lock_path.display()))?;
    if let Some(exe) = kept(dir)? {
        return Ok(exe);
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let target = root.join("target");
    let (product, others) = compile(dir, &target)?;
    let exe = executable(dir, &others)?;
    // Copy to a unique staging path and rename into place so a later build never
    // rewrites a running carrier and concurrent attempts never share a staging file.
    stage_copy(&product, dir, &exe)?;
    let others = serde_json::to_vec(&others).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(OTHERS), others).map_err(|e| e.to_string())?;
    Ok(exe)
}

/// Lists the files outside the local crates that the build read, such as one that a build script
/// names. Only a build can tell them, so they are not in the key of its folder.
const OTHERS: &str = "others.json";

/// The files outside the local crates that the build of the carrier `exe` read.
pub fn others_of(exe: &Path) -> BTreeSet<PathBuf> {
    let record = std::fs::read(exe.with_file_name(OTHERS)).unwrap_or_default();
    serde_json::from_slice(&record).unwrap_or_default()
}

/// The carrier in `dir` that was built from what those files hold now.
fn kept(dir: &Path) -> Result<Option<PathBuf>, String> {
    let Ok(others) = std::fs::read(dir.join(OTHERS)) else {
        return Ok(None);
    };
    // Another session can be writing the record, or was stopped while it did. The caller then waits
    // for the lock and builds if the record is still not whole.
    let Ok(others) = serde_json::from_slice(&others) else {
        return Ok(None);
    };
    Ok(Some(executable(dir, &others)?).filter(|exe| exe.is_file()))
}

fn executable(dir: &Path, others: &BTreeSet<PathBuf>) -> Result<PathBuf, String> {
    let suffix = std::env::consts::EXE_SUFFIX;
    if others.is_empty() {
        return Ok(dir.join(format!("carrier{suffix}")));
    }
    let mut hash = CacheKey::default();
    for path in others {
        hash.frame(path.as_os_str().as_encoded_bytes());
        if path.is_dir() {
            hash_dir(path, &mut hash)?;
        } else if let Ok(bytes) = std::fs::read(path) {
            hash.frame(b"file");
            hash.frame(&bytes);
        } else {
            // A build script can name a file that is not there yet.
            hash.frame(b"absent");
        }
    }
    let digest = hash.finish();
    Ok(dir.join(format!("carrier-{}{suffix}", &digest[..16])))
}

fn stage_copy(from: &Path, dir: &Path, exe: &Path) -> Result<(), String> {
    let mut attempt = 0u32;
    let fresh = loop {
        let candidate = dir.join(format!("carrier.{}.{attempt}.new", std::process::id()));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(_) => break candidate,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => attempt += 1,
            Err(e) => return Err(format!("{}: {e}", candidate.display())),
        }
    };
    let result = std::fs::copy(from, &fresh)
        .and_then(|_| std::fs::rename(&fresh, exe))
        .map_err(|e| e.to_string());
    if result.is_err() {
        let _ = std::fs::remove_file(&fresh);
    }
    result
}

/// The folder, package and data source of the crate that the generated carrier owns.
pub fn drawing_module(app: &Path) -> Result<(PathBuf, String, String), String> {
    let data = app.join("data");
    let data = data
        .canonicalize()
        .map_err(|e| format!("{}: {e}; {FIX}", data.join("Cargo.toml").display()))?;
    let manifest = std::fs::read_to_string(data.join("Cargo.toml"))
        .map_err(|e| format!("{}: {e}; {FIX}", data.join("Cargo.toml").display()))?;
    let package = package(&manifest).ok_or(format!("data/Cargo.toml names no package; {FIX}"))?;
    let source = match named_source(&manifest)? {
        Some(source) => source,
        None => source(&std::fs::read_to_string(data.join("src/lib.rs")).unwrap_or_default())?,
    };
    Ok((data, package, source))
}

/// The path of the data source in its crate, if the manifest gives it.
pub fn named_source(manifest: &str) -> Result<Option<String>, String> {
    let manifest = manifest.parse::<toml::Table>().map_err(|e| e.to_string())?;
    let steps = ["package", "metadata", "exact"];
    let table = steps
        .iter()
        .try_fold(&manifest, |table, step| table.get(*step)?.as_table());
    let Some(source) = table.and_then(|table| table.get("data-source")) else {
        return Ok(None);
    };
    match source.as_str() {
        Some(path) if type_path(path) => Ok(Some(path.to_owned())),
        _ => Err(format!(
            "data/Cargo.toml: data-source = {source} is not the path of a type in the crate, such as \"feeds::Feeds\""
        )),
    }
}

/// Whether `path` can be the path of a type in its crate.
fn type_path(path: &str) -> bool {
    path.split("::").all(|step| {
        !step.starts_with(|c: char| c.is_ascii_digit())
            && !step.is_empty()
            && step.chars().all(|c| c.is_alphanumeric() || c == '_')
    })
}

/// The package a manifest names.
fn package(manifest: &str) -> Option<String> {
    manifest
        .parse::<toml::Table>()
        .ok()?
        .get("package")?
        .get("name")?
        .as_str()
        .map(str::to_owned)
}

/// The one type that a line of the crate's `src/lib.rs` implements `DataSource` for.
fn source(lib: &str) -> Result<String, String> {
    let named: Vec<&str> = lib
        .lines()
        .filter_map(|l| l.trim_start().strip_prefix("impl DataSource for "))
        .filter_map(|rest| rest.split([' ', '{']).next())
        .collect();
    match named.as_slice() {
        [one] => Ok(one.to_string()),
        _ => Err(format!(
            "data/src/lib.rs implements DataSource {} times, not once; {FIX}",
            named.len()
        )),
    }
}

/// The tree's `[patch]` sections, with their paths made absolute, so that a generated package
/// compiles the crates the session did.
fn patches(manifest: &str, tree: &Path) -> Result<String, String> {
    patch_sections(absolute_patches(manifest, tree)?)
}

fn patch_sections(patches: BTreeMap<String, toml::Table>) -> Result<String, String> {
    if patches.is_empty() {
        return Ok(String::new());
    }
    toml::to_string(&BTreeMap::from([("patch", patches)])).map_err(|e| e.to_string())
}

fn absolute_patches(manifest: &str, tree: &Path) -> Result<BTreeMap<String, toml::Table>, String> {
    let mut root = manifest.parse::<toml::Table>().map_err(|e| e.to_string())?;
    let Some(toml::Value::Table(registries)) = root.remove("patch") else {
        return Ok(BTreeMap::new());
    };
    let mut patches = BTreeMap::new();
    for (registry, entries) in registries {
        let toml::Value::Table(mut entries) = entries else {
            return Err(format!("Cargo requires a table for {registry} patches"));
        };
        for (_, patch) in entries.iter_mut() {
            if let Some(path) = patch.get_mut("path") {
                let relative = path.as_str().ok_or("Cargo patch paths must be strings")?;
                *path = toml_path(&tree.join(relative))?;
            }
        }
        patches.insert(registry, entries);
    }
    Ok(patches)
}

fn carrier_digest(
    inputs: &Inputs,
    source: &str,
    drawing: bool,
    toolchain: Option<(u64, Option<std::time::SystemTime>)>,
) -> Result<String, String> {
    let mut hash = CacheKey::default();
    hash.frame(b"exact-carrier-v3");
    hash.frame(&[u8::from(drawing)]);
    hash.frame(source.as_bytes());
    if let Some((len, modified)) = toolchain {
        hash.frame(&len.to_le_bytes());
        hash.frame(format!("{modified:?}").as_bytes());
    }
    hash.frame(inputs.manifest.as_bytes());
    hash.frame(inputs.exact_lock.as_bytes());
    hash.frame(inputs.app_lock.as_deref().unwrap_or_default().as_bytes());
    let toolchain = inputs.tree.join("rust-toolchain.toml");
    hash_inputs(
        inputs.files.iter().chain([&toolchain]),
        inputs.crates.iter(),
        Path::new(""),
        &mut hash,
    )?;
    hash.frame(b"carrier-env");
    for (name, value) in &inputs.env {
        if carrier_build_environment(name) {
            hash.frame(name.as_encoded_bytes());
            hash.frame(value.as_encoded_bytes());
        }
    }
    Ok(hash.finish())
}

/// Add the `files` and `crates`, each named by its path below `top`.
fn hash_inputs<'a>(
    files: impl Iterator<Item = &'a PathBuf>,
    crates: impl Iterator<Item = &'a PathBuf>,
    top: &Path,
    hash: &mut CacheKey,
) -> Result<(), String> {
    let name = |path: &'a PathBuf| path.strip_prefix(top).unwrap_or(path).as_os_str();
    for file in files {
        hash.frame(name(file).as_encoded_bytes());
        hash.frame(&std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?);
    }
    for folder in crates {
        hash.frame(b"crate");
        hash.frame(name(folder).as_encoded_bytes());
        hash_dir(folder, hash)?;
    }
    Ok(())
}

fn carrier_build_environment(name: &OsStr) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    matches!(
        name,
        "ICU4X_DATA_DIR"
            | "LIBC_BUILD_VERBOSE"
            | "RUSTC_BOOTSTRAP"
            | "RUST_LIBC_UNSTABLE_FREEBSD_VERSION"
            | "RUSTC"
            | "CC"
            | "AR"
            | "CXX"
            | "CARGO_INCREMENTAL"
    ) || ([
        "CARGO_PROFILE_",
        "CARGO_TARGET_",
        "CARGO_BUILD_",
        "CARGO_CFG_",
        "CARGO_FEATURE_",
        "CARGO_UNSTABLE_",
        "RUSTC_",
        "RUSTFLAGS",
        "RUSTDOCFLAGS",
        "SOURCE_DATE_EPOCH",
        "CARGO_ENCODED_RUSTFLAGS",
        "SDKROOT",
        "DEVELOPER_DIR",
        "MACOSX_DEPLOYMENT_TARGET",
        "IPHONEOS_DEPLOYMENT_TARGET",
        "CC_",
        "CFLAGS",
        "AR_",
        "CXX_",
        "CXXFLAGS",
        "LDFLAGS",
    ]
    .into_iter()
    .any(|prefix| name.starts_with(prefix))
        && !matches!(
            name,
            "CARGO_TARGET_DIR" | "CARGO_BUILD_JOBS" | "CARGO_BUILD_TARGET_DIR"
        ))
}

/// Whether the key leaves out a file or folder of a crate for its name.
fn unread(name: &str) -> bool {
    name == "target" || name.starts_with('.')
}

fn hash_dir(root: &Path, hash: &mut CacheKey) -> Result<(), String> {
    walk(root, &mut BTreeSet::new(), &mut |path, file| {
        let relative = path.strip_prefix(root).unwrap_or(path);
        let relative = relative.as_os_str().as_encoded_bytes();
        let file = file?;
        let bytes = file.then(|| std::fs::read(path)).transpose();
        let bytes = bytes.map_err(|e| format!("{}: {e}", path.display()))?;
        hash.frame(if file { b"file".as_slice() } else { b"dir" });
        hash.frame(relative);
        if let Some(bytes) = bytes {
            hash.frame(&bytes);
        }
        Ok(())
    })
}

/// `path` and, if it is a folder, what the key of a carrier reads in it. A link that leads nowhere
/// is listed too: it fails the build until its target appears.
pub fn contents(path: &Path) -> Vec<PathBuf> {
    let mut found = vec![path.to_owned()];
    if path.is_dir() {
        // `visit` refuses nothing, so the walk goes on after an entry that cannot be read.
        let _ = walk(path, &mut BTreeSet::new(), &mut |path, _| {
            found.push(path.to_owned());
            Ok(())
        });
    }
    found
}

/// Give `visit` each folder and file under `dir` that [`unread`] does not leave out, in order, and
/// whether it is a file or why it cannot be read. The walk ends when `visit` fails.
fn walk(
    dir: &Path,
    ancestors: &mut BTreeSet<PathBuf>,
    visit: &mut dyn FnMut(&Path, Result<bool, String>) -> Result<(), String>,
) -> Result<(), String> {
    if ancestors.is_empty() {
        ancestors.insert(dir.to_owned());
    }
    let entries =
        std::fs::read_dir(dir).and_then(|entries| entries.collect::<std::io::Result<Vec<_>>>());
    let mut entries = match entries {
        Ok(entries) => entries,
        Err(e) => return visit(dir, Err(format!("{}: {e}", dir.display()))),
    };
    entries.sort_by_cached_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name();
        if unread(&name.to_string_lossy()) {
            continue;
        }
        let path = entry.path();
        let fail = |e| format!("{}: {e}", path.display());
        let mut file_type = entry.file_type().map_err(fail)?;
        let mut linked_dir = None;
        if file_type.is_symlink() {
            file_type = match path.metadata() {
                Ok(target) => target.file_type(),
                Err(e) => {
                    visit(&path, Err(fail(e)))?;
                    continue;
                }
            };
            if file_type.is_dir() {
                let target = path.canonicalize().map_err(fail)?;
                if !ancestors.insert(target.clone()) {
                    continue;
                }
                linked_dir = Some(target);
            }
        }
        if file_type.is_dir() {
            visit(&path, Ok(false))?;
            walk(&path, ancestors, visit)?;
            if let Some(target) = linked_dir {
                ancestors.remove(&target);
            }
        } else if file_type.is_file() {
            visit(&path, Ok(true))?;
        }
    }
    Ok(())
}

#[derive(Default)]
struct CacheKey(Sha256);

impl CacheKey {
    fn frame(&mut self, bytes: &[u8]) {
        self.0.update((bytes.len() as u64).to_le_bytes());
        self.0.update(bytes);
    }

    fn finish(self) -> String {
        format!("{:x}", self.0.finalize())
    }
}

#[cfg(test)]
#[path = "build_tests.rs"]
mod build_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_source_is_the_one_implementation() {
        assert_eq!(
            source("pub struct A;\nimpl DataSource for A {\n}").unwrap(),
            "A"
        );
        let two = "impl DataSource for A {}\nimpl DataSource for B {}";
        assert!(source(two).unwrap_err().contains("2 times"));
        assert!(source("").unwrap_err().contains("0 times"));
    }

    #[test]
    fn the_manifest_can_name_a_source_that_is_elsewhere() {
        let named = |value: &str| {
            named_source(&format!(
                "[package.metadata.exact]\ndata-source = {value}\n"
            ))
        };
        assert_eq!(named_source("[package]\nname = \"a\"\n").unwrap(), None);
        let path = named("\"feeds::Feeds\"").unwrap();
        assert_eq!(path.as_deref(), Some("feeds::Feeds"));
        for wrong in ["3", "\"\"", "\"feeds::\"", "\"Feeds::new()\"", "\"3d\""] {
            assert!(named(wrong).unwrap_err().contains("data-source"), "{wrong}");
        }
        assert!(construct("feeds::Feeds").contains("use app_data::feeds::*; Feeds }"));
        assert!(construct("Feeds").contains("use app_data::*; Feeds }"));
    }

    #[test]
    fn a_file_that_only_the_build_knows_selects_another_executable() {
        let scratch = tempfile::tempdir().unwrap();
        let (root, named) = (scratch.path(), scratch.path().join("greeting.txt"));
        let build = || {
            build_cached(root, &root.join("key"), |dir, _| {
                let product = dir.join("product");
                std::fs::write(&product, "").unwrap();
                Ok((product, BTreeSet::from([named.clone()])))
            })
            .unwrap()
        };
        let missing = build();
        std::fs::write(&named, "hello").unwrap();
        let hello = build();
        assert_eq!(build(), hello);
        assert_ne!(missing, hello);
        std::fs::remove_file(&named).unwrap();
        assert_eq!(kept(&root.join("key")).unwrap(), Some(missing));
    }

    #[test]
    fn the_package_is_named_in_its_section() {
        let manifest = "[package]\nname = \"caltrain-data\"\n\n[lib]\nname = \"caltrain_data\"\n";
        assert_eq!(package(manifest).as_deref(), Some("caltrain-data"));
    }

    #[test]
    fn patches_are_the_one_section_made_absolute() {
        let manifest =
            "[a]\n[patch.crates-io]\ncrate_a = { path = \"vendor/crate_a\" }\n\n[profile.release]\n";
        let made = patches(manifest, Path::new("/t")).unwrap();
        let table = made.parse::<toml::Table>().unwrap();
        assert_eq!(table.len(), 1);
        assert_eq!(
            table["patch"]["crates-io"]["crate_a"]["path"]
                .as_str()
                .map(Path::new),
            Some(Path::new("/t/vendor/crate_a"))
        );
        assert_eq!(patches("[a]\n", Path::new("/t")).unwrap(), "");
        assert!(patches("[patch.crates-io]\n[patch.crates-io]\n", Path::new("/t")).is_err());
    }

    #[cfg(unix)]
    fn write_script(path: &Path, tag: &str) -> Result<(), String> {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(path, format!("#!/bin/sh\necho {tag}\n")).map_err(|e| e.to_string())?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())
    }

    #[cfg(unix)]
    fn race_builds(same_digest: bool) {
        use std::sync::{
            atomic::{AtomicBool, AtomicUsize, Ordering},
            Barrier,
        };
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let barrier = Barrier::new(4);
        let builds = AtomicUsize::new(0);
        let active = AtomicBool::new(false);
        let build = |i| {
            let (dir, tag) = if same_digest {
                (root.join("0000000000000001"), String::from("same-digest"))
            } else {
                let tag = format!("digest-{i}");
                (root.join(&tag), tag)
            };
            barrier.wait();
            let exe = build_cached(root, &dir, |dir, target| {
                assert!(
                    !active.swap(true, Ordering::SeqCst),
                    "concurrent compile overlapped under build.lock"
                );
                builds.fetch_add(1, Ordering::SeqCst);
                if same_digest {
                    std::fs::write(dir.join("Cargo.toml"), "manifest").unwrap();
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                let product = target.join("fixture-carrier");
                write_script(&product, &tag)?;
                if !same_digest {
                    std::thread::sleep(std::time::Duration::from_millis(15));
                }
                active.store(false, Ordering::SeqCst);
                Ok((product, BTreeSet::new()))
            })
            .unwrap();
            (dir, tag, exe)
        };
        let build = &build;
        let results = std::thread::scope(|scope| {
            let jobs = (0..4)
                .map(|i| scope.spawn(move || build(i)))
                .collect::<Vec<_>>();
            jobs.into_iter()
                .map(|h| h.join().unwrap())
                .collect::<Vec<_>>()
        });
        assert_eq!(
            builds.load(Ordering::SeqCst),
            if same_digest { 1 } else { 4 }
        );
        for (dir, tag, exe) in results {
            assert_eq!(exe, dir.join("carrier"));
            let out = Command::new(&exe).output().unwrap();
            assert!(out.status.success());
            assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), tag);
            assert!(
                std::fs::read_dir(&dir)
                    .unwrap()
                    .flatten()
                    .all(|entry| !entry.file_name().to_string_lossy().ends_with(".new")),
                "no leftover staging files"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn concurrent_same_digest_builds_serialize_and_produce_valid_binary() {
        race_builds(true);
    }

    #[cfg(unix)]
    #[test]
    fn concurrent_different_digest_builds_do_not_clobber_shared_target() {
        race_builds(false);
    }
}
