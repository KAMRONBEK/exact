# Kept operations

This machine decides what becomes of a write that must outlive an interruption (LLP 1283.000 D4). It performs no I/O: `step(input, random)` takes what happened and gives what to do, in order. `operations()` gives what the app reads. `src/lib.rs` has the inputs, the effects and the record.

Native hosts run `exact-kept`, and web pages run `web/src/kept.js`. The two are written separately from the rules below, and a test gives both the same random inputs and compares every effect.

## What an adapter does

- It runs one machine for each mutation and owner, over that owner's records for that mutation. The machine keeps this owner for life. Its `Owner` input says whether a window with that owner is present; absence uses a different owner. A lock on the folder keeps out another process.
- In a browser each tab can have its own sign-in and its own release, so the lock is a Web Lock for each mutation and owner. The tab in which the person acts takes the lock from another, which may not even run. A number in the store, raised by each launch and read in each later change, refuses what the earlier holder still writes.
- An id is unique, and is the key of its record. `Launch` comes first, with every record, when the whole store has been read and what was read survives a loss of power (a folder is synced first). A store or a record that cannot be read is not an empty one: until it can, there is no `Launch`, and a `send` fails with `storage`.
- It leaves alone the record of a mutation that the app does not have, and the one that `Unreadable` names: another version may know it. A new text of the record must be one that the release before can read. Otherwise an order that waits is invisible after a rollback, and is sent after the next update.
- It answers each `Save` and `Remove` with one `Stored`. `succeeded` means that the change survives a loss of power: the file and its folder are synced, or an IndexedDB transaction with `durability: "strict"` is complete. Otherwise a launch may read the old record or the new one. The removal of a file that is not there syncs the folder too. If no change of an id can have reached the disk, as after a transaction that aborted or a file that was never renamed, its `Remove` succeeds at once. Otherwise a person whose device can save nothing would never hear it.
- It answers each `Start` with one `Ended`, unless a `Cancel` came first. A source without a `timeout` gets one of 60 s: no deadline counts while a call is under way. A call carries the credentials of its record's owner, or it does not leave. `Owner` comes before the first request with other credentials.
- After `Tell`, it runs the app's turn, gives what the app did in it (`Send`, `Forget`), then `Told`, and then an `Owner` that the turn itself changed. If the owner changes before that turn, the turn does not run, and there is no `Told`: the machine tells it again when that person is back.
- If the app cannot read an answer, because an update changed its type, it reads the operation as `Lost`, with its id. The record keeps the answer.
- Without `queue`, the `send` of an app that still reads `pending` does nothing, also between a `Tell` and its turn.
- It has one timer, which each `Wake` sets again. The timer counts elapsed time, so that a clock that is set back does not delay it, and at most a day. `Time` follows when it fires, and when the device wakes up.
- `random` is from 0 to 1. Times are wall time in milliseconds.

The status of an answer decides its end. The body counts only for a 2xx:

| The call ended with | `End` |
|---|---|
| Proof that no server has it | `Unsent` |
| 2xx to a request, or a value from the closing call | `Answer` |
| No value (`none`) from the closing call | `None` |
| 4xx, except those below | `Refused` |
| No answer, a timeout, 3xx, 408, 409, 425, 429, 5xx, or a 2xx that is cut, too large or does not fit its type | `Lost` |

## The rules

A **key** is a mutation with an owner. `place` orders the operations; a `Send` gets the highest place plus one. Counters stay at their highest value.

**On disk.** A launch may read the last change that succeeded, or any that failed since. An operation is on disk if each of these is a record, and *surely* has a property if each has it. The disk is clean if none of these is a record and no storage work is under way. A *first save* is one while none of these is a record.

After each input, the machine goes once through all operations by place and does the following for each, in this order. The last effect is `Wake`.

1. **Mark.** If storage has answered the save of a mark: the request starts if the disk surely has `may_have` and the operation is neither blocked, being removed nor expired, and its owner is present. Otherwise the mark is taken back.
2. **Deadlines**, unless a call or a mark is under way. In `Send` and expired, unless its first save is under way: it stops if `may_have`, and else fails with `offline`. Then, in `Closing` when the latest time reached `close_until`, also when it has just stopped: `Lost`.
3. **Replace.** A seen `Failed` operation is removed. A seen `Done` or `Lost` one is removed when a later one of its key that is not being removed is on disk. A removal cancels the call. The machine drops an operation that is being removed when the disk is clean of it.
4. **Tell**, if the owner is present, the operation is not being removed, and its end was neither told nor `seen`.
   - `Done` and `Lost` are told when a save of that phase has ended, well or not, or the disk surely has that phase. `Lost` also waits for the end of a call, whose answer may still come.
   - `Failed` is told when neither the disk nor a save under way can have a record in another phase.
5. **Call**, if the owner is present, the operation is not being removed, no call is under way, and `due` has come. In `Closing`, the closing call starts. In `Send`, if the operation is on disk, not blocked and not marked:
   - A repeat (`may_have`) adds an attempt and starts. It does not wait for the save.
   - A first attempt waits until no storage work is under way and `retry` has come. It adds an attempt and sets `may_have`: this is the mark, and the request starts after its save. If the disk surely has `may_have` already, it starts at once.
6. **Store**, if no storage work is under way and `retry` has come: `Remove` if the operation is being removed or needs no record, and else `Save`, unless the disk surely has just that. A first save waits while an earlier operation of the key is being removed and the disk is not clean of it: otherwise a launch could send both.

**Blocked.** Another operation of the key has a mark or a request under way. Or an earlier one is not `Done`, and either it is open (`Send` or `Closing`) and not being removed, or the disk or a save under way can have an open record of it.

**Expired.** The latest time that the operation has seen, which starts at its `since`, reached `send_until`. If the clock ever shows more than 60 s before `since`, the latest time becomes at least `send_until`.

**Stop.** The phase becomes `Closing`, or `Lost` without a closing request. The request is never sent again.

**A new phase.** No save of it has ended, `due`, `retry` and `entered` are now, and its calls count from zero. A failure keeps the server's earlier refusal, if there is one, instead of its own code.

**Ends.**

| | Request, no earlier attempt | Request, one may have arrived | Closing call |
|---|---|---|---|
| `Answer` | `Done` | `Done` | `Done` |
| `Unsent` | `may_have` is cleared. If it has stopped, it fails with `closed` | — | — |
| `Refused` | The refusal is kept, `may_have` is cleared, and it fails | The refusal is kept. In `Send`, it stops | — |
| `None` | — | — | It fails with `closed` |
| `Lost` | — | — | — |

After an end that leaves the operation in the phase to which the call belongs, `due` is now plus the delay for the number of such ends.

**Delay** for the n-th time: 1 s doubling to 30 s, half of it times `random`, rounded down, plus the other half. When the clock goes back, `due` and `retry` come at most 30 s after now, and `entered` is at most now.

**Storage that fails.** `retry` is now plus the delay for the number of failures in a row; a success sets both back. If a first save fails and the operation is in `Send`, it fails with `storage` and needs no record. If the save of a `Failed` record fails and the owner is present, it needs no record either, and `retry` is now. That lasts until a removal fails or a save succeeds. It holds while the owner is present; while the owner is absent, the record is saved, so that a later launch can tell the failure.

**`Send`** does nothing if the owner is another one, the id is known, or, without `queue`, an operation of the key that is not being removed has not been told its end. If the request and the closing request have more than `LIMIT` bytes, or the owner cannot be written as UTF-8, it only tells the app a failure with `storage`. Otherwise the operation is due now.

**`Forget`** goes through the operations of the mutation and the present owner.
- In `Send`: a mark is taken back. With `may_have`, it stops, and its end is told. Otherwise it is removed.
- In `Closing`: it is removed if `entered` is at least 10 s ago. A second tap on a cancel button must not abandon a request that a server may have.
- Ended: it is removed if `seen`. If its end was told but the turn is not over, it is hidden from the app, and removed at `Told`. If its end was not told, nothing happens: it is told first.

**`Told`** sets `seen` if the end was told.

**`Owner`**, if it is another one: what is not `seen` counts as not told and not hidden, and `entered` is now, for every operation.

**What the app reads.** The present owner's operations that are neither hidden nor being removed. In `Send`: `Sending` until it is on disk and during a mark or a call without an earlier attempt, and else `Checking` with `may_have` and `Waiting` without. `Closing` is itself. An end is read once it is told or `seen`; until then the state stays as it was, which is `Checking` when a launch finds an end.

**`Wake`** is the earliest of these times over all operations. It is given when it changes, and after each `Time`, if there is such a time.
- `retry`, if rule 6 has something to store and only waits for that time.
- `send_until` or `close_until` of an open operation that is not being removed and has no call, mark or first save under way.
- `due` of such an operation if its owner is present and, in `Send`, it is on disk and not blocked. A first attempt also waits for the storage work, and for `retry`.

`Launch` begins again: every operation is due now, `entered` is now, and what was not `seen` is told.
