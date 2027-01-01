# Diagnostic reference

Generated from `diag/tables/diagnostics.toml` and `diag/fixtures/`; do not edit. `exact explain <id>` prints the same entry, and answers Contract compiler and web build IDs too. The compiler's IDs, such as `type-unknown-name`, are in the [compiler diagnostic reference](../contract/reference/DIAGNOSTICS.md), and the static web build's `web.*` IDs in the [web build reference](../web/REFERENCE.md#refusals).

Choose a section by ID prefix.

- [Command line](#command-line): `cli.*`, `explain.*`, `governs.*`, `feedback.*`
- [Compiler](#compiler): `compile-*`, `analyze-*`, `lower-*`, `forma.*`
- [Checks and fixes](#checks-and-fixes): `check.*`, `fmt.*`, `fix.*`, `verify.*`
- [Sessions](#sessions): `session.*`
- [Studio boards](#studio-boards): `studio.*`
- [Development and delivery](#development-and-delivery): `dev.*`, `build.*`, `sign.*`, `push.*`

## Command line

<a id="cli.missing-verb"></a>
### `cli.missing-verb`

No verb was given. usage, error; emitted by cli.

```text
Every command is `exact <verb> [host] [target]`. `exact help` lists the verbs.

Failing input:
  $ exact

Its record:
  error[cli.missing-verb] usage: No verb was given
    [cli.missing-verb] no verb was given
    at        command:1:6 (bytes 5..5)
    expected  `exact <verb> [host] [target]`
    actual    `exact`
    lost      Nothing ran.
    fix       List the verbs: exact help [machine-applicable]
    doc       diag/REFERENCE.md#cli.missing-verb

Repaired, by its machine-applicable fix:
  $ exact help
```

<a id="cli.unknown-verb"></a>
### `cli.unknown-verb`

The verb is not in the operation table. usage, error; emitted by cli.

```text
A verb is a row of the operation table; there are no others. `exact help`
lists them. When the word is close to a verb, the record suggests it.

Failing input:
  $ exact verison

Its record:
  error[cli.unknown-verb] usage: The verb is not in the operation table
    [cli.unknown-verb] `verison` is not a verb
    at        command:1:7 (bytes 6..13)
    expected  one of: help, version, ops, explain, fix, cache, governs, open, press, type, back, show, select, deselect, requests, answer, wait, provenance, lookup, inspect, set-token, set-style, undo, reopen, style, close, record, why, scroll, clock, studio declare, studio select, studio deselect, studio input, studio edit, studio tick, studio show, checkpoint, leases, handles, test, verify, update, dev, fmt, lsp, check, setup, release, swift, build, keys, keys renew, sign, push, symbolicate, migrate, feedback, module
    actual    `verison`
    lost      Nothing ran.
    fix       Did you mean `version`?: exact version [possibly wrong: read it first]
    fix       List the verbs: exact help [machine-applicable]
    doc       diag/REFERENCE.md#cli.unknown-verb

Repaired, by its machine-applicable fix:
  $ exact help
```

<a id="cli.host-unsupported"></a>
### `cli.host-unsupported`

The verb does not run on that host. usage, error; emitted by cli.

```text
Each row of the operation table names the hosts its verb runs on. A verb asked
for another host refuses by name, naming the host and the verb, rather than
doing nothing. A verb that names no hosts takes none: a host name in the
second place of its command is refused. `exact help <verb>` lists its hosts.

Failing input:
  $ exact version ios

Its record:
  error[cli.host-unsupported] usage: The verb does not run on that host
    [cli.host-unsupported] `version` takes no host, and `ios` is one
    at        command:1:15 (bytes 14..17)
    expected  no host
    actual    `ios`
    lost      Nothing ran.
    host      ios: `version` takes no host
    fix       Run it without the host: exact version [machine-applicable]
    doc       diag/REFERENCE.md#cli.host-unsupported

Repaired, by its machine-applicable fix:
  $ exact version
```

<a id="cli.unexpected-argument"></a>
### `cli.unexpected-argument`

The command has more arguments than the verb takes. usage, error; emitted by cli.

```text
A verb takes at most a host and a target, as its row declares. Extra words
are refused rather than ignored.

Failing input:
  $ exact version now

Its record:
  error[cli.unexpected-argument] usage: The command has more arguments than the verb takes
    [cli.unexpected-argument] `version` takes no target, but was given `now`
    at        command:1:15 (bytes 14..17)
    expected  exact version
    actual    `now`
    lost      Nothing ran.
    fix       Run it without the extra words: exact version [machine-applicable]
    doc       diag/REFERENCE.md#cli.unexpected-argument

Repaired, by its machine-applicable fix:
  $ exact version
```

<a id="cli.missing-argument"></a>
### `cli.missing-argument`

The verb needs a host or target that was not given. usage, error; emitted by cli.

```text
A verb whose row requires a target, or names hosts, needs it on the command
line. `exact help <verb>` says what it takes.

Failing input:
  $ exact fix

Its record:
  error[cli.missing-argument] usage: The verb needs a host or target that was not given
    [cli.missing-argument] `fix` needs <records>
    at        command:1:10 (bytes 9..9)
    expected  exact fix <records> [--dry-run]
    actual    `exact fix`
    lost      Nothing ran.
    fix       See what `fix` takes: exact help fix [machine-applicable]
    doc       diag/REFERENCE.md#cli.missing-argument

Repaired, by its machine-applicable fix:
  $ exact help fix
```

<a id="cli.unknown-flag"></a>
### `cli.unknown-flag`

The flag is not one the verb takes. usage, error; emitted by cli.

```text
A verb takes the global flags (`--json`, `--strict`, `--help`) and the flags
its row declares. Any other flag is refused rather than ignored.

Failing input:
  $ exact ops --jsn

Its record:
  error[cli.unknown-flag] usage: The flag is not one the verb takes
    [cli.unknown-flag] `--jsn` is not a flag of `ops`
    at        command:1:11 (bytes 10..15)
    expected  one of: --json, --strict, --help
    actual    `--jsn`
    lost      Nothing ran.
    fix       Did you mean `--json`?: exact ops --json [possibly wrong: read it first]
    fix       See what `ops` takes: exact help ops [machine-applicable]
    doc       diag/REFERENCE.md#cli.unknown-flag

Repaired, by its machine-applicable fix:
  $ exact help ops
```

<a id="cli.internal"></a>
### `cli.internal`

exact failed inside itself. internal, error; emitted by cli.

```text
A panic in exact is reported as this record with exit code 4, so that a crash
reads as a crash and never as a verdict on your input. It is a defect in
exact: report it with the command and the output of `exact version --json`.

Failing input:
  --- panic
  index out of bounds: the len is 0 but the index is 0
  cli/src/parse.rs:10:5

Its record:
  error[cli.internal] internal: exact failed inside itself
    [cli.internal] exact panicked: index out of bounds: the len is 0 but the index is 0
    actual    a panic at cli/src/parse.rs:10:5
    lost      The command did not finish.
    fix       Report this defect with the command and this output: exact version --json [a step to complete]
    doc       diag/REFERENCE.md#cli.internal

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="cli.argument-encoding"></a>
### `cli.argument-encoding`

An argument is not UTF-8. usage, error; emitted by cli.

```text
Every word of a command is read as text. An argument that is not UTF-8, such
as a file name in another encoding, is refused by its position, with each byte
that is not UTF-8 shown as U+FFFD; nothing runs. On Windows, an argument with
an unpaired UTF-16 surrogate is refused the same way. Give it in UTF-8, for
instance through a symbolic link with a UTF-8 name.

Failing input:
  --- argv
  explain
  cli.�id

Its record:
  error[cli.argument-encoding] usage: An argument is not UTF-8
    [cli.argument-encoding] argument 2 is not UTF-8
    at        command:1:15 (bytes 14..23)
    expected  UTF-8 text
    actual    `cli.�id`, each byte that is not UTF-8 shown as U+FFFD
    lost      Nothing ran.
    fix       Give it in UTF-8, such as through a symbolic link with a UTF-8 name: exact help [a step to complete]
    doc       diag/REFERENCE.md#cli.argument-encoding

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="cli.output-failed"></a>
### `cli.output-failed`

The result could not be printed. environment, error; emitted by cli.

```text
A command's result is its envelope; one that cannot be printed whole is not a
pass. When writing to stdout or stderr fails for any reason but a reader that
has gone away (`exact help | head`), the record goes to stderr and the exit
code is the environment's. The command itself ran: what it changed, it changed.

Failing input:
  --- output-error
  stdout
  No space left on device (os error 28)

Its record:
  error[cli.output-failed] environment: The result could not be printed
    [cli.output-failed] exact could not print its result on stdout
    expected  stdout to accept the result
    actual    No space left on device (os error 28)
    lost      The result was not printed whole; the command itself ran.
    fix       Free the space, or send the output elsewhere, then run the command again: exact help [a step to complete]
    doc       diag/REFERENCE.md#cli.output-failed

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="cli.argument-malformed"></a>
### `cli.argument-malformed`

A named argument's value is not of its type. usage, error; emitted by cli.

```text
A row declares each named argument's type: a string, a path (a file that
exists, read from the current directory) or an integer. A value of another
type is refused before anything runs. `exact help <verb>` lists the types.
A target that is a missing file, a folder or not UTF-8 text is refused the
same way.

Failing input:
  $ exact wait list --shows Ideas --within soon

Its record:
  error[cli.argument-malformed] usage: A named argument's value is not of its type
    [cli.argument-malformed] `--within` takes an integer from 0 to 86400000, not `soon`
    at        command:1:31 (bytes 30..43)
    expected  an integer from 0 to 86400000
    actual    `--within soon`
    lost      Nothing ran.
    fix       See what `wait` takes: exact help wait [machine-applicable]
    doc       diag/REFERENCE.md#cli.argument-malformed

Repaired, by its machine-applicable fix:
  $ exact help wait
```

<a id="explain.unknown-id"></a>
### `explain.unknown-id`

No diagnostic has that id. usage, error; emitted by cli.

```text
`exact explain <id>` takes an id from the diagnostic table, and `exact explain`
lists them. When the word is close to an id, the record suggests it.
It also takes a compiler id a check finding shows in brackets, such as
`exact explain type-unknown-name` for `[type-unknown-name]`.

Failing input:
  $ exact explain cli.unknown-verbb

Its record:
  error[explain.unknown-id] usage: No diagnostic has that id
    [explain.unknown-id] no diagnostic has the id `cli.unknown-verbb`
    at        command:1:15 (bytes 14..31)
    expected  a diagnostic id
    actual    `cli.unknown-verbb`
    lost      Nothing ran.
    fix       Did you mean `cli.unknown-verb`?: exact explain cli.unknown-verb [possibly wrong: read it first]
    fix       List the ids: exact explain [machine-applicable]
    doc       diag/REFERENCE.md#explain.unknown-id

Repaired, by its machine-applicable fix:
  $ exact explain
```

<a id="governs.ungoverned"></a>
### `governs.ungoverned`

No LLP governs the path. finding, error; emitted by cli.

```text
Every path in the repository is governed by an LLP whose `**Governs:**` line
covers it or something in it (LLP 1172.025 B3). A path nothing covers meets
no stated property and no check when it changes. Add the path's top-level
directory, or the file at the root, to the `**Governs:**` line of the LLP
that decides it, in the form `llp/AGENTS.md` states; where none decides it,
the nearest honest one.

Failing input:
  $ exact governs tools
  --- llp/1177-exact3.rfc.md
  # LLP 1177: exact3
  
  **Type:** RFC
  **Status:** Draft
  **Governs:** `src/`
  --- src/lib.rs
  //! The library (LLP 1177 §2).

Its record:
  error[governs.ungoverned] finding: No LLP governs the path
    [governs.ungoverned] no LLP governs `tools`
    expected  a document whose `**Governs:**` line covers `tools`
    actual    no `**Governs:**` line covers it or anything in it
    lost      A change here meets no stated property and no check.
    fix       Add `tools` to the `**Governs:**` line of the LLP that decides it: exact explain governs.ungoverned [a step to complete]
    doc       diag/REFERENCE.md#governs.ungoverned

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="governs.unknown-llp"></a>
### `governs.unknown-llp`

A citation names an LLP with no document. finding, error; emitted by cli.

```text
Every number cited as `LLP <number>`, in code, comments, `@ref` annotations
or another LLP, has a document in `llp/`, in full or as a stub, so every
citation resolves (LLP 1177 §6). Add a stub for the number (its title, a
sentence on what it names, and the status "Stub; public text pending") with
its row in the map, `llp/0000-exact3.explainer.md`; or correct the citation.

Failing input:
  $ exact governs src
  --- llp/1177-exact3.rfc.md
  # LLP 1177: exact3
  
  **Type:** RFC
  **Status:** Draft
  **Governs:** `src/`
  --- src/layout.rs
  //! Lays out the tree as the kernel does (LLP 1001 §2).
  --- src/lib.rs
  //! The library (LLP 1177 §2).

Its record:
  error[governs.unknown-llp] finding: A citation names an LLP with no document
    [governs.unknown-llp] LLP 1001 is cited once, but the record has no document 1001
    at        src/layout.rs:1:47 (bytes 46..50)
    expected  a document `llp/1001-<slug>.<type>.md`, in full or as a stub
    actual    no document with that number
    fix       Add a stub for LLP 1001 with its row in the map, or correct the citation: exact explain governs.unknown-llp [a step to complete]
    doc       diag/REFERENCE.md#governs.unknown-llp

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="governs.malformed"></a>
### `governs.malformed`

A file governs reads does not hold to its form. finding, error; emitted by cli.

```text
`exact governs` reads every LLP's header, the copy records in `copied/*.toml`
and the ownership map `owners.toml`. A header line, property row or file that
does not hold to its form is reported at its line, and what it declares is
not read. `llp/AGENTS.md` states the header's form: the labels, the
`**Governs:**` patterns, supersession in both documents, and the Properties
table with its ids, checks and statuses.

Failing input:
  $ exact governs src
  --- llp/1005-the-plan.spec.md
  # LLP 1005: The plan
  
  **Type:** Spec
  **Status:** Draft
  **Governs:** src
  --- llp/1177-exact3.rfc.md
  # LLP 1177: exact3
  
  **Type:** RFC
  **Status:** Draft
  **Governs:** `src/`
  --- src/lib.rs
  //! The library (LLP 1177 §2).

Its record:
  error[governs.malformed] finding: A file governs reads does not hold to its form
    [governs.malformed] `src` is not one backticked item
    at        llp/1005-the-plan.spec.md:5:1 (bytes 55..71)
    lost      What this header declares is not read.
    fix       Write the header in the form llp/AGENTS.md states: exact explain governs.malformed [a step to complete]
    doc       diag/REFERENCE.md#governs.malformed

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="governs.no-record"></a>
### `governs.no-record`

No design record answers here. environment, error; emitted by cli.

```text
`exact governs` reads the record of the nearest directory, at or above the
current one, that has an entry named `llp`, and answers for paths inside that
directory. With no such directory, with an `llp/` that holds no document
`NNNN-slug.type.md`, or for a path outside the repository, nothing runs. Run
it inside the repository, on a path in it.

Failing input:
  $ exact governs src
  --- llp/README
  The design record.

Its record:
  error[governs.no-record] environment: No design record answers here
    [governs.no-record] `llp/` holds no design documents
    expected  a directory at or above the current one whose `llp/` holds the design record
    actual    no file `llp/NNNN-slug.type.md`
    lost      Nothing ran.
    fix       Run it inside the repository, on a path in it: exact explain governs.no-record [a step to complete]
    doc       diag/REFERENCE.md#governs.no-record

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="feedback.audit-incomplete"></a>
### `feedback.audit-incomplete`

Feedback session has unexplained blocking receipts. finding, error; emitted by cli.

```text
`exact feedback audit` found one or more blocking CLI receipts or an unexamined
local code diff without a linked note or explicit acknowledgement. Record a note
with `exact feedback note --for <id> --kind workaround --summary "..."` or clear
with `exact feedback ack --receipt <id> --reason "..."`.

Failing input:
  --- .exact3/feedback/active-session
  fix-1
  --- .exact3/feedback/sessions/fix-1/meta.json
  {"sessionId":"fix-1","startedAt":"2026-12-10T00:00:00Z","startedEpoch":0,"lastActivityEpoch":0,"sealed":false}
  --- .exact3/feedback/sessions/fix-1/telemetry.jsonl
  {"id":"r-001","ts":"2026-12-10T00:00:01Z","epoch":1,"source":"cli","component":"exact3","verb":"check","target":null,"exit":1,"ms":42,"errorCodes":["CHECK_FINDING"]}
  $ exact feedback audit

Its record:
  error[feedback.audit-incomplete] finding: Feedback session has unexplained blocking receipts
    [feedback.audit-incomplete] 1 blocking feedback receipt(s) still unexplained
    fix       Record a workaround note or acknowledge each receipt: exact feedback audit [a step to complete]
    doc       diag/REFERENCE.md#feedback.audit-incomplete

It has no machine-applicable fix: its fixes are steps to complete.
```

## Compiler

<a id="compile-budget"></a>
### `compile-budget`

Compilation exceeded a budget. finding, error; emitted by cli.

```text
The compiler stopped before writing a plan. Check the components with the most
calls and reduce repeated content. Raise `--max-sites` for a larger expansion
or `--max-memory` if the machine has room. Memory is sampled, so keep an
external limit for the process.

With `unit=expressions`, a value that components pass on holds more than
4,194,304 expressions. This limit is fixed. The places under the message list
the chain in the order in which its values are built, each with the component
that receives it and the number of expressions it holds:

  app.contract:13:10: `r1` of `Stage1` holds 23 expressions
  app.contract:23:10: `r2` of `Stage2` holds 59 expressions
  app.contract:33:10: `r3` of `Stage3` holds 131 expressions

Here each value holds two copies of the one before it, because two fields read
it under a condition of their own, as in
`R(a=(on ? r.a : ""), b=(on ? r.b : ""))`. Put the condition around the whole
record, `on ? r : R(a="", b="")`, and the compiler evaluates `r` once. A
value that reads the clock is copied too: provide the reading under a name of
its own. A refusal for sites or memory lists the chain if its last value holds
4,096 expressions or more.

Failing input:
  --- app.contract
  component App:
    view:
      column:
        Line()
  component Line:
    view:
      text "Hello"
  --- app.json
  {"app":{"id":"dev.example.limit","name":"Limit"},"compiler":{"maxSites":1}}
  $ exact dev web --once
  $ exact build web --plan
  $ exact check

Its record:
  error[compile-budget] finding: Compilation exceeded a budget
    [compile-budget] Compilation stopped at phase=expand pass=0 with expansion sites observed=2 limit=1 unit=sites. Component sites Line=1. Reduce repeated content or raise --max-sites (compiler.maxSites in app.json).
    at        app.contract:7:5 (bytes 76..80)
    fix       Explain the compiler budget: exact explain compile-budget [a step to complete]
    doc       diag/REFERENCE.md#compile-budget

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="analyze-read-after-assign"></a>
### `analyze-read-after-assign`

An action reads a state after it assigns that state. finding, error; emitted by analyze.

```text
An action reads the state before it. A read after an effective assignment to
that name is refused, directly or through transitive derives and called
actions in statement order. A conditional write counts on every path it can
reach. An unchanged copied field, an identity assignment and arms proved
exclusive by an unchanged discriminator are exempt.
Bind the intended value before assigning and read the binding: for the new
value, ``let next = count + 1; count = next; label = `n=${next}` ``; for the old
value, ``let was = count; count = count + 1; label = `n=${was}` ``.
When a called action reads the state, pass the binding to it as an argument.
Intent is ambiguous, so no edit is machine-applicable. Related locations name
the write and each call; the message names the derive dependency path.
Snapshot execution, the Lean semantics and proofs retain their meaning.

Failing input:
  --- app.contract
  component App:
    state count = 0
    state label = ""
    action go:
      count = count + 1
      label = `n=${count}`
    view:
      text label

Its record:
  error[analyze-read-after-assign] finding: An action reads a state after it assigns that state
    [analyze-read-after-assign] `count` is read here after action `go` assigns it at line 5. Every read sees the value from before the action. For the new value, write `let next = …` and `count = next` in `go`, and read `next` here. For the old value, move line 5 below the lines that read `count`, or write `let was = count` at the start of `go` and read `was` here.
    at        app.contract:6:18 (bytes 102..107)
    expected  An explicit binding for the intended old or new value.
    actual    The action reads count after assigning it.
    lost      No plan is emitted.
    related   app.contract:5:5: `count` is assigned here
    fix       For the new value, bind let next = count + 1 before assigning and read next.: exact explain analyze-read-after-assign [a step to complete]
    fix       For the old value, bind let was = count before assigning and read was.: exact explain analyze-read-after-assign [a step to complete]
    doc       diag/REFERENCE.md#analyze-read-after-assign

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="lower-control-unnamed"></a>
### `lower-control-unnamed`

A control has no accessible name. finding, error; emitted by lower.

```text
A control (a button, link, text field, checkbox or switch, radio button,
slider, date or time picker, file picker, picker and its rows, or any element
with a written widget role) has a name, or the program does not compile.
Exact looks for a nonempty `aria-labelledby` first, then `aria-label`.
To name an `input`, `textarea` or `select` by its visible title, wrap the
nonempty `text` title and that one control in a `label`. A button, link,
option or role named from its content can use the text inside it or an
image with nonempty `alt`.

In the example below, change `column` to `label` to name the field "Email".
A `placeholder` cannot name a control. If a name depends on state,
`exact verify` checks it at run time. A control hidden by `aria-hidden`
needs no name. The name says what the control does or sets, so no edit
is machine-applicable.

Failing input:
  --- app.contract
  component App:
    state email = ""
    view:
      column:
        text "Email"
        input value=email

Its record:
  error[lower-control-unnamed] finding: A control has no accessible name
    [lower-control-unnamed] this text field has no name: nothing labels it, so VoiceOver reads just "text field" and a person on a screen reader cannot tell what it sets. Give it `aria-label="…"` saying what it sets (`aria-label="Email"`), or `aria-labelledby` with the `id` of the `text` that labels it
    at        app.contract:6:7 (bytes 79..84)
    fix       Explain `lower-control-unnamed`: exact explain lower-control-unnamed [a step to complete]
    doc       diag/REFERENCE.md#lower-control-unnamed

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="lower-control-image-unnamed"></a>
### `lower-control-image-unnamed`

A control shows only an image with no name. finding, error; emitted by lower.

```text
A control whose only content is an image with no `alt` (a symbol, an `svg`
with no text) is drawn and has no name: the web reads it by its role alone
and VoiceOver by the symbol's own name, not by what it does. Write
`aria-label` on the control, beside its image, saying what it does.

Failing input:
  --- app.contract
  component App:
    state count = 0
    action add:
      count = count + 1
    view:
      row:
        text `${count}`
        button press=add:
          image "symbol:add"

Its record:
  error[lower-control-image-unnamed] finding: A control shows only an image with no name
    [lower-control-image-unnamed] this button shows only an image with no name: the web reads it as just "button", and VoiceOver by the symbol's own name, not what it does. Name it: `aria-label="Add"` on it, beside its `image`
    at        app.contract:8:7 (bytes 110..116)
    expected  A non-empty `aria-label` on the control, or `alt` on its image.
    actual    The control shows an image with no `alt` and has no other name.
    lost      No plan is emitted.
    fix       Name it by what it does: aria-label="…" on the control, beside its image.: exact explain lower-control-image-unnamed [a step to complete]
    doc       diag/REFERENCE.md#lower-control-image-unnamed

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="lower-press-not-control"></a>
### `lower-press-not-control`

`press` on an element that is no control. finding, error; emitted by lower.

```text
Use a named `button`, `link` or form control. On another element, give it a
widget role that describes its action, such as `role="button"`, `"option"`,
`"treeitem"` or `"row"`. Each literal arm of a computed role must name a
widget or clear the role with `""` or `"none"`, and at least one arm must
be able to name a widget.
A mark with a literal `aria-hidden=true` can take `press` as a shortcut
for an action available to keyboard and screen reader users.
Move a press on an SVG shape or hidden input to a named button around it.
On the web, Enter presses the focused widget. Space also presses it
unless its role is `link`. Give a composite group one Tab stop.

Failing input:
  --- app.contract
  component App:
    state count = 0
    action add:
      count = count + 1
    view:
      column press=add:
        text "Add one"
        text `${count}`

Its record:
  error[lower-press-not-control] finding: `press` on an element that is no control
    [lower-press-not-control] `press` on a `column`, which is no control: a screen reader is not told it can be pressed. Make it a `button` holding this content, with text inside it or an `aria-label` for its name
    at        app.contract:6:5 (bytes 78..84)
    expected  `press` on a control: a `button`, or an element with a widget role such as `role="button"`.
    actual    The element writes `press` and is no control.
    lost      No plan is emitted.
    fix       Make it a button holding the same content.: exact explain lower-press-not-control [a step to complete]
    doc       diag/REFERENCE.md#lower-press-not-control

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="lower-field-invisible"></a>
### `lower-field-invisible`

A text field shows nothing on iOS. finding, warning; emitted by lower.

```text
UIKit draws no border, background or label for a plain text field, so one that
starts empty with no `placeholder` leaves a blank space on the screen. The
other hosts draw a box for it. A check for iOS warns when the field has no
background, border or shadow of its own and nothing around it shows one. A
grouped list, a card or a bar counts. A page background does not. Add a
`placeholder` or draw the field's box.

Failing input:
  --- app.contract
  component App:
    state name = ""
    action typeName(value: string):
      name = value
    view:
      column gap=12 padding=16:
        text "Sign in" role="heading" aria-level=1
        input value=name input=typeName aria-label="Name"
  $ exact check ios --strict app.contract

Its record:
  warning[lower-field-invisible] finding: A text field shows nothing on iOS
    [lower-field-invisible] on iOS, nothing shows where the `input` "Name" is until it has focus or text: UIKit draws no border, background or label for a plain text field. Add `placeholder="Name"`, or draw its box with a background, border or shadow
    at        app.contract:8:7 (bytes 177..182)
    fix       Explain `lower-field-invisible`: exact explain lower-field-invisible [a step to complete]
    doc       diag/REFERENCE.md#lower-field-invisible

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="lower-termination-bound"></a>
### `lower-termination-bound`

An evaluation may exceed the list-step limit. finding, warning; emitted by lower.

```text
An action, derive or render evaluation with work that may exceed 65,536 list
steps gets a warning. Past that limit iOS, macOS, Android, Linux and Windows
refuse the update, and the page keeps what it showed. A published web page
usually only gets slow. A development page on the web stops at the same limit.
A check gives one warning for each input whose size has no established bound,
with the places it reaches and, where the plan shows it, about how many rows
it takes. Where every list has a maximum, one warning gives the worst place
and its list steps, then the other places. It names a derive that is charged
again for each item of a list, or again at each reading in one expression:
pass its value as an argument of a `fn`, so that it is charged once. Other
warnings name the analysis limit that prevented a bound. Apply the named caps
together when an evaluation combines several kinds of work. The plan is still
emitted.

Failing input:
  --- app.contract
  type Entry = {
    id: number,
  }
  
  source count() -> Entry[]:
    url "https://bounds.example/entries"
  
  component Bounds:
    resource size = count() as shape Entry[] else empty()
    state result = 0
    action compute:
      result = range(size.length).map(x => range(size.length).map(y => x + y).length).length
    view:
      column:
        text `${result}` testId="result"
        button press=compute testId="compute":
          text "Compute"

Its record:
  warning[lower-termination-bound] finding: An evaluation may exceed the list-step limit
    [lower-termination-bound] On iOS, macOS, Android, Linux and Windows an action can stop and undo its changes at about 180 rows of `size`; a published web page only gets slow. The reply to `size`: nothing limits the resulting rows or list steps at app.contract:11:3 action `compute`. Cap a range count with `range(min(count, 1))`. Cap each list before iterating, for example `items.slice(0, 100)`.
    at        app.contract:11:3 (bytes 194..200)
    expected  At most 65,536 list steps in one evaluation.
    actual    The number of steps depends on the length of the reply to size.
    lost      The compiler cannot establish a bound on this evaluation.
    fix       Apply the caps named for this evaluation: exact explain lower-termination-bound [a step to complete]
    doc       diag/REFERENCE.md#lower-termination-bound

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="forma.inherit-computed"></a>
### `forma.inherit-computed`

An inherited dial supplies no value to compute with. finding, error; emitted by forma.

```text
An inherited dial leaves presentation unsaid. An expression cannot compute with a platform-owned value: author the dial, or use it directly.

Failing input:
  --- app.forma
  forma inherited
  
  dials
    accent: color = inherit
  
  theme
    paint = color-mix(in srgb, accent, white)

Its record:
  error[forma.inherit-computed] finding: An inherited dial supplies no value to compute with
    [forma.inherit-computed] `accent` inherits the platform's value, which cannot be computed from: author the dial, or use it directly
    at        app.forma:7:11 (bytes 66..99)
    expected  An authored literal dial value or a direct token read.
    actual    An expression computes from an inherited dial.
    lost      No plan is emitted.
    fix       Author the dial, or use it directly: exact explain forma.inherit-computed [a step to complete]
    doc       diag/REFERENCE.md#forma.inherit-computed

It has no machine-applicable fix: its fixes are steps to complete.
```

## Checks and fixes

<a id="check.finding"></a>
### `check.finding`

Contract compiler check reported an error. finding, error; emitted by cli.

```text
`exact check` runs the full multi-file Contract compiler (`parse`, `types`,
`analyze`, `assert`, `lower`) and reports every error with its authored range
and structured fixes. Explain the compiler id in brackets, such as
`[type-unknown-name]`, with `exact explain type-unknown-name`.
Machine-applicable edits apply directly with
`exact check app.contract --json | exact fix -`.

Failing input:
  --- app.contract
  component App:
    state n = 0
    action tap:
      n = 1
    view:
      button("Go", onClick=tap)
  $ exact check app.contract
  $ exact build ios --release --plan
  $ exact release ios

Its record:
  error[check.finding] finding: Contract compiler check reported an error
    [lower-unknown-attr] `button` has no attribute `onClick`; `onClick` is `press` here: a handler is named for its event
    at        app.contract:6:18 (bytes 78..85)
    actual    [lower-unknown-attr]
    fix       Rename `onClick` to `press` [machine-applicable]
                edit app.contract at sha256:6bc2b327d25e9aeed465fd4313255ba0518c1435690bef994cb963d19d4446aa
                  78..85 -> "press"
    doc       diag/REFERENCE.md#check.finding

Repaired, by its machine-applicable fix:
  --- app.contract
  component App:
    state n = 0
    action tap:
      n = 1
    view:
      button("Go", press=tap)
  $ exact check app.contract
  $ exact build ios --release --plan
  $ exact release ios
```

<a id="check.warning"></a>
### `check.warning`

Contract compiler check reported a warning. finding, warning; emitted by cli.

```text
`exact check` reported a non-fatal compiler warning that does not block a Plan
unless `--strict` is set. The message preserves the compiler's
warning id and authored range. Explain the warning id in brackets, such as
`[lower-level-without-heading]`, with `exact explain lower-level-without-heading`.

Failing input:
  --- app.contract
  component App:
    view:
      text("Title", aria-level=2)
  $ exact check --strict app.contract
  $ exact build ios --release --plan --strict

Its record:
  warning[check.warning] finding: Contract compiler check reported a warning
    [lower-level-without-heading] `aria-level` on a `text` with no `role="heading"` does not make a heading: a screen reader is not told it is one on any platform, it gets no heading style, and the iOS navigation bar does not take it for the screen's title. Write the role beside it: `text "Results" role="heading" aria-level=2`
    at        app.contract:3:19 (bytes 41..51)
    actual    [lower-level-without-heading]
    fix       Mark this element as a heading [possibly wrong: read it first]
                edit app.contract at sha256:d6bcf1df962b37bdea2f060a2837dc943077b1f6a7dcc512d71c29ae3eff318b
                  41..41 -> "role=\"heading\", "
    doc       diag/REFERENCE.md#check.warning

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="fmt.unformatted"></a>
### `fmt.unformatted`

Contract source file is not formatted. finding, error; emitted by cli.

```text
`exact fmt --check` found that the source differs from the formatter's output.
Run `exact fmt` or apply the machine-applicable edit fix with `exact fix -`.

Failing input:
  --- app.contract
  component App:
      view:
          text("hi")
  $ exact fmt --check app.contract

Its record:
  error[fmt.unformatted] finding: Contract source file is not formatted
    [fmt.unformatted] `app.contract` is not formatted; run `exact fmt app.contract`
    at        app.contract:1:1 (bytes 0..44)
    fix       Format `app.contract` [machine-applicable]
                edit app.contract at sha256:338fa59a5ca76a7c670a6661951ee8fbfd0f037905050bcef72c8405bbdbb3ef
                  0..44 -> "component App:\n  view:\n    text(\"hi\")\n"
    doc       diag/REFERENCE.md#fmt.unformatted

Repaired, by its machine-applicable fix:
  --- app.contract
  component App:
    view:
      text("hi")
  $ exact fmt --check app.contract
```

<a id="fix.io-failed"></a>
### `fix.io-failed`

A file is not replaceable whole, or replacing it failed. finding, error; emitted by cli.

```text
`exact fix` lists every edit of every record, consequences included, as one
item with one outcome: applied, would-apply, skipped or failed, with a reason
that names a diagnostic id. An edit that is not machine-applicable is skipped.
Each file is decided on its own, all its edits or none: one that is not a
regular file (a directory, FIFO, socket, device, or nothing) is skipped
without being opened, as is one with a second hard link (Unix only: on
Windows the standard library does not give the count, and there is no
check); one whose content is not the revision its edits name is skipped as
stale; one whose edits do not fit or overlap is skipped. Otherwise the new
content is written into a copy of the file, which keeps its mode (and on
macOS its ACLs and extended attributes; the owner only when the process may
set it), checked, and renamed over it: interrupted, the file is wholly old or
wholly new. An I/O error fails the file and leaves it as it was. A dry run
rehearses every step but the rename. The verdict is findings when any item is
skipped or failed, or when an error record is left that no applied edit
repairs.

Failing input:
  $ exact fix records.json
  --- records.json
  [
    {
      "id": "example.rename",
      "class": "finding",
      "severity": "error",
      "message": "`colour` should be green",
      "range": { "file": "notes.txt", "start": 9, "end": 13, "line": 1, "column": 10 },
      "lost": null,
      "expected": "green",
      "actual": "blue",
      "related": [],
      "host_fact": null,
      "fixes": [
        {
          "title": "Make it green",
          "applicability": "machine-applicable",
          "action": {
            "kind": "edit",
            "files": [
              {
                "file": "notes.txt",
                "revision": "sha256:68ecc8d2e9e01116d614b906ab97e88ef3c817e6ca4c936a1b233a1b95994251",
                "replacements": [{ "start": 9, "end": 13, "text": "green" }]
              }
            ]
          }
        }
      ],
      "doc": "diag/REFERENCE.md#example.rename",
      "consequences": []
    }
  ]

Its record:
  error[fix.io-failed] finding: A file is not replaceable whole, or replacing it failed
    [fix.io-failed] cannot replace `notes.txt`
    expected  a regular file with one link, in a directory the process may write
    actual    there is no file at this path
    lost      `notes.txt` was not changed.
    fix       Make the file replaceable, or apply the edit by hand: exact help fix [a step to complete]
    doc       diag/REFERENCE.md#fix.io-failed

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="fix.records-malformed"></a>
### `fix.records-malformed`

The records file cannot be read as records. usage, error; emitted by cli.

```text
`exact fix` reads a result envelope (the output of any `exact <verb> --json`)
or a JSON array of diagnostic records. A file it cannot read, or that is not
records, refuses the run, and nothing is written; the record points at where
the file stops being records.

Failing input:
  $ exact fix records.json
  --- records.json
  [
    {"id": "example.rename", "class": "finding"

Its record:
  error[fix.records-malformed] usage: The records file cannot be read as records
    [fix.records-malformed] `records.json` is not JSON: EOF while parsing an object
    at        records.json:3:1 (bytes 48..48)
    expected  a result envelope from `exact <verb> --json`, or a JSON array of diagnostic records
    lost      No file was changed.
    fix       See what `fix` reads: exact help fix [a step to complete]
    doc       diag/REFERENCE.md#fix.records-malformed

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="fix.stale-revision"></a>
### `fix.stale-revision`

A file changed after its fix was computed. finding, error; emitted by cli.

```text
Every edit names the revision (the SHA-256) of the file it was computed
against, and applies only to that content. A file whose content is another
revision, when `exact fix` reads it or just before it replaces it, is left as
it is and skipped, with all its edits; other files are decided on their own.
Run again the command that produced the records; when they came in an
envelope, the record suggests it.

Failing input:
  $ exact fix records.json
  --- notes.txt
  colour = blue
  --- records.json
  [
    {
      "id": "example.rename",
      "class": "finding",
      "severity": "error",
      "message": "`colour` should be green",
      "range": { "file": "notes.txt", "start": 9, "end": 12, "line": 1, "column": 10 },
      "lost": null,
      "expected": "green",
      "actual": "red",
      "related": [],
      "host_fact": null,
      "fixes": [
        {
          "title": "Make it green",
          "applicability": "machine-applicable",
          "action": {
            "kind": "edit",
            "files": [
              {
                "file": "notes.txt",
                "revision": "sha256:a1ae346f2f93cb0ef7e2634d7b6e15c7733b8d5afd7c82223159e18be8b709bf",
                "replacements": [{ "start": 9, "end": 12, "text": "green" }]
              }
            ]
          }
        }
      ],
      "doc": "diag/REFERENCE.md#example.rename",
      "consequences": []
    }
  ]

Its record:
  error[fix.stale-revision] finding: A file changed after its fix was computed
    [fix.stale-revision] `notes.txt` changed after its fix was computed
    expected  sha256:a1ae346f2f93cb0ef7e2634d7b6e15c7733b8d5afd7c82223159e18be8b709bf
    actual    sha256:68ecc8d2e9e01116d614b906ab97e88ef3c817e6ca4c936a1b233a1b95994251
    lost      `notes.txt` was not changed.
    fix       Produce the records again, with the command that made them: exact help fix [a step to complete]
    doc       diag/REFERENCE.md#fix.stale-revision

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="fix.edit-invalid"></a>
### `fix.edit-invalid`

An edit does not fit its file. finding, error; emitted by cli.

```text
A replacement must lie inside its file, on character boundaries, and must not
overlap another replacement to the same file. A file with an edit that does
not fit is left as it is and skipped, with all its edits; other files are
decided on their own.

Failing input:
  $ exact fix records.json
  --- notes.txt
  colour = blue
  --- records.json
  [
    {
      "id": "example.rename",
      "class": "finding",
      "severity": "error",
      "message": "`colour` should be green",
      "range": { "file": "notes.txt", "start": 9, "end": 13, "line": 1, "column": 10 },
      "lost": null,
      "expected": "green",
      "actual": "blue",
      "related": [],
      "host_fact": null,
      "fixes": [
        {
          "title": "Make it green",
          "applicability": "machine-applicable",
          "action": {
            "kind": "edit",
            "files": [
              {
                "file": "notes.txt",
                "revision": "sha256:68ecc8d2e9e01116d614b906ab97e88ef3c817e6ca4c936a1b233a1b95994251",
                "replacements": [{ "start": 9, "end": 40, "text": "green" }]
              }
            ]
          }
        }
      ],
      "doc": "diag/REFERENCE.md#example.rename",
      "consequences": []
    }
  ]

Its record:
  error[fix.edit-invalid] finding: An edit does not fit its file
    [fix.edit-invalid] the edits to `notes.txt` do not fit it
    expected  replacements inside the file, on character boundaries, that do not overlap
    actual    9..40 is outside 0..14 or splits a character
    lost      `notes.txt` was not changed.
    fix       Correct the records, or produce them again: exact help fix [a step to complete]
    doc       diag/REFERENCE.md#fix.edit-invalid

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="fix.not-machine-applicable"></a>
### `fix.not-machine-applicable`

An edit needs a reader. finding, error; emitted by cli.

```text
`exact fix` applies only machine-applicable edits. An edit that is possibly
wrong, or a step to complete, is skipped, and comes back as this record's fix
to read and apply by hand.

Failing input:
  $ exact fix records.json
  --- notes.txt
  colour = blue
  --- records.json
  [
    {
      "id": "example.rename",
      "class": "finding",
      "severity": "error",
      "message": "`colour` should be green",
      "range": { "file": "notes.txt", "start": 9, "end": 13, "line": 1, "column": 10 },
      "lost": null,
      "expected": "green",
      "actual": "blue",
      "related": [],
      "host_fact": null,
      "fixes": [
        {
          "title": "Perhaps make it green",
          "applicability": "possibly-wrong",
          "action": {
            "kind": "edit",
            "files": [
              {
                "file": "notes.txt",
                "revision": "sha256:68ecc8d2e9e01116d614b906ab97e88ef3c817e6ca4c936a1b233a1b95994251",
                "replacements": [{ "start": 9, "end": 13, "text": "green" }]
              }
            ]
          }
        }
      ],
      "doc": "diag/REFERENCE.md#example.rename",
      "consequences": []
    }
  ]

Its record:
  error[fix.not-machine-applicable] finding: An edit needs a reader
    [fix.not-machine-applicable] 1 edit to `notes.txt` needs a reader
    expected  a machine-applicable edit
    actual    possibly wrong: read it first
    lost      It was not applied.
    fix       Perhaps make it green [possibly wrong: read it first]
                edit notes.txt at sha256:68ecc8d2e9e01116d614b906ab97e88ef3c817e6ca4c936a1b233a1b95994251
                  9..13 -> "green"
    doc       diag/REFERENCE.md#fix.not-machine-applicable

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="fix.unrepaired"></a>
### `fix.unrepaired`

An error record has no edit to apply. finding, error; emitted by cli.

```text
`exact fix` repairs a record only by applying its edits. An error record with
none remains, and is reported with the record's own fixes; its commands are
next commands, which `fix` does not run.

Failing input:
  $ exact fix records.json
  --- records.json
  [
    {
      "id": "example.no-help",
      "class": "finding",
      "severity": "error",
      "message": "the help was not read",
      "range": null,
      "lost": null,
      "expected": null,
      "actual": null,
      "related": [],
      "host_fact": null,
      "fixes": [
        {
          "title": "Read the help",
          "applicability": "machine-applicable",
          "action": { "kind": "command", "argv": ["exact", "help"] }
        },
        {
          "title": "Check the version",
          "applicability": "machine-applicable",
          "action": { "kind": "command", "argv": ["exact", "version"] }
        }
      ],
      "doc": "diag/REFERENCE.md#example.no-help",
      "consequences": []
    }
  ]

Its record:
  error[fix.unrepaired] finding: An error record has no edit to apply
    [fix.unrepaired] `example.no-help` has no edit to apply, and remains
    expected  a machine-applicable edit
    actual    the help was not read
    lost      The problem it reports remains.
    fix       Read the help: exact help [machine-applicable]
    fix       Check the version: exact version [machine-applicable]
    doc       diag/REFERENCE.md#fix.unrepaired

Repaired, by its machine-applicable fix:
  $ exact help
  $ exact version
  --- records.json
  [
    {
      "id": "example.no-help",
      "class": "finding",
      "severity": "error",
      "message": "the help was not read",
      "range": null,
      "lost": null,
      "expected": null,
      "actual": null,
      "related": [],
      "host_fact": null,
      "fixes": [
        {
          "title": "Read the help",
          "applicability": "machine-applicable",
          "action": { "kind": "command", "argv": ["exact", "help"] }
        },
        {
          "title": "Check the version",
          "applicability": "machine-applicable",
          "action": { "kind": "command", "argv": ["exact", "version"] }
        }
      ],
      "doc": "diag/REFERENCE.md#example.no-help",
      "consequences": []
    }
  ]
```

<a id="verify.false"></a>
### `verify.false`

A fact the app does not hold. finding, error; emitted by verify.

```text
`exact verify` walks the app hostless and checks the facts every app gets
without writing them. A fact is false only with a
counterexample a fresh session replayed to the state the walk reached: its
inputs from launch, and the checkpoint they reach. Replay them in a session
that has no other journal, and change the app so the fact holds there.

For `exact test`, each finding names the test and the failed check. The
first finding shows the test's recorded inputs and final checkpoint if
any input ran. The test can continue after a failed check. Rerun it with
the same fixtures and compare the app's state at that step.

Failing input:
  --- app.contract
  // A control whose name empties at run time: pressing it clears its own label.
  routes nav:
    home "/"
  
  component Unnamed:
    state label = "Clear"
    action clear:
      label = ""
    view:
      column:
        button press=clear testId="clear":
          text label
  $ exact verify

Its record:
  error[verify.false] finding: A fact the app does not hold
    [verify.false] controls does not hold: node 2 (button) at / has the name ""
    actual    open /; press clear -> checkpoint 2.4af5ed32ee4634b9
    lost      The app is not verified, hostless.
    fix       Read the rule for verify.false: exact explain verify.false [a step to complete]
    doc       diag/REFERENCE.md#verify.false

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="verify.incomplete"></a>
### `verify.incomplete`

Verification coverage is incomplete. finding, error; emitted by verify.

```text
`exact verify` exits nonzero for unknown claims. Raise the walk depth or bound
a list as the claim suggests, then rerun it. A claim marked `not proven` is a
limit of the analysis and does not count toward incomplete coverage.
Plain `exact test` leaves `on ios` cases unknown. Run `exact test ios` on a Mac
with Xcode. To read a label by hand, run `exact open ios /`, `exact show ios <id>`
and `exact close ios`.

Failing input:
  --- app.contract
  // Unbounded list iteration keeps the termination claim open (`unknown`).
  routes nav:
    home "/"
  
  component OpenObligation:
    state items = [1, 2]
    state ticks = 0
    action tick:
      ticks = ticks + 1
    task poll when items.map(n => n).length > 0:
      every(1000, tick)
    view:
      text ticks.toString()
  $ exact verify --depth 0

Its record:
  error[verify.incomplete] finding: Verification coverage is incomplete
    [verify.incomplete] verification coverage is incomplete (1 unknown)
    actual    termination: main entry `app`: On iOS, macOS, Android, Linux and Windows the page can stop updating at about 65,000 rows of `items`; a published web page only gets slow. Carried state `items`: nothing limits the resulting rows or list steps at app.contract:10:3 timer `poll`. Cap each list before iterating, for example `items.slice(0, 100)`. Or declare a bounded list type on the state slot, for example `state items: Item[256] = ...`.
    lost      The app is not verified until all open obligations are decided.
    fix       Read the rule for verify.incomplete: exact explain verify.incomplete [a step to complete]
    doc       diag/REFERENCE.md#verify.incomplete

It has no machine-applicable fix: its fixes are steps to complete.
```

## Sessions

<a id="session.no-app"></a>
### `session.no-app`

No app the session can run. usage, error; emitted by session.

```text
A session runs the app whose app.contract is in the current directory. With
none there, or one that does not compile, no session starts and no verb
reaches one.

Failing input:
  $ exact show list

Its record:
  error[session.no-app] usage: No app the session can run
    [session.no-app] no app.contract in the current directory
    expected  an app directory
    lost      Nothing ran.
    fix       Read the rule for session.no-app: exact explain session.no-app [a step to complete]
    doc       diag/REFERENCE.md#session.no-app

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="session.not-running"></a>
### `session.not-running`

No session runs for this app. usage, error; emitted by session.

```text
Every session verb but `open` reaches the session that `exact open` started
for the app in the current directory. With none answering, nothing ran; open
a URL first.

Failing input:
  --- app.contract
  // A list over one declared source, for the session's diagnostic fixtures.
  
  routes nav:
    home "/"
  
  type Item = {
    id: number,
    name: string,
  }
  
  source items() -> Item[]:
    url "https://fixture.example/items"
  
  component Home:
    state greeting = "hi"
    resource list = items() as shape Item[] else empty()
    view:
      column testId="list":
        text greeting testId="greeting"
        for i in list key=i.id:
          text i.name testId=`item-${i.id}`
  $ exact show list

Its record:
  error[session.not-running] usage: No session runs for this app
    [session.not-running] no session runs for this app
    lost      Nothing ran.
    fix       Open the app's first URL: exact open / [possibly wrong: read it first]
    doc       diag/REFERENCE.md#session.not-running

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="session.no-target"></a>
### `session.no-target`

No node carries the test id. finding, error; emitted by session.

```text
A verb that acts on a node finds the first one carrying the test id in what
the app shows now. When none does, nothing ran.

Failing input:
  --- app.contract
  // A list over one declared source, for the session's diagnostic fixtures.
  
  routes nav:
    home "/"
  
  type Item = {
    id: number,
    name: string,
  }
  
  source items() -> Item[]:
    url "https://fixture.example/items"
  
  component Home:
    state greeting = "hi"
    resource list = items() as shape Item[] else empty()
    view:
      column testId="list":
        text greeting testId="greeting"
        for i in list key=i.id:
          text i.name testId=`item-${i.id}`
  $ exact open /
  $ exact press nowhere

Its record:
  error[session.no-target] finding: No node carries the test id
    [session.no-target] no node has test id `nowhere`
    lost      Nothing ran.
    fix       Read the rule for session.no-target: exact explain session.no-target [a step to complete]
    doc       diag/REFERENCE.md#session.no-target

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="session.no-selection"></a>
### `session.no-selection`

No selected node is mounted. finding, error; emitted by session.

```text
A typed style edit without a test id needs a held selection that is still
mounted. Use `exact select <host> <test id | node n | --point x,y>` and retry.

Failing input:
  --- app.contract
  component App:
    view:
      column padding=12 testId="pad":
        text "Pane"
  $ exact open /
  $ exact set-style --property padding --value 16

Its record:
  error[session.no-selection] finding: No selected node is mounted
    [session.no-selection] No node is selected. Run exact select <host> <test id | node n | --point x,y> and retry.
    lost      Nothing ran.
    fix       Select a mounted node: exact select '<host>' '<test id | node n | --point x,y>' [a step to complete]
    doc       diag/REFERENCE.md#session.no-selection

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="session.expectation"></a>
### `session.expectation`

The edit differs from the expectation. finding, error; emitted by session.

```text
For set-style, --expect matches the current authored literal. For undo, it
matches the id of the next edit to undo. Read the current value and source
range in the refusal and retry.

Failing input:
  --- app.contract
  component App:
    view:
      column padding=12 testId="pad":
        text "Pane"
  $ exact open /
  $ exact set-style pad --property padding --value 16 --expect 11

Its record:
  error[session.expectation] finding: The edit differs from the expectation
    [session.expectation] The present spelling is "12" at app.contract:42..44. Check the source and retry with its present spelling.
    at        app.contract:3:20 (bytes 42..44)
    lost      Nothing ran.
    fix       Read the rule for session.expectation: exact explain session.expectation [a step to complete]
    doc       diag/REFERENCE.md#session.expectation

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="session.nothing-to-undo"></a>
### `session.nothing-to-undo`

The host has no accepted source edit to undo. finding, error; emitted by session.

```text
Undo takes back the last accepted source edit still on this host's undo stack
in the current session.

Failing input:
  --- app.contract
  component App:
    view:
      column padding=12 testId="pad":
        text "Pane"
  $ exact open /
  $ exact undo web

Its record:
  error[session.nothing-to-undo] finding: The host has no accepted source edit to undo
    [session.nothing-to-undo] This session has no accepted source edit to undo on `web`.
    lost      Nothing ran.
    doc       diag/REFERENCE.md#session.nothing-to-undo

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="session.source-moved"></a>
### `session.source-moved`

The source file changed since the edit. finding, error; emitted by session.

```text
Undo checks that the edited file still has the bytes the edit left. Re-read
or revert the named file before retrying.

Failing input:
  --- app.contract
  component App:
    view:
      column padding=12 testId="pad":
        text "Pane"
  --- app.json
  {
    "name": "Spacing",
    "app": { "id": "dev.exact.spacing", "name": "Spacing" }
  }
  $ exact open web /
  $ exact set-style web pad --property padding --value 16
  $ cp moved.contract app.contract
  $ exact undo web
  --- moved.contract
  component App:
    view:
      column padding=12 testId="pad":
        text "Saved pane"

Its record:
  error[session.source-moved] finding: The source file changed since the edit
    [session.source-moved] app.contract changed after host-1; re-read or revert it before undoing.
    lost      Nothing ran.
    fix       Re-read the source or revert the intervening change: exact explain session.source-moved [a step to complete]
    doc       diag/REFERENCE.md#session.source-moved

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="session.refused"></a>
### `session.refused`

The app's engine refused the operation. finding, error; emitted by session.

```text
The engine answers each input, delivery and question with a verdict, and
refuses a URL no route matches. Anything but acceptance is reported with the
engine's verdict and its fix; a refused input commits nothing.

Plain `exact test` also reports this id when a test can run without a host
but `app.contract` or a file it imports does not compile. One finding gives
the compiler's code, message and source range, and the tests it blocks are
unknown, not failed. In an app with an origin collection, an error found
after type checking instead fails each of those tests with `verify.false`.
Run `exact check`, fix the error and run the tests again.

Failing input:
  --- app.contract
  // A list over one declared source, for the session's diagnostic fixtures.
  
  routes nav:
    home "/"
  
  type Item = {
    id: number,
    name: string,
  }
  
  source items() -> Item[]:
    url "https://fixture.example/items"
  
  component Home:
    state greeting = "hi"
    resource list = items() as shape Item[] else empty()
    view:
      column testId="list":
        text greeting testId="greeting"
        for i in list key=i.id:
          text i.name testId=`item-${i.id}`
  $ exact open /nowhere

Its record:
  error[session.refused] finding: The app's engine refused the operation
    [session.refused] the engine refused the URL: UnknownRoute: /nowhere
    actual    open a URL the app declares
    lost      Nothing ran.
    fix       Read the rule for session.refused: exact explain session.refused [a step to complete]
    doc       diag/REFERENCE.md#session.refused

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="session.stale-generation"></a>
### `session.stale-generation`

The restore abandoned this request's release. finding, error; emitted by session.

```text
A host or client holding a request capability across a restore can get this
finding when it delivers a reply for an abandoned release. A restore keeps
releases in its replayed prefix. `exact answer <ticket>` selects the current
capability when it runs. The CLI command alone cannot produce this refusal.

Discard the old reply and use `exact requests` to find current work. A reused
ticket may name a new request with its own reply. `exact why <ticket>` shows
the restore that abandoned the old release.

Failing input:
  --- app.contract
  type Item = {
    title: string,
  }
  source load() -> Item:
    url "https://fixture.example/item"
  component App:
    resource item = load() as shape Item else empty()
    view:
      text item.title testId="item"
  $ exact open /
  $ # After answer selects the capability, the fixture restores the checkpoint
  $ # before open, then opens / again to reissue ticket 1 before delivery.
  $ exact answer 1 --failed delayed

Its record:
  error[session.stale-generation] finding: The restore abandoned this request's release
    [session.stale-generation] answering 1: the session abandoned this release by restoring a checkpoint
    lost      Nothing ran.
    fix       Discard the old reply. Find a current request and answer it with its own reply.: exact requests [machine-applicable]
    doc       diag/REFERENCE.md#session.stale-generation

Repaired, by its machine-applicable fix:
  --- app.contract
  type Item = {
    title: string,
  }
  source load() -> Item:
    url "https://fixture.example/item"
  component App:
    resource item = load() as shape Item else empty()
    view:
      text item.title testId="item"
  $ exact requests
```

<a id="session.conflicting-arguments"></a>
### `session.conflicting-arguments`

The arguments do not make one request. usage, error; emitted by session.

```text
An answer is a response (`--body`, with `--status` if not 200) or a failure
(`--failed`), not both. A wait waits for one condition: a node that shows a
text (a test id and `--shows`), a request that settles (`--settled`), or a
long-work handle.

Failing input:
  --- app.contract
  // A list over one declared source, for the session's diagnostic fixtures.
  
  routes nav:
    home "/"
  
  type Item = {
    id: number,
    name: string,
  }
  
  source items() -> Item[]:
    url "https://fixture.example/items"
  
  component Home:
    state greeting = "hi"
    resource list = items() as shape Item[] else empty()
    view:
      column testId="list":
        text greeting testId="greeting"
        for i in list key=i.id:
          text i.name testId=`item-${i.id}`
  $ exact answer 1 --body items.json --failed offline
  --- items.json
  [{"id":1,"name":"Pears"}]

Its record:
  error[session.conflicting-arguments] usage: The arguments do not make one request
    [session.conflicting-arguments] give `--body` (with `--status` if not 200) or `--failed`
    lost      Nothing ran.
    fix       Read the rule for session.conflicting-arguments: exact explain session.conflicting-arguments [a step to complete]
    doc       diag/REFERENCE.md#session.conflicting-arguments

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="session.wait-missed"></a>
### `session.wait-missed`

The wait's condition did not hold within its bound. finding, error; emitted by session.

```text
The session checks a condition when the wait arrives and after each turn.
On a host opened with `exact open ios <url> --live`, it also polls while
the wait is pending. A reading that finishes after the bound is too late,
except that `--within 0` allows one reading however long it takes.
A missed wait reports the last value seen. A missed handle wait reports
the last stage and time spent in it. The work keeps running.

Failing input:
  --- app.contract
  // A list over one declared source, for the session's diagnostic fixtures.
  
  routes nav:
    home "/"
  
  type Item = {
    id: number,
    name: string,
  }
  
  source items() -> Item[]:
    url "https://fixture.example/items"
  
  component Home:
    state greeting = "hi"
    resource list = items() as shape Item[] else empty()
    view:
      column testId="list":
        text greeting testId="greeting"
        for i in list key=i.id:
          text i.name testId=`item-${i.id}`
  $ exact open /
  $ exact wait list --shows Apples --within 10

Its record:
  error[session.wait-missed] finding: The wait's condition did not hold within its bound
    [session.wait-missed] not within the bound; last seen: ["hi"]
    lost      Nothing ran.
    fix       Read the rule for session.wait-missed: exact explain session.wait-missed [a step to complete]
    doc       diag/REFERENCE.md#session.wait-missed

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="session.unknown-checkpoint"></a>
### `session.unknown-checkpoint`

The checkpoint is not on this session's journal. usage, error; emitted by session.

```text
A checkpoint id is `<turns>.<digest>`: the journal's first entries, and their
digest. Reopening a checkpoint truncates the journal there, so an id from a
later turn no longer names one, and neither does an id from another session.

Failing input:
  --- app.contract
  // A list over one declared source, for the session's diagnostic fixtures.
  
  routes nav:
    home "/"
  
  type Item = {
    id: number,
    name: string,
  }
  
  source items() -> Item[]:
    url "https://fixture.example/items"
  
  component Home:
    state greeting = "hi"
    resource list = items() as shape Item[] else empty()
    view:
      column testId="list":
        text greeting testId="greeting"
        for i in list key=i.id:
          text i.name testId=`item-${i.id}`
  $ exact open /
  $ exact reopen 7.0000000000000000

Its record:
  error[session.unknown-checkpoint] usage: The checkpoint is not on this session's journal
    [session.unknown-checkpoint] no checkpoint 7.0000000000000000 on this session's journal
    lost      Nothing ran.
    fix       Read the rule for session.unknown-checkpoint: exact explain session.unknown-checkpoint [a step to complete]
    doc       diag/REFERENCE.md#session.unknown-checkpoint

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="session.not-reproduced"></a>
### `session.not-reproduced`

Replaying the checkpoint gave other turn records. finding, error; emitted by session.

```text
A reopen builds the app again, replays the journal to the checkpoint and
compares each turn record with the one the journal's turn left. A difference
means the app or the engine changed since; the session keeps its engine and
names the first turn that differs.

Failing input:
  --- app-later.contract
  // A list over one declared source, for the session's diagnostic fixtures.
  
  routes nav:
    home "/"
  
  type Item = {
    id: number,
    name: string,
  }
  
  source items() -> Item[]:
    url "https://fixture.example/items"
  
  component Home:
    state greeting = "hello"
    resource list = items() as shape Item[] else empty()
    view:
      column testId="list":
        text greeting testId="greeting"
        for i in list key=i.id:
          text i.name testId=`item-${i.id}`
  --- app.contract
  // A list over one declared source, for the session's diagnostic fixtures.
  
  routes nav:
    home "/"
  
  type Item = {
    id: number,
    name: string,
  }
  
  source items() -> Item[]:
    url "https://fixture.example/items"
  
  component Home:
    state greeting = "hi"
    resource list = items() as shape Item[] else empty()
    view:
      column testId="list":
        text greeting testId="greeting"
        for i in list key=i.id:
          text i.name testId=`item-${i.id}`
  $ exact open /
  $ cp app-later.contract app.contract
  $ exact reopen 1.28d22cfba3fbec81

Its record:
  error[session.not-reproduced] finding: Replaying the checkpoint gave other turn records
    [session.not-reproduced] turn 0 replays as Some(Turn { index: 0, cause: Open("/"), reads: [], writes: [Write { slot: "nav", value: "[\"home\",[[\"home\",[[0,\"home\",\"/\",\"home\",[],\"\"]]]],1]", source: None }, Write { slot: "greeting", value: "\"hello\"", source: None }], verdict: Accepted, released: [1], cancelled: [], url: "/", arrival: None }), not Some(Turn { index: 0, cause: Open("/"), reads: [], writes: [Write { slot: "nav", value: "[\"home\",[[\"home\",[[0,\"home\",\"/\",\"home\",[],\"\"]]]],1]", source: None }, Write { slot: "greeting", value: "\"hi\"", source: None }], verdict: Accepted, released: [1], cancelled: [], url: "/", arrival: None }); the app or the engine changed since
    lost      Nothing ran.
    fix       Read the rule for session.not-reproduced: exact explain session.not-reproduced [a step to complete]
    doc       diag/REFERENCE.md#session.not-reproduced

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="session.why-unanswered"></a>
### `session.why-unanswered`

The record does not answer for the subject. finding, error; emitted by session.

```text
`why` answers from the session's record for two kinds of subject: a request,
by its ticket (`<n>`, or `<session>/<n>` naming the session that issued it),
and a state path. A ticket no turn of this session issued, a ticket another
session issued, and a name that is no state path are refused, naming what
`why` answers. Nodes and styles are not answered yet.

Failing input:
  --- app.contract
  // A list over one declared source, for the session's diagnostic fixtures.
  
  routes nav:
    home "/"
  
  type Item = {
    id: number,
    name: string,
  }
  
  source items() -> Item[]:
    url "https://fixture.example/items"
  
  component Home:
    state greeting = "hi"
    resource list = items() as shape Item[] else empty()
    view:
      column testId="list":
        text greeting testId="greeting"
        for i in list key=i.id:
          text i.name testId=`item-${i.id}`
  $ exact open /
  $ exact why nothing-declares-this

Its record:
  error[session.why-unanswered] finding: The record does not answer for the subject
    [session.why-unanswered] `nothing-declares-this` is no request, state path or test id of this session; `why` answers a request ticket (`<n>`, or `<session>/<n>`), a state path, or a node by test id or `node <n>`
    lost      Nothing ran.
    fix       Read the rule for session.why-unanswered: exact explain session.why-unanswered [a step to complete]
    doc       diag/REFERENCE.md#session.why-unanswered

It has no machine-applicable fix: its fixes are steps to complete.
```

## Studio boards

<a id="studio.unknown"></a>
### `studio.unknown`

Board unknown refusal. finding, error; emitted by studio.

```text
The Studio interface refuses this operation by name and states its fix. Read the board and repair the named scenario, carrier, bound or token before retrying.

Failing input:
  --- code
  unknown
  $ exact studio select absent

Its record:
  error[studio.unknown] finding: Board unknown refusal
    [studio.unknown] no scenario `absent`
    lost      Nothing ran.
    fix       Declare it, or read the board for the names it holds: exact help 'studio select' [a step to complete]
    doc       diag/REFERENCE.md#studio.unknown

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="studio.declared"></a>
### `studio.declared`

Board declared refusal. finding, error; emitted by studio.

```text
The Studio interface refuses this operation by name and states its fix. Read the board and repair the named scenario, carrier, bound or token before retrying.

Failing input:
  --- code
  declared
  $ exact studio declare board.json

Its record:
  error[studio.declared] finding: Board declared refusal
    [studio.declared] `list` is declared twice
    lost      Nothing ran.
    fix       Give each a unique name: exact help 'studio declare' [a step to complete]
    doc       diag/REFERENCE.md#studio.declared

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="studio.no-host"></a>
### `studio.no-host`

Board no-host refusal. finding, error; emitted by studio.

```text
The Studio interface refuses this operation by name and states its fix. Read the board and repair the named scenario, carrier, bound or token before retrying.

Failing input:
  --- code
  no-host
  $ exact studio declare unavailable.json

Its record:
  error[studio.no-host] finding: Board no-host refusal
    [studio.no-host] `unavailable` runs on `absent`, which no launcher carries
    lost      Nothing ran.
    fix       Name a host the board's launcher carries: exact help 'studio declare' [a step to complete]
    doc       diag/REFERENCE.md#studio.no-host

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="studio.live-bound"></a>
### `studio.live-bound`

Board live-bound refusal. finding, error; emitted by studio.

```text
The Studio interface refuses this operation by name and states its fix. Read the board and repair the named scenario, carrier, bound or token before retrying.

Failing input:
  --- code
  live-bound
  $ exact studio select third

Its record:
  error[studio.live-bound] finding: Board live-bound refusal
    [studio.live-bound] 2 copies are live, the bound
    lost      Nothing ran.
    fix       Deselect one of `list`, `detail`, then select `third`: exact help 'studio select' [a step to complete]
    doc       diag/REFERENCE.md#studio.live-bound

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="studio.not-reproduced"></a>
### `studio.not-reproduced`

Board not-reproduced refusal. finding, error; emitted by studio.

```text
The Studio interface refuses this operation by name and states its fix. Read the board and repair the named scenario, carrier, bound or token before retrying.

Failing input:
  --- code
  not-reproduced
  $ exact studio select broken

Its record:
  error[studio.not-reproduced] finding: Board not-reproduced refusal
    [studio.not-reproduced] `broken` did not reproduce: Press("absent"): no node has test id `absent`
    lost      Nothing ran.
    fix       Open its URL and replay its prefix by hand to see where it differs: exact help 'studio select' [a step to complete]
    doc       diag/REFERENCE.md#studio.not-reproduced

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="studio.edit"></a>
### `studio.edit`

Board edit refusal. finding, error; emitted by studio.

```text
The Studio interface refuses this operation by name and states its fix. Read the board and repair the named scenario, carrier, bound or token before retrying.

Failing input:
  --- code
  edit
  $ exact studio edit absent '#B91C1C'

Its record:
  error[studio.edit] finding: Board edit refusal
    [studio.edit] Design([Diagnostic { id: "forma-edit", message: "no token or dial `absent`; use its declared name", line: 1, col: 1 }])
    lost      Nothing ran.
    fix       Name a token the design declares, with a value of its kind: exact help 'studio edit' [a step to complete]
    doc       diag/REFERENCE.md#studio.edit

It has no machine-applicable fix: its fixes are steps to complete.
```

## Development and delivery

<a id="dev.no-app"></a>
### `dev.no-app`

No app.contract in the current directory. usage, error; emitted by cli.

```text
`exact dev` serves the app in the current directory, which must hold
`app.contract`. Change to an app directory before starting it.

Failing input:
  $ exact dev --once

Its record:
  error[dev.no-app] usage: No app.contract in the current directory
    [dev.no-app] no `app.contract` in the current directory
    expected  a directory containing `app.contract`
    lost      The development launcher did not start.
    fix       See `exact dev` usage: exact help dev [a step to complete]
    doc       diag/REFERENCE.md#dev.no-app

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="dev.refused"></a>
### `dev.refused`

`exact dev` could not build or launch the app. environment, error; emitted by cli.

```text
`exact dev` could not bind its local port, build the app, resolve an eligible
simulator, or launch the requested host. Read the message and fix, then retry.

Failing input:
  --- app.contract
  component Example:
    view:
      text "Hello"
  $ exact dev ios --pick --once

Its record:
  error[dev.refused] environment: `exact dev` could not build or launch the app
    [dev.refused] `--pick` requires an interactive terminal (cannot be used with `--once`, `--json`, `--no-interactive`, or non-TTY stdio)
    expected  --sim <udid|name>
    lost      The development launcher did not complete.
    fix       See `exact dev` options: exact help dev [a step to complete]
    doc       diag/REFERENCE.md#dev.refused

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="build.release-requires-catalogue-link"></a>
### `build.release-requires-catalogue-link`

Release iOS builds require per-app catalogue linking. finding, error; emitted by cli.

```text
Prebuilt iOS development hosts (`ios-dev-host`, `ios-sim-host`) serve
development-flavor builds only. Every `--release` build across all five
distribution profiles uses per-app dead-stripped catalogue linking on macOS
with Xcode. On Windows, EXACT_REMOTE_IOS_HOST affects planning only.

Failing input:
  --- app.contract
  component Hello:
    view:
      text "Hello"
  --- app.json
  {"name":"Hello","app":{"id":"com.exact.hello","name":"Hello"}}
  $ exact build ios --release --unsigned

Its record:
  error[build.release-requires-catalogue-link] finding: Release iOS builds require per-app catalogue linking
    [build.release-requires-catalogue-link] Building an iOS release from source for this profile requires a per-app catalogue link on macOS with Xcode.
    lost      No package or symbol archive was produced.
    fix       Inspect the build plan: exact build ios --plan --json --release --profile direct [a step to complete]
    doc       diag/REFERENCE.md#build.release-requires-catalogue-link

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="build.host-unavailable"></a>
### `build.host-unavailable`

The developer host is missing a build prerequisite. environment, error; emitted by cli.

```text
The host cannot build the requested target with its installed tools.
The finding identifies the host-matrix refusal and the prerequisite to supply.
Run `exact setup --check --json` to inspect `result.targets`.

Failing input:
  --- missing-sdk
  absent

Its record:
  error[build.host-unavailable] environment: The developer host is missing a build prerequisite
    [build.host-unavailable] Install Android SDK Platform 36 or later and set ANDROID_HOME to the SDK directory
    actual    setup.missing-android-sdk
    fix       Check build prerequisites on this host: exact setup --check --json [possibly wrong: read it first]
    doc       diag/REFERENCE.md#build.host-unavailable

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="build.signing-unavailable"></a>
### `build.signing-unavailable`

Code signing is unavailable on this host. environment, error; emitted by cli.

```text
For iOS devices, pass `--unsigned` on macOS or Linux and sign a copy
externally with a provisioning profile and the inputs in `product.json`.
Windows builds no iOS bundle. Use a Mac with Xcode.
For Simulator, macOS uses `/usr/bin/codesign`. On Linux set
`EXACT_IOS_SIGNER` to the path of `rcodesign` or install it on `PATH`.

Failing input:
  --- signing-unavailable
  x86_64-unknown-linux-gnu

Its record:
  error[build.signing-unavailable] environment: Code signing is unavailable on this host
    [build.signing-unavailable] Apple codesign is unavailable on `x86_64-unknown-linux-gnu`; pass `--unsigned` to emit an unsigned .app bundle and entitlements.plist
    lost      No iOS app bundle was produced.
    fix       Stamp an unsigned development .app bundle: exact build ios --unsigned [possibly wrong: read it first]
    doc       diag/REFERENCE.md#build.signing-unavailable

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="build.stamp-refused"></a>
### `build.stamp-refused`

The app cannot be stamped onto the prebuilt iOS development host. finding, error; emitted by cli.

```text
Prebuilt development-host stamping refused the app because it requires a
per-app native iOS binary, failed Contract/ABI admission, or lacked a valid
host pack. Run `exact build ios --plan --json` to inspect each blocker.

Failing input:
  --- app.contract
  component Hello:
    view:
      text "Hello"
  --- app.json
  {"name":"Hello","app":{"id":"com.exact.hello","name":"Hello"},"worlds":{"w":"exact-world"}}
  $ exact build ios --unsigned --sdk simulator

Its record:
  error[build.stamp-refused] finding: The app cannot be stamped onto the prebuilt iOS development host
    [build.stamp-refused] The prebuilt iOS host cannot run this app: build a standalone app on macOS to link the Rust crates in `worlds`
    lost      No iOS development bundle was stamped.
    fix       If `exact check ios` passes, link the app whole on a Mac with Xcode, from the app's directory and without a host pack: exact build ios --sdk simulator [a step to complete]
    doc       diag/REFERENCE.md#build.stamp-refused

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="build.module-error"></a>
### `build.module-error`

An app module failed to compile. finding, error; emitted by cli.

```text
The platform compiler found an error in the app's Swift, Kotlin or Rust
source or a local Rust dependency. Correct the code at the reported line
and run the command again. For a missing method, check the receiver's type
and the method name and arguments.

Failing input:
  --- app.contract
  use normalize from "local/reader"
  component Reader:
    mutation code as shape string
    action scan:
      send code = normalize(value="text")
    view:
      button "Read" press=scan
  --- app.json
  {
    "app": { "name": "Reader", "id": "dev.exact.reader" },
    "packages": ["local/reader"]
  }
  $ exact build ios --sdk simulator
  $ exact dev ios --once
  $ exact module test reader
  --- compiler-output
  modules/reader/apple/Reader.swift:7:16: error: value of type 'String' has no member 'missingMethod'
  --- modules/reader/apple/Reader.swift
  import ExactAppModules
  
  import struct ExactModules.CallContext
  
  final class ReaderModule: ExactModule {
    func normalize(context: CallContext, args: LocalReader_NormalizeArgs) async throws -> String {
      args.value.missingMethod()
    }
  }
  --- modules/reader/module.contract
  module:
    async normalize(value: string) -> string
  --- modules/reader/tests/Reader.swift
  import Testing
  
  @Test @MainActor func normalize() async throws {
    try await withModule { call in
      _ = try await call("normalize", #"{"value":"text"}"#)
    }
  }

Its record:
  error[build.module-error] finding: An app module failed to compile
    [build.module-error] value of type 'String' has no member 'missingMethod'
    at        modules/reader/apple/Reader.swift:7:16 (bytes 216..216)
    lost      The module did not compile.
    fix       Correct the code at modules/reader/apple/Reader.swift:7 and try again: exact build ios --sdk simulator [a step to complete]
    doc       diag/REFERENCE.md#build.module-error

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="build.android-refused"></a>
### `build.android-refused`

The Android builder could not package the app. finding, error; emitted by cli.

```text
Check the builder's report. For an app-owned module, use libraries with
supported contributions and list only permissions the app approves in
`app.json` under `android.permissions`.

Failing input:
  --- android-stderr
  exact-android-tool: local/scan -> reader.aar!/proguard.txt: unsupported Android library contribution. Use a library without consumer shrinker rules.
  local/scan -> reader.aar!/AndroidManifest.xml: missing approval for android.permission.CAMERA. Approve it in app.json android.permissions or use a library without it.

Its record:
  error[build.android-refused] finding: The Android builder could not package the app
    [build.android-refused] local/scan -> reader.aar!/proguard.txt: unsupported Android library contribution. Use a library without consumer shrinker rules.
  local/scan -> reader.aar!/AndroidManifest.xml: missing approval for android.permission.CAMERA. Approve it in app.json android.permissions or use a library without it.
    lost      No new Android APK was published.
    fix       Do what the message says, then build again: exact build android --json [a step to complete]
    doc       diag/REFERENCE.md#build.android-refused

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="build.entitlements-conflict"></a>
### `build.entitlements-conflict`

The Mac build cannot safely publish the entitlements plist. finding, error; emitted by cli.

```text
An unsigned Mac build with Sign in with Apple writes a plist beside the app
for external signing. If the plist differs from its recorded digest or the
record is missing or invalid, move the plist aside. If a directory, symlink
or other non-regular entry occupies the digest path, also move that entry
aside. Rebuild to regenerate both files, or choose a fresh directory with
`--out`.

Failing input:
  --- app.contract
  use read from "local/probe"
  component App:
    mutation answer as shape string
    action start:
      send answer = read()
    view:
      button "Read" press=start
  --- app.json
  {"app":{"id":"test.probe","name":"Probe"},"packages":["local/probe"],"grants":["signin.apple"]}
  $ exact build macos --unsigned --out out
  --- modules/probe/macos/Probe.swift
  import ExactAppModules
  import ExactModules
  
  final class ProbeModule: ExactModule {
    func read(context: CallContext, args: LocalProbe_ReadArgs) async throws -> String {
      "Probe"
    }
  }
  --- modules/probe/module.contract
  module:
    requires signin.apple
    async read() -> string
  --- out/Probe.entitlements.plist
  <plist version="1.0"><dict><key>com.apple.security.app-sandbox</key><true/></dict></plist>

Its record:
  error[build.entitlements-conflict] finding: The Mac build cannot safely publish the entitlements plist
    [build.entitlements-conflict] Exact preserved `out/Probe.entitlements.plist` because its digest record is missing. Move the plist aside and rebuild to regenerate it, or choose another `--out` directory.
    fix       Rebuild after moving the conflicting entries: exact build macos --unsigned --out out [a step to complete]
    doc       diag/REFERENCE.md#build.entitlements-conflict

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="build.producer-unavailable"></a>
### `build.producer-unavailable`

No package producer is installed. finding, error; emitted by cli.

```text
A successful plan can have blockers. A build requires the requested platform packager. Run `exact build <host> --plan` with the same target and profile to inspect the prerequisites.

Failing input:
  --- app.contract
  component Hello:
    view:
      text "Hello"
  --- app.json
  {"name":"Hello","app":{"id":"com.exact.hello","name":"Hello"}}
  $ exact build android --release --profile play
  $ exact release ios --store-input absent --expect 0000000000000000000000000000000000000000000000000000000000000000

Its record:
  error[build.producer-unavailable] finding: No package producer is installed
    [build.producer-unavailable] Supply a Play module with --store-input and --expect.
    lost      No package or symbol archive was produced.
    fix       Inspect the build plan: exact build android --plan --json --release --profile play [a step to complete]
    doc       diag/REFERENCE.md#build.producer-unavailable

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="sign.refused"></a>
### `sign.refused`

Offline update signing could not complete. finding, error; emitted by cli.

```text
Use a new private directory for key generation. Sign the approved manifest with the matching release keys, bootstrap and a fresh sequence.

Failing input:
  $ exact keys config.json --out private
  $ exact keys renew config.json --keys private
  $ exact sign config.json --keys private --bootstrap config.json --sha256 bad --sequence 1 --commit test
  --- config.json
  {"root_version":1}

Its record:
  error[sign.refused] finding: Offline update signing could not complete
    [sign.refused] supply a fresh bootstrap without root_text or root_version
    lost      Nothing was published. Check the output directory before retrying.
    fix       Review the signing inputs: exact help keys [a step to complete]
    doc       diag/REFERENCE.md#sign.refused

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="push.unavailable"></a>
### `push.unavailable`

This CLI cannot publish an OTA update. environment, error; emitted by cli.

```text
A local distribution check cannot confirm publication. Use `exact push --check`
for profile validation. Supply both --recovery and --candidate to check
persisted-state compatibility. This command never signs or uploads an update.

Failing input:
  $ exact push

Its record:
  error[push.unavailable] environment: This CLI cannot publish an OTA update
    [push.unavailable] This CLI cannot publish over-the-air updates. No update was uploaded.
    fix       Check the distribution profile locally without publishing: exact push --check --profile app-store [possibly wrong: read it first]
    doc       diag/REFERENCE.md#push.unavailable

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="push.evolution-refused"></a>
### `push.evolution-refused`

The candidate fails OTA persisted-state compatibility. finding, error; emitted by cli.

```text
The recovery generation must be able to read the candidate's state.
The finding identifies the incompatible surface.

Failing input:
  --- candidate.json
  {"collections":{},"byte_store":{"min_reader_version":1,"written_version":2},"game_save":null}
  $ exact push --check --recovery recovery.json --candidate candidate.json
  --- recovery.json
  {"collections":{},"byte_store":{"min_reader_version":1,"written_version":1},"game_save":null}

Its record:
  error[push.evolution-refused] finding: The candidate fails OTA persisted-state compatibility
    [push.evolution-refused] The candidate failed the compatibility check: RequiresStagedRecovery { surface: "byte_store", recovery_max_reader: 1, candidate_written: 2 }
    fix       Show OTA check options: exact help push [a step to complete]
    doc       diag/REFERENCE.md#push.evolution-refused

It has no machine-applicable fix: its fixes are steps to complete.
```

<a id="push.update-refused"></a>
### `push.update-refused`

The update comparison could not complete. finding, error; emitted by cli.

```text
Check the proposed manifest against a signed predecessor and a supplied bootstrap. Stage the same comparison with the signed candidate in a fresh directory.

Failing input:
  $ exact push --stage

Its record:
  error[push.update-refused] finding: The update comparison could not complete
    [push.update-refused] Supply --bootstrap, --recovery and --candidate for --check or --stage.
    lost      No update was staged or published.
    fix       Inspect the check and stage inputs: exact help push [a step to complete]
    doc       diag/REFERENCE.md#push.update-refused

It has no machine-applicable fix: its fixes are steps to complete.
```
