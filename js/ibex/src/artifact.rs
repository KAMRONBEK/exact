//! The carrier checks the execution mode even on an immutable template hit.
//! Only a cold load needs to check the digest and the IBC sections again.
use exact_js_api::{CompiledModule, EngineConfig, RuntimeFault, StatelessGrants};
use ibex_bc::verify_module_header;

pub(super) fn requires_profile(bytes: &[u8]) -> bool {
    !cfg!(exact_ibex_raw_only) && bytes.starts_with(CompiledModule::STATELESS_PROFILE)
}

pub(super) fn check_profile(
    bytes: &[u8],
    stateless: Option<&EngineConfig>,
) -> Result<(), RuntimeFault> {
    if requires_profile(bytes) && !stateless.is_some_and(|c| c.disable_eval && c.freeze_intrinsics)
    {
        return Err(RuntimeFault::InvalidBytecode {
            detail: "This module requires stateless Ibex with disable_eval and freeze_intrinsics. Rebuild for this host.".into(),
        });
    }
    Ok(())
}

pub(super) struct VerifiedModule<'a> {
    pub(super) ibc: &'a [u8],
    pub(super) grants: StatelessGrants,
    pub(super) fetch: Vec<String>,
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
    let Some((grants, fetch)) = bytes.get(end..).and_then(StatelessGrants::decode) else {
        return Err(invalid(format!(
            "{} bytes after the last section, which ends at {end}",
            bytes.len().saturating_sub(end)
        )));
    };
    Ok(VerifiedModule {
        ibc: &bytes[..end],
        grants,
        fetch,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::IbexEngine;
    use exact_js_api::JsEngine;
    use exact_js_ibex_compile::compile_module;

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
