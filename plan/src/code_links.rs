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

/// Fixed products only read the date style extension when their plan requires it.
pub const DATE_STYLES: &str = "// standalone date styles\n";

/// Shared arithmetic in a generated registry or an archive built before its registry.
pub const FUNCTIONS: &str = ".with_functions()";
/// Archive marker for the arithmetic table and opcode.
pub const FUNCTION_SUFFIX: &str = "+functions";

/// The engine's build input for a plan with a `live` source. Without it a product holds
/// none of the code that asks again.
pub const LIVE_READS: &str = ".with_live_reads()";
/// Archive marker for `live` sources, after the marker for functions.
pub const LIVE_SUFFIX: &str = "+live";

/// Per-send local keys for parallel mutations.
pub const SEND_KEYS: &str = ".with_send_keys()";

/// Select coalesced HTTP reads for a fixed product or a session archive.
pub const REREADS: &str = "// HTTP rereads\n";
/// Marker after the optional live source marker in an archive.
pub const REREAD_SUFFIX: &str = "+rereads";

/// The engine's build input for a plan with a `timeout` on a source.
pub const TIMEOUTS: &str = ".with_timeouts()";
/// Archive marker for request limits, after the marker for rereads.
pub const TIMEOUT_SUFFIX: &str = "+timeouts";

/// Archive marker for scalar counting, after the marker for request limits.
pub const SCALAR_SUFFIX: &str = "+scalars";

/// Archive marker for standalone date styles, after the marker for scalar counting.
pub const DATE_SUFFIX: &str = "+dates";

/// Final archive marker for repeated reads of a child derive.
pub const SHARED_SUFFIX: &str = "+shared";

/// A fixed evaluator names the step in its registry. A development evaluator
/// chooses the step when it loads the current plan.
pub fn shares_derives(links: &str) -> bool {
    links.contains("exact_core_eval::op::load_shared_derive")
        || links.contains("exact_core_eval::supports,")
}

/// Mobile archives select their evaluator before the registry is available.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Archive {
    /// Store bytecode in pages for large or replaceable plans.
    pub paged: bool,
    /// Include the field default table.
    pub defaults: bool,
    /// Decode compiled arithmetic functions.
    pub functions: bool,
    /// Read live sources again when their inputs change.
    pub live: bool,
    /// Repeat a pending HTTP read when its context changes.
    pub rereads: bool,
    /// Limit how long one request may take.
    pub timeouts: bool,
    /// Count the scalars of a string.
    pub scalars: bool,
    /// Format standalone month and weekday names.
    pub dates: bool,
    /// Keep a repeatable result for later readers in the same pass.
    pub shared_derives: bool,
}

impl Archive {
    fn markers(&mut self) -> [(&mut bool, &'static str); 8] {
        [
            (&mut self.defaults, "+defaults"),
            (&mut self.functions, FUNCTION_SUFFIX),
            (&mut self.live, LIVE_SUFFIX),
            (&mut self.rereads, REREAD_SUFFIX),
            (&mut self.timeouts, TIMEOUT_SUFFIX),
            (&mut self.scalars, SCALAR_SUFFIX),
            (&mut self.dates, DATE_SUFFIX),
            (&mut self.shared_derives, SHARED_SUFFIX),
        ]
    }

    /// Reject unknown, repeated and out-of-order archive markers.
    pub fn parse(mut code: &str) -> Option<Self> {
        let mut archive = Self::default();
        for (used, suffix) in archive.markers().into_iter().rev() {
            if let Some(base) = code.strip_suffix(suffix) {
                *used = true;
                code = base;
            }
        }
        archive.paged = match code {
            "flat" => false,
            "paged" => true,
            _ => return None,
        };
        Some(archive)
    }
}

impl core::fmt::Display for Archive {
    fn fmt(&self, out: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        out.write_str(if self.paged { "paged" } else { "flat" })?;
        let mut archive = *self;
        for (used, suffix) in archive.markers() {
            if *used {
                out.write_str(suffix)?;
            }
        }
        Ok(())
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

/// Fixed products only need the `order` cascade when a box declares one.
pub const ITEM_ORDER: &str = "// flex and grid item order\n";

/// The host reads the hours that a person chose only for a plan that writes or shows them.
pub const FORMAT_HOURS: &str = "// format hours\n";

/// Fixed products only keep a size apart from the style when a text can shrink to its box.
pub const TEXT_FIT: &str = "// shrinking text\n";
