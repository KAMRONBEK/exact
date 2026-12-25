import Foundation

struct ExactSceneFormControl {
  let flags: UInt32
  let min: Float
  let max: Float
}

let local = Date.ISO8601FormatStyle(timeZone: .current).year().month().day()
let year = ExactSceneFormControl(flags: 24, min: 19723, max: 20088)
let leap = PickerValue(isTime: false, text: "2024-02-29", bounds: year)
precondition(leap.calendar.identifier == .gregorian && leap.calendar.timeZone == .current)
let instant = ISO8601DateFormatter().date(from: "2026-12-17T17:43:00Z")!
precondition(leap.calendar.startOfDay(for: instant) == Calendar.current.startOfDay(for: instant))
precondition(leap.valid && local.format(leap.chosen) == "2024-02-29")
precondition(local.format(leap.lower!) == "2024-01-01")
precondition(local.format(leap.upper!) == "2024-12-31")
for (value, expected) in [("2023-12-31", "2024-01-01"), ("2025-01-01", "2024-12-31")] {
  let day = PickerValue(isTime: false, text: value, bounds: year)
  precondition(day.valid && local.format(day.chosen) == expected)
}
for value in ["2024-03-10", "2024-11-03", "2018-11-04", "1969-12-31", "2019-12-30"] {
  let day = PickerValue(isTime: false, text: value, bounds: nil)
  precondition(day.valid && local.format(day.chosen) == value)
  precondition(PickerValue.display(day.chosen, isTime: false) == value)
}
// In São Paulo the last allowed day started at 01:00.
let limit = ExactSceneFormControl(flags: 16, min: 0, max: 17839)
let bounded = PickerValue(isTime: false, text: "2018-11-04", bounds: limit)
precondition(bounded.selectedDay(.init(year: 2018, month: 11, day: 4)) == "2018-11-04")
precondition(bounded.selectedDay(.init(year: 2018, month: 11, day: 5)) == nil)
for bad in ["2023-02-29", "2024-1-2", "0000-01-01", "2024-03-10T00:00:00Z", ""] {
  let before = Date()
  let day = PickerValue(isTime: false, text: bad, bounds: nil)
  precondition(!day.valid && day.lower == nil && day.upper == nil)
  precondition([before, Date()].contains { local.format($0) == local.format(day.chosen) })
  precondition(day.chosen == day.calendar.startOfDay(for: day.chosen))
}

let limits = ExactSceneFormControl(flags: 24, min: 0, max: 1439)
for (value, minutes) in [("12:30", 750), ("00:00", 0), ("23:59", 1439), ("02:30", 150)] {
  let time = PickerValue(isTime: true, text: value, bounds: limits)
  precondition(time.calendar.timeZone == .gmt && time.timeTitle != nil)
  precondition(PickerValue.display(time.chosen, isTime: true) == value)
  precondition(time.chosen.timeIntervalSince1970 == Double(minutes * 60))
  precondition(time.lower?.timeIntervalSince1970 == 0)
  precondition(time.upper?.timeIntervalSince1970 == 86340)
}
let single = ExactSceneFormControl(flags: 24, min: 75, max: 75)
for invalid in ["", "1:00", "24:00", "00:60", "12:30:20", "11.30"] {
  let time = PickerValue(isTime: true, text: invalid, bounds: single)
  precondition(!time.valid && time.timeTitle == nil)
  precondition(PickerValue.display(time.chosen, isTime: true) == "01:15")
}
// An overnight range is one span that ends on the next day.
let overnight = ExactSceneFormControl(flags: 24, min: 1380, max: 120)
for (value, shown) in [
  ("01:30", "01:30"), ("23:00", "23:00"), ("02:00", "02:00"), ("12:00", "23:00"), ("", nil),
] {
  let time = PickerValue(isTime: true, text: value, bounds: overnight)
  precondition(shown == nil || PickerValue.display(time.chosen, isTime: true) == shown)
  precondition(time.lower?.timeIntervalSince1970 == 82800)
  precondition(time.upper?.timeIntervalSince1970 == 93600)
  precondition(time.lower! <= time.chosen && time.chosen <= time.upper!)
}

// Epoch days use the Gregorian leap rule even before Apple's calendar cutover.
let historical = ExactSceneFormControl(flags: 24, min: -171664, max: -171664)
let clamped = PickerValue(isTime: false, text: "1499-12-31", bounds: historical)
precondition(PickerValue.display(clamped.chosen, isTime: false) == "1500-01-01")
precondition(!PickerValue(isTime: false, text: "1500-02-29", bounds: nil).valid)
precondition(PickerValue(isTime: false, text: "1200-02-29", bounds: nil).valid)

let first = PickerValue(isTime: false, text: "0001-01-01", bounds: nil)
precondition(first.valid && first.chosen == first.calendar.startOfDay(for: first.chosen))
if TimeZone.current.identifier == "Pacific/Apia" {
  let gap = ExactSceneFormControl(flags: 24, min: 15338, max: 15338)
  precondition(PickerValue(isTime: false, text: "2011-12-30", bounds: gap).emptyRange)
}

let skipped = ExactSceneFormControl(flags: 24, min: -141437, max: -141428)
let gap = PickerValue(isTime: false, text: "1582-10-10", bounds: skipped)
precondition(gap.emptyRange && gap.lower == gap.chosen && gap.upper == gap.chosen)
let cutover = PickerValue(isTime: false, text: "1582-10-10", bounds: nil)
precondition(!cutover.valid && PickerValue.display(cutover.chosen, isTime: false) == "1582-10-15")
