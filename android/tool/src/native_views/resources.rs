//! AAPT2 resolves Android library resource names and emits the IDs consumed by the final APK.
use crate::{verify, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Default)]
pub(super) struct Resources(pub(super) BTreeMap<String, super::libraries::Pin>);

#[derive(Default)]
pub(super) struct Linked {
    pub(super) inventory: Option<Vec<u8>>,
    pub(super) components: Option<[u8; 32]>,
}

impl Resources {
    pub(super) fn link(&self, dir: &Path, release: &[u8], components: bool) -> Result<Linked> {
        if self.0.is_empty() && !components {
            return Ok(Linked::default());
        }
        let origins = self.0.values().map(|a| a.via.as_str());
        let names = origins.collect::<Vec<_>>().join(", ");
        self.build(dir, release, components).map_err(|e| {
            if names.is_empty() {
                format!("Android manifest: {e}")
            } else {
                format!("Android resources in {names}: {e}")
            }
        })
    }

    fn build(&self, dir: &Path, release: &[u8], components: bool) -> Result<Linked> {
        let aapt2 = std::env::var_os("EXACT_AAPT2")
            .ok_or("expected the SDK aapt2 from the Android builder")?;
        let android = std::env::var_os("EXACT_ANDROID_JAR").ok_or("missing android.jar")?;
        let package = crate::hybrid_verify::build_package()?;
        let tmp = dir.join(".resources");
        let resources = tmp.join("res");
        let archives = self.0.values().map(|a| tmp.join(&a.digest).join("res"));
        // Without a library's resources, the builder compiles the icon and the widgets itself.
        let own = ["EXACT_ANDROID_ICON", "EXACT_ANDROID_WIDGETS"].into_iter();
        let own = own
            .filter_map(std::env::var_os)
            .filter(|_| !self.0.is_empty());
        for (idx, input) in archives.chain(own.map(Into::into)).enumerate() {
            for kind in fs::read_dir(&input).map_err(io)? {
                let kind = kind.map_err(io)?.file_name();
                let folder = resources.join(&kind);
                fs::create_dir_all(&folder).map_err(io)?;
                for file in fs::read_dir(input.join(&kind)).map_err(io)? {
                    let file = file.map_err(io)?;
                    // Values files contribute symbols, while every other resource uses its filename.
                    let target = if kind.to_string_lossy().starts_with("values") {
                        folder.join(format!("aar_{idx}_{}", file.file_name().to_string_lossy()))
                    } else {
                        folder.join(file.file_name())
                    };
                    if target.exists() {
                        bail!("duplicate resource {}", target.display());
                    }
                    fs::rename(file.path(), target).map_err(io)?;
                }
            }
        }
        join_styleables(&resources.join("values"))?;
        for kind in fs::read_dir(&resources).into_iter().flatten() {
            let kind = kind.map_err(io)?;
            if kind.file_name().to_string_lossy().starts_with("values") {
                drop_repeats(&kind.path())?;
            }
        }
        let archive = dir.join("resources.zip");
        fs::create_dir_all(&tmp).map_err(io)?;
        let xml = tmp.join("AndroidManifest.xml");
        let manifest = fs::read_to_string(dir.join("AndroidManifest.xml")).map_err(io)?;
        fs::write(
            &xml,
            manifest.replace("\"EXACT_PACKAGE\"", &format!("\"{package}\"")),
        )
        .map_err(io)?;
        let preview = tmp.join("preview.apk");
        let java = tmp.join("java");
        let mut link = Command::new(&aapt2);
        link.args(["link", "-I"])
            .arg(android)
            .arg("--manifest")
            .arg(xml)
            .arg("-o")
            .arg(&preview);
        if !self.0.is_empty() {
            run(Command::new(&aapt2)
                .args(["compile", "--dir"])
                .arg(&resources)
                .arg("-o")
                .arg(&archive))?;
            let packages = self.0.keys().cloned().collect::<Vec<_>>().join(":");
            link.arg("--java")
                .arg(&java)
                .arg("--extra-packages")
                .arg(packages)
                .arg("--emit-ids")
                .arg(dir.join("resource-ids.txt"))
                // R8 does not read a layout, so it needs a rule for each class that one names.
                .args(["--proguard-minimal-keep-rules", "--proguard"])
                .arg(dir.join("layouts.pro"))
                .arg(archive);
            for ext in [".json", ".ttf", ".otf"] {
                link.args(["-0", ext]);
            }
        }
        // The manifest can name one of these resources.
        let small = dir.join(super::channels::SOUNDS);
        link.args(small.exists().then_some(small));
        run(&mut link)?;
        let mut linked = Linked::default();
        if components {
            let dump = super::output(
                Command::new(aapt2)
                    .args(["dump", "xmltree", "--file", "AndroidManifest.xml"])
                    .arg(&preview),
                "inspect Android components",
            )?;
            let tree = std::str::from_utf8(&dump).map_err(|e| e.to_string())?;
            linked.components = Some(crate::hybrid_verify::component_tree(tree).0.ok_or("Missing approved components in Android manifest preview. Check the SDK build tools.")?);
        }
        if self.0.is_empty() {
            fs::remove_dir_all(tmp).map_err(io)?;
            return Ok(linked);
        }
        let classes = tmp.join("classes");
        fs::create_dir(&classes).map_err(io)?;
        let mut compiler = Command::new("javac");
        compiler.args(["--release", "8", "-d"]).arg(&classes);
        for package in self.0.keys() {
            compiler.arg(java.join(package.replace('.', "/")).join("R.java"));
        }
        run(&mut compiler)?;
        run(Command::new("jar")
            .arg("cf")
            .arg(dir.join("resources.jar"))
            .arg("-C")
            .arg(classes)
            .arg("."))?;
        let receipt = Receipt::preview(&fs::read(preview).map_err(io)?, release)?;
        let bytes = serde_json::to_vec(&receipt).map_err(|e| e.to_string())?;
        fs::write(dir.join("ExactResources.json"), &bytes).map_err(io)?;
        fs::remove_dir_all(tmp).map_err(io)?;
        linked.inventory = Some(bytes);
        Ok(linked)
    }
}

/// aapt2 refuses a second declaration of a value, even an equal one, such as `autofill` in two
/// libraries of Compose. As in a Gradle build, the app gets one. A `msgid` numbers a text for its
/// translators and is no part of the value. aapt2 still refuses a library that repeats its own.
pub(crate) fn drop_repeats(values: &Path) -> Result<()> {
    let (mut earlier, mut own) = (BTreeSet::new(), BTreeSet::new());
    let mut library = String::new();
    for (file, text) in xml_files(values)? {
        // The files of a library have one prefix, such as `aar_3_`, and follow each other.
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let prefix: String = name.split_inclusive('_').take(2).collect();
        if prefix != library {
            earlier.append(&mut own);
            library = prefix;
        }
        let Ok(document) = roxmltree::Document::parse(&text) else {
            continue;
        };
        let mut repeats = Vec::new();
        for item in document
            .root_element()
            .children()
            .filter(|i| i.is_element())
        {
            let mut attributes = (item.attributes())
                .filter(|a| a.name() != "msgid")
                .map(|a| (a.name().to_string(), a.value().to_string()))
                .collect::<Vec<_>>();
            attributes.sort();
            let content = (item.first_child().zip(item.last_child()))
                .map(|(first, last)| text[first.range().start..last.range().end].to_string());
            let value = (item.tag_name().name().to_string(), attributes, content);
            let repeated = earlier.contains(&value);
            if own.insert(value) && repeated {
                repeats.push(item.range());
            }
        }
        if repeats.is_empty() {
            continue;
        }
        let mut kept = text.clone();
        for range in repeats.into_iter().rev() {
            kept.replace_range(range, "");
        }
        fs::write(file, kept).map_err(io)?;
    }
    Ok(())
}

/// The files of a folder in the order of their names, without those that are not text. aapt2 names
/// what is wrong with a file that this cannot read.
fn xml_files(folder: &Path) -> Result<Vec<(PathBuf, String)>> {
    let mut files = Vec::new();
    for file in fs::read_dir(folder).into_iter().flatten() {
        let file = file.map_err(io)?.path();
        if let Ok(text) = fs::read_to_string(&file) {
            files.push((file, text));
        }
    }
    files.sort();
    Ok(files)
}

/// aapt2 accepts one declaration of each styleable, and libraries can share a name, such as
/// `SearchView` in AppCompat and Material Components. As in a Gradle build, the app gets one
/// styleable with the attributes of all. An attribute's format stays in its library's file, where
/// aapt2 compares it with the others.
pub(crate) fn join_styleables(values: &Path) -> Result<()> {
    let files = xml_files(values)?;
    let documents = files
        .iter()
        .map(|(_, text)| roxmltree::Document::parse(text));
    let documents: Vec<_> = documents.collect();
    let mut styleables: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for (at, document) in documents.iter().enumerate() {
        let resources = document.iter().flat_map(|d| d.root_element().children());
        for item in resources.filter(|item| item.has_tag_name("declare-styleable")) {
            let name = item.attribute("name").unwrap_or_default();
            styleables.entry(name).or_default().push((at, item));
        }
    }
    let mut joined = String::new();
    let mut edits = vec![BTreeMap::new(); files.len()];
    for (name, items) in styleables.iter().filter(|(_, items)| items.len() > 1) {
        let mut names = BTreeSet::new();
        for (at, item) in items {
            let mut formats = String::new();
            for attribute in item.children().filter(|a| a.has_tag_name("attr")) {
                let key = attribute.attribute("name").unwrap_or_default();
                names.insert(key);
                // Android defines the attributes that have its prefix, such as `android:text`.
                let format = attribute.has_attribute("format")
                    || attribute.children().any(|child| child.is_element());
                if format && !key.contains(':') {
                    formats += &files[*at].1[attribute.range()];
                }
            }
            edits[*at].insert(item.range().start, (item.range(), formats));
        }
        joined += &format!("<declare-styleable name=\"{name}\">");
        joined.extend(names.iter().map(|key| format!("<attr name=\"{key}\"/>")));
        joined += "</declare-styleable>";
    }
    if joined.is_empty() {
        return Ok(());
    }
    for ((file, text), edits) in files.iter().zip(edits) {
        let mut text = text.clone();
        for (range, formats) in edits.into_values().rev() {
            text.replace_range(range, &formats);
        }
        fs::write(file, text).map_err(io)?;
    }
    let joined = format!("<resources>{joined}</resources>");
    fs::write(values.join("joined_styleables.xml"), joined).map_err(io)
}

fn io(e: std::io::Error) -> String {
    e.to_string()
}

fn run(cmd: &mut Command) -> Result<()> {
    super::output(cmd, &format!("{:?}", cmd.get_program())).map(drop)
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[derive(Deserialize, Serialize, PartialEq, Eq, Default)]
#[serde(deny_unknown_fields)]
pub(crate) struct Receipt {
    pub(crate) modules: String,
    pub(crate) files: BTreeMap<String, String>,
}

impl Receipt {
    pub(crate) fn preview_files(bytes: &[u8]) -> Result<BTreeMap<String, String>> {
        Ok(Self::preview(bytes, &[])?.files)
    }

    fn preview(bytes: &[u8], release: &[u8]) -> Result<Self> {
        let invalid = "invalid compiled Android resources";
        let dir = crate::hybrid_verify::hybrid_directory(Cursor::new(bytes), 2)?;
        let mut receipt = Self {
            modules: digest(release),
            ..Self::default()
        };
        // The compiler preview reads the declared entries only.
        for item in dir.entries(bytes, None, invalid).take(dir.count) {
            let item = item?;
            if item.name != "AndroidManifest.xml" {
                receipt.record(&item)?;
            }
        }
        Ok(receipt)
    }

    pub(crate) fn record(&mut self, item: &verify::Entry<'_>) -> Result<()> {
        const EXTENSIONS: &[&str] = &[
            "png", "jpg", "jpeg", "webp", "gif", "xml", "ttf", "otf", "json", "txt", "ogg", "wav",
            "mp3",
        ];
        if item.name != "resources.arsc"
            && !item.name.strip_prefix("res/").is_some_and(|rest| {
                let Some((folder, file)) = rest.split_once('/') else {
                    return false;
                };
                // aapt2 names a drawable that is written inside `outer.xml` `$outer__0.xml`.
                let nested = file.strip_prefix('$').filter(|file| file.ends_with(".xml"));
                let file = nested.unwrap_or(file);
                let raw =
                    folder == "raw" || folder.strip_prefix("raw-").is_some_and(|q| !q.is_empty());
                !folder.is_empty()
                    && !file.is_empty()
                    && !file.starts_with('.')
                    && folder
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+'))
                    && file
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_'))
                    && match file.rsplit_once('.') {
                        None => raw,
                        Some((stem, "binarypb" | "glsl")) => raw && !stem.contains('.'),
                        Some((_, ext)) => EXTENSIONS.contains(&ext),
                    }
            })
        {
            bail!("unsupported Android APK resource {}", item.name);
        }
        let value = format!(
            "{}:{}:{}",
            item.method,
            item.uncompressed_len,
            digest(item.data)
        );
        self.files.insert(item.name.to_string(), value);
        Ok(())
    }

    pub(crate) fn verify(mut self, manifest: Option<&[u8]>, modules: Option<&[u8]>) -> Result<()> {
        let Some(bytes) = manifest else {
            let sounds = format!("res/raw/{}", super::channels::SOUND);
            let icon = format!("/{}.", super::channels::ICON);
            // A gradient written inside the vector drawable.
            let nested = format!("/${}__", super::channels::ICON);
            let own = |name: &String| {
                name == "resources.arsc"
                    || name == super::network::FILE
                    || super::backup::owns(name)
                    || name == super::car::FILE
                    || name == crate::activity::LOCALES
                    || name.contains("/exact_app_icon.")
                    || ["res/drawable-", "res/mipmap-"]
                        .iter()
                        .any(|kind| name.starts_with(kind) && name.contains("/exact_app_icon_"))
                    || name.contains("/exact_widget")
                    || name == crate::hybrid_verify::TV_BANNER
                    || name.starts_with(&sounds)
                    || name.contains(&icon)
                    || name.contains(&nested)
            };
            if !self.files.keys().all(own) {
                return Err("Android library resources require ExactResources.json".into());
            }
            return Ok(());
        };
        self.modules = digest(modules.ok_or("resource inventory without Android providers")?);
        let expected: Self =
            serde_json::from_slice(bytes).map_err(|e| format!("ExactResources.json: {e}"))?;
        if self != expected {
            return Err("compiled Android resources disagree with ExactResources.json".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
