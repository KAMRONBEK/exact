@MainActor private func macClearToolbarTitle(_ host: SessionView, _ scene: Snapshot) -> String {
  // The scene can already carry the sheet's title before AppKit attaches its window.
  if host.routeSheets.front != nil || host.routeSheets.transitioning,
    let window = host.window, objc_getAssociatedObject(window, WindowBarAppearance.key) != nil,
    let page = host.routeRoots.toolbarRoutes.first,
    scene.entries.contains(where: { $0.modal_group != 0 && $0.node != page })
  {
    return stringBytes { exact_mac_presenter_title(scene.raw, page, $0) }
  }
  return stringBytes { exact_snapshot_title(scene.raw, $0) }
}
