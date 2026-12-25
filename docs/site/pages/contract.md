# Contract: a guide for humans

Contract is the language you write an Exact app's screens in. A `.contract` file declares the data an app shows, the state it keeps, the actions that change that state, and the view each host draws. The compiler checks the whole file before anything runs, and each host, such as the web, iOS or Android, draws the view with its own controls.

This guide teaches the current syntax, Contract Slate v1, one topic at a time. Each chapter's examples compile with the compiler on `main`. [Your first component](#your-first-component) shows how to compile a file, and how to find which hosts run it. To look up the exact grammar of a form, or every tag, event and host command, see the [Contract language reference](contract-grammar.md).

- [Your first component](#your-first-component): a counter, and how to run it.
- [Files, indentation and literals](#files-indentation-and-literals): blocks, comments, imports and literal values.
- [Values and types](#values-and-types): records, enums, options and lists.
- [Expressions and functions](#expressions-and-functions): operators, `match`, `fn` and list methods.
- [State, derives and actions](#state-derives-and-actions): what an action reads and writes, and the limits on one evaluation.
- [Views and repeated content](#views-and-repeated-content): elements, conditions, loops, styles and events.
- [Components, providers and slots](#components-providers-and-slots): props, `provide` and `inject`, and `slot`.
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

Bun runs the server script `web/serve/serve.mjs`. The `--publication` option tells it which folder to serve. The server reads the matching `counter.json` to find the files.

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

- iOS refuses a plain checkbox (`input(type="checkbox", ...)`), while accepting a switch (`input(type="checkbox", switch, ...)`) or `button(role="checkbox", aria-checked=...)`.
- `exact check` accepts [translated text](#translated-text) with `t` on every host. Live standalone web pages and macOS support switching languages with `setLocale`.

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

- With parentheses: `text("Hello", font-size=20)`. Inside the parentheses, a comma separates the items.
- With spaces: `text "Hello" font-size=20`.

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

```contract parts.contract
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

`match` chooses by an enum case, an option, a string or the state of a resource or mutation. As a statement or a view node, each case is a block. As an expression, write its cases in braces (`match s { case Small => "S", ... }`). When a `fn` or one of its `if` branches ends in a `match`, you can also indent the cases under `match s:`.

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

To check a function each time the app compiles, add an [assertion](testing.md#check-values-when-the-app-compiles).

### Lists and strings

Lists and strings have a `length` property (`xs.length`) and methods with the web's names: `map`, `filter`, `find`, `some`, `every`, `concat`, `slice`, `join`, `includes`, `indexOf`, `at`, `isEmpty`, `toLowerCase`, `toUpperCase`, `startsWith`, `endsWith`, `trim`, `split` and `replaceAll`. A callback is written `x => expr`.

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

Every read in an action sees the state as it was when the action started, and every write takes effect when the action ends. So the compiler refuses a read of a state after the action writes it (`analyze-read-after-assign`). Use `let` to keep a value that later lines read. When an action that this one calls reads the state, pass it the value as an argument.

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
- `if`, `elif`, `else` and `match` choose which statements run.

### Keep a setting across launches

Add `persist` to a state to keep its value across launches on [hosts that save settings](data.md#save-a-small-value). Only the root component's state can persist (`type-persist-child`). Use a number, a string, a bool, a record, or an option or list of these (`type-persist-type`). [Changing a saved record type](data.md#save-a-small-value) starts the state from its declared value.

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

One evaluation, such as one action or the update of one derive, may take at most 65,536 list steps. The compiler warns (`lower-termination-bound`) when it cannot prove that a derive or an action stays within that limit, for example when a state list has no maximum length. Give the state a bounded type, as in `state items: Item[256] = []`, or limit the list with `slice` before you iterate over it. `exact check` gives one warning for each such input, with every place it reaches, so one edit can clear many of them. `split` can make a piece of each character, so give its text an end too, as in `text.slice(0, 1024).split(" ")`. When the text is split once for each row, the warning gives an end that fits the rows. At run time, a derive that reads another derive nests one level, and the nesting stops at 64 levels.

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

For a scrolling list above a footer, set `display="grid" grid-template-rows="minmax(0, 1fr) max-content"` on the parent with a fixed height. Put `scroll min-height=0` and the footer directly inside it. The footer takes its natural height and the list gets the rest.

### Conditions and loops

- `if`, `elif` and `else` show one branch.
- `for x in xs key=k` repeats its block for each item. The key names each item, so a row keeps its own state when the list changes order. An `empty:` block after the loop shows when the list has no items.
- `let` in a view names a value for the lines after it in the same block.
- `match` shows the block for one case.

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

On iOS, `exact check ios` refuses a plain checkbox (`input(type="checkbox", ...)`); use a switch (`input(type="checkbox", switch, ...)`) or `button(role="checkbox", aria-checked=...)` when shipping to iOS.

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
- `-exact-label`, `-exact-secondary-background` and `-exact-system-red` are color roles: each host draws its own color for the role, in light and dark mode. A fixed hex color stays the same in dark mode, so the compiler warns about it (`lower-colour-one-scheme`).

[Styles, fonts and icons](styles.md) covers style states, parts, fonts and symbols on each host. [Elements and styles](../../@main/web/ELEMENTS-AND-STYLES.md) lists the tags, attributes and styles that the web compiler accepts.

### Long lists

`list virtualized=true` creates rows in and around the visible area. Limit its height with `height`, `max-height` or `flex` (`lower-collection-unbounded`). It holds exactly one `for` and nothing beside it (`lower-collection-template`), so a header or a loading row is an item of the list. `estimated-item-height` tells the list how tall a row is before it is drawn.

Start with one page of rows so there is a last row to scroll to. Here `range(24)` gives the numbers 0 through 23. As you scroll near the end, `reachend=more` calls `more` to append the next 24 numbers, up to 1,000 rows.

```contract
component App:
  state rows: number[1000] = range(24)
  action more:
    rows = rows.concat(range(24).map(i => rows.length + i)).slice(0, 1000)
  view:
    list(virtualized=true, height=400, estimated-item-height=48, reachend=more):
      for r in rows key=r:
        row(height=48):
          text(`Row ${r}`)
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

### provide and inject

`provide` makes a value available to every component in the providing component's view, without a prop at each use. A component reads it with `inject` and its type. The nearest providing component wins.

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

Write `dense: bool = false` under `inject:` to give `Label` 12 points of padding when no ancestor provides `dense`. This also works in a standalone preview. A supplied value always wins, including `false` or, for an optional type, `none`.

Defaults can read only file-level names, just like prop defaults. The compiler checks the default even if every use has a provider. Without a default, every use needs a provider. Injected actions take no default.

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

- A route line is a name, a path and the component that draws it. A route indented under another is pushed on top of it. `:name` in a path is a parameter, which the route's component takes as a prop of the same name.
- `outlet` in the root's view draws the current stack of screens. A pushed screen hides the screen below it. The hidden screen takes no room in the layout and keeps its state and scroll positions. `position="absolute"` and `inset=0` make a screen fill the box around the `outlet`.
- Tab and a screen reader still reach a screen that you cover, for example with a sign-in drawn over the `outlet`. Neither an `if` nor an element with `inert` can hold the `outlet`, so [each screen turns itself off](sign-in.md#cover-the-screens-until-someone-signs-in).
- A screen can own `state`, a `mutation` and a `resource` that reads its parameters, its own state or the root's. To handle a save after the visit ends, declare the mutation in the root and [`provide` the action](#provide-and-inject) for the screen to `inject`. Keep tasks and resources that read another resource in the root (`syntax-child-request-place`, `syntax-child-request-state`).
- `redirect "/old" -> route` sends an old path to a route. It is a `302` unless it says `status = 301`.
- `notfound` is the screen for a path that no route matches (`notfound render=build MyNotFound` uses a custom component; without `notfound`, the compiler adds a "Page not found" screen). On the web, a `notfound` line needs `render=build`.
- `render=build` on a route prerenders it as a static HTML page on the web (see [Resources and mutations](#resources-and-mutations) for `pages=`).

### Move between screens

A router is a value. An action moves to another screen by assigning a new router to `nav`.

| Function | Result |
| --- | --- |
| `push(nav, location)` | Adds a screen unless its URL is already on top. |
| `back(nav)` | Removes the top screen if there is a screen below it. |
| `replace(nav, location)` | Changes the top screen. A different route, path parameter or query value marked `identity` gives it a new visit ID. At the root, the location must match the root route. |
| `reset(nav, location)` | Replaces the whole stack with the screens that lead to `location`. |
| `go(nav, location)` | Goes to an open screen, or else pushes one. Use it for links and `navigate`. |
| `open(nav, location)` | Opens `location` in the tab that declares its route. |
| `select(nav, tab)` | Shows a tab. |

On the web, use `replace` to change a filter in the current visit. If the visit ID and tab stay the same, the router leaves the window and each scroller alone. The browser stops at the end of shorter results. A virtual list follows its first visible row when that row moves. To show a particular result, call `scrollIntoView` on it in the same action. If the app reads `fragment(top(nav))`, a new fragment can scroll to an element with the matching `id`. A new visit resets positions, even when only an `identity` query changed.

`path("recipe", name)` builds a location from a route's name and its parameters. To read the current screen, use `top(nav)` (its `name`, `url`, `id` and `params`), `stack(nav)`, `depth(nav)`, `searchParam(entry, "q")` for a query value, and `fragment(entry)` for the text after `#`. `tab name "/path"` lines declare tabs, each with its own stack of screens. Run `contract vocab screen` and `contract vocab tabs` for the layouts that the hosts expect.

On the web, iOS, macOS and Linux, and in an app with [its own Windows host](platforms/windows.md#build-an-app-with-its-own-windows-host), use `splitCollapsed(nav, "home")` to tell whether the panes share one column. The second argument must be the literal name of a split route. For example, with `home "/" split Shortcuts width=320 minWidth=700 empty=Inbox:`, show the list in `Shortcuts` when the result is true. When the panes are side by side, `empty=Inbox` supplies the detail before selection.

Read the value in the view or write `derive collapsed = splitCollapsed(nav, "home")`. Root state initializers and route guards run too early to read it, even through a function or a derive. The value follows changes in window width, size class and display segments. Dragging the divider or hiding the sidebar leaves it unchanged. On iOS, build a standalone app so UIKit links the split presenter.

On the web, each document or embedded app measures its own split outlet. In this example, on a single display segment, the value becomes false when the outlet reaches 700 CSS pixels. If the published HTML shows one column, it keeps that layout until the script can update both panes together. A fragment has no split outlet.

### Sheets, alerts and menus

- A form over the screen, with Save and Cancel, is a [sheet](navigation.md#sheets). Write `modal` on the route to open it on iOS, macOS, Android and the web. Run `contract vocab modal` for a complete sheet.
- A question with buttons is a `dialog role="alertdialog"`. Open it with `showModal(id)` in an action, or with `commandfor="id"` and `command="show-modal"` on a button. A button with `commandfor="id"` and `command="close"` closes it.
- A menu is a `column popover="auto" role="menu"` of buttons, which a button opens with `popovertarget`. Run `contract vocab menu` for menus and long-press menus.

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
  source items() -> Item[]:
    get "/items"
    pointer "/data"
  source add(name: string) -> Reply:
    post "/items"
    body json

component App:
  state name = ""
  resource items = store.items()
  mutation added as shape Reply refreshes items
  action edit(v: string):
    name = v
  action save:
    if !(added is Pending):
      send added = store.add(name)
  view:
    column(gap=8):
      input(value=name, input=edit, aria-label="Name")
      button(failed(added) ? "Try again" : "Add", press=save, disabled=pending(added))
      if failed(added):
        text("We could not confirm that this was saved.", role="alert", aria-live="assertive")
      if current(items):
        for i in items key=i.id:
          text(i.name)
      elif pending(items):
        text("Loading…")
      if failed(items):
        text("Could not load the items.")
```

A write can get no answer, for example without a connection. `failed(added)` is then true until the next send, and [the action in a mutation's `then`](#send-a-mutation) does not run. Show success only from a reply, and leave the button usable so that a person can send the write again.

- A source's lines are `url` (with `{param}` for an argument), `method`, `header "Name" "value"`, `body json` (the parameters as one JSON object, without any that only a `header` names), `graphql "..."`, and `pointer "/data"` (a JSON Pointer to the part of the answer to read). The answer is read field by field, and the fields that the type does not name are ignored.
- For an HTTP error like `{"error":"not_available"}`, add `refusal "error"` to the source. The first nonempty top-level string in `reason` or the named field supplies both `code` and `reason`. Exact checks `reason` first. An `api` can set a default for its sources. A source can replace it or clear it with `refusal none`.
- The origin of an absolute URL is the source's grant. A source declared in Contract needs no `app.ts`.
- `contract vocab source` lists every line a source takes.

To switch servers without editing Contract, add `"env": ["API_BASE_URL"]` to `app.json` and replace the store’s `url` line with `url "{env:API_BASE_URL}"`. Set `API_BASE_URL=https://staging.example/v1` in `.env.local`. Then `get "/items"` requests `https://staging.example/v1/items` and grants access to `https://staging.example`. If you declare `app App uses [...]`, include `http("https://staging.example")` and any other origin you intend to build for.

`exact check` and every build look first in the process environment, then in `.env.local` and `.env` beside `app.json`. Supply the whole HTTP(S) base, including any path prefix, in the setting. Keep arguments in the endpoint path. The value ships with the app and stays fixed until you rebuild. Keep secrets out of it and leave `launch` off.

### Read a resource

`resource name = source(args)` asks the source when the app starts and again when an argument changes. Until the new answer arrives, `name` still reads the last one, which answered the earlier arguments. Where that would be wrong, as when one game opens after another, show the value only if `current(name)` is true:

```contract
  resource game = store.game(id)
  view:
    if current(game):
      text game.title
    else:
      text "Loading"
```

`current(name)` stays true while a `refresh` asks for the same arguments again, where `pending(name)` is also true. If the request for the new arguments fails, `name` keeps the earlier value and `current(name)` stays false. It is also false before the first answer and while the resource's `when` condition is false.

Add `when cond` (for example `resource detail = store.item(id) when id != ""`) to skip asking while the condition is false. When the condition turns false, the request in flight is cancelled and the answer goes: `detail` reads as it did before the first answer, and `match` takes `Idle`. After a sign-out with `when token != ""`, the next person never reads the last one's answer. To keep an answer that a condition no longer asks for, copy it to a `state` first. The time and other built-in readings keep their last value. A `resource` calling a declared `source` or a built-in host source (`exactTime()`, `exactAccount()`) infers its type; an external source (such as one from `app.ts`) needs `as shape Type`.

`match` on a resource has four cases: `Ok(value)` for an answer, `Pending` while it is in flight, `Failed(e)` when it failed, and `Idle` for a resource whose `when` condition is false. A resource with no `when` is never `Idle`, so the compiler refuses that case for it (`type-match-unreachable`). Reading a resource directly without `match` (as in [The date](#the-date)) reads its current value, or the type's empty default until an answer arrives (`else empty()` sets an explicit placeholder).

`Failed(e)` and `failure(items)` give a `Failure` record with `code`, `message` and `reason` strings (`failure(items)` returns `Failure?`). `pending(items)` and `failed(items)` read the same states as booleans, and `current(items)` is true when the answer is for the current arguments. When an argument changes and the new request fails, as it does offline, `failed(items)` is true and `items` still reads the answer for the old argument, so [check `current(items)`](#keep-what-loaded-when-a-request-fails) before you show a value beside an error. On the web, `current` cannot read a resource with `for`. `refresh items` in an action asks again.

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

Exact does not repeat a failed request by itself, so an article first opened offline would stay failed after the connection is back. Here `askAgain` runs one second after the network last changed, when the connection has settled, and asks again only after a failure. It needs [`@exact/device`](../../@main/contract/reference/docs/recipes/device.md) in `packages`, which works on iOS, macOS, Android and the web. A [`live`](#keep-a-resource-up-to-date) source asks again on its own and needs neither the task nor the package.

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
- `failure(names).code` is one of these, or the server's own code: `offline` (no server was reached), `timeout`, `refused` (the host did not allow the request, or the answer was too large), `shape` (the answer does not match the declared type), `storage` (saving or reading on the device failed) or `error` (anything else). End a `match` on it with `case _`.
- Exact does not ask again by itself, except for a [`live`](#keep-a-resource-up-to-date) source.
- On an `api`, `timeout` applies to every source in it. A source can set its own. Give a large upload or download `timeout none`, which leaves it to the host.
- An app that comes back from the background after the limit waits one more second for a reply that has already arrived.
- Native hosts wait as long as `timeout` says, with two exceptions. On iPhone, iPad and Mac a request ends after 120 seconds. In an app with [sign-in](sign-in.md) it also ends after 30 seconds without data there, and after 15 seconds on Linux.
- The limit does not apply to an event stream, which uses `idle_ms`, or to a request that a server makes while it renders a page.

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
- An answer that may be older than the user's own write is dropped, and Exact asks again when the write settles. To show a write before its answer, keep its row on screen while the mutation or a read in its `refreshes` is pending, as above.
- After a lost connection, a timeout or a 408, 429 or 5xx status, the last answer stays. Exact asks again after 1, 2, 4 and up to 30 seconds. `failed(feed)` becomes true at the second failure in a row and false at the next answer. After an argument changes it becomes true at the first, while `feed` still reads the answer for the earlier argument and `current(feed)` is false.
- Any other 4xx status sets `failed(feed)` and stops the asks until an argument or token changes or something refreshes the resource.
- Exact stops asking when the resource leaves the screen, its `when` turns false or the page is hidden. It asks at once when the page returns.
- After several failures, a resource need not wait out its 30 seconds. It asks at once when another request to the same server succeeds, when the browser is back online, when the app returns to the front on iOS, or when its window gets the focus on macOS or Android. If that fails too, the waits start again at 1 second.
- Native hosts do not notice that the connection is back while the app stays in front. A button that runs `refresh` asks at once.

Every screen that shows a live resource sends about one request a second, so give each one an answer that is cheap to compute. Writes sent more often than the server can answer delay other people's changes until a pause.

`live` works on a source that only reads: a `GET`, a `POST` or a GraphQL query. Its resource holds one answer. For a `send`, a resource with `for` or `pages`, a collection or a placeholder, declare a second source without `live`. [Test a live read](testing.md#test-a-live-read) shows how a test moves the clock.

### Keep a preview while the selected day loads

When selecting a date removes it from a keyed resource, the resource
drops that answer. Copy the matching day before changing the date.
Include the account in the key so two accounts cannot share a preview.

```contract
  state preview: Day? = none
  resource near = loadNear(account, d) for d in dates key=`${account}:${d}` as shape Day
  resource selected = loadDay(account, date) as shape Day
  action pick(next: string):
    preview = near.find(d => d.account == account && d.date == next)
    date = next
```

Use the selected answer as soon as it is current. A miss clears the
preview. Clear it on sign-out or account change too. Only the selected
answer should supply values for edits.

```contract
if current(selected):
  text selected.title
else:
  if pending(selected) && preview?.account == some(account) && preview?.date == some(date):
    text (preview?.title ?? "Loading")
  else:
    text "Loading"
```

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

In an action, `more feed` asks for the next page. It does nothing while a request is in flight, after a failure, at the end of the list or at the limit. `retry feed` repeats the request that failed and keeps the pages already loaded. `refresh feed` asks for the first page again and shows the old pages until it arrives.

| Function | Result |
| --- | --- |
| `pending(feed)`, `failed(feed)`, `failure(feed)` | The state of the request for the first page. |
| `pendingMore(feed)`, `failedMore(feed)`, `failureMore(feed)` | The same for a later page. `failureMore` returns `Failure?`. |
| `hasMore(feed)` | True when there is another page and the limit is not reached. |
| `capped(feed)` | True when the limit stopped the list before its end. |

If the API takes a numeric offset and returns `hasMore: bool` in place of `next: string?`, change the source parameter to `after: number`. Give `next` a second parameter for the offset that requested this page. It is `none` for the first page.

```text
resource feed = articles(cursor ?? 0)
  pages cursor: number
  next (page, prev) => page.hasMore ? some((prev ?? 0) + page.items.length) : none
  limit 10
```

- Changing another input, such as a search query, clears the pages and starts again at the first page. When a `when` condition turns false, the list clears and waits for the condition to become true again.
- If a later page returns the same token that asked for it, the request fails with the code `pagination`.
- A paginated resource takes no `else`, `with`, `keep` or `for`.
- A route's screen cannot declare one (`syntax-resource-pages-for`). Declare it in the root component, and pass its pages and actions to the screen as props.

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
  resource items = potluck.dishes()
  mutation claimed as shape Saved refreshes items
  action take(id: string):
    if !pending(claimed):
      sending = id
      send claimed = potluck.claim(id)
  view:
    column:
      for dish in items key=dish.id:
        DishRow(dish=dish, busy=pending(claimed) && sending == dish.id, failed=failed(claimed) && sending == dish.id, take=take)

component DishRow(dish: Dish, busy: bool, failed: bool, take: action(string)):
  view:
    row:
      text(dish.name)
      button(busy ? "Saving…" : "I'll bring it", disabled=busy, press=take(dish.id))
      if failed:
        text("Could not save. Try again.")
```

- `refreshes items` asks the named resources again after a reply or a failure.
- `then act` calls an action after a reply with a 2xx status and the declared shape. If the reply says that the server did nothing, as in `{"kind":"Busy"}`, `then` still runs, so test the reply there.
- `on failed(e):` runs its actions when the request fails, such as after a lost connection or a 503 status. `then` does not run.
- The mutation keeps its last reply while a new request is in flight. Test `pending(saved)` before an action or a timer reads the reply.
- By default, a second `send` replaces the request that is in flight, and one path through an action can send that mutation only once (`analyze-send-twice`). `mutation saved as shape Reply queue` sends requests one at a time in order, and `mutation saved as shape Reply parallel` runs sends together without cancelling earlier ones; both are exempt from `analyze-send-twice`, and `parallel` cannot use `then` (`type-parallel-then`, use `refreshes` or `queue` instead).
- The action in `then` cannot send its own mutation again (`analyze-then-self-send`). To send several writes in order, declare the mutation `queue` and send each write from the action that makes it. The next one goes out when the one before it answers.
- Setting the mutation, as in `saved = none`, cancels its default send that is in flight. If that send’s reply still arrives, Exact drops it: `saved` stays `none`, and neither `then` nor `on failed` runs. The server may already have taken that request, so the resources named by `refreshes` are asked again once no other send that refreshes them is pending. With `queue` or `parallel`, `saved = none` only clears the value. The sends continue, and the next reply sets `saved` again. A `change` or `after` task that waits for such a resource, as in `when !pending(items)`, and sets the mutation would then run again. The compiler refuses it (`analyze-change-cycle`) unless its gate also requires that no send is pending, or its action itself decides whether the task runs again. Gate or key it on the resource's value instead. In the mutation's `on failed` handler, `saved = none` only clears the failure.
- `added is Pending` is true while the request is in flight, which stops a second press from sending again.
- Give a write's source a [`timeout`](#limit-how-long-a-request-may-take), or on the web a write that never gets an answer stays pending.

After a `timeout` or a lost connection, you don't know whether the server made the write. It may have, or may still be working on it.

- Say "We could not confirm that this was saved", not that it failed.
- `refreshes` asks at once, so its answer can show the state from before the write landed. It is not proof either way.
- Send again only if the server ignores a repeat. Put an id in the request that stays the same each time you send that write, and have the server skip an id it has seen.
- A late reply never reaches a newer send.
- In a `queue`, the next send leaves as soon as the one before it ends, even at its limit or offline. The server may still be working on the earlier write and can apply the two in either order. If the order matters, send a sequence number for the server to check.

For an editor that saves as the person types, see [Send text as a person types](data.md#send-text-as-a-person-types). It keeps the unsent words through a lost connection, a closed screen and a relaunch.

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

Both forms pass `exact check` without a host. The host checks differ.

| `origin` collection | Accepted by `exact check` | Refused by `exact check` |
| --- | --- | --- |
| Unpartitioned | `macos`, `linux` | `web`, `ios`, `android` |
| Partitioned by account | `ios`, `linux` | `web`, `macos`, `android` |

## Time and localization

### Timers

Declare a timer with `task`. Each use of a child component gets its own timer. In an `if` or view `match` arm, hiding an unkeyed child stops the timer and preserves the child's state. The task and state initializers can only use values available at the root.

A keyed child owns its state and timers until its key changes or it leaves the view. A child with local state can use `after`, `every`, `every(frame)` or `change`, without scheduling options. If the compiler refuses the component frame, keep the task in the parent with `key=selected` and put the display inside `for id in [selected] key=id:`.

A keyed `for` row can call a timed child directly in a `column` or a virtualized list. For a non-virtualized list, set `listStyle="none"` and wrap the call in a `column`, `row` or `view` so the child can keep its own frame. Windows refuses that list style. Use a `column` or a virtualized list when targeting all six hosts.

Moving a row or editing a prop preserves a `mount` deadline. Removing the row cancels its timer. In a virtualized list, native hosts discard the timer with the row's state when it leaves the mounted window. Scrolling back starts a fresh timer. On the web, stateful rows keep their state and timers offscreen.

A row can follow a value from its parent. In `task follow key=selected:` with the body `change(sync)`, each row runs `sync` when it mounts and after `selected` changes. Moving a row does not run it.

For an optional `match` arm, a tab panel or a route screen, declare the task in the root and pass values and actions as props.

`every(ms, action)` calls the action again and again, and `after(ms, action)` calls it once. A `mount` task starts at launch or when its arm appears. `when cond` runs the task only while the condition is true, so you start and stop it with a state.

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

`performanceNow()` is the time in milliseconds since the app started, so a timer stores it in state, and a derive that reads that state updates on each tick. Run `contract vocab timers` for timer options such as `wait=idle`.

### The date

`exactTime()` is a built-in host fact filled at launch: `epochAtZero` is the time of the launch in milliseconds since 1970, and `utcOffset` is the offset of the person's time zone in minutes. Because it is built in and synchronous, `resource time = exactTime()` infers its type without `as shape`, and you can read `time.epochAtZero` and `time.utcOffset` directly without `match`. The current time is `epochAtZero + performanceNow()`.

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

| Function | Result |
| --- | --- |
| `calendarAdd(day, n, unit)` | Shift a `YYYY-MM-DD` key by a signed whole number of `"days"`, `"months"` or `"years"` without a time zone. A missing day becomes the target month's last day. An invalid key, a fractional or non-finite count, or a result outside years 0000–9999 gives `none`. |
| `calendarDiff(from, to, unit)` | Count whole `"days"`, `"months"` or `"years"` between two day keys. The count is negative for an earlier end date. An invalid key gives `none`. |
| `formatDate(msOrDayKey, offset, style)` | A timestamp uses the offset. A `YYYY-MM-DD` key keeps its day. Choose `"medium"`, `"month-year"`, `"month-day"` or `"iso"` (the day key). For a month menu, `formatDate("2026-12-24", 0, "month")` gives `December` in en-US and `prosinec` in Czech. Use `"month-short"` for `Dec` in en-US. For the same key, `"weekday"`, `"weekday-short"` and `"weekday-narrow"` give `Thursday`, `Thu` and `T` in en-US. The app chooses the language. The offset is in minutes. |
| `formatDateRange(start, end, style)` | Two day keys as one text: `"medium"` gives `Sep 3 – 9, 2026` in en-US and `2026/09/03～2026/09/09` with a `ja` table. Equal keys give one date. Styles: `"medium"`, `"month-year"` and `"month-day"`. |
| `formatDay(then, now, offset, style)` | "Today", "Yesterday", "Tomorrow" or the date. Styles: `"day"`, `"day-time"`, `"list"` and `"section"`. |
| `formatTime(ms, offset, style)` | The time of day. Styles: `"short"` and `"2-digit"`. |
| `formatNumber(n, style, ...)` | `formatNumber(n, "decimal", 1)`, `formatNumber(n, "percent")`, `formatNumber(n, "compact")` or `formatNumber(n, "currency", "USD")`. Decimal and percent take an optional literal digit count from 0 to 100. In en-US, `formatNumber(249 / 250, "percent", 1)` gives `99.6%`. |

If the app has a strings table that formats differently from en-US, such as `de` or `en-GB`, the host decides which of these functions you can call:

- **iOS, macOS and Windows** format dates, date ranges, times, day labels and numbers for the selected [strings table](#translated-text).
- **The web** follows the selected table only for the `formatDate` styles `"month"`, `"month-short"`, `"weekday"`, `"weekday-short"` and `"weekday-narrow"`. It refuses the other `formatDate` styles, `formatDateRange`, `formatDay`, `formatTime` and `formatNumber`.
- **Android and Linux** refuse `formatDate`, `formatDateRange`, `formatDay`, `formatTime` and `formatNumber` in every style.

To show month or weekday names on Android or Linux, remove those calls, put the names in the strings tables and read them with `t`. Each key must be a literal, as in `month == 12 ? t("december") : t("november")`.

### Translated text

The host's locale at launch selects a table of strings for `t`. A web page follows the browser language as it changes unless the user has chosen a language in the app.

Put one flat JSON object per locale in `strings/<locale>.json` next to `app.contract`. The first argument to `t` is the key. Named arguments fill placeholders such as `{name}`.

```json strings/en.json
{
  "greeting": "Hello, {name}"
}
```

```json strings/de.json
{
  "greeting": "Hallo, {name}"
}
```

```contract
component App:
  view:
    text(t("greeting", name="Exact"))
```

If the first language is `de-AT`, Exact tries `de-AT` and then `de`, so the app shows “Hallo, Exact”. For `en-US` it shows “Hello, Exact”. If no table matches a language, Exact goes on to the next one in the person’s list of preferred languages. On macOS, this list is separate from the regional settings.

In a macOS action, call `setLocale("de")` to choose German for this session. Call `setLocale("")` to follow the current system language again. Live labels, localized dates, times, numbers and `exactTime().resolvedLocale` change together. An explicit 24-hour clock setting still applies when you switch to English. Text saved in a state initializer keeps its original language.

If no table matches or the chosen table lacks a key, Exact uses the base text. The base is `en` unless `app.json` names another with `"strings": { "base": "de" }`. The compiler checks each `t` call against the base table. It rejects translations that add an unknown key (`strings-unknown-key`) or placeholder (`strings-placeholder`).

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

Without `.input` a message chooses by the printed value: `.match $role admin {{Administrator}} * {{Member}}`.

A web page carries the base table and shows its text first. If the selected table differs from the base, the page fetches `exact-texts/<locale>.json`. The labels, `exactTime().resolvedLocale` and the document’s `lang` change together when the page accepts the table. If any table reads right to left, `dir` follows the selected table. Use `t` in the view. A root state initializer cannot read the browser locale at startup.

`formatDate`, `formatDateRange`, `formatDay`, `formatTime` and `formatNumber` write in the language of the selected table on iOS, macOS and Windows. With a `ja` table, `formatDate("2026-12-24", 0, "weekday")` gives `木曜日`. A table can be empty: `{}` in `strings/ja.json` is enough for the formats. On iOS and macOS, times also follow the person’s 24-hour setting. In a live web page, month and weekday names follow the table, and the other formats need the default `en-US`.

`exact check android` and `exact check linux` refuse these five functions, including the `"iso"` style, when any table formats differently from `en-US`, as `ja` and `en-GB` do. For those hosts and the web, which refuses `"iso"` with such a table, build today’s key with `calendarAdd`, then show a key as it is or put the words in the tables. With a `today` key in each table, this label shows the translated word on the due date and the day key on other days:

```contract
component App:
  state now = 0
  state due = "2026-12-25"
  resource time = exactTime()
  derive localMs = time.epochAtZero + now + time.utcOffset * 60000
  derive today = calendarAdd("1970-01-01", floor(localMs / 86400000), "days") ?? ""
  task tick mount:
    every(60000, step)
  action step:
    now = performanceNow()
  view:
    text (due == today ? t("today") : due) testId="due"
```

If `strings/en.json` is the only table and the message has no placeholders, the compiler replaces a call such as `t("title")` with the text at build time.

To add a language picker to a live standalone web page, use the same two tables with this `app.contract`. The buttons switch the text in place. Fragments, embedded apps and snapshots cannot use `setLocale`.

```contract app.contract
component App:
  action german:
    setLocale("de")
  action system:
    setLocale("")
  view:
    column:
      text(t("greeting", name="Exact"))
      button("Deutsch", press=german)
      button("Use browser language", press=system)
```

When an action succeeds, the page saves its last choice in local storage for this app. The document’s `lang` uses the matching table’s name even when the page has no live `t` calls. A page that ships without a script keeps the manifest language. On reload, that choice takes precedence over the browser language. If storage is blocked, the choice lasts for the current session. An empty string clears the choice and follows the browser again. If a table fails to load, choose the language again to retry.

If the page reads `clock.resolvedLocale`, keep `resource clock = exactTime()` active. When all clocks are idle, the language switch waits for one to open.

For iOS, Android, Linux and Windows, omit `setLocale` and let the host choose the language. These targets refuse the command. To offer the choice on the web only, put the buttons and their actions in a component of their own and show it under `if page.platform == "web":`.
