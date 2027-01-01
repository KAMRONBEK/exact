<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# Recipe: a numeric readout

Show a large number that changes in place, such as a total or a timer, on one line at a size that follows the reader's text size.

**Targets** Web, iOS, Android, macOS, Linux

Use tabular digits for numeric columns and values that change in place, such as
a timer or a running total. Keep the default spacing for labels and prose.
A size in `rem` follows the reader's text size, including Dynamic Type on iOS.

Keep the number on one line with `white-space="nowrap"`. If it is too wide,
`overflow="hidden"` and `text-overflow="ellipsis"` truncate it at the preferred
font size.

`text-fit="shrink 90%"` draws a number that is too wide at a smaller size, down
to 90% of its own. The native targets truncate it only if it is still too wide
at that limit. Chrome 159 truncates before it shrinks, so there `text-fit` has
no visible effect together with `text-overflow="ellipsis"`.

```contract
component Water:
  state ml = 750
  state goal = 2000
  action drink(amount: number):
    ml = ml + amount
  view:
    column align-items="center" gap=4 padding=24:
      text `${ml}` font-size="4.5rem"
        font-variant-numeric="tabular-nums"
        max-width="100%"
        white-space="nowrap"
        overflow="hidden"
        text-overflow="ellipsis"
        testId="total"
      text `of ${goal} ml today` color="-exact-secondary-label"
      row gap=12 margin-top=16:
        button press=drink(250) testId="add-250":
          text "+250 ml"
        button press=drink(500) testId="add-500":
          text "+500 ml"
```

```contract-test
test "the total grows":
  expect text "total" == "750"
  tap "add-250"
  expect text "total" == "1000"
```

- `max-width="100%"` keeps the readout within the centred column. Put the unit
  and goal on their own line so they stay visible when the number is truncated.
- Use the default colour or `color="AccentColor"` for the number and
  `color="-exact-secondary-label"` for its label. Both adapt to dark mode.
- Tabular digits keep the same width as the value changes from `98` to `99`.
  The jump to `100` needs room for another digit. If every digit matters, check
  the widest value at the largest text size and give it enough space.

## Roll the digits that change

**Targets** iOS, macOS

Let the changed digits roll in the direction of the change. Use
`-exact-content-transition="numeric-countdown"` to roll down on every update.
The label grows to fit the new value, and VoiceOver reads one name. Reduce
Motion shows the new number immediately.

Put the transition on a separate, nonselectable text beside the button.
A button title, a pressable text and a text inside another text cannot roll.
For a formatted value such as `$1,000` or `99%`, the first number determines
the direction. Use the reader's decimal and grouping separators.

```contract
component App:
  state goal = 99
  action more:
    goal = goal + 1
  view:
    column:
      text `${goal}` aria-label=`Goal ${goal}`
        font-variant-numeric="tabular-nums"
        -exact-content-transition="numeric"
      button "Increase" press=more
```

## Show the size of a file

Keep the count of bytes, and format it only where it is shown. The rows still
sort and add up.

**Targets** Web, iOS, Android, macOS, Linux

```contract
type Download = { name: string, bytes: number }

component Downloads:
  state files: Download[100] = [
    Download(name="Atlas", bytes=1500000),
    Download(name="Notes", bytes=42),
  ]
  derive largest = sortBy(files, item => item.bytes, "desc")
  action save:
    files = files.concat([Download(name="Film", bytes=1228500000)]).slice(0, 100)
  view:
    column gap=8 padding=16:
      for item in largest key=item.name:
        row justify-content="space-between":
          text item.name
          text formatNumber(item.bytes, "file") testId=`size-${item.name}`
      text `${formatNumber(sum(files.map(item => item.bytes)), "file")} used` testId="used"
      button "Save the film" press=save testId="save"
```

```contract-test
test "each file and the total have the unit that fits":
  expect text "size-Notes" == "42 bytes"
  expect text "used" == "1.5 MB used"
  tap "save"
  expect text "used" == "1.23 GB used"
```

- The units are decimal, as in Finder and the Files app: 1,000 bytes are `1 KB`.
  KB has no fraction, MB at most one digit, and GB and above at most two. The
  number is rounded before the unit is chosen, so 999,999 bytes are `1 MB`.
- An app with [strings tables](../contract-grammar.md#formatting-by-locale)
  shows the units of the selected language: `1,5 Mo` with an `fr` table.
- Rounding can make the rows differ from the total by the last digit.

## Show a loading placeholder

Size the number and unit separately so each follows its own text style.
The Load button stands in for a reply. In an app, use the pending state
of the request for `loading` and its result for `value`.

**Targets** Web, iOS, Android, macOS, Linux, Windows

```contract
component Distance:
  state value = ""
  derive loading = value == ""
  action load:
    value = "42"
  view:
    column gap=12:
      row align-items="baseline" gap=6:
        text "Distance"
        if loading:
          column background-color="-exact-tertiary-fill" border-radius=4:
            text "888" font="-exact-large-title" visibility="hidden"
          column background-color="-exact-tertiary-fill" border-radius=4:
            text "km" font="-exact-body" visibility="hidden"
        else:
          text value font="-exact-large-title"
          text "km" font="-exact-body"
      button "Load" press=load
```

Only the two passive text leaves are hidden. Their columns paint the fills,
and a screen reader can read “Distance” without reading the sample. Once
loaded, the row exposes “42” and “km”. The real number takes its own width.

If `exact check linux` refuses `visibility` in your app, replace the two columns
with `progress aria-label="Loading distance"`.
