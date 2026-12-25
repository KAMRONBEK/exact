<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# Recipe: dates and days

Show today's date, key entries by calendar day and label them Today or Yesterday in the person's own time zone.

**Targets** Web, iOS, Android, macOS

The date is `time.epochAtZero + performanceNow()`, with the reserved `exactTime()`
source. A day is a key, `"2026-03-14"`, in the person's own time zone.

```contract
type Time = {
  epochAtZero: number,
  utcOffset: number,
}

component Habit:
  state now = 0
  state doneDays = []
  state lastAt = 0
  resource time = exactTime() as shape Time
  derive shown = time.epochAtZero + now
  derive today = formatDate(shown, time.utcOffset, "iso")
  derive yesterday = calendarAdd(today, -1, "days") ?? ""
  task tick mount:
    every(60000, step)
  action step:
    now = performanceNow()
  action markDone:
    let at = time.epochAtZero + performanceNow()
    now = performanceNow()
    doneDays = doneDays.concat([formatDate(at, time.utcOffset, "iso")])
    lastAt = at
  view:
    column padding=16 gap=8:
      text formatDate(shown, time.utcOffset, "medium") role="heading" aria-level=2 testId="today"
      if doneDays.includes(today):
        text "Done today" testId="status"
      elif doneDays.includes(yesterday):
        text "Done yesterday" testId="status"
      else:
        text "Not done yet" testId="status"
      if lastAt > 0:
        text `Last done ${formatDay(lastAt, shown, time.utcOffset, "day-time")}` testId="last"
      button press=markDone disabled=doneDays.includes(today) buttonStyle="filled" testId="done":
        text "Mark Done"
```

```contract-test
test "the day turns over at local midnight":
  epoch "2026-03-15T06:30:00Z"
  time-zone "America/Los_Angeles"
  expect text "today" == "Mar 14, 2026"
  tap "done"
  expect text "status" == "Done today"
  clock +3600000
  expect text "today" == "Mar 15, 2026"
  expect text "status" == "Done yesterday"
  expect text "last" == "Last done Yesterday at 11:30 PM"

test "an entry made 30 s after midnight, before the tick, is the new day's":
  epoch "2026-03-15T06:59:50Z"
  time-zone "America/Los_Angeles"
  clock +40000
  expect text "today" == "Mar 14, 2026"
  tap "done"
  expect state doneDays.0 == "2026-03-15"
  expect text "status" == "Done today"
```

- **The write reads the clock itself.** The ticked `now` can lag a minute, so an
  entry keyed by `today` at midnight lands on yesterday: the action takes
  `let at = time.epochAtZero + performanceNow()` and keys `formatDate(at, time.utcOffset, "iso")`.
- A derive of the clock doesn't update by itself: keep the time in state a
  `task … every` writes; `performanceNow()` is 0 at each launch.
- `"iso"` is the day key, compared as text. A label is `formatDay(then, shown, offset,
  mode)`, never `day == today ? "Today" : …`: `"day"` is `Today`, `Yesterday`, `Tomorrow` or `Mar 14, 2026`;
  `"day-time"` adds ` at 11:30 PM`; `"list"` is Mail's; `"section"` a chat's separator.
- Android, Linux and the web refuse `formatDay` and the `"iso"` style of `formatDate`
  when a strings table formats differently from `en-US`, as `ja` does. For a translated
  app on those hosts, [build the day key with `calendarAdd`](../../../../docs/site/pages/contract.md#translated-text)
  and take the words from the tables.
- Label an `input type="date"` value with `formatDate(due, 0, "medium")`.
  A `YYYY-MM-DD` key keeps its day at any valid offset; invalid dates print `""`.
- For a month menu, map one day key per month with
  `keys.map(key => formatDate(key, 0, "month"))`. For example,
  `formatDate("2026-12-24", 0, "month")` gives `December` in English,
  `prosinec` in Czech and `декабрь` in Russian. Use `"month-short"` for
  `Dec`. The app chooses the language. The second argument is the offset
  in minutes. Keep the spelling and punctuation of these standalone names.
- For calendar columns, use `formatDate(key, 0, "weekday-short")`.
  December 24, 2026 gives `Thu` in English, `Do` in German and `木` in Japanese.
- Show a streak with `formatDateRange(first, last, "medium")`. It prints
  `Sep 3 – 9, 2026`, one date if both keys are the same, and both years for
  `Dec 29, 2026 – Jan 4, 2027`.
- The web, iOS, macOS and Windows print standalone month and weekday names in
  the selected language. If the app has a strings table that formats differently
  from `en-US`, such as `de`, the web refuses every other `formatDate` style
  (including `"iso"`), as well as `formatDateRange`, `formatDay`, `formatTime`
  and `formatNumber`.
- With such a table, Android and Linux refuse every `formatDate`,
  `formatDateRange`, `formatDay`, `formatTime` and `formatNumber` call,
  including `"iso"`. To translate the names there, remove those calls, put the
  names in the strings tables and read them with `t`, as in
  `month == 12 ? t("december") : t("november")`.
- For a weekly chart, show `formatDate(key, 0, "weekday-narrow")` and set
  `aria-label=formatDate(key, 0, "weekday")` on the same text. For
  `2026-09-03`, the labels are `T` and `Thursday` in English, `木` and
  `木曜日` in Japanese. Narrow labels can repeat, so keep the date as the key.
- Move a week back with `calendarAdd(start, -7, "days")`. For each column
  `i` from 0 to 6, `calendarAdd(start, i, "days")` gives that day's key
  even if it has no entries. Use `"months"` or `"years"` to keep the day
  where possible. One month after January 31 is the last day of February.
  An invalid key, a fractional or non-finite count, or a result outside
  years 0000–9999 gives `none`.
- Count calendar days with `calendarDiff(start, end, "days")`. March 7 to March 9
  spans two days even when the clocks move forward. Reversing the keys gives
  `some(-2)`. An invalid key gives `none`.
- `utcOffset` is the current offset. Subtracting 86400000 milliseconds can miss a local day
  when clocks change. Pin `epoch` and `time-zone` in tests. Without them the date is 1970-01-01 UTC.

## Compare days across a clock change

`formatDay` applies one offset to both instants. In New York, a session at
11:30 PM on March 7, 2026, used UTC−5. By 3:30 AM the next morning the offset
was UTC−4. Applying the morning offset to the session moves it past midnight
and gives “Today at 12:30 AM”.

For imported UTC timestamps, look up each offset in the reader’s current
zone with `utcOffsetAt(ms, time.timeZone)`. The result is minutes east of UTC.
The example uses UTC as a fallback (`?? 0`) if the zone is unknown or the
instant is invalid. If you have the original offsets and want the days where
the sessions were recorded, use those offsets instead.

Use the earlier offset for the day key. For the label, shift each instant by
its own offset and pass zero so `formatDay` applies no further shift. Keep
the original timestamps for sorting and elapsed time.

**Targets** Web, iOS, Android, macOS

```contract
component History:
  resource time = exactTime()
  state thenMs = 1772944200000
  state nowMs = 1772955000000
  derive thenOffset = utcOffsetAt(thenMs, time.timeZone) ?? 0
  derive nowOffset = utcOffsetAt(nowMs, time.timeZone) ?? 0
  derive key = formatDate(thenMs, thenOffset, "iso")
  derive localThen = thenMs + thenOffset * 60000
  derive localNow = nowMs + nowOffset * 60000
  view:
    column:
      text key testId="key"
      text formatDay(localThen, localNow, 0, "day-time") testId="label"
```

```contract-test
test "a session before the spring change":
  epoch 1772955000000
  time-zone "America/New_York"
  expect text "key" == "2026-03-07"
  expect text "label" == "Yesterday at 11:30 PM"
```
