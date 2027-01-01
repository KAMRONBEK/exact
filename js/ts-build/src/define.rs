//! Bundle-time literals without a global process shim (LLP 1209.001 D1).
use crate::{bundle_error, BuildError, BuildMode};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Explicit public configuration embedded in the bundle. Never supply secrets.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct PublicEnv {
    pub(crate) system_locale: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) omitted_exports: Vec<String>,
    process: BTreeMap<String, String>,
    settings: BTreeMap<String, Option<String>>,
    contract_reads: BTreeSet<String>,
}

impl PublicEnv {
    /// Exports declared in Contract only on other platforms.
    pub fn with_omitted_exports(mut self, names: &[String]) -> Self {
        self.omitted_exports = names.to_vec();
        self
    }

    /// Build for a carrier that can resolve likely subtags with system data.
    pub fn with_system_locale(mut self) -> Self {
        self.system_locale = true;
        self
    }

    pub fn new() -> Self {
        Self::default()
    }

    /// Manifest values are available only as import.meta.env.NAME.
    pub fn for_app(
        settings: BTreeMap<String, Option<String>>,
        contract_reads: impl IntoIterator<Item = String>,
    ) -> Self {
        Self {
            settings,
            contract_reads: contract_reads.into_iter().collect(),
            ..Self::default()
        }
    }

    pub(super) fn check(
        &self,
        app: &Path,
        entry: &str,
        reads: &BTreeSet<String>,
    ) -> Result<(), BuildError> {
        check_settings(
            app,
            entry,
            &self.settings,
            reads,
            |key| self.contract_reads.contains(key),
            None,
        )
    }

    pub(super) fn declarations<'a>(&self, types: &'a str) -> Cow<'a, str> {
        let mut types = Cow::Borrowed(types);
        if !self.settings.is_empty() {
            declare_settings(types.to_mut(), &self.settings);
        }
        types
    }

    /// Accept an ASCII identifier of at most 128 bytes and a value of at most
    /// 4,096 bytes. Reserved keys cannot override the mode or introduce a shim.
    pub fn insert(
        &mut self,
        key: impl Into<String>,
        value: impl Into<String>,
    ) -> Result<(), BuildError> {
        let key = key.into();
        let value = value.into();
        let first = |b: u8| b.is_ascii_alphabetic() || b == b'_';
        if key.len() > 128
            || !key.bytes().next().is_some_and(first)
            || !key.bytes().all(|b| first(b) || b.is_ascii_digit())
            || matches!(key.as_str(), "NODE_ENV" | "process")
        {
            return Err(BuildError::new(
                "contract-ts-public-env",
                "use a public environment key matching [A-Za-z_][A-Za-z0-9_]*, at most 128 bytes; NODE_ENV and process are reserved",
            ));
        }
        if value.len() > 4096 {
            return Err(BuildError::new(
                "contract-ts-public-env",
                "reduce the public environment value to at most 4096 bytes",
            ));
        }
        self.process.insert(key, value);
        Ok(())
    }

    pub fn try_from_pairs<K: Into<String>, V: Into<String>>(
        pairs: impl IntoIterator<Item = (K, V)>,
    ) -> Result<Self, BuildError> {
        let mut env = Self::new();
        for (key, value) in pairs {
            env.insert(key, value)?;
        }
        Ok(env)
    }

    /// Declared public keys, excluding the built-in NODE_ENV.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        let additional = self
            .settings
            .keys()
            .filter(|key| *key != "NODE_ENV" && !self.process.contains_key(*key));
        self.process.keys().chain(additional).map(String::as_str)
    }
}

/// Replace only environment property reads, preserving `typeof process` probes.
pub fn define_args(mode: BuildMode, public_env: &PublicEnv) -> Vec<String> {
    let mode = match mode {
        BuildMode::Release => "production",
        BuildMode::Development { .. } => "development",
    };
    let public = public_env
        .process
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()));
    std::iter::once(("NODE_ENV", mode))
        .chain(public)
        .map(|(key, value)| {
            let literal = serde_json::to_string(value).expect("strings serialize as JSON literals");
            format!("--define:process.env.{key}={literal}")
        })
        .chain(setting_args(&public_env.settings))
        .collect()
}

pub(super) fn declare_settings(types: &mut String, settings: &BTreeMap<String, Option<String>>) {
    types.push_str("\ndeclare global { interface ImportMeta { readonly env: {\n");
    for key in settings.keys() {
        types.push_str(&format!("readonly {key}?: string;\n"));
    }
    types.push_str("} } }\n");
}

pub(super) fn check_settings(
    app: &Path,
    current: &str,
    settings: &BTreeMap<String, Option<String>>,
    reads: &BTreeSet<String>,
    contract_read: impl Fn(&str) -> bool,
    mut probes: Option<&mut BTreeSet<PathBuf>>,
) -> Result<(), BuildError> {
    if reads.contains("") {
        return Err(bundle_error(
            "Read each public setting as import.meta.env.NAME",
        ));
    }
    if let Some(key) = reads.iter().find(|key| !settings.contains_key(*key)) {
        return Err(bundle_error(format!("Declare {key} in app.json env")));
    }
    let mut unread: Vec<_> = settings
        .keys()
        .filter(|key| !reads.contains(*key) && !contract_read(key))
        .collect();
    // One manifest covers all hosts. Only stage another entry if it could explain an
    // unread setting, and keep the current entry's reads from its original snapshot.
    for entry in ["app.ts", "share.ts", "watchos.ts"] {
        if unread.is_empty() {
            break;
        }
        if entry == current {
            continue;
        }
        let path = app.join(entry);
        if let Some(paths) = &mut probes {
            paths.insert(path.clone());
        }
        if !path.is_file() {
            continue;
        }
        let staged = crate::snapshot::stage(
            app,
            entry,
            None,
            Some(&mut Default::default()),
            probes.as_deref_mut(),
        )
        .map_err(|mut error| {
            error.message = format!("{entry}: {}", error.message);
            error
        })?;
        unread.retain(|key| !staged.work.env_reads.contains(*key));
    }
    if let Some(key) = unread.first() {
        return Err(bundle_error(format!(
            "Remove unused {key} from app.json env"
        )));
    }
    Ok(())
}

pub(super) fn setting_args(
    settings: &BTreeMap<String, Option<String>>,
) -> impl Iterator<Item = String> + '_ {
    settings.iter().map(|(key, value)| {
        let literal = value
            .as_ref()
            .map_or_else(|| "undefined".into(), |v| serde_json::json!(v).to_string());
        format!("--define:import.meta.env.{key}={literal}")
    })
}
