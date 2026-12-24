//! Trusted editor input for Contract checks.

use contract::CompileSession;
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BufferSet {
    buffers: Vec<Buffer>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Buffer {
    path: PathBuf,
    source: String,
}

pub(in crate::ops) fn contract_path(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "contract")
}

pub(super) fn read(cwd: &Path, reader: impl std::io::Read) -> Result<CompileSession, String> {
    let json = super::read_bounded_stdin(reader, super::MAX_CHECK_STDIN_BYTES)
        .map_err(|error| format!("Cannot read Contract buffers: {error}"))?;
    let set: BufferSet = serde_json::from_str(&json)
        .map_err(|error| format!("Invalid Contract buffer set: {error}"))?;
    let mut session = CompileSession::new();
    for buffer in set.buffers {
        if !contract_path(&buffer.path) {
            return Err("Each buffer needs a .contract file path.".into());
        }
        let path = cwd.join(buffer.path);
        if session.contract_overlay(&path).is_some() {
            return Err(format!("Duplicate Contract buffer for {}.", path.display()));
        }
        session.set_contract_overlay(path, buffer.source);
    }
    Ok(session)
}
