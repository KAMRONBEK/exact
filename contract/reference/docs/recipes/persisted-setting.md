# Recipe: a remembered setting

For a small setting such as a tip percentage or temperature unit, add
`persist` to a root `state`. On iOS, macOS, Android and the web, the app
reads the setting at launch and saves each change after it commits.
On Linux the setting resets at relaunch. Use an app data source if it must
survive there.

```contract
component App:
  state tipPercent = 18 persist
  state units = "C" persist
  action tip(p: number):
    tipPercent = p
  action unit(u: string):
    units = u
  view:
    column padding=16 gap=12:
      text "Tip" role="heading" aria-level=2
      row role="radiogroup" aria-label="Tip":
        for p in [15, 18, 20, 25] key=p:
          button role="radio" aria-checked=(tipPercent == p) press=tip(p) testId=`tip-${p}` flex=1:
            text `${p}%`
      text "Temperature" role="heading" aria-level=2
      row role="radiogroup" aria-label="Temperature":
        button role="radio" aria-checked=(units == "C") press=unit("C") testId="unit-c" flex=1:
          text "°C"
        button role="radio" aria-checked=(units == "F") press=unit("F") testId="unit-f" flex=1:
          text "°F"
```

The test, in `app.test.contract`. Each test starts from an empty store, as a
fresh install does; `reload` relaunches on the store the test has so far:

```contract-test
test "the settings survive a relaunch":
  tap "tip-20"
  tap "unit-f"
  reload
  expect state tipPercent == 20
  expect state units == "F"

test "a fresh install starts from the declared values":
  expect state tipPercent == 18
  expect state units == "C"
```

Run it with `exact test` (hostless, one fresh session per test). To drive it
interactively in a session, run `exact open /`, `exact press tip-20`, and
`exact show` (or `exact open web /` / `exact open ios /` against a host).

### Edit one setting from two places

Keep the setting in `App` and bind each switch to it. If a previous release
saved `readings`, keep the same app ID and root state name.

```contract
component App:
  state readings = false persist
  view:
    column:
      Options(bind=readings)
      Options(bind=readings)

component Options(shown: bool, setShown: action(bool)):
  bind shown = setShown
  view:
    input type="checkbox" switch checked=shown change=setShown aria-label="Show readings"
```

`bind shown = setShown` pairs the value with the action that edits it. Both
calls read the same choice. Move either call into a [sheet](edit-sheet.md)
or rename the two props and the saved key stays the same. Reopening the
sheet reads the latest choice, including edits made while it was closed.

For a [drawn switch on Android](grouped-form.md), keep the same binding
and use this button in the `Options` view.

```text
button role="switch" aria-checked=shown press=setShown(!shown):
  text (shown ? "Show readings: On" : "Show readings: Off")
```

The key belongs to the app's preferences and the root name `readings`.
Renaming that state is a storage migration. Without a migration, the new
name starts from its declared value. A child's private state lasts for
that instance, so `persist` there gives `type-persist-child`.

### Sharing or importing browser settings

By default the web uses `app.id` and the root name on the serving origin.
For a versioned key that stays stable across publications, add this entry
to `app.json` and keep its version unchanged.

```json
{"web_settings":{"version":1,"slots":{"readings":{}}}}
```

Listing a setting for the first time changes its key. To bring over the
default key from an earlier publication of `org.example.reader`, replace
the empty `readings` object with
`{"from":[{"key":"exact:persist:v1:org.example.reader:readings"}]}`.
Use your own app ID in the key. Two apps on the same origin can share
settings by declaring the same namespace, version and slot names.
Omit `namespace` to use the app's own ID.

```json
{
  "web_settings": {
    "namespace": "org.example.editor",
    "version": 1,
    "slots": {
      "maximum": { "from": [{ "key": "editor:renderScale", "path": ["max"] }] },
      "factor": { "from": [{ "key": "editor:renderScale", "path": ["factor"] }] }
    }
  }
}
```

Declare `state maximum = 1 persist` and `state factor = 1 persist` in the root component. An old JSON value `{"max":1,"factor":0.75}` initializes each setting independently. The slot's type checks each imported value. Omit the path to import a whole value, or use an empty slot declaration to start from its Contract initializer. The first valid import is kept separately from explicit choices, so a stale page or a later import cannot replace a user's choice for an unchanged slot. A version change starts new keys.

What to know:

- **The first frame.** A kept value of the state's type replaces the declared one.
  A missing value keeps the declared one, and so does a value of another shape
  (the state's type changed since it was kept); `logs` names that one.
- **Where.** The page's `localStorage` on the web, app preferences
  (`CFPreferences`) on Apple, private `SharedPreferences` (`exact.state`) on Android, and
  one file per state in `$XDG_DATA_HOME/exact/apps/<app.id>/settings` on Linux
  (`exact/dev/<app.id>/settings` under `exact dev linux`). Linux requires an
  `app.id` and state names of at most 250 bytes. Only the first open copy
  of an app saves. Linux apps with a `collection`, a `canvas` drawer,
  a game trial or signed updates start with the declared value on each
  launch.
- **Only small values.** A number, string, bool, string enum (`enum<"low", "high">`),
  a record of these, or an option or list of one. Give a list a maximum, because a
  larger value is not saved: each encoded value can take 256 KiB on iOS, Android, macOS
  and Linux, 65,536 UTF-16 code units on the web by default, or 16 KiB of UTF-8 JSON when
  declared in `web_settings.slots`. `persist` on a declared `enum` type is refused, also
  inside a record (`type-persist-type`). Keep the case as a string.
- **A changed record type.** A record is kept with its field names and types. After an
  update that adds, removes, renames, moves or retypes a field, the state starts from its
  declared value. Keep data that people cannot lose in a source.
- **A derive is never persisted.** Persist what it reads (`syntax-persist-derive`).
- **A choice of one value** is a `radiogroup` of radios, each `aria-checked` when it is
  the value: the platform's segmented control, the arrows moving it on the web. A
  `tablist` is for switching panels.
