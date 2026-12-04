surfaces: ios
agent: Claude Code (Fable 5.2)
task: Give the fixture a container that holds two tab bar controllers.

### Rough

- The test hid each controller's sidebar and UIKit showed it again. The container gave each controller its half of the screen at its first layout, and a tab bar controller that becomes wider than it is tall shows its sidebar (iPadOS 26.5, 27.2). Setting the frames in `viewDidLoad` keeps what the test asked for. It cost one failed run and a probe, about 15 minutes; the failure named no cause.

### Lean in

- The `tabContainer` hatch took a container that holds tab bar controllers as children with no change in Exact: each tab's stack went into the controller the container chose.
- `EXACT_FIXTURE_CONTAINER` is read when the hatch runs, so one test drives two containers in one process.

### Needed

- none

### Checkpoints

- iOS build: smooth
- driving the app: rough; see Rough. `TabsIOSTests.testClockSettleWaitsForATabListReplacedInTheAppsContainer` passes with `tab-bar` and `tab-bars` on iPadOS 26.5 and 27.2 simulators.
