// Admission and product generation share the style names and the fields
// whose values can be read without a closed table of alternatives.
macro_rules! paint_fields {
    ($($name:pat => $field:ident($mode:ident),)*) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub enum PaintField {
            $($field,)*
            Border(u8),
            Corner(u8),
            VectorMetric(u8),
            StrokeDasharray,
        }

        impl PaintField {
            #[allow(dead_code)]
            pub fn supports_open_scalar(self) -> bool {
                match self {
                    $(Self::$field => paint_fields!(@open $mode),)*
                    Self::Border(_) | Self::Corner(_) | Self::VectorMetric(_) => true,
                    Self::StrokeDasharray => true,
                }
            }
        }

        pub fn field<const VECTOR_METRICS: bool>(name: &str) -> Option<PaintField> {
            use PaintField::*;
            Some(match name {
                $($name => $field,)*
                "r" if VECTOR_METRICS => VectorMetric(0),
                "stroke_width" if VECTOR_METRICS => VectorMetric(1),
                "stroke_opacity" if VECTOR_METRICS => VectorMetric(2),
                "cx" if VECTOR_METRICS => VectorMetric(3),
                "cy" if VECTOR_METRICS => VectorMetric(4),
                "x" if VECTOR_METRICS => VectorMetric(5),
                "y" if VECTOR_METRICS => VectorMetric(6),
                "rx" if VECTOR_METRICS => VectorMetric(7),
                "ry" if VECTOR_METRICS => VectorMetric(8),
                "stroke_dashoffset" if VECTOR_METRICS => VectorMetric(9),
                "stroke_dasharray" if VECTOR_METRICS => StrokeDasharray,
                "border_color_top" => Border(0),
                "border_color_right" => Border(1),
                "border_color_bottom" => Border(2),
                "border_color_left" => Border(3),
                "border_radius_top_left" => Corner(0),
                "border_radius_top_right" => Corner(1),
                "border_radius_bottom_right" => Corner(2),
                "border_radius_bottom_left" => Corner(3),
                _ => return None,
            })
        }
    };
    (@open open) => { true };
    (@open closed) => { false };
}

paint_fields! {
    "background_color" => Background(open),
    "object_fit" => ObjectFit(closed),
    "symbol_value" => SymbolValue(open),
    "symbol_effect" => SymbolEffect(closed),
    "symbol_rendering" => SymbolRendering(closed),
    "symbol_scale" => SymbolScale(closed),
    "symbol_color_rendering_mode" => SymbolColorRenderingMode(closed),
    "symbol_variable_value_mode" => SymbolVariableValueMode(closed),
    "symbol_palette" => SymbolPalette(closed),
    "tint_color" => Tint(open),
    "box_shadow" | "text_shadow" => Shadows(open),
    "text_stroke_width" => TextStrokeWidth(closed),
    "text_stroke_color" => TextStrokeColor(closed),
    "background_image" => Gradient(closed),
    "z_index" => ZIndex(open),
    "opacity" => Opacity(open),
    "press_haptic" => PressHaptic(closed),
    "position_area" => PositionArea(closed),
    "filter" => ForegroundBlur(closed),
    "fill" => Fill(closed),
    "stroke" => Stroke(closed),
    "translate" => Translate(open),
    "translate_percent" => TranslatePercent(open),
    "translate_z" => TranslateZ(open),
    "scale" => Scale(open),
    "rotate" => Rotate(open),
    "transition" | "layout_transition" => Transition(closed),
    "transform" => TransformList(closed),
    "transform_origin" => TransformOrigin(closed),
    "color_scheme" => ColorScheme(closed),
    "accent_color" => AccentColor(open),
    "caret_color" => CaretColor(closed),
    "font_smoothing" => FontSmoothing(closed),
    "glass_tint" => GlassTint(open),
    "scroll_edge_effect" => ScrollEdgeEffect(open),
    "press_opacity" => PressOpacity(open),
    "press_opacity_to" => PressOpacityTo(open),
    "press_scale" => PressScale(open),
    "press_background_color" => PressBackgroundColor(open),
    "animation" => Animation(closed),
    "exit_animation" => ExitAnimation(closed),
    "animation_timeline" => AnimationTimeline(closed),
    "animation_range" => AnimationRange(closed),
    "animation_start_time" => AnimationStart(open),
    "timeline_scope" => TimelineScope(closed),
    "scroll_timeline_name" => ScrollTimelineName(closed),
    "scroll_timeline_axis" => ScrollTimelineAxis(closed),
    "view_timeline_name" => ViewTimelineName(closed),
    "view_timeline_axis" => ViewTimelineAxis(closed),
    "view_timeline_inset" => ViewTimelineInset(closed),
    "drag_timeline" => DragTimeline(closed),
    "scroll_edge_effect_hidden" => ScrollEdgeHidden(open),
    "cursor" => Cursor(open),
}

impl PaintField {
    pub fn is_timeline(self) -> bool {
        matches!(
            self,
            Self::AnimationTimeline
                | Self::AnimationRange
                | Self::ScrollTimelineName
                | Self::ScrollTimelineAxis
                | Self::ViewTimelineName
                | Self::ViewTimelineAxis
                | Self::ViewTimelineInset
                | Self::DragTimeline
                | Self::TimelineScope
        )
    }
}
