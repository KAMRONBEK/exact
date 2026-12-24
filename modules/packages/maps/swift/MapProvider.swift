import ExactAppModules
import MapKit

import enum ExactModules.ModuleCallError

private func clampedZoom(_ zoom: Double) -> Double {
  min(22, max(0, zoom))
}

final class ExactMapsModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [MapInstance.tag: MapInstance.factory { _, events in MapInstance(events: events) }]
  }
}

final class MapInstance: ExactMaps_Map {
  private let surface = MapSurface(frame: .zero)

  override var view: ExactNativeView { surface }

  override func update(_ props: Props) throws {
    let center = props.center
    guard (-90...90).contains(center.latitude), (-180...180).contains(center.longitude) else {
      throw ModuleCallError.invalidArgument(
        field: "center", detail: "Use degrees within latitude ±90 and longitude ±180.")
    }
    guard props.zoom.isFinite else {
      throw ModuleCallError.invalidArgument(field: "zoom", detail: "Use a finite zoom.")
    }
    let bottom = props.cameraPaddingBottom ?? 0
    guard bottom.isFinite, bottom >= 0 else {
      throw ModuleCallError.invalidArgument(
        field: "cameraPaddingBottom", detail: "Use a nonnegative distance in CSS pixels.")
    }
    surface.owner = self
    surface.request(center, zoom: clampedZoom(props.zoom), bottom: bottom)
  }

  override func destroy() {
    surface.owner = nil
    surface.map.delegate = nil
    #if os(macOS)
      surface.observation?.invalidate()
    #endif
  }
}

private final class MapSurface: ExactNativeView, MKMapViewDelegate {
  weak var owner: MapInstance?
  let map = MKMapView(frame: .zero)
  private var requested: (MapCenter, Double)?
  private var last: MapRegion?
  private var left: [(region: MapRegion, at: TimeInterval)] = []
  private var pending = false
  private var padding: CGFloat = 0
  private var viewport = CGRect.zero
  private var appliedPadding: CGFloat = 0

  func request(_ center: MapCenter, zoom: Double, bottom: CGFloat) {
    if requested?.0 != center || requested?.1 != zoom {
      let now = ProcessInfo.processInfo.systemUptime
      left.removeAll { now - $0.at > 1 }
      let current = last?.center == center && last?.zoom == zoom
      let echo = current || left.contains { $0.region.center == center && $0.region.zoom == zoom }
      // New padding may carry the displayed region back with it. A camera-only
      // return to that region cancels a move waiting for a visible viewport.
      if !pending || !echo || (current && padding == bottom) {
        requested = (center, zoom)
        pending = !echo
      }
    } else if padding == bottom {
      return
    }
    padding = bottom
    placeMap()
  }

  #if os(macOS)
    private(set) var observation: NSKeyValueObservation?

    override func layout() {
      super.layout()
      placeMap()
    }
  #else
    override func safeAreaInsetsDidChange() {
      super.safeAreaInsetsDidChange()
      setNeedsLayout()
    }

    override func layoutSubviews() {
      super.layoutSubviews()
      placeMap()
    }
  #endif

  private func placeMap() {
    guard owner != nil, let requested, !bounds.isEmpty else { return }
    let safe = safeAreaInsets
    let height = bounds.height - safe.top - safe.bottom
    let bottom = min(padding, max(0, height - 1))
    let visible = CGRect(
      x: safe.left, y: safe.top, width: bounds.width - safe.left - safe.right,
      height: height - bottom)
    guard visible.size.width > 0, visible.size.height > 0 else { return }
    guard pending || viewport != visible || map.frame != bounds || appliedPadding != bottom else {
      return
    }
    // Changing the margins changes MapKit's center before it moves the camera.
    // Keep a pan, even when the app has not sent its new coordinates back.
    var (center, zoom) = requested
    if !pending, let last { (center, zoom) = (last.center, last.zoom) }
    pending = true
    if map.superview == nil {
      map.isPitchEnabled = false
      map.isRotateEnabled = false
      #if os(macOS)
        observation = observe(\.safeAreaInsets) { view, _ in
          MainActor.assumeIsolated { view.needsLayout = true }
        }
      #else
        // UIKit can update the child's insets after this layout pass.
        // Use the surface's current insets for the margins and camera together.
        map.insetsLayoutMarginsFromSafeArea = false
      #endif
      map.delegate = self
      addSubview(map)
    }
    if map.frame != bounds { map.frame = bounds }
    #if os(macOS)
      map.additionalSafeAreaInsets.bottom = bottom
      map.layoutSubtreeIfNeeded()
    #else
      var margins = safe
      margins.bottom += bottom
      map.layoutMargins = margins
      map.layoutIfNeeded()
    #endif
    appliedPadding = bottom
    viewport = visible

    // MapLibre zoom zero spans the world in 512 logical points.
    let scale = MKMapRect.world.size.width / (512 * exp2(zoom))
    let width = visible.width * scale
    let rectHeight = visible.height * scale
    let point = MKMapPoint(
      CLLocationCoordinate2D(latitude: center.latitude, longitude: center.longitude))
    let rect = MKMapRect(
      x: point.x - width / 2, y: point.y - rectHeight / 2, width: width, height: rectHeight)
    map.setVisibleMapRect(rect, animated: false)
    pending = false
    // A resize can change the bounds without a camera delegate callback.
    reportRegion()
  }

  func mapView(_ mapView: MKMapView, regionDidChangeAnimated animated: Bool) {
    if !pending { reportRegion() }
  }

  private func reportRegion() {
    guard let owner,
      let region = MapRegion.visible(
        center: map.centerCoordinate, rect: map.visibleMapRect, size: viewport.size),
      region != last
    else { return }
    do {
      try owner.emitOnregionchange(region)
      if let last { left.append((last, ProcessInfo.processInfo.systemUptime)) }
      last = region
    } catch {
      NSLog("Cannot encode map region: %@", String(describing: error))
    }
  }
}

extension MapRegion {
  static func visible(center: CLLocationCoordinate2D, rect: MKMapRect, size: CGSize) -> MapRegion? {
    guard size.width > 0, size.height > 0, !rect.isEmpty,
      rect.minX.isFinite, rect.maxX.isFinite, rect.minY.isFinite, rect.maxY.isFinite,
      center.latitude.isFinite, center.longitude.isFinite
    else { return nil }
    let world = MKMapRect.world.size.width
    let zoom = log2(world * size.width / (512 * rect.size.width))
    guard zoom.isFinite else { return nil }
    func latitude(_ y: Double) -> Double {
      MKMapPoint(x: 0, y: min(world, max(0, y))).coordinate.latitude
    }
    func longitude(_ x: Double) -> Double {
      let fraction = x / world
      return (fraction - floor(fraction)) * 360 - 180
    }
    let full = rect.size.width >= world
    let east = longitude(rect.maxX)
    return MapRegion(
      center: MapCenter(
        latitude: min(90, max(-90, center.latitude)),
        longitude: min(180, max(-180, center.longitude))),
      zoom: clampedZoom(zoom),
      bounds: MapBounds(
        north: latitude(rect.minY), south: latitude(rect.maxY),
        east: full || east == -180 ? 180 : east,
        west: full ? -180 : longitude(rect.minX))
    )
  }
}
