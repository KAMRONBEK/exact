# The shipped VM, extracted and proved against the model

`runner/src/machine.rs` is the expression VM's machine: one step of
`vm::eval`'s loop (a callback body's end, else the instruction at the
position), generic over the value (`Val`) and over everything else a body
touches (`Host`: the code, the environment, the roster, the effects, the
resource bounds). `runner/src/vm.rs` instantiates it with `exact_plan::Value`
and the runner's `Env`; `compare::equal` is the machine's `equal`.

This directory extracts that file, as shipped, to Lean and proves it refines
`semantics/Contract/Vm.lean`:

```
runner/src/machine.rs ──#[path]── src/lib.rs (crate vm-extract, its own workspace)
        │ Charon (MIR → LLBC)            │ Aeneas (LLBC → pure Lean)
        └──────────────► lean/VmExtract/Types.lean, Funs.lean (generated, not committed)
lean/VmExtract/Model.lean, Host.lean   Val and Host for the model's Value, Env, Effects
lean/VmExtract/*.lean                  the proofs
```

## What is proved

All without `sorry`; `VmExtract.lean` prints each theorem's axioms, which
must be Lean's own (`propext`, `Classical.choice`, `Quot.sound`).

- `equal_ok` (`Equal.lean`): whenever the extracted `machine::equal` returns,
  it returns `Contract.Value.equal`.
- `step_ok` (`Step.lean`): on a Rust machine and host related to a model
  machine (`Rel`: same position, operand stack, locals, callbacks, effects, in
  the same code and environment), whenever the extracted `machine::step`
  returns, `Contract.Vm.step` runs on to a related machine, returns the same
  value with the same effects, or traps with the corresponding trap
  (`TrapRel`). The proof covers instructions produced by `encIns`
  (`Exec*.lean`) and a callback body's end (`BodyEnd.lean`). It does not
  cover the Rust arms for `CallFn` or `CountScalars`. The model runs
  shared functions in `VmRows` and decodes a scalar count as a call to
  `Array.from(...).length`, which `encIns` encodes as `Call`.
- `machine_run_ok` (`Fix.lean`, with `Run.lean`): whenever the extracted
  `machine::run` returns, the model's interpreter `Contract.Vm.runFrom`
  (with enough fuel) returns the same value and effects, or traps
  correspondingly. `run` is a `partial_fixpoint`; fixpoint induction shows
  what it returns is the end of a finite run of steps (`RRun`), and
  `machine_run_of` the converse.

The direction is soundness: what the shipped code computes, the model
computes. That the shipped code never panics (Aeneas's `fail`: an index out
of range, an arithmetic overflow, a vector past `usize::MAX`) is not proved.

## The trusted base

1. **Charon and Aeneas** translate the Rust faithfully (pinned below).
2. **`FunsExternal.lean`**: models of the standard functions Aeneas leaves
   out (`Vec::pop`, `truncate`, `split_off`, `is_empty`, `Default`,
   `mem::take`), each the documented behaviour over the vector's elements.
   `check.sh` refuses an extraction that asks for one not modelled.
3. **The instances.** The proofs are about the machine instantiated with
   `valInst` and `hostInst` (`Model.lean`, `Host.lean`); that the runner's
   `impl Val for Value` and `impl Host for Run` (`vm.rs`) behave as those do
   is checked by reading and by the differential tests, method by method:
   - numbers: `f64` is `Contract.F64` (`Prelude.lean`), and `Val::num`,
     `negate`, `num_eq` are `Contract.F64`'s operations (`%` is
     `Number.fmod`), which `Binary64Facts` proves correctly rounded and
     `difftest arith` checks against the hardware's `f64`;
   - `kind` is the constructor view, `str_eq` string equality (the runner's
     shared-allocation shortcut answers the same), `concat` string append;
   - `str_cmp` uses UTF-16 order (`Contract.Str.lt`), with the number-or-string
     `cmp2` helper refining all four comparison opcodes;
   - the loads read what `difftest lowering` maps the runner's `Env` to
     (`Contract.Vm.Env`); `call` is `Contract.stdlib` (the corpus and random
     sweeps); `fetch` decodes as `Contract.Vm.decode` does, a jump's byte
     target being the instruction index there (`encIns`);
   - the resource bounds: the model's `steps`, `kept` and `concat` never
     refuse; the runner's may (`IterationLimit`, `CallLimit`, `CallDepth`,
     `ValueTooLarge`, `ValueTooDeep`, `StringTooLong`) — the refinement the semantics already
     names (`semantics/README.md`). `NativeProps` is outside the model: any
     outcome there corresponds to its `unsupported`.
4. **Lean.** `Contract/*.lean` is compiled here at Aeneas's Lean
   (`lean-toolchain`), not the semantics' own; `Contract.Vm` and its imports
   build under both.

## Running it

```
sh semantics/vm-extract/check.sh
```

regenerates the extraction and checks the proofs (a few minutes; Aeneas runs
`-sequential`). It skips, naming the missing tool, when one is absent (exit status 77). The
async lane's `vm-extract` check runs it.

Tools are installed outside the repository and selected explicitly:

| | |
|---|---|
| Charon | `c8f15d7d658c86a95658f71ad99cddd4be002e04` (Aeneas's `charon-pin`); `cargo build --release` in `charon/` under `nightly-2026-09-17` with `rustc-dev`, `llvm-tools`, `rust-src`; set `CHARON` to the built executable and `CHARON_TOOLCHAIN=nightly-2026-09-17` |
| Aeneas | `557eff83ecef5083b98a52a94ca7fae63d6c1dab`; `gmake build-dev` with OCaml 5.3.0 and its documented packages; set `AENEAS_DIR` to this checkout and link its `charon` to the Charon checkout |
| Lean | Aeneas's `backends/lean`: `lake exe cache get && lake build` (Lean 4.31.0, mathlib) |

Put `lake` on `PATH`. `CHARON`, `CHARON_TOOLCHAIN` and `AENEAS_DIR` are
required; there are no machine-specific paths in the configuration.
Temporary extraction and Cargo output stay in this worktree's `target/`.
Generated `Types.lean` and `Funs.lean` are outputs, not inputs or files to
edit. The check reads the runner's machine directly through `#[path]`.
The complete input set and measured scheduling classification are in
`copied/semantics.toml`.

`Contract.Eval.formatting` keeps its empty-locale arms ahead of a separate
localized and fixed-digit fallback, with a result-shape lemma for each fallback
outcome. One matcher over all 34 arms makes Lean 4.31.0 generate overlapping
string and list-pattern splitters beyond the default 200,000-heartbeat budget
under both Lean 4.31.0 and 4.34.1.
The separate matchers check at that default under both Lean versions; no
theorem statement or formatting arm changes. The semantics' ordinary build
also has a larger command budget for lazy equation generation, so its successful
build alone does not establish compatibility with the extraction's defaults.

`sh semantics/vm-extract/test-proofs.sh` first requires a successful extraction
check, then seeds a numeric result in `formatTime` and a `pending` error in the
fallback, separately. Each must fail through `check.sh` at `Contract.Eval`.
It also reverses string less-than in the value adapter, which must fail at
`VmExtract.ExecArith`. The test restores both sources on exit; run it without
another build in progress.
