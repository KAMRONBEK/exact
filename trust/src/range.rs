//! Which release sequences an app takes under a root (LLP 1193 D1).
//!
//! Root version `v` opens the sequences below `(v + 1) * 2^40`. Whoever steals a release key can
//! use them up, and the next root still opens more. [`MAX_SEQUENCE`] leaves ranges for 8,191 root
//! versions.
const BITS: u32 = 40;

/// The highest sequence that the tools sign for an app. The web and the prepared updates for Linux
/// take none above it, because a JavaScript number holds no greater integer exactly.
pub const MAX_SEQUENCE: u64 = (1 << 53) - 1;

/// The range that holds `sequence`. Root version `v` opens range `v` and those below it.
pub const fn sequence_range(sequence: u64) -> u64 {
    sequence >> BITS
}

/// The first sequence of a range, if 64 bits hold it.
pub const fn range_start(range: u64) -> Option<u64> {
    range.checked_mul(1 << BITS)
}

/// The last range that an app takes sequences from. `embedded` is `targets_seq_floor` in the
/// app's binary. A stream that had higher numbers before this rule names one there. The binary is
/// trusted; the stored floor is not used, because a stolen key can raise it.
pub fn last_range(root_version: u64, embedded: u64) -> u64 {
    root_version.max(sequence_range(embedded))
}
