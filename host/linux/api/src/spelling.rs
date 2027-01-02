//! How an app writes a style or an attribute, for the messages that refuse one.
use exact_schema::{PropId, StyleId};

fn kebab(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_uppercase() {
            out.push('-');
        }
        out.push(ch.to_ascii_lowercase());
    }
    out
}

/// The style in code marks, with the block that it is written in.
pub fn style(id: StyleId) -> String {
    use StyleId::*;
    let state = match id {
        PressBackgroundColor => Some(("background-color", ":active")),
        PressColor => Some(("color", ":active")),
        PressCursor => Some(("cursor", ":active")),
        PressOpacityTo => Some(("opacity", ":active")),
        PressScale => Some(("scale", ":active")),
        PlaceholderColor => Some(("color", "::placeholder")),
        _ => None,
    };
    if let Some((name, block)) = state {
        return format!("`{name}` in `{block}`");
    }
    let name = id.name().replace('_', "-");
    let written = match id {
        TextColor => "color".into(),
        PositionType => "position".into(),
        SvgMask => "mask".into(),
        Fit => "text-fit".into(),
        TranslatePercent | TranslateZ => "translate".into(),
        RotateAxis => "rotate".into(),
        BaselineShift => "vertical-align".into(),
        ControlCornerStyle => "-exact-corner-style".into(),
        TextStrokeWidth | TextStrokeColor | FontSmoothing | TouchCallout => {
            format!("-webkit-{name}")
        }
        LocalInsetTop | LocalInsetRight | LocalInsetBottom | LocalInsetLeft => {
            name.replace("local-", "--exact-safe-area-")
        }
        TintColor
        | ExitAnimation
        | LayoutTransition
        | DragTimeline
        | SymbolRendering
        | SymbolPalette
        | SymbolValue
        | SymbolEffect
        | SymbolVariant
        | SymbolScale
        | SymbolVariableValueMode
        | SymbolColorRenderingMode
        | PressHaptic
        | PressOpacity
        | ContentTransition
        | ScrollEdgeEffect
        | ScrollEdgeEffectHidden
        | HoverEffect
        | SmartInvert
        | AnimationTrigger
        | AnimationStartTime
        | ControlSize
        | Mode
        | TintAdjustment
        | HitSlopTop
        | HitSlopRight
        | HitSlopBottom
        | HitSlopLeft
        | GlassTint
        | TranslateVelocity
        | SafeArea
        | AllowsTightening
        | MaxTextSize
        | ViewThatFits => {
            format!("-exact-{name}")
        }
        _ => ["width", "color", "style", "radius"]
            .iter()
            .find_map(|kind| {
                let side = name.strip_prefix("border-")?.strip_prefix(kind)?;
                Some(format!("border{side}-{kind}"))
            })
            .unwrap_or(name),
    };
    format!("`{written}`")
}

/// The attribute, without code marks.
pub fn property(id: PropId) -> String {
    use PropId::*;
    let name = id.name();
    match id {
        AccessibilityHint => "aria-description".into(),
        AccessibilityHeadingLevel => "aria-level".into(),
        AccessibilityElementsHidden => "aria-hidden".into(),
        AccessibilityRole => "role".into(),
        AccessibilitySpeakAs => "speak-as".into(),
        AccessibilityInputLabels => "-exact-input-labels".into(),
        AccessibilityDefaultFocus
        | AccessibilityActivationPoint
        | AccessibilityValue
        | AccessibilityAction
        | AccessibilityDragPoints
        | AccessibilityDropPoints
        | SafeAreaExtend
        | SmartQuotes
        | SmartDashes
        | TextReplacement
        | SmartInsertDelete
        | LiftBackground
        | MenuRemove
        | MenuKeys
        | ReturnPresses
        | TypeSelect
        | ButtonRole
        | NeutralValue
        | GlassUnion
        | PreventsAppTermination
        | Severity
        | ScrollClipMargin
        | TextAxis
        | MaxZoom
        | InitialZoom
        | ZoomCenterX
        | ZoomCenterY
        | EnabledMin
        | EnabledMax
        | KeyboardAccessory
        | KeyboardContext
        | ListOnly
        | BarAxis
        | AcceptsFirstClick
        | ScrollerStyle
        | ConfirmLeave
        | VisibilityPriority
        | VideoStart
        | VideoCuts
        | WritingTools
        | NavigationBarStyle => format!("-exact-{}", kebab(name)),
        Dataset => "data-*".into(),
        LiftInset => "-exact-lift-shape".into(),
        MenuPlacement => "-exact-menu".into(),
        TextReservation => "-exact-sizing-titles".into(),
        DeferredGestureEdges => "-exact-defer-system-gestures".into(),
        ListRotor => "-exact-rotor".into(),
        FrameNavigation => "-exact-navigation".into(),
        ViewportFit | InteractiveWidget | EstimatedItemHeight | EstimatedItemWidth
        | InitialItemCount | ScrollRestoration | ScrollStart | BitmapWidth | BitmapHeight
        | ColorSpace | ColorType | StatusBarStyle | StatusBarAnimation | IntersectMargin
        | ReachMargin | KeepMounted | SystemBarsHidden | TabBarMinimize | AnchorName
        | PositionAnchor | AppRegion => kebab(name),
        TabIndex | InputMode | EnterKeyHint | MidiInputs | ColSpan | RowSpan
        | WritingSuggestions => name.to_ascii_lowercase(),
        HeadTitle | HeadDescription | HeadImage | HeadCanonical | HeadRobots | HeadStatus
        | HeadEdited => name["head".len()..].to_ascii_lowercase(),
        ScrollDocument => "document".into(),
        TimeFormat => "format".into(),
        AppleAllowsBackForwardNavigationGestures => {
            "apple.allowsBackForwardNavigationGestures".into()
        }
        AppleAllowsMagnification => "apple.allowsMagnification".into(),
        AppleInactiveSchedulingPolicy => "apple.inactiveSchedulingPolicy".into(),
        _ => match name.strip_prefix("accessibility") {
            Some(state) => format!("aria-{}", state.to_ascii_lowercase()),
            None => name.into(),
        },
    }
}
