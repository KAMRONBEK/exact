import ExactAppModules
import MapKit

import enum ExactModules.ModuleCallError

@main struct Viewport {
  @MainActor static func main() throws {
    let world = MKMapRect.world
    let width = world.size.width
    func visible(
      _ rect: MKMapRect, _ size: CGSize = CGSize(width: 512, height: 256),
      latitude: Double = 0, longitude: Double = 0
    ) -> MapRegion? {
      MapRegion.visible(
        center: CLLocationCoordinate2D(latitude: latitude, longitude: longitude),
        rect: rect, size: size)
    }

    let full = visible(world)!
    precondition(full.bounds.west == -180 && full.bounds.east == 180 && full.zoom == 0)
    let phone = visible(world, CGSize(width: 390, height: 320))!
    var regions = [MapRegion]()
    let map = MapInstance(
      events: ExactNativeEvents(
        emit: { _, text in
          struct Event: Decodable { let args: [MapRegion] }
          regions += try! JSONDecoder().decode(Event.self, from: Data(text.utf8)).args
        }, onIntrinsicSize: { _ in }))
    try map.update(.init(center: phone.center, zoom: phone.zoom, cameraPaddingBottom: nil))
    precondition(phone.zoom == 0 && phone.bounds == full.bounds)
    let close = visible(MKMapRect(x: 0, y: 0, width: 1, height: 1))!
    precondition(close.zoom == 22)
    for zoom in [-1.0, 23.0] {
      try map.update(.init(center: phone.center, zoom: zoom, cameraPaddingBottom: nil))
    }

    // Two moves in a row: the app's answer to the first arrives after the second.
    map.view.frame = CGRect(x: 0, y: 0, width: 320, height: 300)
    map.view.layoutSubtreeIfNeeded()
    let camera = map.view.subviews.compactMap { $0 as? MKMapView }.first!
    func move(_ longitude: Double) -> MapRegion {
      let point = MKMapPoint(CLLocationCoordinate2D(latitude: 10, longitude: longitude))
      let side = width / 16
      camera.setVisibleMapRect(
        MKMapRect(x: point.x - side / 2, y: point.y - side / 2, width: side, height: side),
        animated: false)
      return MapRegion.visible(
        center: camera.centerCoordinate, rect: camera.visibleMapRect, size: camera.bounds.size)!
    }
    let first = move(20)
    let second = move(40)
    try map.update(.init(center: first.center, zoom: first.zoom, cameraPaddingBottom: nil))
    precondition(camera.centerCoordinate.longitude == second.center.longitude)
    try map.update(.init(center: second.center, zoom: second.zoom, cameraPaddingBottom: nil))
    precondition(camera.centerCoordinate.longitude == second.center.longitude)
    try map.update(
      .init(
        center: MapCenter(latitude: 10, longitude: 60), zoom: second.zoom, cameraPaddingBottom: nil)
    )
    precondition(abs(camera.centerCoordinate.longitude - 60) < 0.001)

    // A store card can open after a pan, before the app echoes the new camera.
    _ = NSApplication.shared
    let window = NSWindow(
      contentRect: map.view.frame, styleMask: .borderless, backing: .buffered, defer: false)
    window.contentView = map.view
    map.view.layoutSubtreeIfNeeded()
    let panned = move(65)
    let anchor = camera.centerCoordinate
    let scale = camera.visibleMapRect.size.width / camera.bounds.width
    func check(_ inset: CGFloat) {
      map.view.layoutSubtreeIfNeeded()
      precondition(camera.frame == map.view.bounds)
      let frame = camera.safeAreaRect
      let displayed = MapRegion.visible(
        center: camera.centerCoordinate, rect: camera.visibleMapRect, size: frame.size)
      precondition(regions.last == displayed)
      precondition(camera.safeAreaInsets.bottom == inset)
      let point = camera.convert(anchor, toPointTo: camera)
      precondition(abs(point.x - frame.midX) < 0.1 && abs(point.y - frame.midY) < 0.1)
      precondition(abs(camera.visibleMapRect.size.width / scale - frame.width) < 0.1)
      precondition(abs(camera.visibleMapRect.size.height / scale - frame.height) < 0.1)
    }
    let props = ["center": #"{"latitude":10,"longitude":60}"#, "zoom": String(second.zoom)]
    func pad(_ value: String) throws {
      var padded = props
      padded["cameraPaddingBottom"] = value
      try map.setProps(padded)
    }
    let before = regions.count
    try pad("88")
    check(88)
    try pad("88")
    precondition(regions.count == before + 1)
    do {
      try pad("-1")
      preconditionFailure("Negative padding was accepted")
    } catch ModuleCallError.invalidArgument(field: "cameraPaddingBottom", detail: _) {
      // The provider rejects the edit before the mount handles the failure.
      check(88)
    }
    map.view.additionalSafeAreaInsets = NSEdgeInsets(top: 19, left: 44, bottom: 34, right: 20)
    check(122)
    precondition(camera.safeAreaRect.width == 256 && camera.safeAreaRect.minY == 19)
    map.view.frame.size.height = 360
    check(122)
    try map.setProps(props)
    check(34)
    map.view.additionalSafeAreaInsets = NSEdgeInsets()
    check(0)
    precondition(abs(camera.centerCoordinate.longitude - panned.center.longitude) < 0.001)

    func setBottomInset(_ inset: CGFloat) {
      map.view.additionalSafeAreaInsets.bottom = inset
      map.view.layoutSubtreeIfNeeded()
    }
    // While the safe area covers the map, an echo can bring new padding
    // without replacing the move waiting for the next visible layout.
    let echo = regions.last!
    setBottomInset(map.view.bounds.height)
    try map.update(
      .init(
        center: MapCenter(latitude: 10, longitude: 75), zoom: 12,
        cameraPaddingBottom: nil))
    try map.update(.init(center: echo.center, zoom: echo.zoom, cameraPaddingBottom: 88))
    setBottomInset(0)
    precondition(abs(camera.centerCoordinate.longitude - 75) < 0.001)
    precondition(abs(regions.last!.zoom - 12) < 0.001 && camera.safeAreaInsets.bottom == 88)

    // A camera-only update back to the displayed region cancels a queued move.
    let current = regions.last!
    setBottomInset(map.view.bounds.height)
    let moveEast = MapInstance.Props(
      center: MapCenter(latitude: 10, longitude: 90), zoom: 13, cameraPaddingBottom: 88)
    try map.update(moveEast)
    try map.update(.init(center: current.center, zoom: current.zoom, cameraPaddingBottom: 88))
    setBottomInset(0)
    precondition(abs(camera.centerCoordinate.longitude - 75) < 0.001)
    precondition(abs(regions.last!.zoom - 12) < 0.001)

    // Insets can exceed the view's height while its container collapses.
    setBottomInset(map.view.bounds.height + 10)
    try map.update(moveEast)
    precondition(abs(camera.centerCoordinate.longitude - 75) < 0.001)
    setBottomInset(0)
    precondition(abs(camera.centerCoordinate.longitude - 90) < 0.001)
    precondition(abs(regions.last!.zoom - 13) < 0.001)

    window.contentView = nil
    map.destroy()
    map.view.layoutSubtreeIfNeeded()
    map.view.additionalSafeAreaInsets.bottom = 34
    precondition(!map.view.needsLayout)

    let half = MKMapRect(x: width / 2, y: 0, width: width / 2, height: width)
    let edge = visible(half)!
    precondition(edge.bounds.west == 0 && edge.bounds.east == 180)
    let crossing = visible(half.offsetBy(dx: width / 4, dy: 0))!
    precondition(crossing.bounds.west == 90 && crossing.bounds.east == -90)
    precondition(visible(world, .zero) == nil)
    precondition(visible(.null) == nil)
    precondition(visible(MKMapRect(x: 0, y: 0, width: 0, height: width)) == nil)
    precondition(visible(world, CGSize(width: CGFloat.greatestFiniteMagnitude, height: 1)) == nil)
    precondition(visible(world, latitude: .nan) == nil)
    precondition(visible(world, longitude: .infinity) == nil)
    let pole = visible(world, latitude: 90.01, longitude: -180.01)!
    precondition(pole.center.latitude == 90 && pole.center.longitude == -180)
  }
}
