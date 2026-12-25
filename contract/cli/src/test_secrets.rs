//! The secrets a hostless test may name (LLP 1172.009 E5, E12).
use contract_syntax::{Span, Step};
use std::path::Path;

/// The secret names an app declares.
pub struct SecretNames {
    /// The `auth.secret` in `app.json`.
    pub account: Option<String>,
    /// The `secret.keep` grants.
    pub kept: Vec<String>,
}

impl SecretNames {
    /// Read the declarations of the app in `root`.
    pub fn read(root: &Path) -> Result<Self, String> {
        Ok(Self {
            account: crate::Manifest::read(root)?.auth()?.map(|a| a.secret),
            kept: crate::kept_secret_names(root),
        })
    }

    /// Whether the app declares `name`.
    pub fn allows(&self, name: &str) -> bool {
        self.account.as_deref() == Some(name) || self.kept.iter().any(|key| key == name)
    }
}

/// Every secret step whose name the app in `root` does not declare.
pub fn check_test_secrets<'a>(
    root: &Path,
    steps: impl Iterator<Item = &'a Step>,
) -> Vec<(Span, String)> {
    let mut steps = steps
        .filter_map(|step| Some((step.span(), step.secret_step()?)))
        .peekable();
    let Some(&(first, _)) = steps.peek() else {
        return vec![];
    };
    let names = match SecretNames::read(root) {
        Ok(names) => names,
        Err(why) => return vec![(first, why)],
    };
    steps
        .filter(|(_, (_, name))| !names.allows(name))
        .map(|(span, (word, name))| {
            (span, format!("`{word}` needs a declared name. Declare `secret.keep {name}` or use the name in app.json auth.secret."))
        })
        .collect()
}
