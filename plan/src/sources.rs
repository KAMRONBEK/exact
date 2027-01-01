//! Which resource sources the runner, the host and the account subsystem answer.
use crate::{Plan, SourcesRow, TypeKind};

/// The choices of the widgets of one `kind` on the Home Screen, `placedWidgets(kind="…")`.
pub const PLACED_WIDGETS: &str = "placedWidgets";

/// How many updates of the window the screen has shown, and how many were late, `exactFrames()`.
pub const FRAMES: &str = "exactFrames";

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
    PLACED_WIDGETS,
    FRAMES,
    crate::COMMIT_TEXT_RANGE,
    crate::SHARE_SEND,
    crate::PERMISSION_SEND,
    crate::LOAD_MODEL_SEND,
    crate::UNLOAD_MODEL_SEND,
];

/// The `document` of a source that answers an `Image`, which has no GraphQL operation: the reply is
/// a picture's bytes and not JSON.
pub const PICTURE: &str = "image/*";

/// The request-template marker filled with the operation id at send time.
pub const OPERATION_MARKER: &str = "{operation}";

/// The name that the author gave `source`, for a message. The compiler ends the name of a copy of
/// a declared source with `@optional` (LLP 1212).
pub fn authored_source(source: &str) -> &str {
    source.strip_suffix("@optional").unwrap_or(source)
}

impl crate::Plan {
    /// Named answer types that an update and its rollback must both read.
    pub fn kept_answers(&self) -> impl Iterator<Item = (&str, crate::TypesId)> {
        #[cfg(exact_kept_mutations)]
        return self.kept_mutations.iter().map(|row| {
            let mutation = &self.mutations[row.mutation.0 as usize];
            (self.str(mutation.name), mutation.ty)
        });
        #[cfg(not(exact_kept_mutations))]
        core::iter::empty()
    }
    /// Whether the plan declares operations that survive interruption.
    pub fn has_kept_mutations(&self) -> bool {
        #[cfg(exact_kept_mutations)]
        return !self.kept_mutations.is_empty();
        #[cfg(not(exact_kept_mutations))]
        false
    }

    /// Whether this request uses the reserved marker rather than an authored parameter.
    pub fn fetch_uses_operation(&self, fetch: &crate::FetchesRow) -> bool {
        !self
            .fetch_parts(fetch.params)
            .any(|(name, _)| name == "operation")
            && (self.str(fetch.url).contains(OPERATION_MARKER)
                || self
                    .fetch_parts(fetch.headers)
                    .any(|(_, value)| value.contains(OPERATION_MARKER)))
    }

    /// Whether a declared request includes a reserved operation id.
    pub fn source_uses_operation(&self, source: crate::SourcesId) -> bool {
        self.fetches
            .iter()
            .find(|f| f.source == source)
            .is_some_and(|f| self.fetch_uses_operation(f))
    }

    /// Whether the reply to `fetch` is a picture. Its host keeps the bytes and answers the resource
    /// with the JSON of an `Image`: `src`, `width` and `height`.
    pub fn answers_picture(&self, fetch: &crate::FetchesRow) -> bool {
        self.str(fetch.document) == PICTURE && self.str(fetch.body) != "graphql"
    }

    /// Whether any source answers an `Image`.
    pub fn has_pictures(&self) -> bool {
        self.fetches.iter().any(|f| self.answers_picture(f))
    }

    /// Whether this is the built-in `TextRange`. An app's own type of that name has no such field.
    pub fn is_text_range(&self, id: crate::TypesId) -> bool {
        let ty = self.type_(id);
        self.str(ty.name) == crate::TEXT_RANGE
            && (ty.fields.iter().last())
                .is_some_and(|f| self.str(self.field(f).name) == crate::TEXT_RANGE_TEXT)
    }

    /// Whether an action of this app can receive a range of a field's text.
    pub fn uses_text_ranges(&self) -> bool {
        (0..self.types.len()).any(|i| self.is_text_range(crate::TypesId(i as u32)))
    }
}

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

impl Plan {
    /// Sources the app's data module implements, in declaration order.
    pub fn app_sources(&self) -> impl Iterator<Item = &SourcesRow> {
        self.sources.iter().filter(|row| {
            let name = self.str(row.name);
            !host_owned_source(name)
                && self.fetch_named(name).is_none()
                && self.module_named(name).is_none()
        })
    }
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
