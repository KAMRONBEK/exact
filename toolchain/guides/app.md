<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# Build an app and check a mobile update

Run these commands in the app directory. Setup checks host prerequisites.
It does not check signing identities or the availability of store exporters.

```sh
exact setup --check
exact fmt --check app.contract
exact check app.contract --json
exact verify
exact build web --release --profile direct
```

The web needs no platform SDK on any computer. For a website, the last
command is the release: it writes the site to `.exact/build/web/` in the
app directory.

## Inspect mobile releases

```sh
exact build ios --release --profile app-store --plan --json
exact build android --release --profile play --plan --json
```

Exit zero means the plan completed. Read `result.state` and `result.blockers`.
Without a prepared input these plans are `blocked`. Follow the
[store guide](store.md) to prepare a module or archive, export locally
and review optional service handoffs. Development stamping still uses
the matching iOS host pack.

A game runs the same commands: `exact check` and `exact verify` cover its
Contract HUD, and `exact build web` adds the world only when `web_worlds` in
`app.json` names a built game directory.
[Package the game](../../web/AUTHORING.md#package-a-game-and-its-contract-hud)
to build the HUD and the world together. The `app-store` and `play` plans report
`permits_native_code_ota: false`: a store release takes no compiled Rust
through an update, so a change to a game's simulation ships as a new store
build. The [Play worker](store.md#prepare-on-a-trusted-checkout) packages
the Android renderer when the app declares a world.

## Opt a build into signed updates

Place the release operator's `delivery.json` in the app directory before
building. The file (at most 32 KiB) carries the signed
trust root (`root_text` and `root_version`), `domain`, `channel`, an
HTTPS `origin` URL (or literal loopback HTTP for local testing), and the
build's `target`, `runtime_abi`, `plan_format` and `schema_version`.
Omit credentials, query strings and fragments from the URL.

A [variant](../../contract/reference/APP-JSON.md#install-a-development-build-beside-the-app)
of the app reads `delivery.<variant>.json` instead, and its `domain` must be
the variant's app id.

- On iOS, the [Mac worker](store.md#prepare-on-a-mac) validates and
  bundles the file when it builds a native app from source. The prebuilt
  development host used by `exact build ios` refuses it. The build adds
  what the app's plan needs to the bundled file's `linked_capabilities`,
  under `host.ios.v1` and `exact.module.v1` (see
  [Sign an iOS update](#sign-an-ios-update)). Do not declare these names
  yourself.
- On macOS, build from source without a host pack, account collections,
  served collections or bundled HTML pages to include the validated file.
  The build adds the host features it linked to the bundled file's
  `linked_capabilities`, under
  `host.macos.v1` and `exact.module.v1` (see
  [Sign a Mac update](#sign-a-mac-update)). Do not declare these names
  yourself.
- Static web builds validate and bundle the file unless you build a
  fragment. The generated page stages updates and displays the embedded build.
- Linux reads `delivery.json` only when `host.linux.updates` is set in
  `app.json`. See [Linux signed updates](../../docs/site/pages/platforms/linux.md#signed-updates).
- On Android, build from a source checkout. The builder adds the host
  features it linked to the bundled file's `linked_capabilities`, under
  `host.android.v1` (see [Sign an Android update](#sign-an-android-update)).
  Do not declare these names yourself. An app has one
  `delivery.json`: the builder leaves out a file for another target and
  warns, so put the file for `android-arm64` in place before an Android
  build. It refuses the file for an app with
  a world, `openURL` or requests that start at launch. An installed
  toolchain has no update library: `exact build android` leaves the file
  out and warns, also with `--plan`. Add `--strict` to stop before
  packaging. A bundle for Google Play takes updates like an APK. Google's
  rules on what an app may download still apply. The APK grows by about
  6 MB (3 MB compressed), because it holds the update library and an
  engine for any plan instead of only its own.

### Let updates use new expressions

An iOS or Mac release contains the expressions of its own screens and actions
and no others. An update that changes `count == 1` to
`count > 0 && count < 3`, or adds a line of text, then needs a new binary. To
let later updates use any expression, add this to `app.json` before the
release build:

```json
{
  "host": {
    "ios": { "updates": { "expressions": "any" } },
    "macos": { "updates": { "expressions": "any" } }
  }
}
```

The setting applies when a release build includes `delivery.json`. Other
builds ignore it. An installed binary keeps what it was built with, so the
setting helps from the next binary on.

Updates to that binary can use every operator and function that the
platform supports, new text, and new calculations in `derive`s and
actions. The setting also lets an update change a literal box length.
For example, ship the app with `padding-top=24` and `count == 1`, then send
this update.

```contract
component App:
  state count = 1
  view:
    column padding-top="env(safe-area-inset-top)":
      text (count > 0 && count < 3 ? "Today" : "Away")
```

With the default iOS viewport the column already starts below the safe
area, so this adds zero padding. With `viewport-fit="cover"` on the root
in both versions, the padding moves the text below the top inset. If the
root is a `scroll`, the padding and the automatic scroll adjustment
count that inset only once. If the build lacks `viewport-fit`, adding
it in the update fails the iOS build check with `prop.viewportFit`.

For padding, margins, offsets and box sizes, the reader accepts literal
numbers, `px`, `em`, `rem`, percentages and all four
`env(safe-area-inset-*)` values. Use lowercase units and function names.
In `calc()`, put a space on each side of `+` or `-`. The reader accepts
a percentage or inset adjusted by a fixed pixel length when the sum fits
the layout engine’s compact form, as in `calc(50% - 5px)` and
`calc(env(safe-area-inset-bottom) + 8px)`.
For an inset with no adjustment, use `env()` alone. Adding `0px` to an
inset needs a calculation table built into the app.

You still need a new binary in these cases.

- a style value that the binary does not read, such as a first gradient
  in `background-image`
- a kind of element, attribute, event, command or declaration that the app
  uses nowhere yet, such as its first `input`, `if`, `for`, `disabled`,
  timer or `fetch`
- an `input` with a `type` that the app uses nowhere yet, or its first
  switch, stepper, `textarea`, `label` or `dialog`
- the first `input` whose `type` depends on a function call, such as
  `type=(name.includes("@") ? "email" : "text")`
- the first `text` inside another `text`, and the first `text` that holds an
  image or an element with padding, a border or a background
- native parts, permissions and modules that the binary lacks
- [values that the build writes into the app](#values-that-an-update-cannot-change)
- a function that a later version of Exact adds
- the first `testId`, if UI tests have to find it. The check does not report
  this one.

Run the [check for each installed build](#check-expressions-and-style-values-for-an-ios-build)
before you publish an iOS update. The check covers part of the style system.
A newly built standalone iOS app also checks the downloaded plan before
selecting it. For example, if the installed app cannot read
`padding-top="calc(33.333% + 8px)"`, it keeps the current release and
reports `incompatible` in the `refusedReason` field of `exactDelivery()`. Offering the
same release again fetches only the metadata. Publish the correction at
a higher sequence. The app still checks the plan and any `app.ibc` at
launch.

For a Mac update, run [`exact push macos --against Acme.app --check`](#sign-a-mac-update)
with the shipped app. It names the features and kinds that the app lacks, and says
if the update needs expression code that the app lacks. The installed app also
refuses such an update and keeps its current release.

The Mac check also compares the style values in the update with the readers
in the shipped app. The app checks the downloaded plan with its own engine
before selecting the update. A refusal keeps the running release selected.

The setting adds the parts of the evaluator the app does not already use.
These arm64 iPhone measurements isolate that cost by leaving out the box
length reader in both builds.

| App | Without the setting | With the setting |
| --- | --- | --- |
| Hello, one line of text | 1.62 MB | 3.19 MB |
| One `state` and one condition | 3.15 MB | 3.57 MB |
| [Shop](../../apps/shop/README.md) | 8.78 MB | 8.83 MB |

The length reader added 16,384 bytes to the arm64 iPhone executable for
the example above with `padding-top=24`. With signed updates and the
setting in both builds, the executable grew from 4,107,552 to 4,123,936
bytes. Plain Hello stayed at 682,024 bytes.

Android, Linux and web apps evaluate any expression that an update brings
and need no setting. The same holds for an iOS app with a `canvas`.

### Create a trust root

The installed CLI signs updates offline. For a new stream, save the build inputs in
`config.json`. Replace the example domain, origin and binary values with
those of the app. Include any installed `grants` and `linked_capabilities`.

```json
{
  "domain": "com.example.notes",
  "channel": "stable",
  "origin": "https://updates.example.com/notes/update.json",
  "target": "ios-arm64",
  "runtime_abi": 1,
  "plan_format": 7,
  "schema_version": 1
}
```

On an offline machine, choose a new directory under a private parent.
The signer saves unencrypted Ed25519 PKCS#8 keys. Keep the entire
directory outside the checkout and any published files.

```sh
exact keys config.json --out ../private/notes
cp ../private/notes/delivery.json ../my-app/delivery.json
```

For a static origin without a daily signing job, add `--signed-head` to
`exact keys` when creating the root. This lets the origin serve the same
signed release for up to 30 days. Creating new keys does not change the
root trusted by installed apps; renewing it does.

Only `delivery.json` goes into the app. It contains the signed public
root, valid for 90 days. Keep `root.pk8` offline. Transfer the
`release` directory privately to one signing machine and preserve its
sequence file between updates. Use one directory per target and channel.
[Renew the root](#renew-the-root) before the 90 days are over.

### Renew the root

When fewer than 30 days remain, `exact sign` and `exact push` warn about root
expiry. `exact push --check` reads the app's source. With `EXACT_VARIANT=dev`,
use `delivery.dev.json` as the input below and copy the result back to that file.

`exact push ios --check --against` reports the date for the archived build.
Renewal leaves that archive unchanged. Check the published release for a newer
root first. Apps that already took it can keep updating.

Renew on the machine that holds `root.pk8`. The command needs only files.

```sh
exact keys renew ../my-app/delivery.json --keys ../private/notes
```

It writes the next root, valid for 90 days from now, and signs it with the
present root key. Use the `delivery.json` in the app's source. The one from a
built app works too, except on Linux: the command leaves out what the build
wrote, so the result builds again. Then:

1. Copy `../private/notes/delivery.json` into the app, for the next binary.
2. Copy the files that the command lists from `../private/notes/release` to the
   release directory on the signing machine. `roots.json` is always one of them.
   Leave the `sequence` file there as it is. Each renewal also lists the replaced
   release keys that are in use, in case an earlier copy was missed.
3. Publish a release with a higher sequence, even if the app did not change.
   If `exact sign` already signed under the old root, repeat step 2. Put the
   manifest in a new output folder and sign again without `--sequence`.
   The first attempt wrote `update.json` and reserved its sequence.

Keep passing the `delivery.json` of the shipped binary to `--bootstrap` or
`--against`. The release carries the roots that lead from there to the newest
one, and the app checks each of them. This works after the shipped root has run
out too, so a late renewal still reaches installed apps. Once the root in the
app's own `delivery.json` has run out, `exact push macos` asks for step 1 first.

For example, from the Mac app's source directory, check and publish the next
release against the app you shipped. Use the same output directory for both
commands so the check includes the previous release.

```sh
exact push macos --check --against ../installed/Notes.app \
  --keys ../private/notes/release --out ../origin
exact push macos --against ../installed/Notes.app \
  --keys ../private/notes/release --commit "$revision" --out ../origin
```

These options to `exact keys renew` change what the root allows.

- `--new-root-key` replaces the root key. The new one is `root.<version>.pk8`.
  Keep it offline. Renewals no longer need the old key.
- `--new-release-keys` replaces the keys in the release directory, for example
  after one leaked. Releases under the new root need the new key files. See
  [replace a stolen release key](#replace-a-stolen-release-key).
- `--signed-head` changes to signing for up to 30 days, for a static origin.

Back up `roots.json` with the root key. It lists every public root of the app,
and a lost list cannot be made again. An app follows a new root only from the
one it holds, so the command refuses to make a second root with the same
version. After you restore a backup, it also refuses while a newer key file or
another `delivery.json` shows that `roots.json` is out of date. It cannot see a
renewal made on another machine: renew in one place, or copy `roots.json` there
first. `exact sign` and `exact push macos` refuse to sign when the list does not
lead from the shipped root to the newest.

A release carries the last 16 roots, about four years of renewals. The command
names the apps that have fallen behind and need a new binary. If `roots.json`
reaches 256 KiB, the command drops the oldest roots that have run out and that
no release can lead on from, and says which.

### Replace a stolen release key

Whoever has a release key can sign an update with a sequence far above yours.
The root limits how far: under root version `v`, an app takes no sequence from
`(v + 1) × 2^40` on, so a stolen key cannot use up the sequences of the next
root. On the machine with the root key, renew the root with new release keys:

```sh
exact keys renew ../my-app/delivery.json --keys ../private/notes --new-release-keys
```

Do the three steps of [the renewal](#renew-the-root). When you sign the release,
leave out `--sequence`:

```sh
exact sign next/manifest.json --keys ../private/notes/release \
  --bootstrap delivery.json --sha256 "$approved_sha256" --commit "$revision"
```

If this is root 2, the release gets sequence 2199023255552, which is `2 × 2^40`.
That is above everything that the old key can sign for an app, so every
installed app takes it at its next check. The renewal prints the number if the
keys folder also has the `release/sequence` file of the signing machine.

- Publish soon. An app trusts the old key until it takes this release.
- An app that already runs an update from the stolen key starts yours at the
  next launch, not while it is open.
- An app never goes back from this release to an update with a lower range of
  sequences, because the stolen key can have signed it. If this release fails
  twice, the app starts the release in its binary. If that one cannot read the
  saved data, the app has nothing to go back to. It keeps trying this release
  and takes your next one from the third launch on. `exact sign` warns when it
  signs the first release of a range, so test that one on the shipped binary.
- Binaries built before this limit existed take the same release, but can go
  back to the update from the stolen key if yours fails. If that key signed a
  sequence above yours, they refuse yours and need a new binary with a `channel`
  or `domain` of its own.

### Choose a sequence

Leave out `--sequence`. `exact sign` and `exact push macos` then take the number
after the last one, or the first of a new range when the release keys were
replaced. They refuse a number that installed apps would not take and say which
ones are open. Small numbers and Unix milliseconds fit under root 1. Unix
microseconds, and a date written as `20270101120000`, do not.

If your stream already has such numbers, name the last one in the app's
`delivery.json` and ship a new binary before the next update:

```json
"targets_seq_floor": 20270101120000
```

The binary is trusted to say this, so its apps take sequences up to the end of
the range that holds the number, and the signer goes on from there. To sign for
a binary that you shipped earlier, pass a copy of its `delivery.json` with the
same line to `--bootstrap`. New release keys open no higher range for such a
stream until the root version passes it. After a stolen key,
`exact keys renew --new-release-keys` therefore prints the `targets_seq_floor`
for a new binary.

The signer takes no sequence above 9007199254740991, which is 2^53 − 1, because
the web and the prepared updates for Linux take none. That is enough for 8,191
root versions.

### Sign an update

Prepare the manifest and blobs described below. Sign an initial recovery
snapshot of the embedded generation first. It gets sequence 1. For a successor,
use the digest approved by `exact push --check`.
The signer [chooses the sequence](#choose-a-sequence).
Supply the source revision that produced the manifest and the build’s
`delivery.json`. For the recovery snapshot, compute the SHA-256 of the
reviewed manifest bytes and use it as `approved_sha256`.

```sh
exact sign next/manifest.json --keys ../private/notes/release \
  --bootstrap delivery.json --sha256 "$approved_sha256" \
  --commit "$revision"
```

Both `exact sign` and `exact push macos` follow the newest root. By default,
the signer signs targets and a timestamp for up to 24 hours. With a
`--signed-head` root, it signs only targets for up to 30 days. The release
expires no later than the root.

The signer checks the manifest bytes, verifies the signed result against
the build and writes `next/update.json` beside the manifest. It refuses
to overwrite a file. If writing fails after a sequence was reserved, sign
again. The release then gets the next one.
Keep the private keys and sequence file together on the signing machine.
Stage the update to check its blobs and compatibility before publishing.

### Sign an iOS update

Build the candidate from source with the same `delivery.json`. Take two
parts of the manifest from the files at the top of the built app:

- Copy `linked_capabilities` from the candidate’s `delivery.json` unchanged.
  Use the **shipped** `delivery.json` for `--bootstrap` when checking and
  signing. If that build lacks a picture reader, `exact push --check`
  omits the reader from the manifest it approves and checks that no file
  needs it. Pass the reported `manifest_sha256` to `exact sign` with the
  same candidate file. The signer makes the same omission and verifies
  the digest before signing. If you sign with your own program, first
  remove from `linked_capabilities` each picture reader (`pictures` and
  `release_icons` in the list below) that the shipped `delivery.json` does
  not name. The check then omits nothing, and the digest is that of your
  file.
- Copy every entry of its `delivery-assets.json` into the manifest's
  `assets`, beside `evolution.json`, and publish the files as blobs. The
  entries are `hello.plan` (`origin.plan` for an app with an origin
  collection) and `vectors.bin`, and `app.ibc` and `launch.exls` if the app
  has them. Add [pictures you want to replace](#update-a-picture) under
  their own names. An app downloads only the blobs it does not have.

`vectors.bin` holds the app's drawings. A plan names a drawing by its place
in the app, so an element added above an `svg` changes the numbers, and each
plan needs the file from its own build.

`linked_capabilities` has names that start with `exact.module.v1.` for
native modules the build links (such as a `local/` module or `@exact/maps`)
and for [the `app.json` settings the build
records](#values-that-an-update-cannot-change).

The list can also hold these names, which start with `host.ios.v1.`:

- `host.ios.v1.pictures` for local pictures and `host.ios.v1.release_icons`
  for files shown in native menus or tabs. A menu that shows pictures
  also needs `host.ios.v1.menu_pictures`.
- `host.ios.v1.vectors`, for an app with an `svg` or an icon drawn from a
  template. The installed app then refuses every update without a
  `vectors.bin`.
- `host.ios.v1.vectors-<part>`, for each part of the drawing code that only
  some apps have. `clips` is for a clip or a mask, `gradients` for a gradient,
  `moving` for a transition or for dashes with a computed list, offset or
  outline, and `color:<name>` for a system colour. An installed app has only
  the parts that its own drawings need. It refuses an update with another
  part, so ship a new binary with the first drawing that uses one.
- `host.ios.v1.file:font-stacks.json#<sha256>`, for an app with its own
  `font-family` lists. An update cannot bring fonts, so the installed app
  refuses an update with another list and keeps its current release. Ship a
  new binary for new fonts.
- `host.ios.v1.routes#<sha256>`, for an app with split widths, or with sheet
  stops, sizes or options. See
  [values that an update cannot change](#values-that-an-update-cannot-change).
- `host.ios.v1.worlds:<name>#<sha256>`, for an app with worlds. `<name>` is
  the world of a `canvas` that names none. The same section describes it.
- `host.ios.v1.widget:<kind>#<sha256>`, for each entry of `widgets`. An
  update cannot bring a widget, so the installed app takes only updates with
  the same widgets, for example not one with
  `widget card, which only a new binary can change`. A name for each entry of
  `live_activities` starts with `host.ios.v1.activity:`.

An app refuses an update that lists a name its own `delivery.json` lacks,
for example with `capability host.ios.v1.vectors`. A binary from a build
that did not record these names keeps its own drawings, so ship a new
binary once to update them.

`exact push --check` refuses an iOS candidate whose `vectors.bin` is not the
file of its plan. It also refuses one that leaves out a name its plan needs,
unless its drawings, font lists and route settings have the same numbers as in
the `--recovery` release. You can leave a name out in that case to reach a
binary without it. Such a binary keeps the drawings it was built with, so pass
the snapshot of its embedded generation as `--recovery`, also for a later
update. The check cannot tell a world from a `canvas` that the app draws: leave
out `host.ios.v1.worlds` only if no element above a `canvas` came or went. The
check reads both `hello.plan` and `origin.plan`. Use `--ios-build` to check
the account collection against the app that opens it.

### Sign a Mac update

For a direct release on Apple silicon, [create a trust root](#create-a-trust-root)
with `"target": "macos-arm64"` and an origin ending in `/update.json`.
Use a separate origin directory and release keys for each native build.
To change text and calculations later, [allow new expressions](#let-updates-use-new-expressions)
before you ship. Keep the original `delivery.json`, or the one from
[renewing its root](#renew-the-root), in the app source and save the shipped
`.app`. If you keep just the build records, keep
`delivery.json` and the plan together from `Contents/Resources`. The plan is
`origin.plan` for a device-local collection and `plan.bin` otherwise.

For a local collection, keep the app ID, collection name, row shape, key
and order. The signed update carries the collection declaration and view
in one file, along with the matching drawings and any TypeScript bytecode.
The installed app opens the same records after an update or a rollback.
`deliveryCheck()` and `relaunch()` work as in an app without a collection.
Ship a new binary for a change to the record layout.

After editing Contract or TypeScript, run these commands from the app
directory with a CLI built from source on a Mac. Here the shipped release
has sequence 1. Use the revision that produced the edit for `revision`.

```sh
exact push macos --against ../shipped/Acme.app --check
exact push macos --against ../shipped/Acme.app \
  --keys ../private/acme/release --commit "$revision" --out ../origin
```

After [renewing the root](#renew-the-root), add `--keys ../private/acme/release`
to the check. It then reads `roots.json` there, and no other file, to verify that
the later roots follow the one in the shipped build. Add `--out ../origin` to
compare with the release published there. Like the push, the check refuses when
installed apps are too many renewals behind. Only the push looks at the key
files, so only it notices one that is newer than `roots.json`.

The check builds a private unsigned release. It compares the candidate's
`linked_capabilities` with the shipped build and verifies the plan, drawings,
[local pictures](#update-a-picture) and any TypeScript bytecode against
the candidate's asset list. To publish
only the bytes you checked, pass the reported digest with `--expect`.
You can omit `macos` if `app.json` lists `host.macos`.

The second command repeats the check, signs the update, reserves its
sequence and writes `blobs/<sha256>` before replacing `update.json` in
`../origin`. Serve that directory at the configured origin. Keep old blobs
available for downloads in progress.

Ship a new Mac executable once to enable repeated checks. With
`delivery.json` bundled, the app checks after its first frame, when the
Mac wakes and about every 15 minutes while open. Each interval varies
from 13½ to 16½ minutes to spread requests across the origin. Checks
pause while offline or in Low Power Mode and resume when both conditions
clear. A local test server at `127.0.0.1` or `::1` also works offline.

For example, leave sequence 1 open and publish sequence 2 with the
commands above. The next check downloads and verifies sequence 2 while
sequence 1 keeps running. The next launch runs sequence 2, even offline.
The executable and any helpers stay in the installed bundle.

To offer a restart as soon as the update is ready, include `relaunch()`
in the standalone Mac app you ship with `delivery.json`.

```contract
type Release = { staged: bool, seq: number }

component App:
  resource release = exactDelivery() as shape Release
  action restart:
    relaunch()
  view:
    column:
      text `Running release ${release.seq}`
      if release.staged:
        button "Restart to update" press=restart
```

With no update staged, the call does nothing. Otherwise the restart
waits for you to review unsaved documents and for the app to approve
the quit. Cancelling either step keeps the app running and the update
ready. A later ordinary quit exits normally.

The installed app reopens the windows in the same positions, sizes and
order, with the same window focused. Minimized windows stay minimized
and closed windows stay closed. Mark a window's state with `restore` to
bring it back with the window. The restart does not restore full-screen
mode or the address used to open a named window. Settings keeps its
opening address so opening it again leaves you on the same pane.
The same startup checks and rollback apply as on a normal launch.

If the check names a missing feature such as `host.macos.v1.tooltips`,
remove the change or ship a new executable. A refusal at this step leaves
the sequence and the published update alone.

The list includes the host selection, the engine's native tables and the kinds
of element, attribute, event, command and declaration that the app uses. It
also covers expressions:

- An app that [allows new expressions](#let-updates-use-new-expressions) lists
  every operator and function that it can run. An update built by `exact push`
  with the same setting lists only those that it uses.
- Any other app lists a digest of each distinct expression. With more than 128,
  it lists one digest of the whole set, so an update cannot add, change or
  remove an expression.

The check and the installed app refuse an update that lists a feature, kind or
expression that the shipped app's list lacks. Keep the same expression setting
in `app.json` as in the shipped build.

`exact push macos --against` applies the style rules of `exact check macos`
and checks which values the shipped app can read before signing.
For values that need generated code, it verifies the shipped plan
against the digest in `delivery.json` and compares the two plans' style cases.
The prepared release check with `--bootstrap`, `--recovery` and `--candidate`
verifies the Mac manifest and files. It leaves plan decoding pending.

For example, ship the following view with
[the setting for new expressions](#let-updates-use-new-expressions).

```contract
component App:
  state count = 1
  view:
    column padding-top=24:
      text (count == 1 ? "Today" : "Away")
```

Change the condition to `count > 0 && count < 3` and the padding to
`padding-top="env(safe-area-inset-top)"`. The check accepts both changes.
Try `padding-top="calc(33.333% + 8px)"` instead. The shipped app lacks that
calculation. The refusal names the element and `padding-top`. Use a value
the app can read or ship a new executable.

A Mac app built with this check also validates the downloaded plan before
selecting it. It quarantines an incompatible revision and keeps the current
plan and bytecode. If the same update is offered again, `exactDelivery()`
still reports `incompatible`. Publish a correction at a higher sequence.

An app with its own `font-family` lists names the digest
of its font table, so it refuses an update with another one. The list also
names the digests of the [route settings and canvas
worlds](#values-that-an-update-cannot-change). A Mac app whose build recorded
no features refuses every update that lists them, and one that keeps its
drawings in the app refuses an update with drawings (`capability
host.macos.v1.vectors-file`). Give both a new executable. A candidate built
with [`host.macos.updates`](#let-updates-use-new-expressions) lists
`host.macos.v1.core.any_expression`, so build it without the setting for an
installed app that lacks it.

### Sign an Android update

An APK runs only the host features its build linked. Build the candidate
from source with the same `delivery.json`, and take the manifest's parts
from its APK, which is a ZIP archive:

- Copy `target`, `runtime_abi`, `plan_format`, `grants` and
  `linked_capabilities` from `assets/delivery.json` unchanged. The last one
  names the features the candidate's plan selected, its bundled images,
  fonts and videos with their digests, and the digests of the files in
  the next step.
- Copy `assets/delivery-assets.json` as the manifest's `assets`. Publish
  `app.plan` and every other file it lists. These can include `app.ibc`,
  `vectors.bin` and `app.collection`. An APK with a collection requires
  the declaration from the same build as the update's plan.
- Set `schema` to the versions of the app's saved data that the update
  reads and writes. For the `schema_version` 1 in `delivery.json` it is
  `{"min_read": 1, "max_read": 1, "writes": 1}`.

Add `evolution.json` to the assets if you [check the update against the last
one](#check-one-pair-of-updates). Use the SHA-256 of the manifest's bytes as
`approved_sha256`, and pass the installed APK's `assets/delivery.json` to
`exact sign`. Publish the resulting `update.json` at the `origin` URL and
each blob at `blobs/<sha256>` in the directory that contains it.

The signer and the installed app refuse a manifest without the list, and
one that names something the installed APK lacks, for example `capability
host.android.v1.video`. The app keeps its current release. Ship a new APK
instead, or remove the feature from the update. If the name starts with
`host.android.v1.schema`, the compiler changed: build the update with the
Exact version of the APK. An app that has TypeScript in its APK also needs a
new APK to remove the last of it.

The app checks the origin once in each launch, after its first frame, and
runs an update from the next launch. It returns to the last release that
ran for 30 seconds, or to the one in the APK, at once if it cannot open
the update, and after two launches in a row that crash before their first
frame or within 30 seconds after it. Android 11 and later tell the app how
it ended, so memory pressure, a swipe from recents and a reinstall do not
count. On Android 10, a launch that ends before its first frame counts
whatever ended it.

A new APK starts with the release inside it and drops the updates that the
device took for the APK before. It then takes the published update like a
new install, unless the device had dropped it. A dropped update needs a
higher sequence to run again, also after a new APK. Before you build an
APK that is newer than the published update, set `targets_seq_floor` in
`delivery.json` to that update's sequence. The APK then refuses it and
every earlier one, and waits for a higher sequence.

### Update a picture

An iOS app or a standalone Mac app can replace a picture without changing
its name. Put a PNG in `assets/mark.png` and use the same file on the page
and in a menu. Use the exact `assets/mark.png` spelling in native menus
and tabs. Page images also accept `./assets/mark.png` or repeated slashes.

```contract
component App:
  state picked = false
  action pick:
    picked = true
  view:
    column:
      image "assets/mark.png" alt=""
      button "Open" popovertarget="more"
      column id="more" popover="auto" role="menu":
        button press=pick popovertarget="more" popovertargetaction="hide":
          image "assets/mark.png" alt=""
          text "Choose"
```

Replace the PNG and build the candidate. For [iOS](#sign-an-ios-update),
add `assets/mark.png` to the manifest's `assets`. Set `bytes` to the file's
length and `sha256` to its digest as an array of 32 bytes. Publish the
file at `blobs/<sha256>` using the digest in lowercase hexadecimal. For an
SVG, include the rasters the build produced, such as
`ExactImages/assets/mark.svg.png` and `ExactImages/assets/mark.svg.3x.png`.
On [Mac](#sign-a-mac-update), `exact push macos` includes the pictures
from the candidate app.

Run the publication check against the shipped build. If it names the
picture and a missing reader, ship a new binary with that reader first.
For a text change, keep the original picture beside the shipped plan.
With `--against`, both hosts compare the file with the archived copy
when the reader is missing. Mac publication leaves an identical file
out of the update. For a prepared iOS update, leave it out of `assets`
yourself.
For a tab icon such as `` `assets/tabs/${name}.png` ``, replacing
`assets/page.png` alone needs only the page reader. Replacing
`assets/tabs/home.png` needs the icon reader too. If a computed source
can name a local picture without an extension, the check looks at the
file’s first bytes. An address that always starts with `https://` needs
no local picture reader.

The running release supplies each picture it lists. Leave out a name
to use the file in the installed app. A failed read of a listed file
never falls back to an older picture.

Widgets and share extensions can run while the app is closed. They read
pictures from their installed bundles. Ship a new binary to replace one,
or bundle the alternatives up front and have the extension choose one
from its input.

### Values that an update cannot change

An iOS or Mac build writes the split widths, sheet stops, sheet sizes and
sheet options of a route into the app under the number of the route. On iOS, a
page that sets its own `detents` has them under its place in the app.
`linked_capabilities` names the digest of these settings, as
`host.ios.v1.routes#<sha256>` or `host.macos.v1.routes#<sha256>`. The
installed app refuses an update with other settings or numbers, with `route
settings, which only a new binary can change`, and keeps its current release.
Ship a new binary for an update that does one of these:

- changes, adds or removes such a setting
- adds or removes a route above a route that has one
- adds or removes an element above a page that sets its own `detents`

A new route below them, or a new text on a screen, needs no new binary.

In an app with worlds, the build also writes which world a `canvas` shows
under the place of the `canvas` in the app. The list names the digest as
`host.ios.v1.worlds:<name>#<sha256>` or `host.macos.v1.worlds:<name>#<sha256>`.
The installed app refuses an update that adds or removes an element above a
`canvas`, or shows another world in one, with `canvas worlds, which only a new
binary can change`. Ship a new binary for it.

A binary from a build that did not record these names refuses an update that
lists them, and a binary that has a name refuses one that leaves it out. Ship a
new binary once to update such an app.

An iOS or Mac build also records these `app.json` settings in
`linked_capabilities` under `exact.module.v1.`, even for an app without a
native module:

- the keys in `host.ios.infoPlist` for iOS, or `host.macos.infoPlist` for
  macOS
- each `protocol_handlers` entry, unless its scheme is `http` or `https` or it
  sets `distribution_only: true`
- on iOS, `"audio"` in `host.ios.backgroundModes`

The installed app refuses an update whose list has a setting that its own
build did not record. An update can keep or drop a recorded setting. To add or
change one, ship a new binary.

## Check one pair of updates

Use this workflow when a release operator has supplied all of the following.

- `delivery.json` is the exact copy from the intended iOS, Android, Mac
  or Linux build. Verify its provenance separately.
- `prior/update.json` contains signed recovery metadata. For a first update
  use a signed snapshot of the embedded generation.
- `next/manifest.json` contains the proposed bundle manifest. Each generation
  has its own `blobs/<sha256>` files. Mobile manifests include `evolution.json`.
  Mac manifests keep the shipped schema version and include `plan.bin`
  (or `origin.plan` for a local collection), `vectors.bin` and any `app.ibc`.
  For Mac style checks, run [`exact push macos --against`](#sign-a-mac-update) from source.
  Linux manifests list `app.exact` alone for next launch and also include
  the build's unchanged `evolution.json` for live updates.

```sh
exact push --check --bootstrap delivery.json --recovery prior/update.json \
  --candidate next/manifest.json --json
```

Save `result.comparison` as `comparison`. Review the manifest identified
by `result.manifest_sha256` and `result.manifest_bytes`. Use that digest
as `approved_sha256` with [exact sign](#sign-an-update). Bring the resulting
`next/update.json` back to the staging machine.

```sh
exact push --stage --bootstrap delivery.json --recovery prior/update.json \
  --candidate next/update.json --expect "$comparison" --out stage --json
```

After [renewing the root](#renew-the-root) more than once, add
`--keys ../private/notes/release` to both commands. They read `roots.json` there
to verify that the root in the app's own `delivery.json` follows the one in the
binary. Without it they warn that nothing leads there.

Use a fresh directory under an existing parent. Check the release identities
and the file receipts. The local result contains `stage/candidate.json` and
verified blobs. Neither command changes a live origin, verifies that a device
runs the named predecessor or tests recovery on hardware.

### Check expressions and style values for an iOS build

Keep the unsigned `.app`, its sibling `linked-expressions.json` and a
trusted copy of the release build receipt. Signing changes the executable
digest. For a Mac worker build, extract the unsigned app from its archive
or IPA and put the worker's top-level record beside the app.

Set `record_sha256` to the 64 hex digits in the build receipt's artifact
revision for `linked-expressions.json` (omit the `sha256:` prefix). For
a worker build, use `files["linked-expressions.json"].sha256` from the
verified `input.json`. Calculating the digest from the record you are
checking would let edits to the link record pass undetected.

To check a standalone view or an account collection before preparing an
update, run this in the directory with `app.contract`. Point to the
executable inside the archived app. Keep the bundled `delivery.json` beside the executable.

```sh
exact push ios --check --against "$record_sha256:App.app/App"
```

For example, build the [app with the condition and padding](#let-updates-use-new-expressions)
with `"expressions": "any"`. The new condition and safe-area inset pass
together. Try `padding-top="calc(33.333% + 8px)"` instead. The check names
the element and `padding-top` when the build lacks that calculation.

UIKit checks the plan first. If it refuses a style, the message gives the
first location it can identify. For example, build this app, then change
both margins to `margin-top="-33.333%"` and run the check again.

```contract
component App:
  view:
    column margin-top=24:
      text "Today" margin-top=24
```

The check names element 0. Fix that margin and run it again to see element 1.
In the JSON receipt, `ios_admission.status` is `refused`. The build comparisons
in `ios_kinds`, `ios_styles` and `ios_expressions` show `not checked`.

After those comparisons, the source check compares the app's requirements
with the bundled `delivery.json`. It refuses a missing capability even on an
older build. It also refuses changes to fixed tables, including removing the
last sheet detent, widget or Live Activity. Keep the installed definitions
or ship a new binary. A capability refusal preserves the results of the
three build comparisons.

Check the prepared files with the recovery plan before publication. This
step also checks bytecode grants that the source check cannot see. When
TypeScript supplies all the app sources, the check requires `app.ibc` and
verifies that it exports each function the plan calls. If the check names
a missing function, compile `app.ts` with the updated plan and include the
resulting `app.ibc` in the manifest. If the recovery release has no
`app.ibc`, the check takes the functions that its plan calls as part of
the installed binary. Use the bundled bootstrap, which can differ from
the source file.

For an app that mixes compiled code and TypeScript, both checks use the
build record to identify the functions in the binary. If the library
supplies `caption` and the plan calls `caption()` and `heading()`, the
script must export `heading`. A direct import from `exact:app` needs the
same name and types in the installed library. Changing that library
requires a new binary. If an older record omits the list of compiled
functions, `ios_compiled.status` reads `not checked` for a plan with app
calls. In a release set, `ios_compiled.routes` names the affected routes,
even when another comparison refuses the update. Test the signed update
on that build before publication.

```sh
exact push --check --ios-build "$record_sha256:App.app/App" \
  --bootstrap App.app/delivery.json --recovery prior/update.json \
  --candidate next/manifest.json --json
```

Both checks refuse a script that needs `exact:http` if the selected build
lacks the TypeScript HTTP transport.
Remove the request or ship a new build. For an older record that omits
this field, `ios_http.status` reads `not checked`. Test the signed update
on that build before publication.

Without `--ios-build`, the prepared check cannot compare transports. It checks
TypeScript exports for plans named `hello.plan` and `origin.plan` when
TypeScript supplies all the sources. It does not establish that a plan
named `origin.plan` has the collection format the app needs. Other
`.plan` files are refused. With `--ios-build`, use `hello.plan` for a
standalone view and `origin.plan` for an account collection. The account
check opens the envelope and compares the view, registry entries and
archive readers with those in the build. For example, an app that
formats decimal numbers may lack the file size formatter. Build with
`"expressions": "any"` to include it. Account views read style values
dynamically, but a first numeric text transition still needs the
`archive.numerals` reader. If an older record cannot establish support,
`ios_kinds.status` reads `not checked` and the message names the reader.

An installed app that loads TypeScript opens `app.ibc` from every update.
Removing the last call from your source does not change that. The app
quarantines an update without the file. Include the `app.ibc` of the
earlier release. Put it beside `app.contract` for the source check and
include it in the update manifest. Both checks require the file when the
record says the build loads TypeScript. Older records omit that fact.
For a script that keeps secrets, both checks require
`host.ios.v1.exact:secrets`. The source check reads the archived
`delivery.json` and the prepared check reads the manifest.

Run the check for each installed build. When the recorded keys match,
`result.ios_expressions.status` reads `checked` and `result.ios_styles.status`
reads `partial`. The check applies UIKit admission and compares generated
style cases and readers, including the ones that evaluate display and paint
conditions inside components and list rows.

For example, build this app with `"expressions": "any"`.

```contract
component App:
  state shown = true
  view:
    view display=(shown ? "block" : "none"):
      text "Today"
```

Move `display=(shown ? "block" : "none")` from the view to the text and run
the source check again. Both values are unchanged, but the text needs a
different reader. The check reports “The installed app cannot read Text
element 1, display at offset 11.” Keep the condition on the view or ship
a build that includes the text reader. Test the signed update on each
build through an isolated feed before rollout.

Pass the same option and bootstrap to `--stage`. For a local set, supply
the option to both `--check` and `--publish`. A missing key stops the
command before any route stages. Changing or dropping the record
invalidates approval. An unchanged publication retry acknowledges the
earlier check.

Use a version 2 record. A missing, mismatched or expression-only record
stops the command with `not checked`.

An older record can leave some style readers unknown. The check lists
each affected element, property and offset in `ios_styles.unrecorded`.
This alone does not block an update. A new store build records those
readers. For `--set`, each note names its route, even if a later route
fails the check.

Dynamic world products and separate Canvas archives have no fixed record.
A build with [`"expressions": "any"`](#let-updates-use-new-expressions)
records the instructions and functions of its evaluator and the kinds of
element, attribute, event, command and declaration that the app uses.
`result.ios_kinds` reports the kinds. A new expression passes unless a
later version of Exact added the function.
Omitting the option skips the check and leaves the receipt unchanged.

The check counts every missing expression use. For a style value or reader
key absent from the record, `ios_styles.missing_bindings` counts each
element and property pair once. The message gives the first failing offset
and the element when the plan identifies it. For builds with the length
reader, the check covers
[literal box lengths and fixed-point sums](#let-updates-use-new-expressions),
including a change from `padding-top=24` to
`padding-top="env(safe-area-inset-top)"`. Older records can lack this
reader even when the build accepts any expression.
A computed value such as `padding-top=(count > 0 ? "12px" : "8px")` can
still need a separate binding even when both lengths work on their own.

The check also catches a first `letter-spacing` without typography support,
a computed border width on an unlinked edge and changes to linked
keyframe stops. If the check reports `evaluator.body-unlinked` or
`style.value-unlinked`, ship a new binary or revert the edit. To avoid
the first report in later updates,
[build the new binary for any expression](#let-updates-use-new-expressions).
Such a build can report `plan.kind-unlinked` for a first `input` or `if`.
The installed app refuses the same kinds.

Coverage excludes animation playback, runtime results of open style
expressions, layout admission, native providers, imported modules,
`app.ibc` execution, origin collection writes, other builds and Android.
Full `plan_decoding` stays `pending`.

## Show the release in the app

On iOS, macOS and Android, a build that bundles `delivery.json` checks for
updates after the first frame and applies a staged release on the next
launch without an app command. On macOS it also
[checks while the app stays open](#sign-a-mac-update).

Before selecting an update, iOS checks the verified plan against the
installed engine. A standalone view checks `hello.plan`. An account app
checks the plan inside `origin.plan`. A refusal quarantines the release
and leaves the current page and the next launch unchanged. An app that
loads TypeScript also checks
`app.ibc` against the staged plan. It loads the module without network or
secret access and verifies each export that compiled code does not supply.
It never calls those functions during the check. A build that uses
vector drawings opens `vectors.bin` from the same release.

For example, changing a resource from `label()` to `heading()` requires a
matching export in `app.ts`. If the signed update still supplies only
`label`, the app quarantines that release and keeps its current selection.
Publish the corrected pair at a higher sequence. It takes effect on the
first launch after selection.

The launch check also covers releases selected by older builds. If the
host reads the plan and script but refuses to load them, it tries the
last good release on the same launch, then the embedded build. If the
selected release lacks a required `app.ibc`, the host runs the embedded
build on that launch. An origin collection has its own plan loader.
A canvas or worker checks its plan without starting its renderer.

On iOS and macOS, a Check Now button can call `deliveryCheck()` with the same
configuration. Read `checkStatus`, `staged` and the running `seq`
through `exactDelivery()`. A direct Mac app also checks on wake and
about every 15 minutes while open. To show a restart prompt without a
button, read just `staged`. It stays true if a later check fails.

```contract
type Update = { staged: bool }
component App:
  resource release = exactDelivery() as shape Update
  view:
    column:
      text "Updates"
      if release.staged:
        text "Restart to update"
```

On iOS, macOS, Android and Linux, `refusedReason` and `refusedSeq` tell the app
[why the device refused an update](../../modules/BUILTINS.md#read-the-apps-release).

Linux also supplies the version and build number. In live mode, a Linux
app can offer an update when `staged` is true and switch to it with
`deliveryActivate()`. That command has no effect on iOS, Android or
macOS. See [Read the app's release](../../modules/BUILTINS.md#read-the-apps-release)
for iOS, macOS and Linux examples.
