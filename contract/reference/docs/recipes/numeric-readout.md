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

On the web, iOS, Android and macOS, `text-fit="shrink 90%"` draws a number that
is too wide at a smaller size, down to 90% of its own. The native targets
truncate it only if it is still too wide at that limit. Chrome 159 truncates
before it shrinks, so there `text-fit` has no visible effect together with
`text-overflow="ellipsis"`. Linux and Windows refuse `text-fit`.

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

## Show a loading placeholder

Size the number and unit separately so each follows its own text style.
The Load button stands in for a reply. In an app, use the pending state
of the request for `loading` and its result for `value`.

**Targets** Web, iOS, Android, macOS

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
Linux and Windows refuse `visibility`. Replace the two columns with
`progress aria-label="Loading distance"` on those hosts.
