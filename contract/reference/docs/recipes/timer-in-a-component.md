<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# Recipe: a component that needs a timer

Run a timer inside a child component, and stop it when the component's own condition turns false.

**Targets** Web, iOS, Android, macOS, Linux

Each use of a child component can run its own [timer](timers.md). Inside
an `if` or view `match` arm without a keyed call, a child's timer runs only while the arm shows and
the task's own `when` holds. The child's state initializes at launch and
keeps its value while hidden.

Outside a keyed call, row or route screen, a child's timer runs at the root.
Its schedule, action and the child's state
initializers cannot use a value bound by the arm or state that belongs
to the arm (`syntax-child-request-state`). Pass those values and actions
from outside the arm.

To let a child timer read a panel's state until the panel closes, give the
panel a constant key. In an `if shown` arm, write `Panel() key="preview"`.
Inside the panel, pass its counter to `Delay(value=n)`. The child can use
`task tick when value > 0 key=value` with `after(10, settle)`. Each change
to a positive value replaces the deadline. Closing the panel cancels the
timer. Reopening starts both components with fresh state, even with the
same key. A child resource can also read the panel's draft through a prop.

When the action changes the state of a component around the child, declare the
task in that component. The state then keeps its value while the arm is hidden.
To start over each time the arm shows, also give that component's call a key,
under the conditions below.

In a tab panel, a child's timer does not wait for its tab to be selected.
It continues while another tab is selected.

To restart a child's state and timer together, give its call a key.
With `Card(id=selected, title=title) key=selected`, a title edit keeps the
deadline of a `mount` task. Switching cards starts a fresh timer, even on a
return to the first card. Use a child with local state and `after`, `every`,
`every(frame)` or `change`, without scheduling options.

Here, the button starts the charge, and a second press pauses it.

```contract
component App:
  view:
    column padding=16 gap=12:
      Capsule()

component Capsule:
  state charge = 0
  state charging = false
  task fill when charging:
    every(16, step)
  action step:
    charge = min(100, charge + 2)
  action toggle:
    charging = !charging
  view:
    column gap=8:
      button press=toggle testId="capsule":
        text (charging ? "Pause" : "Charge")
      text (charge < 100 ? `${charge}%` : "Charged") testId="status"
      progress value=charge max=100 aria-label="Charge"
```

```contract-test
test "the capsule charges until it is paused":
  tap "capsule"
  clock +400
  expect text "status" == "50%"
  tap "capsule"
  clock +500
  expect text "status" == "50%"
  tap "capsule"
  clock +1000
  expect text "status" == "Charged"
```

## Give each row its own deadline

**Targets** Web, iOS, Android, macOS, Linux. The row example also works on Windows.

A child that keeps its own frame in a keyed row can use the same timers as a keyed call. Each avatar below
shows its initials 600 ms after it mounts. Moving a row or changing a prop
keeps the deadline. Removing the row cancels its timer.

```contract
component App:
  state labels = ["AB", "CD"]
  view:
    list virtualized=true height=400 estimated-item-height=48:
      for label in labels key=label:
        Avatar(label=label)

component Avatar(label: string):
  state late = false
  task fallback mount:
    after(600, show)
  action show:
    late = true
  view:
    text (late ? label : "") height=48 testId=label
```

```contract-test
test "each avatar reveals its initials":
  clock +599
  expect text "AB" == ""
  clock +1
  expect text "AB" == "AB"
  expect text "CD" == "CD"
```

In a `column`, a virtualized list or a non-virtualized
`list listStyle="none":`, call `Avatar` directly in the loop. If a
non-virtualized list also has `reorderdrop`, wrap the call in a `column`,
`row` or `view` with a fixed `width` and `height` inside the loop.

The timer lives as long as the row's state. On native hosts, a virtualized
list can keep nearby rows mounted outside the visible area. Once it drops
a row, scrolling back starts a new timer. On the web, stateful rows keep
their timers while offscreen.

Use `when` to run a timer only while a condition holds or `key=` on the
task to restart it when a value changes. Tasks due together run in mount
order and share a presentation. One clock advance allows 4,096 fires.

On iOS, Android, macOS, Linux and Windows, a screen shown by `outlet` can
run a timer for each visit. Declare `state` on the screen and omit scheduling
options such as `wait=`. A child on that screen can do the same outside a
tab panel if it has its own state and no mutation or data resource.

On the web and tvOS, keep the timer and its state in the root. Pass values
and actions to the screen with `provide` and `inject`.

On every host, keep the task at the root and pass values and actions as
props in these cases.

- A row needs scheduling options, lacks local state or also owns a mutation
  or a data resource.
- The child is in an optional `match` arm outside a row or route screen.
- The child is in a tab panel on a route screen or inside another tab panel.
- A `for`, `if` or `match` surrounds the panel or the child in it, or the
  child in the panel or a component around it has a `key=`.

## Run an action in each row when a value changes

**Targets** Web, iOS, Android, macOS, Linux. The example also works on Windows.

`change(action)` waits for no delay. Each row runs it when it mounts and
after the task's key changes, in mount order. If the key changes again
before the action runs, the action runs once. Moving a row does not run it,
and a row that leaves with the change does not run it. The action cannot
write a value that its own key reads. On native hosts, a row that a virtualized list drops runs it again when
scrolling mounts the row afresh. On the web, stateful rows also run it
while offscreen.

```contract
component App:
  state names = ["Mail", "Notes"]
  state selected = "Mail"
  action pick(name: string):
    selected = name
  view:
    column gap=8:
      for name in names key=name:
        Tab(name=name, selected=selected, pick=pick)

component Tab(name: string, selected: string, pick: action(string)):
  state visits = 0
  task follow key=selected:
    change(count)
  action count:
    visits = selected == name ? visits + 1 : visits
  action open:
    pick(name)
  view:
    button press=open testId=name:
      text `${name}: ${visits}` testId=`${name}-visits`
```

```contract-test
test "each row counts its own visits":
  clock +1
  expect text "Mail-visits" == "Mail: 1"
  expect text "Notes-visits" == "Notes: 0"
  tap "Notes"
  clock +1
  expect text "Mail-visits" == "Mail: 1"
  expect text "Notes-visits" == "Notes: 1"
```
