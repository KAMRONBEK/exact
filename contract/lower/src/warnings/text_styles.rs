use contract_syntax::{Attr, Span};

/// Effective text sizing and native control boundaries from lowering. A reused
/// source site whose own style differs between instances stays unknown. The tag
/// distinguishes a button from the title synthesized at the same source span.
pub(crate) type TextStyles = std::collections::BTreeMap<(Span, u32, String), Option<TextStyle>>;

#[derive(Clone, PartialEq)]
pub(crate) struct TextStyle {
    pub(crate) native: Option<bool>,
    pub(crate) implicit_heading: bool,
    pub(crate) font: Option<Box<Attr>>,
    pub(crate) layout: Vec<Attr>,
    /// The lowered parent includes list cards and swipe scrollers absent from the source.
    pub(crate) parent_horizontal_flex: Option<bool>,
}

impl crate::Lowerer<'_> {
    pub(crate) fn record_text_style(
        &mut self,
        tag: &str,
        native: Option<bool>,
        implicit_heading: bool,
        expanded: &[Attr],
        span: Span,
        instance: u32,
    ) {
        if let Some(styles) = &mut self.text_styles {
            let mut style = TextStyle {
                native,
                implicit_heading,
                parent_horizontal_flex: self.parent_horizontal_flex,
                font: expanded
                    .iter()
                    .rev()
                    .find(|a| matches!(a.name.as_str(), "font" | "font-size"))
                    .map(|a| Box::new(a.clone())),
                layout: expanded
                    .iter()
                    .filter(|a| {
                        matches!(
                            a.name.as_str(),
                            "width"
                                | "min-width"
                                | "max-width"
                                | "display"
                                | "position"
                                | "flex"
                                | "flex-direction"
                                | "flex-basis"
                                | "flex-grow"
                                | "popover"
                        )
                    })
                    .cloned()
                    .collect(),
            };
            styles
                .entry((span, instance, tag.to_owned()))
                .and_modify(|known| {
                    // A shared slot can have different parents but the same own style.
                    if let Some(previous) = known.as_mut() {
                        if previous.parent_horizontal_flex != style.parent_horizontal_flex {
                            previous.parent_horizontal_flex = None;
                            style.parent_horizontal_flex = None;
                        }
                    }
                    if known.as_ref() != Some(&style) {
                        *known = None;
                    }
                })
                .or_insert(Some(style));
        }
    }
}

/// Lowering keeps one entry per element through the warnings, even without a font row.
#[test]
fn a_text_style_does_not_reserve_a_whole_attribute() {
    let bytes = std::mem::size_of::<Option<TextStyle>>();
    assert!(
        bytes < std::mem::size_of::<Attr>(),
        "{bytes} bytes per element"
    );
}
