# Contract: a guide for humans

Contract is the language you write an Exact app's screens in. A `.contract` file declares the data an app shows, the state it keeps, the actions that change that state, and the view each host draws. The compiler checks the whole file before anything runs, and each host, such as the web, iOS or Android, draws the view with its own controls.

This guide teaches the current syntax, Contract Slate v1, one topic at a time. Each chapter's examples compile with the compiler on `main`. [Your first component](#your-first-component) shows how to compile a file, and how to find which hosts run it. To look up the exact grammar of a form, or every tag, event and host command, see the [Contract language reference](contract-grammar.md).

- [Your first component](#your-first-component): a counter, and how to run it.
- [Files, indentation and literals](#files-indentation-and-literals): blocks, comments, imports and literal values.
- [Values and types](#values-and-types): records, enums, options and lists.
- [Expressions and functions](#expressions-and-functions): operators, `match`, `fn` and list methods.
- [State, derives and actions](#state-derives-and-actions): what an action reads and writes, and the limits on one evaluation.
- [Views and repeated content](#views-and-repeated-content): elements, conditions, loops, styles and events.
- [Components, providers and slots](#components-providers-and-slots): props, `provide` and `inject`, `store`, and `slot`.
- [Routes and overlays](#routes-and-overlays): screens, Back, redirects, sheets, alerts and menus.
- [Resources and mutations](#resources-and-mutations): HTTP sources, replies, build-time data and collections.
- [Time and localization](#time-and-localization): timers, the date and translated text.

The archived Exact 2 guide uses an older syntax, which the compiler refuses. For example, it refuses top-level `shape` declarations (`syntax-legacy-shape`, use `type` instead) and `and` (`syntax-legacy-boolean-op`, use `&&`).

## Your first component

A component describes what to display and how to react to input. In the [counter example](https://github.com/expo/exact/tree/main/apps/web-fixture/counter), each press adds one to the number on screen.

After you [install Exact](start.md#install-exact), open the `exact` folder you cloned. You'll find `apps`, `web` and `Cargo.toml` at its top level. The counter example has four files.

```text
apps/web-fixture/counter/
  app.json          App name and ID
  app.contract      Entry file with the two pages
  counter.contract  The Counter component
  slice.toml        Test steps for this example
```

Open `apps/web-fixture/counter/counter.contract`. The first line names the component. A colon at the end of a line starts a block. Indent each block two spaces more than the line that opens it.

```contract
component Counter:
  state count = 0
  action increment:
    count = count + 1
  view:
    column:
      text `${count}` testId="counter-value"
      button press=increment testId="counter-increment":
        text "Add one fold"
```

Three parts line up under `component Counter:`.

- `state count = 0` gives each counter its own number, starting at zero.
- `action increment:` defines an action that adds one to `count`.
- `view:` describes what you see. The `column` puts the number above the button. The text indented under `button` is its label.

`press=increment` connects the button to the action. Each press changes `count`, so the text containing `${count}` updates. The two `testId` values let tests find the number and the button.

Now open [app.contract](https://github.com/expo/exact/blob/main/apps/web-fixture/counter/app.contract). The first line, `use Counter from "./counter.contract"`, imports the component from the same folder. The app's root component, `App`, puts `Counter()` on the `/counter` page. At `/` it shows **A static page**.

### Try it

Run all commands from the top level of the `exact` folder. First build a local copy of `exact` and prepare a folder for the website.

```sh
cargo build --locked -p exact-cli --bin exact
mkdir -p target/site
```

Cargo puts the program in `target/debug/exact`. The option `-p exact-cli` selects the package, `--bin exact` selects the program and `--locked` keeps the dependency versions in `Cargo.lock`. For `mkdir`, `-p` creates any missing folders and leaves existing ones in place.

Next, build the web pages. To build them again after an edit, run the same command.

```sh
target/debug/exact --static-web build apps/web-fixture/counter --out target/site/counter --json > target/site/counter.json
```

- `--static-web build` turns the app in `apps/web-fixture/counter` into files a browser can load.
- `--out target/site/counter` names the folder for those files.
- `--json` prints a build report. The shell's `>` saves it as `target/site/counter.json` beside the folder.

Start the local server.

```sh
bun web/serve/serve.mjs --publication target/site/counter
```

Bun runs the server script `web/serve/serve.mjs`. The `--publication` option tells it which folder to serve. The server reads the matching `counter.json` to find the files. To serve the site from another folder, copy both there.

Open the address the server prints. You should see **A static page**. Change the path from `/` to `/counter`, for example `http://127.0.0.1:8765/counter`. Press **Add one fold** twice and watch the number go from **0** to **1** to **2**. Press Ctrl+C in the terminal to stop the server.

### Check a file without a host

A **host** is the part of Exact that displays a view and handles input on a platform. The web host runs in your browser. You can check the component's code without opening a browser or choosing a platform.

```sh
cargo build --locked -p contract
target/debug/contract build apps/web-fixture/counter/counter.contract --json
```

Here `-p contract` builds the Contract compiler. The second command compiles `counter.contract` on its own. With `--json`, the compiler prints a list of errors and warnings. For this file you should see an empty list (`[]`).

If you see an error or warning, run `exact explain` with its ID, as in `exact explain type-unknown-name`, or look it up in the [compiler diagnostic reference](../../@main/contract/reference/DIAGNOSTICS.md). `exact explain` also answers the command-line errors in the [diagnostics reference](../../@main/diag/REFERENCE.md). To look up a tag, try `target/debug/contract vocab button`.

### Check which hosts run a file

A file can compile and still use a feature a particular host doesn't support. To check the whole app for the web, give `exact check` the host name and the path to the app's entry file.

```sh
target/debug/exact check web apps/web-fixture/counter/app.contract
```

`web` selects the web host. Exact starts at `app.contract`, follows the import to `counter.contract` and reads the [app settings](#files-indentation-and-literals) in `app.json` beside them. Look for `app.contract (web): ok` in the output.

To check another host, replace `web` with `ios`, `android`, `macos`, `linux` or `windows`. Keep the same file path. The check runs without launching the app. Try the app on each platform you plan to ship to as well.

Without a host name, `exact check` checks the hosts that `app.json` names under `host`, and tells you which ones it left out. Name each host that the app is for, as in `"host": {"web": {}, "android": {}}`, and one command finds what any of them refuses.

`exact check` accepts [translated text](#translated-text) with `t` on every host. Native apps and live standalone web pages support switching languages with `setLocale`.

## Files, indentation and literals

An app is a folder with an `app.json` manifest and an `app.contract` entry file. The first `component` in `app.contract` is the root of the app. Other files hold more declarations, and the entry file imports them with `use`. The [app manifest reference](../../@main/contract/reference/APP-JSON.md) lists every top-level key of `app.json`. A minimal one for checking or building an app looks like this:

```json app.json
{
  "name": "Demo",
  "app": {
    "id": "dev.exact.demo",
    "name": "Demo"
  }
}
```

### Blocks and indentation

A line that ends with `:` opens a block. The lines of the block are indented two spaces more than its header. A component, its `view`, an `action`, an `if`, a `for` and an element with children are all blocks.

```contract
component Greeting:
  state name = "World"
  view:
    column(gap=8, padding=16):
      text("Hello")
      text(name, font-weight=700)
```

- Indent with spaces. A tab is refused (`syntax-tab-indent`).
- Inside `( )`, `[ ]` and `{ }`, indentation does not matter, so a long attribute list, record or `match` can span multiple lines.
- A line that ends with `+`, `-`, `*`, `/`, `&&`, `||`, `??`, `==`, `!=`, `<=` or `>=` continues on the next line.
- `exact fmt --canonical app.contract` rewrites a file in the canonical spelling: two-space indentation and a `:` after every block header.

### Comments and discarded lines

`//` starts a comment that runs to the end of the line. `/-` discards the declaration, attribute or view subtree that follows it, so you can turn off part of a view without deleting it.

```contract
// The app's root component.
component App:
  view:
    column(gap=8):
      text("Shown")
      /- text("Not shown while you work on it")
```

### Elements and attributes

An element is a tag, its content and its attributes. Contract accepts two spellings, and the formatter keeps the one you write:

- With parentheses: `text("Hello", font-weight=600)`. Inside the parentheses, a comma separates the items.
- With spaces: `text "Hello" font-weight=600`.

The first item without a name is the element's content: the text of a `text` or a `button`, or the source of an `image`. The other items are attributes, written `name=value`. A value can be any expression, such as `12`, `name`, `pending(items)` or `(dense ? 4 : 12)`. The parentheses are optional, but they show where a longer value ends.

### Literals

| Literal | Examples |
| --- | --- |
| Number | `12`, `1.5`, `-40` |
| Length or duration | `14px`, `1.5rem`, `100%`, `300ms`, `2s`, `45deg` |
| String | `"Hello"` |
| Template string | `` `${count} items` `` |
| Boolean | `true`, `false` |
| No value | `none` |
| List | `["a", "b"]`, `[]` |

A template string puts the value of each `${...}` expression into the text.

### Imports

A file can use only the names it declares and the names it imports. `use` names each import and the file it comes from.

```text parts.contract
type Station = {
  name: string,
  minutes: number,
}

component StationRow(station: Station):
  view:
    row(gap=8):
      text(station.name)
      text(`${station.minutes} min`)
```

```contract
use { Station, StationRow } from "./parts.contract"

component App:
  state stations = [
    Station(name="Palo Alto", minutes=4),
    Station(name="Menlo Park", minutes=9),
  ]
  view:
    column(gap=12, padding=16):
      for s in stations key=s.name:
        StationRow(station=s)
```

`use A, B from "./file.contract"` is the same import without braces. Import every name the file uses: a file that builds a `Station` without importing it is refused (`contract-use-missing`). `target/debug/contract fmt --uses app.contract` (on the `contract` binary) writes the missing names into the `use` line.

To call several functions of one file, give the file an alias: after `use * as fares from "./fares.contract"`, write `fares.total(trip)`. This covers functions, record constructors such as `fares.Trip(zone=2)`, and the operations of a package, such as `clip.writeText(text="Hello")` after `use * as clip from "@exact/clipboard"`. Import components, styles and type names by name.

Declare each [`source`](#resources-and-mutations) and `api` in `app.contract`. Every file calls them by name, as in `send done = shop.order(id)`, without a `use` line. A file cannot import from a file that imports it (`contract-use-cycle`), so put a type that `app.contract` and a component both use in a third file.

### Use another file on one platform

For a few lines, a condition is enough. In a view or an action, a build for another platform leaves out what stands under `if page.platform == "ios":`, with `page` from [`exactPage()`](../../@main/modules/BUILTINS.md). It keeps both sides of a condition that also needs a value of the running app, such as `page.platform == "ios" || busy`. [`exact why ios/platform`](../../@main/cli/REFERENCE.md#why) lists these conditions and names that value.

To reuse a condition, put it in a function that takes the page. You can import the function from another file, and it can call other functions:

```contract
type Page = { platform: string }

fn onApple(device: Page) -> bool = device.platform == "ios" || device.platform == "macos"

component App:
  resource page = exactPage() as shape Page
  view:
    column:
      if onApple(page):
        text "On an Apple device"
      text "Inbox"
```

A build for Android leaves out the first text. If the function also takes a value of the running app, the build keeps both sides, even when the function does not use that value.

A condition also decides which functions of [`app.ts`](typescript.md) a build needs. Here only iOS calls `lastBackup`:

```contract
type Page = { platform: string }

component Backup:
  resource label = lastBackup() as shape string
  view:
    text label

component App:
  resource page = exactPage() as shape Page
  view:
    column:
      if page.platform == "ios":
        Backup()
      text "Inbox"
```

A Linux or Windows build leaves out `lastBackup` and the package calls and secrets that only it uses, such as `setAppBadge()`, which a desktop refuses in `app.ts`. Import these calls by name: if one function that stays reads an `import * as` name, every call through that name counts. Name the functions of your own files too: after `import * as helpers from './helpers'`, every package call and secret in `app.ts` and its files counts. If nothing in `app.ts` is left, the app runs no script, and a Linux app takes [signed updates](platforms/linux.md#signed-updates) as one without `app.ts` does.

End a `use` line with `by platform` to give one platform its own version of a component or another declaration:

```text
use Hint from "./hint.contract" by platform

component App:
  view:
    column padding=16:
      Hint(name="Notes")
```

A build for iOS reads `hint.ios.contract` if it exists beside `hint.contract`. A build for a platform without its own file reads `hint.contract`.

- The name before `.contract` can end in `.ios`, `.macos`, `.android`, `.web`, `.linux`, `.windows` or `.tvos`. Use `exact check tvos` for an [Apple TV game](platforms/index.md).
- `hint.contract` must exist. `exact check` without a host reads it, so run `exact check ios app.contract` to check the iOS file.
- Declare the component with the same props, callbacks and slots in both files (`contract-use-interface`). A prop with a default in `hint.contract` needs a default in the platform's file too, and a `where` in the platform's file must accept every value that `hint.contract` accepts. The platform's file can add a prop that has a default.
- A `by platform` line loads only the chosen file and that file's own imports, so an iOS file can use a `local/` module that has no web version.
- The line can also name styles, functions, types, enums, data and keyframes. See [Give a platform its own styles](styles.md#give-a-platform-its-own-styles).

## Values and types

The basic types are `number`, `string` and `bool`. A number is a 64-bit floating-point value, as in JavaScript. Records, enums, options and lists are built from these types.

### Records

`type` declares a record and its fields. Call the type with named arguments to build a record. You can leave out a field that declares a default. `with { ... }` copies a record and replaces the named fields.

```contract
type Ticket = {
  id: string,
  title: string,
  points: number,
  done: bool = false,
}

component App:
  state ticket = Ticket(id="t1", title="Fix login", points=3)
  derive closed = ticket with { done: true }
  derive changed = closed != ticket
  view:
    column(gap=8):
      text(ticket.title)
      text(changed ? "Closing changes it" : "Already closed")
```

Here `ticket.done` is `false`. A field can declare a matching `bool`, finite `number` or `string` literal as its default. A string for an enum field must name one of its members. A list can default to `[]`. The same rules apply to optional fields, which can also default to `none`. For example, `points: number? = 3` gives an omitted field the value `some(3)`.

Constructors, JSON data files, source answers and bound collections use the default only when the field is missing. An explicit JSON `null` means `none` for `T?` and fails for `T`. The generated TypeScript answer type and JSON Schema allow omission. The resulting record always has the field. Adding a default leaves stored rows subject to the usual migration checks.

A field’s name is also its key in JSON. It can start with `$`, as in `type Reaction = { $type: string, subject: string }`, and you read it as `reaction.$type`. The names of states, parameters and types cannot, and neither can a field in a [native module](../../@main/modules/AUTHORING.md).

Two records are equal when every field is equal. A trailing comma after the last field is optional. The page shows `Fix login` and `Closing changes it` because `closed` and `ticket` differ in `done`.

### Enums

`enum` declares a value that is one of a fixed set of cases. A case can carry values. Write a case as `Name.Case`, and pass the values of a case in order.

```contract
enum Filter = All | Open | Done

enum Draft = Clean | Editing(text: string)

component App:
  state filter = Filter.Open
  state draft = Draft.Clean
  action edit(text: string):
    draft = Draft.Editing(text)
  action show(f: Filter):
    filter = f
  view:
    column(gap=8):
      match draft:
        Clean:
          text("Saved")
        Editing(text):
          text(text)
      input(input=edit, aria-label="Note")
      button("Show done", press=show(Filter.Done))
```

`match` reads the case and the values it carries. [Expressions and functions](#expressions-and-functions) shows `match` as an expression.

### Options

`T?` is a value of type `T` or no value. `none` is no value, and `some(x)` is the value `x`. Read an option with `??`, which gives a fallback for `none`, or with `match`.

```contract
type Person = {
  name: string,
  nickname: string?,
}

component App:
  state person = Person(name="Guest", nickname=none)
  derive called = person.nickname ?? person.name
  action nick(text: string):
    person = person with { nickname: some(text) }
  view:
    column(gap=8):
      text(`Hello, ${called}`)
      input(input=nick, aria-label="Nickname")
```

`x?.f` reads the field `f` of an optional record and gives an option, so `items.find(i => i.done)?.title ?? "None"` reads a title when a done item exists. If `f` is already optional, `x?.f` keeps its type. You can continue with `x?.f?.g`. The result is `none` if any step is missing.

### Lists

`T[]` is a list of `T`. `T[N]` is a list of at most `N` items, which the compiler uses to bound the work on that list (see [evaluation limits](#evaluation-limits)). Contract has no `xs[i]`: `xs.at(i)` gives an option, and `xs.at(-1)` is the last item. A list is a value, so a method returns a new list and never changes the list it reads.

Contract has no `const`. Write a list or another value that never changes as `data`, above the components:

```contract
data cities: string[] = ["Rome", "Oslo"]

component App:
  view:
    column:
      for city in cities key=city:
        text city
```

After `=` comes a [constant value](contract-grammar.md#data). For a calculated one, write a `fn` without parameters.

## Expressions and functions

### Operators

| Kind | Operators |
| --- | --- |
| Arithmetic | `+`, `-`, `*`, `/`, `%`, unary `-` |
| Comparison | `==`, `!=`, `<`, `<=`, `>`, `>=` |
| Logic | `&&`, `\|\|`, `!` |
| Choice | `cond ? a : b` |
| Option | `x ?? fallback`, `x?.field` |
| Resource or mutation status | `x is Ok`, `x is Pending`, `x is Failed`, `x is Idle` |

`+` also joins strings. Strings compare in UTF-16 code-unit order, as on the web.

### match

`match` chooses by an enum case, an option, a string or the state of a resource or mutation. As a statement or a view node, each case is a block. As an expression, write its cases in braces (`match s { case Small => "S", ... }`). Where the `match` ends the line, as in `derive label = match s:`, you can also indent the cases below it (`Small: "S"`).

```contract
enum Size = Small | Medium | Large

fn label(s: Size) -> string = match s {
  case Small => "S",
  case Medium => "M",
  case Large => "L",
}

component App:
  state size = Size.Medium
  view:
    text(label(size))
```

Since `size` never changes, the web compiler writes `M` directly into the HTML.

### Functions

`fn` declares a pure function at the top of a file: its parameters and its result have types, and it reads nothing else. A one-line body follows `=`. A longer body is a block of `let` lines with the result on its last line.

```contract
fn price(cents: number) -> string:
  let dollars = floor(cents / 100)
  let rest = cents % 100
  `$${dollars}.${rest < 10 ? "0" : ""}${rest}`

fn twice(n: number) -> number = n * 2

component App:
  state cents = 1250
  view:
    column:
      text(price(cents))
      text(price(twice(cents)))
```

The two labels show `$12.50` and `$25.00`. On the web, `floor`, `ceil`, `round`, `max`, `min` and `toFixed` also work when the number changes.

For a distance, write `sqrt(x * x + y * y)`. To place a point on a circle, use `cx + r * cos(angle)` and `cy + r * sin(angle)` with the angle in radians. To recover the angle from a gesture, write `atan2(dy, dx)`. The vertical distance comes first.

Use `cbrt(x)` for a real cube root, including when `x` is negative. Use `pow(x, y)` for other powers, `exp(-rate * time)` for exponential decay and `log(x)` for a natural logarithm. These functions work in a package’s `fn` and in a live `derive`. The web prints the same digits as the native hosts, including after a state change.

A `fn` can call other `fn`s, up to 32 deep. Every call counts the steps of the body it calls, and all the calls from one expression can count 32,768 steps. Past a limit, the error names the chain of calls and the three `fn`s with the most steps. To stay below it, give a value that several places read its own `derive`, or move a long calculation to `app.ts` behind a `resource`.

A web page can write a long `fn` once and call it when that takes fewer bytes. Pages that use only simple scalar state and expressions that count list steps for paged resources keep the body at each call.

A native build writes a `fn` out in each style that calls it. When those copies differ only in the values you pass, the app stores the code once and the values of each call. It does this for code of at least 1 KiB, in an app with at least 64 KiB of compiled code, if that makes the app 32 KiB or more smaller. In a large app, call one `fn` with different values, as these two boxes do, instead of writing a similar `fn` for each:

```contract
fn ring(score: number, silver: number, gold: number) -> number:
  let base = score >= silver ? 2 : 1
  score >= gold ? base + 2 : base

component App:
  state score = 60
  action add:
    score = score + 20
  view:
    column gap=8:
      button "Add 20" press=add
      box width=80 height=40 border-color="gray" border-width=ring(score, 50, 90)
      box width=80 height=40 border-color="gray" border-width=ring(score, 70, 120)
```

The first border starts at 2 and the second at 1. After two presses they are 4 and 2. The same holds for long actions, derives, component arguments and the rows that an action writes to a `collection`.

To check a function each time the app compiles, add an [assertion](testing.md#check-values-when-the-app-compiles).

### Lists and strings

Lists and strings have a `length` property (`xs.length`) and methods with the web's names: `map`, `filter`, `find`, `some`, `every`, `concat`, `slice`, `join`, `includes`, `indexOf`, `at`, `isEmpty`, `toLowerCase`, `toUpperCase`, `normalize`, `startsWith`, `endsWith`, `trim`, `split` and `replaceAll`. A callback is written `x => expr`.

`slice` counts UTF-16 code units, so `word.slice(0, 1)` can separate a letter from its accent or break an emoji. To take the first characters as people see them, write `firstGraphemes(word, 1)`.

```contract
type Item = {
  name: string,
  cents: number,
}

component App:
  state items: Item[64] = [
    Item(name="Milk", cents=349),
    Item(name="Bread", cents=1200),
  ]
  state query = ""
  derive shown = items.filter(i => i.name.toLowerCase().includes(query.toLowerCase()))
  derive cheap = items.some(i => i.cents < 500)
  derive names = items.map(i => i.name).join(", ")
  action search(text: string):
    query = text
  view:
    column(gap=8):
      input(value=query, input=search, aria-label="Search")
      for i in shown key=i.name:
        text(i.name)
      text(names)
      text(cheap ? "Something is under $5" : "Nothing is under $5")
```

Contract has no `sort`, `reduce` or `parseInt`. `sortBy(xs, x => key)` sorts by a key, and `contract vocab <name>` tells you what to use for a name that Contract does not have. `contract vocab --all` lists every function, and [Contract function rules](../../@main/contract/reference/docs/contract-grammar.md) gives each one's result and an example.

## State, derives and actions

A component's data has three kinds of name:

- `state` is a value that the component keeps and that actions change.
- `derive` is a value computed from other values. It changes when they change, and nothing can assign it (`type-assign-not-state`).
- An `action` changes state. A press, a key, a timer or a reply calls it.

### Actions read the state before the action

Every read in an action sees the state as it was when the action started, and every write takes effect when the action ends. So the compiler refuses a read of a state after the action writes it (`analyze-read-after-assign`). Write the assignments, and the calls of actions that assign, at the end of the action. Use `let` for a new value that other lines need. When an action that this one calls reads the state, pass it the value as an argument.

```contract
component App:
  state count = 0
  state history: number[32] = []
  action add(n: number):
    if n <= 0:
      count = 0
    elif n > 100:
      count = 100
    else:
      let next = count + n
      count = next
      history = history.concat([next]).slice(-31)
  action reset:
    add(0)
  view:
    column(gap=8):
      text(`${count}`)
      button("Add one", press=add(1))
      button("Reset", press=reset)
```

- `let` names a value. It cannot be assigned again (`type-let-reassign`), and each branch of an `if` has its own `let` names.
- An action can call another action, as `reset` calls `add`. No action can call itself, directly or through others (`syntax-call-cycle`).
- An action that calls others holds at most 1,024 statements, with a copy of each action that it calls (`syntax-call-size`). A call to an action of 16 or more statements and parameters that only writes state is not copied and counts as one statement, so 100 cases can each call the same large action. The called action is still copied if it leads a chain of more than eight actions, if one of its parameters or a state can hold a keyboard, mouse, pointer or focus event, if a component used with `key=`, or with a task in a repeated row, calls its own action, or if the app has a synced collection. The compiler reads every copy, so the actions with calls that expand past 1,024 statements can expand to 16,384 together, and each use of a component counts its actions again.
- `if`, `elif`, `else` and `match` choose which statements run.

### Keep a setting across launches

Add `persist` to a state to keep its value across launches on [hosts that save settings](data.md#save-a-small-value). Only the root component's state can persist (`type-persist-child`). Use a number, a string, a bool, a record, or an option or list of these (`type-persist-type`). [Saved records read their fields by name](data.md#save-a-small-value), so reordered fields keep their values and removed fields are ignored. The whole state starts from its declared value if the saved value does not fit the new type, for example when a number field becomes a string, or when a new field has no default and is not an option or a list. [`forget units`](data.md#save-a-small-value) in an action removes the saved value.

```contract
component App:
  state units = "C" persist
  action use(u: string):
    units = u
  view:
    row(gap=8):
      button("Celsius", press=use("C"))
      button("Fahrenheit", press=use("F"))
      text(`Showing °${units}`)
```

### Evaluation limits

One evaluation, such as one action or the update of one derive, may take at most 65,536 list steps. Past that, iOS, macOS, Android, Linux and Windows refuse the update and the page keeps what it showed, or a text that needed the value is left empty. If the update came from a reply, `failed(x)` becomes true for that resource, although the network worked, and `exact test` warns with the derive or list and its line. A development page on the web refuses it too and prints `IterationLimit` in the browser console. `exact dev ios` shows the reason over the page until the next update, and `exact dev macos` prints it. A published web page usually finishes the work and only gets slow.

Steps multiply when a list is read for each item of another. `items.filter(i => items.some(j => j.id == i.id))` passes the limit at 181 items, and so does a lookup in a list of ids, `items.filter(i => !gone.includes(i.id))`, at 256 items and as many ids when none is found. A search in a text takes no list steps, so look the ids up in one text, with a mark around each:

```contract
type Item = { id: string, replaces: string }

fn without(items: Item[], gone: string) -> Item[] = items.filter(i => !gone.includes(`|${i.id}|`))

component Changes:
  state items: Item[2000] = []
  derive current = without(items, `|${items.map(i => i.replaces).join("|")}|`)
  view:
    text `${current.length}`
```

A component's derive that is read inside such a function is charged again for each item:

```contract
fn among(terms: string[], text: string) -> string[] = terms.filter(t => text.includes(t))

component App:
  view:
    Glossary(rows=["a blue house"], terms=["blue", "red"])

component Glossary(rows: string[], terms: string[]):
  derive whole = rows.join(" ")
  // `terms.filter(t => whole.includes(t))` would charge the steps of `whole` for each term.
  derive found = among(terms, whole)
  view:
    text `${found.length}`
```

The compiler warns (`lower-termination-bound`) when it cannot prove that a derive or an action stays within the limit, for example when a state list has no maximum length. The warning says at about how many rows the page can stop, or how many list steps the worst case takes, and names a derive that is charged for each item. A component's derive is also charged once for each time that one expression reads it, as in `${total} ${total == 1 ? "label" : "labels"}`. Pass that derive's value as an argument of a `fn`, or cap the list. To cap it, give the state a bounded type, as in `state items: Item[256] = []`, or limit the list with `slice` before you iterate over it. `exact check` gives one warning for each such input, with every place it reaches, so one edit can clear many of them. An `outlet` keeps every visit, and no edit can limit that, so only [`exact verify`](testing.md#walk-the-app-with-exact-verify) lists it. `split` can make a piece of each character, so give its text an end too, as in `text.slice(0, 1024).split(" ")`. When the text is split once for each row, the warning gives an end that fits the rows. For a table that a person pastes, end the text, the rows and each row:

```contract
// Spreadsheets on Windows end a line with a carriage return and a newline.
fn cells(pasted: string) -> string[][] =
  pasted.slice(0, 20000).replaceAll("\u000d\n", "\n").split("\n").slice(0, 200).map(row => row.slice(0, 200).split("\t").slice(0, 12))

component App:
  state pasted = ""
  derive table = cells(pasted)
  view:
    column:
      textarea aria-label="Paste a table" bind=pasted
      text `${table.length}`
```

At run time, a derive that reads another derive nests one level, and the nesting stops at 64 levels.

## Views and repeated content

The root component's `view` holds exactly one element (`lower-one-root`). Put more than one element in a `column` (top to bottom) or a `row` (side by side).

### Let one piece give up space

When a title and a count share a row, let the title shrink first. Put a one-column grid inside the title component so the caller can wrap it in plain rows without setting `min-width=0` on each one.

```contract
component App:
  view:
    row width="15rem":
      row:
        Yielding(title="A long title that must give up space to a count")
      text "1234"

component Yielding(title: string):
  view:
    view display="grid" grid-template-columns="minmax(0, max-content)":
      text title white-space="nowrap" overflow="hidden" text-overflow="ellipsis"
```

`max-content` gives a short title its natural width. The zero minimum lets a long title shrink to fit beside the count. The digits stay together, so the count keeps its full width.

To center a question between unequal groups of buttons, let each outer column grow from the full width of its buttons. Keep the right row in place when Listen disappears. Only the button goes inside the condition.

```contract
component App:
  state question = "Which of these did you mean?"
  state showListen = true
  view:
    view width=320 display="grid" grid-template-columns="minmax(max-content, 1fr) minmax(0, max-content) minmax(max-content, 1fr)" align-items="center" gap=4:
      row:
        button "Archive" press=archive
      text question white-space="nowrap" overflow="hidden" text-overflow="ellipsis"
      row justify-content="flex-end" gap=4:
        if showListen:
          button "Listen" press=listen
        button "More" press=more
  action archive:
    question = "Archived"
  action listen:
    question = "Playing"
  action more:
    showListen = !showListen
```

The two `1fr` columns take equal widths while both groups fit. When one group needs more room, the question shifts toward the smaller group. Only when both groups reach their minimum widths does the middle column shrink.

In a 320-point row where the groups need 60 and 100 points including gaps, a 100-point question starts at 110. A 150-point question starts at 70. A longer question gets up to 160 points before the ellipsis appears.

For a scrolling list above a footer, set `display="grid" grid-template-rows="minmax(0, 1fr) max-content"` on the parent with a fixed height. Put `scroll min-height=0` and the footer directly inside it. The footer takes its natural height and the list gets the rest.

### Conditions and loops

- `if`, `elif` and `else` show one branch.
- `for x in xs key=k` repeats its block for each item. The key names each item, so a row keeps its own state when the list changes order. An `empty:` block after the loop shows when the list has no items.
- `let` in a view names a value for the lines after it in the same block. A component there can take it as a prop and read it in its requests, its tasks and the actions that its replies run, as in `let total = price * count` before `Order(total=total)`.
- `match` shows the block for one case.
- A component under `if` or `match` keeps its `state` while its arm stays shown, even when its props change to another item. To start it again for each item, give the call a key: `Card(id=selected) key=selected`. The [note editor](#start-a-component-again-for-each-record) uses one key for its draft, read and hint timer.

```contract
type Task = {
  id: string,
  title: string,
  done: bool,
}

component App:
  state tasks: Task[64] = [
    Task(id="a", title="Write tests", done=false),
    Task(id="b", title="Ship", done=true),
  ]
  action toggle(id: string, done: bool):
    tasks = tasks.map(t => t.id == id ? t with { done: done } : t)
  view:
    column(gap=12, padding=16):
      let open = tasks.filter(t => !t.done)
      text("Tasks", role="heading", aria-level=1)
      if open.length == 0:
        text("All done")
      elif open.length == 1:
        text("One task left")
      else:
        text(`${open.length} tasks left`)
      for t in tasks key=t.id:
        row(gap=8):
          input(type="checkbox", checked=t.done, change=toggle(t.id), aria-label=t.title)
          text(t.title)
      empty:
        text("No tasks yet")
```

### Events

An event attribute names the action to call: `press=save` on a button, `input=edit` on a field. The values you write in the call come first, and the event's own value comes after them. In the example above, `change=toggle(t.id)` calls `toggle` with the task's ID and then the checkbox's new `checked` value, so `toggle` takes `(id: string, done: bool)`. A text field gives a `string`, a checkbox or a switch a `bool`, a range input a `number`, and `press` and `submit` give nothing. When the parameters do not match, the compiler says which ones the event passes (`analyze-handler-arity`).

[Interactions across hosts](interactions.md) lists the controls each host draws and the events it sends.

### Styles

An element takes its style properties as attributes with CSS names, such as `padding=12` or `font-weight=700`. `style` declares a named set of properties at the top of a file, and `style=[...]` applies one or more of them. A property written on the element replaces the same property from a style.

```contract
style Card:
  padding=12
  border-radius=8
  background-color="-exact-secondary-background"

style Faded = Card with:
  opacity=0.6

style tone(urgent: bool):
  color=(urgent ? "-exact-system-red" : "-exact-label")

component App:
  state urgent = true
  view:
    column(gap=8, padding=16):
      column(style=[Card]):
        text("Due today", style=[tone(urgent)])
      column(style=[Faded]):
        text("Done yesterday")
```

- `style B = A with:` starts from `A` and adds or replaces properties.
- A style with parameters, such as `tone(urgent: bool)`, computes its values.
- `-exact-label`, `-exact-secondary-background` and `-exact-system-red` are color roles: each host draws its own color for the role, in light and dark mode. A fixed hex color stays the same in dark mode, so the compiler warns about it (`lower-colour-one-scheme`), also as `light-dark(white, white)`. To keep one color on purpose, [mark a token `scheme=fixed`](forma.md#tokens) in `app.forma` and write its name.

[Styles, fonts and icons](styles.md) covers style states, parts, fonts and symbols on each host. [Elements and styles](../../@main/web/ELEMENTS-AND-STYLES.md) lists the tags, attributes and styles that the web compiler accepts.

### Long lists

`list virtualized=true` creates rows in and around the visible area. Limit its height with `height`, `max-height` or `flex` (`lower-collection-unbounded`). `height="auto"` and `height="max-content"` follow the content and don't count as a limit, so give the list one such as `height=400`. In a [`scroll document`](navigation.md#going-back) the window is the limit: write `display="block" max-height="none"`, and the list keeps the rows near the window. Give it one direct `for` (`lower-collection-template`). Include a header or a loading row in the collection. Before a row is drawn, the list takes its height from the numeric `height`, `min-height` and `max-height` of the element under the `for`. When the content decides the height, write a typical one as `estimated-item-height`, which the list uses instead. A list that reads a declared collection always needs it written.

On the web, iOS, macOS, Android, Linux and Windows, a vertical list with `height` and `listStyle="none"` can also hold one empty `view` before the loop, one after it, or both. On hosts that [send intersection events](interactions.md), `view height=1 intersect=edgeSeen` calls `edgeSeen` when the mark enters or leaves the viewport. Give the view a positive numeric height. It also accepts `testId` and `background-color`. On native hosts use literal values for both attributes. Keep the view outside any `if`. Leave `class`, `direction`, `display`, `keep-mounted`, `role`, snapping, selection, refresh and reordering off the list.

These views scroll with the rows and count toward the content height. Only rows get item numbers and keys. A jump to the first row passes the leading view. The ends for `reachstart`, `reachend`, `scroll-start="end"` and `scrollFollowEnd` include both views. On the terminal, leave the views out and use `reachstart` or `reachend` on the list to load rows.

`max-height="none"` makes a list scroll with the window, which only the web does. A build for another host refuses it, so write a height for the list there.

Start with one page of rows so there is a last row to scroll to. Here `range(24)` gives the numbers 0 through 23. As you scroll near the end, `reachend=more` calls `more` to append the next 24 numbers, up to 1,000 rows.

```contract
component App:
  state rows: number[1000] = range(24)
  action more:
    rows = rows.concat(range(24).map(i => rows.length + i)).slice(0, 1000)
  view:
    list(virtualized=true, height=400, reachend=more):
      for r in rows key=r:
        row(height=48):
          text(`Row ${r}`)
```

On a page with a list, read a changing value only where you show it. Here the clock reads `ticks` above the grouped list. On each tick the engine updates that text and skips the bindings of all 240 rows. If each row shows the time too, each row needs an update.

```contract
routes nav:
  home "/"
  notfound render=build

component App:
  state ticks = 0
  action tick:
    ticks = ticks + 1
  task clock when true key=ticks:
    after(1000, tick)
  view:
    main:
      for e in stack(nav) key=e.id:
        column position="absolute" inset=0:
          text `Updated ${ticks}s ago` testId="clock"
          list height=400 listStyle="inset-grouped":
            for g in range(40) key=g:
              section:
                header:
                  text `Group ${g}`
                for r in range(6) key=r:
                  text `Item ${r}` testId=`item-${g}-${r}`
```

## Components, providers and slots

A component that another component uses is a child component. Its parameters (props) follow its name, and each use passes them by name. A parameter can have a default value. A parameter of type `action(T)` lets the child call an action of its parent. Give it the default `noop` if a use can leave it out.

```contract
type Contact = {
  id: string,
  name: string,
  starred: bool,
}

component App:
  state contacts: Contact[64] = [
    Contact(id="1", name="Home", starred=false),
    Contact(id="2", name="Work", starred=true),
  ]
  action star(id: string):
    contacts = contacts.map(c => c.id == id ? c with { starred: !c.starred } : c)
  view:
    column(gap=8, padding=16):
      for c in contacts key=c.id:
        ContactRow(contact=c, toggle=star)

component ContactRow(contact: Contact, toggle: action(string), compact: bool = false):
  state expanded = false
  action flip:
    expanded = !expanded
  view:
    column(gap=4):
      row(gap=8):
        text(contact.name)
        button(contact.starred ? "Unstar" : "Star", press=toggle(contact.id))
        button(expanded ? "Less" : "More", press=flip)
      if expanded && !compact:
        text(`ID ${contact.id}`)
```

- A `props:` block inside the component is the other spelling of the same parameters.
- A component that declares `style: sizing?` lets each use set its size: `Title(value=name, style=[Grow])`. See [Size a component where it is used](styles.md#size-a-component-where-it-is-used).
- A child can have its own `state`, `derive` and `action`. Under a `for`, each row has its own copy, which stays with the row's key when the list changes order and goes away with the row.
- To show one card at a time, write `Card(id=selected, title=title) key=selected`. Editing the title keeps the child's state and the deadline of a `mount` task. Changing `selected` starts the whole subtree afresh, even when you return to a previous card. Use a string, finite number or Boolean for the key.

You can supply arguments when you pass an action. In `Timeout(onDone=reset([], none))`, the parent supplies both arguments, so the child calls `onDone()`. Declare the types on `reset` so the compiler knows what the empty list and option can hold. This works whether a button or a task calls the child's action.

After five seconds the timer clears the tags and the note. Pressing “Restart timer” before then changes the key, cancels the old timer and starts another five-second timer.

```contract
component App:
  state revision = 0
  state tags = ["work"]
  state note = some("Call back")
  action restart:
    revision = revision + 1
  action reset(items: string[], message: string?):
    tags = items
    note = message
  view:
    column:
      text `Tags: ${tags.length}, ${note ?? "no note"}`
      button "Restart timer" press=restart
      Timeout(onDone=reset([], none)) key=revision

component Timeout(onDone: action()):
  state fired = false
  task clear mount:
    after(5000, finish)
  action finish:
    fired = true
    onDone()
  view:
    text (fired ? "Cleared" : "Waiting")
```

An action can pass a prop to another action in the same component. Each pad reads its own `gain`. Press the first button and its label changes to 6. The second stays at 0 until you press it, then shows 15.

```contract
component App:
  view:
    column:
      Pad(gain=2, tag="left")
      Pad(gain=5, tag="right")

component Pad(gain: number, tag: string):
  state n = 0
  action move(v0: number):
    n = v0
  action run:
    move(3 * gain)
  view:
    button `${n}` press=run testId=tag
```

An action declared in a component reads the props of the use that received the event. Both buttons here share one action. Pressing **Inbox** scrolls only the first box.

```contract
component App:
  view:
    column gap=12:
      Jump(label="Inbox", target="inbox-end")
      scroll height=72:
        text "Inbox" height=120
        text "Last message" id="inbox-end"
      Jump(label="Sent", target="sent-end")
      scroll height=72:
        text "Sent" height=120
        text "Last reply" id="sent-end"

component Jump(label: string, target: string):
  action go:
    scrollIntoView(target, block="end")
  view:
    button label press=go appearance="none"
```

The same rule applies to `copyText`, `showPopover` and `hidePopover`. A local handler can call `preventDefault()` or `stopPropagation()` for its own event. A component with a literal `role="status"` can share outside a header.

On iOS, pass the popover ID and any source ID as literals directly to the component that opens or hides the popover. Give the source its ID outside the component. You can also use a local constant such as `derive panel = "menu-one"` with `showPopover(panel)`. A native build then copies the component at each use so it can resolve the ID. iOS still refuses a template built from a prop or an ID forwarded through a wrapper.

A native build also keeps a copy per use when a component with one of these commands or a `status` holds a popover, a control that opens one such as `popovertarget`, or an element that a popover can stand beside. The same applies when the caller supplies that element as slot content.

### provide and inject

`provide` makes a value available to every component in the providing component's view, without a prop at each use. A component reads it with `inject` and its type. Repeat a list's maximum there, as in `rows: Row[50]`. With `rows: Row[]` the component's actions read a list without a limit, which [`lower-termination-bound`](../../@main/diag/REFERENCE.md#lower-termination-bound) warns about. The nearest providing component wins.

```contract
component App:
  state dense = true
  provide:
    dense
  view:
    column:
      Label(text="First")
      Label(text="Second")

component Label(text: string):
  inject:
    dense: bool
  view:
    text(text, padding=(dense ? 4 : 12))
```

A bare name, as `dense` here, provides the value of that name. `name = expr` provides a computed value, and an action can be provided too.

To keep a feature’s bindings beside its state and actions, put a `provide:` section in a [members file](contract-grammar.md#components-and-actions). Here `App` supplies the label and lists the file that supplies the counter.

```text app.contract
component App:
  members "./counter.contract"
  provide:
    label = "Orders"
  view:
    Counter()

component Counter:
  inject:
    label: string
    count: number
    add: action
  view:
    button `${label} ${count}` press=add
```

```text counter.contract
members App:
  state count = 0
  action add:
    count = count + 1
  provide:
    count
    add
```

Pressing **Orders 0** changes it to **Orders 1**. `App` owns the state and action. Moving a binding between files leaves the owner and any resource it refreshes unchanged.

Each file can have one `provide:` section for the component. Give each binding a unique name across those sections. A binding can read members from any of the component’s files. Import any other names it uses in the file where you write the binding.

To provide several related values under one name, put them in a record. Each component reads the fields it needs:

```contract
type Colors = { text: string, accent: string }
type Theme = { colors: Colors, gap: number }

component App:
  state dark = false
  view:
    Themed(dark=dark)

component Themed(dark: bool):
  provide:
    theme = Theme(
      colors=Colors(text=(dark ? "#ffffff" : "#111111"), accent="#0a84ff"),
      gap=(dark ? 12 : 8)
    )
  view:
    column:
      Label(text="First")
      Label(text="Second")

component Label(text: string):
  inject:
    theme: Theme
  view:
    text(text, color=theme.colors.text, padding=theme.gap)
```

The compiler keeps one copy of the record for all the components that read it, so this takes about as much memory as providing each value by itself.

A component can change a field for its descendants while keeping the other fields. Here the label shows `Ready!` and the original subtitle. Changing `title` updates the label.

```contract
type Row = { title: string, subtitle: string }

component App:
  state title = "Ready"
  view:
    Emphasis(row=Row(title=title, subtitle="Today"))

component Emphasis(row: Row):
  provide:
    entry = row with { title: row.title + "!" }
  view:
    Label()

component Label:
  inject:
    entry: Row
  view:
    column:
      text(entry.title)
      text(entry.subtitle)
```

If several providers update the record in turn, each can also choose between two records. Put the condition or the `match` around the whole record. The compiler then evaluates `row` once for the fields that read it, and only in the arm that the condition takes. A separate `derive` for a field costs nothing extra:

```contract
type Row = { title: string, subtitle: string }

component App:
  state title = "Ready"
  state urgent = true
  view:
    Urgent(row=Row(title=title, subtitle="Today"), urgent=urgent)

component Urgent(row: Row, urgent: bool):
  derive title = row.title + "!"
  provide:
    entry = urgent ? Row(title=title, subtitle=row.subtitle) : row
  view:
    Label()

component Label:
  inject:
    entry: Row
  view:
    column:
      text(entry.title)
      text(entry.subtitle)
```

With a condition in each field, as in `Row(title=(urgent ? row.title : ""), subtitle=(urgent ? row.subtitle : ""))`, every field takes its own copy of `row`. One such provider is fine. In a long chain the copies multiply, and the build stops with [`compile-budget`](../../@main/diag/REFERENCE.md#compile-budget), which lists the values of the chain.

Write `dense: bool = false` under `inject:` to give `Label` 12 points of padding when no ancestor provides `dense`. This also works in a standalone preview. A supplied value always wins, including `false` or, for an optional type, `none`.

Defaults can read only file-level names, just like prop defaults. The compiler checks the default even if every use has a provider. Without a default, every use needs a provider. Injected actions take no default.

### Keep one feature in a store

A `store` declares the state, derived values, resources, mutations, actions and tasks of one feature in one place. A component that owns one writes `store basket = Basket("Ada")`. Provide and inject it whole, by its name, and read its members with a dot. The type of each comes from the store.

Only the store's own actions change it. Write an action for each change, such as `write` here, and call it from a component. A field takes `value=basket.note` and `input=basket.write`, because `bind=basket.note` is refused, as is an assignment or a `send` outside the store.

A store in the root lasts as long as the app. Every screen uses the same one:

```contract
store Basket(owner: string):
  state dishes: string[20] = []
  state note = ""
  derive title = `${owner}: ${dishes.length}`
  action add(dish: string):
    dishes = dishes.append(dish)
  action write(value: string):
    note = value

routes nav:
  menu "/" Menu
  order "/order" Order

component App:
  store basket = Basket("Ada")
  provide:
    basket
  view:
    main:
      text basket.title
      outlet

component Menu:
  inject:
    basket: Basket
  view:
    column:
      button "Add soup" press=basket.add("Soup")
      link "Order" href=path("order")

component Order:
  inject:
    basket: Basket
  view:
    input value=basket.note input=basket.write aria-label="Note for the kitchen"

preview "Kitchen note":
  provide:
    basket = Basket("Guest")
  Order()
```

To preview a component that only reads the store, make an instance under the preview’s `provide:`. Here `Order` gets a basket of its own, including the `write` action. The preview adds nothing to the app’s plan.

In a test file, a property can name a member of a store that the root owns. For example, this property checks that editing the note leaves the dishes alone.

```text
after "basket.write" "Only the note changes"
  only writes basket.note
```

A store on a route's screen lasts as long as the visit. Each visit has its own, and Back shows it as it was. Its arguments can read the route's parameters:

```contract
source getNote(id: string) -> string:
  url "https://notes.example/{id}"
source backup(id: string) -> string:
  url "https://notes.example/backup/{id}"
source putNote(id: string, text: string) -> string:
  method "POST"
  url "https://notes.example/{id}"
  body json

store NoteDesk(id: string):
  state draft = ""
  resource note = getNote(id) as shape string else backup(id)
  mutation saved as shape string refreshes note
  action edit(value: string):
    draft = value
  action save:
    send saved = putNote(id, draft)

routes nav:
  home "/" Home
  note "/notes/:id" NoteScreen

component App:
  view:
    main:
      outlet

component Home:
  view:
    link "First note" href=path("note", "1")

component NoteScreen(id: string):
  store desk = NoteDesk(id)
  provide:
    desk
  view:
    Editor()

component Editor:
  inject:
    desk: NoteDesk
  view:
    column:
      text (pending(desk.note) ? "Loading" : desk.note)
      input value=desk.draft input=desk.edit aria-label="Note"
      button "Save" press=desk.save disabled=pending(desk.saved)
```

Both sources read the same route parameter. The editor shows the answer from `backup(id)` until `getNote(id)` answers.

Any other component can own a store too. The store lasts as long as that component, so a row of a list keeps its own under its key when the list changes order, and the store ends with the row. A `task` in a store ends at the same time. A store can own another store for its own use, or take one from a component above its owner with `inject:`. Here each row has a timer, and every timer adds to the total in the root:

```contract
store Kitchen:
  state minutes = 0
  state draft = "" persist
  action add:
    minutes = minutes + 1
  action write(value: string):
    draft = value

store Timer(start: number):
  inject:
    kitchen: Kitchen
  state left = start
  derive done = left == 0
  action tick:
    left = left - 1
    kitchen.add()
  task clock when !done:
    every(60000, tick)

component App:
  state dishes = ["Soup", "Rice"]
  store kitchen = Kitchen()
  provide:
    kitchen
  action swap:
    dishes = ["Rice", "Soup"]
  view:
    column:
      text `${kitchen.minutes} minutes in all`
      input value=kitchen.draft input=kitchen.write aria-label="Note"
      button "Rice first" press=swap
      for dish in dishes key=dish:
        Dish(name=dish)

component Dish(name: string):
  store timer = Timer(10)
  view:
    text (timer.done ? `${name} is ready` : `${name}: ${timer.left} minutes`)
```

- Each member follows the rules for its kind in the component that owns the store. A `persist` or `restore` state needs a store in the root, and a row with a task cannot also have a request. The message then names the member and the `store` line.
- A state takes its first value from the arguments once. When an argument changes while the owner stays, the state stays as it is, and derived values and requests read the new argument. To start the store again for another record, give its owner a key, as in `Editor(id=selected) key=selected`.
- A mutation of any component can name the store's resource in `refreshes desk.note`.
- Only the store that owns another store reads it. To show one of its values, write a `derive` in the outer store.

A store can stand in a file of its own, which `use NoteDesk from "./note.contract"` names. Its `source` declarations stay in the app's root file. The [reference](contract-grammar.md#store) lists what a store cannot hold. In a [test](testing.md), `expect state basket.note == "no salt"` reads a member of a store in the root.

### Slots

A component that says `slot` takes the elements indented under its use, and shows them where its view says `children`. A layout is written once, and each screen fills it.

```contract
component App:
  view:
    column(gap=16):
      Section(title="Today"):
        text("Two meetings")
      Section(title="Tomorrow"):
        text("Nothing planned")

component Section(title: string):
  slot
  view:
    column(gap=8):
      text(title, font-weight=700)
      children
```

A layout can also scroll what it shows. Each use has its own rows and its own scroll position:

```contract
component App:
  state messages = ["Hello", "Lunch?", "See you at two", "Running late"]
  view:
    column(gap=16):
      Panel(title="Inbox"):
        for message in messages key=message:
          text(message, height=44)
      Panel(title="Sent"):
        text("On my way", height=44)

component Panel(title: string):
  slot
  view:
    column(gap=8):
      text(title, font-weight=700)
      list(height=120):
        children
```

A build for any platform holds the body of `Panel` once for both uses. On native hosts, a row with `delete=` can share when every place that draws it treats it as a platform cell, or every place treats it as a card, and no use of the component has a part of a popover in its content. On the web, give the row a visible Delete button. A component whose whole view is a `list` holding only `children` can share one body for calls with sections and another for calls with ordinary rows. The rules for a grouped list are below.

A use gets a copy of its own when its content has a `list virtualized=true` or a component that has state and is copied itself. The keyed rows of a virtualized list and the layouts with two arms are exceptions, described below. A component directly in a `list` is copied unless the list has `listStyle="none"`. A native build also copies a component that has `children` in two places, if they are rows with the platform's look in only one of them, or if they are in different elements of the same `list`. If one of the places scrolls, it copies a use whose content has an element with a `position`, unless both places are directly in a `list` or a `scroll` and both or neither have a fixed height.

A layout can show its `children` in more than one arm:

```contract
component App:
  state wide = false
  action turn:
    wide = !wide
  view:
    column(gap=16):
      button("Turn", press=turn)
      Split(wide=wide):
        Split(wide=wide):
          Counter(name="Apples")
          Counter(name="Pears")

component Split(wide: bool):
  slot
  view:
    if wide:
      row(gap=24):
        children
    else:
      column(gap=8):
        children

component Counter(name: string):
  state count = 0
  action add:
    count = count + 1
  view:
    button(`${name}: ${count}`, press=add)
```

The other arm mounts its `children` afresh, so each counter starts again at 0 and a focused field loses the focus. Keep state that must outlast the change in the component around the layout. The build holds the counters once for both arms, also when layouts are nested, so a page grows with the number of its layouts. The layout gets a copy of its `children` for each arm when a component in them that is copied itself has a request, a mutation, a timer or a `localId`. It also gets one when it sets a custom property, such as `--gap`, that an element reads with `var()`.

For a long feed, put the keyed loop in the component. The feeds share one body, and each keeps its own scroll position, even when both show a message with the same key. The list needs a height that ends it:

- `flex=1 min-height=0` or `height="100%"` fills what the parent leaves, such as the space between a header and a composer.
- `height=88` is the same for every feed.
- `height=height` reads a prop. A string such as `"40vh"` can come from the call as a literal, or as a choice between literals. A string that is itself held in a state gives every feed a copy of its own.

An `if` at the root can choose between them, and then the body is shared from the fourth use on. Every use gets a copy of its own when the list has `max-height="none"` and no `height`, which lets it scroll with the page on the web, or when a prop sets the `height` of a list that scrolls sideways.

```contract
component App:
  state draft = ""
  view:
    column height="100dvh":
      text "Inbox"
      Feed(messages=["Hello", "Lunch?", "See you at two"])
      input aria-label="Message" bind=draft
      Feed(messages=["Hello", "On my way"], height="132px")
      Feed(messages=["Draft one", "Draft two"], height="132px")
      Feed(messages=["Welcome"], height="25%")

component Feed(messages: string[], height: string = ""):
  view:
    if height == "":
      list(virtualized=true, flex=1, min-height=0, estimated-item-height=44):
        for message in messages key=message:
          text(message, height=44)
    else:
      list(virtualized=true, height=height, estimated-item-height=44):
        for message in messages key=message:
          text(message, height=44)
```

When the feeds show different rows, let each caller write its loop and draw it with `children`. The feeds still share the list, and each keeps its own rows, scroll position and state.

```contract
component App:
  view:
    column height="100dvh":
      Feed(title="Inbox"):
        for message in ["Hello", "Lunch?", "See you at two"] key=message:
          text(message, height=44)
      Feed(title="Folders"):
        for count, i in [3, 12, 7] key=i:
          row(height=44, gap=8):
            text(`Folder ${i + 1}`)
            text(`${count}`, font-weight=700)

component Feed(title: string):
  slot
  view:
    column(flex=1, min-height=0):
      text(title, font-weight=700)
      list(virtualized=true, flex=1, min-height=0, listStyle="none", estimated-item-height=44):
        children
```

Give each virtualized list an `estimated-item-height`. For a grouped style, put only `children` inside the list and supply one `for` of `section`s at each call. For rows you draw yourself, use `listStyle="none"`. With that style, [fixed views](#long-lists) can go beside `children` in one arm or both.

A list with a `class`, `display`, `scroll-snap-type`, `keep-mounted`, `bind`, `refresh` or a reorder handler is copied for each use, even with `display="block"`. Each use supplies one `for`, whose rows are a box, a text, an image, a link or a button. The compiler also copies the list in the following cases.

- The row has a `position`, an offset, a `transform`, a `max-height`, or a `height` in percent.
- The row has a computed `height`, and also a margin or a `min-height`, or the list has a border.

A component with local state can be the row itself or appear just once inside the loop. The compiler expands the row so the list can measure it. The feeds still share their body unless the row owns a `mutation`, in which case each call gets a copy.

A component can also share a grouped list around `children` or with sections of its own.

- For sections of its own, use `if` with conditions that read only the component's state. A `match`, a control or another component in a section gives each call a copy.
- Text, `press`, `href` and `testId` in those sections can read props. Give other attributes literal strings, numbers or booleans. A computed style or `none` gives each call a copy, even on a row of text.
- For a list around `children`, leave off `compact`, `class`, `role` and `cardInset`.
- On the web, a list around `children` is copied when a supplied header has an `id`, when the call is inside a `for` (also `for e in stack(nav)`) or another shared component, or when the component draws `children` more than once.
- On the web, a virtualized list shares only if the sections of every call have the same labels: all or none with a `header`, and all or none with a `footer`. A condition in a label, or a `class` or margin on a label or section, also gives each call a copy.
- On the web, a list with sections of its own is copied when a header has an `id` or is inside a `for`.
- A sidebar gets a copy.
- The first scroller sets the background of a route. In a route with a grouped list, a component with a list, a `scroll` or a box that scrolls gets a copy unless the compiler can tell that every branch puts the same kind of scroller first.

On the web, a list with sections of its own is shared where that makes the page smaller: in an app with routes when the sections hold more than text rows, and in a page without routes when they hold only text rows.

A component that is itself a row of a platform-styled list is copied for each place that you write it. To keep one copy for many rows, write it once inside a `for` over the data:

```contract
type Person = { name: string, role: string }

component App:
  state people = [Person(name="Ada", role="Design"), Person(name="Lin", role="Sales")]
  view:
    list height=300 listStyle="inset-grouped":
      section:
        for person in people key=person.name:
          PersonRow(person=person)

component PersonRow(person: Person):
  view:
    row:
      text person.name
      text person.role color="-exact-secondary-label"
```

One `if` can choose between two virtualized lists that each draw `children`. For example, set `scrollFollowEnd=true` on the list for a chat and leave it off the list for an inbox. Switching arms starts fresh rows with their initial state. To share the body, give both lists the same `listStyle`, `estimated-item-height`, borders, padding, gaps, `scroll-start` and `scroll-restoration`. Otherwise each call keeps a copy. An `if` at the root needs four calls to share the component.

If both lists can appear at once, each call keeps a copy. Build with `EXACT_FRAMING_CENSUS=1` to see the reason: `virtual-lists-differ` or `virtual-list-children-in-multiple-places`. A component that passes `children` through another component to the list can report `virtual-list-forwarded-children`.

### Let a disclosure decide when to show its body

An exported component in a private package with a design must place its unnamed `children` once, outside branches and other component calls. For content that opens and closes, declare a named view. The caller supplies the content once. The disclosure owns the condition.

```contract
component App:
  state count = 0
  action add:
    count = count + 1
  view:
    Details():
      @content:
        button("Add", press=add)
        text(`Count ${count}`)

component Details(@content: view):
  state open = false
  action flip:
    open = !open
  view:
    column:
      button("Details", press=flip, aria-expanded=open)
      if open:
        @content
```

A wrapper can also put `@content` inside a named fill such as `@body:` on another component. Closing the disclosure removes the body. The count survives because it belongs to the caller.

### Let a group own the selection

Use a `slot:` block when the caller arranges the items and the group keeps their state. The group lists the values and actions it shares. Each item asks for them by name in `inject:`. Two groups on the same screen keep separate selections.

```contract
component App:
  view:
    ToggleGroup(label="Formatting"):
      ToggleItem(value="bold", label="Bold")
      ToggleItem(value="italic", label="Italic")

component ToggleGroup(label: string):
  state current = "bold"
  action select(v: string):
    current = v
  slot:
    groupValue = current
    groupSelect = select
  view:
    row(role="group", aria-label=label):
      children

component ToggleItem(value: string, label: string):
  inject:
    groupValue: string
    groupSelect: action(string)
  derive on = groupValue == value
  view:
    button(label, aria-pressed=on, press=groupSelect(value))
```

The bindings reach only matching injects in the content drawn by `children`. Other names come from the caller as usual. A `provide:` in the group serves the group's own view. If the caller or another component's slot already supplies a name, rename the binding and the matching inject. Inside nested groups of the same component, items use the nearest group.

To share a collection across screens, wrap `outlet` in a component that owns the read and the save. Render `children` directly so the screens stay directly under `main`. The owner stays mounted across visits. Keep each draft on its screen.

The owner exposes the answer and the save action through `slot:`. Each screen injects only what it uses. A screen that owns its save can instead [refresh the injected resource](#refresh-a-page-from-its-sheet).

```contract
routes nav:
  home "/" Home
  other "/other" Other

source read() -> string:
  url "https://notes.example/read"
source write() -> string:
  url "https://notes.example/save"
  method "POST"

component App:
  action follow(url: string):
    nav = push(nav, url)
  view:
    main navigationKey=`${top(nav).id}` navigate=follow:
      Collection():
        outlet

component Collection:
  resource latest = read() as shape string
  mutation saved as shape string refreshes latest
  action save:
    send saved = write()
  slot:
    latest = latest
    save = save
  view:
    children

component Home:
  inject:
    latest: string
    save: action()
  view:
    column:
      button latest press=save
      link "Other" href="/other"

component Other:
  inject:
    latest: string
    save: action()
  view:
    button latest press=save
```

### Copy components into an app

A registry can supply source files, the design tokens they read and the data words they use. To keep the example in the app, move both child components to `ui/toggles.contract` and start `app.contract` with `use ToggleGroup, ToggleItem from "./ui/toggles.contract"`.

Merge the tokens and their dependencies into [the app's design](forma.md#bring-in-a-css-theme). Keep `aria-pressed` for the button's accessible state. If another tool reads `data-state`, add `state` to the `data` array in `app.json` and write `data-state=(on ? "on" : "off")` on the button. Run `exact check <host>` for each target.

## Routes and overlays

A screen that a person moves to is a route. `routes` gives each screen a name and a path, and the router value it declares (`nav` here) is the app's navigation state. Routes give the web its Back button and a URL for each screen, iOS its navigation bar, Back button and edge swipe, macOS its toolbar Back navigation, and Android predictive Back. [Navigation bars, tabs and split views](navigation.md) shows how to get each platform's bars, and [Open more than one window](windows.md) gives a route its own window.

```contract
routes nav:
  recipes "/" Recipes:
    recipe "/recipes/:name" Recipe
  redirect "/r/:name" -> recipe status = 301
  notfound render=build

component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    main(navigationKey=`${top(nav).id}`, navigate=follow, width="100%", height="100%"):
      outlet

component Recipes:
  action open(name: string):
    nav = push(nav, path("recipe", name))
  view:
    column(position="absolute", inset=0, gap=8, padding=16):
      text("Recipes", role="heading", aria-level=1)
      for n in ["Pancakes", "Ramen"] key=n:
        button(n, press=open(n))

component Recipe(name: string):
  view:
    column(position="absolute", inset=0, padding=16):
      text(name, role="heading", aria-level=2)
```

To generate the routes separately, move the whole `routes nav:` block into `routes.contract` and put `use nav from "./routes.contract"` in its place in the app root. Keep only the table in that file. The rows keep their order and can still refer to the root's components and imports. The app has one router, so import the table by its declared name and only once.

- A route line is a name, a path and the component that draws it. A route indented under another is pushed on top of it. In an app without `tab` lines, every other route opens on top of the first route in the table, also when the app starts at its address. [To leave no way back](pitfalls.md#reset-still-shows-back), give the first route a guard. `:name` in a path is a parameter, which the route's component takes as a prop of the same name.
- Two routes can match one address. The first in the table opens it, so write `newRecipe "/recipes/new"` before `recipe "/recipes/:name"`. See [overlapping routes](../../@main/web/REFERENCE.md#overlapping-routes) for the limits.
- `outlet` in the root's view draws the current stack of screens. A pushed screen hides the screen below it. The hidden screen takes no room in the layout and keeps its state and scroll positions. `position="absolute"` and `inset=0` make a screen fill the box around the `outlet`. The outlet also gives each screen its `navigationKey`, so write ``navigationKey=`${top(nav).id}` `` on the root element alone. `exact check` refuses it on a screen (`syntax-outlet-key`). Any other key, such as the name of a tab, has no effect there or on the root.
- `when signedIn else redirect login` under a route shows it, and the routes indented under it, [only to signed-in people](sign-in.md#show-screens-only-to-signed-in-people).
- Tab and a screen reader still reach a screen that you cover, for example with a lock drawn over the `outlet`. An `if` around the `outlet` resets the screens, and an element with `inert` cannot hold it, so [each screen turns itself off](sign-in.md#cover-the-screens-until-someone-signs-in).
- Keep what a person types in the state of its screen, so that [a reload keeps it and the next person does not see it](forms.md).
- To edit a draft on a second screen, indent its route under the editor. In the editor, [provide](#provide-and-inject) the draft and its edit action. In the second screen, inject them as `draft: string` and `change: action(string)`, then write `input value=draft input=change aria-label="Meaning"`. Open it with `nav = push(nav, path("meaning"))`. For a link, set `navigate=follow` on the navigation root and have `follow(url: string)` call `nav = push(nav, url)` to stay in the same session. Each edit reaches the editor immediately. Back keeps the draft until the editor itself closes.
- The outlet uses the parent’s bindings when the child or a component inside it needs an input that has no default and no other provider. The parent must be able to open on its own. If a push or replacement opens the child without its parent immediately below it, the child gets a fresh draft. It uses the editor’s query defaults and cannot edit a card farther down the stack.
- A screen can own `state`, a `mutation` and a `resource` that reads its parameters, local or root state, or the value of an earlier resource on the same screen. To handle a save after the visit ends, declare the mutation in the root and [`provide` the action](#provide-and-inject) for the screen to `inject`. Run [tasks](#timers) in the root or [on the screen](#pause-while-a-page-is-covered).
- `redirect "/old" -> route` sends an old path to a route. It is a `302` unless it says `status = 301`.
- `notfound render=build` shows a "Page not found" screen for a path that no route matches. `notfound render=build MyNotFound` shows your own component. The web needs `render=build` on this line. Without the line, the app opens no screen for such a path, and the web answers with a plain "Not found".
- `render=build` on a route prerenders it as a static HTML page on the web (see [Resources and mutations](#resources-and-mutations) for `pages=`).

### Keep the item in the route

A screen that shows one item takes its id from the route, as `recipe "/recipes/:name"` does above. Do not keep the id in an ordinary root state that the action sets beside the `push`:

```contract-fragment
// The screen returns without its recipe.
action open(name: string):
  chosen = name
  nav = push(nav, path("recipe"))
```

iOS and Android bring the stack of screens back after the system has ended the app in the background, and the web opens the address again on a reload. An ordinary `state` starts from its declared value. `chosen` is then empty under a screen that needs it, so a line such as "Opening recipe…" stays for good. macOS brings the screens back only in an app with [`restore` state](data.md#keep-a-value-with-its-window), and Linux and Windows start at the first screen, so a try on those hosts does not show the fault.

With the name in the path, the screen returns with its item, and a link can open it too. Look the item up from `name`, and say so when it no longer exists. For a value that belongs to the window and not to the address, such as an unsaved filter, write `restore` on the state. To test the return, start a [test](testing.md) with `at "/recipes/Ramen"` and expect the name on the screen.

### Move between screens

A router is a value. An action moves to another screen by assigning a new router to `nav`.

| Function | Result |
| --- | --- |
| `push(nav, location)` | Adds a screen unless its URL is already on top. `push(nav, path(...), result=action)` names the action that receives a choice from `back(nav, result=value)`. |
| `back(nav)` | Removes the top screen if there is a screen below it. `back(nav, result=value)` can also [return a choice](navigation.md#return-a-choice-from-a-sheet) to the screen that opened it. |
| `replace(nav, location)` | Changes the top screen. A different route, path parameter or query value marked `identity` gives it a new visit ID. Another query value [keeps the visit](navigation.md#change-a-filter-or-section). At the root, stay on the same route or switch between the tab and its [declared peers](navigation.md#change-a-filter-or-section). |
| `replaceCovered(nav, visit, location)` | Changes the screen whose visit ID is `visit` while other screens cover it. See [Replace a screen under the current one](navigation.md#replace-a-screen-under-the-current-one). |
| `reset(nav, location)` | Replaces the whole stack with the screens that lead to `location`. Without tabs, the first of them is the first route in the table. For a sign-in or sign-out only: it also clears every [`restore` state](data.md#keep-a-value-with-its-window). |
| `go(nav, location)` | Goes to an open screen, or else pushes one. Use it for links and `navigate`. |
| `open(nav, location)` | Opens `location` in the tab that declares its route. |
| `select(nav, tab)` | Shows a tab. |

Use `reset` only when a person signs in or out. It clears what the last person left, not just the stack. Every [`restore` state](data.md#keep-a-value-with-its-window) gets its declared value again, such as a search, a selection or a setting, also if it has nothing to do with the screens. To move to another part of the app, such as another folder, use `go`, `replace`, `back` or `push`, which leave these states alone.

In an app without `partition account`, it deletes every answer that a resource with [`keep`](contract-grammar.md#resources-and-mutations) stored. A `keep` resource that the same action refreshes can store its new answer. `reset` does not stop a mutation of the root, so [set it to `none`](sign-in.md#drop-the-answer-to-a-write-at-sign-out) in the sign-out.

`reset` also sets every resource back to its `else` value and asks again if its `when` still holds, so nothing that the last person loaded stays on the screen. An answer from the build is asked for again too.

`reset` also ends every visit. On the web, an older page that loads again after it opens as a new visit with empty fields. That includes a draft that the same person has in another tab.

A tab or window that is open during the `reset` keeps its screen and takes the new values of the `persist` states. When it hears of the `reset`, it also sets every resource back to its `else` value and asks again. The last person's rows then go, also when a cookie holds the session. A tab in the background does this when the browser runs it again. A native window does it at once if the same action changes a `persist` state, and otherwise the next time it is used.

If a cookie holds the session, call `reset` in the `then` of the mutation that ends it. Before that, the server can still answer the new requests with the last person's rows.

To take the screen away as well, put a [guard](sign-in.md#show-screens-only-to-signed-in-people) on its route. An open tab then goes to the sign-in route and stays there when somebody signs in again in another tab. On native hosts the other windows close, except the first one, which opens the location of the `reset`.

To move inside the app, use these instead. They leave the answers that `keep` stored:

- `go(nav, location)` returns to a screen that is open under the current one, such as the first one. If another tab shows the screen, that tab opens. Otherwise it adds the screen on top of the open tab.
- `open(nav, location)` shows a screen in the tab that declares it, over the screens that lead to it. So `open(nav, path("home"))` returns to the first screen from any tab.
- `select(nav, tab)` shows a tab as the person left it. If that tab is already open, it returns to the tab's first screen.

On the web, use `replace` to change a filter in the current visit. If the visit ID and tab stay the same, the router leaves the window and each scroller alone. The browser stops at the end of shorter results. A virtual list follows its first visible row when that row moves. To show a particular result, call `scrollIntoView` on it in the same action. If the app reads `fragment(top(nav))`, a new fragment can scroll to an element with the matching `id`. A new visit resets positions, even when only an `identity` query changed.

`path("recipe", name)` builds a location from a route's name and its parameters. To read the current screen, use `top(nav)` (its `name`, `url`, `id` and `params`), `stack(nav)`, `depth(nav)`, `searchParam(entry, "q")` for a query value, and `fragment(entry)` for the text after `#`. `tab name "/path"` lines declare tabs, each with its own stack of screens. Run `contract vocab screen` and `contract vocab tabs` for the layouts that the hosts expect.

Other sites can add query parameters to a web address, such as `?utm_source=mail`. On the web, and when a Universal Link or an App Link opens the app, the page opens without the parameters that the app does not declare. A location that the app writes and a link with a custom scheme are refused when they have one.

On the web, iOS, macOS and Linux, and in an app with [its own Windows host](platforms/windows.md#build-an-app-with-its-own-windows-host), use `splitCollapsed(nav, "home")` to tell whether the panes share one column. The second argument must be the literal name of a split route. For example, with `home "/" split Shortcuts width=320 minWidth=700 empty=Inbox:`, show the list in `Shortcuts` when the result is true. When the panes are side by side, `empty=Inbox` supplies the detail before selection.

Read the value in the view or write `derive collapsed = splitCollapsed(nav, "home")`. Root state initializers and route guards run too early to read it, even through a function or a derive. The value follows changes in window width, size class and display segments. Dragging the divider or hiding the list leaves it unchanged. On iOS and macOS, `paneHidden(nav, "home")` tells whether the person has [hidden the list](navigation.md#hide-the-list), and an action changes that with `showPane("home")` and `hidePane("home")`. On iOS, `splitCollapsed` works in `exact dev ios` and stamped apps. To use `paneHidden`, `showPane` or `hidePane`, [link the whole app](platforms/ios.md#link-the-whole-app-from-a-checkout).

On the web, each document or embedded app measures its own split outlet. In this example, on a single display segment, the value becomes false when the outlet reaches 700 CSS pixels. If the published HTML shows one column, it keeps that layout until the script can update both panes together. A fragment has no split outlet.

### Sheets, alerts and menus

- A form over the screen, with Save and Cancel, is a [sheet](navigation.md#sheets). Write `modal` on the route to open it on iOS, macOS, Android and the web. Run `contract vocab modal` for a complete sheet.
- A question with buttons is a `dialog role="alertdialog"`. Open it with `showModal(id)` in an action, or with `commandfor="id"` and `command="show-modal"` on a button. A button with `commandfor="id"` and `command="close"` closes it.
- A menu is a `column popover="auto" role="menu"` of buttons, which a button opens with `popovertarget`. A button in it can [open a dialog](interactions.md#open-a-dialog-from-a-menu) with `commandfor`. Run `contract vocab menu` for menus and long-press menus.

```contract
component App:
  state items: string[16] = ["Milk", "Eggs"]
  state aimed = ""
  action ask(item: string):
    aimed = item
    showModal("remove")
  action remove:
    items = items.filter(i => i != aimed)
  view:
    column(gap=8, padding=16):
      for i in items key=i:
        button(`Delete ${i}`, press=ask(i), destructive=true)
      dialog#remove(role="alertdialog", aria-label=`Delete ${aimed}?`):
        text("This can’t be undone.")
        button("Delete", press=remove, destructive=true, commandfor="remove", command="close")
        button("Cancel", commandfor="remove", command="close")
```

`tag#id` gives an element an `id`, so `dialog#remove` is `dialog(id="remove", ...)`. `destructive=true` marks a button that deletes something.

## Resources and mutations

An app reads data with a `resource` and writes data with a `mutation`. Both call a source. You can declare a source in Contract, as here, or [export a function from `app.ts`](typescript.md). For browser requests, see [Data on the web](../../@main/web/DATA.md).

### Declare HTTP sources

`source name(params) -> Type:` declares one HTTP request. `api` groups sources that share a base URL and other lines. Inside an `api`, `get`, `post`, `put`, `patch` and `delete` with a quoted path add that path to the base URL and set the method.

```contract
type Item = {
  id: string,
  name: string,
}

type Reply = {
  ok: bool,
}

api store:
  url "https://api.example.com"
  refusal "error"
  source items() -> Item[]:
    get "/items"
    pointer "/data"
  source add(name: string) -> Reply:
    post "/items"
    body json

fn why(failure: Failure?) -> string = match failure {
  case none => "",
  case some(f) => match f.code {
    case "offline" => f.reason == "" ? "The request was not applied. Check your connection and try again." : `The server refused this (${f.reason}).`,
    case "unknown" => "The write may have reached the server. Check before trying again.",
    case "timeout" => "The server took too long to answer. Check before trying again.",
    case "not_available" => "This is not available right now.",
    case _ => f.reason != "" ? `The server refused this (${f.reason}).` : `This did not work (${f.code}). Try again later.`,
  },
}

component App:
  state name = ""
  resource items = store.items()
  mutation added as shape Reply refreshes items
  action edit(v: string):
    name = v
  action save:
    if !(added is Pending):
      send added = store.add(name)
  action reload:
    refresh items
  view:
    column(gap=8):
      input(value=name, input=edit, aria-label="Name")
      button("Add", press=save, disabled=pending(added))
      if failed(added):
        text(`We could not confirm that this was saved. ${why(failure(added))}`, role="alert", aria-live="assertive")
      if current(items):
        for i in items key=i.id:
          text(i.name)
      elif pending(items):
        text("Loading…")
      if failed(items):
        text(`Could not load the items. ${why(failure(items))}`)
        button("Load again", press=reload)
```

For a list that refreshes, loop over the resource directly and give each row a stable key, as in `for i in items key=i.id`. If a reply changes one name and leaves the IDs in order, the native engine can use the position found while decoding the reply to update just that row. Keep values shared by all rows, such as a loading message, outside the loop.

Copy `why` into your app, and add a `case` for each code that your server sends. `failed(added)` alone does not say whether the network or the server is at fault, so one sentence for every failure hides the reason from the person and from you. `refusal "error"` makes the server's own code, as in `{"error":"not_available"}`, the `code` and the `reason`. Exact has [seven codes of its own](#limit-how-long-a-request-may-take).

A write can get no answer, for example without a connection. `failed(added)` is then true until a new send, a successful answer or an explicit assignment clears it, and [the action in a mutation's `then`](#send-a-mutation) does not run. Show success only from a reply, and check the server's state after `unknown` or `timeout` before offering to send the write again.

- A source's lines are `url` (with `{param}` for an argument), `method`, `header "Name" "value"`, `body json` (the parameters as one JSON object, without any that only a `header` names), `graphql "..."`, and `pointer "/data"` (a JSON Pointer to the part of the answer to read). The answer is read field by field, and the fields that the type does not name are ignored.
- For an HTTP error like `{"error":"not_available"}`, add `refusal "error"` to the source. For `{"error":{"code":"not_available"}}`, add the JSON Pointer `refusal "/error/code"`. The first nonempty string in the top-level `reason` or the declared field supplies both `code` and `reason`. Exact checks `reason` first. An `api` can set a default for its sources. A source can replace it or clear it with `refusal none`.
- The origin of an absolute URL is the source's grant. A source declared in Contract needs no `app.ts`.
- `contract vocab source` lists every line a source takes.

To switch servers without editing Contract, add `"env": ["API_BASE_URL"]` to `app.json` and replace the store’s `url` line with `url "{env:API_BASE_URL}"`. Set `API_BASE_URL=https://staging.example/v1` in `.env.local`. Then `get "/items"` requests `https://staging.example/v1/items` and grants access to `https://staging.example`. If you declare `app App uses [...]`, include `http("https://staging.example")` and any other origin you intend to build for.

`exact check` and every build look first in the process environment, then in the [variant](../../@main/contract/reference/APP-JSON.md#install-a-development-build-beside-the-app) being built, then in `.env.local` and `.env` beside `app.json`. Supply the whole HTTP(S) base, including any path prefix, in the setting. Keep arguments in the endpoint path. The value ships with the app and stays fixed until you rebuild. Keep secrets out of it and leave `launch` off.

#### Let a person choose the server

If the address is known only while the app runs, as in a client that signs in to any server of a network, start the URL with a string parameter. Each source of an `api` with such a URL takes that parameter.

```contract
type Item = { id: string }
type Page = { items: Item[] }

api account:
  url "{server}/v1"
  source items(server: string) -> Page:
    get "/items"
  source add(server: string, id: string) -> Item:
    post "/items"
    body json

component App:
  state server = "https://one.example"
  resource list = account.items(server) as shape Page else empty(items=[])
  mutation added as shape Item refreshes list
  action choose(value: string):
    server = value
  action save:
    send added = account.add(server, "new")
  view:
    column:
      input value=server change=choose aria-label="Server"
      button "Add" press=save
      for item in list.items key=item.id:
        text item.id
      match failure(list):
        some(f):
          text f.message role="alert"
        none:
          text `Reading from ${server}`
```

- The argument is an `https` address with an optional port and path, such as `https://two.example:8443/base`. Use an ASCII host without empty labels, or an IP address. Enclose an IPv6 address in brackets. Use a port from 1 to 65535. In the path, follow each `%` with two hexadecimal digits. Exact removes one trailing `/`. A user name, a query or a path segment of `.` or `..` (even with `%2e` for a dot) makes the source fail with `error` before it sends anything.
- For an international name, pass its ASCII spelling (Punycode). For example, enter `https://xn--mller-kva.example` for `https://müller.example`. Exact refuses the unencoded name. Each `xn--` label can be at most 63 characters long, including the prefix.
- An invalid server leaves a write's last successful answer in place. Check `failure` before showing that answer. With `queue`, the failure waits for earlier writes. Even with `keep`, Exact saves no request for the invalid server.
- `body json` leaves the parameter out, as it does one that only a `header` names.
- The app's grant is `net.fetch https:`, which allows every `https` server. If you declare `app App uses [...]`, include `http("https:")`. Leave `connect-src` out of `host.web.csp`, which takes only the addresses of servers you know.
- On a page with `render=request`, the browser makes the request, and each request whose argument depends on its answer. A visitor could otherwise choose an address that only your server can reach.
- On Linux, a picture or video whose address comes from data needs a source with a fixed server. On Windows, a source with a server argument gives no permission to play videos. To allow videos from any HTTPS server, grant `net.fetch https:` in `app.json`.
- In a Linux app with an [account partition](sign-in.md), write the server in the URL of each source. `exact check linux` refuses any other.
- Send a token only to the server that issued it. Keep the two together in state, pass both as arguments, and clear the token when the server changes. The compiler refuses a `{secret:…}` header here, because the argument could send that secret to any server.

#### Keep a list when one item is wrong

An answer that does not match its type fails as a whole, so one unexpected item leaves the page without its list. Write `skip invalid` after a list type to leave out the items that do not match and keep the others. It goes after the type of a record field, before any default, or after the answer type of a source.

```contract
type Post = {
  id: string,
  text: string,
}

type Page = {
  cursor: string?,
  feed: Post[] skip invalid,
}

source timeline() -> Page:
  url "https://api.example.com/timeline"

component App:
  resource page = timeline()
  view:
    column(gap=8):
      if current(page):
        for post in page.feed key=post.id:
          text(post.text)
        if page.feed.length == 0:
          text("No posts yet")
      if failed(page):
        text("Could not load the posts.")
```

An item does not match when a value has the wrong type, a field is missing or a string is not a member of its enum. Exact logs one warning for each such list in an answer, in release builds too. It gives the number of items left out and the reason for the first, but no value from the answer:

```text
Page.feed left out 1 of 30 items. The first was item 4: field `text`: expected a string, got null.
```

If every item is wrong, the list is empty and the warning says that the declared type is probably wrong. A list over its maximum, such as `Post[50]`, still fails the answer. Read `cursor`, not the length of the list, to know whether there are more rows.

The mark applies to an answer from HTTP or from `app.ts`. Data files, tool inputs, native modules and stored rows still have to match. A source that a synced collection reads cannot leave out rows, because the collection deletes the stored rows that an answer lacks.

### Read a resource

A request that follows a form field, such as a search, can live in the root together with the field's `state`. Pass the state and the answer to the form as props.

A component can also ask with its own state in these places:

- In a [keyed call](#start-a-component-again-for-each-record) at a fixed place or under `if` or view `match` arms. A read can follow a local field or [the answer of a read above it](#ask-with-the-answer-of-another-read), with or without a timer.
- On a [route's screen](#routes-and-overlays). Declare the resource you read first (`syntax-child-request-state`). Each visit reads its own placeholder until the first answer arrives. If `item` starts with `else empty(id="loading")`, use `resource detail = details(item.id) when item.id != "loading" as shape string` to wait for an ID. Choose a placeholder that cannot be a real ID. The request can also [wait for the status of `item`](#read-a-resource), as in `when !pending(item) && !failed(item)`.
- At a fixed place outside every route's screen. No `for`, `if` or `match` surrounds the component, and neither the component nor one around it has a `key=`. One tab panel can surround it, but not a panel inside another panel. In a tab panel, the request does not wait for its tab to be selected and continues while another tab is selected.
- Under an `if` or view `match` arm (outside optional `match` arms, route screens, `for` rows, tab panels and `key=` uses) when the component also owns a task, because the task keeps its state at the root.

A component in a `for` row, or an unkeyed child under an `if` or view `match` arm without a task of its own, cannot ask with its own state (`syntax-child-request-place`, `syntax-child-request-state`).

#### Start a component again for each record

Give the editor a key so that switching notes clears the unsent reply, starts a new read and restarts the hint timer. Write `key=` after the call. There is no need for a one-item loop.

```contract
type Note = { title: string }

source loadNote(id: string) -> Note:
  url "https://example.com/notes/{id}"

component App:
  state selected = ""
  action select(id: string):
    selected = id
  view:
    column(gap=8):
      button("First", press=select("1"))
      button("Second", press=select("2"))
      button("Close", press=select(""))
      if selected != "":
        Editor(id=selected) key=selected

component Editor(id: string):
  resource note = loadNote(id)
  state reply = ""
  state showHint = false
  task hint mount:
    after(3000, reveal)
  action reveal:
    showHint = true
  view:
    column:
      if current(note):
        text(note.title)
      if failed(note):
        text("Couldn’t load note")
      input(bind=reply, aria-label="Reply")
      if showHint:
        text("You can reply later")
```

Press **First** again to keep the draft, read and original deadline. Press **Second** and then **First**, or close and reopen the editor, to start fresh. A late answer or failure from the previous editor cannot change the new one. Removing the hint and its task leaves the draft and read on the same key.

An accepted save can finish after the editor closes. Its result and handlers belong to the editor that sent it. Put the mutation in the parent if its handler must run after dismissal.

#### Ask with the answer of another read

A read in a keyed call can use the answer of a read declared above it. Here the posts need the name that `lookup` returns. Write `when current(user)` so that the second read waits for the first one.

```contract
type User = { name: string }

source lookup(id: string) -> User:
  url "https://example.com/users/{id}"
source feed(name: string) -> string[]:
  url "https://example.com/posts/{name}"

component App:
  state selected = ""
  action select(id: string):
    selected = id
  view:
    column(gap=8):
      button("Ana", press=select("1"))
      button("Ben", press=select("2"))
      button("Close", press=select(""))
      if selected != "":
        Profile(id=selected) key=selected

component Profile(id: string):
  resource user = lookup(id)
  resource posts = feed(user.name) when current(user)
  view:
    column(gap=8):
      if current(user):
        text(user.name)
      for post in posts key=post:
        text(post)
```

If `user` changes its name after a `refresh`, `posts` asks again. Pressing **Ben** or **Close** ends both reads, whichever one is waiting. Without the `when`, `posts` first asks with the empty name of the placeholder.

Declare the first read above the second (`syntax-child-request-state`). The second can read the answer directly, through a `derive`, or as a prop of a child that stays mounted for the whole call. The same rules apply on a [route's screen](#routes-and-overlays).

A task that waits until the person stops typing can live in the root, at such a fixed place, or under such an `if` or view `match` arm. It can also live in a keyed call or [on a screen](#pause-while-a-page-is-covered).

`resource name = source(args)` asks the source when the app starts and again when an argument changes. It does not ask again by itself: a change on the server stays unseen, and a request that failed offline stays failed when the connection is back. To ask again, use one of these:

- `live` in the source, which [keeps the answer up to date](#keep-a-resource-up-to-date) and tries again after a lost connection.
- `refreshes name` on each mutation that changes what the source returns.
- `refresh name` in an action, such as the one behind a **Try again** button. In a [keyed row](contract-grammar.md#a-read-per-keyed-row), the action asks again for that row alone.

Until the new answer arrives, `name` still reads the last one, which answered the earlier arguments. (If another resource already holds the new answer, [`name` starts from that one](#keep-a-preview-while-the-selected-day-loads).) Where that would be wrong, as when one game opens after another, show the value only if `current(name)` is true:

```text
  resource game = store.game(id)
  view:
    if current(game):
      text game.title
    else:
      text "Loading"
```

For a resource declared with `keep`, render its value while the refresh runs. Use `pending(name)` for a progress indicator. If several conditions hide the kept value until the refresh finishes, `exact check` warns at each condition, even when they share a derive.

`current(name)` stays true while a `refresh` asks for the same arguments again, where `pending(name)` is also true. A stream of a module is different: a `refresh` opens a new call, and `current(name)` is false until that call sends a value, and again after it fails. If the request for the new arguments fails, `name` keeps the earlier value and `current(name)` stays false. It is also false before the first answer and while the resource's `when` condition is false.

Test `current(name)` before you use the answer for more than display: before an action or a task writes or sends it, in an editable field that shows it, and in the `when` of another resource that is asked with it. Otherwise one record's data can be saved under another's id. For a resource of a declared `source`, `exact check` warns about such a use (`lower-stale-answer`).

Add `when cond` (for example `resource detail = store.item(id) when id != ""`) to skip asking while the condition is false. When the condition turns false, the request in flight is cancelled and the answer goes: `detail` reads as it did before the first answer, and `match` takes `Idle`. After a sign-out with `when token != ""`, the next person never reads the last one's answer. To keep an answer that a condition no longer asks for, copy it to a `state` first. The time and other built-in readings keep their last value. A `resource` calling a declared `source` or a built-in host source (`exactTime()`, `exactAccount()`) infers its type; an external source (such as one from `app.ts`) needs `as shape Type`.

To count late screen updates in a shipped app, declare [`resource frames = exactFrames() as shape Frames`](../../@main/modules/BUILTINS.md#count-late-screen-updates). Run `refresh frames` in an action to read the counts again.

In a component’s `requires` and properties, `item is Ok` tests whether the request succeeded. For a string resource, `item.ok ?? "waiting"` gives the answer on success and `"waiting"` otherwise. Both forms work with or without a second source.

`match` on a resource has four cases: `Ok(value)` for an answer, `Pending` while it is in flight, `Failed(e)` when it failed, and `Idle` for a resource whose `when` condition is false. A resource with no `when` is never `Idle`, so the compiler refuses that case for it (`type-match-unreachable`). Reading a resource directly without `match` (as in [The date](#the-date)) reads its current value, or the type's empty default until an answer arrives (`else empty()` sets an explicit placeholder).

`Failed(e)` and `failure(items)` give a `Failure` record with `code`, `message` and `reason` strings (`failure(items)` returns `Failure?`). `pending(items)` and `failed(items)` read the same states as booleans, and `current(items)` is true when the answer is for the current arguments. When an argument changes and the new request fails, as it does offline, `failed(items)` is true and `items` still reads the answer for the old argument, so [check `current(items)`](#keep-what-loaded-when-a-request-fails) before you show a value beside an error. On the web, `current` cannot read a resource with `for`. `refresh items` in an action asks again.

On a [page rendered for a request](../../@main/web/REFERENCE.md#request-rendering), handle a failed read in the visible view to keep the page status. For example, a shop can still show the product when the stock check fails.

```text
text failed(shelf) ? "Ask in the shop" : `${shelf.left} left`
```

Without a handler, the server returns 502. A work or byte limit also returns 502, and a render deadline returns 504. Visitors get a short error page. Check standard error for the route pattern, status, elapsed time and, when a read caused the error, the resource and its declaration. The line omits parameter values, query strings, headers and replies.

If an argument contains `NaN` or infinity, even inside a record or list, Exact fails just that read. A header value containing a line break or a zero byte has the same effect. Exact sends no request and makes no call to the app. The rest of the turn runs. `failed(item)` is true, `pending(item)` is false and `failure(item)` gives code `error`. The failure message names the source and the problem without printing the header value. The browser logs it to the console. A Rust host can read it in `CoreEngine::failed_resources()` or, when rendering a web request, in `answer.failures`.

Here `0 / 0` gives `NaN`. Press **Count** to see the count change while the read stays failed. Press **Correct** to give `lookup` a valid argument and start the first GET. In an app where zero means the input is missing, add `when divisor != 0` to wait for it.

```contract
source lookup(id: number) -> string:
  url "https://requests.example/{id}"
component App:
  state divisor = 0
  resource item = lookup(0 / divisor)
  state count = 0
  derive detail = match failure(item) { case some(f) => f.code + " " + f.message, case none => "" }
  action increment:
    count = count + 1
  action correct:
    divisor = 1
  view:
    column:
      text `${count} ${pending(item)} ${failed(item)} ${detail}` testId="reading"
      button "Count" press=increment testId="count"
      button "Correct" press=correct testId="correct"
```

On a screen that a route opens, all of these read the request of that visit. Another open visit of the same screen that waits or has failed does not change them. A resource declared below `items` on the same screen can read them in its `when` and its arguments, also through a `derive`. The requests of a screen run in the order of their declarations, so a resource cannot wait for itself or for one below it (`syntax-child-request-state`).

On such a screen, `refresh items` and `retry items` ask again for the visit whose action runs them, and the other open visits keep their answers. To ask again for every open visit of the screen, write `refresh all items`. `refreshes items` on a mutation of the screen also asks for every open visit, because the write can change what the other pages show. Outside a route's screen, `refresh` asks for the whole resource, with all its rows if it has `for`, and `refresh all` is refused (`syntax-refresh-all`).

This page asks for the author once its article has arrived. Pulling down asks again for this article only, and the author follows when it arrives:

```contract
type Article = { title: string, author: string }

source getArticle(slug: string) -> Article:
  url "https://api.example.com/articles/{slug}"

source getAuthor(id: string) -> string:
  url "https://api.example.com/authors/{id}"

routes nav:
  home "/" Home
  article "/articles/:slug" ArticlePage

component App:
  view:
    main display="flex" flex-direction="column" height="100vh":
      outlet

component Home:
  view:
    a "Read the guide" href=path("article", "guide")

component ArticlePage:
  props:
    slug: string
  resource article = getArticle(slug)
  resource author = getAuthor(article.author) when !pending(article) && !failed(article)
  action reload:
    refresh article
  view:
    scroll flex=1 refresh=reload refreshing=pending(article):
      if failed(article):
        text "Could not load the article. Pull down to try again."
      else:
        text article.title
        text (pending(author) ? "Loading the author" : author)
      a "Read the next article" href=path("article", "next")
```

A `Failure` keeps at most one string of the server's error body: `reason`, or the field that [`refusal`](#declare-http-sources) names. The app cannot read the other fields from it. To show them, let the server answer an expected refusal with HTTP 200, and declare its fields, each with a default:

```contract
type Claim = {
  error: string = "",
  by: string = "",
}

source claim(seat: string) -> Claim:
  url "https://api.example.com/seats/{seat}/claim"
  method "POST"

fn answer(c: Claim?) -> string = match c { case some(a) => a.error == "taken" ? `${a.by} has it.` : "It is yours.", case none => "" }

component App:
  mutation claimed as shape Claim
  action take:
    send claimed = claim("12A")
  view:
    column:
      button "Take seat 12A" press=take disabled=pending(claimed) testId="take"
      text failed(claimed) ? "Could not reach the server." : answer(claimed) role="status" testId="result"
```

The answer `{"error":"taken","by":"Ada"}` shows "Ada has it." and `{}` shows "It is yours." Such a refusal counts as a success: `failed(claimed)` is false, and a mutation's `then` runs. If you cannot change the server, a mutation in a standalone iOS or macOS app can [read the status and the whole body in `app.ts`](typescript.md#what-a-function-can-use).

A resource can also ask with a `POST`, for a question that is too long for an address:

```contract
source preview(excerpt: string) -> string:
  url "https://api.example.com/preview"
  method "POST"
  body json
  readonly

component App:
  state draft = ""
  resource shown = preview(draft) when draft != ""
  view:
    column:
      textarea bind=draft aria-label="Excerpt" placeholder="Paste an excerpt"
      if current(shown):
        text shown
      elif failed(shown):
        text "Could not load the preview." role="status"
```

A resource sends its request whenever the view needs the answer, so use one only for a `POST` that asks for no change, and send every other one from an action. `readonly` in the source says so, and [`keep`](#show-rows-without-a-connection) requires it.

### Show another source until the first answer

A resource can name a second source after `else`. Its answer shows until the first source answers, and stays if the first source fails. This works in the root, in a component and on a route’s screen, on all six platforms.

```contract
routes nav:
  home "/" Home
  about "/about" About

source today() -> string:
  url "https://menu.example/today"
source standard() -> string:
  url "https://menu.example/standard"

component App:
  view:
    main:
      outlet

component Home:
  resource menu = today() as shape string else standard()
  action again:
    refresh menu
  view:
    column:
      text menu
      if failed(menu):
        button "Try again" press=again

component About:
  view:
    text "Open every day"
```

- Outside a keyed row, Exact sends both requests at the same time, even when [`keep`](#show-rows-without-a-connection) has an answer to show. With a `when`, both wait for it.
- `pending`, `failed`, `failure`, `match` and `refresh` mean the first source. To show that the second one failed too, declare it as a resource of its own.
- After the first answer, the second source’s answer never shows again while the resource stays open. A `null` from the first source counts as no answer.
- Declare the first source with `source`. In `app.ts`, call the second function where the first one fails. The second source can be either. `exact check linux` refuses an `app.ts` function in a window that also reads a declared `source`, so declare both there.
- Both calls can take arguments from the component. A stream in `event_streams` can use only `else empty()`.

In a [keyed row](contract-grammar.md#a-read-per-keyed-row), Exact asks the second source only when the first request fails for that key. If the read for `b` fails, the app asks `second("b")` and leaves `a` and `c` alone.

```contract
source first(id: string) -> string:
  url "https://notes.example/first/{id}"
source second(id: string) -> string:
  url "https://notes.example/second/{id}"

type Note = {
  id: string,
}

component App:
  state notes = [Note(id="a"), Note(id="b"), Note(id="c")]
  view:
    scroll width="100%" height="100%":
      for row in notes key=row.id:
        Card(row=row)

component Card(row: Note):
  resource note = first(row.id) as shape string else second(row.id)
  action again:
    refresh note
  view:
    column:
      text note testId=row.id
      if failed(note):
        button "Try again" press=again testId=`again-${row.id}`
```

The retry button stays visible while the second answer shows. Pressing it asks `first` again and keeps that answer on screen while `pending(note)` is true. Moving a row keeps its requests and answers. Removing the key or closing the row’s `when` cancels outstanding requests and clears both answers.

### Keep what loaded when a request fails

A failed request leaves the last answer in `name`. Show it while `current(name)` is true and put the failure beside it, as `Reader` does. `match` draws one case at a time, so `Pending` and `Failed(e)` replace an answer that is already on the screen.

```contract
use networkChanges, NetworkState from "@exact/device"

source article(id: string) -> string:
  url "https://api.example.com/articles/{id}"

component Reader:
  resource body = article("welcome")
  resource link = networkChanges() as shape NetworkState
  task reconnected key=link.revision:
    after(1s, askAgain)
  action askAgain:
    if failed(body):
      refresh body
  view:
    column:
      if current(body):
        text body
      elif pending(body):
        text "Loading…"
      if failed(body):
        text "Could not reach the server." role="status"
        button "Try again" press=askAgain
```

Exact does not repeat a failed request by itself, so an article first opened offline would stay failed after the connection is back. Here `askAgain` runs one second after the network last changed, when the connection has settled, and asks again only after a failure. It needs [`@exact/device`](../../@main/contract/reference/docs/recipes/device.md) in `packages`, which works on iOS, macOS, Android and the web. A [`live`](#keep-a-resource-up-to-date) source asks again on its own, after up to 30 seconds. The task shortens that wait in a native app.

### Show rows without a connection

`keep` stores a resource's last answer on the device and shows it at the next launch, also when the server cannot be reached. A server that takes its questions as a `POST` needs the line `readonly` in each source that is safe to repeat and asks for no change:

```contract
routes nav:
  jobs "/"

type Opened = { scope: string }
type Job = { id: string, title: string }

api work:
  url "https://api.example.com"
  body json
  header "Authorization" "Bearer {token}"
  refusal "error"
  source open(token: string) -> Opened:
    post "/open"
    readonly
  source jobs(scope: string, token: string) -> Job[]:
    post "/jobs"
    readonly

component App:
  state token = "" persist
  resource opened = work.open(token) when token != "" keep
  resource rows = work.jobs(opened.scope, token) when opened.scope != "" keep
  derive ended = failure(opened)?.code == some("signed_out") || failure(rows)?.code == some("signed_out")
  task leave when ended:
    after(1, signOut)
  action signOut:
    token = ""
    nav = reset(nav, path("jobs"))
  view:
    column:
      if token == "" || ended:
        text "Sign in to see your jobs."
      else:
        for job in rows key=job.id:
          text job.title
        if failed(rows) || failed(opened):
          text "Not up to date: the server cannot be reached." role="status"
        button "Sign out" press=signOut
```

- Every input of the request must be known at the launch, so `token` says `persist` and `opened` says `keep` too.
- The token is part of the request. Another person's token never shows these rows.
- **Sign out with `reset`.** The empty token takes the rows off the screen, and `reset` deletes them from the device.
- **Empty the token before you set another person's.** A resource keeps its last answer while it asks again, with or without `keep`. If the token goes from one person's directly to another's, the first person's rows stay on the screen until the new answers arrive. Use two actions: one action is one turn, so with `token = ""` and `token = next` in the same action no resource sees the empty one.
- **Tell an ended session from a lost connection.** This server answers 401 with `{"error": "signed_out"}`. The line `refusal "error"` makes that text the `code` that `ended` reads. Ask every resource for it, because the session can end after `opened` was answered. Without `ended` the screen would tell a person who is signed out that the server cannot be reached.
- A person who loses access while the device has no connection still sees the stored rows, at every launch, until a request reaches the server. Then an answer 401 or 403 to any request with `keep` deletes all stored answers. Do not use `keep` for rows that nobody may see after they lose access.
- **Put a `when` on a request that the server refuses for some people,** if the resource says `keep`. Each 401 or 403 to it would delete the other stored answers too.
- **The server can turn `keep` off.** An answer with `Cache-Control: no-store` or `Vary: *` is not stored, and it deletes the one before it. The app gets the answer as usual, so nothing on the screen tells. On iOS, macOS and Android, the log of a development build names the source and the header, once for each. A release build says nothing. If a launch without a connection shows no rows, look at this header first. If the web page and the server have different origins, the server must name `Vary` in `Access-Control-Expose-Headers`, and `ETag` too for a [`live`](#hold-a-live-request) source. Otherwise the page cannot read them.
- **Give every error a status other than 2xx.** An error with status 200 that fits the declared type is an answer like any other, so it replaces the good rows on the device. If the server has to answer so, let it send `no-store`, which deletes the rows and stores nothing.
- Rows and a `persist` token are stored as plain text, on the web in `localStorage`. A web setting with the scope `window` stays in its tab, so an answer that was asked with one is not stored. An answer that was asked only with a value from that answer is stored.
- An answer longer than 256 KiB is not stored, and it deletes the one before it. All of them together can take 512 KiB. Past that, the web drops the oldest ones.
- A development build of a web page stores no answers, but it does keep `persist` states. Try `keep` there with `exact build web --release`.

### Limit how long a request may take

A server can accept a request and never answer. Without a limit, a web page then waits forever: `pending(names)` stays true and `Failed` never comes. Native hosts give up after limits of their own. Add `timeout` to the source to choose the limit, in milliseconds:

```contract
source items() -> string[]:
  url "https://api.example.com/items"
  timeout 20000

component App:
  resource names = items()
  action again:
    refresh names
  view:
    column:
      for name in names.slice(0, 100) key=name:
        text(name)
      if pending(names):
        text("Loading…")
      elif failed(names):
        text("Could not load the items.")
        button("Try again", press=again)
```

- The limit covers the whole request, from when it leaves until the last byte of the answer arrives. The smallest is 100.
- At the limit the request fails with the code `timeout`. The last answer stays, and a reply that comes later is ignored.
- The `code` of `failure(names)` (read with `match failure(names)` or `failure(names)?.code`) is one of these, or the server's own code: `offline` (a read lost its connection, or Exact proves that no server has the write), `unknown` (a write may have reached the server), `timeout`, `refused` (the host did not allow the request, or the answer was too large), `shape` (the answer does not match the declared type), `storage` (saving or reading on the device failed) or `error` (anything else). End a `match` on it with `case _`.
- After a `shape` failure, the `message` of `failure(names)` says where the answer differs, in a native app and on the web. On the web it is empty when a server rendered the page with that answer.
- Exact does not ask again by itself, except for a [`live`](#keep-a-resource-up-to-date) source.
- On an `api`, `timeout` applies to every source in it. A source can set its own. Give a large upload or download `timeout none`, which leaves it to the host.
- An app that comes back from the background after the limit waits one more second for a reply that has already arrived.
- Native hosts wait as long as `timeout` says, with two exceptions. On iPhone, iPad and Mac a request ends after 120 seconds. In an app with [sign-in](sign-in.md) it also ends after 30 seconds without data there, and after 15 seconds on Linux, except for a picture.
- The limit does not apply to an event stream, which uses `idle_ms`, or to a request that a server makes while it renders a page.

### Show a picture that needs a header

An `image` with an address sends no header of yours. When the picture's server wants one, such as a token, declare a source that answers `Image` and show the resource. This works on the web, iOS, macOS, Android, Windows and Linux.

```contract
source thumb(id: string, token: string) -> Image:
  url "https://photos.example.com/api/{id}/thumb"
  header "Authorization" "Bearer {token}"

component App:
  state userId = "one"
  state token = "demo"
  state shown = ["a1", "a2", "a3"]
  resource pictures = thumb(id, token) for id in shown
  action leave:
    userId = ""
    token = ""
    shown = []
  view:
    column:
      for id, i in shown key=id:
        image (pictures.at(i)?.src ?? "") alt=id width=120 height=120
      button "Sign out" press=leave
```

- `Image` is a built-in record with `src`, `width` and `height`. The two numbers are the picture's own size in pixels, and 0 until it arrives. A `type Image` of your own takes its place, and its source answers JSON.
- `src` is good only while the resource holds the picture. The memory is freed when the item leaves the list, the `when` turns false or another picture replaces it. Read `src` from the resource in the view, and do not copy it to a `state` or save it.
- Each picture keeps its position in the list. Until the first successful reply for `shown.at(i)`, even if the request fails, `pictures.at(i)` holds an empty `Image` with `src` set to `""` and both dimensions set to 0. To show only pictures that have arrived, put `if (pictures.at(i)?.src ?? "") != "":` around the `image` line.
- For a list, give the resource only the items on screen. By default each one makes a request, even when it comes back into the list.
- The picture is decoded away from the thread that draws. On Windows and Linux it can be a PNG, a JPEG or a WebP without animation, and a HEIC or AVIF where the computer has a decoder. On [Linux](platforms/linux.md#show-heic-and-avif-photos), [Windows](platforms/windows.md#use-a-rust-crate) and [the web](../../@main/modules/AUTHORING.md#decode-pictures-on-the-web), a decoder in one of the app's modules reads the formats that the host cannot. Such a picture can have 8 MiB.
- A reply that is an SVG, or that the device cannot decode, fails the resource with the code `error`, and one over 16 MiB with `refused`. On Windows and Linux a HEIC or AVIF over 8 MiB also fails with `error`. `failed` and `refresh` work as for any resource.
- If the app passes a token, clear it at sign-out and empty the list or turn off the resource with `when`.
- On iOS, macOS and Linux, an app with an [account partition](sign-in.md) can leave the token to the data layer. Declare `source thumb(id: string) -> Image`, use `header "Authorization" "Bearer {secret:auth.access_token}"` and call `thumb(id)` for the signed-in account. The data layer refreshes once on a 401. Signing out releases the pictures.
- On [Android](sign-in.md#sign-in-on-android), the same bearer header works for the HTTPS origin of `auth.resource` while the person is signed in. If the provider issued a refresh token, Android renews the access token at most once per request: before sending if the token has expired, or after a 401. After a 401 it asks for the picture once more if it gets a new token. Without a refresh token, sign in again when the access token expires or the activity is recreated.
- On Windows, and on Linux without an account partition, pass the token as a parameter, as in the example. By default the resource asks again when you replace the token. These apps refuse `{secret:…}` in a picture source.
- On the web, your server must allow the page's origin and the header ([CORS](https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/CORS)). Answer the browser's `OPTIONS` request with `Access-Control-Allow-Origin` and `Access-Control-Allow-Headers: Authorization`. Exact follows no redirect, so the header reaches no other server.
- A page's script can read every header it sends, so `{secret:…}` is refused on the web, as in any source. If your site signs in with a cookie, a plain `image` with an address on your site already sends it.
- The source takes no `pointer`, `graphql`, `live`, `next` or `socket` line. A `send` or a `keep` resource cannot use it.

**Ask once for each picture.** An app on the web, Android, iOS, macOS, Linux or Windows can keep its pictures, so that a row that scrolls back, a restart and a new token need no request. Add this to `app.json`. A Windows app can also have [code of its own, writes and streams](platforms/windows.md#keep-pictures-that-need-a-token). Give the app its own `app.id`. Each setting applies only to the host that names it. Other hosts keep their usual behavior.

```json
{
  "app": { "id": "org.example.photos", "name": "Photos" },
  "host": {
    "android": { "pictureCache": { "account": "userId", "sources": ["thumb"] } },
    "web": { "pictureCache": { "account": "userId", "sources": ["thumb"] } },
    "ios": { "pictureCache": { "account": "userId", "sources": ["thumb"] } },
    "macos": { "pictureCache": { "account": "userId", "sources": ["thumb"] } },
    "linux": { "pictureCache": { "account": "userId", "sources": ["thumb"] } },
    "windows": { "pictureCache": { "account": "userId", "sources": ["thumb"] } }
  }
}
```

- Set `account` to the name of a string state on the root component. Supply the signed-in account's stable, unique ID at launch. The example uses `"one"`. On Android, iOS, macOS, Linux, Windows and the web, an empty ID clears all saved pictures, even at launch. If your app learns the ID after launch, keep it between visits with `state userId = "" persist`. On sign-out clear the ID, the token and the list together, as in `leave`.
- List only sources that answer `Image` and send the token in `Authorization` as above. A fixed `Accept` is the only other header allowed. Use a new URL when a picture changes. The key includes the account, source name and full URL. It leaves out the bearer header.
- Use this only for pictures the account may read offline. The app saves the encoded pictures without encryption. A hit needs no server check. A `refresh` discards the saved copy and asks again. The app skips replies marked `no-store`, `no-cache` or `max-age=0`, and those that vary on anything except `Accept-Encoding`.
- The app keeps up to 4,096 pictures or 128 MiB across accounts, whichever comes first. The oldest pictures go first.
- On Android, pass the token as a parameter. Build the app from an Exact checkout on macOS or Linux without `--host-pack`. The app stores pictures in its private cache folder. Android can reclaim that space, in which case the app downloads the picture again.
- On iOS and macOS, use a standalone app with an account partition or without a collection. Its windows share the app's caches directory. Signing out in one window clears the saved pictures for all of them. The system may reclaim this space. Run `exact check ios` or `exact check macos` to check your settings.
- On Linux and Windows, development and installed apps have separate stores. On Linux only the first open copy of the app uses the store. Another copy asks the server for its pictures, and signing out in either copy empties the store.
- On the web, tabs with the same origin and `app.id` share the [browser's store](https://developer.mozilla.org/en-US/docs/Web/API/CacheStorage), including development and release builds. Signing out in one tab empties it. Serve the page over HTTPS. `localhost` works too. The browser needs [Web Locks](https://developer.mozilla.org/en-US/docs/Web/API/Web_Locks_API) to save pictures.
- A browser can delete what a site stores, for example when the disk is full. Safari does so for a site that [nobody has used in seven days of browsing](https://webkit.org/blog/10218/full-third-party-cookie-blocking-and-more/), and a private window there forgets the pictures on a reload. The page then asks the server again.
- On the web a reply may also vary on `Origin`. A page reads the `Vary` of another origin only if the server names it in `Access-Control-Expose-Headers`.
- On Linux the app can also send with POST and use `contextmenu`, `transition`, `openURL` and `exactViewport()`. [Install the presenters](platforms/linux.md#keep-pictures-between-launches) with the store. On Windows, see [which apps need the picture cache runner](platforms/windows.md#keep-pictures-that-need-a-token). Run `exact check android`, `exact check web`, `exact check linux` or `exact check windows` to check the sources and the window.
- On iOS, macOS and Linux, if your app has an [account partition](sign-in.md), leave out `account`, as in `"pictureCache": { "sources": ["thumb"] }`, and use the secret named by `auth.secret` in each source, as in `header "Authorization" "Bearer {secret:auth.access_token}"`. The app keeps pictures for the account that signed in. Signing out deletes them.

[Answer a picture](testing.md#answer-a-picture) shows how a test gives the reply.

### Keep a resource up to date

Add `live` to a source, and a resource that reads it shows other people's changes without a timer or a `refresh`. A change usually appears within about a second, plus the time your server takes to answer.

```contract
type Message = {
  id: string,
  text: string,
}

source messages(room: string, token: string) -> Message[]:
  url "https://api.example.com/rooms/{room}/messages"
  header "Authorization" "Bearer {token}"
  live

source post(room: string, token: string, text: string) -> Message:
  url "https://api.example.com/rooms/{room}/messages"
  method "POST"
  header "Authorization" "Bearer {token}"
  body json

component App:
  state token = "example"
  resource feed = messages("lobby") with token
  mutation sent as shape Message refreshes feed
  action hello:
    send sent = post("lobby", token, "Hello")
  view:
    column:
      for m in feed key=m.id:
        text(m.text)
      if sent is Pending || pending(feed):
        text("Hello")
      button("Say hello", press=hello, disabled=sent is Pending)
```

- Exact asks again one second after an answer that changed nothing, and 250 ms after one that did. Only a different answer redraws the screen. These asks never set `pending(feed)`.
- Your server can show a change sooner, with fewer requests. See [Hold a live request](#hold-a-live-request).
- When a `send` to a declared `source` settles, every live resource on screen asks again. If a request for the resource is already out, its answer may be older than the write, so Exact drops it and asks once more when that request ends. If [your server holds the request](#hold-a-live-request), Exact replaces it once it has been out for a second. To replace either as soon as the write settles, name the resource in the mutation's `refreshes`, as above.
- A write does not restart a resource that is waiting after a failure or has stopped after a refusal, as described below, unless the mutation names it in `refreshes`.
- A `send` to a module or to a function in `app.ts` does not make a live resource ask again. If the call changes the resource's answer, name the resource in the mutation's `refreshes`.
- Two live resources that one change on the server alters get their new answers separately, in either order. Do not take the answer of one as a sign that the other is new. [Announce what other people change](accessibility.md#announce-what-other-people-change) shows what goes wrong and how to write it.
- To show a write before its answer, keep its row on screen while the mutation or a read in its `refreshes` is pending, as above. For a value that a person switches, see [Show a change before the server has it](#show-a-change-before-the-server-has-it).
- After a lost connection, a timeout or a 408, 429 or 5xx status, the last answer stays. Exact asks again after 1, 2, 4 and up to 30 seconds. `failed(feed)` becomes true at the second failure in a row and false at the next answer. After an argument changes it becomes true at the first, while `feed` still reads the answer for the earlier argument and `current(feed)` is false.
- Any other 4xx status sets `failed(feed)` and stops the asks until an argument or token changes or something refreshes the resource.
- Exact stops asking when the resource leaves the screen, its `when` turns false or the page is hidden. It asks at once when the page returns.
- After several failures, a resource need not wait out its 30 seconds. If the early ask fails too, the waits start again at 1 second. The resource asks at once when:
  - Another resource gets an answer from the same server. A write does not count, and neither do the repeat answers of another live resource that is working.
  - The browser is back online.
  - The app returns to the front on iOS.
  - The app's window gets the focus on macOS, Android or Windows, or on Linux if the app reads `exactPage()`.
- Native hosts do not notice that the connection is back while the app stays in front, so a resource can wait up to 30 seconds there. To ask one second after the network returns, give the live resource the `reconnected` task of [Keep what loaded when a request fails](#keep-what-loaded-when-a-request-fails). A button that runs `refresh` asks at once.

Every screen that shows a live resource sends about one request a second unless your server holds the requests, so give each one an answer that is cheap to compute. Writes sent more often than the server can answer delay other people's changes until a pause.

On iOS, macOS, Android, Linux and Windows, declare a live resource in the root and `provide` its value. A live source that a route's screen or a row of a `for` reads is asked only once there, and `exact check` warns about it (`lower-live-page`). The web keeps those up to date too.

`live` works on a source that only reads: a `GET`, a `POST` or a GraphQL query. Its resource holds one answer. For a `send`, a resource with `for` or `pages`, a collection or a placeholder, declare a second source without `live`. [Keep a long list up to date](#keep-a-long-list-up-to-date) uses both for one list. [Test a live read](testing.md#test-a-live-read) shows how a test moves the clock.

#### Hold a live request

A server that sends an `ETag` with its answer can hold the next request until the answer changes. Exact then sends `If-None-Match` with that tag, and `Prefer: wait=7`:

- If the current answer has another tag, reply with it at once.
- If not, wait until the answer changes. After 7 seconds without a change, reply with the same `ETag` and any short body, such as `{}`. Exact does not read that body. For a `GET` you can send status 304 instead.

Hold only a request that has `Prefer: wait`. A browser also sends `If-None-Match` by itself, for an answer that it stored, and that request must not wait.

Exact asks again at once after a held reply. A server that ignores `Prefer` is asked about once a second, as before.

If the web page and the server have different origins, the server also sends these headers with every reply:

- `Access-Control-Expose-Headers: ETag`
- `Access-Control-Allow-Headers` with `If-None-Match` and `Prefer`
- `Timing-Allow-Origin` with the page's origin, which lets the page see that the server uses HTTP/2 or HTTP/3

Chrome and Firefox also send an `OPTIONS` request before each one that is held. Safari does so less often.

With [sign-in](sign-in.md) that uses a cookie, a 304 needs `Exact-Login` like any other answer.

Use HTTP/2 or HTTP/3 for a server that holds requests. Most hosting services and proxies do so for browsers and apps, even when your own code behind them answers over HTTP/1.1. A web page, an iOS or macOS app and an Android app then have the server hold every live resource, up to 50 at a time in an app. Android needs version 14, or 12 or 13 with recent system updates. Each held request stays open, so check how many your server or hosting plan allows and whether it bills their time. A server also limits the concurrent streams of one connection, usually to 100 or more. If you lower that limit, keep it well above the number of live resources. Otherwise a write waits until a held request ends. Apps on Linux and Windows hold none.

Over HTTP/1.1 each request keeps a connection, and a browser opens only six to a host and iOS four. A web page then has the server hold one live resource, and an app two. Exact asks for the others about once a second, so another person's change can show a second or more later. This is what you see with a development server without HTTPS, and on an older Android. If six windows of one browser show the page over HTTP/1.1, the held requests can take all six connections, and a write or another read then waits for several seconds.

You cannot name the resources that are held over HTTP/1.1. A resource can be held once it has an answer with an `ETag`, so the first to get one are held. When the answer of a held one changes, another can take its place. If your server has only HTTP/1.1, keep `live` on at most two sources for each screen, the ones whose changes a person waits for:

- Give a resource that only one screen shows a `when` with that screen, as in `when top(nav).name == "chat"`.
- Answer several small reads from one source.
- Take `live` off a source if a live answer can tell that it changed. Pass a count or a time from the live answer to it as an argument, such as `ward.notes(room.noteCount)`. The resource then asks when that value changes.

### Keep a long list up to date

A resource with `pages` cannot be live, so use two resources for a list that is both long and shared. A live one holds the first page. One with `pages` loads the rows after it when the reader asks for more.

```contract
type Post = {
  id: string,
  at: number,
  text: string,
}

type Posts = {
  items: Post[20],
  next: string?,
}

source newest() -> Posts:
  url "https://api.example.com/newest"
  live

source postsAfter(after: string) -> Posts:
  url "https://api.example.com/posts?after={after}"

component App:
  state start = ""
  state top: Post[20] = []
  state passed: Post[20] = []
  resource first = newest()
  resource older = postsAfter(cursor ?? start)
    pages cursor: string
    next page => page.next
    limit 10
    when start != ""
  derive end = first.items.at(-1)?.at ?? 0
  derive left = top.concat(passed).filter(p => p.at <= end && !first.items.some(q => q.id == p.id))
  derive newer = first.items.concat(left)
  derive rows = newer.concat(older.map(page => page.items).flat().filter(p => !newer.some(q => q.id == p.id)))
  task follow key=first.items.map(p => p.id).join(" "):
    change(settle)
  action settle:
    if first.next != none && left.length <= 20 && first.items.some(p => top.some(q => q.id == p.id)):
      passed = left.slice(0, 20)
    else:
      passed = []
      start = first.next ?? ""
    top = first.items
  action loadMore:
    more older
  view:
    scroll(height=400):
      column(gap=8):
        for p in rows key=p.id:
          text(p.text, testId=`post-${p.id}`)
        if pending(older) || pendingMore(older):
          text("Loading…", role="status")
        elif hasMore(older):
          button("Load more", press=loadMore, testId="more")
```

The two overlap or leave a gap when a row moves between them, so the app handles three cases:

- **A new row pushes one off the end of the first page.** The older pages begin after that row, so neither resource holds it. `left` finds it, and `settle` keeps it in `passed`. A row that disappears from above the end of the page was deleted, and is dropped.
- **An older row moves up to the first page**, for example after an edit. Both resources hold it. `rows` takes the newer copy, so the row is not shown twice.
- **More rows arrive at once than a page holds**, for example while the app was in the background. Nothing on the new first page was on the last one, so there may be rows between them that the app never read. `settle` then moves `start`, which clears the older pages and loads them again from the new end. It does the same when `passed` is full.

`next` must name the last row, such as its time or id. With a row count for a token, each new row would move every older page by one. Only the first page is live. The older pages show what they held when they were asked for, so after a write that can change them, run `refresh older` or name `older` in the mutation's `refreshes`. A row in `passed` stays as it was when it left the first page, until the older pages start again.

```contract-test
test "A post that leaves the first page stays in the list":
  answer fetch "https://api.example.com/newest" with 200 {"items":[{"id":"4","at":4,"text":"four"},{"id":"3","at":3,"text":"three"}],"next":"3"}
  answer fetch "https://api.example.com/posts?after=3" with 200 {"items":[{"id":"2","at":2,"text":"two"},{"id":"1","at":1,"text":"one"}],"next":null}
  reload
  clock settle
  expect text "post-1" == "one"
  answer fetch "https://api.example.com/newest" with 200 {"items":[{"id":"5","at":5,"text":"five"},{"id":"4","at":4,"text":"four"}],"next":"4"}
  clock +1000
  expect text "post-3" == "three"
```

### Keep a preview while the selected day loads

A diary loads the days beside the selected one. Call one function for both resources:

```text
component App:
  state date = "2026-12-23"
  resource near = loadDay(account, d) for d in beside(date) key=`${account}:${d}` as shape Day
  resource selected = loadDay(account, date) as shape Day
  view:
    column:
      if current(selected):
        text selected.title
      else:
        text "Loading"
```

When `date` moves to a neighbour, `selected` takes the answer that `near` holds for that day, in the same update. `current(selected)` is true at once. `pending(selected)` is also true, because `selected` still asks, and the new answer replaces the one it took. The day that was selected passes to `near` the same way.

A resource takes an answer only from another resource of its component that calls the same function with equal arguments and has not failed. The answer must be on hand when the arguments change: Exact keeps no answers that no resource holds. While a source in `dataActor` still sends values to a resource, no other resource starts from them. Pass the account as an argument, as here, so that one account never shows the answer of another.

### Load more pages

Add a `pages` block to a resource to load a list one page at a time. This source returns up to 20 articles and a token for the next page.

```contract
type Article = {
  id: string,
  title: string,
}

type ArticlePage = {
  items: Article[20],
  next: string?,
}

source articles(after: string) -> ArticlePage:
  url "https://api.example.com/articles?after={after}"

component App:
  resource feed = articles(cursor ?? "")
    pages cursor: string
    next page => page.next
    limit 10
  derive rows = feed.map(page => page.items).flat()
  action loadMore:
    more feed
  action tryAgain:
    retry feed
  view:
    scroll(height=400):
      column(gap=8):
        for a in rows key=a.id:
          text(a.title)
        if pending(feed) || pendingMore(feed):
          text("Loading…", role="status")
        elif failed(feed) || failedMore(feed):
          button("Try again", press=tryAgain, testId="retry")
        elif hasMore(feed):
          button("Load more", press=loadMore, testId="more")
        elif capped(feed):
          text("Showing the first 10 pages")
        else:
          text("End of list", testId="end")
```

- `pages cursor: string` names the page token and gives its type. Only the source's arguments can read it. It is `none` for the first request, so `cursor ?? ""` sends an empty string.
- `next page => page.next` reads the next token from a reply. `none` ends the list.
- `limit 10` loads at most 10 pages. Every `pages` block needs a positive integer limit. Even an empty page counts.
- For a source from `app.ts`, put `as shape Type` on its own line after `limit`.

The value of `feed` is a list of pages, empty until the first one arrives. `feed.map(page => page.items).flat()` joins their rows.

An [async generator in `app.ts`](../../@main/modules/AUTHORING.md#follow-a-stream-in-each-row) can keep each loaded page live. Each `yield` replaces that page. If its next token stays the same, later pages keep their streams. If it changes, Exact asks for those pages again in order and keeps each old page visible until its replacement arrives. A token of `none` removes all later pages and closes their streams. An error keeps the last value. Once a stream opens, failure messages name the page, counting from 1. If several pages fail, `retry feed` retries the first failed page.

In an action, `more feed` asks for the next page. It does nothing while a page is already on its way, after a failure, at the end of the list or at the limit. During a `refresh` or a retry of the first page, the request for the next page waits until the first page and any replacements arrive. If the refresh fails, that request is dropped. `retry feed` repeats the request that failed and keeps the pages already loaded. `refresh feed` asks for the first page again and shows the old pages until it arrives.

| Function | Result |
| --- | --- |
| `pending(feed)`, `failed(feed)`, `failure(feed)` | The state of the request for the first page. |
| `pendingMore(feed)`, `failedMore(feed)`, `failureMore(feed)` | The same for a later page. `pendingMore` is also true while that request waits for a `refresh`. `failureMore` returns `Failure?`. |
| `hasMore(feed)` | True when there is another page and the limit is not reached. |
| `capped(feed)` | True when the limit stopped the list before its end. |

If the API takes a numeric offset and returns `hasMore: bool` in place of `next: string?`, change the source parameter to `after: number`. Give `next` a second parameter for the offset that requested this page. It is `none` for the first page.

```text
resource feed = articles(cursor ?? 0)
  pages cursor: number
  next (page, prev) => page.hasMore ? some((prev ?? 0) + page.items.length) : none
  limit 10
```

- Changing another argument, such as a search query, clears the pages and starts again at the first page. An answer or a record that the arguments or `next` read counts as a whole: with `articles(floor(latest.revision / 100), cursor)`, every new answer of `latest` starts the list again. Read the value through a derive, as in `derive cutoff = floor(latest.revision / 100)`. Then only a new `cutoff` starts it again.
- When a `when` condition turns false, the list clears and waits for the condition to become true again. A change that leaves the condition true keeps the pages.
- If a later page returns the same token that asked for it, the request fails with the code `pagination`.
- A paginated resource takes no `else`, `with`, `keep` or `for`.
- A route's screen cannot declare one (`syntax-resource-pages-for`). Declare it in the root component, and pass its pages and actions to the screen as props.

When an answer holds a list of 50 rows or more, or one without a maximum, beside an optional `next`, and nothing reads `next`, `exact check` warns that the rows after the first page are not shown (`lower-first-page-only`). One warning names every such list of the app. A resource that asks with the `next` of another is left out. The compiler does not know how many rows an argument such as `limit` lets through. If an answer can hold only a few, give its list a maximum below 50, as in `rows: Row[10]`.

To load pages as the reader scrolls, call `loadMore` from `reachend` on a [virtualized list](interactions.md#long-and-grouped-lists).

### Send a mutation

`mutation name as shape Type` holds the reply of a write (the `as shape Type` clause is required on mutations even though top-level record types use `type` instead of `shape`). An action sends it with `send name = source(args)`.

Declare the mutation in the row component to let two rows save at once. Each key has its own `pending`, failure and reply. Removing a row leaves accepted writes running and drops their replies. Adding the same key again starts a fresh row.

To allow only one claim at a time across the list, declare the mutation in the root. The root can refresh the list and tell each row whether its claim is pending.

```contract
type Dish = { id: string, name: string }
type Saved = { ok: bool }
api potluck:
  url "https://api.example.com"
  source dishes() -> Dish[100]:
    get "/dishes"
  source claim(id: string) -> Saved:
    post "/claim"
    body json

component App:
  state sending = ""
  state problem = ""
  resource items = potluck.dishes()
  mutation claimed as shape Saved
    refreshes items
    then done
    on failed(e):
      problem = "Could not save. Try again."
  action take(id: string):
    if !pending(claimed):
      sending = id
      problem = ""
      send claimed = potluck.claim(id)
  action done:
    sending = ""
  view:
    column:
      for dish in items key=dish.id:
        DishRow(dish=dish, busy=pending(claimed) && sending == dish.id, problem=(sending == dish.id ? problem : ""), take=take)

component DishRow(dish: Dish, busy: bool, problem: string, take: action(string)):
  view:
    row:
      text(dish.name)
      button(busy ? "Saving…" : "I'll bring it", disabled=busy, press=take(dish.id))
      if problem != "":
        text(problem)
```

The clauses of a mutation go under it in this order: `queue` or `parallel`, `refreshes`, `then` and `on failed(e):`. The first line takes no `:`, and the actions of `on failed(e):` go on the lines below it, indented once more.

- `refreshes items` asks the named resources again after a reply or a failure. Name a local resource or one passed directly through a prop or an injection. See [Refresh a page from its sheet](#refresh-a-page-from-its-sheet).
- `then act` calls an action after a reply with a 2xx status and the declared shape. If the reply says that the server did nothing, as in `{"kind":"Busy"}`, `then` still runs, so test the reply there. A backend's refusal, such as "only the crew may do this", is also such a reply: `on failed` does not run, and no check warns you if no action reads it. An action such as `action act(r: Reply):` receives that reply.
- Give each mutation its own action after `then` when the action has to know which of them answered, and put what they share in another action that both call. Each mutation keeps its last reply, so in one action with `if accepted(added)` and `elif accepted(removed)`, the first branch stays true after the first addition and later removals take it too (`lower-shared-then`).
- `on failed(e):` runs its actions when the request fails, such as after a lost connection or a 503 status. `then` does not run. So say there that it failed, and set back what the action set before the send, such as a state that turns buttons off. A "could not" message in the action of `then` is not shown after a lost connection. In a chain, where each `then` sends the next request, every mutation needs its own `on failed`. `exact check` names the requests that a person starts and whose failure nothing reads (`lower-unheard-failure`).
- A server that limits the bytes of a text refuses a longer one every time, so "Try again" does not help. `maxlength` counts UTF-16 code units, and one can take 3 bytes in UTF-8. Set `maxlength` to a third of the limit, or count the bytes of the text that you send.

  Text can grow when the app changes it before the send. Set `maxlength` to a sixth of the limit for `toUpperCase`, a ninth for `foldAccents`, `foldLatinAccents` or `normalize`, and a 33rd for `normalize` with `"NFKC"` or `"NFKD"`. If the app makes several of these changes, use the smallest fraction. To count the bytes instead, pass the changed text to this function:

  ```text
  fn byteLength(text: string) -> number = 2 * encodeURIComponent(text).replaceAll("%", "").length - encodeURIComponent(text).length
  ```

  A generated client can write the limit after a field, as in `title: string, // 1 to 120 bytes.`. `exact check` then names each field whose typed text can pass that limit (`lower-byte-bound`).
- **Hold a write until what it sends is there.** A resource can wait with `when opened.scope != ""`, but a `send` cannot. A person who presses before `opened` has answered sends an empty `scope`, and the server refuses it. Disable the button until then: `disabled=(opened.scope == "" || pending(saved))`.
- The mutation keeps its last reply while a new request is in flight. Test `pending(saved)` before an action or a timer reads the reply.
- By default, a second `send` replaces the request that is in flight, and one path through an action can send that mutation only once (`analyze-send-twice`). `mutation saved as shape Reply queue` sends requests one at a time in order, and `mutation saved as shape Reply parallel` runs sends together without cancelling earlier ones; both are exempt from `analyze-send-twice`. A `queue` keeps the sends that wait in memory only: they are lost when the app quits or its page closes. Keep a write that must not be lost in a [`persist`](data.md#save-a-small-value) state until the server has it, as [Send text as a person types](data.md#send-text-as-a-person-types) does.
- When several rows send one `parallel` mutation, add a key to each send: `send archived = archive(id) key=id`. `pending(archived, id)` is then true only for the rows that are waiting, and `on failed(e, id):` receives the key of the send that failed. The key is not part of the request.
- A `parallel` mutation shows only the latest send that ended, so a reply that another overtakes never reaches `saved`. Its `then` action receives every reply instead: with `mutation saved as shape Reply parallel then landed`, `action landed(reply, id):` runs once for each reply, in the order they arrive, with the key of its send. Without `key=` on the sends, write `action landed(reply):`. An action without the reply parameter is refused (`type-parallel-then`).
- The action in `then` cannot send its own mutation again (`analyze-then-self-send`). To send several writes in order, declare the mutation `queue` and send each write from the action that makes it. The next one goes out when the one before it answers. For the items of a list, see [Send a write for each item of a list](#send-a-write-for-each-item-of-a-list).
- Setting the mutation, as in `saved = none`, cancels its default send that is in flight. If that send’s reply still arrives, Exact drops it: `saved` stays `none`, and neither `then` nor `on failed` runs. The server may already have taken that request, so the resources named by `refreshes` are asked again once no other send that refreshes them is pending. With `queue` or `parallel`, `saved = none` only clears the value. The sends continue, and the next reply sets `saved` again. A `change` or `after` task that waits for such a resource, as in `when !pending(items)`, and sets the mutation would then run again. The compiler refuses it (`analyze-change-cycle`) unless its gate also requires that no send is pending, or its action itself decides whether the task runs again. Gate or key it on the resource's value instead. In the mutation's `on failed` handler, `saved = none` only clears the failure.
- `added is Pending` is true while the request is in flight, which stops a second press from sending again. For a switch, which should answer every press at once, see [Show a change before the server has it](#show-a-change-before-the-server-has-it).
- Give a write's source a [`timeout`](#limit-how-long-a-request-may-take), or on the web a write that never gets an answer stays pending.

For a mutation over a declared HTTP source, only Exact's own `offline`, with an empty `reason`, proves that no server has the write: none received all of it, or the only server that did refused it with 401 without applying it. A function in `app.ts` or compiled code can throw `offline` with an empty `reason`; this gives no proof. A lost connection gives `unknown`: the server may have made the write or may still be working on it. A 502 or 504 response without the server's own reason also gives `unknown`. After `unknown` or `timeout`, check the server's state before repeating the write. A resource still reports a lost connection as `offline`. On the web, only rejection of `fetch` itself can prove the write unsent, and only when `navigator.onLine` was false just before the request started. A signed-in page may wait before `fetch`, so it reports `unknown` even when the write was not sent.

- Say "We could not confirm that this was saved", not that it failed.
- `refreshes` asks at once, so its answer can show the state from before the write landed. It is not proof either way.
- Send again only if the server ignores a repeat. Put an id in the request that stays the same each time you send that write, and have the server skip an id it has seen.
- Give a write its own method. Apple platforms and browsers may send a `GET` again by themselves, also with an `X-HTTP-Method-Override` header.
- A late reply never reaches a newer send.
- In a `queue`, the next send leaves as soon as the one before it ends, even at its limit or after a lost connection. The server may still be working on the earlier write and can apply the two in either order. If the order matters, send a sequence number for the server to check.

For an editor that saves as the person types, see [Send text as a person types](data.md#send-text-as-a-person-types). It keeps the unsent words through a lost connection, a closed screen and a relaunch.

#### Show a change before the server has it

A switch that shows the server's value answers a press only when the server does, and a second press before that sends the same value again. Keep each pressed row in a state, show it in place of the server's row, and drop it when the write and the read after it have ended:

```contract
type Track = { id: string, name: string, muted: bool }
type Saved = { ok: bool }
api studio:
  url "https://api.example.com"
  source tracks() -> Track[8]:
    get "/tracks"
    live
  source mute(id: string, muted: bool) -> Saved:
    post "/mute"
    body json

component App:
  state pressed: Track[8] = []
  state problem = ""
  resource tracks = studio.tracks()
  mutation saved as shape Saved queue
    refreshes tracks
    on failed(e):
      problem = "Could not save. Try again."
  derive shown = tracks.map(t => pressed.find(p => p.id == t.id) ?? t)
  task settle when pressed.length > 0 && !pending(saved) && !pending(tracks):
    after(1, drop)
  action toggle(track: Track):
    let next = track with { muted: !track.muted }
    problem = ""
    pressed = pressed.filter(p => p.id != next.id).concat([next])
    send saved = studio.mute(next.id, next.muted)
  action drop:
    pressed = []
  view:
    column:
      for track in shown key=track.id:
        button `Mute ${track.name}` aria-pressed=track.muted press=toggle(track)
      if problem != "":
        text(problem)
```

- `queue` sends every press, in order. Without it, a press on one row cancels the write of another.
- Write `refreshes tracks` for a `live` read too. It makes `pending(tracks)` true until an answer that is newer than the write arrives. The repeated asks of a live read do not set it.
- After a failure the row shows the server's value again.

#### Send a write for each item of a list

An action has no `for`, and one path sends a mutation once. If you can change the server, give it one request that takes the whole list, so that it can save every item or none.

Otherwise keep the ids that wait in a state, and let a task send the next one when the last one has answered. After a failure this app stops and reads the list again:

```contract
type Dish = { id: string, name: string }
type Saved = { ok: bool }
api potluck:
  url "https://api.example.com"
  source dishes() -> Dish[100]:
    get "/dishes"
  source claim(id: string) -> Saved:
    post "/claim"
    body json

component App:
  state waiting: string[100] = []
  state problem = ""
  resource items = potluck.dishes()
  mutation claimed as shape Saved
    then landed
    on failed(e):
      waiting = []
      problem = "Not every dish was saved. Check the list."
      refresh items
  task next when waiting.length > 0 && !pending(claimed):
    after(1, claimNext)
  action claimAll:
    problem = ""
    waiting = items.map(d => d.id)
  action claimNext:
    send claimed = potluck.claim(waiting.at(0) ?? "")
  action landed:
    let rest = waiting.slice(1)
    waiting = rest
    if rest.length == 0:
      refresh items
  view:
    column:
      button "Bring them all" press=claimAll disabled=(waiting.length > 0)
      text `${waiting.length} left` role="status"
      text problem role="alert"
```

A `change` task cannot do this, because its action would change its own key (`analyze-change-cycle`). A function in `app.ts` can [send the requests from a loop](typescript.md#what-a-function-can-use) instead, on the hosts that let it use `exact:http`. The app then gets one result for the whole list.

#### Refresh a page from its sheet

Two components that ask the same source hold two answers. To refresh the list behind a sheet, declare the resource once and pass its name directly. Here the editor receives `notes` as `entries`. Each time a save settles, the root asks for the list once.

```contract
source listNotes() -> string[]:
  url "https://save.example/notes"
source write() -> string:
  url "https://save.example/save"
  method "POST"
routes nav:
  edit "/" Editor
component App:
  resource notes = listNotes() as shape string[]
  provide:
    entries = notes
  view:
    main:
      text notes.slice(0, 100).join(", ") testId="list"
      outlet
component Editor:
  inject:
    entries: string[]
  mutation saved as shape string refreshes entries
  action save:
    send saved = write()
  view:
    button "Save" press=save testId="save"
```

When you call the editor yourself, write `Editor(entries=notes)` and declare `entries: string[]` as a prop. You can forward that name through other components. A view `let`, a prop default and an expression such as `notes.slice(0)` supply only a value. Pass the resource and slice it in the editor instead.

If a screen owns the resource, the save refreshes every open visit of that screen. A row in a `for` can pass its answer to a child for display. To let the child refresh the list, declare the list resource in the root and pass it directly.

### Data from a file at build time

`data name: Type from "./file.json"` reads a `.json`, `.md` or `.txt` file in the app's folder when the app compiles. A `.json` file is checked against `Type`, while `.md` and `.txt` files must have type `string`. Together with `render=build` and `pages=`, it prerenders one static page for each item.

```json articles.json
[
  { "slug": "intro", "title": "Introduction" },
  { "slug": "guide", "title": "Guide" }
]
```

```contract
type Article = {
  slug: string,
  title: string,
}

data articles: Article[] from "./articles.json"

routes nav:
  home "/" render=build HomePage
  article "/articles/:slug" render=build pages=articles.map(a => a.slug) ArticlePage
  notfound render=build

component App:
  view:
    column:
      outlet

component HomePage:
  view:
    main:
      for a in articles key=a.slug:
        link(href=path("article", a.slug)):
          text(a.title)

component ArticlePage(slug: string):
  derive article = articles.find(a => a.slug == slug)
  view:
    match article:
      some(a):
        h1(a.title)
      none:
        text("No such article")
```

`exact --static-web build` writes one HTML page for each slug that `pages=` gives. A slug that `pages=` does not give shows the `notfound` page.

### Collections

`collection notes: Note key id origin:` declares a set of records that the app keeps, keyed by `id`. A collection can also be backed by a source with `from source()`.

- In an action, change records with `write notes.add(...)`, `write notes.put(...)`, `write notes.set(key, ...)` or `write notes.remove(key)`. Use `write result = notes.add(...)` to inspect `pending(result)`, `failed(result)` and `failure(result)`.
- Read the rows in one `list virtualized=true` with literal `height` and `estimated-item-height`. Write `for row in notes:` without `key=` because the collection already declares its key (`type-collection-window`).

To [keep each account's notes separate](sign-in.md#keep-records-per-account), add `partition account keep-sealed` to the collection, declare `resource account = exactAccount()` in the root component and configure `auth` in `app.json` as in the [Notes example](notes.md).

Use `exact check <host>` to check the collection for a specific host.

| `origin` collection | Accepted by `exact check` | Refused by `exact check` |
| --- | --- | --- |
| Unpartitioned | `ios`, `macos`, `linux`, `android` | `web` |
| Partitioned by account | `ios`, `macos`, `linux` | `web`, `android` |

## Time and localization

### Timers

To display a countdown on iOS, macOS or Android, use [a time label and an interval bar](controls.md#sliders-and-progress). The host updates them without calling an action.

Declare a timer with `task`. Each use of a child component gets its own timer. In an `if` or view `match` arm, hiding an unkeyed child stops the timer and preserves the child's state. The task and state initializers can only use values available at the root.

A component in a tab panel can own a task when all of these are true:

- The panel is outside every route's screen and every other tab panel.
- No `for`, `if` or `match` surrounds the panel or the component.
- Neither the component nor a component around it has a `key=`.

Its timers and requests do not wait for its tab to be selected, and they continue while another tab is selected.

A route's screen can own a task, and each visit gets its own timer. So can a child that supplies the page element. A child inside that element needs a `state` of its own and a task without scheduling options. If it declares a mutation or a data resource, keep the task on the screen or in the root. See [Pause while a page is covered](#pause-while-a-page-is-covered). tvOS refuses these tasks. A component in an optional `match` arm of the root cannot own a task (`syntax-child-request-place`).

When a component cannot own the task, declare the task and the state that it uses in the root. Pass them to a component in a panel or an arm as props, and to a screen with [`provide` and `inject`](#provide-and-inject). Here the root saves a note half a second after the last edit on its screen:

```contract
routes nav:
  notes "/" Notes:
    note "/note" Note

component App:
  state draft = ""
  state saved = ""
  provide:
    draft = draft
    saved = saved
    edit = edit
  task autosave when draft != saved key=draft:
    after(500, save)
  action edit(text: string):
    draft = text
  action save:
    saved = draft
  action follow(url: string):
    nav = go(nav, url)
  view:
    main(navigationKey=`${top(nav).id}`, navigate=follow, width="100%", height="100%"):
      outlet

component Notes:
  view:
    column(position="absolute", inset=0, padding=16):
      link(href="/note"):
        text("Open the note")

component Note:
  inject:
    draft: string
    saved: string
    edit: action(string)
  view:
    column(position="absolute", inset=0, gap=8, padding=16):
      input(value=draft, aria-label="Note", input=edit)
      text(draft == saved ? "Saved" : "Not saved yet", role="status")
```

A [keyed child](#start-a-component-again-for-each-record) owns its state, reads, mutation results and timers until its key changes or it leaves the view. It can own any task, also without a `state`.

A keyed `for` row can call a timed child directly in a `column` or a virtualized list, if the child declares a `state`. Without one, the compiler refuses the call (`syntax-child-request-place`), so add a state even if nothing reads it. For a non-virtualized list, set `listStyle="none"` and call the child directly in the loop. If that list also has `reorderdrop`, wrap the call in a `column`, `row` or `view` with a fixed `width` and `height`.

Moving a row or editing a prop preserves a `mount` deadline. Removing the row cancels its timer. In a virtualized list, native hosts discard the timer with the row's state when it leaves the mounted window. Scrolling back starts a fresh timer. On the web, stateful rows keep their state and timers offscreen.

A row can follow a value from its parent. In `task follow key=selected:` with the body `change(sync)`, each row runs `sync` when it mounts and after `selected` changes. Moving a row does not run it.

A `change` task does not run in the same step as the action that changed its key. The app runs it right after. In a test, write `clock settle` after the `tap`, because [`clock data`](testing.md) lands replies and runs no timers.

`every(ms, action)` calls the action again and again, and `after(ms, action)` calls it once. `change(action)` calls it when the task starts and again after the value of `key=` changes. To do nothing the first time, let the action compare the key with a state that holds the last one it handled. A `mount` task starts at launch or when its arm appears. `when cond` runs the task only while the condition is true, so you start and stop it with a state. A task holds one timer: for two `after` lines, write two tasks.

```contract
component App:
  state now = 0
  state saved = false
  task tick mount:
    every(1000, step)
  task hide when saved:
    after(2000, clear)
  action step:
    now = performanceNow()
  action save:
    saved = true
  action clear:
    saved = false
  view:
    column(gap=8):
      text(`Seconds since launch: ${floor(now / 1000)}`)
      button("Save", press=save)
      if saved:
        text("Saved", role="status")
```

`performanceNow()` is the time in milliseconds since the app started, so a timer stores it in state, and a derive that reads that state updates on each tick. Run `contract vocab timers` for timer options, and `exact check` to see whether a host runs them.

On iOS, macOS, Android and Windows, `performanceNow()` also counts the time that the device sleeps. On iOS and Android, a timer that comes due during sleep runs once when the app returns to the front, and on macOS when the Mac wakes. On Linux and in most browsers, `performanceNow()` and the timers stand still during sleep. To measure across sleep on every host, for example to lock an app that was left for a minute, compare two readings of the [current time](#the-date).

### Pause while a page is covered

A screen can call a timed component directly as its whole view, even if the component has a `slot`. The view must lead to one element. It can pass through `let`, `with style` and components that forward the call. In the example below, `Reader` supplies a link to `Frame`. The frame’s `column` is the page element. Its timer calls the `tick` action prop without arguments. Going Back from the reader ends its timer.

A screen in the stack keeps its state, timers and requests while another screen covers it. To pause one timer or request, write `visitVisible()` in its `when`. It works on iOS, macOS, Android, Linux, Windows and the web.

```contract
routes nav:
  library "/" Library:
    reader "/reader" Reader:
      note "/note" Note

component App:
  action follow(url: string):
    nav = push(nav, url)
  view:
    main(navigationKey=`${top(nav).id}`, navigate=follow, width="100%", height="100%"):
      outlet

component Library:
  view:
    column(position="absolute", inset=0, padding=16):
      link(href="/reader"):
        text("Open the book")

component Reader:
  state seconds = 0
  action count:
    seconds = seconds + 1
  view:
    Frame(tick=count):
      text(`${seconds} s`)
      link(href="/note"):
        text("Open the note")

component Frame(tick: action()):
  slot
  state running = true
  action toggle:
    running = !running
  task clock when running && visitVisible():
    every(1000, tick)
  view:
    let label = running ? "Pause" : "Resume"
    with style(color="#264264"):
      column(position="absolute", inset=0, padding=16):
        button label press=toggle
        children

component Note:
  view:
    column(position="absolute", inset=0, padding=16):
      text("Note")
```

`visitVisible()` is false while:

- another page covers this one, including a `fullscreen` page
- a narrow window or the person hides the page's pane of a [`split`](navigation.md)
- another tab is selected

A sheet leaves the page below it on screen, so the value stays true. In a browser, some sheets are drawn as whole pages and cover the page below: one that a person opens at its own address and every declared sheet of an [embedded app](../../@main/web/REFERENCE.md). While a person swipes back, the page below still counts as covered. If they cancel the swipe, nothing changes.

The visit goes on while the page is covered. Its state, scroll position and the tasks and requests without `visitVisible()` continue. When the page is back, an `every` task starts a new interval and does not make up for missed calls. A request asks when the page is first on screen, and asks again each time the page is back.

- Write the call in a component that a route shows, or in one that such a component uses. Elsewhere it is refused (`type-visit-visible`, `syntax-visit-visible`). Both tasks and requests can live on the screen itself. Popping the visit stops its timers and discards its local state.
- If a child component owns the task, put a place-dependent `role` such as `timer` or `status` on an element around the call.
- `visitVisible()` does not tell whether the window is on screen. In a browser, it stays true while the person looks at another browser tab. To pause when the window is minimized or the browser tab is hidden, read [`exactPage()`](../../@main/modules/BUILTINS.md) in the root, `provide` it, and write `when visitVisible() && page.visibilityState == "visible"`.
- Each window decides for its own pages.
- Android refuses it in an app with a `split` (`route-split-target`). Move the task or request to the root component and compare `top(nav).name` in its `when`. That follows only the page on top, so a list beside an open detail pauses too.
- On iOS, the prebuilt host of `exact dev ios` and stamped apps runs it beside a `split`, unless the app also draws a `canvas`. If an older host pack lacks the split presenter, the build stops with `build.stamp-refused`. [Update the pack](platforms/ios.md#build-the-app).

### The date

`exactTime()` is a built-in host fact filled at launch: `epochAtZero` is the time of the launch in milliseconds since 1970, and `utcOffset` is the offset of the person's time zone in minutes. Because it is built in and synchronous, `resource time = exactTime()` infers its type without `as shape`, and you can read `time.epochAtZero` and `time.utcOffset` directly without `match`. Any component can declare it. On a route's screen or in a row of a `for`, write it without `when`. The current time is `epochAtZero + performanceNow()`, also after the device has slept: where `performanceNow()` stood still, `epochAtZero` moves forward when the app is back.

`firstDayOfWeek` is the day that starts the person’s week, from 1 for Monday to 7 for Sunday, as in Temporal’s `dayOfWeek`. On iOS, macOS and Windows it follows the region and the person’s own choice in system settings. Android, Linux and the web follow `formatLocale` (7 in `en-US` and 1 in `de-DE`), and a browser that does not report week data gives 7. On Android 14 and later, `formatLocale` includes the person’s own choice.

On iOS and macOS, an open account [collection](data.md) follows midnight, clock corrections, time zone changes and regional settings. The locale and first weekday change together. On iOS the scene also checks the settings when it becomes active.

To keep a date selected as the week moves, store the date and derive the start of the week. January 5, 1970 was a Monday. Count days from that Monday and wrap the distance back to the first weekday into the range 0 to 6.

```contract
component App:
  state selected = "2027-01-03"
  resource time = exactTime()
  derive days = calendarDiff("1970-01-05", selected, "days") ?? 0
  derive back = ((days + 1 - time.firstDayOfWeek) % 7 + 7) % 7
  derive start = calendarAdd(selected, -back, "days") ?? selected
  view:
    column:
      text start testId="week"
      text selected testId="selected"
```

With Sunday first, the week starts on January 3, 2027. Switching to Germany or choosing Monday in the US moves the start to December 28, 2026. Both cases leave January 3 selected.

`formatLocale` is the locale for dates and numbers, such as `en-US`. On iOS, macOS, Android and Linux it includes `hc-h23` or `hc-h12` when the person chose 24- or 12-hour time and the locale has the other: `en-US-u-hc-h23` on a phone in the United States that is set to 24-hour time. On Linux the locale is that of `LC_TIME`, and the choice is GNOME’s time format setting. Windows and the web do not tell this choice.

`direction` is `"rtl"` while the app shows a [strings table](#translated-text) of a language that reads right to left, and `"ltr"` otherwise. Rows and text alignment mirror without it. Read it for what the layout cannot turn, such as an arrow: `text (time.direction == "rtl" ? "←" : "→")`.

```contract
component App:
  state now = 0
  resource time = exactTime()
  derive shown = time.epochAtZero + now
  task tick mount:
    every(60000, step)
  action step:
    now = performanceNow()
  view:
    column(gap=4):
      text(formatDate(shown, time.utcOffset, "medium"))
      text(formatDay(shown, shown, time.utcOffset, "day"))
      text(formatDate(shown, time.utcOffset, "iso"))
```

The middle line shows “Today” because `formatDay` compares `shown` with itself. The last line gives the same date as an ISO day key.

`time.utcOffset` is the offset now. When the clocks change during the year, it is wrong for part of the year: seen from December, 2:00 PM in July would show as 1:00 PM in New York. For a time that your app stored or received, pass the time zone, and the format takes the offset at that time:

```contract
component App:
  state at = 1783000000000
  resource time = exactTime()
  view:
    column:
      text(formatDate(at, time.timeZone, "medium"))
      text(formatTime(at, time.timeZone, "short"))
```

An app without [strings tables](#translated-text) writes dates, times and numbers as in American English on every device, such as `Sep 26, 2026` and `1:02 PM`. To follow the person’s language and region, add a table for each one that you support, even if no text uses `t`. With `{}` in both `strings/en.json` and `strings/en-GB.json`, a device set to British English shows `26 Sep 2026` and `13:02`.

| Function | Result |
| --- | --- |
| `calendarAdd(day, n, unit)` | Shift a `YYYY-MM-DD` key by a signed whole number of `"days"`, `"months"` or `"years"` without a time zone. A missing day becomes the target month's last day. An invalid key, a fractional or non-finite count, or a result outside years 0000–9999 gives `none`. |
| `calendarDiff(from, to, unit)` | Count whole `"days"`, `"months"` or `"years"` between two day keys. The count is negative for an earlier end date. An invalid key gives `none`. |
| `utcOffsetAt(ms, timeZone)` | The offset of an IANA time zone at that time, in minutes east of UTC. `utcOffsetAt(at, time.timeZone) ?? time.utcOffset` uses the person’s zone. An unknown zone or an invalid time gives `none`. |
| `timestampAt(day, "HH:MM", timeZone)` | The Unix milliseconds at which clocks in an IANA time zone show that 24-hour time on a `YYYY-MM-DD` day. `timestampAt(day, "05:00", time.timeZone) ?? 0` uses the person’s zone. An invalid argument, or a time that the clocks skip or show twice that day, gives `none`. |
| `formatDate(msOrDayKey, offsetOrZone, style)` | A timestamp uses the offset, or the zone's offset at that time. A `YYYY-MM-DD` key keeps its day. Choose `"medium"`, `"month-year"`, `"month-day"` or `"iso"` (the day key). For a month menu, `formatDate("2026-12-24", 0, "month")` gives `December` in en-US and `prosinec` in Czech. Use `"month-short"` for `Dec` in en-US. For the same key, `"weekday"`, `"weekday-short"` and `"weekday-narrow"` give `Thursday`, `Thu` and `T` in en-US. Use `"full"` for the whole date with its weekday, `Thursday, December 24, 2026` in en-US. The app chooses the language. The offset is in minutes, and a zone is a name such as `"America/New_York"`. An unknown zone gives an empty text. |
| `formatDateRange(start, end, style)` | Two day keys as one text: `"medium"` gives `Sep 3 – 9, 2026` in en-US and `2026/09/03～2026/09/09` with a `ja` table. Equal keys give one date. Styles: `"medium"`, `"month-year"` and `"month-day"`. |
| `formatDuration(ms, style, units)` | A length of time in whole units. In en-US, `formatDuration(3660000, "short")` gives `1 hr 1 min` and `"long"` gives `1 hour, 1 minute`. Set `aria-label` to the long form of a short text. The optional units are `"hours-minutes"` (the default), `"hours-minutes-seconds"` and `"minutes"`. |
| `relativeTime(ms, unit)` | How far a time is from now. `relativeTime(due - now)` gives `in 5 minutes`, `now` or `5 minutes ago`, and `5 分後`, `今` or `5 分前` with a `ja` table. It uses the largest unit that fits, and rounds. Set the optional unit to `"seconds"`, `"minutes"`, `"hours"`, `"days"`, `"months"` or `"years"` to keep one. |
| `formatDay(then, now, offsetOrZone, style)` | "Today", "Yesterday", "Tomorrow" or the date. With `time.timeZone`, each time gets its own offset, so a day before a clock change keeps its own day. Styles: `"day"`, `"day-time"`, `"list"` and `"section"`. |
| `formatTime(ms, offsetOrZone, style)` | The time of day. Pass `time.utcOffset` for the current time and `time.timeZone` for any other. Styles: `"short"` and `"2-digit"`. |
| `formatNumber(n, style, ...)` | `formatNumber(n, "decimal", 1)`, `formatNumber(n, "percent")`, `formatNumber(n, "compact")` or `formatNumber(n, "currency", "USD")`. `formatNumber(bytes, "file")` gives a file size: `42 bytes`, `1.5 MB`, and `1,5 Mo` with an `fr` table. Decimal and percent take an optional literal digit count from 0 to 100. In en-US, `formatNumber(249 / 250, "percent", 1)` gives `99.6%`. |

In an app with [strings tables](#translated-text), every host writes dates, date ranges, times, lengths of time, relative times, day labels and numbers for the selected table.

### Translated text

The host's locale at launch selects a table of strings for `t`. A web page follows the browser language as it changes unless the user has chosen a language in the app.

Put one flat JSON object per locale in `strings/<locale>.json` next to `app.contract`. The first argument to `t` is the key. Named arguments fill placeholders such as `{name}`.

```json strings/en.json
{
  "greeting": "Hello, {name}",
  "system": "Use system language"
}
```

```json strings/de.json
{
  "greeting": "Hallo, {name}",
  "system": "Systemsprache verwenden"
}
```

```contract
component App:
  view:
    text(t("greeting", name="Exact"))
```

If the first language is `de-AT`, Exact tries `de-AT` and then `de`, so the app shows “Hallo, Exact”. For `en-US` it shows “Hello, Exact”. If no table matches a language, Exact goes on to the next one in the person’s list of preferred languages. On macOS, this list is separate from the regional settings. On Linux, it is `LANGUAGE`, or the locale of `LC_ALL`, `LC_MESSAGES` or `LANG` when `LANGUAGE` is not set.

On iOS and macOS, apps with a [collection](data.md) follow the same list, both before and after sign-in.

The iOS and macOS builds [declare the languages of the tables](../../@main/contract/reference/APP-JSON.md#languages-of-an-apple-app), so the system can offer them in the app’s settings and uses them for its own texts in the app. An Android build with two or more tables also declares their languages, so Android 13 and later can offer them in the app’s language setting.

Call `setLocale("de")` in an action to choose German. A native app keeps the choice [where it keeps persisted state](data.md#save-a-small-value) and draws its first frame in German at the next launch. On Linux and Windows, `exact check` asks for an `app.id` first. Where the app cannot save persisted state, such as on iOS and macOS without an `app.id`, the choice lasts for the session. Call `setLocale("")` to follow the current system language again. Live labels, localized dates, times, numbers and `exactTime().resolvedLocale` change together, in every window of the app. The layout direction and the texts that the system draws, such as its share sheet, stay in the system language. On iOS, macOS, Android and a GNOME desktop, a 12- or 24-hour choice that `exactTime().formatLocale` names still applies after you switch languages. Text saved in a state initializer keeps its original language.

If no table matches or the chosen table lacks a key, Exact uses the base text. The base is `en` unless `app.json` names another with `"strings": { "base": "de" }`. The compiler checks each `t` call against the base table. It rejects translations that add an unknown key (`strings-unknown-key`) or placeholder (`strings-placeholder`). If the tables have texts in two languages or more, it warns about words written in the view itself (`lower-text-untranslated`). Give an element whose words are the same in every language, such as a name, the `lang` they are in. The same warning stands at `routes` when the app shows no screen for `notfound`, because it then gets one with English words.

A standalone web app with one script and several languages loads the selected language from `exact-texts/<locale>.json` before drawing if its base keys and messages total at least 4,096 bytes. Smaller base tables stay in the script. In `exact dev web` and on [pages rendered with answers](../../@main/web/REFERENCE.md#request-rendering), even a small base table has its own file. The selected file includes the base text for any missing key. The page keeps the file, so switching back asks for nothing. The labels, dates, numbers, `exactTime().resolvedLocale` and the document’s `lang` change together when the page accepts the table. If any table reads right to left, `dir` follows the selected table. Use `t` in the view. A root state initializer cannot read the browser locale at startup.

In a release build, an app with two or more languages can load the texts of each page with that page. This needs [views that load separately](../../@main/web/REFERENCE.md#loading-client-routes) and messages that together have at least 4 KB of keys and base texts. Messages that the app does not use do not count. For example, once it has enough other messages, this app loads `greeting` only when a person opens the second page:

```json app.json
{
  "app": { "id": "com.example.greeting", "name": "Greeting" },
  "web_routes": { "client_shell": true }
}
```

```contract
routes nav:
  home "/" render=client
  hello "/hello" render=client

component App:
  action visit(url: string):
    nav = push(nav, url)
  view:
    main navigationKey=top(nav).id.toString() navigate=visit:
      if top(nav).name == "home":
        link "Say hello" href="/hello"
      if top(nav).name == "hello":
        h1 t("greeting", name="Exact")
```

With German first in the browser, the app asks for the German texts alone, and the second page appears once they are there. The files are in `exact-texts/<locale>/`. Each has the base text for a key that its language lacks. If a person changes the language, the open page keeps its texts until those of the new language arrive. A pre-rendered page shows its base text without script.

A page that stays open while you publish shows a corrected text when it next loads that view. If the view now uses other keys, the browser opens the page again from the new version, and unsaved state is lost. Deploy the whole `exact-texts/` folder with the pages.

`formatDate`, `formatDateRange`, `formatDay`, `formatDuration`, `formatTime`, `formatNumber` and `relativeTime` write in the language of the selected table. With a `ja` table, `formatDate("2026-12-24", 0, "weekday")` gives `木曜日`. A table can be empty: `{}` in `strings/ja.json` is enough for the formats. On iOS, macOS, Android and a GNOME desktop, times also follow the person’s 12- or 24-hour setting.

If `strings/en.json` is the only table and the message has no placeholders, the compiler replaces a call such as `t("title")` with the text at build time.

To add a language picker, use the same two tables with this `app.contract`. The buttons switch the text in place in a native app and on a live standalone web page. Web fragments, embedded web apps and snapshots cannot use `setLocale`.

```contract app.contract
component App:
  action german:
    setLocale("de")
  action system:
    setLocale("")
  view:
    column:
      text(t("greeting", name="Exact"))
      button("Deutsch", lang="de", press=german)
      button(t("system"), press=system)
```

Native apps package every language for offline use. In this example, a launch in English checks the English messages. The first press of Deutsch checks the German messages, and switching back reuses the English check. If a German message is missing at a German launch, the first lookup that needs English checks it too. The build still checks all languages.

When an action succeeds, a web page saves its last choice. The tab keeps its language when it reloads, whatever other tabs choose. A new tab normally starts in the language last chosen in this app. A new window that `openWindow` can reuse starts in the language of the tab that opened it. The document’s `lang` uses the matching table’s name even when the page has no live `t` calls. A page that ships without a script keeps the manifest language. A saved choice takes precedence over the browser language. If storage is blocked, the choice lasts until the page reloads. An empty string clears the choice and follows the browser again. If a table fails to load, choose the language again to retry.

If the page reads `clock.resolvedLocale` or `clock.direction`, keep `resource clock = exactTime()` active. When all clocks are idle, the language switch waits for one to open.

#### An address for each language

To publish a page at an address for each language, put the tag in the path and the text in [data](#data-from-a-file-at-build-time). One route and one screen then serve every language:

```json terms.json
[
  { "tag": "en", "title": "Terms", "body": "Use it well." },
  { "tag": "de", "title": "Bedingungen", "body": "Nutze es gut." }
]
```

```contract
type Terms = {
  tag: string,
  title: string,
  body: string,
}

data terms: Terms[] from "./terms.json"

routes nav:
  home "/" render=build HomePage
  legal "/:tag/terms" render=build pages=terms.map(t => t.tag) LegalPage
  notfound render=build

component App:
  view:
    column:
      outlet

component HomePage:
  view:
    main:
      for page in terms key=page.tag:
        link page.title href=path("legal", page.tag) lang=page.tag

component LegalPage(tag: string):
  derive page = terms.find(t => t.tag == tag)
  view:
    match page:
      none:
        text "Page missing"
      some(page):
        main lang=page.tag:
          h1 page.title
          text page.body
```

The build writes `en/terms/index.html` and `de/terms/index.html`, each with the text of its own language. A page with live content, such as a button, also loads a script with the whole data file, so keep long texts on pages without it.

To use `t` on a static website, name the path parameter with `lang=`. The build writes “Bedingungen” to `de/terms/index.html` and “Terms” to `en/terms/index.html`.

```json strings/en.json
{ "title": "Terms" }
```

```json strings/de.json
{ "title": "Bedingungen" }
```

```contract
routes nav:
  home "/" render=build HomePage
  legal "/:tag/terms" render=build lang=tag pages=["en", "de"] LegalPage
  notfound render=build

component App:
  view:
    column:
      outlet

component HomePage:
  view:
    link "Terms" href=path("legal", "en")

component LegalPage(tag: string):
  view:
    column:
      h1 t("title")
      link "Deutsch" href=path("legal", "de")
```

The build sets the document language and direction and formats dates and numbers in that language. A listed tag such as `de-AT` tries `de-AT`, then `de`, then the base table. Only listed tags get a file. On a route with `lang=`, the table sets the document language even when the build falls back to the base and `app.json` declares another language.

Links on this site open separate documents. Routes without `lang=` use the base text even when a slug matches a language. Use `render=build` on every route, including `notfound render=build` for a navigation stack. The site must have no handlers, timers or resources. Omit `lang=` on native hosts, live sites, fragments, embeds and builds with `web.snapshots` or `web_routes.client_shell`.

#### The language of a section

Give a part of the page its own `lang` when its text is in another language. A browser and a screen reader then treat it as that language. An action reads the language around an element with `langOf(id)`:

```contract
component App:
  state quote = ""
  state page = ""
  action look:
    quote = canonicalLocale(langOf("quote"))
    page = langOf("title")
  view:
    column gap=8:
      text "Words" id="title"
      column lang="JA-jp":
        text "ことば" id="quote"
      button "Languages" press=look
      text `${quote}, ${page}`
```

This shows `ja-JP, en`. `langOf` gives the nearest `lang` on the element or around it, as it is written. Without one it gives the page’s language: the tag of the strings table that `t` reads. `lang` in `app.json` takes the place of the base table’s tag, and an app with neither is `en`.

A component finds its own place with `localId`: `derive own = localId("own")`, `column id=own` and `langOf(own)`. Give each row of a list an `id` of its own too. `canonicalLocale` writes a tag in its usual form and gives `""` for text that is no language tag.

The web, iOS, macOS, Android, Linux and Windows accept `lang` and also [choose glyphs and line breaks by it](contract-grammar.md#the-language-of-a-text). `contract build --target tvos` refuses `lang`. For tvOS, [give the component its own file](#use-another-file-on-one-platform) without `lang`.

#### Plural forms

When a text depends on a number, give one text for each form that the language has. `.input` declares the argument as a number, and `.match` chooses by it.

```json strings/en.json
{
  "due": ".input {$count :number} .match $count one {{1 card due}} * {{{count} cards due}}"
}
```

```json strings/ja.json
{
  "due": "{count}枚のカード"
}
```

```contract
component App:
  state due = 2
  action review:
    due = due - 1
  view:
    column:
      text(t("due", count=due))
      button("Review", press=review)
```

The app shows “2 cards due”, then “1 card due” and “0 cards due”. Japanese has one form for every number, so its entry is a plain text.

Before each text in `{{…}}` stands the number it is for: one of [CLDR’s plural categories](https://cldr.unicode.org/index/cldr-spec/plural-rules) (`zero`, `one`, `two`, `few`, `many`, `other`) or a whole number such as `0`. `*` is required and stands for every other number. The language of the table decides which category a number has: in Russian, 21 is `one`. Exact looks for the whole number first. You can also put each form on a line of its own with `\n`.

For a place in an order, such as 1st, 2nd and 3rd, write `:number select=ordinal`. The categories are then those that the language has for places. This is an entry of `strings/en.json`:

```json
{
  "rank": ".input {$place :number select=ordinal} .match $place one {{{place}st}} two {{{place}nd}} few {{{place}rd}} * {{{place}th}}"
}
```

`t("rank", place=22)` gives “22nd”, and 11 gives “11th”. Many languages have one form for every place, so their entry is a plain text, as `{place}.` is in German.

Without `.input` a message chooses by the printed value: `.match $role admin {{Administrator}} * {{Member}}`.
