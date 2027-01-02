//! Forbidden-global build admission for native JS bundles (LLP 1198 D3).
#![forbid(unsafe_code)]

use exact_js_admit::{admit_source, GrantedCapabilities, ModuleOrigin};
use exact_js_api::RuntimeFault;

/// Ibex requests some imports before erasing TypeScript. Remove only imports
/// known to be declarations so a standalone test needs no external tools.
pub fn standalone_source(source: &str) -> Result<std::borrow::Cow<'_, str>, RuntimeFault> {
    let imports =
        exact_js_admit::contract_types::Imports::read(std::path::Path::new("app.ts"), source)
            .for_runtime()
            .map_err(RuntimeFault::runtime_error)?;
    let mut source = std::borrow::Cow::Borrowed(source);
    if !imports.is_empty() {
        imports.erase(source.to_mut());
    }
    Ok(source)
}

/// Browser globals intentionally omitted on native runtimes (LLP 1198 D3; LLP 1172.005 E17).
pub const FORBIDDEN_GLOBALS: [&str; 4] = ["window", "navigator", "document", "self"];

/// Static build-time check for unguarded forbidden browser globals.
/// Accepts guarded feature checks (`typeof window !== "undefined"`) and refuses unguarded
/// reads by name using `exact_js_admit`'s full ECMAScript lexer and admission pass so
/// backslash-escaped quotes, template literals, comments, and Unicode escapes cannot bypass it.
pub fn check_forbidden_globals(source: &str) -> Result<(), RuntimeFault> {
    let report = admit_source(
        source,
        ModuleOrigin::AppAuthored,
        GrantedCapabilities {
            clock: true,
            timers: true,
            crypto_random: true,
        },
    );
    for finding in &report.findings {
        if FORBIDDEN_GLOBALS.contains(&finding.symbol.as_str()) {
            return Err(RuntimeFault::ForbiddenGlobal {
                name: finding.symbol.clone(),
            });
        }
        // Fail closed if lexing itself aborted (e.g. malformed escape or unterminated literal)
        // so a syntax anomaly earlier in the file cannot hide a later forbidden global.
        if finding.reason.contains("unknown syntax build-refused")
            || finding.reason.contains("malformed")
            || finding.reason.contains("unterminated")
        {
            return Err(RuntimeFault::ForbiddenGlobal {
                name: finding.symbol.clone(),
            });
        }
    }
    Ok(())
}

pub fn stateless_grants(grants: GrantedCapabilities) -> exact_js_api::StatelessGrants {
    exact_js_api::StatelessGrants {
        clock: grants.clock,
        crypto_random: grants.crypto_random,
    }
}

/// Standalone test entries skip bundling. Check the app itself before handing
/// its bytecode to the session, with the same grant declaration as a bundle.
pub fn admit_standalone(text: &str) -> Result<exact_js_api::StatelessGrants, RuntimeFault> {
    let (source, grants) = exact_js_admit::entry_source(
        std::path::Path::new("app.ts"),
        text,
        GrantedCapabilities::default(),
    )
    .map_err(|e| RuntimeFault::runtime_error(e.located("app.ts", text)))?;
    if let Err(finding) = exact_js_admit::check_standalone(&source, grants) {
        return Err(RuntimeFault::ForbiddenGlobal {
            name: format!(
                "{} at app.ts:{} ({})",
                finding.symbol, finding.line, finding.reason
            ),
        });
    }
    Ok(stateless_grants(grants))
}
