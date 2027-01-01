//! The carrier checks the execution mode even on an immutable template hit.
//! Only a cold load needs to check the digest and the IBC sections again.
use exact_js_api::{CompiledModule, EngineConfig, RuntimeFault, StatelessGrants};
use ibex_bc::verify_module_header;

pub(super) fn requires_profile(bytes: &[u8]) -> bool {
    !cfg!(exact_ibex_raw_only) && CompiledModule::has_profile(bytes)
}

pub(super) fn check_profile(
    bytes: &[u8],
    config: Option<&EngineConfig>,
) -> Result<(), RuntimeFault> {
    if requires_profile(bytes) && !config.is_some_and(|c| c.disable_eval && c.freeze_intrinsics) {
        let mode = if bytes.starts_with(CompiledModule::ACTOR_PROFILE) {
            "actor-capable"
        } else {
            "stateless"
        };
        return Err(RuntimeFault::InvalidBytecode {
            detail: format!("This module requires {mode} Ibex with disable_eval and freeze_intrinsics. Rebuild for this host."),
        });
    }
    Ok(())
}

pub(super) struct VerifiedModule<'a> {
    pub(super) ibc: &'a [u8],
    pub(super) grants: StatelessGrants,
    pub(super) fetch: Vec<String>,
    /// The `net.websocket` lines, for a session actor that names `WebSocket`.
    pub(super) sockets: Vec<String>,
    pub(super) secrets: Vec<String>,
    pub(super) direct: Vec<u8>,
}

pub(super) fn verified_module(bytes: &[u8]) -> Result<VerifiedModule<'_>, RuntimeFault> {
    let invalid = |detail: String| RuntimeFault::InvalidBytecode {
        detail: format!("invalid ibex3 bytecode: {detail}"),
    };
    let bytes = if cfg!(exact_ibex_raw_only) {
        bytes
    } else {
        CompiledModule::payload(bytes)?
    };
    let view = verify_module_header(bytes).map_err(|e| invalid(e.to_string()))?;
    let end = ibc_end(&view).ok_or_else(|| invalid("unbounded last section".into()))?;
    let Some(trailer) = bytes.get(end..).and_then(StatelessGrants::decode) else {
        return Err(invalid(format!(
            "{} bytes after the last section, which ends at {end}",
            bytes.len().saturating_sub(end)
        )));
    };
    let socket = |line: &String| line.starts_with("net.websocket ");
    let (sockets, fetch) = trailer.fetch.into_iter().partition(socket);
    Ok(VerifiedModule {
        ibc: &bytes[..end],
        grants: trailer.grants,
        fetch,
        sockets,
        secrets: trailer.secrets,
        direct: trailer.direct,
    })
}

/// IBC v2 layout sizes `ibex-bc` keeps private: a function's compact metadata entry, its
/// overflow entry, and the debug header's bit for four-byte stream offsets.
const SMALL_FUNC_META_SIZE: usize = 12;
const OVERFLOW_FUNC_META_SIZE: usize = 28;
const DEBUG_WIDE_OFFSETS: u32 = 1 << 31;

/// Where a verified artifact's last section ends: the compact function table (its entries,
/// the overflow entries and, under `IBC_FLAG_FUNC_PACKAGES`, a package id per function), then
/// the debug section (`IBC_FLAG_HAS_DEBUG`) and the capability manifest
/// (`IBC_FLAG_CAP_MANIFEST`), each present only when its flag is set, in the order
/// `ModuleBuilder::finish` writes them. Where the debug section begins is read from
/// `ModuleView::debug_section_off` as well; a disagreement means the sizes above no longer
/// match the format, and the artifact is refused.
fn ibc_end(view: &ibex_bc::ModuleView<'_>) -> Option<usize> {
    let read = |at: usize| -> Option<usize> {
        let word = view.bytes.get(at..at.checked_add(4)?)?;
        Some(u32::from_le_bytes(word.try_into().ok()?) as usize)
    };
    let header = &view.header;
    let functions = header.num_functions as usize;
    let overflow_at =
        (header.funcs_off as usize).checked_add(functions.checked_mul(SMALL_FUNC_META_SIZE)?)?;
    let overflows = read(overflow_at)?;
    let mut end = overflow_at
        .checked_add(4)?
        .checked_add(overflows.checked_mul(OVERFLOW_FUNC_META_SIZE)?)?;
    if header.flags & ibex_bc::IBC_FLAG_FUNC_PACKAGES != 0 {
        end = end.checked_add(functions.checked_mul(4)?)?;
    }
    if header.flags & ibex_bc::IBC_FLAG_HAS_DEBUG != 0 {
        if view.debug_section_off()? != end {
            return None;
        }
        // A source string id, then the stream length with the wide-offsets bit.
        let stream_word = read(end.checked_add(4)?)? as u32;
        let stream = (stream_word & !DEBUG_WIDE_OFFSETS) as usize;
        end = end.checked_add(8)?;
        if stream > 0 {
            let stride = if stream_word & DEBUG_WIDE_OFFSETS != 0 {
                4
            } else {
                2
            };
            end = end.checked_add(functions.checked_add(1)?.checked_mul(stride)?)?;
        }
        if header.flags & ibex_bc::IBC_FLAG_DEBUG_FUNC_FILE != 0 {
            end = end.checked_add(functions.checked_mul(4)?)?;
        }
        end = end.checked_add(stream)?;
    }
    if header.flags & ibex_bc::IBC_FLAG_CAP_MANIFEST != 0 {
        let caps = read(end.checked_add(4)?)?;
        end = end.checked_add(8)?;
        // Each capability is a package id and a spec, each a `u32` length and its bytes.
        for _ in 0..caps.checked_mul(2)? {
            end = end.checked_add(4)?.checked_add(read(end)?)?;
        }
    }
    Some(end)
}

/// Check the IBC header and every section's bounds before creating a VM.
/// Only the optional Exact grant section may follow the Ibex sections.
pub fn verify_ibc_bytes(bytes: &[u8]) -> Result<(), RuntimeFault> {
    verified_module(bytes).map(drop)
}

/// The grants carried by the selected app module, including its stateless capabilities.
pub fn grant_lines(bytes: &[u8]) -> Result<Vec<String>, RuntimeFault> {
    let module = verified_module(bytes)?;
    let mut lines = module.fetch;
    lines.extend(module.sockets);
    lines.extend(module.secrets);
    if module.grants.clock {
        lines.push("clock".into());
    }
    if module.grants.crypto_random {
        lines.push("crypto.random".into());
    }
    Ok(lines)
}

/// The `net.fetch` grant lines a verified module carries for its HTTP capability.
pub fn fetch_grants(bytes: &[u8]) -> Result<Vec<String>, RuntimeFault> {
    verified_module(bytes).map(|module| module.fetch)
}

/// The `net.websocket` grant lines a verified module carries for the sockets of its actor.
pub fn socket_grants(bytes: &[u8]) -> Result<Vec<String>, RuntimeFault> {
    verified_module(bytes).map(|module| module.sockets)
}

/// The `secret.keep` grant lines a verified module carries for `exact:secrets`.
pub fn secret_grants(bytes: &[u8]) -> Result<Vec<String>, RuntimeFault> {
    verified_module(bytes).map(|module| module.secrets)
}

/// Whether a verified module carries an `XD01` direct-function/table trailer (`exact:app`).
pub fn has_direct_trailer(bytes: &[u8]) -> Result<bool, RuntimeFault> {
    verified_module(bytes).map(|module| !module.direct.is_empty())
}

/// Whether the grants of a module let it send plain HTTP, to this device or to one on the local
/// network (LLP 1133.036 D5). An address there needs a grant of its own, so one that gives only
/// names or a scheme reaches neither.
pub fn grants_plain_http(bytes: &[u8]) -> Result<bool, RuntimeFault> {
    let grants = exact_grants::GrantSet::parse(&fetch_grants(bytes)?.join("\n"))
        .map_err(|detail| RuntimeFault::InvalidBytecode { detail })?;
    Ok(grants.allows_plain_http())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::IbexEngine;
    use exact_js_api::JsEngine;
    use exact_js_ibex_compile::compile_module;

    #[test]
    fn the_grant_list_includes_flags_and_each_bytecode_section() {
        let module = compile_module("app.js", "export function load() { return 1 }").unwrap();
        let origins = [
            "net.fetch https://api.example.test",
            "net.websocket wss://ws.example.test",
        ];
        let secret = "secret.keep totp.entries user-presence";
        let bytes = module
            .with_grants(StatelessGrants::BOTH)
            .with_fetch_grants(&origins.map(String::from))
            .with_secret_grants(&[secret.into()])
            .bytes;
        assert_eq!(
            grant_lines(&bytes).unwrap(),
            [origins[0], origins[1], secret, "clock", "crypto.random"]
        );
        assert!(grant_lines(&bytes[..bytes.len() - 1]).is_err());
    }

    #[cfg(exact_ibex_raw_only)]
    #[test]
    fn seeded_raw_only_reader_refuses_xsc1() {
        let raw = compile_module("app.js", "export function run(){ return 1 }").unwrap();
        let mut engine = IbexEngine::new(EngineConfig::default()).unwrap();
        engine.call_stateless(&raw, "run", &[], None).unwrap();
        let wrapped = raw.confined_stateless();
        assert!(!requires_profile(&wrapped.bytes));
        assert!(matches!(
            engine.call_stateless(&wrapped, "run", &[], None),
            Err(RuntimeFault::InvalidBytecode { .. })
        ));
    }

    #[cfg(not(exact_ibex_raw_only))]
    #[test]
    fn seeded_failed_initialization_drops_the_cache_and_pooled_vm() {
        let good = compile_module("app.js", "let n = 0; export function run(){ return ++n; }")
            .unwrap()
            .confined_stateless();
        let failed = compile_module(
            "init.js",
            "Date.now(); throw new Error('initialized'); export function run(){}",
        )
        .unwrap()
        .with_grants(StatelessGrants::CLOCK)
        .confined_stateless();
        let mut engine = IbexEngine::new(EngineConfig::default()).unwrap();
        let call = |e: &mut IbexEngine, m: &CompiledModule| e.call_stateless(m, "run", &[], None);
        let first = call(&mut engine, &good).unwrap();
        assert_eq!(engine.live_vm_count(), 1);
        assert!(engine.cached.is_some());
        for _ in 0..2 {
            let error = call(&mut engine, &failed).unwrap_err();
            assert!(
                matches!(error, RuntimeFault::RuntimeError { ref detail, .. } if detail.contains("initialized")),
                "{error}"
            );
            assert_eq!(
                (engine.live_vm_count(), engine.cached.is_some()),
                (0, false)
            );
            assert_eq!(call(&mut engine, &good).unwrap(), first);
        }
    }
}

pub(crate) fn system_intl(view: &ibex_bc::ModuleView<'_>) -> (bool, bool) {
    let mut intl = false;
    let mut locale = false;
    let mut names = false;
    for i in 0..view.header.num_strings {
        match view.string_entry(i).map(|s| s.raw) {
            Some(b"Intl") => intl = true,
            Some(b"Locale") => locale = true,
            Some(b"DisplayNames") => names = true,
            _ => {}
        }
        if intl && locale && names {
            break;
        }
    }
    (intl && locale, intl && names)
}
