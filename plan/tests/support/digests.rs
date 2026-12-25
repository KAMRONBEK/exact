//! An encoded plan without the two digests in its header.
//!
//! The format digest and the kernel schema digest move with every change of their tables, also
//! when the plan's own rows stay the same. A test that records a plan's bytes reads them through
//! [`without_digests`]. The value of each digest is recorded once: the format's in
//! `plan/tests/format.rs`, the schema's in `kernel/style/src/wire/codec.rs`.

use exact_kernel_style::SCHEMA_DIGEST;
use exact_plan::{FORMAT_DIGEST, FORMAT_VERSION, MAGIC};

/// `bytes`, a plan or an envelope around one, with zeros in place of both digests.
pub fn without_digests(mut bytes: Vec<u8>) -> Vec<u8> {
    let prefix = [&MAGIC[..], &FORMAT_VERSION.to_le_bytes()].concat();
    let digests = [FORMAT_DIGEST, SCHEMA_DIGEST]
        .map(u64::to_le_bytes)
        .concat();
    // An envelope holds its plan at an offset that varies. No program under test has these 24
    // bytes in its data.
    let header = [&prefix[..], &digests].concat();
    let mut plans = (0..bytes.len()).filter(|&at| bytes[at..].starts_with(&header));
    let at = plans
        .next()
        .expect("a plan header with the current digests")
        + prefix.len();
    assert_eq!(plans.next(), None, "one plan");
    bytes[at..at + digests.len()].fill(0);
    bytes
}
