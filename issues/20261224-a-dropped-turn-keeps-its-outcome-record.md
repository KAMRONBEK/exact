# A dropped turn keeps its outcome record

**Status** Open · 2026-12-24, read in the code and not run

**Systems** Core turns (`engine/core/src/journal.rs`, `engine/core/src/stepped.rs`)

`PreAdmissionReserve::reserve` (journal.rs:736) adds a record for each turn, and `finish` completes the
first one that is open. A turn that is dropped before `finish` leaves its record behind, so the next
turn completes that one and its own stays open. Every dropped turn counts against
`Limits::outcome_records` for good, since `forget` only removes completed records.

No app reaches this: only `turn_async` (stepped.rs:79) can be dropped halfway, and only tests call it.
