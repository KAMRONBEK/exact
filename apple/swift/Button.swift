import UIKit

/// Puts the subtitle on a configuration that already holds the title. The flag says that the app
/// styles the disabled button itself.
typealias ButtonSubtitleShow = @MainActor (inout UIButton.Configuration, UIButton, Bool) -> Void
/// Makes a finished configuration draw its texts in the colours that the app wrote.
typealias ButtonInkKeep = @MainActor (inout UIButton.Configuration) -> Void

@inline(__always) private func buttonClipContains(_: some UIButton, _: CGPoint) -> Bool { true }
@inline(__always) private func clearButtonClip(_: some UIButton) {}

final class SceneButton: SceneButtonBase {
  weak var host: SessionView?
  var slop = UIEdgeInsets.zero
  #if IMAGES
    var symbolImage: UIImage?
    var symbolKey: AnyHashable?
    var symbolTint: UIColor?
    /// The symbol draws colours of its own, such as a palette.
    var symbolPainted = false
    var symbolConfig: UIImage.SymbolConfiguration?
    var reportedFace:
      (node: UInt32, generation: UInt32, source: String, width: Float, height: Float)?
    override func didMoveToWindow() {
      super.didMoveToWindow()
      if window != nil, let host {
        let id = UInt32(clamping: tag)
        if host.views[id] === self { host.reportButtonFace(id, self) }
      }
    }
    // UIKit does not tell the image view the direction, so a chevron would point the wrong way.
    override func layoutSubviews() {
      super.layoutSubviews()
      guard symbolImage != nil, let view = imageView else { return }
      if view.semanticContentAttribute != semanticContentAttribute {
        view.semanticContentAttribute = semanticContentAttribute
      }
    }
  #endif
  var faceSignature: ButtonFaceSignature?
  override func tintColorDidChange() {
    super.tintColorDidChange()
    if configuration != nil {
      setNeedsUpdateConfiguration()
      refreshButtonInk(self)
    }
  }
  override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
    bounds.inset(by: slop).contains(point) && buttonClipContains(self, point)
  }
}

extension SessionView {
  func resetRecycledButton(_ view: UIView) {
    guard let button = view as? SceneButton else { return }
    applyButtonRole(button, nil)
    button.slop = .zero
    clearButtonClip(button)
    #if IMAGES
      button.symbolImage = nil
      button.symbolKey = nil
      button.symbolTint = nil
      button.symbolPainted = false
      button.symbolConfig = nil
      button.reportedFace = nil
    #endif
    button.faceSignature = nil
    button.resetSceneConfiguration()
  }

  func refreshButtonAppearance() {
    for (id, view) in views where view is SceneButton { controlFace(id) }
  }

  func buttonFace(
    _ id: UInt32, symbolUpdate: ((Snapshot, inout [UInt32], SceneButton) -> Bool)? = nil
  ) {
    guard let snapshot = snapshot, let button = views[id] as? SceneButton else { return }
    var ids = snapshot.subtree([id])
    // Resolve the symbol before the title so the two fonts stay independent.
    let replace = buttonReplacement(self, snapshot, button)
    defer { replace?() }
    _ = symbolUpdate?(snapshot, &ids, button)
    let slop: ExactSceneSlop? = snapshot.row(id, .slop)
    button.slop = slop.map { negatedEdgeInsets($0.top, $0.left, $0.bottom, $0.right) } ?? .zero
    let (node, face) = (snapshot.node(id), sceneButtonFace(snapshot, id))
    let (style, size) = (face?.style ?? 0, face?.controlSize ?? 0)
    let caption = snapshot.buttonCaption(ids)
    let subtitle = buttonSubtitle(self, snapshot, id, ids, face)
    let title = subtitle?.title ?? (caption.first != nil ? caption.title : nil)
    let titleNode = caption.first ?? id
    let traits = limitedTraits(self, id)
    let explicitFont =
      snapshot.font(titleNode) != nil ? measuredTitleFont(platformFont(titleNode), traits) : nil
    // Two lines of different colours paint themselves over the colour of the button.
    let inkNode = subtitle?.sharesInk == false ? nil : caption.first
    let ink = platformCaption(self, snapshot, snapshot.buttonTitleInk(inkNode, button: id))
    let inkKey = ink.map { (UInt64($0.light) << 32) | UInt64($0.dark) }
    #if VISUAL_STYLE
      let disabledStyled =
        (node?.flags ?? 0) & SceneFlag.disabled != 0
        && (snapshot.row(id, .effect) as ExactSceneEffect?)?.disabled_styled == 1
    #else
      let disabledStyled = false
    #endif
    #if ACCESSIBILITY
      let role = snapshot.role(id)
      let isSelected = (role.access?.traits ?? role.traits(for: SceneKind.button.rawValue))
        .union(stateTraits(accessState(id))).contains(.selected)
    #else
      let isSelected = button.isSelected
    #endif
    let isRtl = (node?.flags ?? 0) & SceneFlag.layoutRtl != 0
    let hasInk = ink != nil || subtitle?.sharesInk == false
    let keepInk = hasInk ? buttonInkKeeper(button, style, node, disabledStyled) : nil
    // UIKit places the caption, its image and its insets by the button's own direction.
    let direction: UISemanticContentAttribute = isRtl ? .forceRightToLeft : .forceLeftToRight
    if button.semanticContentAttribute != direction { button.semanticContentAttribute = direction }
    #if IMAGES
      let rawImage = button.symbolImage ?? button.image(for: .normal)
      let imageKey =
        button.symbolKey.map(ButtonImageKey.scene)
        ?? .direct(rawImage, button.symbolConfig)
      let hasSymbolTint = button.symbolTint != nil
    #else
      let (imageKey, hasSymbolTint) = (ButtonImageKey.none, false)
    #endif
    var signature = ButtonFaceSignature(
      face: face, disabledStyled: disabledStyled, isSelected: isSelected, isRtl: isRtl,
      title: title.map(ButtonText.init), titleFont: explicitFont, titleInk: inkKey,
      contentSizeCategory: traits.preferredContentSizeCategory,
      legibilityWeight: traits.legibilityWeight, image: imageKey)
    signature.subtitle = captionKey(subtitle?.key, snapshot, titleNode)
    let paintLines = buttonLines(self, snapshot, titleNode, &signature.subtitle)
    signature.keepsInk = keepInk != nil
    #if TEXT_STYLES
      let textRow = textStyle(titleNode)
      signature.textStyle = textRow
    #endif
    defer { shrinkButtonTitle(self, button, id) }
    if button.configuration != nil, button.faceSignature == signature { return }
    button.faceSignature = signature
    applyButtonRole(button, face)
    var config =
      sharedGlassFace(self, id, style, size) ?? buttonConfiguration(style: style, size: size)
    // The metrics of a control size are captured with UIKit's own font.
    if size == 0 { applyMeasuredTitleFont(&config, traits) }
    applyButtonFaceOverrides(&config, on: button, face: face, isRtl: isRtl)
    if let title { config.title = title }
    let isGlassStyle = (9...12).contains(style)
    let inkColour = ink.map { packedControlColour($0.light, $0.dark) }
    #if IMAGES
      applyButtonImage(
        &config, rawImage: rawImage,
        symbolTint: button.symbolTint
          ?? (keepInk != nil && !button.symbolPainted ? inkColour : nil),
        symbolConfig: button.symbolConfig, isGlassStyle: isGlassStyle)
      showButtonSpinner(self, &config, button)
    #endif
    #if TEXT_STYLES
      applyButtonTitleTextStyle(
        &config, explicitFont: explicitFont, textRow: textRow, traits: traits,
        familyFont: { platformFont(titleNode) },
        styledFont: { [weak self] base in self?.styledFont(titleNode, base) ?? base })
    #else
      applyButtonTitleAttributes(&config, explicitFont: explicitFont)
    #endif
    if let inkColour { config.baseForegroundColor = inkColour }
    if let tint = face?.tintPair {
      config.baseBackgroundColor = packedControlColour(tint.light, tint.dark)
    }
    #if VISUAL_STYLE
      if disabledStyled {
        applyDisabledButtonStyle(
          &config, on: button, style: style, isSelected: isSelected, isGlassStyle: isGlassStyle,
          hasSymbolTint: hasSymbolTint)
      }
    #endif
    subtitle?.show(&config, button, disabledStyled)
    paintLines?(self, &config)
    markLanguage(&config, snapshot, titleNode)
    keepInk?(&config)
    button.applySceneConfiguration(config)
    #if IMAGES
      if button.window != nil { reportButtonFace(id, button) }
    #endif
    invalidateHatchFace(self, id)
  }

  #if IMAGES
    func measuredButtonFace(_ id: UInt32, _ button: SceneButton) -> CGSize? {
      guard let snapshot, button.configuration != nil else { return nil }
      button.updateConfiguration()
      var fit = button.sizeThatFits(CGSize(width: 4096, height: 4096))
      guard fit.width.isFinite, fit.height.isFinite, fit.width > 0, fit.height > 0 else {
        return nil
      }
      // Subtract the authored padding that layout adds around the leaf, so unauthored edges keep
      // UIKit's automatic insets
      var authoredX: CGFloat = 0
      var authoredY: CGFloat = 0
      if let face = sceneButtonFace(snapshot, id) {
        if face.flags & 1 != 0 { authoredY += CGFloat(face.insetTop) }
        if face.flags & 2 != 0 { authoredX += CGFloat(face.insetRight) }
        if face.flags & 4 != 0 { authoredY += CGFloat(face.insetBottom) }
        if face.flags & 8 != 0 { authoredX += CGFloat(face.insetLeft) }
        if face.cornerStyle == 7 {
          // UIKit keeps its native insets. Layout adds the authored edges around the leaf.
          let side = fit.height + max(authoredX, authoredY)
          fit.width = side
          fit.height = side
        }
      }
      let scale = max(1, button.traitCollection.displayScale)
      let width = ceil(max(0, fit.width - authoredX) * scale - 1e-4) / scale
      let height = ceil(max(0, fit.height - authoredY) * scale - 1e-4) / scale
      return width > 0 && height > 0 ? CGSize(width: width, height: height) : nil
    }

    func reportButtonFace(_ id: UInt32, _ button: SceneButton) {
      let face = buttonSymbolIdentityHook(self, button)
      let size = face.flatMap { _ in measuredButtonFace(id, button) }
      if let previous = button.reportedFace, size == nil || previous.node != face?.0 {
        queueButtonFaceSizeHook(self, previous.node, previous.generation, previous.source, nil)
        button.reportedFace = nil
      }
      guard let (node, generation, source) = face, let size else { return }
      let measured = (node, generation, source, Float(size.width), Float(size.height))
      if let previous = button.reportedFace, previous == measured { return }
      button.reportedFace = measured
      queueButtonFaceSizeHook(self, node, generation, source, size)
    }
  #endif
}

@inline(__always) private func applyButtonRole<T>(_: T, _: ButtonFaceOverride?) {}

@inline(__always) private func sceneButtonFace<T>(_: T, _: UInt32) -> ButtonFaceOverride? { nil }
/// The second of the two texts that a button stacks, as the button's subtitle.
@MainActor @inline(__always) private func buttonSubtitle<T: UIView>(
  _: T, _: Snapshot, _: UInt32, _: [UInt32], _: ButtonFaceOverride?
) -> (title: String, sharesInk: Bool, key: AnyHashable, show: ButtonSubtitleShow)? { nil }
@MainActor @inline(__always) private func buttonInkKeeper<T: UIView>(
  _: T, _: UInt32, _: ExactSceneNode?, _: Bool
) -> ButtonInkKeep? { nil }
@MainActor @inline(__always) private func sharedGlassFace<T: UIView>(
  _: T, _: UInt32, _: UInt32, _: UInt32
) -> UIButton.Configuration? { nil }
@MainActor @inline(__always) private func buttonReplacement<T: UIView>(
  _: T, _: Snapshot, _: SceneButton
) -> (() -> Void)? { nil }
@MainActor @inline(__always) private func refreshButtonInk<T: UIView>(_: T) {}
@MainActor @inline(__always) private func shrinkButtonTitle<T: UIView>(
  _: T, _: UIButton, _: UInt32
) {}
@MainActor @inline(__always) private func invalidateHatchFace<T: UIView>(_: T, _: UInt32) {}
#if IMAGES
  @MainActor @inline(__always) private func showButtonSpinner<T: UIView>(
    _: T, _: inout UIButton.Configuration, _: SceneButton
  ) {}
  @MainActor @inline(__always) private func buttonSymbolIdentityHook<T: UIView>(
    _: T, _: SceneButton
  ) -> (UInt32, UInt32, String)? { nil }
  @MainActor @inline(__always) private func queueButtonFaceSizeHook<T: UIView>(
    _: T, _: UInt32, _: UInt32, _: String, _: CGSize?
  ) {}
#endif
@inline(__always) private func buttonLines<T>(_: T, _: Snapshot, _: UInt32, _: inout AnyHashable?)
  -> (@MainActor (SessionView, inout UIButton.Configuration) -> Void)?
{ nil }

// An app with `lang` links the concrete overloads.
@inline(__always) private func captionKey<T>(_ key: T, _: Snapshot, _: UInt32) -> T { key }
@inline(__always) private func markLanguage<T>(_: inout T, _: Snapshot, _: UInt32) {}

/// An app with `-exact-max-text-size` links the concrete overload.
@MainActor @inline(__always)
func limitedTraits<T: UIView>(_ host: T, _: UInt32) -> UITraitCollection { host.traitCollection }

@inline(__always) func platformCaption<T>(_: SessionView, _: Snapshot, _ ink: T?) -> T? { ink }
