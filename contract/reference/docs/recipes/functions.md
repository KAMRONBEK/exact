# Recipe: the standard functions

Every function an expression may call; `contract vocab <name>` has one's rules, or
what to write for a name Contract lacks. The web's methods are called on their value
(`s.trim()`, `xs.length`), the rest as functions (`first(xs)`).

- **Text:** `s.trim()` · `s.toLowerCase()` · `s.toUpperCase()` ·
  `s.normalize("NFKC")` · `foldAccents(s)`, a key without accents ·
  `foldLatinAccents(s)`, a key without Latin accents ·
  `graphemes(s)`, a list of `{ segment, index }` · `isIdeographic(s)` ·
  `s.includes(t)` · `s.startsWith(t)` · `s.endsWith(t)` · `s.indexOf(t)` ·
  `s.slice(start, end?)` · `firstGraphemes(s, n)`, characters as people see them ·
  `s.split(sep)` · `s.replaceAll(find, with)` ·
  `x.toString()` · `parseNumber(s) -> option<number>` · `encodeURIComponent(s)` ·
  `canonicalLocale(tag)`, `"en-US"` for `"EN-us"`.
- **Lists:** `x.length` and `x.isEmpty()` (text too) · `xs.map((x, i) => y)` ·
  `xs.filter(x => bool)` · `first(xs) -> option<T>` · `xs.at(i) -> option<T>` ·
  `xs.slice(start, end?)` · `xs.concat(ys)` · `xs.flat()` · `xs.includes(x)` ·
  `xs.indexOf(x) -> number` · `xs.join(sep)` · `sum(xs)` · `sortBy(xs, x => key)`, stable ·
  `range(n)`.
- **Numbers:** `floor(n)` · `ceil(n)` · `round(n)` · `min(a, b)` · `max(a, b)` ·
  `sqrt(x)` · `cbrt(x)` · `sin(rad)` · `cos(rad)` · `atan2(y, x)` ·
  `exp(x)` · `log(x)` · `pow(x, y)` · `+ - * / %`.
- **Formatting:** `formatNumber(n, "decimal"|"percent"|"compact")`, `(n, "decimal"|"percent", 1)`,
  `(n, "currency", "USD")`, `(bytes, "file")` · `formatDuration(ms, "short"|"long", units?)` · `n.toFixed(d)` · `formatDecimal(cents, 2)` ·
  `formatDate(msOrDayKey, offsetOrZone, "medium"|"full"|"month-year"|"month-day"|"iso"|"weekday"|"weekday-narrow"|"month"|"month-short"|"weekday-short")` ·
  `formatDateRange(startKey, endKey, "medium"|"month-year"|"month-day")` ·
  `formatTime(ms, offsetOrZone, "short"|"2-digit")` ·
  `formatDay(then, now, offsetOrZone, "day"|"list"|…)` ·
  `relativeTime(ms, "minutes"|"hours"|…?)` ·
  `calendarAdd(day, n, "days"|"months"|"years") -> string?` ·
  `calendarDiff(from, to, "years"|"months"|"days")` · `t("key", name=value)`.
- **Time:** `performanceNow()`, ms since launch; the date is
  `time.epochAtZero + performanceNow()`. Format a stored time with `time.timeZone`
  as the zone and the current time with `time.utcOffset` as the offset.
  `utcOffsetAt(ms, time.timeZone)` looks up
  the offset at that instant, and `timestampAt(day, "05:00", time.timeZone) -> number?`
  gives the instant of a local time on a day ([dates and days](dates-and-days.md)).
- **Routes:** `push(nav, location)` · `replace(nav, location)` ·
  `replaceCovered(nav, visit, location)` · `back(nav)` ·
  `go(nav, location)` · `open(nav, location)` · `select(nav, tab)` · `stack(nav) -> Entry[]` ·
  `top(nav) -> Entry` · `depth(nav)` · `params(nav, name) -> string[]` ·
  `searchParam(entry, name)` · `path("route", args…)` · `encodeRouteSegment(s)`.
  The current screen's parameter is `top(nav).params.code`; `params(nav, "code")` lists it
  for every screen on the stack.
- **Requests:** `pending(x)` · `failed(resource)` ·
  `failure(resource) -> option<Failure>`.
- **Values:** `some(x)`, `none` · `Shape(field=value, …)` · `base with { field: value, … }` ·
  `empty(field=value)` (a resource placeholder).

## Search a local list

Make a key for each side of the comparison and keep the text itself for display.

```contract
type Word = { id: string, reading: string, meaning: string }

component App:
  state query = ""
  state words: Word[10] = [
    Word(id="1", reading="ガ", meaning="Moth"),
    Word(id="2", reading="カ", meaning="Mosquito"),
    Word(id="3", reading="カフェ", meaning="Café"),
  ]
  derive reading = query.normalize("NFKC")
  derive meaning = foldAccents(query.toLowerCase())
  derive hits = words.filter(w => w.reading.normalize("NFKC").includes(reading) || foldAccents(w.meaning.toLowerCase()).includes(meaning))
  view:
    column:
      input bind=query aria-label="Search" testId="query"
      for w in hits key=w.id:
        text `${w.reading} ${w.meaning}` testId=`word-${w.id}`
      text `${hits.length} found` testId="count"
```

```contract-test
test "a key ignores accents and width, and the voicing mark still counts":
  type "query" "cafe"
  expect text "word-3" == "カフェ Café"
  type "query" "Cafe\u{301}"
  expect text "count" == "1 found"
  type "query" "ｶﾞ"
  expect text "word-1" == "ガ Moth"
  expect text "count" == "1 found"
  expect text "query" == "ｶﾞ"
```

- `normalize("NFKC")` makes `ｶﾞ` and `カ` with a separate voicing mark into `ガ`,
  and keeps `ガ` apart from `カ`. Use it for readings.
- `foldAccents` makes `Café` into `Cafe`, and also `ガ` into `カ`. Use it where a
  match without accents is wanted, such as a definition.
- For a title that mixes Latin and kana, use
  `foldLatinAccents(title).toLowerCase().includes(foldLatinAccents(query).toLowerCase())`.
  This finds `cafe が` in `Café が パ` even when the query uses a separate voicing
  mark. Neither `cafe か` nor `ハ` matches.

## Act on each character of a word

`graphemes` keeps a variation selector, a voicing mark or a surrogate pair with its
character, and `index` and `segment.length` say which part of the text to act on. Each character is
a row, so give a text of any length an end with `slice`.

```contract
component App:
  state word = "葛\u{E0100}か\u{3099}𠮷葛"
  state picked = ""
  action look(at: number, length: number):
    picked = `${at}, ${length}`
  view:
    column:
      row:
        for g in graphemes(word.slice(0, 64)) key=g.index:
          if isIdeographic(g.segment):
            button g.segment testId=`han-${g.index}` press=look(g.index, g.segment.length)
          else:
            text g.segment testId=`other-${g.index}`
      text picked testId="picked"
```

```contract-test
test "each Han character is a button for its own part of the word":
  expect text "han-0" == "葛\u{E0100}"
  expect text "other-3" == "か\u{3099}"
  tap "han-5"
  expect text "picked" == "5, 2"
  tap "han-7"
  expect text "picked" == "7, 1"
```

If you declare `fn log`, calls to `log(x)` use your function. Rename it to call
the natural logarithm. You can still use `log` as a page source in
`pages=log()` or as a write result in `write log = notes.add(Note(title="new"))`.

Host commands are statements: `focus(id)`, `blur()`, `showModal(id)`,
`close(id)`, `copyText(s)`, `openURL(url)`, `share(…)`, `haptic(…)`, `scrollIntoView(id)`
([grammar](../contract-grammar.md#host-commands)); in actions, `frame(id)`, `measure("id")` and
`langOf(id)` too.

On iOS, `haptic("success")` plays after the action commits. To use a custom pattern,
set `apple.haptics.success` in `app.json` to a file such as `haptics/harvest.ahap`
and build the native app. Unbound cues use UIKit feedback.

What the web has and Contract lacks is a composition or the data module's:

- With `p` a predicate `x => …`: `find` is `first(xs.filter(p))`, `some` is
  `xs.map(p).includes(true)`, `every` is `not xs.map(p).includes(false)`, `findIndex` is
  `xs.map(p).indexOf(true)`.
- A count's noun follows the number: `${n} ${n == 1 ? "book" : "books"}`, never "1 books"
  (`lower-count-plural`).
- Use the data module for grouping and folds. For absolute value, write `max(x, -x)`.
  On screen, upper case is `text-transform="uppercase"`; `s.toUpperCase()` is for a string sent
  elsewhere (`share`, data).
