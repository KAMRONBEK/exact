//! Marker crate whose build script checks production update-store inputs early
//! in Cargo (`exact_update_trust::check_gate_inputs`).
//!
//! Refusal is deferred from `build.rs` to `compile_error!` under `not(test)` so
//! standalone unit tests (`cargo test --manifest-path tools/update-trust-gate/Cargo.toml`)
//! compile the `--test` harness without failing under production trust.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

#[cfg(all(not(test), exact_update_trust_refused))]
compile_error!(env!("EXACT_UPDATE_TRUST_ERROR"));

#[cfg(test)]
mod tests {
    #[test]
    fn standalone_test_harness_skips_embedding_refusal() {}
}
