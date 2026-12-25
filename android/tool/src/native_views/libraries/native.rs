//! Native libraries that an app approves in its selected Android archives (LLP 1172.008.003 D3).

use super::{Rules, Runtime};
use crate::Result;
use exact_module_schema::local;
use serde::Deserialize;
use std::collections::btree_map::{BTreeMap, Entry};
use std::path::Path;

/// Libraries with JNI count on these rules from Android's `proguard-android-optimize.txt` and from
/// `androidx.annotation`. Native code finds the classes and methods by name.
const RULES: [(&str, &str); 5] = [
    (
        "-keepclasseswithmembernames,includedescriptorclasses class ",
        "** { native <methods>; }",
    ),
    ("-keep @androidx.annotation.Keep class ", "** { *; }"),
    (
        "-keepclasseswithmembers class ",
        "** { @androidx.annotation.Keep <methods>; }",
    ),
    (
        "-keepclasseswithmembers class ",
        "** { @androidx.annotation.Keep <fields>; }",
    ),
    (
        "-keepclasseswithmembers class ",
        "** { @androidx.annotation.Keep <init>(...); }",
    ),
];

#[derive(Deserialize)]
pub(super) struct Native {
    source: String,
    /// The Maven coordinate of the archive, or its path in the module.
    owner: String,
    entry: String,
    digest: String,
}

#[derive(Default)]
pub(super) struct Natives {
    /// Whether a selected archive has the approved entry.
    approved: BTreeMap<(String, String), bool>,
    /// The digest and the first source of each file name.
    selected: BTreeMap<String, (String, String)>,
}

impl Natives {
    pub(super) fn for_app(app: &Path) -> Result<Self> {
        let approved = local::android_contributions(app)?;
        Ok(Self {
            approved: approved.into_iter().map(|key| (key, false)).collect(),
            ..Self::default()
        })
    }

    pub(super) fn add(&mut self, id: &str, native: Native, stage: Option<&Path>) -> Result<()> {
        let source = format!("{id} -> {}", native.source);
        let key = (native.owner, native.entry);
        let Some(used) = self.approved.get_mut(&key) else {
            let (owner, entry) = key;
            bail!("{source}: missing approval for a native library. Add {entry:?} to the list for {owner:?} in app.json android.contributions or use a library without native code.");
        };
        *used = true;
        let name = key.1.rsplit('/').next().unwrap();
        match self.selected.entry(name.into()) {
            Entry::Occupied(first) if first.get().0 != native.digest => {
                bail!(
                    "{source}: this file differs from {}. Select one version of {name}.",
                    first.get().1
                );
            }
            Entry::Occupied(_) => return Ok(()),
            Entry::Vacant(slot) => {
                slot.insert((native.digest, source.clone()));
            }
        };
        if let Some(dir) = stage {
            let bytes =
                std::fs::read(dir.join("jni").join(name)).map_err(|e| format!("{source}: {e}"))?;
            crate::verify::elf(&bytes)
                .map_err(|e| format!("{source}: {e}, or use another version of the library."))?;
        }
        Ok(())
    }

    pub(super) fn check(&self, errors: &mut Vec<String>) {
        for ((owner, entry), used) in &self.approved {
            if !used {
                errors.push(format!("app.json android.contributions: no selected library {owner:?} has {entry:?}. Correct the entry or remove it."));
            }
        }
    }

    /// The digest of each file, for the receipt.
    pub(super) fn publish(&self, runtime: &mut Runtime) {
        if self.selected.is_empty() {
            return;
        }
        runtime.natives = self
            .selected
            .iter()
            .map(|(name, (digest, _))| (name.clone(), digest.clone()))
            .collect();
        // The caller of a native method can be in another archive than its library. Line 0 marks
        // rules that no library wrote.
        runtime.rules.push(Rules {
            source: "app.json android.contributions".into(),
            scope: runtime.classes.keys().cloned().collect(),
            directives: RULES
                .iter()
                .map(|&(head, spec)| (head.into(), spec.into(), None, 0))
                .collect(),
            omitted: vec![],
        });
    }
}

#[cfg(test)]
mod tests;
