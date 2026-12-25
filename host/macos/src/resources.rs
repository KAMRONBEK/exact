//! App-local files declared in `host.macos.resources`.
use exact_apple_tool::reject_if;
use serde::Deserialize;
use std::{
    borrow::Cow,
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

const FIELD: &str = "host.macos.resources";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mapping {
    from: String,
    to: String,
}

impl Mapping {
    fn helper(&self) -> Option<&str> {
        self.to.strip_prefix("Helpers/")
    }
}

#[derive(Default)]
pub(crate) struct Resources {
    app: PathBuf,
    rows: Vec<(Mapping, Tree)>,
}

fn mappings(app_dir: &Path, allow_helper: bool) -> Result<Vec<Mapping>, String> {
    let path = app_dir.join("app.json");
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("read {}: {e}", path.display())),
    };
    let manifest: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|e| format!("parse {}: {e}", path.display()))?;
    let Some(value) = manifest.pointer("/host/macos/resources") else {
        return Ok(Vec::new());
    };
    let rows = value
        .as_array()
        .ok_or_else(|| format!("{FIELD} must be an array of from/to objects"))?;
    let mut mappings = Vec::with_capacity(rows.len());
    let mut destinations = BTreeMap::new();
    let mut helper = false;
    for (index, row) in rows.iter().enumerate() {
        let field = format!("{FIELD}[{index}]");
        reject_if!(!row.is_object() => "{field} must be an object with from and to paths");
        let mapping = Mapping::deserialize(row).map_err(|e| format!("{field}: {e}"))?;
        let from = &mapping.from;
        for name in from.split('/') {
            source_name(name).map_err(|e| format!("{field}.from {from:?}: {e}"))?;
        }
        if let Some(name) = mapping.helper() {
            reject_if!(!allow_helper => crate::build::HELPER_SIGNING.into());
            reject_if!(helper || name.starts_with('.') || name.contains('/') || component(name).is_err() =>
                "{field}.to {:?}: use one flat Helpers/<name> destination", mapping.to);
            reject_if!(Path::new(crate::package::MCP_RELAY).ends_with(folded(name).as_ref()) =>
                "{field}.to {:?}: choose another name, host.macos.mcpRelay uses this one", mapping.to);
            helper = true;
        } else {
            reserve(&mapping.to, &mut destinations)
                .map_err(|e| format!("{field}.to {:?}: {e}", mapping.to))?;
        }
        mappings.push(mapping);
    }
    Ok(mappings)
}

pub(crate) fn declares_helper(app_dir: &Path) -> Result<bool, String> {
    Ok(mappings(app_dir, true)?
        .iter()
        .any(|m| m.helper().is_some()))
}

pub(crate) fn plan(app_dir: &Path, allow_helper: bool) -> Result<Resources, String> {
    let rows = mappings(app_dir, allow_helper)?;
    if rows.is_empty() {
        return Ok(Resources::default());
    }
    let app = crate::build::resolve(app_dir)?;
    let mut planned = Vec::with_capacity(rows.len());
    for (index, mapping) in rows.into_iter().enumerate() {
        let from = &mapping.from;
        let tree = inspect(&app, from, mapping.helper().is_some())
            .map_err(|e| format!("{FIELD}[{index}].from {from:?}: {e}"))?;
        planned.push((mapping, tree));
    }
    Ok(Resources { app, rows: planned })
}

// Compare names the same way as static route outputs, including on case-sensitive volumes.
fn folded(name: &str) -> Cow<'_, str> {
    if name.is_ascii() {
        return match name.bytes().any(|b| b.is_ascii_uppercase()) {
            true => Cow::Owned(name.to_ascii_lowercase()),
            false => Cow::Borrowed(name),
        };
    }
    let nfd = icu_normalizer::DecomposingNormalizerBorrowed::new_nfd();
    let fold = icu_casemap::CaseMapper::new();
    let decomposed = nfd.normalize(name);
    Cow::Owned(nfd.normalize(&fold.fold_string(&decomposed)).into_owned())
}

fn component(name: &str) -> Result<(), &'static str> {
    const INVALID: &str = "use a relative path of unambiguous names separated by /";
    reject_if!(name.is_empty() || name.ends_with('.') || name.starts_with('~')
        || name.trim() != name || name.contains(['\\', ':']) || name.contains(char::is_control) => INVALID);
    Ok(())
}

fn source_name(name: &str) -> Result<(), &'static str> {
    component(name)?;
    let key = folded(name);
    const PRIVATE: &str =
        "keep build state, private configuration and signing keys outside resource trees";
    reject_if!(matches!(key.as_ref(),
        ".exact" | ".git" | ".git-credentials" | ".ssh" | ".aws" | ".netrc" | ".npmrc" | ".env"
        | ".secrets" | "secrets" | "secrets.json" | "secrets.slot0.json" | "secrets.slot1.json"
        | "credentials.json" | "app.json") => PRIVATE);
    reject_if!(key.starts_with(".env.") || key.starts_with(".secrets.") => PRIVATE);
    reject_if!(matches!(key.rsplit_once('.'),
        Some((_, "key" | "pem" | "p8" | "p12" | "pfx"))) => PRIVATE);
    Ok(())
}

fn reserve(to: &str, names: &mut BTreeMap<String, (String, bool)>) -> Result<(), &'static str> {
    let tail = to
        .strip_prefix("Resources/")
        .ok_or("choose a path under Resources/ or one executable at Helpers/<name>")?;
    let root = folded(tail.split('/').next().unwrap());
    const RESERVED: &str = "choose a name outside the host's reserved bundle resources";
    reject_if!(root.ends_with(".lproj") || matches!(root.as_ref(),
        "plan.bin" | "origin.plan" | "app.ibc" | "exactappicon.icns" | "vectors.bin" | "font-stacks.json"
        | "assets" | "exactimages" | "webviews" | "delivery.json" | "delivery-assets.json"
        | "info.plist" | "infoplist.strings" | "coderesources" | "_codesignature") => RESERVED);
    tail.split('/').try_for_each(component)?;
    const OVERLAP: &str = "choose distinct, non-overlapping destinations with consistent spelling";
    let parts = Path::new(tail).ancestors();
    for prefix in parts.filter_map(Path::to_str).filter(|p| !p.is_empty()) {
        let leaf = prefix == tail;
        let key = folded(prefix);
        if let Some((other, was_leaf)) = names.get(key.as_ref()) {
            reject_if!(*was_leaf || leaf || other != prefix => OVERLAP);
        } else {
            names.insert(key.into_owned(), (prefix.to_owned(), leaf));
        }
    }
    Ok(())
}

impl Resources {
    pub(crate) fn helper(&self) -> Option<&Path> {
        self.rows
            .iter()
            .find_map(|(row, _)| row.helper().map(|_| Path::new(&row.to)))
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    #[cfg(not(unix))]
    pub(crate) fn check_output(&self, _: &Path) -> Result<(), String> {
        // Non-Unix admission refuses every non-empty declaration.
        Ok(())
    }

    pub(crate) fn stage(&self, contents_dir: &Path) -> Result<(), String> {
        self.check_output(contents_dir)?;
        #[cfg(unix)]
        if !self.is_empty() {
            self.copy_into(contents_dir)
                .map_err(|e| format!("stage {FIELD}: {e}"))?;
        }
        Ok(())
    }
}

#[cfg(not(unix))]
type Tree = std::convert::Infallible;

#[cfg(not(unix))]
fn inspect(_: &Path, _: &str, _: bool) -> io::Result<Tree> {
    Err(io::Error::other("check bundle resources on a Unix host"))
}

#[cfg(unix)]
use files::{inspect, Tree};

#[cfg(unix)]
mod files {
    use super::*;
    use rustix::fs::{mkdirat, open, openat, statat, AtFlags, Dir, FileType, Mode, OFlags};
    use std::{
        collections::BTreeSet,
        fs::File,
        os::unix::fs::{MetadataExt, PermissionsExt},
    };

    const OPEN: OFlags = OFlags::NOFOLLOW.union(OFlags::CLOEXEC);
    const READ: OFlags = OPEN.union(OFlags::RDONLY);
    const DIR: OFlags = READ.union(OFlags::DIRECTORY);

    // Resolve one name at a time relative to pinned directories on both passes.
    fn source(parent: &File, name: &str) -> io::Result<File> {
        let stat = statat(parent, name, AtFlags::SYMLINK_NOFOLLOW)?;
        let flags = match FileType::from_raw_mode(stat.st_mode) {
            FileType::Directory => DIR,
            FileType::RegularFile if stat.st_nlink == 1 => READ | OFlags::NONBLOCK,
            _ => {
                return Err(io::Error::other(format!(
                    "use a regular file or directory instead of a link or special file at {name:?}"
                )))
            }
        };
        Ok(openat(parent, name, flags, Mode::empty())?.into())
    }

    fn resolve(app: &Path, from: &str) -> io::Result<File> {
        let root = File::from(open(app, DIR, Mode::empty())?);
        from.split('/')
            .try_fold(root, |dir, name| source(&dir, name))
    }

    fn directory(parent: &File, name: &str, create: bool) -> io::Result<File> {
        if create {
            mkdirat(parent, name, Mode::from_raw_mode(0o755))?;
        }
        Ok(openat(parent, name, DIR, Mode::empty())?.into())
    }

    fn names(dir: &File) -> io::Result<BTreeMap<String, String>> {
        let mut names = BTreeMap::new();
        for entry in Dir::read_from(dir)? {
            let entry = entry?;
            let name = entry.file_name().to_str().map_err(io::Error::other)?;
            if matches!(name, "." | "..") {
                continue;
            }
            let key = folded(name).into_owned();
            reject_if!(names.insert(key, name.to_owned()).is_some() =>
                io::Error::other(format!("rename colliding resource {name:?}")));
        }
        Ok(names)
    }

    // Directory aliases share a device and inode. The change time and length
    // also have to match when copying the admitted entry.
    type Identity = ((u64, u64), i64, i64, u64);
    fn identity(m: &fs::Metadata) -> Identity {
        ((m.dev(), m.ino()), m.ctime(), m.ctime_nsec(), m.len())
    }

    pub(super) struct Tree {
        id: Identity,
        children: Vec<(String, Tree)>,
        pub(super) header: Option<Box<[u8]>>,
    }

    pub(super) fn inspect(app: &Path, from: &str, helper: bool) -> io::Result<Tree> {
        use exact_toolchain_api::macho::{verify_slice, MachoPolicy, CPU_TYPE_ARM64};
        use io::Error;
        let file = resolve(app, from)?;
        let mut tree = Tree::inspect(&file, helper)?;
        if helper {
            let config = crate::MacosAppConfig::load(app).map_err(Error::other)?;
            let mut minimum_os = [0; 3];
            let invalid = || Error::other("set host.macos.minimumOS to a version such as 14.0");
            for (i, part) in config.minimum_os.split('.').enumerate() {
                *minimum_os.get_mut(i).ok_or_else(invalid)? =
                    part.parse().map_err(|_| invalid())?;
            }
            let bytes = tree.helper_header(&file)?;
            let policy = MachoPolicy::MacHelper {
                minimum_os,
                file_len: tree.id.3,
            };
            verify_slice(CPU_TYPE_ARM64, &bytes, from, policy).map_err(|e| {
                let detail = e
                    .reason
                    .strip_prefix(&format!("{from}: "))
                    .unwrap_or(&e.reason);
                Error::other(format!(
                    "{detail}. To use a self-contained arm64 macOS executable, {}",
                    e.remedy.unwrap_or_default()
                ))
            })?;
            tree.header = Some(bytes.into_boxed_slice());
        }
        Ok(tree)
    }

    impl Tree {
        pub(super) fn helper_header(&self, file: &File) -> io::Result<Vec<u8>> {
            let bytes = exact_toolchain_api::macho::mac_helper_header(file)?;
            reject_if!(identity(&file.metadata()?) != self.id =>
                io::Error::other("helper source changed, rebuild with stable inputs"));
            Ok(bytes)
        }

        fn inspect(file: &File, helper: bool) -> io::Result<Self> {
            let metadata = file.metadata()?;
            reject_if!(helper && (!metadata.is_file() || metadata.mode() & 0o100 == 0) =>
                io::Error::other("supply one executable file for Helpers/<name>"));
            let mut children = Vec::new();
            if metadata.is_dir() {
                for name in names(file)?.into_values() {
                    source_name(&name).map_err(|e| io::Error::other(format!("{name:?}: {e}")))?;
                    let child = Self::inspect(&source(file, &name)?, false)?;
                    children.push((name, child));
                }
            } else if !metadata.is_file() || metadata.nlink() != 1 {
                return Err(io::Error::other("use ordinary files without hard links"));
            }
            let id = identity(&metadata);
            Ok(Self {
                id,
                children,
                header: None,
            })
        }

        fn copy(&self, mut input: File, parent: &File, name: &str) -> io::Result<()> {
            let current = input.metadata()?;
            let changed = || {
                io::Error::other(format!(
                    "source changed for {name:?}, rebuild with stable inputs"
                ))
            };
            reject_if!(identity(&current) != self.id => changed());
            if current.is_dir() {
                let out = directory(parent, name, true)?;
                for (child, tree) in &self.children {
                    tree.copy(source(&input, child)?, &out, child)?;
                }
            } else {
                let flags = OPEN | OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL;
                let mut out = File::from(openat(parent, name, flags, Mode::RUSR | Mode::WUSR)?);
                // Pin the validated commands even if a same-size rewrite shares a timestamp.
                let prefix = if let Some(header) = self.header.as_deref() {
                    use io::Write;
                    reject_if!(self.helper_header(&input)? != header => changed());
                    out.write_all(header)?;
                    header.len() as u64
                } else {
                    0
                };
                reject_if!(prefix + io::copy(&mut input, &mut out)? != current.len() => changed());
                out.set_permissions(fs::Permissions::from_mode(current.mode() & 0o777))?;
            }
            reject_if!(identity(&input.metadata()?) != self.id => changed());
            Ok(())
        }
    }

    impl Resources {
        pub(crate) fn check_output(&self, out_dir: &Path) -> Result<(), String> {
            if self.is_empty() {
                return Ok(());
            }
            // Compare directory identities so aliases of a source count as the same output.
            // The builder may not have created the last few components yet.
            let mut path = std::path::absolute(out_dir).map_err(|e| e.to_string())?;
            let resolve = |e| format!("resolve output {}: {e}", out_dir.display());
            while !path.try_exists().map_err(resolve)? {
                reject_if!(path.file_name().is_none() || path.is_symlink() || !path.pop() =>
                    "choose an unambiguous build output instead of {}", out_dir.display());
            }
            for dir in path.canonicalize().map_err(resolve)?.ancestors() {
                let m = dir.metadata().map_err(resolve)?;
                for (row, tree) in &self.rows {
                    reject_if!(tree.id.0 == (m.dev(), m.ino()) =>
                        "choose a build output outside {FIELD} source {:?}", row.from);
                }
            }
            Ok(())
        }

        pub(super) fn copy_into(&self, contents: &Path) -> io::Result<()> {
            let contents = File::from(open(contents, DIR, Mode::empty())?);
            let resources = directory(&contents, "Resources", false)?;
            let existing = names(&resources)?;
            for (row, _) in self.rows.iter().filter(|(row, _)| row.helper().is_none()) {
                let root = row.to.split('/').nth(1).unwrap();
                reject_if!(existing.contains_key(folded(root).as_ref()) => io::Error::other(
                    format!("choose a new destination, Resources/{root} already exists")));
            }
            let mut parents = BTreeSet::new();
            for (row, tree) in &self.rows {
                let (prefix, name) = row.to.rsplit_once('/').unwrap();
                let mut parent = if row.helper().is_some() {
                    // The MCP relay may already be there.
                    let create = !names(&contents)?.contains_key("helpers");
                    directory(&contents, "Helpers", create)?
                } else {
                    resources.try_clone()?
                };
                let mut path = PathBuf::new();
                for dir in prefix.split('/').skip(1) {
                    path.push(dir);
                    let create = !parents.contains(&path) && parents.insert(path.clone());
                    parent = directory(&parent, dir, create)?;
                }
                tree.copy(resolve(&self.app, &row.from)?, &parent, name)
                    .map_err(|e| io::Error::other(format!("{} to {}: {e}", row.from, row.to)))?;
            }
            Ok(())
        }
    }
}

#[cfg(all(test, unix))]
#[path = "resources_tests.rs"]
mod tests;
