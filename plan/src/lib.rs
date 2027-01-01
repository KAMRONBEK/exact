//! The plan format.
//!
//! @ref LLP 1004 D2 (one table authority) / D3 (the refusal tuple)
//! @ref LLP 0485 (the flat plan; research)
//!
//! A plan is the compiled form of a Contract program: relational tables
//! (slots, derives, resources, actions, timers, nodes, bindings, handlers,
//! regions) plus three pools (strings, bytecode, data). Nothing walks it; the
//! runner indexes into it. Everything about its shape is declared once in
//! `tables/format.json` and generated here by `build.rs`:
//!
//! - the row structs and the [`Plan`] container ([`generated`]);
//! - the canonical encoder and the validating decoder — **loading is a
//!   validation pass, never trusted indexing** (0485 §3.4): every index, range,
//!   and code reference is checked before a decoded plan is returned;
//! - the expression VM's [`Opcode`] set and the [`Stdlib`] roster;
//! - [`FORMAT_DIGEST`], which each encoded Format-7 plan carries and each reader
//!   compares alongside optional per-table digests in `EXT_FEATURES`.
//!
//! The digest hashes compact, key-sorted JSON after removing every key that
//! begins with `_`, at every depth. Prose does not define compatibility;
//! declaration values and array order do. It uses domain-separated SHA-256,
//! taking the first eight bytes as a little-endian integer.
//!
//! This crate depends on nothing and declares no kernel vocabulary: plan rows
//! carry the kernel's ordinals as numbers, and `exact-kernel` gives them
//! meaning in the compiler and the runner.

#![cfg_attr(exact_core_no_std, no_std)]
#![forbid(unsafe_code)]
#![deny(missing_docs)]
extern crate alloc;

use alloc::{borrow::Cow, collections::BTreeMap, string::String, vec, vec::Vec};
use exact_sort::SmallSort;
mod answers;
mod components;
mod defaults;
mod dials;
mod family_name;
mod fetch_body;
pub use fetch_body::{address_origin, not_a_server, server_address};
mod functions;
#[cfg(exact_kept_mutations)]
mod kept_mutations;
mod lives;
mod looks;
mod mutation_failures;
mod refusal;
mod sheets;
mod skipped;
mod sources;
mod timeouts;
mod timers;

pub mod asm;
#[cfg(not(exact_core_no_std))]
pub mod builder;
pub mod bytecode;
pub mod bytes;
pub mod code_links;
pub mod code_pool;
mod entry;
pub mod i18n;
pub mod input;
pub mod orientation;
pub mod page;
pub mod pointers;
pub mod pool;
pub mod units;
mod unsettled;
pub use code_pool::{CodeSlice, CODE_SHAPES};
pub use entry::entry_identifier;
pub use family_name::is_css_family_name;
#[cfg(exact_functions)]
pub use functions::{reads_only_arguments, FunctionForm, MAX_FUNCTION_DEPTH};
pub use refusal::{CodeError, PlanError, MAX_SITE_DEPTH};
pub use sources::OPERATION_MARKER;
pub use units::Units;
pub use unsettled::is_literal;

/// Maximum UTF-8 bytes for a window's `restore` values and header.
pub const WINDOW_STATE_LIMIT: usize = 16 * 1024;

/// Whether the product prints `formatDate`'s `"full"`, the last of [`DATE_STYLES`].
pub const FULL_DATES: bool = cfg!(all(exact_date_styles, exact_full_dates));

/// Whether the product prints `formatNumber`'s `"file"`.
pub const FILE_SIZES: bool = cfg!(exact_file_sizes);

impl Plan {
    /// Whether any code counts the scalars of a string.
    pub fn counts_scalars(&self) -> bool {
        #[cfg(exact_count_scalars)]
        {
            !self.scalar_counts.is_empty()
        }
        #[cfg(not(exact_count_scalars))]
        {
            false
        }
    }

    /// Whether any code uses `formatDate`'s `"full"`, the last of [`DATE_STYLES`].
    pub fn has_full_dates(&self) -> bool {
        #[cfg(exact_date_styles)]
        {
            let full = 1 << (DATE_STYLES.len() - 1);
            self.date_styles.iter().any(|row| row.mask & full != 0)
        }
        #[cfg(not(exact_date_styles))]
        {
            false
        }
    }

    /// Whether any code uses one of [`DATE_STYLES`].
    pub fn has_date_styles(&self) -> bool {
        #[cfg(exact_date_styles)]
        {
            !self.date_styles.is_empty()
        }
        #[cfg(not(exact_date_styles))]
        {
            false
        }
    }
}

/// The commands a call's commit does not run: each moves the person's view
/// (LLP 1111 D4a; the runner's `modules/calls.rs` skips them).
pub const TOOL_SKIPS: &[&str] = &[
    "focus",
    "blur",
    "scrollIntoView",
    "selectText",
    "setSelectionRange",
    "fastSeek",
    "load",
    "haptic",
];

/// Static routes store this sentinel in `routes.pages` (LLP 1235 D2).
/// `routes.pages_args` holds a `Value::List` of strings. Authored identifiers exclude `@`.
pub const STATIC_PAGES: &str = "@static";

/// Begins the command that follows a reveal with `then=`. The action's name completes it, and the
/// held values are its arguments (LLP 1070.000 §1).
pub const REVEAL_THEN: &str = "@then/";

/// Begins the command that follows a `setSelectionRange` with `then=` (LLP 1258.001 D3.3).
pub const SELECTION_THEN: &str = "@selected/";

/// Begins the command of `motion("id", then=action)`. The action's name completes it. Its arguments
/// are the element's `id` and then the held values (LLP 1172.012 E13).
pub const MOTION_THEN: &str = "@moved/";

/// The action that takes the result of `command`, if it names one with `then=`.
pub fn command_result(command: &str) -> Option<&str> {
    let after = |prefix| command.strip_prefix(prefix);
    [REVEAL_THEN, SELECTION_THEN, MOTION_THEN]
        .into_iter()
        .find_map(after)
}

/// The type of a range that a field's selection hands an action (LLP 1258.001 D3.2).
pub const TEXT_RANGE: &str = "TextRange";

/// The field of a [`TEXT_RANGE`] that names the text it belongs to. Authored names exclude `@`.
pub const TEXT_RANGE_TEXT: &str = "@text";

/// The send that replaces a range only while the field still holds that text.
pub const COMMIT_TEXT_RANGE: &str = "commitTextRange";

/// The source of `send outcome = share(url=link)` (LLP 1069.003). An app can have a source of
/// its own named `share`, and authored names exclude `@`.
pub const SHARE_SEND: &str = "@share";

/// The source of `send answer = requestPermission("accelerometer", "world")` (LLP 1183.000 F5).
/// An app can have a source of its own named `requestPermission`.
pub const PERMISSION_SEND: &str = "@requestPermission";

/// The source of `send shown = loadModel("world", "stage", url)` (LLP 1183.007 L6), which puts a
/// model into a place that the game of the canvas `world` reserves.
pub const LOAD_MODEL_SEND: &str = "@loadModel";
/// The source of `send shown = unloadModel("world", "stage")`, which empties the place.
pub const UNLOAD_MODEL_SEND: &str = "@unloadModel";
/// The built-in record that either send answers a mutation of this shape with: whether a model is
/// shown, and its animations.
pub const LOADED_MODEL: &str = "LoadedModel";

/// The sends that a mounted game answers.
pub const GAME_SENDS: [&str; 3] = [PERMISSION_SEND, LOAD_MODEL_SEND, UNLOAD_MODEL_SEND];

/// The sends that the host answers under a name of their own, each with the name an author writes.
pub const NAMED_SENDS: [(&str, &str); 4] = [
    ("share", SHARE_SEND),
    ("requestPermission", PERMISSION_SEND),
    ("loadModel", LOAD_MODEL_SEND),
    ("unloadModel", UNLOAD_MODEL_SEND),
];

/// The command that ends a `forget` statement, with the state's name (LLP 1172.009 E7). The
/// turn that makes it stored the initial value first, and removes the kept value when it commits.
pub const FORGET: &str = "forget";

/// `openURL(url, target="_self")` in a plan for the web, with the same arguments. In any other
/// plan the command is a plain `openURL`, because only a browser has a current tab.
pub const OPEN_HERE: &str = "@openHere";

/// Commands drained together after a successful turn (LLP 1096).
pub const SOUND_COMMANDS: [&str; 4] = ["playSound", "playSounds", "stopSounds", "setSounds"];

/// Prefix of the trailing argument that identifies a declared view event.
pub const EVENT_MARKER: &str = "exact:event:";

/// ActivityKit's ordered placement identities (LLP 1126.001 WP8).
pub const ACTIVITY_PLACEMENTS: [&str; 8] = [
    "lockScreen",
    "compactLeading",
    "compactTrailing",
    "minimal",
    "expanded.leading",
    "expanded.trailing",
    "expanded.center",
    "expanded.bottom",
];
/// `haptic(kind)`'s kinds, a sequence step's too (LLP 1077 D14): the
/// presses `-exact-press-haptic` takes (`PressHaptic` in the kernel's schema),
/// `impact` (`impact-medium`'s), and the outcomes, which an action plays and a
/// press does not, since at touch-down nothing has succeeded yet.
pub const HAPTIC_KINDS: [&str; 10] = [
    "selection",
    "impact",
    "impact-light",
    "impact-medium",
    "impact-heavy",
    "impact-soft",
    "impact-rigid",
    "success",
    "warning",
    "error",
];

mod schema;
pub use schema::TypeSchema;
pub mod shared;
pub mod strings;
pub mod surface_arguments;
mod surface_colors;
pub mod value;
mod visit_status;
pub use visit_status::VisitStatus;

/// Generated from `tables/format.json`.
#[allow(missing_docs, clippy::all)]
pub mod generated {
    use alloc::{string::String, vec, vec::Vec};
    include!(concat!(env!("OUT_DIR"), "/format.rs"));

    // Once all targets are known to be forward, reversing a pair marks a
    // callback. This lets both sweeps reuse the list of callback positions
    // as a stack. Report the earliest body, then its earliest crossing.
    fn check_callbacks(jumps: &mut [(u32, u32)], bodies: &mut [usize]) -> Result<(), CodeError> {
        if bodies.is_empty() {
            return Ok(());
        }
        // Check exits. Only nested bodies can stay open. Once a jump
        // escapes one, only its enclosing bodies can give an earlier error.
        let mut bad = None;
        let mut depth = 0;
        let last = bodies[bodies.len() - 1];
        for k in 0..bodies.len() {
            let at = bodies[k] - 1;
            let (start, end) = jumps[at];
            jumps[at] = (end, start);
            if bad.is_none() {
                bodies[depth] = at;
                depth += 1;
            }
            // Include the next callback's own jump to check nesting.
            let next = bodies.get(k + 1).copied().unwrap_or(jumps.len());
            for &(pc, target) in &jumps[at + 1..next] {
                while depth != 0 {
                    let (end, start) = jumps[bodies[depth - 1]];
                    if pc < end {
                        if target <= end {
                            break;
                        }
                        bad = Some((start, pc, target));
                    }
                    depth -= 1;
                }
                if depth == 0 {
                    break;
                }
            }
        }
        // Check entries. A body hidden by one that starts earlier and
        // ends at least as late cannot be the first one entered. Keep the
        // others in order of both start and end.
        let mut first = bodies.len();
        for i in (0..last).rev() {
            let (pc, target) = jumps[i];
            if pc > target {
                // A crossing between two bodies is already an escape
                // from the earlier body.
                while first < bodies.len() && jumps[bodies[first]].0 <= pc {
                    first += 1;
                }
                first -= 1;
                bodies[first] = i;
            } else if first < bodies.len() && jumps[bodies[first]].1 < target {
                let later = &bodies[first..];
                let j = later.partition_point(|&b| jumps[b].0 <= target);
                if let Some(&b) = later.get(j) {
                    let start = jumps[b].1;
                    if start < target && bad.is_none_or(|(prior, _, _)| start <= prior) {
                        bad = Some((start, pc, target));
                    }
                }
            }
        }
        match bad {
            None => Ok(()),
            Some((_, pc, target)) => Err(CodeError::BadJump {
                pc: pc as usize,
                target,
            }),
        }
    }

    #[cfg(all(test, not(exact_flat_code), not(exact_core_no_std)))]
    mod validation_tests;

    mod jump_checks;
    #[cfg(not(any(exact_flat_code, exact_text_root)))]
    use jump_checks::validation_slot;
    use jump_checks::JumpChecks;
}

pub use generated::*;
pub use shared::{HeapStr, InlineStr, Items, Str};
pub use value::Value;
mod mismatch;
pub use mismatch::mismatch;

/// Interned string index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StrId(pub u32);

/// An `icons` row's `path` (LLP 1121 stage 14 C2): an interned
/// string on the wire, as any `str` field (format.json and its digest are
/// unchanged), but no [`StrId`], so `plan.str()` and the string pool don't
/// take it. An even-odd icon's path starts `evenodd:`, which only
/// `exact_schema::Icon` strips; its one method (below) is the one way
/// out, called by `exact_core_plan::icons::icon_of` alone (a guard test holds that).
///
/// Every way a row's path could be read as a string fails to compile. A sibling field reads as written:
///
/// ```
/// fn read(plan: &exact_plan::Plan) {
///     let rows = &plan.icons;
///     for glyph in rows {
///         let _ = plan.str(glyph.sf);
///     }
/// }
/// ```
///
/// Through a binding the table hands out:
///
/// ```compile_fail
/// fn read(plan: &exact_plan::Plan) {
///     let rows = &plan.icons;
///     for glyph in rows {
///         let _ = plan.str(glyph.path);
///     }
/// }
/// ```
///
/// Parenthesised:
///
/// ```compile_fail
/// fn read(plan: &exact_plan::Plan, row: &exact_plan::IconsRow) {
///     let _ = plan.str((row).path);
/// }
/// ```
///
/// Destructured, its id taken out:
///
/// ```compile_fail
/// fn read(plan: &exact_plan::Plan, row: &exact_plan::IconsRow) {
///     let exact_plan::IconsRow { path,.. } = row.clone();
///     let _ = plan.strings.get(path.0 as usize);
/// }
/// ```
///
/// Nor by printing it:
///
/// ```
/// let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
/// b.icon("icon.a", "", "0 0 24 24", "M0 0h1Z", "icons/a.svg");
/// let plan = b.finish().unwrap();
/// assert_eq!(format!("{:?}", plan.icons[0].path), "IconPathId(..)");
/// ```
///
/// Nor hashed or ordered (no `Hash`, `Ord`: they would hand its index to a
/// hasher or a comparison; C2, the last gaps):
///
/// ```compile_fail
/// use std::hash::{Hash, Hasher};
/// fn index(row: &exact_plan::IconsRow) -> u64 {
///     let mut h = std::collections::hash_map::DefaultHasher::new();
///     row.path.hash(&mut h);
///     h.finish()
/// }
/// ```
///
/// ```compile_fail
/// fn order(a: &exact_plan::IconsRow, b: &exact_plan::IconsRow) -> bool {
///     a.path < b.path
/// }
/// ```
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct IconPathId(pub(crate) u32);

/// Its index stays inside: a debug print shows none (C2).
impl core::fmt::Debug for IconPathId {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("IconPathId(..)")
    }
}

impl IconPathId {
    /// The path's string id, for `exact_core_plan::icons::icon_of` to hand
    /// `exact_schema::Icon::of_row`, the one reader of the marker. Call it
    /// nowhere else.
    pub fn raw_for_icon(self) -> StrId {
        StrId(self.0)
    }
}

/// A bytecode range in the code pool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Code {
    /// Byte offset.
    pub offset: u32,
    /// Byte length.
    pub len: u32,
}

/// A byte range in the data pool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Bytes {
    /// Byte offset.
    pub offset: u32,
    /// Byte length.
    pub len: u32,
}

impl Plan {
    /// The declared list maximum, when the type has one.
    pub fn list_maximum(&self, ty: TypesId) -> Option<core::num::NonZeroU32> {
        core::num::NonZeroU32::new(self.list_maxima.get(ty.0 as usize)?.maximum)
    }

    /// The declared maximum exceeded by a list with this length.
    pub fn list_length_violation(
        &self,
        ty: TypesId,
        length: usize,
    ) -> Option<core::num::NonZeroU32> {
        self.list_maximum(ty)
            .filter(|maximum| length > maximum.get() as usize)
    }

    fn validate_list_maxima(&self) -> Result<(), PlanError> {
        let rows = &self.list_maxima;
        let bad = |row, field| PlanError::BadReference {
            table: "list_maxima",
            row,
            field,
        };
        if rows.is_empty() {
            return Ok(());
        }
        if rows.len() != self.types.len() || rows.iter().all(|row| row.maximum == 0) {
            return Err(bad(0, "count"));
        }
        for (i, (ty, maximum)) in self.types.iter().zip(rows).enumerate() {
            if maximum.maximum != 0 && (ty.kind != TypeKind::List || ty.elem.is_none()) {
                return Err(bad(i as u32, "maximum"));
            }
        }
        Ok(())
    }

    /// The rules the row codecs cannot express: region topology and timer
    /// progress. Called by the generated `validate`, so every loaded or built
    /// plan has passed it.
    pub fn validate_semantics(&self) -> Result<(), PlanError> {
        let mut code = self.code.reader();
        self.validate_base_semantics_in(&mut code, false)?;
        #[cfg(exact_send_keys)]
        self.validate_send_keys_in(&mut code)?;
        #[cfg(exact_skipped_lists)]
        self.validate_skipped_lists()?;
        #[cfg(exact_dials)]
        self.validate_dials()?;
        #[cfg(exact_surface_colors)]
        self.validate_surface_colors()?;
        self.validate_mutation_failures()?;
        self.validate_resource_pages_in(&mut code)?;
        #[cfg(exact_functions)]
        self.validate_functions_in(&mut code)?;
        self.validate_components()
    }

    /// The continuation and identity of a paginated resource (LLP 1262).
    pub fn pagination(&self, resource: ResourcesId) -> Option<&ResourcePagesRow> {
        self.resource_pages
            .binary_search_by_key(&resource.0, |row| row.resource.0)
            .ok()
            .map(|i| &self.resource_pages[i])
    }

    fn validate_resource_pages_in(
        &self,
        code: &mut code_pool::CodeReader<'_>,
    ) -> Result<(), PlanError> {
        let mut previous = None;
        for (i, row) in self.resource_pages.iter().enumerate() {
            let bad = |field| PlanError::BadReference {
                table: "resource_pages",
                row: i as u32,
                field,
            };
            let resource = self.resource(row.resource);
            if previous.is_some_and(|id| id >= row.resource.0)
                || host_owned_source(self.str(resource.source))
                || !resource.each.is_empty()
                || resource.context != 0
                || resource.keep
                || resource.placeholder.is_some()
                || resource.placeholder_value.len != 0
                || resource.initial.len != 0
            {
                return Err(bad("resource"));
            }
            previous = Some(row.resource.0);
            if !matches!(
                self.type_(row.cursor_ty).kind,
                TypeKind::String | TypeKind::Number | TypeKind::Bool | TypeKind::Record
            ) {
                return Err(bad("cursor_ty"));
            }
            let key = bytecode::page_query_key_in(self, code, row.resource, row.next_expr)
                .map_err(bad)?;
            if code
                .get(row.query_key_expr)
                .ok_or_else(|| bad("query_key_expr"))?
                != key.finish()
            {
                return Err(bad("query_key_expr"));
            }
            if self.list_maximum(resource.ty).map(|n| n.get()) != Some(row.max_pages) {
                return Err(bad("max_pages"));
            }
        }
        Ok(())
    }

    // Header references and rows have passed validation. With only TEXT_ROOT_TABLES,
    // no slot, route, activity, resource or other optional row can be present.
    fn validate_text_root_semantics(&self) -> Result<(), PlanError> {
        self.validate_snapshot_header(false)?;
        self.validate_stacks()?;
        self.validate_site_depth()?;
        self.validate_acyclic_types()
    }

    fn validate_snapshot_header(&self, activity: bool) -> Result<(), PlanError> {
        if self.snapshot_entry.is_empty() {
            if self.snapshot_refresh.is_some() || activity {
                return Err(PlanError::WrongEntry);
            }
        } else if self.snapshot_refresh.is_some() == activity {
            return Err(PlanError::WrongEntry);
        }
        Ok(())
    }

    fn validate_stacks(&self) -> Result<(), PlanError> {
        // The last three family ids select the system title, section header and section footer.
        if self.stacks.len() > usize::from(u16::MAX) - 2 {
            return Err(PlanError::TooManyStacks(self.stacks.len()));
        }
        for (i, stack) in self.stacks.iter().enumerate() {
            if !(1..=64).contains(&stack.members.len) {
                return Err(PlanError::StackMembers {
                    stack: i as u32,
                    members: stack.members.len,
                });
            }
        }
        for (i, member) in self.stack_members.iter().enumerate() {
            let valid = match member.kind {
                StackMemberKind::Family => member.family.is_some(),
                _ => member.family.is_none(),
            };
            if !valid {
                return Err(PlanError::StackMember { member: i as u32 });
            }
        }
        let builtins = [
            StackMemberKind::SystemUi,
            StackMemberKind::UiSansSerif,
            StackMemberKind::SansSerif,
            StackMemberKind::UiSerif,
            StackMemberKind::Serif,
            StackMemberKind::UiMonospace,
            StackMemberKind::Monospace,
            StackMemberKind::UiRounded,
        ];
        if self.stacks.len() < builtins.len()
            || builtins.iter().enumerate().any(|(i, kind)| {
                let stack = &self.stacks[i];
                let member = &self.stack_members[stack.members.start as usize];
                member.kind != *kind || member.family.is_some()
            })
        {
            return Err(PlanError::GenericStacks);
        }
        Ok(())
    }

    fn validate_base_semantics_in(
        &self,
        code: &mut code_pool::CodeReader<'_>,
        defer_catalogs: bool,
    ) -> Result<(), PlanError> {
        #[cfg(exact_kept_mutations)]
        self.validate_kept_mutations(code)?;
        self.validate_unsettled_in(code)?;
        self.validate_list_maxima()?;
        self.validate_page_target()?;
        self.validate_sheet_routes()?;
        let activity = !self.activity_slots.is_empty();
        self.validate_snapshot_header(activity)?;
        if activity {
            if self.activity_slots.len() != ACTIVITY_PLACEMENTS.len() {
                return Err(PlanError::WrongEntry);
            }
            let roots: Vec<_> = self
                .nodes
                .iter()
                .enumerate()
                .filter(|(_, n)| n.parent == Some(NodesId(0)) && n.arm.is_none())
                .map(|(i, _)| i as u32)
                .collect();
            for (i, slot) in self.activity_slots.iter().enumerate() {
                if self.str(slot.name) != ACTIVITY_PLACEMENTS[i]
                    || roots.get(i) != Some(&slot.root.0)
                {
                    return Err(PlanError::WrongEntry);
                }
            }
            if roots.len() != ACTIVITY_PLACEMENTS.len()
                || !self.slots.iter().any(|s| {
                    self.str(s.name) == "snapshot_state"
                        && s.owner.is_none()
                        && self.type_(s.ty).kind == TypeKind::Record
                })
            {
                return Err(PlanError::WrongEntry);
            }
        }
        // @ref LLP 1038 D2 — declaration order and the one root router slot.
        let mut notfound = false;
        for (i, route) in self.routes.iter().enumerate() {
            let bad = |field| PlanError::BadReference {
                table: "routes",
                row: i as u32,
                field,
            };
            if route.parent.is_some_and(|parent| parent.0 as usize >= i) {
                return Err(bad("parent"));
            }
            if route.notfound && notfound {
                return Err(bad("notfound"));
            }
            notfound |= route.notfound;
            // @ref LLP 1048.000 D2, LLP 1235 D2 — a pages source's arguments are a list;
            // `@static` holds strictly string parameter segments.
            let pages_name = self.str(route.pages);
            let parsed_pages = Value::from_bytes(self.bytes(route.pages_args));
            let listed = match (&parsed_pages, pages_name == STATIC_PAGES) {
                (Ok(Value::List(items)), true) => items.iter().all(|v| v.as_str().is_some()),
                (Ok(Value::List(_)), false) => true,
                _ => false,
            };
            if pages_name.is_empty() != (route.pages_args.len == 0)
                || (route.pages_args.len > 0 && !listed)
            {
                return Err(bad("pages_args"));
            }
        }
        if let Some(id) = self.router {
            let slot = self.slot(id);
            if self.type_(slot.ty).kind != TypeKind::Record || slot.owner.is_some() || slot.late {
                return Err(PlanError::BadReference {
                    table: "header",
                    row: 0,
                    field: "router",
                });
            }
        }
        #[cfg(exact_restoration_state)]
        for (i, row) in self.restoration_state.iter().enumerate() {
            let slot = self.slot(row.slot);
            let ty = self.type_(slot.ty);
            let scalar = ty.elem.map_or(ty, |id| self.type_(id));
            if slot.persist
                || slot.late
                || slot.owner.is_some()
                || Some(row.slot) == self.router
                || Some(row.slot) == self.locale
                || !matches!(
                    scalar.kind,
                    TypeKind::String | TypeKind::Number | TypeKind::Bool
                )
                || (i > 0 && self.restoration_state[i - 1].slot.0 >= row.slot.0)
            {
                return Err(PlanError::BadReference {
                    table: "restoration_state",
                    row: i as u32,
                    field: "slot",
                });
            }
        }
        // A late slot is a root slot: an owned one is its instance's. A
        // persisted one is an authored root slot (LLP 1116 D5).
        for (i, slot) in self.slots.iter().enumerate() {
            let here = Some(SlotsId(i as u32));
            if slot.late && (slot.owner.is_some() || self.locale == here) {
                return Err(PlanError::BadReference {
                    table: "slots",
                    row: i as u32,
                    field: "late",
                });
            }
            if slot.persist
                && (slot.owner.is_some()
                    || slot.late
                    || self.locale == here
                    || self.router == here
                    || !self.persistable(slot.ty))
            {
                return Err(PlanError::BadReference {
                    table: "slots",
                    row: i as u32,
                    field: "persist",
                });
            }
        }
        // @ref LLP 1048.003 D6 — a placeholder row is another row of the
        // same type with no placeholder of its own.
        for (i, resource) in self.resources.iter().enumerate() {
            let Some(p) = resource.placeholder else {
                continue;
            };
            let row = &self.resources[p.0 as usize];
            if p.0 as usize == i || row.ty != resource.ty || row.placeholder.is_some() {
                return Err(PlanError::BadReference {
                    table: "resources",
                    row: i as u32,
                    field: "placeholder",
                });
            }
        }
        // @ref LLP 1038 D5 — compiled data and its argument list form one cache entry.
        for (i, resource) in self.resources.iter().enumerate() {
            // @ref LLP 1027.005 D6 — the identity is the remaining prefix.
            if u32::from(resource.context) > resource.args.len {
                return Err(PlanError::BadReference {
                    table: "resources",
                    row: i as u32,
                    field: "context",
                });
            }
            let valid = if resource.initial.len == 0 {
                resource.initial_args.len == 0
            } else {
                matches!(Value::from_bytes(self.bytes(resource.initial_args)), Ok(Value::List(args)) if args.len() == resource.args.len as usize)
            };
            if !valid {
                return Err(PlanError::BadReference {
                    table: "resources",
                    row: i as u32,
                    field: "initial_args",
                });
            }
            // @ref LLP 1017.000 P4c — over a list: its list and key, a list
            // type, and nothing compiled, placed or kept for it.
            let list = self.types.get(resource.ty.0 as usize);
            if resource.each.len != 0
                && (resource.each.len != 2
                    || !list.is_some_and(|t| t.kind == TypeKind::List && t.elem.is_some())
                    || resource.initial.len != 0
                    || resource.placeholder.is_some()
                    || resource.context != 0 && !self.visit_resource(resource))
            {
                return Err(PlanError::BadReference {
                    table: "resources",
                    row: i as u32,
                    field: "each",
                });
            }
        }
        for (i, surface) in self.surfaces.iter().enumerate() {
            let expected = if surface.args.len != 0
                && self
                    .str(self.surface_arg(surface.args.iter().next().unwrap()).name)
                    .is_empty()
            {
                SurfaceArgsMode::Positional
            } else {
                SurfaceArgsMode::Named
            };
            if surface.mode != expected {
                return Err(PlanError::BadReference {
                    table: "surfaces",
                    row: i as u32,
                    field: "mode",
                });
            }
            // A surface's argument names are few: a scan, not a tree's code.
            let mut names: Vec<&str> = Vec::new();
            let mut positional = false;
            for id in surface.args.iter() {
                let name = self.str(self.surface_arg(id).name);
                positional |= name.is_empty();
                let repeated = !name.is_empty() && names.contains(&name);
                if !name.is_empty() && !repeated {
                    names.push(name);
                }
                if repeated || (positional && !names.is_empty()) {
                    return Err(PlanError::BadReference {
                        table: "surfaces",
                        row: i as u32,
                        field: "args",
                    });
                }
            }
        }
        for (i, r) in self.regions.iter().enumerate() {
            let want = match r.kind {
                RegionKind::When | RegionKind::Match => 2,
                RegionKind::Each => 1,
            };
            if r.arms.len != want {
                return Err(PlanError::RegionArms {
                    region: i as u32,
                    kind: r.kind,
                    arms: r.arms.len,
                });
            }
            for a in r.arms.iter() {
                if self.arm(a).region.0 as usize != i {
                    return Err(PlanError::ArmOwner { arm: a.0 });
                }
            }
        }
        self.validate_timers()?;
        for i in 0..self.mutations.len() {
            self.validate_mutation_slot(MutationsId(i as u32))?;
        }
        for (i, face) in self.faces.iter().enumerate() {
            if !is_portable_asset_path(self.str(face.source)) {
                return Err(PlanError::FaceSource { face: i as u32 });
            }
            if !(1..=1000).contains(&face.weight)
                || !(face.weight..=1000).contains(&face.weight_max)
            {
                return Err(PlanError::FaceWeight {
                    face: i as u32,
                    weight: face.weight,
                });
            }
            if face.stretch_min == 0 || face.stretch_max < face.stretch_min {
                return Err(PlanError::FaceStretch { face: i as u32 });
            }
            if face.optical_max < face.optical_min {
                return Err(PlanError::FaceOptical { face: i as u32 });
            }
        }
        for (i, family) in self.families.iter().enumerate() {
            // A family's faces are few: a scan, not a hash table's code.
            let mut coordinates = Vec::new();
            for face_id in family.faces.iter() {
                let face = self.face(face_id);
                let coordinate = (
                    face.weight,
                    face.weight_max,
                    face.stretch_min,
                    face.stretch_max,
                    face.italic,
                );
                if coordinates.contains(&coordinate) {
                    return Err(PlanError::DuplicateFace {
                        family: i as u32,
                        face: face_id.0,
                        weight: face.weight,
                        italic: face.italic,
                    });
                }
                coordinates.push(coordinate);
            }
        }
        self.validate_stacks()?;
        // @ref LLP 1121 D8 — looks by node, then state, one a state a node
        // (hosts binary-search by node).
        if let Some(i) = self
            .looks
            .windows(2)
            .position(|pair| (pair[0].node.0, pair[0].state) >= (pair[1].node.0, pair[1].state))
        {
            return Err(PlanError::BadReference {
                table: "looks",
                row: i as u32 + 1,
                field: "node",
            });
        }
        if let Some(i) = self.looks.iter().position(|l| !l.has_state()) {
            return Err(PlanError::BadReference {
                table: "looks",
                row: i as u32,
                field: "state",
            });
        }
        self.validate_texts(defer_catalogs)?;
        self.validate_site_depth()?;
        self.validate_acyclic_types()
    }

    /// Every node and region sits at most [`MAX_SITE_DEPTH`] levels below
    /// the root, following node parents and arm regions (no recursion here).
    /// A site with a parent is in its parent's arm, so a walk out through
    /// arms (`frame_cut`) follows these same edges and ends too.
    fn validate_site_depth(&self) -> Result<(), PlanError> {
        let sites = self.nodes.iter().map(|n| ("nodes", n.parent, n.arm));
        let sites = sites.zip(0..).chain(
            self.regions
                .iter()
                .map(|r| ("regions", r.parent, r.arm))
                .zip(0..),
        );
        for ((table, parent, arm), row) in sites {
            if parent.is_some_and(|p| self.node(p).arm != arm) {
                return Err(PlanError::BadReference {
                    table,
                    row,
                    field: "arm",
                });
            }
        }
        // Sites: nodes first, then regions. 0 = unknown, u32::MAX = on the path.
        let first_region = self.nodes.len();
        let mut depth = vec![0u32; first_region + self.regions.len()];
        let up = |site: usize| -> Option<usize> {
            let (parent, arm) = match site.checked_sub(first_region) {
                None => {
                    let node = self.node(NodesId(site as u32));
                    (node.parent, node.arm)
                }
                Some(r) => (self.regions[r].parent, self.regions[r].arm),
            };
            match (parent, arm) {
                (Some(node), _) => Some(node.0 as usize),
                (None, Some(arm)) => Some(first_region + self.arm(arm).region.0 as usize),
                (None, None) => None,
            }
        };
        let refuse = |site: usize| match site.checked_sub(first_region) {
            None => PlanError::SiteTooDeep {
                table: "nodes",
                row: site as u32,
            },
            Some(r) => PlanError::SiteTooDeep {
                table: "regions",
                row: r as u32,
            },
        };
        let mut path = Vec::new();
        for start in 0..depth.len() {
            let mut site = Some(start);
            while let Some(s) = site.filter(|s| depth[*s] == 0) {
                if path.len() >= MAX_SITE_DEPTH {
                    return Err(refuse(start));
                }
                depth[s] = u32::MAX;
                path.push(s);
                site = up(s);
            }
            let mut below = match site {
                None => 0,
                Some(s) if depth[s] == u32::MAX => return Err(refuse(s)),
                Some(s) => depth[s],
            };
            while let Some(s) = path.pop() {
                below += 1;
                if below as usize > MAX_SITE_DEPTH {
                    return Err(refuse(s));
                }
                depth[s] = below;
            }
        }
        Ok(())
    }

    /// Whether this plan restores window-local values.
    pub fn has_restoration_state(&self) -> bool {
        #[cfg(exact_restoration_state)]
        return !self.restoration_state.is_empty();
        #[cfg(not(exact_restoration_state))]
        false
    }

    /// Whether a slot of type `ty` may be persisted (LLP 1116 D5): no part of it is `unit`.
    /// The type table may still hold a cycle here, so each type is read once.
    pub fn persistable(&self, ty: TypesId) -> bool {
        let mut seen = vec![false; self.types.len()];
        let mut next = vec![ty];
        while let Some(t) = next.pop() {
            if core::mem::replace(&mut seen[t.0 as usize], true) {
                continue;
            }
            let row = self.type_(t);
            if row.kind == TypeKind::Unit {
                return false;
            }
            next.extend(row.elem);
            next.extend(row.fields.iter().map(|f| self.field(f).ty));
        }
        true
    }

    /// The region whose instance frame holds an owned slot's value: its
    /// owning arm's region. `None` for a root slot.
    pub fn owner_region(&self, slot: &SlotsRow) -> Option<RegionsId> {
        slot.owner.map(|arm| self.arm(arm).region)
    }

    /// Validate the slot relation a mutation assignment relies on at runtime.
    pub fn validate_mutation_slot(&self, mutation: MutationsId) -> Result<(), PlanError> {
        let row = self.mutation(mutation);
        let slot = self.slot(row.slot);
        if !self.valid_mutation_owner(mutation.0 as usize, slot.owner) {
            return Err(PlanError::MutationSlotOwned {
                mutation: mutation.0,
                slot: row.slot.0,
            });
        }
        let slot_ty = self.type_(slot.ty);
        if slot_ty.kind != TypeKind::Option || slot_ty.elem != Some(row.ty) {
            return Err(PlanError::MutationSlotType {
                mutation: mutation.0,
                slot: row.slot.0,
            });
        }
        Ok(())
    }

    /// This plan without its resources' compiled values (`initial` and
    /// `initial_args`), the data pool rebuilt to hold only what its other
    /// rows still name. It is what a data module binds with: a source reads
    /// the plan's declarations there, never the bake's answers, which can be
    /// most of a baked plan's bytes.
    pub fn without_compiled_values(&self) -> Plan {
        let mut plan = self.clone();
        for row in &mut plan.resources {
            row.initial = Bytes::default();
            row.initial_args = Bytes::default();
        }
        plan.retain_named_data();
        plan
    }

    /// Remove compiled answers and arguments for the plan's account-scoped resources.
    pub fn clear_account_initials(&mut self, sources: &[ResourceSource]) {
        if sources.is_empty() {
            return;
        }
        assert_eq!(self.resources.len(), sources.len());
        let mut removed = false;
        for (row, source) in self.resources.iter_mut().zip(sources) {
            if source.account_scoped() && (row.initial.len != 0 || row.initial_args.len != 0) {
                row.initial = Bytes::default();
                row.initial_args = Bytes::default();
                removed = true;
            }
        }
        if removed {
            self.retain_named_data();
        }
    }

    fn retain_named_data(&mut self) {
        let old = core::mem::take(&mut self.data);
        let mut data = Vec::new();
        let mut moved = BTreeMap::new();
        self.each_bytes_mut(&mut |b: &mut Bytes| {
            if b.len == 0 {
                *b = Bytes::default();
                return;
            }
            let offset = *moved.entry((b.offset, b.len)).or_insert_with(|| {
                let at = data.len() as u32;
                data.extend_from_slice(&old[b.offset as usize..(b.offset + b.len) as usize]);
                at
            });
            b.offset = offset;
        });
        self.data = Cow::Owned(data);
    }
}

/// Whether a plan asset source is a portable local relative path.
///
/// Paths use `/`-separated non-empty segments. Schemes, authorities, roots,
/// queries, fragments, parent/current traversal, URL escapes, backslashes,
/// and control characters are refused before any host resolves the source.
pub fn is_portable_asset_path(source: &str) -> bool {
    if source.is_empty()
        || source.starts_with('/')
        || source.contains([':', '?', '#', '%', '\\'])
        || source.bytes().any(|byte| byte < b' ' || byte == 0x7f)
    {
        return false;
    }
    source
        .split('/')
        .all(|segment| !segment.is_empty() && segment != "." && segment != "..")
}

pub use sources::{
    account_field, account_source, authored_source, host_owned_source, is_account_source,
    runner_owned_source, ResourceSource, FRAMES, PICTURE, PLACED_WIDGETS, RUNNER_OWNED_SOURCES,
};

impl Plan {
    /// The bit a platform holds in a `hatches` row's mask (LLP
    /// 1075.003.000.001 §4.3), in the order the manifest's names are listed.
    pub fn hatch_platform_bit(platform: &str) -> u16 {
        page::PLATFORMS
            .iter()
            .position(|p| *p == platform)
            .map_or(0, |i| 1 << i)
    }

    /// Declare a hatch word and the platforms that handle it, after
    /// lowering: the row comes from `app.json`, not from Contract.
    pub fn add_hatch(&mut self, word: &str, platforms: u16) {
        let word = self.intern(word);
        self.hatches.push(HatchesRow { word, platforms });
    }

    /// Each used extension's interface identity, including event-only packages.
    pub fn package_extensions(&self) -> BTreeMap<&str, &str> {
        self.modules
            .iter()
            .map(|m| (m.extension, m.package))
            .chain(self.views.iter().map(|v| (v.extension, v.package)))
            .chain(self.module_events.iter().map(|e| (e.extension, e.package)))
            .map(|(extension, package)| (self.str(extension), self.str(package)))
            .collect()
    }

    /// The wire name of a declared package event.
    pub fn view_event_name(&self, handler: &HandlersRow) -> Option<&str> {
        self.view_event(handler).map(|(name, _)| name)
    }

    /// Split a package event's trailing wire name from its bound arguments.
    pub fn view_event(&self, handler: &HandlersRow) -> Option<(&str, ArgsRange)> {
        if handler.event != EventKind::Message {
            return None;
        }
        let mut bound = handler.args;
        bound.len = bound.len.checked_sub(1)?;
        let body = self.arg(ArgsId(bound.start + bound.len)).expr;
        let mut code = bytecode::instructions_of(self.code_at(body));
        let name = code.next()?.ok()?;
        if name.op != Opcode::Str
            || code.next()?.ok()?.op != Opcode::Return
            || code.next().is_some()
        {
            return None;
        }
        let marker = self.str(StrId(name.args[0] as u32));
        Some((marker.strip_prefix(EVENT_MARKER)?, bound))
    }

    /// Declare a package's view, after lowering: the row comes from the
    /// package's `exact.json`, not from Contract (LLP 1133.001 D1).
    pub fn add_view(
        &mut self,
        tag: &str,
        interface: (&str, &str),
        displayed: bool,
        binds: &[&str],
        agent: &str,
    ) {
        let row = ViewsRow {
            tag: self.intern(tag),
            extension: self.intern(interface.0),
            package: self.intern(interface.1),
            displayed,
            binds: self.intern(&binds.join(" ")),
            agent: self.intern(agent),
        };
        self.views.push(row);
    }

    /// Replace module row `i`'s declared substitute, after lowering: the
    /// bake adds what `app.json` says the platform would show (LLP 1133.023
    /// §10).
    pub fn set_module_substitute(&mut self, i: usize, json: &str) {
        let id = self.intern(json);
        self.modules[i].substitute = id;
    }

    /// Set tool row `i`'s face, the manifest's `intents` face for it as a
    /// JSON object (LLP 1133.023 D8), after lowering.
    pub fn set_tool_face(&mut self, i: usize, json: &str) {
        let id = self.intern(json);
        self.tools[i].face = id;
    }

    /// The package view row of `tag`, if a package serves it.
    pub fn view_named(&self, tag: &str) -> Option<&ViewsRow> {
        self.views.iter().find(|v| self.str(v.tag) == tag)
    }

    /// Whether a token's value reads a custom property other than a run-time
    /// dial's. What such a property holds is not in the plan, so the value is
    /// part of the structure; a formula over a dial is a value like any other.
    fn names_property(&self, value: StrId) -> bool {
        self.str(value)
            .split("(--exact-dial-")
            .any(|part| part.contains("(--"))
    }

    /// Apply the values of a structurally equivalent design without renumbering
    /// strings used by retained bytecode or by other tables.
    pub fn with_design<'a>(&self, next: &'a Plan) -> Option<Cow<'a, Plan>> {
        let (structure, mut values) = self.structure_parts();
        if structure != next.structure() {
            return None;
        }
        if self.code == next.code
            && self
                .strings
                .iter()
                .enumerate()
                .all(|(i, text)| values[i] || next.strings.get(i) == Some(text))
        {
            return Some(Cow::Borrowed(next));
        }
        // A token may share a string with an instruction or another token.
        // Only the slots omitted from the structure are free to overwrite.
        let mut assigned = BTreeMap::new();
        let mut live = self.clone();
        let mut replace = |id: &mut StrId, source| {
            let i = id.0 as usize;
            if core::mem::take(&mut values[i]) {
                live.strings.set(i, next.str(source));
            } else if let Some(previous) = assigned.get(&source) {
                *id = *previous;
            } else if &live.strings[i] != next.str(source) {
                *id = StrId(live.strings.len() as u32);
                live.strings.push(next.str(source));
            }
            assigned.insert(source, *id);
        };
        for (row, new) in live.theme.iter_mut().zip(&next.theme) {
            replace(&mut row.value, new.value);
        }
        for (row, new) in live.theme_slices.iter_mut().zip(&next.theme_slices) {
            replace(&mut row.value, new.value);
        }
        Some(Cow::Owned(live))
    }

    fn intern(&mut self, text: &str) -> StrId {
        let found = self.strings.iter().position(|s| s == text);
        match found {
            Some(i) => StrId(i as u32),
            None => {
                let id = StrId(self.strings.len() as u32);
                self.strings.push(text);
                id
            }
        }
    }

    /// Whether an HTTP request can be repeated by a change to its trailing arguments.
    pub fn has_http_context(&self) -> bool {
        self.resources
            .iter()
            .any(|row| row.context != 0 && self.fetch_named(self.str(row.source)).is_some())
    }

    // The compiler lifts a route read over the router's visits, keyed by Entry.id.
    fn visit_resource(&self, row: &ResourcesRow) -> bool {
        let (Some(router), Some((list, key))) = (self.router, self.resource_each(row)) else {
            return false;
        };
        let Some(list) = self.code.range(list) else {
            return false;
        };
        let first = bytecode::instructions(&list).next();
        let mut id = asm::Asm::new();
        id.load_param(0).field(0);
        self.str(row.name).contains('#')
            && matches!(first, Some(Ok(op)) if op.op == Opcode::LoadSlot && op.args[0] == u64::from(router.0))
            && self
                .code
                .range(key)
                .is_some_and(|code| *code == id.finish())
    }

    /// A resource over a list's list and key codes (LLP 1017.000 P4c);
    /// `None` for a resource of one request.
    pub fn resource_each(&self, r: &ResourcesRow) -> Option<(Code, Code)> {
        let mut each = r.each.iter().map(|a| self.arg(a).expr);
        Some((each.next()?, each.next()?))
    }

    /// A serving-origin grant resolves only in the HTTP(S) document that owns the source.
    pub const SERVING_ORIGIN: &'static str = "serving";

    /// A host without a serving origin cannot dispatch a root-relative source.
    pub const MISSING_SERVING_ORIGIN: &'static str = "This source needs a serving HTTP(S) origin. Serve the publication over HTTP(S) or declare an absolute source URL for this host.";

    /// The declared row of source `name`, when the runner answers it with
    /// one HTTP request (LLP 1162.001).
    pub fn fetch_named(&self, name: &str) -> Option<&FetchesRow> {
        self.fetches
            .iter()
            .find(|f| self.str(self.sources[f.source.0 as usize].name) == name)
    }

    /// Where to look after `reason` on HTTP failure: a top-level member, or a JSON Pointer
    /// when it starts with `/`.
    pub fn refusal_field(&self, source: SourcesId) -> Option<&str> {
        self.refusals
            .binary_search_by_key(&source.0, |row| row.source.0)
            .ok()
            .map(|i| self.str(self.refusals[i].field))
    }

    fn validate_refusals(&self) -> Result<(), PlanError> {
        let mut fetches = self.fetches.iter();
        let mut previous = None;
        for (i, row) in self.refusals.iter().enumerate() {
            if previous.is_some_and(|id| id >= row.source.0)
                || !fetches.any(|f| f.source == row.source)
                || matches!(self.str(row.field), "" | "reason")
            {
                return Err(PlanError::BadReference {
                    table: "refusals",
                    row: i as u32,
                    field: "source or field",
                });
            }
            previous = Some(row.source.0);
        }
        Ok(())
    }

    /// A declared source's parts in `range`, each as `(name, value)`.
    pub fn fetch_parts(&self, range: FetchPartsRange) -> impl Iterator<Item = (&str, &str)> {
        let start = range.start as usize;
        self.fetch_parts[start..start + range.len as usize]
            .iter()
            .map(|p| (self.str(p.name), self.str(p.value)))
    }

    /// The action that takes the result of a command ([`command_result`]).
    pub fn result_action(&self, command: &str) -> Option<ActionsId> {
        let name = command_result(command)?;
        let at = self.actions.iter().position(|a| self.str(a.name) == name)?;
        Some(ActionsId(at as u32))
    }

    /// Every action that a reveal's `then=` can run, once.
    pub fn reveal_actions(&self) -> Vec<ActionsId> {
        self.actions_after(|command| command.starts_with(REVEAL_THEN))
    }

    /// Every action that the `then=` of a `setSelectionRange` can run, once.
    pub fn selection_actions(&self) -> Vec<ActionsId> {
        self.actions_after(|command| command.starts_with(SELECTION_THEN))
    }

    /// Every action that the `then=` of a command can run, once.
    pub fn result_actions(&self) -> Vec<ActionsId> {
        self.actions_after(|command| command_result(command).is_some())
    }

    fn actions_after(&self, then: impl Fn(&str) -> bool) -> Vec<ActionsId> {
        let mut found = Vec::new();
        // Without such a name there is no such command, and no need to read the code.
        if self.strings.iter().any(|s| then(s)) {
            self.each_code(&mut |code| {
                for op in bytecode::instructions(&self.code_at(code)).flatten() {
                    if op.op == Opcode::Command {
                        let command = self.str(StrId(op.args[0] as u32));
                        found.extend(then(command).then(|| self.result_action(command)).flatten());
                    }
                }
            });
            found.small_sort();
            found.dedup();
        }
        found
    }

    /// The native module row of source `name`, when a module answers it
    /// rather than the app's data (LLP 1133.002 D13).
    pub fn module_named(&self, name: &str) -> Option<&ModulesRow> {
        self.modules
            .iter()
            .find(|m| self.str(self.sources[m.source.0 as usize].name) == name)
    }

    /// Whether `platform`'s module handles `word`, as the plan says it: true
    /// for a plan that lists no words at all (one baked before the row, or an
    /// app that declares none), since then only the module can say.
    pub fn handles_hatch(&self, word: &str, platform: &str) -> bool {
        if self.hatches.is_empty() {
            return true;
        }
        let bit = Self::hatch_platform_bit(platform);
        self.hatches
            .iter()
            .any(|row| self.str(row.word) == word && row.platforms & bit != 0)
    }

    /// Root resource indices read transitively by `row.predicate` (`LLP 1212.001` D2),
    /// encoded as comma-separated decimal `u32` indices (`""` when synchronous).
    pub fn route_guard_resources(&self, row: &RouteGuardsRow) -> Vec<u32> {
        self.route_guard_resource_ids(row).collect()
    }

    /// Iterate a guard's resource indices without materializing the list.
    pub fn route_guard_resource_ids(&self, row: &RouteGuardsRow) -> impl Iterator<Item = u32> + '_ {
        self.str(row.resources)
            .split(',')
            .filter_map(|part| part.parse().ok())
    }

    /// The synthesized `@route_hold` root bool slot, if any route guard is resource-backed
    /// (`LLP 1212.001` D2).
    pub fn route_hold_slot(&self) -> Option<SlotsId> {
        self.route_guards.iter().find_map(|g| g.hold_slot)
    }

    /// Statically enumerated parameter values for a `render=build pages=...` route (`LLP 1235` D2).
    ///
    /// Returns `Some(values)` (possibly empty for `pages=[]`) when `route.pages == STATIC_PAGES`,
    /// or `None` for open routes and external `pages=source(...)` declarations.
    pub fn route_static_pages(&self, route: &RoutesRow) -> Option<Vec<String>> {
        if self.str(route.pages) != STATIC_PAGES {
            return None;
        }
        let Ok(Value::List(items)) = Value::from_bytes(self.bytes(route.pages_args)) else {
            return None;
        };
        items
            .iter()
            .map(|v| v.as_str().map(alloc::borrow::ToOwned::to_owned))
            .collect()
    }
}

pub mod collection;
pub mod launch_set;
