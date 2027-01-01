// SwiftUI over one settled frame, for WidgetKit's archive (LLP 1126.000 D5).
import ImageIO
import SwiftUI
import WidgetKit

struct WidgetContent: View {
  let entry: WidgetEntry
  @Environment(\.widgetFamily) private var family
  @Environment(\.widgetRenderingMode) private var renderingMode
  @Environment(\.showsWidgetContainerBackground) private var showsBackground
  @Environment(\.widgetContentMargins) private var margins
  @Environment(\.dynamicTypeSize) private var textSize
  @Environment(\.colorScheme) private var scheme
  @Environment(\.displayScale) private var scale

  private var inline: Bool {
    #if os(macOS)
      false
    #else
      family == .accessoryInline
    #endif
  }

  var body: some View {
    if inline {
      content(entry.size)
    } else {
      GeometryReader { geometry in
        let across = geometry.size.width - margins.leading - margins.trailing
        let down = geometry.size.height - margins.top - margins.bottom
        content(CGSize(width: max(1, across), height: max(1, down)))
      }
    }
  }

  /// These families are one target: a tap anywhere opens their only link.
  private var small: Bool {
    #if os(watchOS)
      true
    #else
      ![.systemMedium, .systemLarge, .systemExtraLarge].contains(family)
    #endif
  }

  @ViewBuilder private func content(_ size: CGSize) -> some View {
    let drawn = entry.plan.flatMap { plan in
      do {
        return try widgetFrame(
          plan: plan, props: entry.props, choices: entry.choices, size: size, body: textSize.body,
          date: entry.date)
      } catch {
        NSLog("widget %@: %@", entry.kind, String(describing: error))
        return nil
      }
    }
    if let items = drawn {
      if inline {
        // The system draws this family as one line of its own text, with one picture before it.
        Label {
          items.compactMap(\.paragraph).reduce(Text(verbatim: "")) { line, paragraph in
            line + paragraph.spoken(from: entry.date)
          }
        } icon: {
          items.lazy.compactMap { $0.picture?.image($0.frame.size, scale) }.first
        }
        .widgetURL(items.lazy.compactMap(\.link).first)
      } else {
        ZStack(alignment: .topLeading) {
          ForEach(items) { WidgetItemView(item: $0, date: entry.date, container: true) }
          if !small {
            ForEach(items.filter { $0.link != nil }) { WidgetLink(item: $0) }
          }
        }
        .frame(width: size.width, height: size.height, alignment: .topLeading)
        .padding(margins)
        .background {
          if showsBackground && renderingMode == .fullColor {
            widgetSurface(items, scheme)
          }
        }
        .widgetURL(small ? items.lazy.compactMap(\.link).first : nil)
        .containerBackground(for: .widget) {
          widgetBackground(items, scheme)
        }
      }
    } else {
      Text(verbatim: entry.app).font(.headline).frame(maxWidth: .infinity, maxHeight: .infinity)
        .padding(inline ? EdgeInsets() : margins)
        .containerBackground(.background, for: .widget)
    }
  }
}

extension DynamicTypeSize {
  /// The size of a text without one.
  var body: CGFloat {
    #if os(macOS)
      NSFont.preferredFont(forTextStyle: .body).pointSize
    #elseif os(watchOS)
      UIFont.preferredFont(forTextStyle: .body).pointSize
    #else
      let traits = UITraitCollection(preferredContentSizeCategory: UIContentSizeCategory(self))
      return UIFont.preferredFont(forTextStyle: .body, compatibleWith: traits).pointSize
    #endif
  }
}

/// The background of the first box, which the system draws to the edge.
func ground(_ items: [WidgetItem], _ scheme: ColorScheme) -> Color? {
  guard let paint = items.first?.paint,
    (paint.background_light | paint.background_dark) & 255 != 0
  else { return nil }
  return colour(paint.background_light, paint.background_dark, scheme)
}

/// WidgetKit can shade the container behind the margins. Keep an opaque fill
/// continuous under the content without compositing translucent colors twice.
func widgetSurface(_ items: [WidgetItem], _ scheme: ColorScheme) -> Color? {
  guard let root = items.first, let paint = root.paint, root.gradient == nil else { return nil }
  let rgba = scheme == .dark ? paint.background_dark : paint.background_light
  return rgba & 255 == 255 ? ground(items, scheme) : nil
}

@ViewBuilder func widgetBackground(_ items: [WidgetItem], _ scheme: ColorScheme) -> some View {
  ZStack {
    if let ground = ground(items, scheme) {
      ground
    } else {
      Rectangle().fill(.background)
    }
    items.first?.gradient?.fill(scheme)
  }
}

private func colour(_ light: UInt32, _ dark: UInt32, _ scheme: ColorScheme) -> Color {
  let rgba = scheme == .dark ? dark : light
  return Color(
    .sRGB, red: Double(rgba >> 24 & 255) / 255, green: Double(rgba >> 16 & 255) / 255,
    blue: Double(rgba >> 8 & 255) / 255, opacity: Double(rgba & 255) / 255)
}

/// Copy the stops before the scene is released. Only boxes with a gradient keep ramps.
struct WidgetGradient: Sendable {
  let start, end: UnitPoint
  let light, dark: [Gradient.Stop]

  init(_ row: ExactSceneLinearGradient) {
    func stops(_ ramp: ExactSceneGradientRamp) -> [Gradient.Stop] {
      withUnsafeBytes(of: ramp.stops) { bytes in
        bytes.bindMemory(to: ExactSceneGradientStop.self).prefix(Int(ramp.count)).map {
          Gradient.Stop(color: colour($0.rgba, $0.rgba, .light), location: CGFloat($0.at))
        }
      }
    }
    start = UnitPoint(x: CGFloat(row.start_x), y: CGFloat(row.start_y))
    end = UnitPoint(x: CGFloat(row.end_x), y: CGFloat(row.end_y))
    light = stops(row.light)
    dark = stops(row.dark)
  }

  func fill(_ scheme: ColorScheme) -> LinearGradient {
    LinearGradient(stops: scheme == .dark ? dark : light, startPoint: start, endPoint: end)
  }
}

struct WidgetItemView: View {
  let item: WidgetItem
  let date: Date
  var container = false
  @Environment(\.colorScheme) private var scheme

  var body: some View {
    ZStack(alignment: .topLeading) {
      // The system draws the first box's background to the widget's edge.
      if let paint = item.paint {
        WidgetPaint(
          paint: paint, ground: !item.root, gradient: item.root && container ? nil : item.gradient)
      } else if !(item.root && container) {
        item.gradient?.fill(scheme)
      }
      if let picture = item.picture {
        WidgetPictureView(picture: picture, size: item.frame.size)
          .clipShape(WidgetOutline(radii: item.paint?.radii ?? []))
          .accessibilityLabel(Text(verbatim: item.name))
          .accessibilityHidden(item.hidden || item.name.isEmpty)
      }
      if let progress = item.progress {
        progress.draw(item)
          .tint(progress.accent.map { colour($0.light, $0.dark, scheme) })
          .accessibilityLabel(Text(verbatim: item.name))
          .accessibilityHidden(item.hidden)
          .frame(width: item.frame.width, height: item.frame.height)
      }
      if let paragraph = item.paragraph {
        WidgetParagraphView(paragraph: paragraph, size: item.frame.size, date: date)
          .widgetAccentable()
          .accessibilityElement(children: .ignore)
          .accessibilityLabel(
            item.name.isEmpty ? paragraph.spoken(from: date) : Text(verbatim: item.name)
          )
          .accessibilityAddTraits(item.heading ? .isHeader : [])
          .accessibilityHidden(item.hidden)
      }
    }
    .frame(width: item.frame.width, height: item.frame.height, alignment: .topLeading)
    .offset(x: item.frame.minX, y: item.frame.minY)
  }
}

private struct WidgetLink: View {
  let item: WidgetItem

  var body: some View {
    if let link = item.link {
      Link(destination: link) { Color.clear.contentShape(Rectangle()) }
        .accessibilityLabel(Text(verbatim: item.name))
        .accessibilityHidden(item.hidden || item.name.isEmpty)
        .frame(width: item.frame.width, height: item.frame.height)
        .offset(x: item.frame.minX, y: item.frame.minY)
    }
  }
}

private struct WidgetPictureView: View {
  let picture: WidgetPicture
  let size: CGSize
  @Environment(\.colorScheme) private var scheme
  @Environment(\.displayScale) private var scale

  var body: some View {
    Group {
      if picture.symbol {
        let font = WidgetFont(size: size.height, weight: picture.weight).resolved
        picture.image(size, scale)?.resizable().scaledToFit()
          .font(Font(font as CTFont)).foregroundStyle(ink)
      } else if let image = picture.image(size, scale)?.resizable() {
        // The compiler admits `fill`, which is also the default, `contain` and `cover`.
        switch picture.style?.fit ?? 0 {
        case 2: image.scaledToFit()
        case 3: image.scaledToFill()
        default: image
        }
      }
    }
    .frame(width: size.width, height: size.height)
  }

  private var ink: Color {
    guard let style = picture.style, style.tint == 1 else { return .primary }
    return colour(style.light, style.dark, scheme)
  }
}

extension WidgetPicture {
  /// The picture at the size of its box: the system gives the extension little memory.
  fileprivate func image(_ size: CGSize, _ scale: CGFloat) -> Image? {
    if symbol { return Image(systemName: source) }
    let parent = Bundle.main.bundleURL.deletingLastPathComponent().deletingLastPathComponent()
    #if os(macOS)
      let app = parent.appendingPathComponent("Resources")
    #else
      let app = parent
    #endif
    let file = app.appendingPathComponent(source)
    guard file.standardizedFileURL.path.hasPrefix(app.standardizedFileURL.path + "/assets/"),
      let source = CGImageSourceCreateWithURL(file as CFURL, nil),
      let facts = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
      let width = facts[kCGImagePropertyPixelWidth] as? CGFloat,
      let height = facts[kCGImagePropertyPixelHeight] as? CGFloat, width > 0, height > 0
    else { return nil }
    // From the fifth on, an orientation turns the picture on its side.
    let turned = facts[kCGImagePropertyOrientation] as? Int ?? 1 > 4
    let (across, down) = turned ? (height, width) : (width, height)
    let box = max(size.width / across, size.height / down) * scale
    let options =
      [
        kCGImageSourceCreateThumbnailFromImageAlways: true,
        kCGImageSourceCreateThumbnailWithTransform: true,
        kCGImageSourceThumbnailMaxPixelSize: max(1, max(width, height) * min(1, box)),
      ] as CFDictionary
    return CGImageSourceCreateThumbnailAtIndex(source, 0, options)
      .map { Image(decorative: $0, scale: scale) }
  }
}

extension WidgetParagraph {
  fileprivate func spoken(from date: Date) -> Text {
    switch time {
    case .relative(let instant): Text(instant, style: .relative)
    case .timer(let instant): Text(instant, style: .timer)
    case .countdown(let instant):
      Text(timerInterval: min(date, instant)...instant, countsDown: true)
    case nil: Text(verbatim: text)
    }
  }
}

private struct WidgetParagraphView: View {
  let paragraph: WidgetParagraph
  let size: CGSize
  let date: Date
  @Environment(\.colorScheme) private var scheme

  var body: some View {
    let font = paragraph.font.resolved
    let style = paragraph.style
    let height = style.flatMap { $0.line_height_set == 0 ? nil : CGFloat($0.line_height) }
    let lines = lines(font)
    // Only the last line of a clamp, or a time that grows, ends in an ellipsis.
    let clamped = style?.clamp ?? 0 > 0 || paragraph.time != nil
    VStack(alignment: .leading, spacing: 0) {
      ForEach(Array(lines.enumerated()), id: \.offset) { index, line in
        styled(line, font)
          .lineLimit(1)
          .multilineTextAlignment(textAlignment)
          .fixedSize(horizontal: !(clamped && index == lines.count - 1), vertical: false)
          .frame(width: size.width, height: height ?? font.lineHeight, alignment: alignment)
      }
    }
  }

  /// A time that the system keeps is one line in the box that the layout reserved.
  private func lines(_ font: WidgetPlatformFont) -> [Text] {
    if paragraph.time != nil { return [paragraph.spoken(from: date)] }
    let style = paragraph.style
    let lines = widgetLines(
      paragraph.text, font, spacing: CGFloat(style?.spacing ?? 0), width: size.width,
      clamp: Int(style?.clamp ?? 0),
      wraps: style?.whitespace ?? 0 == SceneKernelWhiteSpace.normal.rawValue)
    return lines.texts.map { Text(verbatim: $0) }
  }

  private func styled(_ line: Text, _ font: WidgetPlatformFont) -> Text {
    let decoration = paragraph.style?.decoration ?? 0
    return line.font(Font(font as CTFont))
      .foregroundColor(paragraph.colour.map { colour($0.light, $0.dark, scheme) } ?? .primary)
      .tracking(CGFloat(paragraph.style?.spacing ?? 0))
      .underline(decoration & 1 != 0)
      .strikethrough(decoration & 2 != 0)
  }

  /// A text that the system keeps fills its line, so it aligns itself.
  private var textAlignment: TextAlignment {
    switch alignment {
    case .center: .center
    case .trailing: .trailing
    default: .leading
    }
  }

  private var alignment: Alignment {
    // A paragraph without an alignment follows its direction.
    let style = paragraph.style
    let rtl = style?.direction == SceneKernelDirection.rtl.rawValue + 1
    let start: Alignment = rtl ? .trailing : .leading
    let end: Alignment = rtl ? .leading : .trailing
    guard let stored = style?.alignment, stored > 0 else { return start }
    switch SceneKernelTextAlign(rawValue: stored - 1) {
    case .center: return .center
    case .right: return .trailing
    case .left: return .leading
    case .end: return end
    default: return start
    }
  }
}

extension ExactScenePaint {
  var radii: [CGSize] {
    [
      CGSize(width: Double(top_left_x), height: Double(top_left_y)),
      CGSize(width: Double(top_right_x), height: Double(top_right_y)),
      CGSize(width: Double(bottom_right_x), height: Double(bottom_right_y)),
      CGSize(width: Double(bottom_left_x), height: Double(bottom_left_y)),
    ]
  }
}

/// The background and the border of a box.
private struct WidgetPaint: View {
  let paint: ExactScenePaint
  let ground: Bool
  let gradient: WidgetGradient?
  @Environment(\.colorScheme) private var scheme

  var body: some View {
    let radii = paint.radii
    WidgetOutline(radii: radii)
      .fill(ground ? colour(paint.background_light, paint.background_dark, scheme) : .clear)
      .overlay {
        if let gradient { WidgetOutline(radii: radii).fill(gradient.fill(scheme)) }
      }
      .overlay {
        // The compiler admits one border for all four sides.
        if paint.top > 0 {
          WidgetOutline(radii: radii, border: CGFloat(paint.top))
            .fill(colour(paint.top_light, paint.top_dark, scheme), style: FillStyle(eoFill: true))
        }
      }
  }
}

/// A box with elliptical corners, and with a border the ring inside its edge.
private struct WidgetOutline: Shape {
  let radii: [CGSize]
  var border: CGFloat = 0

  func path(in rect: CGRect) -> Path {
    guard !radii.isEmpty else { return Path(rect) }
    let across = max(radii[0].width + radii[1].width, radii[3].width + radii[2].width)
    let down = max(radii[0].height + radii[3].height, radii[1].height + radii[2].height)
    let scale = min(1, across > 0 ? rect.width / across : 1, down > 0 ? rect.height / down : 1)
    let fitted = radii.map { CGSize(width: $0.width * scale, height: $0.height * scale) }
    var path = Path()
    add(rect, fitted, to: &path)
    let inner = rect.insetBy(dx: border, dy: border)
    if border > 0, !inner.isEmpty {
      let corners = fitted.map {
        CGSize(width: max(0, $0.width - border), height: max(0, $0.height - border))
      }
      add(inner, corners, to: &path)
    }
    return path
  }

  private func add(_ rect: CGRect, _ radii: [CGSize], to path: inout Path) {
    let corners = [
      CGPoint(x: rect.minX, y: rect.minY), CGPoint(x: rect.maxX, y: rect.minY),
      CGPoint(x: rect.maxX, y: rect.maxY), CGPoint(x: rect.minX, y: rect.maxY),
    ]
    // The distance of a control point from the corner, for a quarter of an ellipse.
    let bend = 1 - 0.552_284_75
    for (index, corner) in corners.enumerated() {
      let radius = radii[index]
      let x = (index == 0 || index == 3 ? 1 : -1) * radius.width
      let y = (index < 2 ? 1 : -1) * radius.height
      let beside = CGPoint(x: corner.x + x, y: corner.y)
      let below = CGPoint(x: corner.x, y: corner.y + y)
      let besideControl = CGPoint(x: corner.x + x * bend, y: corner.y)
      let belowControl = CGPoint(x: corner.x, y: corner.y + y * bend)
      let enters = index % 2 == 0 ? below : beside
      if index == 0 { path.move(to: enters) } else { path.addLine(to: enters) }
      if index % 2 == 0 {
        path.addCurve(to: beside, control1: belowControl, control2: besideControl)
      } else {
        path.addCurve(to: below, control1: besideControl, control2: belowControl)
      }
    }
    path.closeSubpath()
  }
}
