# Contract reference

The front end is copied from exact2 commit `9d95ed765` (LLP 1177 §3).
`copied/contract.toml` records its sources, behavioral checks and warm measurements.

Run `cargo test --locked -p contract --test all behavior::` for the behavior suite.
Its 35 corpus tests compile plans, round-trip the codec, then check runner observations:
state, rendered properties, events, resources, mutations and timers. The
rejection test checks every case in `contract/corpus/rejects.txt` against
its diagnostic id. Compatibility is judged by observed behavior.

Run the whole compiler suite with
`cargo test --locked -p contract --no-fail-fast`. The parser, type checker,
analyzer and lowerer also have independent Cargo suites. The copy inventory
assigns each check to the gate or hourly lane from its measured warm duration.

`reference/` holds the function-rule table, embedded recipe text, starter
Contract examples and operation-help text. Binary, module-view and snapshot
fixtures live under `contract/tests/reference/`; Forma and data keep their
fixtures beside their own tests.

Compile hello and Caltrain from the repository root:

```sh
cargo run --locked -p contract -- build apps/hello/app.contract -o target/hello.plan
cargo run --locked -p contract -- build apps/caltrain/app.contract -o target/caltrain.plan
```

Both apps use Rust data sources. The ambient TypeScript checker, package-specific
integration suites, editor grammar checks and host drives return with their
feature inputs. Self-contained compiler and design-tool tests remain runnable.

## Finding what multiplies in a compile

`EXACT_FRAMING_CENSUS=1` prints on standard error which components share a compiled body, once the
plan exists. When a compile runs out of time or memory before that, use `--progress` with
`contract check` or `contract build`:

```sh
contract check app.contract --json --progress 2> progress.txt
```

`EXACT_FRAMING_CENSUS=progress` does the same for a compile that another program starts.
[A build is slow or runs out of memory](../docs/site/pages/pitfalls.md#a-build-is-slow-or-runs-out-of-memory)
explains the phases and their counts.

For a call such as `Control(loading=false)`, the compiler still checks the loading
branch for errors. When it can leave that branch out of the plan, look for `prune`
in the progress records. Compare `peak_rss_mib` at the end of the first check and
at the end of the build to see how much the later phases raised the peak.

Before expansion, a `site_product` record identifies the nested slot calls with the largest
product of outlet counts in each view. Look at `calls` for the wrappers and `sites` for the
places where each draws the fill. Ten wrappers with two outlets each give 1,024 possible draws
before sharing or pruning. When only styling differs and the fill can keep its state across
the change, draw it once and put the condition on the surrounding element.

Each `EXACT_FRAMING_PROGRESS` line is written as the work happens. A `phase` record comes when a
phase begins and an `ended` record when it ends, with its milliseconds.
The last line with `components` and `fills` names the components with the most instances and
the lines whose content was drawn most often. Its `sites` counts places on the page, and `held`
counts those with nodes of their own. The expansion in `check` keeps one copy of a fill for the
places that read it alike, so there `held` grows with the source while `sites` can double with
each wrapper. Past 8,192 sites, equal calls of a component share their nodes too, with the children
that they pass if these are written at one place. All of these counts are provisional. The census
follows if the compile finishes.

A page that would copy one fill more than 4,096 times is refused with `syntax-inline-copies`. A
large page gets this refusal once an expansion has 8,192 sites, before the copies are built. The
compile then stops: it reports the errors found so far and does not check the types in the view of
the root component.

## Measuring compile work

On macOS, run the cost check from the repository root.

```sh
cargo test --locked -p contract --test compile_cost -- --test-threads=1 --nocapture
```

For each app, compare the lowest of the five warm instruction counts on
the `seed=false` line with its ceiling in
[`compile-cost.toml`](cli/tests/compile-cost.toml). The `seed=true` run
compiles twice and must exceed the ceiling for every app.

To profile Duo Lab, keep the release symbols and sample the test executable
during its eight seconds of repeated compiles. Use the development profile
for the ceiling check above.

```sh
test_binary=$(
  CARGO_PROFILE_RELEASE_STRIP=false CARGO_PROFILE_RELEASE_LTO=false \
    cargo test --locked --release -p contract --test compile_cost --no-run 2>&1 |
    tee /dev/stderr | sed -n 's/.*Executable .* (\(.*\))/\1/p'
)
"$test_binary" --ignored profile_duo &
pid=$!
sample "$pid" 7 1 -file duo.sample
wait "$pid"
```

To separate app growth from compiler work, measure both versions of the
app with one compiler that accepts both. Then hold the app fixed and
compare compilers on the same machine. Compare the emitted plans byte
for byte after an optimization.
