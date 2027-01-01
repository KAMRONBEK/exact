@MainActor private func macPresenterTitle(_ host: SessionView, _ scene: Snapshot) -> String {
  // The scene can already carry the sheet's title before AppKit attaches its window.
  if host.routeSheets.front != nil || host.routeSheets.transitioning,
    let page = host.routeRoots.toolbarRoutes.first,
    scene.entries.contains(where: { $0.modal_group != 0 && $0.node != page })
  {
    return stringBytes { exact_mac_presenter_title(scene.raw, page, $0) }
  }
  return stringBytes { exact_snapshot_title(scene.raw, $0) }
}
