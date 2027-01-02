//! Validate the standalone Rust query module before publishing it.
use crate::app_data::rust_module::MEMORY;
use wasmparser::{Parser, Payload, Validator};

/// The worker gives the module nothing, so a module that asks for something cannot start.
pub(crate) fn check(module: &[u8]) -> Result<(), String> {
    Validator::new()
        .validate_all(module)
        .map_err(|e| format!("Rust built an invalid WebAssembly module: {e}"))?;
    let mut memories = 0;
    for payload in Parser::new(0).parse_all(module) {
        match payload.map_err(|e| e.to_string())? {
            Payload::ImportSection(imports) => {
                let names = imports.into_iter().map(|import| {
                    let import = import.map_err(|e| e.to_string())?;
                    Ok(format!("{}.{}", import.module, import.name))
                });
                let names = names.collect::<Result<Vec<_>, String>>()?;
                if !names.is_empty() {
                    return Err(format!(
                        "the module imports {}, which only a JavaScript binding provides. Turn off the crate feature that uses it, such as `js`",
                        names.join(", ")
                    ));
                }
            }
            Payload::StartSection { .. } => {
                return Err("the module has a start function".into());
            }
            Payload::MemorySection(section) => {
                for memory in section {
                    let memory = memory.map_err(|e| e.to_string())?;
                    memories += 1;
                    let limit = MEMORY / 65_536;
                    if memory.shared
                        || memory.memory64
                        || memory.maximum.is_none_or(|most| most > limit)
                    {
                        return Err(format!(
                            "the module needs one private 32-bit memory of at most {} MiB",
                            MEMORY >> 20
                        ));
                    }
                }
            }
            _ => {}
        }
    }
    if memories != 1 {
        return Err(format!("the module has {memories} memories and needs one"));
    }
    Ok(())
}

#[cfg(test)]
#[path = "rust_tests.rs"]
mod tests;
