package exact.android

/** Whether the app has a virtualized list that runs horizontally (LLP 1070 H6). */
internal const val LIST_STRIP = true

/** Core reports each virtualized list along its own axis. */
internal val SceneNode.placesAcross: Boolean get() = reportsScrollX

/** Where a list draws its rows along x while a gesture holds back their placement. */
internal fun SceneState.shownScrollX(node: SceneNode) =
    if (node.placesAcross) placements.shown(this, node, node.scrollX) else node.scrollX

/** The axis along which a scroll of this node holds back the placement of its rows. */
internal fun SceneState.placementAxis(id: Int) =
    if (nodes[id]?.placesAcross == true) ExactCanvasView.SCROLL_AXIS_X else ExactCanvasView.SCROLL_AXIS_Y
