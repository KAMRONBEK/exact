//! An accepted standalone bake's receipt is beside its served directory. A person may publish
//! that parent directory, so the receipt holds no source text and no absolute path. The text a
//! later build compares with is kept in the app's `.exact/web-sources`, named by its SHA-256.
use exact_diag::{ids, Applicability, Diagnostic, Fix};
use exact_session_host::{BuildInput, BuildRecord, BuildStatus, BuildStep};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    time::Instant,
};

pub struct Recording<'a> {
    pub toolchain: &'a str,
    pub previous: Option<&'a Path>,
    /// include private typescript maps in the build result only, outside the publication.
    pub app_source_maps: bool,
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn source(app: &Path, digest: &str) -> PathBuf {
    app.join(".exact/web-sources").join(digest)
}

fn kept_source(app: &Path, sha256: &str) -> Option<String> {
    let text = fs::read_to_string(source(app, sha256)).ok()?;
    (digest(text.as_bytes()) == sha256).then_some(text)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Receipt {
    toolchain: String,
    /// The SHA-256 of the app's path. Earlier toolchains wrote the path.
    app: String,
    directory: Directory,
    build: BuildRecord,
    /// SHA-256 of each input.
    #[serde(default)]
    input_digests: BTreeMap<String, String>,
    /// Earlier toolchains wrote the text of each input here.
    #[serde(default, rename = "inputs", skip_serializing)]
    _inputs: serde::de::IgnoredAny,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    app_data_wasm_sha256: Option<String>,
    /// Sorted concrete URLs enumerated by `pages="@static"` routes (`LLP 1235` D2).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    enumerated_urls: Vec<String>,
    /// SHA-256 of each published file.
    #[serde(default)]
    files: BTreeMap<String, String>,
    #[serde(skip)]
    root: PathBuf,
    /// Texts to keep in the app, by digest.
    #[serde(skip)]
    sources: BTreeMap<String, String>,
    #[serde(skip)]
    started: Option<Instant>,
}

type Directory = crate::assets::FileKey;

fn sidecar(out: &Path, (device, inode, seconds, nanos): Directory) -> PathBuf {
    out.with_file_name(format!(
        ".exact-build-{device:x}-{inode:x}-{seconds:x}-{nanos:x}.json"
    ))
}

/// The newest record of a build that made this directory. A record's name ends in the time of the
/// directory's last change, so one from before a file was added or removed has an older name.
fn latest(out: &Path, (device, inode, ..): Directory) -> Option<PathBuf> {
    let made = format!(".exact-build-{device:x}-{inode:x}-");
    let beside = fs::read_dir(out.parent()?).ok()?.flatten();
    let own = beside.filter(|entry| entry.file_name().to_string_lossy().starts_with(&made));
    own.map(|entry| entry.path()).max()
}

fn directory(path: &Path) -> io::Result<Directory> {
    let stamp = crate::assets::Stamp::read(path, true)?;
    if !stamp.is_dir {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    Ok(stamp.key)
}

pub fn refusal(message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(ids::SESSION_WHY_UNANSWERED, message)
        .lost("No build record was read.")
        .fix(Fix::command(
            "Bake the original app to a fresh output directory",
            Applicability::None,
            ["exact", "--static-web", "build", "APP", "--out", "DIR"],
        ))
}

fn read(out: &Path, app: Option<&Path>, toolchain: Option<&str>) -> Result<Receipt, String> {
    // The output rename commits a staged receipt and its artifacts together.
    let out = out
        .canonicalize()
        .map_err(|_| "The output has no build record")?;
    let actual = directory(&out).map_err(|_| "The output has no build record")?;
    // Only a build that replaces the output compares each file with the record.
    let replacing = toolchain.is_none();
    let earlier = replacing.then(|| latest(&out, actual)).flatten();
    let record = earlier.unwrap_or_else(|| sidecar(&out, actual));
    let bytes = fs::read(&record).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => match unpublished(&out, "", &BTreeMap::new()) {
            Ok(Some(name)) if replacing => format!("The output holds {name} but has no record"),
            _ => "The output has no build record, or files were added or removed since the build"
                .into(),
        },
        _ => format!("Cannot read the build record: {error}"),
    })?;
    let mut receipt: Receipt =
        serde_json::from_slice(&bytes).map_err(|_| "The build record is truncated or invalid")?;
    if toolchain.is_some_and(|toolchain| receipt.toolchain != toolchain) {
        return Err("The build record belongs to a different toolchain revision".into());
    }
    if let Some(app) = app {
        let app = app
            .canonicalize()
            .map_err(|_| "Cannot resolve the app directory")?;
        if receipt.app != app_digest(&app) && Path::new(&receipt.app) != app {
            return Err("The build record belongs to a different app".into());
        }
    }
    if sidecar(&out, receipt.directory) != record
        || Path::new(&receipt.build.target).file_name() != out.file_name()
    {
        return Err("The build record belongs to a different output directory".into());
    }
    receipt.build.target = out.to_string_lossy().into();
    match receipt.build.steps.as_slice() {
        [step] if step.name == "publication" && step.status == BuildStatus::Rebuilt => {}
        _ => {
            return Err("The build record must mark the standalone publication step rebuilt".into())
        }
    }
    Ok(receipt)
}

pub fn why(out: &Path, app: Option<&Path>, toolchain: &str) -> Result<BuildRecord, String> {
    Ok(read(out, app, Some(toolchain))?.build)
}

fn app_digest(app: &Path) -> String {
    digest(app.as_os_str().as_encoded_bytes())
}

/// The first entry under `dir` that is not a file published with these bytes.
fn unpublished(
    dir: &Path,
    prefix: &str,
    files: &BTreeMap<String, String>,
) -> io::Result<Option<String>> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            let found = unpublished(&entry.path(), &format!("{name}/"), files)?;
            if found.is_some() {
                return Ok(found);
            }
        } else if !kind.is_file() || files.get(&name) != Some(&digest(&fs::read(entry.path())?)) {
            return Ok(Some(name));
        }
    }
    Ok(None)
}

impl Receipt {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        recording: &Recording<'_>,
        key: &str,
        app: PathBuf,
        inputs: BTreeMap<String, Vec<u8>>,
        assets: &crate::assets::Cache,
        app_data_wasm_sha256: Option<&str>,
        plan: &crate::plan::Plan,
        enumerated_urls: Vec<String>,
    ) -> Result<Self, Box<Diagnostic>> {
        let previous = recording
            .previous
            .map(|out| read(out, Some(&app), Some(recording.toolchain)))
            .transpose()
            .map_err(refusal)?;
        if let Some(before) = &previous {
            crate::static_pages::check_url_continuity(
                plan,
                &before.enumerated_urls,
                &enumerated_urls,
            )?;
        }
        let mut sources = BTreeMap::new();
        let mut input_digests: BTreeMap<_, _> = inputs
            .into_iter()
            .map(|(file, bytes)| {
                let digest = digest(&bytes);
                if let Ok(text) = String::from_utf8(bytes) {
                    sources.insert(digest.clone(), text);
                }
                (file, digest)
            })
            .collect();
        for (name, asset) in assets {
            let digest = || asset.digest.clone();
            input_digests.entry(name.clone()).or_insert_with(digest);
        }
        let mut changed = Vec::new();
        if let Some(before) = &previous {
            let files: BTreeSet<_> = before
                .input_digests
                .keys()
                .chain(input_digests.keys())
                .collect();
            for file in files {
                let (old, new) = (before.input_digests.get(file), input_digests.get(file));
                // No range is known without the old text, or for bytes that are not text.
                let range = || {
                    let old = kept_source(&app, old?)?;
                    let new = new.map_or(Some(""), |new| sources.get(new).map(String::as_str))?;
                    BuildInput::changed(file, &old, new)?.range
                };
                if old != new {
                    changed.push(BuildInput {
                        file: file.clone(),
                        range: range(),
                    });
                }
            }
        }
        if previous
            .as_ref()
            .is_some_and(|before| before.app_data_wasm_sha256.as_deref() != app_data_wasm_sha256)
        {
            changed.push(BuildInput {
                file: crate::app_data::WASM_DIGEST.into(),
                range: None,
            });
        }
        Ok(Self {
            toolchain: recording.toolchain.into(),
            app: app_digest(&app),
            root: app,
            sources,
            directory: (0, 0, 0, 0),
            build: BuildRecord {
                target: String::new(),
                key: key.into(),
                previous_key: previous.map(|r| r.build.key),
                steps: vec![BuildStep {
                    name: "publication".into(),
                    status: BuildStatus::Rebuilt,
                    inputs: changed,
                    #[cfg(not(target_os = "ios"))]
                    reason: None,
                    #[cfg(not(target_os = "ios"))]
                    elapsed_ms: None,
                }],
                #[cfg(not(target_os = "ios"))]
                publication: None,
            },
            input_digests,
            _inputs: Default::default(),
            app_data_wasm_sha256: app_data_wasm_sha256.map(str::to_owned),
            enumerated_urls,
            files: BTreeMap::new(),
            started: Some(Instant::now()),
        })
    }

    /// Checks that `out` holds only what an earlier build of this app published there, from any
    /// toolchain. Returns that build's sidecar.
    pub(crate) fn check_replaceable(&self, out: &Path) -> Result<PathBuf, String> {
        // Collecting the components drops a trailing slash, which would follow the link.
        let entry: PathBuf = out.components().collect();
        if entry.is_symlink() {
            return Err("The output is a symbolic link".into());
        }
        let before = read(out, Some(&self.root), None)?;
        match unpublished(out, "", &before.files) {
            Ok(None) => Ok(sidecar(Path::new(&before.build.target), before.directory)),
            Ok(Some(name)) => Err(format!(
                "The last build did not write {name} as it is now. Move that file elsewhere and build again"
            )),
            Err(error) => Err(format!("Cannot read the output: {error}")),
        }
    }

    /// Keeps this build's text for the next `--previous`. An app that cannot be written to still
    /// builds; its next record names the changed files without their ranges.
    fn keep_sources(&self) {
        for (digest, text) in &self.sources {
            let path = source(&self.root, digest);
            if !path.exists() {
                let _ = fs::create_dir_all(path.parent().unwrap());
                let _ = fs::write(path, text);
            }
        }
        let _ = fs::write(source(&self.root, ".gitignore"), "*\n");
    }

    pub(crate) fn stage(
        mut self,
        out: &Path,
        stage: &Path,
        files: BTreeMap<String, String>,
    ) -> Result<tempfile::TempPath, Box<Diagnostic>> {
        #[cfg(not(target_os = "ios"))]
        if let (Some(started), Some(step)) = (self.started, self.build.steps.first_mut()) {
            step.elapsed_ms = Some(started.elapsed().as_millis() as u64);
        }
        let parent = stage
            .parent()
            .unwrap()
            .canonicalize()
            .map_err(write_refusal)?;
        let out = parent.join(
            out.file_name()
                .ok_or_else(|| write_refusal("missing output name"))?,
        );
        self.build.target = (out.file_name().and_then(|name| name.to_str()))
            .ok_or_else(|| write_refusal("use a UTF-8 output name"))?
            .into();
        self.directory = directory(stage).map_err(write_refusal)?;
        self.files = files;
        self.keep_sources();
        let mut staged = tempfile::NamedTempFile::new_in(parent).map_err(write_refusal)?;
        let mut writer = BufWriter::new(&mut staged);
        serde_json::to_writer(&mut writer, &self).map_err(write_refusal)?;
        writer
            .into_inner()
            .map_err(write_refusal)?
            .flush()
            .map_err(write_refusal)?;
        let sidecar = sidecar(&out, self.directory);
        staged.persist_noclobber(&sidecar).map_err(write_refusal)?;
        tempfile::TempPath::try_from_path(sidecar).map_err(write_refusal)
    }
}

fn write_refusal(error: impl std::fmt::Display) -> Box<Diagnostic> {
    crate::diagnostic::refusal(
        crate::diagnostic::IO,
        format!("Cannot write the build record: {error}"),
        "Choose a fresh output in a writable directory",
    )
    .into()
}
