//! Which resource sources the runner, the host and the account subsystem answer.
use crate::TypeKind;

/// Sources answered by the runner, with a result shape selected by each reader.
pub const RUNNER_OWNED_SOURCES: &[&str] = &[
    "exactDelivery",
    "exactViewport",
    "exactGeometry",
    "exactNativeChain",
    "exactPage",
    "exactSurface",
    "exactCanvasPerformance",
    "exactTime",
    "exactTransport",
    "exactMIDI",
    "exactActivities",
    "startActivity",
    "updateActivity",
    "endActivity",
];

/// Whether the source is supplied by the host's account subsystem.
pub fn is_account_source(name: &str) -> bool {
    matches!(name, "exactAccount" | "exactSignIn" | "exactSignOut")
}

pub use is_account_source as account_source;

/// Whether the runner answers `name` ([`RUNNER_OWNED_SOURCES`]).
pub fn runner_owned_source(name: &str) -> bool {
    RUNNER_OWNED_SOURCES.contains(&name)
}

/// Whether a host supplies this source outside the app's data module.
pub fn host_owned_source(name: &str) -> bool {
    runner_owned_source(name) || is_account_source(name)
}

/// An admitted resource's answer boundary.
#[derive(Clone, Copy, Debug)]
pub enum ResourceSource {
    /// An ordinary app or declared source.
    Ordinary,
    /// A fact the runner itself answers.
    Runner,
    /// A fact the account host answers.
    Account,
    /// A declared fetch that can carry credentials.
    CredentialedFetch,
    /// An answer whose request reads account-scoped state.
    AccountDependent {
        /// Whether the dependent answer still comes from the host.
        host_owned: bool,
    },
}

impl ResourceSource {
    /// Classify a source name whose plan has no account-scoped resources.
    pub fn unscoped(name: &str) -> Self {
        if runner_owned_source(name) {
            Self::Runner
        } else {
            Self::Ordinary
        }
    }

    /// Whether this answer belongs to the running host.
    pub fn host_owned(self) -> bool {
        matches!(
            self,
            Self::Runner | Self::Account | Self::AccountDependent { host_owned: true }
        )
    }

    /// Whether this answer belongs to the current account.
    pub fn account_scoped(self) -> bool {
        matches!(
            self,
            Self::Account | Self::CredentialedFetch | Self::AccountDependent { .. }
        )
    }
}

/// The public fields a host may project from `exactAccount()`.
pub fn account_field(name: &str) -> Option<TypeKind> {
    match name {
        "state" | "subject" | "error" => Some(TypeKind::String),
        _ => None,
    }
}
