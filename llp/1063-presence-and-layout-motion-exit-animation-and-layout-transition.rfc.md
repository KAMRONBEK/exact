# LLP 1063: Presence and layout motion: `exit-animation` and `layout-transition`

**Type:** RFC
**Status:** Stub; public text pending

It adds two style rows: `exit-animation`, which lets a removed node animate out before it is forgotten, and `layout-transition`, which animates boxes from their old layout position to their new one instead of jumping.

The section below is its public text so far. Cite the rest by number, and do not rely on content it does not yet have.

## D4. An element that returns during its exit

Removing an element ends its state. When the same `if` or key brings it back during its exit, the update that mounts the new view also ends the leaving one. This keeps one copy on screen. The new view takes the departing view's current opacity, transforms and any other properties the exit animates.

- An entrance that plays once in the normal direction starts those properties at the values the departing view showed. Of several entrances of one property, the last in effect at the turn does so, as in CSS. If all of them wait without a fill, the first to start does, and the values hold until then. Other properties keep their authored keyframes and fill.
- Each remaining property returns to the new view's value with the easing of its own exit animation. It takes the time that animation has played, up to one iteration. A delay counts when a backwards fill holds an explicit first frame. As with a [reversed CSS transition](https://www.w3.org/TR/css-transitions-1/#reversing), a change that has gone a short way comes back quickly.
- If the element leaves again on its way back, an exit without an explicit first frame starts from the displayed value. Time still to go counts toward the next return.

An exit that nothing interrupts is unchanged. The web host implements the full return.

A native exit has an address made from its declaration and the enclosing occurrence path, including typed keys and their duplicate numbers. A presenter compares the bytes only within one session and under the same surviving parent. A node number can be reused for a different element. The engine writes the address after the exit tracks in EXKA. A host that reads the engine directly can ask for the address while the mount is live. An app without exits keeps no address table.

On Android the canvas matches a new mount that still declares an exit under the surviving parent. When a list removes the item around a row, its parent identifies the list and the row owns the picture and its transforms. The canvas removes the picture and applies its sampled opacity, translation, scale and rotation to the live box in the same update. A forward entrance takes each shared property from there to its next stop in the time left. Fields, media, accessibility bounds and touch targets follow the returning box on each frame. During a back preview the preview controls the editor’s pivot. A drag keeps control of its timeline, so the return approaches the live sample as the drag moves. The exit player owns these tracks until they finish, the mount leaves or the canvas closes.

On iOS a returning element that still declares an exit takes over the picture in the same update. Labels, boxes and paint layers can draw on the departing layer itself. UIKit samples the presentation layer for opacity, background color, translation, scale and rotation. An entrance starts from the sampled values by the rules above. `transform` lists and entrances driven by a timeline start from their first keyframe. If another exit combines properties that were returning separately, each keeps its own remaining time. When Core Animation has yet to present a frame, the host samples the exit tracks at the elapsed time on the session clock. The interrupted exit reports cancellation.

On Linux and Windows the motion engine turns the exit around (`Engine::turn_exit`), so the GTK window and the hosts that paint their own frames share one rule. It samples every property of the exit and the `transform` list. The entrance follows the rule of iOS, except that a `transform` list starts from the sampled one too. An entrance that has a session start time or follows a drag keeps its own keyframes. The return belongs to the new element, so a restated style row neither restarts nor drops it. An animation that the row starts during the return covers it. An exit starts from what a finite entrance shows, and the properties that only the entrance animates play on. Animations of an element that leaves and returns between two frames go on as if it had stayed (`Engine::stay`). An exit that is over when the element returns has ended, and the element enters afresh. The interrupted exit reports cancellation.

On macOS the returning view replaces the picture when it still declares an exit under the same surviving parent. AppKit takes background colour, opacity, translation, scale and rotation from the departing layer. Each property follows the entrance and timing rules above. A transform list and an entrance with a timeline or an explicit start time keep their authored keyframes. The motion results window compares the two presentation layers at the turn.
