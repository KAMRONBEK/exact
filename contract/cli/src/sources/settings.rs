//! Public build settings shared by Contract and bundled TypeScript (LLP 1218.000 D4).
use super::{name_error, Loader};
use crate::workspace_policy::{read_bounded_under, ActivePolicy};
use crate::CompileError;
use contract_syntax::{File, SourceWord, Span};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

const FILES: [&str; 2] = [".env.local", ".env"];

fn declared(manifest: &Value) -> Result<BTreeMap<&str, bool>, String> {
    let mut keys = BTreeMap::new();
    let Some(env) = manifest.get("env") else {
        return Ok(keys);
    };
    for entry in env
        .as_array()
        .ok_or("List public settings in app.json env")?
    {
        let name = entry
            .as_str()
            .or_else(|| entry["name"].as_str())
            .ok_or("Give each app.json env entry a name")?;
        let launch = entry["launch"] == true;
        if !name.starts_with(|c: char| c.is_ascii_uppercase())
            || !name
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
            || (launch && name.starts_with("EXACT_"))
            || keys.insert(name, launch).is_some()
        {
            return Err(format!("Invalid or duplicate app.json env name {name:?}"));
        }
    }
    Ok(keys)
}

/// The settings the app in `root` declares, as this process's environment has them. An
/// unreadable manifest has none here: compiling the app reports it.
pub fn environment_settings(root: &Path) -> BTreeMap<String, Option<String>> {
    crate::Manifest::read(root)
        .and_then(|manifest| {
            let names = declared(&manifest.json)?.into_keys();
            Ok(names
                .map(|name| (name.to_owned(), std::env::var(name).ok()))
                .collect())
        })
        .unwrap_or_default()
}

fn resolve<'a>(
    app: &Path,
    keys: impl Iterator<Item = &'a str>,
    mut policy: Option<&mut ActivePolicy>,
) -> Result<BTreeMap<String, Option<String>>, String> {
    let mut values = BTreeMap::new();
    for name in keys {
        let value = std::env::var_os(name)
            .map(|v| v.into_string())
            .transpose()
            .map_err(|_| format!("Set {name} to UTF-8 text"))?;
        values.insert(name.to_owned(), value);
    }
    for file in FILES {
        if values.values().all(Option::is_some) {
            break;
        }
        let path = match app.join(file).canonicalize() {
            Ok(path) if path.starts_with(app) && path.is_file() => path,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            _ => return Err(format!("Keep {file} inside the app directory")),
        };
        let text = read_bounded_under(policy.as_deref_mut(), app, &path, false)
            .map_err(|e| format!("Cannot read {file}: {e}"))?;
        for line in text.lines() {
            if let Some((name, value)) = line.split_once('=') {
                if let Some(slot) = values.get_mut(name.trim()) {
                    slot.get_or_insert_with(|| value.trim().trim_matches(['"', '\'']).to_owned());
                }
            }
        }
    }
    Ok(values)
}

impl crate::SourceMap {
    /// Public API bases captured for this plan, before joining endpoint paths.
    pub fn api_bases(&self) -> &BTreeMap<String, String> {
        &self.parts().1.api_bases
    }

    /// Share the API bases captured by Contract with the app's TypeScript bundle.
    pub fn app_settings(&self) -> Result<BTreeMap<String, Option<String>>, String> {
        let fallback;
        let manifest = match self.admitted_manifest() {
            Some((manifest, _)) => manifest,
            None => {
                fallback = crate::Manifest::read(self.compiled_app_root())?;
                &fallback
            }
        };
        let keys = declared(&manifest.json)?;
        let bases = self.api_bases();
        let mut values = resolve(
            self.compiled_app_root(),
            keys.into_keys().filter(|key| !bases.contains_key(*key)),
            None,
        )?;
        values.extend(bases.iter().map(|(k, v)| (k.clone(), Some(v.clone()))));
        Ok(values)
    }
}

fn valid_base(value: &str) -> bool {
    !value.contains(['{', '}', '?', '#', '\\', '"', '<', '>'])
        && value.split('%').skip(1).all(|rest| {
            rest.as_bytes()
                .get(..2)
                .is_some_and(|pair| pair.iter().all(u8::is_ascii_hexdigit))
        })
        && !value.chars().any(|c| c.is_whitespace() || c.is_control())
        && contract_types::normalize_http_origin(value).is_ok()
        && exact_grants::origin_of(value).is_ok()
}

fn refused(span: Span) -> impl Fn(String) -> CompileError {
    move |message| name_error("source-line", message, span)
}

/// Each setting `reads` names, with where it is read first, as an API base.
fn read_bases(
    root: &Path,
    manifest: &Value,
    reads: &BTreeMap<String, Span>,
    policy: Option<&mut ActivePolicy>,
) -> Result<BTreeMap<String, String>, CompileError> {
    let Some((first, &span)) = reads.first_key_value() else {
        return Ok(BTreeMap::new());
    };
    let fail = |message| refused(span)(format!("{first}: {message}"));
    let keys = declared(manifest).map_err(fail)?;
    for (key, &at) in reads {
        let message = match keys.get(key.as_str()) {
            Some(false) => continue,
            Some(true) => {
                format!("Remove launch from {key} in app.json to fix the API base at build time")
            }
            None => format!("Declare {key} in app.json env"),
        };
        return Err(refused(at)(message));
    }
    resolve(root, reads.keys().map(String::as_str), policy)
        .map_err(fail)?
        .into_iter()
        .map(|(key, value)| match value.filter(|s| valid_base(s)) {
            Some(value) => Ok((key, value)),
            None => Err(refused(reads[&key])(format!(
                "Set {key} to an absolute HTTP(S) API base with an optional path prefix"
            ))),
        })
        .collect()
}

/// The setting that starts a test's address, and the path after it.
fn leading_setting(address: &str) -> Option<(&str, Option<&str>)> {
    let (name, path) = address.strip_prefix("{env:")?.split_once('}')?;
    let plain = !name.contains('{') && !path.contains("{env:");
    plain.then_some((name, Some(path).filter(|p| !p.is_empty())))
}

/// Join the paths in the tests' request addresses to the API bases of the app in `root`.
pub(crate) fn resolve_test_addresses(file: &mut File, root: &Path) -> Result<(), CompileError> {
    let steps = file.tests.iter_mut().flat_map(|test| &mut test.steps);
    let mut addresses = Vec::new();
    let mut reads = BTreeMap::new();
    for step in file.launch.iter_mut().chain(steps) {
        let span = step.span();
        let Some(address) = step.address_mut().filter(|a| a.contains("{env:")) else {
            continue;
        };
        let Some((name, _)) = leading_setting(address) else {
            return Err(refused(span)(format!(
                "start the address with `{{env:NAME}}` and write its path after it in place of `{address}`"
            )));
        };
        reads.entry(name.to_owned()).or_insert(span);
        addresses.push(address);
    }
    let Some((first, &span)) = reads.first_key_value() else {
        return Ok(());
    };
    let manifest = crate::Manifest::read(root)
        .map_err(|message| refused(span)(format!("{first}: {message}")))?;
    let bases = read_bases(root, &manifest.json, &reads, None)?;
    for address in addresses {
        if let Some((name, path)) = leading_setting(address) {
            *address = SourceWord::api_url(&bases[name], path);
        }
    }
    Ok(())
}

impl Loader<'_, '_> {
    pub(super) fn load_api_bases(&mut self) -> Result<(), Vec<CompileError>> {
        let mut reads = BTreeMap::new();
        for unit in &self.units {
            if let Some(v) = unit.file.vnext() {
                for (key, span) in &v.api_settings {
                    reads.entry(key.clone()).or_insert(*span);
                }
            }
        }
        let Some((first, &span)) = reads.first_key_value() else {
            return Ok(());
        };
        let root = self.manifest_root;
        let manifest = match &self.sources.manifest {
            Some(m) => m,
            None => {
                let (m, bytes) =
                    crate::Manifest::read_with_source_in(root, self.cx.policy.as_mut())
                        .map_err(|message| vec![refused(span)(format!("{first}: {message}"))])?;
                self.sources.manifest_bytes = bytes;
                self.sources.manifest.insert(m)
            }
        };
        if let Some(paths) = &mut self.cx.observed_paths {
            paths.extend(FILES.map(|file| root.join(file)));
        }
        self.sources.api_bases = read_bases(root, &manifest.json, &reads, self.cx.policy.as_mut())
            .map_err(|error| vec![error])?;
        for unit in &mut self.units {
            for line in unit.file.sources.iter_mut().flat_map(|s| &mut s.lines) {
                let (key, path) = match line.words.as_slice() {
                    [SourceWord::ApiBase(key)] => (key, None),
                    [SourceWord::ApiBase(key), SourceWord::Quoted(path)] => {
                        (key, Some(path.as_str()))
                    }
                    _ => continue,
                };
                let url = SourceWord::api_url(&self.sources.api_bases[key], path);
                line.words = vec![SourceWord::Quoted(url)];
            }
        }
        Ok(())
    }
}
