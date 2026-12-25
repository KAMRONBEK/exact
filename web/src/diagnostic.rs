use exact_diag::{Applicability, Class, Diagnostic, Fix, Id, Severity};
use exact_js_ts_build::BuildError;
use std::borrow::Cow;

// These rows await admission to the shared diagnostic catalogue (LLP 1172.025 A5).
const fn error(name: &'static str, title: &'static str) -> Id {
    Id {
        name,
        title,
        class: Class::Finding,
        severity: Severity::Error,
    }
}

const fn warning(name: &'static str, title: &'static str) -> Id {
    Id {
        severity: Severity::Warning,
        ..error(name, title)
    }
}

pub(crate) const STATIC: Id = error("web.static-required", "The route needs an active region");
pub(crate) const NOT_SEPARATE: Id = error(
    "web.route-not-separate",
    "A route the app requires to load separately does not",
);
pub(crate) const REGION_FALLBACK: Id =
    warning("web.region-fallback", "The full route session is published");
pub(crate) const SHARE_TARGET: Id = warning(
    "web.share-target-get",
    "The web share target accepts text fields over GET",
);
pub(crate) const REPEATED_SHEET: Id = warning(
    "web.repeated-sheet",
    "The route already declares this sheet",
);
pub(crate) const MOTION_IGNORED: Id =
    warning("web.motion-ignored", "Web motion playback is unavailable");
pub(crate) const REPEATED: Id = error(
    "web.repeated-active-site",
    "An active plan site needs separate instances",
);
pub(crate) const CREDENTIAL_ADDRESS: Id = error(
    "web.credential-in-address",
    "A credential value can reach an address",
);
pub(crate) const INPUT: Id = error("web.input-invalid", "The static build input is invalid");
pub(crate) const URL_CONTINUITY: Id = error(
    "web.url-continuity",
    "A previously published static URL was removed without a redirect",
);
pub(crate) const IO: Id = Id {
    name: "web.environment",
    class: Class::Environment,
    severity: Severity::Error,
    title: "The static build cannot finish",
};
pub(crate) const USAGE: Id = Id {
    name: "web.usage",
    class: Class::Usage,
    severity: Severity::Error,
    title: "The static operation needs different arguments",
};

pub(crate) fn reject_if(invalid: bool, reason: &'static str) -> Result<(), String> {
    if invalid {
        Err(reason.into())
    } else {
        Ok(())
    }
}

pub(crate) fn refusal(id: Id, message: impl Into<String>, fix: impl Into<String>) -> Diagnostic {
    let mut d = Diagnostic::new(id, message)
        .lost("No site is published.")
        .host_fact(
            "web",
            "This emitter supports static elements, declared URL/resource snapshots, document links, scalar action parameters, text input and declared asynchronous list resources.",
        )
        .fix(Fix::command(
            fix,
            Applicability::None,
            ["exact", "--static-web", "build", "APP", "--out", "DIRECTORY"],
        ));
    d.doc = "web/REFERENCE.md#refusals".into();
    d
}

pub(crate) fn invalid(message: impl Into<String>, fix: &str) -> Box<Diagnostic> {
    refusal(INPUT, message, fix).into()
}

pub(crate) fn unsupported(message: impl Into<String>, fix: &str) -> Box<Diagnostic> {
    refusal(STATIC, message, fix).into()
}

pub(crate) fn input_error(fix: &str) -> impl FnOnce(String) -> Box<Diagnostic> + '_ {
    move |why| invalid(why, fix)
}

/// Why the app's modules were refused. Tools that this machine cannot install or
/// start are no fault of the app, whichever module needed them first.
#[derive(Debug)]
pub(crate) enum Refused {
    App(String),
    Tools(BuildError),
}

impl From<String> for Refused {
    fn from(why: String) -> Self {
        Self::App(why)
    }
}

impl From<&str> for Refused {
    fn from(why: &str) -> Self {
        Self::App(why.into())
    }
}

impl From<BuildError> for Refused {
    fn from(error: BuildError) -> Self {
        Self::build(error, |error| error.to_string())
    }
}

impl Refused {
    pub(crate) fn build(error: BuildError, app: impl FnOnce(BuildError) -> String) -> Self {
        if error.code.starts_with("toolchain.") {
            Self::Tools(error)
        } else {
            Self::App(app(error))
        }
    }

    pub(crate) fn report(self, app: impl FnOnce(String) -> Box<Diagnostic>) -> Box<Diagnostic> {
        match self {
            Self::App(why) => app(why),
            Self::Tools(error) => tools_unavailable(error),
        }
    }
}

pub(crate) fn tools_unavailable(error: BuildError) -> Box<Diagnostic> {
    let remedy = if error.code == "toolchain.execute" {
        "Allow this computer to run the tool that the message names, then run again"
    } else {
        "Make the toolchain origin reachable and run again. Remove a damaged part from the toolchain cache first"
    };
    let id = Id {
        name: error.code,
        title: "The TypeScript tools are unavailable",
        ..IO
    };
    let mut refused = Diagnostic::new(id, error.message).lost("The app's modules were not built.");
    refused.doc = "web/REFERENCE.md#refusals".into();
    Box::new(refused.fix(Fix::command(
        remedy,
        Applicability::None,
        ["exact", "check", "web", "APP/app.contract"],
    )))
}

pub(crate) fn compiler_refusal(
    error: contract::CompileError,
    entry: &std::path::Path,
    app: &std::path::Path,
    session: Option<&contract::CompileSession>,
) -> Diagnostic {
    if error.id == "target-account-unsupported" {
        for fix in [contract::WEB_FIX, contract::WEB_PATHS] {
            if let Some(message) = error.message.strip_suffix(&format!(". {fix}")) {
                return refusal(STATIC, message, fix);
            }
        }
        return refusal(STATIC, &error.message, contract::WEB_FIX);
    }
    let file = error.file.as_deref().unwrap_or(entry);
    let name = file.strip_prefix(app).unwrap_or(file).to_string_lossy();
    if error.pass == "app" && error.id != "app-auth-required" {
        let (pointer, remedy) = error
            .message
            .strip_prefix('/')
            .and_then(|_| error.message.split_once(": "))
            .map_or((None, error.message.as_str()), |(pointer, remedy)| {
                (Some(pointer.into()), remedy)
            });
        let mut diagnostic = refusal(INPUT, &error.message, remedy);
        diagnostic.id = error.id;
        diagnostic.actual = pointer;
        let text = std::fs::read_to_string(file).unwrap_or_default();
        diagnostic.range = Some(exact_diag::Range::in_text(name, &text, 0, text.len()));
        return diagnostic;
    }
    let mut diagnostic = match error.id.as_str() {
        "target-secret-header" => refusal(
            STATIC,
            error.message,
            "Let the same-origin backend add the header",
        ),
        "app-auth-required" => crate::admission::account_refusal(
            error.auth_required_construct().unwrap_or(&error.message),
            None,
        ),
        "contract-module-target-unsupported" => {
            let mut diagnostic = refusal(INPUT, &error.message, &error.message);
            diagnostic.id = error.id;
            diagnostic
        }
        _ => refusal(
            INPUT,
            error.message,
            "Repair the Contract source at the compiler's range",
        ),
    };
    let text = session
        .and_then(|session| session.contract_overlay(file))
        .map(Cow::Borrowed)
        .or_else(|| std::fs::read_to_string(file).ok().map(Cow::Owned));
    diagnostic.range = text.and_then(|text| {
        let (start, end) = contract::edits::span_byte_range(&text, error.span)?;
        Some(exact_diag::Range::in_text(name, &text, start, end))
    });
    diagnostic
}

pub fn usage(message: impl Into<String>) -> exact_op::Envelope {
    build_usage(message, false)
}

pub fn build_usage(message: impl Into<String>, maps: bool) -> exact_op::Envelope {
    let diagnostic = if maps {
        let mut diagnostic = Diagnostic::new(USAGE, message)
            .lost("No site is published.")
            .fix(Fix::command(
                "Keep the JSON report with source maps outside the published directory",
                Applicability::None,
                [
                    "exact",
                    "--static-web",
                    "build",
                    "APP",
                    "--out",
                    "DIRECTORY",
                    "--map",
                    "--json",
                ],
            ));
        diagnostic.doc = "web/REFERENCE.md#private-typescript-source-maps".into();
        diagnostic
    } else {
        refusal(
            USAGE,
            message,
            "Use build APP --out NEW_DIRECTORY [--dev] [--fragment ID] [--previous DIRECTORY] [--agent-manifest] [--json [--map]]",
        )
    };
    exact_op::Envelope::new(
        None,
        exact_op::Outcome::refused(vec![diagnostic]),
        exact_op::Receipt {
            tool: "exact-static-web".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            argv: Vec::new(),
            input: serde_json::Value::Null,
            elapsed_ms: 0,
        },
        false,
    )
}
