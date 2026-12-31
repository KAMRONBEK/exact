// Explicit paths let each suite resolve sibling modules and #[path] helpers identically to standalone targets.
#![allow(clippy::duplicate_mod, clippy::module_inception)]

#[path = "dense.rs"]
mod dense;
#[path = "derive.rs"]
mod derive;
#[path = "fallback.rs"]
mod fallback;
#[path = "fallback_contract.rs"]
mod fallback_contract;
#[path = "hash.rs"]
mod hash;
#[path = "lent.rs"]
mod lent;
#[path = "lifecycle.rs"]
mod lifecycle;
#[path = "limits.rs"]
mod limits;
#[path = "paged.rs"]
mod paged;
#[path = "paged_comparison.rs"]
mod paged_comparison;
#[path = "paged_cursor.rs"]
mod paged_cursor;
#[path = "paged_sound.rs"]
mod paged_sound;
#[path = "shells.rs"]
mod shells;
#[path = "sound.rs"]
mod sound;
#[path = "span_encode.rs"]
mod span_encode;
#[path = "staged.rs"]
mod staged;
#[path = "store.rs"]
mod store;
#[path = "tools.rs"]
mod tools;
