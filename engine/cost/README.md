# Engine cost

Shared retired-instruction measurement and scaling-law harness for `engine/api` on arm64 macOS (`LLP 1172.005` E18). This crate is test tooling; apps do not depend on it. Complete `CoreEngine` product cost laws live in `engine/core-cost/`.

Run from the repository root, using this worktree's `target/`. Measuring tests are ignored in debug builds:

```sh
cargo test --release -p exact-engine-cost -- --test-threads=1
cargo test --release -p exact-engine-cost -- --ignored --exact tests::wide_tests::window_tests::window_move --test-threads=1 --nocapture
cargo test --release -p exact-engine-cost -- --ignored --exact rows::row_publication_phases --test-threads=1 --nocapture
cargo test --release -p exact-engine-cost -- --ignored --exact tests::seeded_quadratic_acceptance_fails --test-threads=1
```

The last command above must fail.

To check the shipping engine on an Apple silicon Mac, run the deciding table from the repository root.

```sh
cargo test -p exact-apple-tool --lib the_shipping_engine_keeps_its_deciding_bounds -- --ignored --nocapture
```

For example, to measure opening 10,000 notes, find the `WHOLE` reading with
`"n":10000` and the `open+list-reply` phase. Compare `core.total` with the
`open` bound in `engine/core-cost/tests/deciding.rs`. The phases separate
reading and mounting the rows from laying them out and publishing the scene.
`WHOLE-CONSECUTIVE` reports the mean across repeated opens. The corresponding
Rows readings are `DECIDING` and `CONSECUTIVE`. A `DECIDED` line names a
failed check.

Never run measured commands concurrently: the counter covers this process. An unavailable `proc_pid_rusage` v4 instruction counter refuses with its fix.

- `src/counter.rs` and `src/resident.rs` provide the `measured` bracket and resident allocator (also included by `layout/block/tests/bounded_runs.rs`).
- `src/lib.rs` and `src/rows.rs` provide `Font`, `Sample`, `run`, `run_with`, `rows_plan`, `rows_run`, `law`, `ceiling`, and `calibration` for `engine/core-cost/` and `apple/inputs/`.
- `src/turn_tests.rs`, `src/wide_tests.rs`, and `src/window_tests.rs` verify `CoreEngine` turn retention, widened shape interactions, virtualized list window laws, and seeded negative refusals.
