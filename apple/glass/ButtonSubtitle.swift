import UIKit

@_cdecl("exact_uikit_scales_small_subtitles")
func scalesSmallSubtitles() -> Bool {
  if #available(iOS 27, *) { return true }
  return false
}

/// What the signature of a button's face does not hold for a button with two lines.
private struct ButtonSubtitle: Hashable {
  let text: [UInt8]
  let font: UIFont?
  let inks: [[UInt32]]
}

/// UIKit chooses the subtitle's font and its distance from the title
/// (https://developer.apple.com/documentation/uikit/uibutton/configuration-swift.struct/subtitle).
/// A size, a weight or a colour that the text has itself replaces UIKit's.
@MainActor func buttonSubtitle(
  _ view: SessionView, _ scene: Snapshot, _ id: UInt32, _ ids: [UInt32], _ face: ButtonFaceOverride?
) -> (title: String, sharesInk: Bool, key: AnyHashable, show: ButtonSubtitleShow)? {
  // The scene places the image of a button in a column above or below its texts.
  guard let face, face.imagePlacement == 3 || face.imagePlacement == 4 else { return nil }
  let lines = ids.map { scene.buttonCaption([$0]) }.filter { $0.first != nil }
  guard lines.count == 2, let node = lines[1].first else { return nil }
  let text = lines[1].title
  let small = 1...2 ~= face.controlSize
  let plain: UIFont =
    small && !scalesSmallSubtitles()
    ? .systemFont(ofSize: 12)
    : .preferredFont(
      forTextStyle: small ? .caption1 : .footnote, compatibleWith: limitedTraits(view, id))
  #if TEXT_STYLES
    let styled = view.styledFont(node, plain)
  #else
    let styled = plain
  #endif
  let font = scene.font(node) != nil ? view.platformFont(node) : styled == plain ? nil : styled
  let rows = lines.map { platformCaption(view, scene, scene.buttonTitleInk($0.first, button: id)) }
  let inks = rows.map { row in row.map { [$0.light, $0.dark] } ?? [] }
  let colours = rows.map { row in row.map { view.packedControlColour($0.light, $0.dark) } }
  let sharesInk = inks[0] == inks[1]
  return (
    lines[0].title, sharesInk,
    ButtonSubtitle(text: Array(text.utf8), font: font, inks: sharesInk ? [] : inks),
    { config, button, disabledStyled in
      config.subtitle = text
      // UIKit dims a disabled button, unless the app styles that state.
      let paint = { [weak button] (line: inout AttributeContainer, colour: UIColor?) in
        guard !sharesInk, let colour, disabledStyled || button?.isEnabled != false else { return }
        line.uiKit.foregroundColor = colour
      }
      let title = config.titleTextAttributesTransformer
      if !sharesInk {
        config.titleTextAttributesTransformer = .init { incoming in
          var line = title?(incoming) ?? incoming
          paint(&line, colours[0])
          return line
        }
      }
      config.subtitleTextAttributesTransformer = .init { incoming in
        var line = incoming
        if let font { line.uiKit.font = font }
        if disabledStyled, let ink = title?(incoming).uiKit.foregroundColor {
          line.uiKit.foregroundColor = ink
        }
        paint(&line, colours[1])
        return line
      }
    }
  )
}
