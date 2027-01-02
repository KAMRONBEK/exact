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
pub(crate) const CANVAS_KEYBOARD: Id = warning(
    "web.canvas-keyboard",
    "A browser opens its keyboard only for a field",
);
pub(crate) const BUTTON_STYLE: Id = warning("web.button-style-ignored", "Button styles look alike");
pub(crate) const SHAKE_OFF: Id =
    warning("web.shake-off", "The app does not let its game read motion");
pub(crate) const MOTION_IGNORED: Id =
    warning("web.motion-ignored", "Web motion playback is unavailable");
pub(crate) const KEPT_OFF: Id = warning("web.kept-values-disabled", "Kept values are off");
pub(crate) const REPEATED: Id = error(
    "web.repeated-active-site",
    "An active plan site needs separate instances",
);
pub(crate) const CREDENTIAL_ADDRESS: Id = error(
    "web.credential-in-address",
    "A credential value can reach an address",
);
pub(crate) const INPUT: Id = error("web.input-invalid", "The static build input is invalid");
pub(crate) const APP_CODE: Id = error(
    "web.app-code",
    "The app.rs module did not compile or answers other sources than the Contract asks for",
);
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
    /// A refusal with its place in the sources.
    Located(Box<Diagnostic>),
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

    /// Refuses the import at `place` of a package of host operations, which works on `hosts`.
    /// `missing` is the reason if the web is not one of them.
    pub(crate) fn package_import(
        bundling: Option<&str>,
        package: &str,
        (hosts, missing): (Vec<&str>, Option<String>),
        place: (&str, &str, std::ops::Range<usize>),
    ) -> Self {
        use exact_module_schema::local::page_script;
        let message = page_script::refusal(bundling, package, &hosts, missing.as_deref());
        Self::located(&message, place)
    }

    /// Refuses the import at `at` in `text`, the source `file`.
    pub(crate) fn located(
        message: &str,
        (file, text, at): (&str, &str, std::ops::Range<usize>),
    ) -> Self {
        let mut diagnostic = refusal(STATIC, message, "Change the import that the message names");
        diagnostic.range = Some(exact_diag::Range::in_text(file, text, at.start, at.end));
        Self::Located(Box::new(diagnostic))
    }

    /// Changes what an author reads about the app. A fault of the tools stays as it is.
    pub(crate) fn app(self, text: impl FnOnce(String) -> String) -> Self {
        match self {
            Self::App(why) => Self::App(text(why)),
            other => other,
        }
    }

    pub(crate) fn report(self, app: impl FnOnce(String) -> Box<Diagnostic>) -> Box<Diagnostic> {
        match self {
            Self::App(why) => app(why),
            Self::Located(diagnostic) => diagnostic,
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
    let locate = |file: &std::path::Path, span| {
        let name = file.strip_prefix(app).unwrap_or(file).to_string_lossy();
        let text = session
            .and_then(|session| session.contract_overlay(file))
            .map(Cow::Borrowed)
            .or_else(|| std::fs::read_to_string(file).ok().map(Cow::Owned))?;
        let (start, end) = contract::edits::span_byte_range(&text, span)?;
        Some(exact_diag::Range::in_text(name, &text, start, end))
    };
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
        // An error about app.json has no place in it, and one about a script has.
        let kind = file.extension().and_then(|extension| extension.to_str());
        let script = !matches!(kind, None | Some("json" | "contract"));
        let place = script.then(|| locate(file, error.span)).flatten();
        diagnostic.range = place.or_else(|| {
            let text = std::fs::read_to_string(file).unwrap_or_default();
            Some(exact_diag::Range::in_text(name, &text, 0, text.len()))
        });
        return diagnostic;
    }
    let mut diagnostic = match error.id.as_str() {
        "compile-budget" => error
            .budget_diagnostic()
            .unwrap_or_else(|| refusal(INPUT, &error.message, &error.message)),
        "target-secret-header" => refusal(
            STATIC,
            error.message,
            "Let the same-origin backend add the header",
        ),
        "app-auth-required" => crate::admission::account_refusal(
            error.auth_required_construct().unwrap_or(&error.message),
            None,
        ),
        "contract-module-target-unsupported"
        | "manifest-grant-missing"
        | "manifest-grant-scope-owed" => {
            let mut diagnostic = refusal(INPUT, &error.message, &error.message);
            diagnostic.id = error.id;
            diagnostic
        }
        id => {
            // These messages end with the sentence that says what to write.
            let split =
                contract_lower::undescribed(id).and_then(|_| error.message.rsplit_once(". "));
            let general = "Repair the Contract source at the compiler's range";
            let (message, fix) = split.unwrap_or((&error.message, general));
            refusal(INPUT, message, fix)
        }
    };
    diagnostic.range = locate(file, error.span);
    diagnostic.related = (error.related.iter())
        .filter_map(|related| {
            Some(exact_diag::Related {
                range: locate(related.file.as_deref().unwrap_or(file), related.span)?,
                note: related.note.clone(),
            })
        })
        .collect();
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
