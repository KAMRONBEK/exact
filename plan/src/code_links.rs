//! The product link header is also the plan crate's build input. It selects
//! the representation before the registry that includes the links compiles.

/// Start a generated registry with its owned bytecode policy.
pub const fn header(paged: bool) -> &'static str {
    if paged {
        "{\n    const PAGED_CODE: bool = true;\n"
    } else {
        "{\n    const PAGED_CODE: bool = false;\n"
    }
}

/// This decoder selection also links the optional table into the product's plan type.
pub const FIELD_DEFAULTS: &str = ".with_field_defaults()";

/// Shared arithmetic in a generated registry or an archive built before its registry.
pub const FUNCTIONS: &str = ".with_functions()";
/// Archive marker for the arithmetic table and opcode.
pub const FUNCTION_SUFFIX: &str = "+functions";

/// The engine's build input for a plan with a `live` source. Without it a product holds
/// none of the code that asks again.
pub const LIVE_READS: &str = ".with_live_reads()";
/// Archive marker for `live` sources, after the marker for functions.
pub const LIVE_SUFFIX: &str = "+live";

/// Select coalesced HTTP reads for a fixed product or a session archive.
pub const REREADS: &str = "// HTTP rereads\n";
/// Marker after the optional live source marker in an archive.
pub const REREAD_SUFFIX: &str = "+rereads";

/// The engine's build input for a plan with a `timeout` on a source.
pub const TIMEOUTS: &str = ".with_timeouts()";
/// Archive marker for request limits, after every other marker.
pub const TIMEOUT_SUFFIX: &str = "+timeouts";

/// Archives select their reader before the product links are available.
pub const fn archive(paged: bool, defaults: bool) -> &'static str {
    match (paged, defaults) {
        (false, false) => "flat",
        (false, true) => "flat+defaults",
        (true, false) => "paged",
        (true, true) => "paged+defaults",
    }
}

/// A fixed program can omit the URL binding. A replaceable program keeps it.
pub const NO_URL: &str = "\n// Ibex prelude without URL\n";

/// A fixed program without a granted digest call can omit the SHA implementations.
pub const NO_DIGEST: &str = "\n// Ibex prelude without digest\n";

/// An ordinary fixed module uses only the raw IBC reader.
pub const NO_STATELESS_PROFILE: &str = "\n// Ibex raw IBC only\n";

/// A fixed program can omit `String.prototype.normalize` and its Unicode tables.
/// A replaceable program keeps them.
pub const NO_NORMALIZE: &str = "\n// Ibex prelude without normalize\n";

/// The engine's build input for a plan with a heading in a family other than the system's:
/// it publishes the weight in the text style row. A replaceable program keeps it.
pub const FAMILY_HEADINGS: &str = "// family headings\n";

/// A replaceable plan or one with a direction-dependent edge needs the inline cascade.
pub const INLINE_SIDES: &str = "// logical inline sides\n";

/// Fixed products only need the row cascade and resolver when a grid declares rows.
pub const GRID_ROWS: &str = "// grid row templates\n";
