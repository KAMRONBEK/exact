//! A save that changes only words in an existing table (LLP 1243.001 D5).
use crate::{assets, provenance::Provenance};
use exact_plan::Plan;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

type Inputs = BTreeMap<String, Vec<u8>>;

pub(crate) fn digest(inputs: &Inputs, assets: &assets::Cache) -> Sha256 {
    let mut digest = Sha256::new();
    digest.update(b"exact-static-web-v1\0");
    for (name, bytes) in inputs {
        digest.update((name.len() as u64).to_le_bytes());
        digest.update(name);
        digest.update((bytes.len() as u64).to_le_bytes());
        digest.update(bytes);
    }
    assets::fingerprint(&mut digest, assets, inputs);
    digest
}

// The publisher also scans the string pool for features and asset names.
fn scanned(text: &str) -> bool {
    use exact_core_plan::presentation::{cancels_presses, swipe_haptic};
    crate::projection::props::artwork::symbol_name(text).is_some()
        || crate::tint::mentions_accent(text)
        || crate::commands::smooth(text)
        || assets::picture(text).is_some()
        || cancels_presses(text)
        || swipe_haptic(text)
        || text.trim_start().starts_with("light-dark(")
        || matches!(
            text,
            contract_lower::dataset::PAN_KEY | contract_lower::dataset::PAN_START_KEY
        )
        || text.contains(['#', ';'])
        || text.chars().any(char::is_control)
}

pub(crate) struct Edit {
    root: PathBuf,
    inputs: Inputs,
    plan: Plan,
    shared: BTreeSet<String>,
    pub(crate) paths: Vec<PathBuf>,
}

impl Edit {
    pub(crate) fn new(app: &Path, inputs: &Inputs, plan: &Plan) -> Box<Self> {
        // A string interned by code, a key or another table cannot move independently.
        let mut stripped = plan.clone();
        for row in stripped.texts.iter_mut() {
            row.text = row.key;
        }
        stripped.compact_strings();
        let mut shared: BTreeSet<_> = stripped.strings.iter().map(str::to_owned).collect();
        let mut seen = BTreeSet::new();
        for row in &plan.texts {
            if !seen.insert(row.text.0) {
                shared.insert(plan.str(row.text).into());
            }
        }
        Box::new(Self {
            root: app.join("strings"),
            inputs: inputs.clone(),
            plan: plan.clone(),
            shared,
            paths: Vec::new(),
        })
    }

    pub(crate) fn publish(
        &mut self,
        old: &Path,
        out: &Path,
        path: &Path,
        assets: &assets::Cache,
    ) -> Option<Vec<String>> {
        if path.parent()? != self.root
            || path.extension()? != "json"
            || !path.symlink_metadata().ok()?.is_file()
        {
            return None;
        }
        let tag = path.file_stem()?.to_str()?;
        let locale = self
            .plan
            .locales
            .iter()
            .find(|row| self.plan.str(row.name) == tag)?;
        let source = format!("strings/{tag}.json");

        let bytes = fs::read(path).ok()?;
        let read = |bytes: &[u8]| serde_json::from_slice::<BTreeMap<String, String>>(bytes).ok();
        let before = read(self.inputs.get(&source)?)?;
        let after = read(&bytes)?;
        if !before.keys().eq(after.keys()) {
            return None;
        }
        let rows = &self.plan.texts[locale.texts.start as usize..][..locale.texts.len as usize];
        let mut replacements = BTreeMap::new();
        let mut used: BTreeSet<_> = self.plan.strings.iter().collect();
        for (key, text) in &after {
            let prev = &before[key];
            if prev == text {
                continue;
            }
            for (key, prev, text) in contract_lower::message_edits(key, tag, prev, text)? {
                let Ok(i) = rows.binary_search_by_key(&key.as_str(), |row| self.plan.str(row.key))
                else {
                    continue;
                };
                // A selector can also appear in an arm as the first substitution in the app.
                let substitutes = |s: &str| exact_plan::strings::placeholders(s).next().is_some();
                if substitutes(prev) != substitutes(text)
                    || prev.contains('\\') != text.contains('\\')
                    || scanned(prev)
                    || scanned(text)
                    || self.shared.contains(prev)
                    || !used.insert(text)
                    || self.plan.str(rows[i].text) != prev
                {
                    return None;
                }
                replacements.insert(key, (rows[i].text.0 as usize, text));
            }
        }
        // The caller drops this cache on any failure, including a failed link.
        let mut changed = BTreeMap::new();
        let mut tags = Vec::new();
        // Only a base edit can also change another file. Search its sorted
        // keys before reading a file that may have all its own translations.
        let base = locale.name == self.plan.locales[0].name;
        for row in self
            .plan
            .locales
            .iter()
            .filter(|r| base || r.name == locale.name)
        {
            let own = &self.plan.texts[row.texts.start as usize..][..row.texts.len as usize];
            let mut edits = replacements
                .iter()
                .filter(|(key, _)| {
                    row.name == locale.name
                        || own
                            .binary_search_by_key(&key.as_str(), |t| self.plan.str(t.key))
                            .is_err()
                })
                .peekable();
            if edits.peek().is_none() {
                continue;
            }
            let file = PathBuf::from(format!("exact-texts/{}.json", self.plan.str(row.name)));
            let mut table: BTreeMap<String, serde_json::Value> =
                serde_json::from_slice(&fs::read(old.join(&file)).ok()?).ok()?;
            for (key, (_, text)) in edits {
                *table.get_mut(key)? = (*text).into();
            }
            changed.insert(file, serde_json::to_vec(&table).ok()?);
            tags.push(self.plan.str(row.name).to_owned());
        }
        for (id, text) in replacements.into_values() {
            self.plan.strings.set(id, text);
        }
        self.inputs.insert(source, bytes);
        let mut hash = digest(&self.inputs, assets);
        hash.update(self.plan.encode());
        hash.update([1]);
        let mut provenance: Provenance =
            serde_json::from_slice(&fs::read(old.join("provenance.json")).ok()?).ok()?;
        provenance.inputs_sha256 = format!("{:x}", hash.finalize());
        let mut stage = tempfile::tempdir_in(out.parent()?).ok()?;
        link(old, stage.path(), Path::new(""), &changed).ok()?;
        for (file, bytes) in changed {
            fs::write(stage.path().join(file), bytes).ok()?;
        }
        fs::write(
            stage.path().join("provenance.json"),
            serde_json::to_vec(&provenance).ok()?,
        )
        .ok()?;
        fs::rename(stage.path(), out).ok()?;
        stage.disable_cleanup(true);
        Some(tags)
    }
}

fn link(
    old: &Path,
    out: &Path,
    dir: &Path,
    edited: &BTreeMap<PathBuf, Vec<u8>>,
) -> std::io::Result<()> {
    for entry in fs::read_dir(old.join(dir))? {
        let entry = entry?;
        let name = dir.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            fs::create_dir(out.join(&name))?;
            link(old, out, &name, edited)?;
        } else if !edited.contains_key(&name) && name != Path::new("provenance.json") {
            fs::hard_link(entry.path(), out.join(name))?;
        }
    }
    Ok(())
}
