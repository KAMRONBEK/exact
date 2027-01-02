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
/// The whole date with its weekday is a form of its own.
pub const FULL_DATES: &str = "// full dates\n";
/// The units of `formatNumber`'s `"file"`.
pub const FILE_SIZES: &str = "// file sizes\n";

/// Shared functions in a generated registry or an archive built before its registry.
pub const FUNCTIONS: &str = ".with_functions()";
/// The kinds of the release's own plan, which bound an update that can bring any expression.
pub const KINDS: &str = ".with_kinds(";
/// Archive marker for the function table and opcode.
pub const FUNCTION_SUFFIX: &str = "+functions";

/// The engine's build input for a plan with a `live` source. Without it a product holds
/// none of the code that asks again.
pub const LIVE_READS: &str = ".with_live_reads()";
/// Forms the requests of sources whose server is an argument.
pub const WITH_SERVERS: &str = "exact_core_fetch::with_servers";
/// Archive marker for `live` sources, after the marker for functions.
pub const LIVE_SUFFIX: &str = "+live";

/// Select the visit-owned receiver and its plan rows together.
pub const ROUTE_RESULTS: &str = "// route results\n";

/// Follow each parallel send by its local key.
pub const SEND_KEYS: &str = "// send keys\n";

/// Leave the items that do not match out of a marked list.
pub const SKIPPED_LISTS: &str = "// skipped lists\n";

/// Read bodies that share a shape. A plan that arrives later can have some.
pub const CODE_SHAPES: &str = "// code shapes\n";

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

/// The engine's build input for a plan where a resource can start from the answer of another
/// that calls the same function.
pub const SHARED_ANSWERS: &str = "// shared answers\n";
/// Archive marker for shared answers, after the marker for route results.
pub const ANSWER_SUFFIX: &str = "+answers";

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
    /// Admit cursor resources independently of bytecode storage.
    pub resource_pages: bool,
    /// Include the field default table.
    pub defaults: bool,
    /// Decode shared function bodies.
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
    /// Format whole dates with their weekday.
    pub full_dates: bool,
    /// Format a count of bytes with its unit.
    pub file_sizes: bool,
    /// Read the first day of the person's week.
    pub first_day: bool,
    /// Let an action choose the language.
    pub locale_choice: bool,
    /// Deliver a typed result to a routed screen.
    pub route_results: bool,
    /// Start a resource from an answer that another holds.
    pub shared_answers: bool,
    /// Follow each parallel send by its local key.
    pub send_keys: bool,
    /// Leave the items that do not match out of a marked list.
    pub skipped_lists: bool,
    /// Keep a repeatable result for later readers in the same pass.
    pub shared_derives: bool,
    /// Keep room beside the text of an element inside a paragraph.
    pub run_room: bool,
    /// Read the leading requested from a named font.
    pub font_leading: bool,
    /// Carry the language of a text.
    pub text_language: bool,
    /// Hold the text of a subtree below a text size category.
    pub text_size_limit: bool,
    /// Draw the lines of a text in a colour of their own, or its underline at a distance.
    pub decoration_ink: bool,
    /// Roll the digits of a numeric readout.
    pub numerals: bool,
    /// Resolve the colour roles that follow `accent-color`.
    pub accent_roles: bool,
    /// Show the design in the modes of its axes.
    pub theme_modes: bool,
    /// Compute the colours that follow a dial while the app runs.
    pub dials: bool,
    /// List the visits that are not on screen.
    pub visit_visible: bool,
    /// List the visits whose request is pending, failed or current.
    pub visit_status: bool,
    /// Inset the content between the swipe buttons of a list row.
    pub swipe_groups: bool,
    /// Visit pointer listeners before the child hears the down.
    pub pointer_capture: bool,
    /// Whether a routed editor can defer a user move.
    pub confirm_leave: bool,
    /// Run one action's body for several others.
    pub action_calls: bool,
    /// A bottom bar reserves space on a named scroller.
    pub bottom_bar: bool,
    /// A guarded reset can revoke pending mutations in other windows.
    pub fenced_sends: bool,
    /// Place inline flex containers alongside other boxes on a line.
    pub inline_flex: bool,
    /// Read bodies that share a shape.
    pub code_shapes: bool,
}

impl Archive {
    fn markers(&mut self) -> [(&mut bool, &'static str); 36] {
        [
            (&mut self.resource_pages, "+resource-pages"),
            (&mut self.defaults, "+defaults"),
            (&mut self.functions, FUNCTION_SUFFIX),
            (&mut self.live, LIVE_SUFFIX),
            (&mut self.rereads, REREAD_SUFFIX),
            (&mut self.timeouts, TIMEOUT_SUFFIX),
            (&mut self.scalars, SCALAR_SUFFIX),
            (&mut self.dates, DATE_SUFFIX),
            (&mut self.full_dates, "+full-dates"),
            (&mut self.file_sizes, "+file-sizes"),
            (&mut self.first_day, "+first-day"),
            (&mut self.locale_choice, "+locale-choice"),
            (&mut self.route_results, "+route-results"),
            (&mut self.shared_answers, ANSWER_SUFFIX),
            (&mut self.send_keys, "+send-keys"),
            (&mut self.shared_derives, SHARED_SUFFIX),
            (&mut self.run_room, "+run-room"),
            (&mut self.font_leading, "+font-leading"),
            (&mut self.text_language, "+text-language"),
            (&mut self.text_size_limit, "+text-size-limit"),
            (&mut self.decoration_ink, "+decoration-ink"),
            (&mut self.numerals, "+numerals"),
            (&mut self.accent_roles, "+accent-roles"),
            (&mut self.theme_modes, "+theme-modes"),
            (&mut self.dials, "+dials"),
            (&mut self.confirm_leave, "+confirm-leave"),
            (&mut self.visit_visible, "+visit-visible"),
            (&mut self.visit_status, "+visit-status"),
            (&mut self.swipe_groups, "+swipe-groups"),
            (&mut self.action_calls, "+action-calls"),
            (&mut self.bottom_bar, "+bottom-bar"),
            (&mut self.skipped_lists, "+skipped-lists"),
            (&mut self.code_shapes, "+code-shapes"),
            (&mut self.pointer_capture, "+pointer-capture"),
            (&mut self.fenced_sends, "+fenced-sends"),
            (&mut self.inline_flex, "+inline-flex"),
        ]
    }

    /// Add each reader that an expression of a collection can need. A signed update can then
    /// use an expression that the archive's own plan lacks. The compiler shares no function
    /// body in a collection.
    pub fn with_any_expression(self) -> Self {
        Self {
            scalars: true,
            dates: true,
            full_dates: true,
            file_sizes: true,
            first_day: true,
            send_keys: true,
            shared_derives: true,
            action_calls: true,
            ..self
        }
    }

    /// Whether the archive has the code that `marker` selects in a fixed product.
    pub fn links(&self, marker: &str) -> bool {
        match marker {
            // Mobile hosts refuse fixed boxes.
            FIXED_BOXES => false,
            FULL_DATES => self.full_dates,
            FILE_SIZES => self.file_sizes,
            FIRST_DAY => self.first_day,
            LOCALE_CHOICE => self.locale_choice,
            RUN_ROOM => self.run_room,
            FONT_LEADING => self.font_leading,
            TEXT_LANGUAGE => self.text_language,
            TEXT_SIZE_LIMIT => self.text_size_limit,
            DECORATION_INK => self.decoration_ink,
            NUMERALS => self.numerals,
            ACCENT_ROLES => self.accent_roles,
            THEME_MODES => self.theme_modes || self.dials,
            CONFIRM_LEAVE => self.confirm_leave,
            VISIT_VISIBLE => self.visit_visible,
            VISIT_STATUS => self.visit_status,
            SWIPE_GROUPS => self.swipe_groups,
            POINTER_CAPTURE => self.pointer_capture,
            DIALS => self.dials,
            ACTION_CALLS => self.action_calls,
            BOTTOM_BAR => self.bottom_bar,
            FENCED_SENDS => self.fenced_sends,
            INLINE_FLEX => self.inline_flex,
            SKIPPED_LISTS => self.skipped_lists,
            RESOURCE_PAGES => self.resource_pages,
            CODE_SHAPES => self.code_shapes,
            _ => true,
        }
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

/// The collection body needs the cursor resource reader.
pub const RESOURCE_PAGES: &str = "// resource pages\n";

/// A fixed program can omit the URL binding. A replaceable program keeps it.
pub const NO_URL: &str = "\n// Ibex prelude without URL\n";

/// A fixed program without a granted digest call can omit the SHA implementations.
pub const NO_DIGEST: &str = "\n// Ibex prelude without digest\n";

/// An ordinary fixed module uses only the raw IBC reader.
pub const NO_STATELESS_PROFILE: &str = "\n// Ibex raw IBC only\n";

/// A fixed program without Intl.DisplayNames omits localized name lookup.
pub const NO_DISPLAY_NAMES: &str = "\n// Ibex prelude without Intl.DisplayNames\n";

/// A fixed program without Intl.Locale omits likely subtag lookup.
pub const NO_LOCALE: &str = "\n// Ibex prelude without Intl.Locale\n";

/// A fixed program can omit `String.prototype.normalize` and its Unicode tables.
/// A replaceable program keeps them.
pub const NO_NORMALIZE: &str = "\n// Ibex prelude without normalize\n";

/// The engine's build input for a plan with a heading in a family other than the system's:
/// it publishes the weight in the text style row. A replaceable program keeps it.
pub const FAMILY_HEADINGS: &str = "// family headings\n";

/// The engine's build input for a plan that sets `accent-color` and paints a colour role that
/// follows it, on a host whose scene carries pairs of colours.
pub const ACCENT_ROLES: &str = "// accent roles\n";
/// The code of a `translate` that calculates with the window or the box.
pub const TRANSLATE_MATH: &str = "translate_math::<Offsets>(";

/// The registry's entry for a call from one action to another.
pub const ACTION_CALLS: &str = "op::call_action_prop";

/// Cell insets follow the content of an authored swipe group.
pub const SWIPE_GROUPS: &str = "// swipe groups\n";
/// Add the bar’s measured height to the target’s scroll policy.
pub const BOTTOM_BAR: &str = "// bottom bar\n";

/// A replaceable plan or one with a direction-dependent edge needs the inline cascade.
pub const INLINE_SIDES: &str = "// logical inline sides\n";

/// Fixed products only need the row cascade and resolver when a grid declares rows.
pub const GRID_ROWS: &str = "// grid row templates\n";

/// Fixed products only need the `order` cascade when a box declares one.
pub const ITEM_ORDER: &str = "// flex and grid item order\n";

/// An inline flex container participates in its parent's line.
pub const INLINE_FLEX: &str = "// inline flex boxes\n";

/// Fixed products only need `safe` and `unsafe` alignment when a style can have it.
pub const SAFE_ALIGNMENT: &str = "// safe alignment\n";

/// Pane units, controller margins and readable list insets depend on ancestor geometry.
pub const PANE_QUERIES: &str = "// pane queries\n";

/// A row over router tabs can keep children that ignore stack changes.
pub const TAB_STACK_READS: &str = "// tab stack reads\n";
/// Compiled calls enter a component body and render its slot fills.
pub const COMPONENT_CALLS: &str = "// component calls\n";

/// Stationary keyed rows can refresh one text or style leaf in place.
pub const LEAF_REFRESH: &str = "// keyed leaf refresh\n";

/// Actions that read the last layout need the frame index.
pub const LAYOUT_READS: &str = "// action layout reads\n";

/// Keyframes and named timelines share the scene's animation payload.
pub const KEYFRAME_WIRE: &str = "// keyframe wire\n";

/// Dialog rows resolve named targets, including the ones that accessibility uses.
pub const DIALOG_ROWS: &str = "// dialog rows\n";

/// Absolute and fixed boxes, including the ones that navigation and top layers create.
pub const OUT_OF_FLOW: &str = "// out-of-flow layout\n";

/// Fixed products only need the boxes that hold a `position="fixed"` one when a box can be fixed.
pub const FIXED_BOXES: &str = "// fixed boxes\n";

/// The host reads the hours that a person chose only for a plan that writes or shows them.
pub const FORMAT_HOURS: &str = "// format hours\n";

/// Datetime and interval progress read the presentation clock.
pub const LIVE_TIME: &str = "// live time\n";
/// A visibility deadline updates an Apple scene through its presentation clock.
pub const VISIBILITY_MOTION: &str = "// visibility motion\n";
/// A mounted visibility track owns the scene column.
pub const VISIBILITY_KEYFRAMES: &str = "// visibility keyframes\n";
/// CSS and layout transitions share a parser.
pub const TRANSITIONS: &str = "// transition parser\n";
/// JSON and GraphQL sources encode their arguments in the request body.
pub const REQUEST_BODIES: &str = "// HTTP request bodies\n";

/// The week's first day needs the regions' table and the person's setting.
pub const FIRST_DAY: &str = "// first day of the week\n";

/// A pointer down visits its capture listeners before the pressed element.
pub const POINTER_CAPTURE: &str = "// pointer down capture\n";
/// A native container places roots supplied by Contract.
pub const NATIVE_SLOTS: &str = "// native slots\n";

/// Fixed products only keep a size apart from the style when a text can shrink to its box.
pub const TEXT_FIT: &str = "// shrinking text\n";
/// Unicode case conversion for a declared `text-transform`.
pub const TEXT_TRANSFORM: &str = "// text transform\n";

/// Fixed products only divide words when a text has `hyphens="auto"`.
pub const HYPHENS: &str = "// divided words\n";

/// Fixed products only choose among the children of a box when one has `-exact-view-that-fits`.
pub const VIEW_THAT_FITS: &str = "// first child that fits\n";

/// Fixed products only read `font-variant-caps`, `-exact-symbol-variant` and
/// `-exact-allows-tightening` when a style sets one of them.
pub const FACE_OPTIONS: &str = "// face options\n";

/// Named view timelines carry the subject’s axis and insets.
pub const VIEW_TIMELINES: &str = "// named view timelines\n";

/// Only a numeric readout needs a content transition.
pub const NUMERALS: &str = "// numerals\n";

/// Fixed products only carry a text's language when an element declares `lang`.
pub const TEXT_LANGUAGE: &str = "// text language\n";

/// Fixed products only limit text sizes when a style sets `-exact-max-text-size`.
pub const TEXT_SIZE_LIMIT: &str = "// text size limits\n";

/// Fixed products only give the lines of a text a look of their own when a style sets
/// `text-decoration-color` or `text-underline-offset`.
pub const DECORATION_INK: &str = "// decoration inks\n";

/// Fixed products only keep room beside a run when an element inside a paragraph has padding.
pub const RUN_ROOM: &str = "// room beside runs\n";

/// A text style with tight or loose leading.
pub const FONT_LEADING: &str = "// font leading\n";

/// Fixed products only keep a mode on each box when the design has axes.
pub const THEME_MODES: &str = "// theme modes\n";

/// Select the departure check for routed editors.
pub const CONFIRM_LEAVE: &str = "// confirm leave\n";

/// Only an app that calls `visitVisible()` lists the visits that are not on screen.
pub const VISIT_VISIBLE: &str = "// visible visits\n";

/// Only an app whose screens read the status of their own request lists the visits by status.
pub const VISIT_STATUS: &str = "// visit status\n";

/// Fixed products only compute colours when the design has a dial that changes while the app
/// runs. Its links have [`THEME_MODES`] too, whose code holds and applies those colours.
pub const DIALS: &str = "// dials\n";

/// Root values carried in window restoration records.
pub const RESTORATION_STATE: &str = "// restoration state\n";

/// A guarded app with mutations can have sends waiting in another window.
pub const FENCED_SENDS: &str = "// fenced sends\n";

/// Fixed products decode kept operations only when their plan declares them.
pub const KEPT_MUTATIONS: &str = "// kept mutations\n";

/// Fixed products only read the colours of surface arguments when a canvas passes one.
pub const SURFACE_COLORS: &str = "// surface colours\n";

/// A plan with `setLocale` changes its language and keeps the choice.
pub const LOCALE_CHOICE: &str = "// language choice\n";

/// A plan with a timer and a list that a render can refresh: each row is one box, and code
/// computes a style.
pub const LIST_REFRESH: &str = "// list refresh\n";

/// A plan with a timer that computes a `translate`. A row that only moved then publishes just
/// its offset.
pub const MOVED_ROWS: &str = "// moved rows\n";
