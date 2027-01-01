//! The hint of a field that offers several (LLP 1172.001).
use super::*;
use exact_core::layout_seam::TextRequest;
use exact_core_plan::native_tables::{placeholder_choices, placeholder_size};

/// `white-space: pre`, in which a field of one line is painted.
const PRE: u8 = 2;

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// What an empty field shows: of several hints, the first that fits in a field of this
    /// `width`, or the last one with words.
    pub(super) fn placeholder(
        &self,
        row: &TextNode,
        style: Option<&exact_core::style_ir::ComputedStyle>,
        width: f32,
        insets: Option<[f32; 4]>,
    ) -> Option<String> {
        let words = string(row, StringProperty::Placeholder)?;
        let columns = row.properties.carried();
        let data = text(columns.as_deref(), PropId::Dataset);
        let Some(data) = data.filter(|data| placeholder_choices(data)) else {
            return Some(words);
        };
        let hints = || words.split('\n').filter(|hint| !hint.is_empty());
        let last = hints().next_back()?;
        let (Some(style), Some(layout)) = (style, row.layout) else {
            return Some(last.into());
        };
        // A painted field without a padding leaves 8 pixels on each side. A Windows editor that
        // draws the whole field leaves 10.
        let edge = if cfg!(windows) && !self.admitted.links().windows_forms() {
            10.
        } else {
            8.
        };
        let room = width - insets.map_or(2. * edge, |[_, right, _, left]| left + right);
        let face = layout.text;
        let size = placeholder_size(&data).map_or_else(|| face.size(layout.font_size), f32::from);
        let measure = self.host.text_measure();
        let fits = |hint: &&str| {
            let [width, ..] = measure(&TextRequest {
                text: hint,
                runs: &[],
                displayed: &[],
                size,
                weight: face.scene_weight(false),
                direction: layout.direction(),
                alignment: 0,
                // A field measures what a person types, in the language of the system.
                field: false,
                single_line_field: false,
                bare_field: false,
                markdown: false,
                transform: 0,
                white_space: PRE,
                text_overflow: 0,
                face: face.face,
                typography: style.typography(),
                leading: None,
                width: f32::INFINITY,
                min_content: false,
                #[cfg(not(exact_core_product))]
                slider: false,
                #[cfg(exact_host_appkit)]
                control: None,
            });
            width <= room
        };
        let hint = hints().find(fits).unwrap_or(last).to_owned();
        Some(hint)
    }
}
