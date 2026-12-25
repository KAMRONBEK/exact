# Contract language reference

This is the formal reference for the language of a `.contract` file in Exact, called Contract Slate v1. The chapters give the grammar, the rules the compiler adds to it, and examples that compile:

- [Lexical rules](#lexical-rules): lines, comments, names and literals.
- [Declarations](#declarations): each form at the top level of a file.
- [Components and actions](#components-and-actions): props, state, requests, tasks, tools and statements.
- [Views](#views): elements, conditions and loops.
- [Expressions and types](#expressions-and-types): precedence, `match`, options, records and types.
- [Semantic restrictions](#semantic-restrictions): rules that the grammar does not show, and limits.
- [Built-in tags](#built-in-tags): tags, attributes, style parts and states.
- [Events](#events): what each event passes to its action, and its record.
- [Host commands](#host-commands): what an action can ask the host to do.

To learn the language, start with the [Contract guide](contract.md). Three other pages cover what this reference leaves out:

- [Standard functions](../../@main/contract/reference/docs/contract-grammar.md) lists each built-in function and method with its result.
- [Test and verify an app](testing.md) covers the steps of an `app.test.contract` file.
- [Compiler diagnostics](../../@main/contract/reference/DIAGNOSTICS.md) explains a refusal by its ID, such as `syntax-tab-indent`.

### Grammar notation

The grammar blocks use these marks:

| Mark | Meaning |
| --- | --- |
| `name = … ;` | Defines a part of the grammar. |
| `"text"` | Text that you type as shown. |
| `a \| b` | Either `a` or `b`. |
| `[ a ]` | `a` is optional. |
| `{ a }` | `a` repeats zero or more times. |
| `( a )` | Groups parts. |
| `block(a)` | An optional `:`, a new line, then one or more `a` lines indented under it. |

`NAME` is an identifier, `STRING` a quoted string, `NUMBER` a number and `NL` the end of a line. `INDENT` opens a level of indentation and `DEDENT` closes it.

`TAG` names an element and `LENGTH` is a length with its unit. A `literal` is a value written directly. A `value` can also be an expression. A `call` is a name followed by arguments in parentheses, as in `notes()` or `api.save(draft)`.

### Host support

A form can be valid Contract and still be refused by a host. A **Hosts** column in this reference says which hosts accept a form when you run `exact check <host>`, for the web, iOS, macOS, Android and Linux. "None yet" means that all five refuse it.

A host can accept an event or a control before it sends or draws it. [Interactions across hosts](interactions.md) and [Controls on each host](controls.md) list those cases.

## Lexical rules

A Contract file is UTF-8 text, with or without a byte order mark. Lines end in `\n` or `\r\n`.

### Lines and indentation

Indentation makes blocks. Use two spaces per level. Tabs are refused (`syntax-tab-indent`). When a line moves back out, it must line up with an enclosing block (`syntax-bad-dedent`).

```contract
component App:
  state count = 0
  action add:
    count = count + 1
  view:
    column(gap=8):
      text(`Count: ${count}`)
      button("Add one", press=add)
```

- A block header ends in `:`. The parser accepts a header without it (except on a `fn` block without `=`), and `exact fmt --canonical` adds it.
- Braces never make a block (`syntax-legacy-brace-block`). Braces are used only for `use { … }`, `type = { … }`, `with { … }` record updates and braced `match` expressions.
- Inside `( )` and `[ ]`, line breaks and indentation have no meaning, so an expression or a list of attributes can span lines.
- Outside them, a line that ends in `||`, `&&`, `??`, `+`, `-`, `*`, `/`, `==`, `!=`, `<=` or `>=` continues on the next line. Put a ternary that spans lines in parentheses.
- `;` can separate two items on one line at the top level and in `type`, `style`, action and declaration blocks (not between view nodes).

### Comments

`//` starts a comment that runs to the end of the line. There is no block comment. A comment inside `${…}` is refused (`syntax-template-expr`).

`/-` removes the next item from the program and still parses it. It works before a declaration, a component member, an action statement, a view node, a list item, a `use { … }` name, an `app` capability, a `type` field, a `with { … }` update, an enum case, a `match` case, a `routes`/`source`/`api`/`assert` entry, a style row, a component call argument or an attribute in parentheses. It cannot stand before an operand (`syntax-slashdash-placement`).

```contract
component App:
  /- state unused = 2
  view:
    column:
      /- text("Not drawn")
      text("Drawn")
```

### Names

```text
NAME   = ( letter | "_" ) { letter | digit | "_" | "-" letter } ;
letter = "a" … "z" | "A" … "Z" ;
digit  = "0" … "9" ;
```

A hyphen belongs to a name only when a letter follows it. `max-size` is one name, and `max - size` is a subtraction. Before `=`, attribute names can also start with `-exact-`, `-webkit-`, `-apple-` or `--`, and `tag#id` sets an element's `id`.

These 16 words are reserved, so a state, an action or a parameter cannot use them:

`when`, `if`, `else`, `for`, `in`, `match`, `case`, `as`, `fn`, `and`, `or`, `not`, `true`, `false`, `none`, `some`

Other words, such as `state` and `view`, are keywords only where the grammar expects them. A record field, a named argument and an attribute can use any word.

### Literals

| Literal | Form | Rules |
| --- | --- | --- |
| Number | `12`, `12.5`, `1e3`, `1e-3`, `1E3` | Starts with a digit. No leading zero (`syntax-bad-number`), no leading dot, and must fit in a finite double. |
| Length, angle or time | `8px`, `-8px`, `50%`, `2s` | The unit touches the number, and the value is a string (except `ms` and `s` in a `task` duration, which evaluate to a number of milliseconds; other units there fail with `syntax-unit-mismatch`). Units: `px`, `ms`, `s`, `deg`, `rem`, `em`, `vh`, `vw`, `dvh`, `dvw`, `fr`, `ch`, `%`. Put any other unit in quotes (`syntax-unquoted-length`). |
| String | `"text"` | On one line. |
| Template | `` `Hello, ${name}` `` | On one line. Each `${…}` holds an expression whose type is a number, a string, a string enum or a bool. |
| Bool | `true`, `false` | |
| Missing value | `none` | The empty case of an option. |
| List | `[1, 2, 3]` | A trailing comma is allowed. |
| Colour | `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa` | A string literal, valid anywhere a string is accepted. |

A string and the text of a template take these escapes: `\n`, `\t`, `\"`, `\\`, `` \` ``, `\$`, `\u2011` (four hex digits) and `\u{1F600}` (one to six). Any other escape is refused (`syntax-bad-escape`).

`%` after a number is a unit when it touches the number and no operand follows. Otherwise it is the remainder operator, as in `n % 2`.

## Declarations

A file is a list of declarations. An app's first `component` is its root (the screen that opens), unless an [`app`](#app) declaration names another component.

```text
file        = { declaration } ;
declaration = use | type | enum | fn | data
            | source | api | collection
            | style | keyframes | theme | font | sound | timeline
            | decoration | atom | color-profile
            | app | routes | component | members | assert | preview ;
members     = "members" NAME block(member) ;
```

To split a component across files, write its [members](#components-and-actions) in a separate file under `members Name:`, where `Name` is the component's name. Load the file with `members "./path.contract"` inside the component.

Write tests (`test`) and top-level properties (`always`, `after` and `never`) in a [test file](testing.md) beside the app. A component can also declare properties inside its body.

### use

```text
use      = "use" ( names | "{" names "}" ) "from" STRING NL ;
names    = use-name { "," use-name } [ "," ] ;
use-name = NAME [ "as" NAME ] ;
```

`use Card, Row as ListRow from "./parts.contract"` brings in declarations from another file. The specifier is a relative `.contract` path, a built-in `exact:` module (`exact:content`, `exact:motion`) or a package name. A TypeScript or JSON file cannot be imported (`contract-no-imports`): call its exports as a [source](typescript.md), or read a JSON file with [`data`](#data).

### type and enum

```text
type          = "type" NAME "=" "{" member-field { ( "," | ";" | NL ) member-field } [ "," ] "}" ;
member-field  = NAME ":" type-expr [ where ] [ "=" field-default ] ;
field-default = [ "-" ] NUMBER | STRING | "true" | "false" | "none" | "[" "]" ;
variant-field = NAME ":" type-expr ;
enum          = "enum" NAME "=" ( cases | strings ) ;
cases         = [ "|" ] case { "|" case } ;
case          = NAME [ "(" variant-field { "," variant-field } [ "," ] ")" ] ;
strings       = [ "|" ] [ "*" ] STRING { "|" [ "*" ] STRING } ;
where         = "where" ( [ "-" ] NUMBER ".." [ "-" ] NUMBER | "!isEmpty" ) ;
```

```contract
type Book = {
  title: string where !isEmpty,
  rating: number where 0..5,
}

enum Shelf = Unread | Reading(page: number) | Finished

enum Sort = *"title" | "rating"

component App:
  state book = Book(title="Dune", rating=4)
  state shelf = Shelf.Reading(12)
  state sort: Sort = "title"
  action rate:
    book = book with { rating: 5 }
  view:
    column(gap=8):
      text(`${book.title}: ${book.rating}`)
      text(match shelf { case Unread => "Not started", case Reading(p) => `Page ${p}`, case Finished => "Done" })
      text(`Sorted by ${sort}`)
      button("Rate it 5", press=rate)
```

- Build a record with its type's name and its fields, as in `Book(title="Dune", rating=4)`. Contract has no `{ … }` record literal.
- You can leave out a field that declares a default, such as `rating: number = 4`. Use a literal of the field's type, including a quoted string enum member, `none` for an option or `[]` for a list. Any other missing field is refused (`type-record-missing`).
- An enum's cases start with a capital letter and can carry typed fields (without `where`). A string enum lists quoted strings instead, and `*` marks its default.
- In one file, every type and enum needs its own name. A repeated name is refused with `type-duplicate-shape` for two types, `syntax-duplicate-declaration` for two string enums and `type-duplicate-enum` for any other pair.
- After `=` you can also indent one member per line, each with an optional leading `|`. The old headers `shape Name:` and `enum Name:` are refused (`syntax-legacy-shape`, `syntax-legacy-enum`).

### fn

```text
fn      = "fn" NAME "(" [ params ] ")" "->" type-expr [ where ]
          ( "=" ( expr NL | NL INDENT fn-body DEDENT )
          | ":" NL INDENT fn-body DEDENT ) ;
params  = param { "," param } [ "," ] ;
param   = NAME ":" type-expr [ where ] ;
fn-body = { "let" NAME "=" expr NL } ( expr NL | if-expr | match-block ) ;
if-expr = "if" expr block(fn-body)
          { "elif" expr block(fn-body) }
          "else" block(fn-body) ;
```

A `fn` can read its parameters, local bindings and file-level `data`. It cannot read component state. Its block ends with one result after any `let` bindings. Each branch of an `if` follows the same rule. A `fn` cannot call itself (`type-fn-recursive`).

```contract
fn grade(score: number) -> string:
  let rounded = floor(score)
  if rounded >= 90:
    "A"
  elif rounded >= 80:
    "B"
  else:
    "C"

component App:
  state score = 84.5
  view:
    text(grade(score))
```

### data

```text
data = "data" NAME ":" type-expr [ where ] ( "from" STRING | "=" const-expr ) NL ;
```

`data` holds a value fixed when the app compiles, and nothing can assign it (`type-assign-const`). `from "./file.json"` reads a `.json`, `.md` or `.txt` file. After `=`, write a constant value (a literal, negative number, `!bool`, `none`, `some(…)`, list, record constructor or earlier `data` name), not a runtime calculation (`data-const-expr`).

A declaration in a component hides file-level `data` of the same name only in that component. See [Data from a file at build time](contract.md#data-from-a-file-at-build-time).

### source and api

```text
source      = "source" NAME "(" [ params ] ")"
              ( "->" type-expr | "as" ( "shape" type-expr | "remote" "X3RS" ) )
              block(source-line) ;
api         = "api" NAME block( source-line | endpoint ) ;
endpoint    = "source" NAME "(" [ params ] ")" ( "->" type-expr | "as" "shape" type-expr )
              [ block( verb-line | source-line ) ] ;
verb-line   = ( "get" | "post" | "patch" | "put" | "delete" ) STRING NL ;
source-line = ( "url" STRING
              | "socket" NAME
              | "origin" "serving"
              | "method" STRING
              | "header" STRING STRING
              | "body" "json"
              | "graphql" STRING
              | "pointer" STRING
              | "refusal" ( STRING | "none" )
              | "live"
              | "timeout" ( NUMBER | "none" )
              | "next" ( "link" | "from" STRING "query" STRING )
              | "max-pages" NUMBER ) NL ;
```

| Line | Meaning |
| --- | --- |
| `url "https://…/{id}"` | The address. `{id}` inserts the parameter `id`. An `api` can set a shared base URL, including `url "{env:NAME}"` as the entire base URL for a declared build setting (endpoints that inherit `url` can omit their body). |
| `socket book` | Sends each `send` call as a JSON message on the open WebSocket of the source `book`, which a root resource in `event_streams` must read. Add only `body json` and return `bool`. Web only. See [Subscribe to a WebSocket](../../@main/contract/reference/docs/recipes/socket-ticket.md). |
| `origin serving` | Lets `url` be a path on the server that serves the app. |
| `method "POST"` | The HTTP method defaults to `GET` for requests without a body. |
| `header "Name" "value"` | A request header. `{id}` inserts a parameter, and `{secret:name}` a stored secret. |
| `body json` | Sends the parameters as one JSON object, without any that only a `header` line names. Set a method other than `GET`, except with `socket`, which takes no `method`. |
| `graphql "query …"` | Sends a GraphQL operation by `POST` with the parameters as its variables. Omit `method` and `body`. |
| `pointer "/data"` | Reads the reply from this JSON Pointer. |
| `refusal "error"` | Checks `error` for a refusal code after `reason`. Use `refusal none` to clear the fallback set by an `api`. |
| `live` | [Keeps the answer up to date](contract.md#keep-a-resource-up-to-date) while a resource shows it. Exact asks again on its own. |
| `timeout 20000` | [Ends a request](contract.md#limit-how-long-a-request-may-take) that takes longer than this many milliseconds, at least 100. Use `timeout none` to clear the limit set by an `api`. |
| `next link` | Follows the next link in a served collection's `GET` response. |
| `next from "/cursor" query "cursor"` | Reads the next cursor at the given JSON Pointer and sends it as a query parameter. Use a separate `pointer` for the items. |
| `max-pages 25` | Limits a source with `next` to 25 pages. The default is 50 and the range is 1 to 1,000. |

Only `header` can appear more than once in a source. [Resources and mutations](contract.md#resources-and-mutations) shows `source` and `api` in an app. The [server-driven UI demo](sdui.md) declares a source with `as remote X3RS`. On the web, [mount the screen with a script](server-driven-ui.md#draw-the-screen). The declaration alone does not fill a `remote-surface`.

### collection

```text
collection = "collection" NAME ":" NAME
             ( "key" key ( "origin" | "from" call ) [ block(clause) ]
             | [ ":" ] NL INDENT "key" NAME NL { clause } DEDENT ) ;
key        = NAME | "(" NAME "," NAME ")" ;
clause     = "order" ( "(" ( NAME [ "asc" | "desc" ] | NAME "," NAME ) ")" | "served" ) NL
           | "partition" "account" "keep-sealed" NL
           | NAME "from" STRING NL ;
```

A collection is a set of records of one type, each found by its key. With `origin`, or with the indented form, the app creates the records. With `from source()`, a server does, and the collection must set an `order`.

- Composite keys (`key (a, b)` with `order (a, b)`) and `order served` are for `from` collections only. `desc` is for `origin` collections only; a `from` collection's `order (…)` matches its key ascending.
- `partition account keep-sealed` keeps each signed-in account's records apart. Only an `origin` collection takes it.
- `title from "/meta/title"` reads a field from another place in the reply. Only a collection with `from` takes it.

An `origin` collection has one string key. A served collection can use a two-field key. An app declares at most one collection, and not every host accepts one. See [Keep records in a collection](data.md#keep-records-in-a-collection).

### style

```text
style        = "style" NAME block(style-line)
             | "style" NAME "=" NAME "with" block(style-line)
             | "style" NAME "(" style-params ")" block(style-line) ;
style-params = NAME ":" type-expr { "," NAME ":" type-expr } [ "," ] ;
style-line   = row | style-state | part | media ;
row          = NAME "=" value { NAME "=" value } NL ;
style-state  = [ "&" ] ":" ( "hover" | "active" | "focus-visible" | "disabled" | "checked" ) block(row)
             | ":" ( "hover" | "active" ) "::slider-thumb" block(row) ;
part         = "::" NAME block(row) ;
media        = "@media" "(" ( "min-width" | "max-width" ) ":" NUMBER [ "px" ] ")" block(media-line)
             | "@media" "(" "prefers-reduced-motion" ":" "reduce" ")" block(media-line)
             | "when" "env" "." "reducedMotion" block(media-line) ;
media-line   = row | part | [ "&" ] ":" ( "active" | "disabled" | "checked" ) block(row) ;
```

```contract
style Card:
  padding=12
  border-radius=8
  @media (min-width: 600px):
    padding=24

style Wide = Card with:
  padding=32

style Inset(amount: number):
  padding=amount

component App:
  state wide = false
  state amount = 4
  action toggle:
    wide = !wide
    amount = amount + 4
  view:
    column(gap=8):
      column(class=(wide ? Wide : Card)):
        text("A card")
      column(style=Inset(amount)):
        text("An inset")
      button("Change", press=toggle)
```

- Apply a style with `class=Card`, choose among up to 16 with ternaries, or compose styles in order with `style=[Card, wide ? Wide : none, Inset(amount)]`. `none` applies no style. An element's own attributes win over its class or style list.
- `style Child = Base with:` copies `Base` and changes some rows.
- A style with parameters can compute its rows. Apply it with `style=Inset(amount)` or inside `style=[…]`.
- The rows in a plain style are literals (plus unquoted `animation-timeline=Name` for a declared `timeline`).
- `@media` widths take a nonnegative pixel number (`600px` or `600`); other units are refused (`syntax-media-unsupported`). `:hover` and `:focus-visible` cannot go inside `@media` (`lower-media-state-literal`).

[Style parts and states](#style-parts-and-states) lists the names that `::` and `:` accept and the hosts that draw them.

### keyframes

```text
keyframes = "keyframes" NAME block(stop) ;
stop      = ( "from" | "to" | NUMBER "%" ) { "," ( "from" | "to" | NUMBER "%" ) } row ;
```

Use one with the `animation` attribute, as in `animation="Fade 1s"`. Percentages run from `0%` to `100%`. The rows take literals or constant palette calls (such as `accent()` or `tone(…)`), never booleans.

### theme, font, sound and other resources

```text
theme         = "theme" block( NAME "=" STRING NL ) ;
font          = "font" STRING ( "=" STRING NL | block(face) ) ;
face          = NUMBER [ NUMBER ] [ "italic" ] "=" STRING NL ;
sound         = "sound" STRING NL ;
timeline      = "timeline" NAME NL ;
decoration    = "decoration" NAME ( row | block(row) ) ;
atom          = "atom" NAME [ row ] [ INDENT { row | style-state } DEDENT ] ;
color-profile = "color-profile" "--" NAME row ;
```

- `theme` names colours for the app. [Name colours, lengths and modes](forma.md) covers `app.forma`, which does more.
- A `font` names a TTF or OTF file. A face starts with its whole-number weight (`1` to `1000`), or the lighter and heavier ends of a variable font's weight range (`syntax-font-weight`).
- `sound` registers a WAV file under `assets/` (16-bit int or 32-bit float PCM, 1 or 2 channels, 8 to 96 kHz, up to 10 seconds).
  On the web, iOS and macOS, declare `sound "assets/kick.wav"` and call `playSound("assets/kick.wav", group="drums")` on a press. A new hit in the group ends the previous one when it starts. Omit the group to let hits overlap.
  In a drag action, `setSounds(group="drums", playbackRate=x)` changes pitch without restarting the clip. Gain ranges from 0 to 1, rate from 0.25 to 4, and pan from −1 to 1. Waiting hits take changes immediately.
  An app can have 32 sounds playing and 256 waiting. Further hits are dropped, as are hits that a browser blocks and hits that are ready more than 100 ms late. On iOS, `audio_session` in `app.json` decides whether sounds follow the silent switch and mix with other apps.
  Android, Linux and Windows refuse `sound` declarations and these commands, as do iOS and macOS apps with `worlds`, and the shared iOS development host. For timed samples on standalone Android, [install the audio module](../../@main/modules/AUTHORING.md#schedule-short-sounds).
- `timeline Beat` names an animation clock. The compiler reads `animation-timeline=Beat` as `-exact-clock(Beat)`. All five hosts refuse that clock. The web accepts [CSS scroll and view timelines](../../@main/web/ELEMENTS-AND-STYLES.md) such as `animation-timeline="--feed"`, `animation-timeline="scroll()"` and `animation-timeline="view()"`. On iOS, give the scroller a name with `scroll-timeline="--feed y"` and set `animation-timeline="--feed"` on the animated view.
- `decoration` [colours a range](#decorations) in a plain `textarea` on iOS.
- `atom` shows part of a text as an inline label. On iOS and macOS a [`textarea` or a Markdown `text`](#atoms) draws it, and on the web a [`textarea`](../../@main/web/DATA.md#edit-plain-text-with-mentions) does. It takes `prefix="@"`, or `link="user:"` or `link="relative"` with `markup="markdown"`, and an optional `role` of `"button"`, `"link"` or `"none"`. The web takes an atom's colours from `atomFaces` and refuses style rows on the declaration.
- `color-profile` registers an ICC profile with `src="assets/…"` and optional `rendering-intent` (`"relative-colorimetric"`, `"absolute-colorimetric"`, `"perceptual"` or `"saturation"`).

### decorations

In a standalone iOS app, a plain `textarea` needs both `value` and an `input` handler to use `decorations`. A `decoration` names the paint. Pass `decorations` the text you used to find the ranges and a list of spans. Here the handler saves each edit so the first mention grows as you type, up to the next space.

```contract
decoration mention color="light-dark(#d52052, #ff85ad)"
component App:
  state note = "hi @sam"
  derive atSign = note.indexOf("@")
  derive start = atSign < 0 ? note.length : atSign
  derive space = note.slice(start).indexOf(" ")
  derive end = space < 0 ? note.length : start + space
  action typed(value: string):
    note = value
  view:
    textarea value=note input=typed aria-label="Note" decorations=TextDecorations(value=note, spans=[TextDecorationSpan(name="mention", start=start, end=end)])
```

Offsets count UTF-16 code units from zero. The span includes `start` and stops before `end`. Exact truncates fractions, clips ranges to the text and skips empty spans and unknown names. If a span’s `start` or `end` expression yields infinity or `NaN`, the field shows the new text without decorations. If you calculate an offset in a separate `derive`, guard against division by zero. A non-finite result in a `derive` rejects the whole update.

Use `color` and `background-color` for the text and its background. For colours from a declared `color-profile`, supply an sRGB value or a `light-dark` pair instead. Later spans win for each colour they set. To use `background-color="currentcolor"`, set an explicit `color` on the same decoration. An `unset` colour leaves that part of the range unchanged, as do `color="inherit"` and `color="currentcolor"` for the text.

Use `text-decoration-line="underline"`, `"line-through"` or `"underline line-through"` to add lines. Overlapping lines combine. A span with `"none"` adds no line and leaves the others in place. Omit `text-shadow` or set it to `"none"`.

The paint leaves the text and typing style unchanged. While the keyboard marks text for composition, the field hides its decorations. They return when composition ends.

Other targets require you to omit `decorations`. A single-line `input` and a Markdown editor also require plain values without `decorations`.

### atoms

In a standalone iOS or Mac app, a `text` or a `textarea` with `markup="markdown"` can show a link or a token as a pill with an icon and a label of its own. Name the declared kinds in `atoms`, and pass `atomFaces` one record for each token that needs more than the link's text.

```contract
atom rank link="rank:" padding-inline="0" background-color="transparent" -exact-icon-size="0.9em" gap="0"

component App:
  state rank = "1"
  derive faces = [AtomFace(source="[1](rank:key)", label=rank, icon="symbol:checkmark", title="", color="", backgroundColor="", direction="", ariaLabel=`Rank ${rank}`)]
  view:
    text "Food [1](rank:key)" markup="markdown" atoms="rank" atomFaces=faces
```

| `AtomFace` field | On iOS and macOS |
| --- | --- |
| `source` | The whole token as the Markdown writes it. Equal tokens share a face. |
| `label` | The text in the pill. `""` keeps the link's own text. |
| `icon` | An image source, or `""` for none. A symbol takes the label's colour. A picture keeps its own colours, and the pill holds its place while it loads. |
| `color`, `backgroundColor` | An sRGB colour, a `light-dark()` pair or a fixed theme colour. `""` keeps the declaration's colour. |
| `direction` | `"ltr"`, `"rtl"` or `""` for the direction of the line. |
| `ariaLabel` | What VoiceOver reads in place of `label`. |
| `title` | Not used. |

A link with a declared scheme is a pill even without a face, so `atomFaces=[]` is enough for it. A `prefix` token and a `link="relative"` link need one.

The declaration takes `color`, `background-color`, `border`, `border-radius` in px, `text-decoration-line`, `padding-inline`, `gap` and `-exact-icon-size`. Both hosts refuse `outline` and do not use `:hover` or `:checked`.

A line can break before or after a pill but not inside it. A pill wider than its line shortens its label. Copying from a text with `user-select="text"` gives the Markdown source of each pill. A press on a pill does nothing.

In a `textarea` the value stays the Markdown source. An arrow key passes a pill in one step. Backspace selects a pill, and a second Backspace deletes it. The pill stays while you edit the paragraph around it.

For a field in which only the tokens are special, such as a list of recipients, leave out `markup`. `*word*` and `# ` then stay as typed, and a `prefix` token is a pill. Links need `markup="markdown"`.

```contract
atom mention prefix="@"

component Recipients:
  state to = "@ada and *you* "
  action edit(v: string):
    to = v
  view:
    textarea value=to input=edit atoms="mention" atomFaces=[AtomFace(source="@ada", label="Ada", icon="", title="", color="", backgroundColor="", direction="", ariaLabel="")] aria-label="To"
```

iOS and macOS refuse `atoms` without `atomFaces`. The other native targets refuse them everywhere. An app that uses `atomFaces` also links the image loader, because an icon can be a picture.

### routes

```text
routes      = "routes" NAME [ field { field } ] block( route | redirect ) ;
route       = [ "tab" ] NAME STRING [ route-query ] [ "split" ] [ present ]
              ( NAME { field } | { field } [ NAME ] )
              [ block( route-query NL | field { field } NL | guard | route | redirect ) ]
            | "notfound" [ NAME ] { field } ;
present     = "modal" | "fullscreen" | "modal-on-compact" | "modalOnCompact" ;
route-query = "?" param-q { "&" param-q } ;
param-q     = NAME [ ":" route-type ] [ "identity" ] [ "=" literal ] [ "identity" ] ;
route-type  = "string" | "uint" | "int" | "bool" | NAME ;
field       = ( NAME | "android.detents" ) "=" value ;
guard       = "when" expr "else" "redirect" NAME NL ;
redirect    = "redirect" STRING "->" NAME [ "status" "=" NUMBER ] NL ;
```

```contract
routes nav:
  tab home "/" Home
  item "/item/:id: uint" Item:
    edit "/item/:id: uint/edit" modal detents="medium,large" Edit
  notfound render=build
  redirect "/old" -> home status=301

component App:
  view:
    main(width="100%", height="100%"):
      outlet

component Home:
  view:
    text("Home")

component Item(id: number):
  view:
    text(`Item ${id}`)

component Edit(id: number):
  view:
    text(`Edit ${id}`)
```

- The `routes` header takes optional `back="back"` (back action name), `shell=Component` and `pending=Component` (default guard pending component).
- `:id` in a path is a parameter, and the route's component takes it as a prop of the same name. It is a `string` unless you type it as `uint`, `int`, `bool` or a unit enum (one without payload fields): `/item/:id: uint`.
- A `number` or `Id<Book, number>` prop requires a `uint` or `int` parameter. A `bool` prop requires a `bool` parameter. A `string` or `Id<Book>` prop takes the decoded text of any parameter, including an enum. Use `formatId(id)` to display either kind of ID. A route always passes a value, so the prop cannot be optional. A mismatch gives `route-param-type`.
- An indented route opens on top of the one above it. Repeat the parent's parameters with their types, as `edit` does.
- `search "/search" ?q: string = "" Search` declares a query parameter that supplies the `q` prop. Separate two with `&`. Give path and query parameters distinct names. The `: type` is optional (defaults to `string`), and `identity` marks a parameter that identifies the screen visit.
- The default must match the query parameter's type, even on a route without a component. For a non-string parameter, `""` can mean missing only when a `string` or `Id<Book>` prop reads that query.
- If no parameter has the same name, the outlet supplies `url` and `visitId` as text and `entry` as an `Entry`.
- `when signedIn else redirect login`, indented under a route, is its guard. A route has at most one. Query, field and guard lines come before the indented routes (`syntax-route-clause-order`). The target route cannot require path parameters or query parameters without defaults (`route-guard-target-params`). If it has a query named `next`, that query receives the refused address and must be a `string` (`route-guard-next-type`). Guards cannot cycle (`route-guard-cycle`), and guarded routes cannot use `render=build` or `render=cached` (`route-guard-static-render`).
- A guard sees the state at the end of an action. An action can sign the user in and open the guarded screen, in either order. A guard that reads `top(nav)` sees the screen that opens.
- While a guard waits for an answer, the `pending` screen shows in place of the `outlet`. A view without an `outlet` shows it in place of everything inside its root element, but only while the guard of the open screen waits.
- In an `outlet`, a screen that its guard refuses draws nothing and makes no request, also behind a modal login screen or in a tab that is not open. This needs a guard made of names, fields, literals, comparisons, `&&`, `||`, `!` and `?:`, the same in the derives it reads. Do not give a name that the guard reads to a loop or match variable of the root view or to an action parameter of another component, and declare no function named `top`. Any other guard, such as one that calls a function, computes a number, or reads the router in a derive or for more than `top(nav)`, still chooses the screen, but the refused screen can keep its view and its requests there.
- A guard chooses the screen and protects no data. The published files of a web app contain the text of guarded screens, so your server must check who asks before it sends an answer. The browser hides a guarded screen until the guard is asked, but shows it when JavaScript is off.
- A `redirect` can capture typed path parameters (`redirect "/old/:id: uint" -> item`) and can appear nested under a route. Its status is 301, 302, 307 or 308, and 302 unless you set it.

Run `exact check web` for your routes.

A route line takes these fields:

| Field | Values | Meaning |
| --- | --- | --- |
| `render` | `client`, `build`, `cached`, `request` | Defaults to `client`. Use `build` to prerender pages. The static web publisher emits a shell for an open route even with `cached` or `request`. The browser renders the requested URL. |
| `activate` | `idle`, `never`, `interaction` | When the web page starts its script. |
| `paint` | `settled`, `boot` | Defaults to `settled`. `boot` requires `render=cached` or `render=request`. Neither option enables server rendering. |
| `pages` | A `string[]` expression or external `source` call | The parameter values to make pages for. Requires a route with exactly one path parameter (`type-route-pages`); needed for `render=build` and refused on `render=client`. |
| `scroll` | A string or template (referencing `id`) | The ID of the element that scrolls for the screen. |
| `window` | `current`, `reuse`, `single`, `new` | The window that opens the route. |
| `pending` | A component | Drawn while a guard waits for an answer. |
| `detents` | `"medium"`, `"large"`, `"fit-content"`, a height or a percentage, separated by commas or spaces | The heights where a modal rests. |
| `android.detents` | A second list of detents | Overrides `detents` on Android. Supply both lists. |
| `sizing` | `"form"`, `"page"` | The size of a modal on a large screen. |
| `width` on a form | A positive number literal | The preferred width in points on iOS and macOS or CSS pixels on the web. Omit it on other hosts. |
| `undimmed` | A quoted string that occurs exactly once in each detent list | The largest detent that leaves the screen behind it undimmed. |
| `edgeAttached`, `scrollExpands`, `widthFollowsPreferredContentSize` | `true`, `false` | How a modal attaches, grows and sizes itself. |
| `width`, `minWidth`, `minPane`, `maxPane` | A whole number | The pane widths of a `split` route. Set `minPane` and `maxPane` together. |
| `empty` | A component | Drawn in the second pane of a `split` route before a child opens. |

`detents`, `sizing` and the sheet options need `modal` or `modal-on-compact`. See [Routes and overlays](contract.md#routes-and-overlays).

Use `results "/results" modal sizing="form" width=640 detents="fit-content"` to fit the height to the text at the width the form gets. Compact presentations use the available width. On macOS, resizing the sheet by hand takes precedence over the preference.

### component

A `component` holds state, actions and a view. [Components and actions](#components-and-actions) gives its grammar.

### app

```text
app        = "app" NAME [ "uses" "[" [ capability { "," capability } [ "," ] ] "]" ] NL ;
capability = "http" "(" STRING ")" | "routes" | "timers" | "storage" | NAME ;
```

`app App uses [http("https://api.example.com"), timers]` names the root component (reordering it ahead of earlier components; an unknown component fails with `syntax-app-unknown-root`) and states what the app may use. Omitting `uses […]` declares an empty capability list. Built-in named capabilities are `audio`, `camera`, `clipboard`, `files`, `haptics`, `midi`, `open-url`, `share`, `wakelock` and `window`, plus any declared module name (an unknown name fails with `analyze-unknown-capability`). The compiler refuses a use that the list leaves out (`analyze-undeclared-capability`).

### assert and preview

```text
assert   = "assert" expr [ "===" expr ] NL
         | "assert" NAME "(" [ named-args ] ")" block( "do" NAME [ "(" [ args ] ")" ] NL | "expect" expr [ "===" expr ] NL ) ;
preview  = "preview" STRING [ "(" [ named-args ] ")" ] [ ":" ] NL INDENT [ provide ] node DEDENT ;
provide  = "provide" block( NAME "=" expr NL ) ;
named-args = NAME "=" expr { "," NAME "=" expr } [ "," ] ;
```

```contract
fn half(n: number) -> number = n / 2

component App:
  state n = 8
  action halve:
    n = half(n)
  view:
    button(`${n}`, press=halve)

assert half(8) === 4

assert App():
  do halve()
  expect n === 4

preview "Dark" (scheme="dark"):
  App()
```

An `assert` runs when the file compiles. A false top-level assertion fails with `assert-failed`, a false `expect` in a component scenario fails with `assert-state-failed`, and a type mismatch fails with `type-assert-mismatch`. `===` is valid only in `assert` and scenario `expect` lines. `assert Component(…)` names an uppercase component with `prop=expr` arguments (no positional arguments), and `do action` can omit `()`.

A `preview` shows one root node. An optional `provide:` block supplies values to that node. The options are `width`, `height` and `text-scale` (positive numbers), `scheme` (`"light"` or `"dark"`), `reduced-motion` (a boolean) and `now` (milliseconds since the epoch). Run `contract previews app.contract --verify` to check the preview. It reports unknown options as `preview-unknown-option`.

## Components and actions

A component is a header, then sections and members in any order, with one `view`. The first component in the app's file is the root unless an [`app`](#app) declaration names another component. The root takes no props (`analyze-root-props`).

```text
component  = "component" NAME [ "(" header { "," header } [ "," ] ")" ] block( section | member ) ;
header     = param [ "=" expr ] | "@" NAME [ "?" ] [ ":" "view" ] ;
section    = "props" block( param [ "=" expr ] NL )
           | "in" param [ "=" expr ] NL
           | "event" NAME "(" [ action-param { "," action-param } [ "," ] ] ")" NL
           | "bind" NAME "=" NAME NL
           | "slot" ( [ NAME ] NL | block( NAME [ "=" expr ] NL ) )
           | "provide" block( NAME [ "=" expr ] NL )
           | "inject" block( NAME ":" type-expr [ "=" expr ] NL )
           | "fragment" NAME [ "(" [ frag-param { "," frag-param } [ "," ] ] ")" ] block( node )
           | "chrome" block( chrome-row NL )
           | "parts" block( NAME ":" NAME { NAME } NL )
           | "params" block( NAME ":" NAME "=" STRING { NAME "=" ( STRING | NUMBER ) } NL )
           | "members" STRING NL
           | "requires" expr NL
           | ( "always" | "after" | "never" ) ...
           | "view" block( node ) ;
frag-param = NAME [ ":" type-expr ] ;
chrome-row = ( "title" | "tab-bar" | "bar" ) "=" expr | "scroll-edge" "=" "primary" ;
member     = state | derive | query | resource | mutation
           | task | sequence | tool | action ;
```

### Props, events and slots

```contract
component App:
  state picked = ""
  action pick(name: string):
    picked = name
  view:
    column(gap=8):
      Card(title="Drinks"):
        Choice(label="Tea", chosen=pick)
        Choice(label="Coffee", chosen=pick)
        @footer:
          text(picked == "" ? "Nothing picked" : picked)

component Card(title: string, @footer?: view):
  slot
  view:
    column(gap=4):
      text(title, font-weight=600)
      children
      @footer

component Choice(label: string, chosen: action(string)):
  view:
    button(label, press=chosen(label))
```

- Give a prop a default of its declared type to make it optional. A default can use file-level `data`, functions and enum cases. Pass values that depend on other props or state at the use site. The only default of an `action` prop is `noop`, an action that does nothing, as in `closed: action(string) = noop`. With this default, a bare `action` means `action()`, which takes no arguments. An `event` and an injected action take no default. A use that leaves out a required prop is refused (`syntax-missing-prop`).
- `in label: string` and `event chosen(name: string)` (or `event chosen(string)`) declare one prop each, on their own lines. An `event` is a prop that takes an action.
- `style: sizing?` lets a use set the component's size with `style=[Name]`. The component writes `style=[style]` once, on its one outer element. See [Size a component where it is used](styles.md#size-a-component-where-it-is-used).
- `slot` accepts the unnamed nodes indented under a use, and `children` draws them. A component that has only named slots refuses unnamed nodes (`syntax-no-slot`). A component has at most one unnamed `slot`. A [`slot:` block](contract.md#let-a-group-own-the-selection) lists values and actions that components in that content can read with `inject:`.
- `@footer: view` (or `@footer`) requires a fill at every use (`type-missing-slot`). Write `@footer?: view` or put `slot footer` on its own line to allow omission. A route cannot fill a named slot.
- Draw each declared slot in the component’s view with a placeholder such as `@footer` (`type-undrawn-slot`).
- Put `@footer:` directly under the use. For a conditional fill, write `@footer when shown:`. Indent content under either form, even for an optional slot. A bare `@footer` under the use goes to `children`. To forward a slot, put its placeholder inside the fill. The compiler refuses unknown names (`type-unknown-slot`) and misplaced fills (`type-misplaced-slot`).
- `provide:` supplies a value to components below it. An `inject:` row reads the nearest binding by name. A default such as `compact: bool = true` applies only when no binding supplies that name.
- In `component WordField(value: string, edit: action(string))`, declare `bind value = edit` to let the caller write `WordField(bind=draft.front)`. This passes `draft.front` as `value` and supplies an `edit` action that updates the field.
- `params:` rows accept optional `range`, `step`, `control`, `options`, `label`, `help`, `group` and `priority` fields.
- Data goes down as props and comes back through actions. Two-way bindings (`in-out`) and `out` members are refused (`syntax-no-two-way-binding`, `syntax-no-out-member`).

### State and derived values

```text
state  = "state" NAME [ ":" type-expr [ where ] ] "=" expr [ "persist" ] NL ;
derive = "derive" NAME "=" expr NL ;
query  = "query" NAME "=" "from" NAME "in" expr [ "where" expr ]
         [ "order" "by" expr [ "asc" | "desc" ] ] [ "limit" expr ] NL ;
```

`query` clauses (`from`, `where`, `order by`, `limit`) can continue on indented lines.

Write the type of a state when its first value does not say it, as in `state items: string[] = []`. Otherwise the compiler infers it from the value and the actions that write it.

`persist` asks the host to [keep a value across launches](data.md). Only the root's state takes it (`type-persist-child`). It accepts a number, string, bool, string enum or ID, a record of accepted types, or an option or list of those (`type-persist-type`).

### Resources and mutations

```text
resource = "resource" NAME "=" call
           [ "for" NAME "in" expr [ "key" "=" expr ] ]
           [ "with" expr { "," expr } ]
           [ "pages" NAME ":" type-expr "next" ( NAME | "(" NAME "," NAME ")" ) "=>" expr "limit" NUMBER ]
           ( "when" expr options [ "keep" ]
           | options [ "keep" [ "when" expr ] | "when" expr [ "keep" ] ] ) NL ;
options  = [ "as" ( "shape" type-expr | "remote" "X3RS" ) ]
           [ "else" ( "empty" "(" [ named-args ] ")" | call ) ]
           [ "transient" ] ;
mutation = "mutation" NAME [ "as" ( "shape" type-expr | "remote" "X3RS" ) ] [ "queue" | "parallel" ]
           [ "refreshes" NAME { "," NAME } ] [ "then" NAME ]
           [ "on" "failed" "(" NAME ")" block( statement ) ] ;
```

The clauses of a mutation, and the clauses of a paginated `resource`, can also go on indented lines under it.

```contract
type Note = {
  id: string,
  text: string,
}

type Saved = {
  ok: bool,
}

source notes() -> Note[]:
  url "https://api.example.com/notes"

source save(text: string) -> Saved:
  url "https://api.example.com/save"
  method "POST"
  body json

component App:
  state draft = ""
  state problem = ""
  resource feed = notes()
  mutation saved as shape Saved
    refreshes feed
    then clear
    on failed(e):
      problem = e.message
      saved = none
  action edit(text: string):
    draft = text
  action clear:
    draft = ""
    problem = ""
  action send:
    if !(saved is Pending):
      send saved = save(draft)
  view:
    column(gap=8):
      input(value=draft, input=edit, aria-label="Note")
      button("Save", press=send, disabled=pending(saved))
      if problem != "":
        text(problem)
      match feed:
        Ok(all):
          for note in all key=note.id:
            text(note.text)
        Pending:
          text("Loading…")
        Failed(e):
          text(e.message)
```

| Clause | Meaning |
| --- | --- |
| `when cond` | Asks only while the condition is true. |
| `with a, b` | Passes these values as further arguments. A change asks again even at the same address. While the same request shows as pending, it finishes first. One or more changes during that read trigger one more read with the latest values. A change replaces a quiet poll immediately. |
| `for x in xs key=x` | One request for each item. It excludes `with`, `when` and `else`. |
| `pages … limit N` | Reads a list page by page, up to `N` pages. `more` asks for the next one. It excludes `with`, `else`, `keep` and `for`. |
| `else empty(…)`, `else source(…)` | The value until the first answer: a zero record with optional field overrides (`empty(field=val)`), or a fallback source call. |
| `keep` | Keeps the last answer while a new one is on its way. |
| `transient` | Leaves the answer out of the cache for the next launch. |
| `queue`, `parallel` | Sends a mutation's requests one after another, or all at once. Without either, a new `send` replaces the one in flight, and `saved = none` cancels it. A reply to a cancelled send is dropped. |
| `refreshes a, b` | Asks these resources again after a reply or a failure. |
| `then act` | Calls the action after a success. `parallel` excludes it. |
| `on failed(e):` | Runs once per accepted failure on a later turn. A retry leaves `e` unchanged. Here `saved = none` clears only that failure and leaves a newer send alone. |

### Tasks

```text
task     = "task" NAME gate block( timer ) ;
gate     = "mount" | "when" expr [ "key" "=" expr ] | "key" "=" expr ;
timer    = "every" "(" ( duration | "frame" ) "," NAME { "," option } ")" NL
         | "after" "(" ( duration | expr ) "," NAME { "," option } ")" NL
         | "change" "(" NAME ")" NL ;
duration = NUMBER [ "ms" | "s" ] ;
option   = "wait" "=" ( "frame" | "update" | "scrollend" | "idle" )
         | "max" "=" NUMBER
         | "tolerance" "=" NUMBER ;
```

A task holds one timer, and its action takes no parameters. An interval is a whole number of milliseconds from 1 to 4,294,967,295. Write `2000`, `2000ms` or `2s` for two seconds.

```contract
component App:
  state running = false
  state seconds = 0
  state saved = 0
  action tick:
    seconds = seconds + 1
  action save:
    saved = seconds
  action toggle:
    running = !running
  task clock when running:
    every(1s, tick)
  task autosave when running key=seconds:
    after(300ms, save)
  view:
    column(gap=8):
      text(`${seconds}s, saved at ${saved}s`)
      button(running ? "Stop" : "Start", press=toggle)
```

- `mount` starts the timer when the component appears. `when` runs it while the condition is true. `key=` starts it again when the value changes. Write `when` and `key=` in either order.
- `every` and a `mount` task's `after` need a literal duration. With `when` or `key=`, `after(delay, act)` reads the delay in milliseconds each time the timer starts. A computed delay rounds up to a whole millisecond, and one below 1 runs as 1 does. One that is not finite or is above the maximum refuses the action that starts the timer, and undoes its writes.
- `change(act)` calls the action when the component appears and after the `key=` value changes. If the value changes again before the action runs, the action runs once and reads the latest state. It needs `key=` and takes no options.
- `wait=` holds the action for the next frame, the next update, the end of a scroll or an idle moment. `max=` limits that wait in milliseconds (`1` to `4,294,967,295`), for `scrollend` and `idle`. `tolerance=` (`0` to `4,294,967,295`) lets the host group timers, and a positive tolerance cannot be used with `wait=`. `every(frame, …)` takes no `wait=` or `tolerance=`.

### Sequences and tools

```text
sequence = "sequence" NAME gate block( "play" "(" expr { "," arg } ")" NL ) ;
tool     = "tool" NAME ( "reads" | "writes" | "destroys" )
           { "additive" | "idempotent" | "closed" } STRING "=" NAME
           [ "returns" expr ] [ "fails" "when" expr ] [ "available" "when" expr ] NL ;
```

A `sequence` describes tracks of sounds and notes on one clock. `contract build` accepts the declaration, but `exact check` refuses it on all five hosts. Its `play` takes the tracks then `bpm=` or `clock=`, and any of `from=`, `countIn=`, `clockOut=` and `ended=`.

A `tool` offers a root action to an agent or the system. Its string describes it to the caller. Each modifier (`additive`, `idempotent`, `closed`) can appear at most once in any order, and `additive` is valid only with `writes`. The `returns`, `fails when` and `available when` clauses appear at most once each in that order, and can go on indented lines.

### Actions

```text
action    = "action" NAME [ "(" [ act-param { "," act-param } [ "," ] ] ")" ] block( statement ) ;
act-param = NAME [ ":" type-expr [ where ] ] ;
statement = "requires" expr NL
          | NAME "=" expr NL
          | "let" NAME "=" expr NL
          | NAME [ "." NAME ] "(" [ args ] ")" NL
          | "send" NAME "=" call NL
          | ( "refresh" | "more" | "retry" ) NAME NL
          | "write" [ NAME "=" ] NAME "." write-op "(" args ")" NL
          | "if" expr block(statement)
            { "elif" expr block(statement) }
            [ "else" block(statement) ]
          | "match" expr block( [ "case" ] pattern block(statement) ) ;
write-op  = "add" | "put" | "set" | "remove" ;
```

| Statement | Rule |
| --- | --- |
| `requires cond` | Comes first. It is checked only when an [`assert`](#assert-and-preview) runs the action, and the app does not include it. Use an `if` to stop an action in the app. |
| `count = count + 1` | Writes a state, the router, or an `option<T>` (`none` or `some(…)`) to a mutation. A derived value cannot be written (`type-assign-not-state`), nor a `data` binding (`type-assign-const`). |
| `let next = count + 1` | Names a value for the rest of its block. It cannot be written again (`type-let-reassign`) or reuse a name in scope (`type-let-shadow`). |
| `reset()`, `mod.cmd(…)` | Runs another action, a [host command](#host-commands) or a module command. |
| `send saved = save(draft)` | Starts a request for a mutation (`type-send-not-mutation`). |
| `refresh`, `retry` | Asks a resource again. `retry` does so only when it failed. |
| `more feed` | Asks for the next page of a resource with `pages` (`type-more-not-paginated`). |
| `write notes.add(…)` | Changes an `origin` collection. |
| `match value:` | Runs one case of an option, an enum, a `string` (with `_`) or a resource or mutation (`Outcome`). |

An action with an empty body does nothing. The compiler works out what an action writes, so an Exact 2 `writes` clause is refused (`syntax-writes-clause`).

## Views

A `view` holds exactly one root element (`lower-one-root`). The root cannot be an `if`, a `for` or a `match` (`lower-root-region`): put those in a `column` or a `main`.

```text
node         = element | use-node | if-node | for-node | match-node | let-node
             | "children" NL | "@" NAME NL | "outlet" NL
             | "empty" NL | "?" NL | with-node ;
element      = TAG [ "#" NAME ]
               ( "(" [ ( content | attr ) { "," attr } [ "," ] ] ")" | [ content ] { attr } )
               [ block( attr-line | style-state | part | media | node | section-node ) ] ;
attr-line    = attr { attr } NL ;
content      = expr ;
use-node     = NAME "(" [ args ] ")" [ "key" "=" expr ] [ block( node | fill ) ] ;
fill         = "@" NAME [ "when" expr ] ( for-node | block(node) ) ;
section-node = "@" NAME [ "(" [ attr { "," attr } ] ")" ] [ "when" expr ]
               ( for-node | block(node) ) ;
attr         = NAME [ "." NAME ] "=" value | NAME ;
if-node      = "if" expr block(node) { "elif" expr block(node) } [ "else" block(node) ] ;
for-node     = "for" NAME [ "," NAME ] "in" expr [ "key" "=" expr ] block(node)
               [ "empty" block(node) ] ;
match-node   = "match" expr block( [ "case" ] pattern block(node) ) ;
let-node     = "let" NAME "=" expr NL ;
with-node    = "with" "style" "(" attr { "," attr } ")" block(node) ;
```

### Elements

Both spellings of an element, with and without parentheses, mean the same.

```contract
component App:
  state name = ""
  action edit(text: string):
    name = text
  view:
    column(gap=8):
      input(value=name, input=edit, aria-label="Name")
      text#greeting(`Hello, ${name}`)
      text "The same element without parentheses" font-size="0.875rem"
```

- Put an element's content first: `text("Hi")`, `button("Save", …)`, `link("Docs", …)`, `image("symbol:…", …)`. The headings `h1` to `h6` take content too.
- In the form without parentheses, put a value with operators in parentheses: `opacity=(on ? 1 : 0.5)`.
- `tag#name` sets the element's `id`.
- In parentheses, a bare name passes the value of the same name: `input(value, …)` is `input(value=value, …)`. Bare `autofocus` (on any element), `switch` and `multiple` (on `input`), and `document` (on `scroll`) stand for `true`.
- Use `bind=stateName` or `bind=draft.front` to edit a state or one field of a record in that state. On `textarea`, `select` and `input`, the binding supplies the value and update action. Omit `value`, `checked`, `input` and `change`. An `input` can use a literal type of text, search, email, url, tel, password, checkbox, range, date, time or datetime-local.
- On iOS and macOS, `bind=selected` on a `list virtualized=true` with one keyed loop keeps the selected keys in a root state. Give each list its own list of keys or optional list of keys.
- A `list` accepts `@section` blocks: `@header`, `@sticky`, `@grid(columns=N)` (`1` to `64`, default `2`), `@rows`, `@loading` / `@loading-more`, `@error` / `@error-more`, `@empty` and `@footer` (with optional `when cond` and optional inline `for`). A `virtualized=true` list accepts only `@rows` and `@empty` (`lower-virtualized-list-slot`, `lower-grid-virtualized`).
- A handler names an action, with or without arguments: `press=save` or `press=remove(item.id)`.
- `part="title"` names a part from the component's `parts` section.
- An attribute can appear once (`syntax-duplicate-attr`).

`contract vocab <name>` prints the values an attribute takes. An unknown tag or attribute is refused with the name to use instead (`lower-unknown-tag`, `lower-unknown-attr`).

### Conditions, loops and cases

```contract
component App:
  state names: string[32] = ["Tea", "Coffee"]
  state picked: string? = none
  action pick(name: string):
    picked = some(name)
  view:
    column(gap=8):
      for name, i in names key=name:
        let position = i + 1
        button(`${position}. ${name}`, press=pick(name))
      empty:
        text("No names yet")
      match picked:
        some(name):
          text(`Picked ${name}`)
        none:
          text("Pick a name")
      if names.length > 1:
        text("More than one name")
      elif names.length == 1:
        text("One name")
```

- `if` needs a bool (`type-condition`). Contract does not treat an empty string or zero as false.
- `Card(id=selected) key=selected` gives one child a string, finite number or Boolean key. While the key stays equal, the child receives new props and keeps its state. Changing the key starts the child and its descendants afresh. Inside the parentheses, `key` is an ordinary prop.
- `for` needs `key=`, a value that no two items share, so that each row keeps its state. A loop over a collection takes no `key=`.
- `empty:` follows a `for` at the same indentation, and draws when the list has no items.
- `match` draws one case of an option, an enum, a string or the outcome of a resource or mutation. The outcome cases are `Ok(value)`, `Pending` and `Failed(e)`. Every mutation also has an `Idle` case. A resource needs `when` to admit `Idle` (`type-match-unreachable`).

### Local defaults

`with style(…):` sets inherited text and colour rows for the nodes inside it, without adding an element. It accepts only these 11 properties: `color`, `font-size`, `font-weight`, `font-family`, `font-style`, `line-height`, `letter-spacing`, `text-align`, `color-scheme`, `direction` and `accent-color` (`syntax-with-style-non-inherited`).

```contract
component App:
  view:
    column(gap=8):
      with style(color="AccentColor", font-weight=600):
        text("Accented")
        text("Also accented")
      text("Plain")
```

## Expressions and types

### Operators

From the loosest binding to the tightest:

| Level | Operators | Notes |
| --- | --- | --- |
| 1 | `cond ? a : b` | Groups from the right. |
| 2 | `a ?? b` | `b` when the option `a` is `none`. |
| 3 | `\|\|` | |
| 4 | `&&` | |
| 5 | `==`, `!=`, `x is Ok` | `is` tests a resource or a mutation: `Ok`, `Failed`, `Pending` or `Idle`. |
| 6 | `<`, `<=`, `>`, `>=` | |
| 7 | `+`, `-` | `+` also joins two strings. |
| 8 | `*`, `/`, `%` | |
| 9 | `-x`, `!x` | |
| 10 | `x.field`, `x?.field`, `x.method(…)`, `x with { … }` | |

Operators on one level group from the left, except the ternary. `??` binds more loosely than `+`, so `count ?? 0 + 1` is `count ?? (0 + 1)`.

```text
expr       = binary [ "?" expr ":" expr ] ;
binary     = unary { operator unary } ;
unary      = { "-" | "!" } postfix ;
postfix    = primary { "." NAME [ "(" [ args ] ")" ] | "?." NAME
           | "with" "{" update { "," update } [ "," ] "}" } ;
update     = NAME ":" expr ;
primary    = NUMBER | LENGTH | STRING | template | "true" | "false" | "none"
           | "some" "(" expr ")" | list | "(" expr ")" | match-expr
           | "parseId" "<" NAME [ "," ( "string" | "number" ) ] ">" "(" expr ")"
           | NAME [ "(" [ args ] ")" ] | "?" ;
list       = "[" [ expr { "," expr } [ "," ] ] "]" ;
args       = arg { "," arg } [ "," ] ;
arg        = expr | NAME "=" expr | arrow ;
arrow      = ( NAME | "(" [ NAME { "," NAME } ] ")" ) "=>" expr ;
match-expr = "match" expr "{" "case" pattern "=>" expr { [ "," ] "case" pattern "=>" expr } [ "," ] "}" ;
match-block = "match" expr block( [ "case" ] pattern ( ":" | "=>" ) expr NL ) ;
pattern    = "some" "(" NAME ")" | "none"
           | [ NAME "." ] NAME [ "(" binding { "," binding } ")" ]
           | STRING { "|" STRING } | "_" ;
binding    = NAME | "_" ;
```

- An arrow function is only an argument, as in `xs.map(x => x * 2)`. It cannot be stored.
- Use `Array.from(text).length <= 500` for a 500-scalar limit. It counts Unicode scalars in the original spelling. For example, `𠮷` counts as one scalar and two UTF-16 code units. `text.length` counts code units. Only the single-string form followed by `.length` is supported.
- Use `firstGraphemes(text, n)` for the first `n` characters as people see them. An accent, a flag and a joined emoji stay whole, where `text.slice(0, 1)` takes one UTF-16 code unit. The text keeps its own spelling. A count of 0 or less gives `""`, and a computed fraction truncates.
- A named argument uses `=`: `Book(title="Dune", rating=4)`. A `:` there is refused (`syntax-named-argument`).
- `?` alone is a typed hole. The compiler reports the type it expects there and the names that fit (`type-hole`).

### match

A `match` must cover every case. Write cases in any order, with `_` last to cover the rest. A string enum or a plain `string` matches quoted strings, which `|` can join. A plain string needs a final `_` (`type-match-nonexhaustive`). Compare numbers with `==`.

An option has two cases, `some(x)` and `none`. You can replace the second case with `_`. For example, `match note { case none => "Empty", case _ => "Saved" }` tests for a value without naming it. Cover both cases (`contract-match-arms`) unless this is a view, where omitting `none` draws nothing for a missing value.

A `match` expression in braces also reads a resource or a mutation. Its cases are `Ok(v)`, `Pending` and `Failed(e)`, plus `Idle` for a mutation or a resource with `when`.

```contract
enum Size = Small | Medium | Large

fn points(size: Size) -> number:
  match size:
    Small: 12
    Medium: 16
    Large: 24

fn describe(note: string?, sort: enum<"new", "old", "top">) -> string:
  let order = match sort { case "new" | "top" => "first", case "old" => "last" }
  match note { case some(text) => `${text} (${order})`, case none => order }

component App:
  state size = Size.Medium
  state note: string? = none
  action grow:
    size = Size.Large
    note = some("Bigger")
  view:
    column(gap=8):
      text(describe(note, "new"), font-size=`${points(size)}px`)
      button("Grow", press=grow)
```

Use the form in braces anywhere an expression goes. An indented `match` expression works as the result of a `fn` body (including an indented `fn … =` body) or one of its `if` branches.

### Options

`T?` is a value that can be missing. Contract does not convert between `T` and `T?`:

- Write `some(3)` to store a value in an option (`type-assign`).
- Read it with `match`, `x ?? fallback` or `x?.field`. A chain such as `x?.a?.b` gives one option. It gives `none` if `x`, `a` or `b` is `none`.
- `?.` reads fields only. Use `match` to call a method or read the length of a string or list. For example, `match x { case some(v) => some(v.length), case none => none }` gives the length when `x` is present.
- `x.isSome()` and `x.isNone()` test it.
- `xs.at(i)`, `xs.find(…)` and other lookups return an option. `xs[i]` is refused (`syntax-refused-idiom`).

An option cannot hold another option directly (`syntax-nested-optional`, `type-option-option`). Put the inner one in a record.

### Records and lists

`book with { rating: 5 }` copies a record and changes the fields you name. The braces need at least one field (`syntax-record-empty-update`), and each uses `:` (`syntax-record-field-colon`).

On a file input, `accept=".zip"` or `accept="application/zip"` filters that picker without registering the app to open ZIP files. Separate extensions, MIME types and the wildcards `image/*`, `audio/*` and `video/*` with commas. Omit `accept`, leave it empty or write `*/*` for any file. iOS skips types it cannot resolve and lists them once in the development log. If none resolve, the picker offers every file. Check the contents before importing.

A file input passes a list of `Picked` records to its `change` action. To add a file your app already holds to the same list, supply all seven fields. For example, `Picked(path="app:/tmp/a.jpg", name="a.jpg", type="image/jpeg", size=42000, width=some(640), height=some(480), duration=none)` describes a photo.

Give the size in bytes, dimensions in pixels and duration in seconds. Use `none` for unknown dimensions or duration. Building or updating a `Picked` record does not read the file or grant access to it.

List methods leave the original list unchanged. Use `xs.concat([x])`, `xs.append(x)`, `xs.prepend(x)` or `xs.toggle(x)` instead of a spread. `xs.prepend(x, 20)` and `xs.toggle(x, 20)` also keep at most the first 20 items.

### Types

```text
type-expr   = type-atom { "[" [ NUMBER ] "]" } [ "?" ]
            | "action" [ "(" [ action-param { "," action-param } [ "," ] ] ")" ] ;
action-param = [ NAME ":" ] type-expr ;
type-atom   = "number" | "string" | "bool" | NAME
            | "option" "<" type-expr ">"
            | "enum" "<" STRING { "," STRING } ">"
            | "Id" "<" NAME [ "," ( "string" | "number" ) ] ">" ;
```

| Type | Values |
| --- | --- |
| `number` | A double-precision number. There is no integer type. |
| `string`, `bool` | Text, and `true` or `false`. |
| `T[]`, `T[20]` | A list, and a list of at most 20 items. The limit is 1 to 4,294,967,295 (`syntax-list-maximum`). `number[2][3]` holds up to three lists of at most two numbers each. |
| `T?` | A `T` or `none`. `option<T>` is the same type, and `option<T>[]` is a list of options. |
| `enum<"a", "b">` | One of these strings. |
| `Id<Book>`, `Id<Book, number>` | An ID for one `Book`. The default is `string`. Use `parseId<Book>("b1")` for text, `parseId<Book, number>(4)` for a number, and `formatId(id)` to turn an ID into a string. |
| `action`, `action()`, `action(string)` | The type of a prop that takes an action (parameters can carry optional names, such as `action(id: string)`). Cannot take `[]` or `?`. |
| `Book`, `Size` | A declared `type` or `enum`. |

`list<T>` is the Exact 2 spelling (`syntax-list-type`).

Both sides of an operator need compatible types (`type-operand`), and the branches of a ternary or `match` do too (`type-branches`).

`where` narrows a type. A `number where -10..10` is a number from -10 to 10, and a `string where !isEmpty` or `T[] where !isEmpty` has at least one character or item. The compiler must be able to prove the condition (`type-refinement-unproved`). For example, `max(0, min(10, n))` keeps `n` in range.

### Forms from JavaScript and Exact 2

| Not Contract | Write |
| --- | --- |
| `a === b`, `a !== b` | `a == b`, `a != b` |
| `and`, `or`, `not` | `&&`, `\|\|`, `!` |
| `n++` | `n = n + 1` |
| `xs[0]` | `xs.at(0)` |
| `[...xs, x]` | `xs.concat([x])` |
| `map(xs, f)` | `xs.map(f)` |
| `null`, `undefined` | `none` |
| `match x { else => … }` | `match x { case _ => … }` |

## Semantic restrictions

A program can follow the grammar and still be refused. These rules cover names, state, components and limits. They apply on every host, except where a section names one.

### Names

- The props, `inject` bindings, states, derived values, resources, mutations and actions of a component share one set of names (`type-duplicate-name`).
- A `let` cannot reuse a name that is already in scope (`type-let-shadow`). A `fn`, `type` or `action` cannot share the name of a built-in method (such as `trim`, `map` or `length`) that the same file calls with dot syntax (`syntax-method-shadowed`).
- Actions cannot call each other in a loop (`syntax-call-cycle`), derived values cannot depend on each other in one (`type-derive-cycle`), and a component cannot use itself (`syntax-inline-depth`).
- A state whose type cannot be inferred, such as `state items = []` that nothing writes, needs a type (`type-cannot-infer`).

### State and actions

- Every read in an action sees the state from before the action. To use a new value, keep it in a `let`. Reading the state after writing it is refused (`analyze-read-after-assign`).
- In one block without branches, successive `draft = draft with { … }` updates can change different fields of the same record. To change one field twice, compute its final value and write it once.
- An action's writes take effect together when it ends.
- One path through an action sends a mutation at most once (`analyze-send-twice`), unless the mutation is `queue` or `parallel`.
- One path through an action makes at most 8 collection writes (`lower-collection-write-limit`).

### Where members can go

| Member | Place |
| --- | --- |
| `persist`, `tool`, `sequence`, list `resource … for …` | The root component (`type-persist-child`, `tool-root`, `type-child-resource`, `syntax-child-request-place`). Host-owned resources other than device facts (`exactViewport`, `exactPage`) are also root-only or on a route screen rendered only through `outlet`. |
| `routes`, `app`, `collection` | Once in an app (`type-collection-count` for a second collection). |
| A child's `resource` | At a fixed use, under `if` and view `match` arms, in a route screen or in a keyed row as described below. An option `match` arm, a tab panel or a use with its own `key=` cannot own it (`syntax-child-request-place`). On a route screen, its arguments and `when` can read the screen’s own state, so each visit asks with its own draft. There it cannot use `pages`, `keep` or `for` (`syntax-resource-pages-for`, `type-route-resource-keep`). |
| A child's `mutation` | At a fixed use, under `if` or any view `match` arm, in a keyed `for` row, on a component with `key=` or on a route screen. A tab panel cannot own it (`syntax-child-request-place`). |
| A child's `task` | At a fixed use or under `if` and view `match` arms. In a keyed `for` row, a child that keeps its own state in a component frame can own `after`, `every`, `every(frame)` or `change`, without scheduling options. A virtualized list accepts the call directly. On hosts that accept `listStyle="none"` (all except Windows), a non-virtualized list with that style can wrap the call in a `column`, `row` or `view`. Keep tasks outside option `match` arms, tab panels and route screens. |
| `chrome` | A component that a route draws (`lower-chrome-non-route`). |

Closing an editor leaves accepted saves running, including saves waiting in a `queue`. A successful save still triggers its declared `refreshes`. Name resources declared in the same component as the mutation. The closed editor receives no answer and runs neither `then` nor `on failed(e)`. Reopening it starts with no pending save, answer or failure. To refresh a root resource, show a toast or navigate after the editor closes, declare the mutation in the root and pass the save action to the editor.

If a child cannot own a request or task, declare it in the root and pass the value or action as a prop.

#### A read per keyed row

Keep a screen's read in the component that shows the answer. Give each live screen a unique key. Swapping two screens keeps both requests. Removing a key cancels its request and discards its answer. Opening that key again starts a fresh read.

```contract
source load(id: number) -> string:
  url "https://example.invalid/item/{id}"

component App:
  state ids = [1, 2]
  view:
    column:
      for id in ids key=id:
        Item(id=id)

component Item(id: number):
  resource name = load(id) as shape string
  view:
    text name
```

The child must stay mounted for the whole row. Use one `for` outside other branches and loops, without virtualization. The key, request arguments and `when` condition can use the item and values available at the root. Keep the index, row state and other row answers out of them.

A row read starts with the shape's empty value. Pass all inputs in the source call. Each input identifies the answer, so a row read cannot use `with`. Keep `pages`, `keep` and custom placeholders outside the row.

Read the value directly. To show when a read is idle, test its `when` condition in the view. For shared status, outcome matching or refresh, declare a list resource in the root. Device facts such as `exactViewport()` are shared across rows. Declare them without `when` and put the condition in the view.

### Accessible controls

- Use `press` on a control or give the element a widget role, as in `text "Apple" role="option" press=choose`. A computed role can come from state or data. Each literal arm must name a widget, including `row`, or clear the role with `""` or `"none"`. At least one arm must be able to name a widget (`lower-press-not-control`).
- A [hidden mark](accessibility.md#focus) with a literal `aria-hidden=true` can also take `press` if the same action is available another way.
- Give each control an accessible name with `aria-labelledby` or `aria-label` (`lower-control-unnamed`). A `label` can name a field. Buttons, links, options and some widget roles also take their name from their text or an image’s `alt`. A control showing only an unnamed image or SVG needs a name of its own (`lower-control-image-unnamed`).

### Restrictions on the web

The web compiler selects a script for the page’s actions and [state-bound attributes](controls.md#state-bound-attributes-on-the-web). If it cannot translate an expression or action, `exact check web` points to it with `web.static-required`.

- One run of an action cannot both send and assign the same mutation, and an action it calls is part of that run. An `if` can send in one branch and assign in the other.
- Expressions that run in the browser cannot call `formatDecimal`, `elementFromPoint`, `elementsFromPoint` or `sharedFiles`. In an action, use `frame`, `measure` or `rangeFrame` to [measure elements](geometry.md#the-functions).

### Compile limits

| Limit | Value | Refusal |
| --- | --- | --- |
| Nested parentheses, calls and lists in an expression | 64 | `syntax-expression-depth` |
| Depth of an expression, counting each operator | 100 | `syntax-expression-depth` |
| Nested `if` and `match` statements | 64 | `syntax-statement-depth` |
| Nested component uses | 32 | `syntax-inline-depth` |
| Nested view nodes | 256 | `syntax-view-depth` |
| Nested types, such as a list of records of lists | 64 (128 written syntax) | `type-too-deep`, `syntax-type-depth` |
| Styles in one `class=` choice | 16 | `type-class-limit` |
| Errors in one report | 20 | The compiler still reports typed holes and reads after writes past this limit. |

### Evaluation limits

These limits apply each time the app evaluates an action, a derived value or a part of the view:

| Limit | Value |
| --- | --- |
| List steps: the items that `map`, `filter`, `find` and other list methods visit | 65,536 |
| Derived values that read other derived values, nested | 64 |
| Reads of derived values | 65,536 |
| Nesting of a value, such as lists in records in lists | 64 |
| Values in one list, record or option, counting nested ones | 16,777,216 |
| Length of one string, or total string bytes inside one list, record or option | 64 MiB |

An evaluation that passes a limit stops, and its result is discarded. The compiler warns when it cannot prove that the list steps stay within the limit (`lower-termination-bound`). Give the list a maximum, as in `state items: Item[256] = []`, or cut it with `slice` first. [Evaluation limits](contract.md#evaluation-limits) in the guide has an example.

## Built-in tags

The compiler has 105 tags, including the headings `h1` to `h6`. Other tags with a hyphen, such as `map-view`, come from [native modules](../../@main/modules/AUTHORING.md). `contract vocab <tag>` prints what a tag sets.

### Layout and structure

| Tags | Meaning | Hosts |
| --- | --- | --- |
| `view`, `box` | A plain box. | All five |
| `column`, `row` | A flex container that stacks its children down or across. | All five |
| `main`, `header`, `footer`, `nav`, `section`, `article`, `aside` | A box with the meaning of the HTML element. | All five |
| `blockquote` | A quotation. | Web, Android, Linux |
| `hr` | A thin line between groups. | All five |
| `scroll` | A box that scrolls. | All five |
| `ul`, `ol`, `li` | A list and its items. | All five |
| `list` | A list of rows. `virtualized=true` creates only rows near the visible area. Use `listStyle="inset-grouped"` for groups of sections. To virtualize a grouped list, repeat a single `section` in a keyed `for`. The list builds whole sections near the visible area. | All five. A browser has no list cell, so the web draws the rows as written. |
| `table`, `caption`, `thead`, `tbody`, `tfoot`, `tr`, `th`, `td` | A table. `colspan` and `rowspan` go on a cell, and `scope` on a `th`. A `rowspan` of 0 covers the rest of the row group. | All five. Linux refuses `colspan` and `rowspan`. |
| `dl`, `dt`, `dd` | A list of terms and descriptions. | All five. Only the web accepts a `dd` directly inside a `for`. |
| `dialog` | A modal dialog. | All five |
| `head` | A page's `title`, `description`, `image`, `canonical`, `robots`, `status` and `edited`. | All five. The web refuses `edited`; Linux accepts only `title`, `description` and `status`. |

### Text

| Tags | Meaning | Hosts |
| --- | --- | --- |
| `text` | Text. `role="heading"` with `aria-level` makes a heading. | All five |
| `h1` to `h6` | A heading of that level. | All five |
| `p` | A paragraph. | Web, Android, Linux |
| `strong`, `em` | Bold and italic text, alone or inside a `text`. | All five |
| `time` | A date or time, with `datetime` and `format`. | All five |

#### Vertical text on the web

Use `writing-mode="vertical-rl"` on a `text` block to read down each column, starting at the right. Japanese characters stand upright, punctuation takes its vertical form and Latin words and half-width digits run sideways. Inline text follows the block. The controls around it stay horizontal.

```contract
component App:
  view:
    column:
      text "「今日は、ABCを読む。」" lang="ja" height=130 writing-mode="vertical-rl"
      text "「今日は、ABCを読む。」" lang="ja" height=130 writing-mode="vertical-rl" align-self="flex-start"
      text "Font size"
```

Each column of text is 130 px tall. The first block stretches to the width of its parent. With `align-self="flex-start"`, the second takes only the width of its columns. Without `height`, the available height can limit the line length. Use `max-height` to set a limit even when the parent grows with its contents.

Switch with `writing-mode=(vertical ? "vertical-rl" : "horizontal-tb")`. The default is `horizontal-tb`. Omit the attribute on native hosts and in terminal entries.

On the vertical `text` itself, use physical sides such as `padding-top` and `margin-right`. Exact refuses `padding-inline`, `margin-inline`, their `-start` and `-end` sides, `padding-block` and `margin-block` there. Keep Markdown and inline images outside the preview. Leave `text-overflow`, `line-clamp` and `text-box-trim` at their defaults. Set `hyphens="auto"` and `text-wrap="balance"` only on a surrounding box if you want the preview to inherit them. Put `columns`, `column-count` or `column-width` on a surrounding box so each vertical line can use the full height.

### Controls

| Tags | Meaning | Hosts |
| --- | --- | --- |
| `button`, `link` | A button, and a link with `href`. | All five |
| `label` | A title and one `input`, `textarea` or `select`. Put the title in a `text` inside the label. | All five. On Android, wrap only a text field, `textarea`, checkbox or switch. |
| `fieldset`, `legend` | A group of controls and its caption. Put `legend` directly inside `fieldset`. The group’s `disabled` setting applies to every control except those inside its first legend. | All five |
| `input`, `textarea` | A field. `type` chooses its kind. | All five. [Controls on each host](controls.md) lists the types. |
| `select`, `option` | A choice from a list. | All five |
| `progress` | A progress bar with `value`, or a spinner without it. | All five. `start` with `end` runs on iOS, macOS and Android. |

### Media and embedded content

| Tags | Meaning | Hosts |
| --- | --- | --- |
| `image` | A picture or a `symbol:` icon. | All five |
| `video` | A video. | Web, iOS, macOS, Android |
| `audio` | A sound with playback events. | Web and standalone iOS and Android apps. Omit `controls` on iOS and Android. Android has no playback events. For background audio, set `audio_session` to `"playback"` and, on iOS, include `"audio"` in `host.ios.backgroundModes`. On iOS and the web `"playback-mix"` also works. |
| `canvas` | A surface that a module or a game draws. | macOS, Android. Web, iOS and Linux need a drawing module or a game. |
| `iframe` | Another page. Set `sandbox`. | Web. Android takes an HTTPS address or a `data:text/html` URL. macOS takes a local HTML file or a `data:text/html` URL. |
| `remote-surface`, `widget-surface` | A place for content from a server or a widget. | Web, iOS, macOS, Android |

### SVG

| Tags | Hosts |
| --- | --- |
| `svg`, `g`, `path`, `line`, `rect`, `circle`, `ellipse`, `polyline`, `polygon` | All five |
| `linearGradient`, `radialGradient`, `stop` | Web, iOS. On iOS, omit `fx`, `fy` and `fr`, use only `"pad"` for `spreadMethod`, and write stops as literals. |
| `mask` | Web, iOS. On iOS, a mask takes only shapes with solid white fills and no strokes, and the masked drawing cannot have a stroke. |
| `clipPath` | Web, iOS. The web refuses a `clip-path="url(#id)"` reference to it, and iOS refuses a `clipPath` without one. For both hosts, use a `mask` of solid white shapes. |
| `defs` | Web, iOS. On iOS, it holds only `clipPath`, `mask` and gradient definitions that the same `svg` uses. |
| `text` in an `svg`, `tspan`, `use`, `symbol`, `pattern`, `marker`, `foreignObject` | Web |
| `filter`, `feBlend`, `feColorMatrix`, `feComponentTransfer`, `feComposite`, `feConvolveMatrix`, `feDiffuseLighting`, `feDisplacementMap`, `feDistantLight`, `feDropShadow`, `feFlood`, `feFuncA`, `feFuncB`, `feFuncG`, `feFuncR`, `feGaussianBlur`, `feMerge`, `feMergeNode`, `feMorphology`, `feOffset`, `fePointLight`, `feSpecularLighting`, `feSpotLight`, `feTile`, `feTurbulence` | Web |

To fill or stroke a shape with a gradient on the web and iOS, define the gradient in the same `svg` and name its `id`:

```contract
component App:
  view:
    svg width=48 height=48 viewBox="0 0 48 48":
      defs:
        linearGradient id="mark" x1="0" y1="0" x2="0" y2="1":
          stop offset="0" stop-color="#0088FF"
          stop offset="1" stop-color="#6600FF"
      rect x=4 y=4 width=40 height=40 fill="url(#mark)"
```

On iOS, also follow these rules:

- Write the gradient's attributes and the painted shape's geometry as literals. For a gradient stroke, write `stroke-width` and `stroke-opacity` as literals too.
- Write `url(#id)` alone, without a fallback colour after it.
- In place of `spreadMethod="repeat"` or `"reflect"`, repeat the stops.

On macOS, Android, Linux and Windows, use an `image` with a PNG of the finished drawing.

### HTML names with another spelling

`div`, `a` (with content, attributes or children) and `img` compile as `view`, `link` and `image`. These names are refused, and the message gives the one to use:

| Name | Write |
| --- | --- |
| `span`, `b`, `i`, `small`, `code`, `pre`, `paragraph`, `subtitle` | `text`, styled with attributes |
| `heading` | `h1` to `h6` |
| `br` | A new `text`, or `\n` with `white-space="pre-line"` |
| `form` | Nothing. Enter in a field is its `submit`, and a `button` has `press`. |
| `details`, `summary` | A `button` that changes a state, and an `if` |
| `hstack`, `vstack`, `stack`, `flex` | `row` or `column` |
| `container`, `card` | `view` (or `column`, `row`), styled with a `style` |
| `divider` | `hr` |
| `grid` | `view display="grid"` |
| `spacer` | `view flex=1` |
| `picture`, `icon` | `image` |
| `title`, `meta` | `head` |

The compiler also refuses unsupported SVG tags (`textPath`, `feImage`, `hatch`, `hatchpath`, `mesh`, `meshgradient`, `solidcolor`, `animate`, `animateTransform`, `animateMotion` and `set`) with targeted messages.

### Attributes

An attribute is a CSS property (`padding`, `font-size`), an HTML or ARIA attribute (`href`, `aria-label`), an [event](#events), or one of Exact's own. Exact's own names start with `-exact-`, use camel case (such as `testId`), or use hyphenated names (such as `estimated-item-height` and `reach-margin`).

- A length without a unit is in pixels: `padding=12`.
- `position` takes `"static"`, `"relative"`, `"absolute"`, `"sticky"` or, on the web, [`"fixed"`](styles.md#pin-a-header-or-button-on-the-web).
- `data-` attributes need an entry in the `data` list of [app.json](../../@main/contract/reference/APP-JSON.md).
- A few attributes belong to one platform and carry its name, such as `apple.allowsMagnification` on an `iframe`.

[Web elements and styles](../../@main/web/ELEMENTS-AND-STYLES.md) lists the CSS that the web host accepts, and [Style and lay out an app](styles.md) shows it on each host.

The size rows accept lengths, percentages and the [intrinsic sizing keywords](styles.md#size-a-box-to-its-content) on every host.

| Rows | Keywords |
| --- | --- |
| `width`, `height`, `min-width`, `min-height` | `auto`, `min-content`, `max-content`, `fit-content` |
| `max-width`, `max-height` | `none`, `min-content`, `max-content`, `fit-content` |

### Style parts and states

A part styles a piece that the host draws inside an element. A state styles an element while it is hovered, pressed, focused, disabled or checked. Write either as an indented block, in a `style` or under an element, before the children.

```contract
style Field:
  padding=8
  ::placeholder:
    color="#808080"

component App:
  state name = ""
  state level = 4
  state on = false
  action edit(text: string):
    name = text
  action slide(value: number):
    level = value
  action toggle:
    on = !on
  view:
    column(gap=8):
      input(class=Field, value=name, input=edit, placeholder="Name", aria-label="Name")
      input(type="range", min=0, max=10, value=level, input=slide, aria-label="Level"):
        ::slider-track:
          height=6
      button(role="checkbox", aria-checked=on, press=toggle, appearance="none", background-color="Canvas"):
        :checked:
          background-color="AccentColor"
        text("Remember me")
```

Android refuses the range in this example, and Linux refuses its `::slider-track`.

| Part | Element | Rows | Hosts |
| --- | --- | --- | --- |
| `::placeholder` | `input`, `textarea` | `color` | All five, with a literal colour |
| `::selection` | A field, `text`, or a container | `color`, `background-color` | Web, iOS, macOS, Android (Android refuses `user-select="text"`, not `::selection`) |
| `::backdrop` | `dialog` | `background-color`, `backdrop-filter` | Web |
| `::slider-track` | A range `input` | `height`, `background-color` | Web, iOS, macOS |
| `::slider-fill` | A range `input` | `background-color` | Web, iOS, macOS |
| `::slider-thumb` | A range `input` | `width`, `background-color`, `box-shadow`, `transition` | Web, iOS, macOS |
| `::color-swatch` | A colour `input` | `border-width`, `border-radius` | Web, iOS, Android |

Slider part colours must be 6- or 8-digit hex literals (`#RRGGBB` or `#RRGGBBAA`), and `transition` on `::slider-thumb` accepts a single easing transition on `box-shadow`. `:hover::slider-thumb` and `:active::slider-thumb` set the shadow of the thumb in those states.

| State | Hosts |
| --- | --- |
| `:hover`, `:focus-visible` | Web. The other hosts accept the block and show the resting style. |
| `:active` | Web, iOS, Android. macOS accepts the block and shows the resting style. iOS, Android and macOS take `background-color`, `opacity` and `scale` only (`color` and `cursor` are web-only). |
| `:disabled`, `:checked` | All five |

A native control draws its own states, so most state blocks need an element that you style yourself, such as a `button` with `appearance="none"` (`lower-state-target`). Native buttons and list rows still accept `:active`, and native controls accept `:focus-visible` with `outline*` rows. `:hover` and `:focus-visible` require literal rows (`lower-state-literal`), while `:active`, `:disabled` and `:checked` accept expressions on an element (inside a plain `style`, all rows are literals).

An element accepts `@media` with `min-width` or `max-width`. Put `prefers-reduced-motion: reduce` in a `style`.

### Popover position-area

`position-area` says which side of its button a [popover](interactions.md#popovers) opens on. The web follows the full value. On iOS and macOS, the first word gives an anchored panel its preferred physical side, even in a right-to-left layout. For example, `top right` prefers above. The system centers the panel on the button, so `span-…` has no effect. Omit the property or use `center` or `none` for the system default. Android centers the panel on the screen. Linux accepts only `right span-bottom`, on a menu.

| Side | Values |
| --- | --- |
| Above | `top`, `top span-left`, `top span-right`, `top span-all` |
| Below | `bottom`, `bottom span-left`, `bottom span-right`, `bottom span-all` |
| Left | `left`, `left span-top`, `left span-bottom`, `left span-all` |
| Right | `right`, `right span-top`, `right span-bottom`, `right span-all` |
| Corners | `top left`, `top right`, `bottom left`, `bottom right` |
| Over the button | `center` |
| Not set | `none` |

On the web, `span-right` starts the popover at the button's left edge and extends it to the right. The other `span-` values follow the same pattern.

## Events

An event attribute names the action to call. The action takes the arguments you write, then the event's values. If the action takes an event record, it comes last.

```contract
component App:
  state log = ""
  action typed(field: string, value: string, event: InputEvent):
    log = `${field}: ${value} (${event.inputType})`
  action pressed(key: string, event: KeyboardEvent):
    if event.metaKey && key == "s":
      preventDefault()
      log = "Saved"
  view:
    column(gap=8):
      input(value=log, input=typed("name"), keydown=pressed, aria-label="Name")
```

Here `"name"` is the written argument, `value` the event's value and `event` its record. An action with the wrong parameters is refused, and the message shows the ones to declare (`analyze-handler-arity`).

The tables give the values in order. **Hosts** lists the hosts whose `exact check` accepts the event. See [Interactions across hosts](interactions.md) for which events each host sends.

### Controls

| Event | On | Values | Record | Hosts |
| --- | --- | --- | --- | --- |
| `press` | A control or a hidden mark | | `MouseEvent` | Web, iOS, Android, macOS, Linux and Windows supply the [local point and click count](motion.md#locate-a-press). On iOS and Android, use an ordinary button. Native actions such as alert buttons have neither. |
| `input`, `change` | A text field, `textarea` or `select` | `value: string` | `InputEvent` | All five |
| `input`, `change` | A range `input` | `value: number` | `InputEvent` | Web, iOS, macOS, Linux |
| `change`, `input` | A checkbox or switch | `checked: bool` | `InputEvent` | All five for a switch (`input type="checkbox" switch`). iOS refuses a plain checkbox. |
| `change`, `input` | A radio `input` | `value: string` | `InputEvent` | None. Every host refuses the control. |
| `change`, `input` | A file `input` | `files: Picked[]` | `InputEvent` | iOS, Linux. The web needs [a module that picks files](../../@main/web/DATA.md) and refuses the `InputEvent` record. |
| `cancel` | A file `input` | | | The same as `change` on a file `input` |
| `submit` | A single-line `input` (not `textarea`) | | | All five |
| `beforeinput` | A text field | | `InputEvent` | None yet |
| `compositionend` | A plain text `input` or `textarea` | `value: string` (the whole field) | `CompositionEvent` | Web, iOS, macOS, Android |
| `select` | A text field | | `InputEvent` | Web |
| `select` | A Markdown editor | `selection: MarkdownSelection` | | Web |
| `selectionchange` | A text field | | `InputEvent` | Web, iOS, macOS |
| `selectionchange` | A `text` | | `Selection` | Web, macOS |
| `selectionchange` | A [preview column with `data-markdown-source`](../../@main/web/DATA.md#quote-across-a-markdown-preview) | | `Selection` | Web |
| `atompress` | Text or a field with `atoms` | | `AtomEvent` | None yet |

`select` on a text field always passes its record, so its action must take it.

### Focus

| Event | On | Values | Record | Hosts |
| --- | --- | --- | --- | --- |
| `focus`, `blur` | The control itself | | `FocusEvent` | All five |
| `focusin`, `focusout` | The control or an ancestor | | `FocusEvent` | All five. On iOS, Android and Linux, listen for focus on text fields. |

On the web, use `within` to close a popup only when focus leaves it. Tabbing from Edit to Delete keeps this popup open. Tabbing to Outside closes it.

```contract
component App
  state open = true
  action left(e: FocusEvent)
    if !e.within
      open = false
  view
    column
      if open
        column focusout=left
          button "Edit"
          button "Delete"
      button "Outside"
```

On `focusout` and `blur`, the other element is where focus goes. On `focusin` and `focus`, it is where focus came from. Each listener gets `within = true` if that element is the listener itself or one of its descendants. This follows the document tree even for popovers and dialogs. No IDs are needed. If there is no other element, `within` is false.

`target` is the focused control's ID, or `""` if it has none. On the web, `relatedTarget` is the other element's ID, or `none` if the element or its ID is missing. If you save a focus event in state, `within` keeps the answer from when the listener ran. Comparing two focus events with `==` or `!=` compares all three fields.

On macOS, `blur` and `focusout` supply the next control’s ID in `relatedTarget` when that control is still mounted and has an ID. Other native focus events supply `none`. Native hosts refuse reads of `within` at check time, including comparisons of whole events. You can compare the ID fields or check whether a saved event is `none`.

### Keys

| Event | On | Values | Record | Hosts |
| --- | --- | --- | --- | --- |
| `keydown` | A field, a `main` or a focusable element | `key: string` | `KeyboardEvent` | All five |
| `keyup` | The same | `key: string` | `KeyboardEvent` | All five |
| `keycapture` | The same | `key: string` | `KeyboardEvent` | All five |

Android accepts these events and does not send them. Linux sends only `keydown`, and only [in an app with a `canvas` drawer](interactions.md#keyboard).

`keydown` goes from the focused element out to the root. `keycapture` goes the other way, before it. Linux accepts these events on fields and on `main`, not on a `view` with `tabindex`.

### Pointer

| Event | On | Values | Record | Hosts |
| --- | --- | --- | --- | --- |
| `pointerdown`, `pointerup`, `pointermove` | Any element | | `PointerEvent` | Web, macOS |
| `hover` | Any element | `hovered: bool` | | All five |
| `contextmenu` | Any element | | `PointerEvent` | All five. Only the web, iOS and macOS send the record. |
| `dblclick` | Any element | | `TapEvent` | All five. The web and iOS need a matching `gesture`. macOS refuses the record. |
| `longpress` | Any element | | | All five. The web and iOS need a matching `gesture`. |
| `swipeleft`, `swiperight` | Any element | | | All five. The web and iOS need a matching `gesture`. |
| `wheel` | Any element | | `WheelEvent` | Web, macOS |
| `pan` | Any element | `dx: number`, `dy: number` | | Web, iOS, macOS, Android. Android refuses it beside `gesture`, `reorderFor`, `heightDragFor` or `transformDragFor`. |
| `pancancel` | An element with `pan` | | | Web, iOS, macOS, Android |
| `panrelease` | Any element | `vx: number`, `vy: number` | | All five. iOS needs `pan` too. |

On the web, iOS and macOS, `characterRange` says which character of a `text` the pointer is on:

```contract
component App:
  state start = -1
  action inspect(e: PointerEvent):
    start = e.characterRange?.start ?? -1
  view:
    column:
      text "🍵生の声を生かす" contextmenu=inspect
      text `${start}`
```

`start` and `end` are the offsets that `selectionchange` gives: UTF-16 units of the string, with `end` after the character. The first 生 is 2 to 3 and the second is 6 to 7. Both halves of a glyph give the same range, and 👨‍👩‍👧 is one character. The field is `none` when the pointer is not on a character, when the menu came from the keyboard, and when the element with the handler is not a `text`. iOS and macOS measure it for `contextmenu`, and the other pointer events have `none` there. The other hosts refuse it.

For the web and iOS, add `gesture="tap(taps=2)"`, `gesture="long-press(…)"`, `gesture="swipe(left)"` or `gesture="swipe(right)"`. To read where the tap ended, take a `TapEvent` in the `dblclick` action. Linux accepts the tap as part of a [photo transform gesture](motion.md#gestures).

These events end a drag that resizes or moves an element:

| Event | Values | Hosts |
| --- | --- | --- |
| `heightrelease` | `height: number`, `velocity: number` | All five, with `heightDragFor` |
| `detentrelease` | `target: number`, `velocity: number` | All five. The web and iOS need a matching `gesture` (`detents(translate, …)`). Linux needs `gesture="detents(translate, …, scroll=handoff)"` on a container. |
| `transformgeometry` | `bw: number`, `bh: number`, `pw: number`, `ph: number` (the size of the box and its parent) | All five. Use it with `transformrelease`. The web and iOS need `transformDragFor`. On the web, omit `gesture` on the handle. |
| `transformrelease` | `x`, `y`, `scale`, `vx`, `vy`, `vscale`, all `number` | All five with `transformDragFor`. For release alone, the web, iOS and Android also accept `gesture="photo-transform(...)"`. |

`heightDragFor` needs a target whose `height` is a number in state on the web, and a `border-box` container with a numeric `height` on Linux.

### Scrolling and layout

| Event | On | Values | Record | Hosts |
| --- | --- | --- | --- | --- |
| `scroll` | `scroll`, `list` | `scrollLeft: number`, `scrollTop: number` | `ScrollEvent` | All five |
| `scrollend` | `scroll`, `list` | | | All five |
| `scrolldragstart` | `scroll`, `list` | | | iOS |
| `scrolldragend` | `scroll`, `list` | | `ScrollDragEvent` | None yet |
| `reachstart`, `reachend` | A virtualized `list` with one `for` | | | All five |
| `refresh` | `scroll`, `list` | | | Web, iOS, macOS, Linux |
| `resize` | Any element | `width: number`, `height: number` | `DOMRectReadOnly` | Web, macOS. The web refuses the record. |
| `intersect` | Any element | | `IntersectionObserverEntry` | macOS, standalone iOS. On the web, use a virtualized `list` row or a marker with `intersect-margin`. |
| `keyboardgeometrychange` | The root `main` | | `KeyboardGeometryEvent` | iOS, macOS, Android, Linux |

### Drag, drop and reorder

| Event | On | Values | Record | Hosts |
| --- | --- | --- | --- | --- |
| `dragstart`, `dragend` | A `link` with `draggable` and `dataTransfer` | | | iOS, macOS, Android, Linux |
| `dragenter`, `dragover`, `dragleave` | Any element | | `DragEvent` | iOS, macOS, Android. Linux needs a drag source in the same app. |
| `drop` | An element with `dropAccept` | | `DragEvent` | iOS, macOS, Android. Linux needs a drag source in the same app. The web accepts it without `dropAccept`, and its record only in an app with a module that picks files. |
| `reorderdrop` | A vertical virtualized `list` | `item: string`, `before: string?` | `ReorderEvent` | All five |
| `reorderdrop` | One keyed section in a `grouped` or `inset-grouped` list | `item: string`, `before: string?` | `ReorderEvent` | Web, iOS |
| `reorderdrop` | A [fully mounted grid of tiles](interactions.md#reorder-a-grid-of-tiles-on-the-web) | `item: string`, `before: string?` | `ReorderEvent` | Web |
| `delete` | A `list` row (swipe to delete) | | `ListActionEvent` | iOS, macOS, Android. Android refuses the record. |

On iOS and macOS, a button’s `press` or a row’s `delete` in a list keyed by strings can call `action archive(e: ListActionEvent)`. Pass no arguments at the call site. The action receives the row key in `e.keys`.

### Clipboard

| Event | On | Values | Record | Hosts |
| --- | --- | --- | --- | --- |
| `copy`, `cut` | The focused element | | `ClipboardEvent` | None yet |
| `paste` | A `textarea` or text `input` | | `ClipboardEvent` | macOS |

`paste` is sent before the text goes into the field, unless files from an earlier paste are still being copied. Copied files, or a picture with no text beside it, arrive in `files` instead, and the field stays as it was. Each entry is the path of a copy, such as `app:/tmp/picked/…/report.pdf`. A picture arrives as `image.png`. The system clears these copies, so move the ones the app keeps. A `password`, `search` or `multiple` input refuses `paste`.

To put text on the clipboard, call [`copyText`](#text-and-the-clipboard).

### Dialogs, popovers and navigation

| Event | On | Values | Record | Hosts |
| --- | --- | --- | --- | --- |
| `close`, `cancel` | `dialog` | | | All five |
| `close` | `iframe` | | | macOS with a local document, `sandbox="allow-scripts"` and a `message` handler. |
| `toggle` | An element with `popover` | | `ToggleEvent` | Web, macOS |
| `navigate` | The root with `navigationKey` | `location: string` (optional; no call-site arguments) | | All five |
| `historyswipe` | The root with `navigationKey` | | `HistorySwipeEvent` | macOS |
| `beforeunload` | Any element | | | Web |

### Media

| Event | On | Values | Hosts |
| --- | --- | --- | --- |
| `load` | `image`, `iframe` | | All five on an `image`. On an `iframe`, Android, web previews and local macOS documents. Android sends one event per successful main document. |
| `error` | `image`, `video`, `audio` | `message: string` | All five on an `image`. Web and standalone iOS on a `video` or `audio`. |
| `play`, `pause`, `ended` | `video`, `audio` | | Web, standalone iOS. |
| `loadedmetadata`, `canplay`, `playing`, `waiting`, `seeking`, `seeked`, `ratechange`, `volumechange` | `video`, `audio` | | Web |
| `timeupdate` | `video`, `audio` | `currentTime: number` | Web, standalone iOS. |
| `durationchange` | `video`, `audio` | `duration: number` | Web, standalone iOS. |
| `fullscreenchange` | The element entering or leaving full screen | `fullscreen: bool` | Web |
| `enterpictureinpicture`, `leavepictureinpicture` | `video`, `image` | | Web on a `video` with a `src` |
| `pictureinpictureerror` | `video`, `image` | `message: string` | Web on a `video` with a `src` |
| `seekbackward`, `seekforward`, `seekto`, `previoustrack`, `nexttrack`, `stop` | `video` or `audio` with `metadata` | Record: `MediaSessionActionDetails` | None yet |
| `midimessage` | Any element | Record: `MIDIMessageEvent` | None yet |

### Frames and canvases

| Event | On | Values | Record | Hosts |
| --- | --- | --- | --- | --- |
| `message` | `canvas`, `iframe` | `data: string` | | macOS and Android accept it on a bare `canvas`. Web, iOS and Linux accept it on a `canvas` with a drawing module or a game. A macOS `iframe` needs local HTML or `data:text/html` with `sandbox="allow-scripts"`. A web `iframe` needs `allow-scripts allow-same-origin` and a configured `web_previews` origin. |
| `navigate` | `iframe` | | `FrameNavigation` | Android. macOS with `sandbox=""` |
| `currententrychange`, `navigatesuccess`, `navigateerror` | `iframe` | | `FrameNavigation` | Android |
| `newwindow` | `iframe` | | `FrameNewWindow` | None yet |
| `download` | `iframe` | | `FrameDownload` | None yet |
| `capture` | `iframe` | | `FrameCapture` | None yet |
| `userpromptopened` | `iframe` | | `FrameUserPrompt` | None yet |

On Android, use `iframe id="credits" src="https://example.com/" width=300 height=200 load=loaded`. Omit `sandbox` or set `sandbox=""` to keep scripts off. Set `sandbox="allow-scripts"` to run the page’s JavaScript. The page scrolls inside its box. A failed request shows Android’s error page and leaves `loaded` uncalled. Call `reload("credits")` to try again.

On Android, an `iframe` can be the page of a browser tab. Give it an `id`, keep its `src` at the first address and move it with commands. A new `src` starts a new page with an empty history.

```contract
component App
  state address = "https://example.com/"
  state title = ""
  state back = false
  state problem = ""
  action moved(e: FrameNavigation)
    address = e.url
    title = e.title
    back = e.canGoBack
    problem = ""
  action failed(e: FrameNavigation)
    problem = e.message
  action typed(value: string)
    address = value
  action goBack
    traverseHistory("tab", -1)
  action go
    navigate("tab", address)
  view
    column
      button "Back" press=goBack disabled=(!back)
      input value=address input=typed aria-label="Address" submit=go
      text title
      text problem
      iframe id="tab" src="https://example.com/" sandbox="allow-scripts" height=400 currententrychange=moved navigateerror=failed
```

| Event | Runs |
| --- | --- |
| `currententrychange` | When the page shows another document, or its title or history changes. After a redirect, `e.url` is the final address. |
| `navigatesuccess` | When the document has loaded. |
| `navigateerror` | When a page fails to load. `e.error` is `NetworkError` for a failed request or an HTTP error status, `AbortError` after `stopLoading`, `InvalidStateError` when `traverseHistory` finds no entry, `NotSupportedError` for an address that has no host or is not HTTP, HTTPS or `about:blank`, and `crashed` when the page’s process ends. `e.message` gives the reason. |
| `navigate` | When someone presses a link that opens in the page. `e.destination` is the link and `e.url` the page that holds it. The page goes there without waiting for the action, and `exact check` refuses `preventDefault()` in the action. |

Each event has the page’s `url`, `title`, `canGoBack` and `canGoForward`. `loading` is true from when a document is shown until it has loaded. It stays false while the page waits for a server to answer. The `url` of a `data:text/html` page is `about:blank`. Android leaves the other fields empty.

On macOS, `navigate=` requires a passive frame with `sandbox=""` and no `message=` or `close=` handler. When someone clicks an HTTP or HTTPS link that targets the same frame, the action receives the link in `e.destination`. The frame blocks the navigation even without `preventDefault()`. The message stays visible and the committed URL in `e.url` stays `about:blank`. To open the link in the default browser, call `openURL` in the action.

```contract
component App
  action follow(e: FrameNavigation)
    openURL(e.destination)
  view
    iframe src="data:text/html,<a href='https://example.com/'>Read more</a>" sandbox="" navigate=follow
```

### Event records

The fields of each record, in order, with each field's Contract type.

| Record | Fields |
| --- | --- |
| `MouseEvent` | `shiftKey: bool`, `ctrlKey: bool`, `altKey: bool`, `metaKey: bool`, `clientX: number`, `clientY: number`, `detail: number`, `offsetX: number`, `offsetY: number` |
| `PointerEvent` | `offsetX: number`, `offsetY: number`, `button: number`, `buttons: number`, `pressure: number`, `pointerType: string`, `pointerId: number`, `clientX: number`, `clientY: number`, `shiftKey: bool`, `ctrlKey: bool`, `altKey: bool`, `metaKey: bool`, `characterRange: CharacterRange?` ([web, iOS and macOS](#pointer)) |
| `CharacterRange` | `start: number`, `end: number` |
| `TapEvent` | `offsetX: number`, `offsetY: number` |
| `WheelEvent` | `offsetX: number`, `offsetY: number`, `deltaX: number`, `deltaY: number`, `deltaMode: number` (0 pixels, 1 lines, 2 pages), `shiftKey: bool`, `ctrlKey: bool`, `altKey: bool`, `metaKey: bool`, `phase: string`, `momentum: bool` |
| `KeyboardEvent` | `key: string`, `shiftKey: bool`, `ctrlKey: bool`, `altKey: bool`, `metaKey: bool`, `code: string`, `repeat: bool`, `isComposing: bool` |
| `InputEvent` | `value: string`, `checked: bool`, `selectionStart: number`, `selectionEnd: number`, `selectionDirection: string` (`"forward"`, `"backward"` or `"none"`), `inputType: string`, `data: string?`, `cancelable: bool`, `isComposing: bool` |
| `FocusEvent` | `target: string`, `relatedTarget: string?`, `within: bool` ([web only](#focus)) |
| `CompositionEvent` | `data: string` (the committed text) |
| `Selection` | `text: string`, `start: number`, `end: number`, `rects: Geometry[]` |
| `Geometry` | `x: number`, `y: number`, `width: number`, `height: number`, `provisional: bool`, `unavailable: bool` |
| `MarkdownSelection` | `formats: string`, `mixed: bool`, `link: string`, `unavailable: string`, `atom: string` |
| `AtomEvent` | `kind: string`, `source: string`, `href: string`, `start: number`, `end: number`, `shiftKey: bool`, `ctrlKey: bool`, `altKey: bool`, `metaKey: bool` |
| [`Picked`](#records-and-lists) | `path: string`, `name: string`, `type: string`, `size: number`, `width: number?`, `height: number?`, `duration: number?` |
| `ScrollEvent` | `scrollLeft: number`, `scrollTop: number`, `scrollWidth: number`, `scrollHeight: number`, `clientWidth: number`, `clientHeight: number`, `firstVisibleKey: string?`, `firstVisibleOffset: number` |
| `ScrollDragEvent` | `velocityX: number`, `velocityY: number`, `targetLeft: number?`, `targetTop: number?` |
| `DOMRectReadOnly` | `x: number`, `y: number`, `width: number`, `height: number`, `top: number`, `right: number`, `bottom: number`, `left: number` |
| `IntersectionObserverEntry` | `isIntersecting: bool`, `intersectionRatio: number` |
| `KeyboardGeometryEvent` | `height: number` |
| `DragEvent` | `offsetX: number`, `offsetY: number`, `files: string[]` (on `drop` only), `shiftKey: bool`, `ctrlKey: bool`, `altKey: bool`, `metaKey: bool`, `clientX: number`, `clientY: number`, `types: string[]`, `items: DragDataItem[]` |
| `DragDataItem` | `index: number`, `type: string`, `data: string` |
| `ReorderEvent` | `from: string`, `to: string` |
| `ListActionEvent` | `keys: string[]` |
| `ClipboardEvent` | `text: string`, `files: string[]`, `html: string?` |
| `ToggleEvent` | `oldState: string`, `newState: string` |
| `HistorySwipeEvent` | `phase: string`, `direction: string`, `amount: number`, `clientX: number`, `clientY: number` |
| `MediaSessionActionDetails` | `action: string`, `seekOffset: number`, `seekTime: number`, `fastSeek: bool` |
| `MIDIMessageEvent` | `input: string`, `data: number[]`, `timeStamp: number`, `beat: number` |
| `FrameNavigation` | `url: string`, `destination: string`, `navigationId: number`, `navigationType: string`, `title: string`, `icons: string[]`, `canGoBack: bool`, `canGoForward: bool`, `loading: bool`, `partitioned: bool`, `controller: string`, `error: string`, `message: string`, `recovering: bool` |
| `FrameNewWindow` | `url: string`, `disposition: string` |
| `FrameDownload` | `url: string`, `suggestedFilename: string`, `state: string`, `path: string` |
| `FrameCapture` | `path: string`, `width: number`, `height: number`, `error: string`, `message: string` |
| `FrameUserPrompt` | `type: string`, `message: string`, `defaultValue: string` |

## Host commands

A host command is a statement in an action that asks the host to do something, such as move focus or open a page.

```contract
component App:
  state query = ""
  action edit(text: string):
    query = text
  action clear:
    query = ""
    focus("search")
    haptic("selection")
  view:
    column(gap=8):
      input(id="search", value=query, input=edit, aria-label="Search")
      button("Clear", press=clear)
```

In the forms below, `id` is an element's `id` as a string, and square brackets mark an optional argument. **Hosts** lists the hosts whose `exact check` accepts the command. A command that Contract does not have is refused with `type-unknown-command`.

A host can accept a command and do nothing. For example, [`haptic`](interactions.md#haptics) requests feedback on the web, iOS and Android. [Where built-ins run](../../@main/modules/BUILTINS.md#where-built-ins-run) lists these cases.

### Focus and selection

| Command | Does | Hosts |
| --- | --- | --- |
| `focus(id)` | Focuses an element. | All five, Windows |
| `focus()` | Brings the app's window forward. | iOS, macOS, Android, Linux, Windows |
| `blur()`, `blur(id)` | Removes focus. | All five. Windows accepts `blur()` without an argument. |
| `selectText(id)` | Selects a field's text. | Web, iOS, macOS, Linux |
| `setSelectionRange(id, start, end[, direction])` | Selects a range. The direction is `"forward"`, `"backward"` or `"none"`. | Web, iOS, macOS, Linux. iOS refuses the direction. |
| `setRangeText(id, text[, start, end[, mode]])` | Replaces a range of a field. The mode is `"select"`, `"start"`, `"end"` or `"preserve"`. | Web, iOS, macOS, Linux |
| `removeAllRanges()` | Clears the selection. | macOS |

### Text and the clipboard

| Command | Does | Hosts |
| --- | --- | --- |
| `copyText(text)` | Copies text. It needs the `clipboard.write` grant. | All five, Windows |
| `format(id, command[, value])` | Formats the selection in a Markdown editor. `"moveBlockUp"` and `"moveBlockDown"` move the block at the selection. | Web, iOS, macOS |

### Events in progress

| Command | Does | Hosts |
| --- | --- | --- |
| `preventDefault()` | Prevents the event's default action where the host supports it. | All five on `press`, `keydown`, `keyup`, `keycapture`, `contextmenu` and a dialog's `cancel`. On Windows it has an effect on `press` and a dialog's `cancel`. Web and macOS also accept it on pointer events and `wheel`. On macOS, call it before any branch in a `wheel` handler and in the `contextmenu` handler of selectable `text`. The web also accepts it on `beforeunload`. |
| `stopPropagation()` | Keeps the event from the elements around this one. | Web, iOS and macOS on `keydown` and `keycapture`. Web also on `keyup`, `press`, `contextmenu` and pointer events. |

### Scrolling

| Command | Does | Hosts |
| --- | --- | --- |
| `scrollIntoView(id[, block=, inline=, behavior=])` | Scrolls an element into view. `block` and `inline` are `"start"`, `"center"`, `"end"` or `"nearest"`. `behavior` is `"auto"`, `"instant"` or `"smooth"`. | All five, Windows |
| `scrollIntoView(list, key[, block=, inline=, behavior=, row=, offset=])` | Scrolls a virtualized list to the row with this key. `list` is the list's `id`, written out or computed. | All five. The web refuses `row=`. |
| `scrollBy(id, x, y)` | Scrolls by a distance in pixels. | Web, iOS, macOS |
| `scrollBy(x, y)` | Scrolls the page by a distance in pixels. | Web |

### Dialogs, popovers and windows

| Command | Does | Hosts |
| --- | --- | --- |
| `showModal(id)`, `close(id)` | Opens and closes a `dialog`. | All five, Windows |
| `showPopover(id[, source=])`, `hidePopover(id)` | Opens and closes a popover. `source` is the ID of the element it opens beside. | Web, iOS, macOS |
| `togglePopover(id[, source=])` | Opens a closed popover, or closes an open one. | Web |
| `openWindow(location[, reuse=])` | Opens a route in a window. It needs `routes`. | All five |
| `close()` | Closes the window. | iOS, macOS, Android, Linux, Windows |
| `hideWindow()` | Hides the window. The app needs `keepRunning` or a status item. | macOS, Windows |
| `setWindowOpacity(value)` | Sets the window's opacity, from 0 to 1. | macOS |
| `exitFullscreen()` | Leaves full screen for the app's element on the web or the window on macOS. | Web, macOS |

### Links, sharing and files

To resume an action when a reader closes a web page, use
[`openBrowser(url=link)`](../../@main/modules/PACKAGES.md#exactin-app-browser)
from `@exact/in-app-browser`. It opens Safari on iOS, a Custom Tab on Android
or a new tab on the web. On macOS it hands the link to the default browser
and returns immediately.

| Command | Does | Hosts |
| --- | --- | --- |
| `openURL(url)` | Opens an address in the browser or another app. | Web, iOS, macOS, Android, Windows |
| `openURL(url, id)` | The same, with an ID for the reply. | None yet |
| `share(title=, text=, html=, url=, files=)` | Opens the share sheet. It needs `text`, `url` or `files`. `html` is a formatted version of `text` and needs it. | Web, iOS, macOS, Android. The web and Android share `text` without `html` and refuse `files`; iOS and macOS accept only `"#id"` element pictures in `files`. |
| `saveFile(id, text=, suggestedName=)` | Saves text to a file that the person picks. It needs the `fs.write doc:/` grant. | macOS, Windows |
| `saveFile(id, path, name)` | Saves a copy of a file that the app holds. | Web, in an app with `app.ts` sources or [a module that picks files](../../@main/web/DATA.md) |
| `showPicker(id)` | Opens a file input's picker. | Web, in an app with a module that picks files |
| `showOpenFilePicker(id[, multiple])`, `showDirectoryPicker(id)`, `showSaveFilePicker(id, name)` | Asks for a file, a folder or a place to save. | None yet |
| `requestPermission(id, path, mode)` | Asks to read (`"read"`) or change (`"readwrite"`) a picked file. | None yet |

### Appearance and feedback

| Command | Does | Hosts |
| --- | --- | --- |
| `haptic(kind)` | Plays a haptic: `"selection"`, `"impact"`, `"impact-light"`, `"impact-medium"`, `"impact-heavy"`, `"impact-soft"`, `"impact-rigid"`, `"success"`, `"warning"` or `"error"`. | All five |
| `setScheme(scheme)` | Uses `"light"`, `"dark"` or `"system"` colours. | All five, Windows |
| `setRootFontSize(size)` | Sets the size that `rem` follows: a number of pixels, a percentage such as `"125%"`, or `"medium"` for the host's own. | All five |
| `setMode(axis, value)` | Sets a mode that `app.forma` declares. | Web |
| `setPageZoom(factor)` | Zooms the window's content. | macOS |
| `setLocale(tag)` | Chooses a language for `t`. The choice lasts for the macOS session. A web page saves it for this app when local storage is available. Pass `""` to follow the system or browser language again. Requires string tables. | Live standalone web pages and macOS |

### Frames, canvases and games

| Command | Does | Hosts |
| --- | --- | --- |
| `postMessage(text, target)` | Sends text to a `canvas` by surface name or an `iframe` by element `id`. | Android accepts a `canvas`. macOS accepts either target. A macOS `iframe` needs a local HTML file or `data:text/html` with `sandbox="allow-scripts"`. Web, iOS and Linux accept a game surface declared in `worlds`. |
| `sendGameMessage(surface, topic, payload[, reply])` | Sends a message to a game (`surface` and nonempty `topic` are string literals). | Web, in an app that [mounts a game](../../@main/web/GAME-INPUT.md) |
| `reload(id[, ignoreCache=])` | Loads an `iframe` again. | macOS with a local HTML file or `data:text/html`. Android takes `reload(id)` only. |
| `navigate(id, url)`, `traverseHistory(id, delta)`, `stopLoading(id)` | Moves an `iframe` to a page, moves through its history (`-1` is back), or stops it loading. Does nothing when no `iframe` has that `id`. | Android |
| `captureScreenshot(id, path[, clip=])`, `openDevTools(id)` | Saves a picture of an `iframe`, or opens its inspector. | None yet |

### Media and MIDI

| Command | Does | Hosts |
| --- | --- | --- |
| `load(id)` | Loads a `video` or `audio` again. | None yet |
| `fastSeek(id, seconds)` | Moves a `video` or `audio` to a time, each time it runs. A paused one stays paused. | Web, standalone iOS. Standalone macOS on a `video`. |
| `requestFullscreen(id)` | Asks the browser to show an element full screen. Call it from a press. To [keep custom video controls visible](migrate.md#keep-custom-video-controls-in-full-screen-on-the-web), pass the container's ID. | Web |
| `requestPictureInPicture(id[, presentation=, title=, width=, height=])`, `exitPictureInPicture()` | Opens and closes a floating picture. For an `image`, the grammar accepts `presentation="window"` or `"panel"`. The other options require `presentation=`. | Web on a [`video`](../../@main/web/INTERACTIONS.md#float-a-video) with a `src`, without options |
| `playSound(src[, at=, gain=, group=, playbackRate=, pan=])`, `playSounds(hits)` | Plays one or more declared WAV files. On the web they need a user gesture first. `at` is in milliseconds on the `performanceNow()` clock. | Web, iOS and macOS |
| `setSounds(group=, gain=, playbackRate=, pan=, ramp=)`, `stopSounds([group=])` | Glides to a new gain, playback rate or pan over `ramp` milliseconds (default 20), or stops playing and waiting voices. Omit `group` for all voices. | Web, iOS and macOS |
| `requestMIDIAccess()`, `sendMIDI(output, bytes[, at=])` | Asks for MIDI devices, and sends to one. Both need the `device.midi` grant. | None yet |

### The app and its updates

| Command | Does | Hosts |
| --- | --- | --- |
| `reload()` | Starts the app again. | iOS, macOS, Android, Linux |
| `relaunch()` | Quits the app and opens it again. | None yet |
| `deliveryActivate()` | Starts the update that the app has downloaded. | iOS, macOS, Android, Linux (Linux refuses it when reading `exactDelivery()` without live updates) |
| `deliveryCheck()` | Looks for an update. | iOS (with a signed `delivery.json`) and Linux (with live updates in `app.json`). Refused without an [update channel](../../@main/modules/BUILTINS.md), and on the web, macOS and Android. |
| `observe(name[, attributes[, severity]])`, `observeAttributes(attributes)`, `observeError(message[, type])` | Records an event (`attributes` is an inline record; `severity` defaults to `"info"`), attributes or an error for monitoring. | None yet |
| `startTrace_EXPERIMENTAL()`, `stopTrace_EXPERIMENTAL([maxBytes])` | Records how frames are drawn, and copies the result. | None yet |
