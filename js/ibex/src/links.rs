//! Native prelude selection for a fixed app module. A host that accepts
//! replacement bytecode keeps the full prelude.

use exact_plan::code_links::{NO_DIGEST, NO_NORMALIZE, NO_STATELESS_PROFILE, NO_URL};
use ibex_bc::decode::{decode_inst, DecodedOp};
use ibex_bc::{verify_module_header, ModuleView};

/// Return the native prelude selection to append to the product's core links.
/// A missing or undecodable program cannot prove a binding unreachable.
pub fn for_module(ibc: &[u8]) -> String {
    omitted(ibc).unwrap_or_default().concat()
}

fn omitted(ibc: &[u8]) -> Option<Vec<&'static str>> {
    let module = crate::verified_module(ibc).ok()?;
    let view = verify_module_header(module.ibc).ok()?;
    let crypto = module.grants.crypto_random;
    let (mut url, mut digest, mut normalize, mut global) = (false, false, false, false);
    for i in 0..view.header.num_strings {
        match view.string_entry(i)?.raw {
            b"URL" | b"URLSearchParams" => url = true,
            // Admission requires a direct call with a static member name (LLP 1192 D3).
            b"digest" => digest = true,
            b"normalize" => normalize = true,
            b"globalThis" => global = true,
            _ => {}
        }
    }
    let global = global || reads_global(&view)?;
    let mut omitted = Vec::new();
    let (locale, names) = crate::artifact::system_intl(&view);
    omitted.extend((!locale).then_some(exact_plan::code_links::NO_LOCALE));
    omitted.extend((!names).then_some(exact_plan::code_links::NO_DISPLAY_NAMES));
    omitted.extend((!url && !global).then_some(NO_URL));
    omitted.extend((!crypto || !digest && !global).then_some(NO_DIGEST));
    omitted.extend((!normalize).then_some(NO_NORMALIZE));
    omitted.extend((!crate::artifact::requires_profile(ibc)).then_some(NO_STATELESS_PROFILE));
    Some(omitted)
}

/// Whether the program holds the global object, which can reach a binding by a computed name.
fn reads_global(view: &ModuleView<'_>) -> Option<bool> {
    for i in 0..view.header.num_functions {
        let code = view.function_code(&view.function_meta(i)?)?;
        let mut pc = 0;
        while pc < code.len() {
            let inst = decode_inst(code, pc).ok()?;
            pc += inst.len;
            let DecodedOp::LoadGlobal(global) = inst.op else {
                continue;
            };
            // The compiler reads a named global through the register that receives it.
            // The object does not outlive the read, and the name is in the string table.
            let named = pc < code.len()
                && matches!(decode_inst(code, pc).ok()?.op,
                    DecodedOp::GetById { dst, obj, .. } if dst == global && obj == global);
            if !named {
                return Some(true);
            }
        }
    }
    Some(false)
}
