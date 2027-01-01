//! The ranges of a field or a text, and the paint that its `decoration` declarations give them.
use crate::carried::owned_text;
use exact_core::scene_delta::Properties;
use exact_core_plan::ColumnLink;
use exact_schema::{
    decorations::{Decorations, Range, Span},
    PropId,
};
use std::collections::BTreeMap;

/// A range in the displayed text and its paint, as the link's `decoration` gives it.
pub(crate) type Painted = (Range, [u32; 6]);

/// Later ranges are painted over earlier ones. `None` means that the element has no record.
pub(crate) fn resolve(
    plan: &exact_plan::Plan,
    props: &Properties,
    columns: Option<&ColumnLink>,
    displayed: &str,
    before_transform: Option<(String, u8)>,
    apple_field: bool,
) -> Result<Option<Vec<Painted>>, String> {
    let Some(columns) = columns else {
        return Ok(None);
    };
    let Some(record) = owned_text(props, PropId::Decorations) else {
        return Ok(None);
    };
    let table = owned_text(props, PropId::DecorationStyles).ok_or("missing decoration styles")?;
    let (value, spans): (String, Vec<(String, u32, u32)>) =
        serde_json::from_str(&record).map_err(|e| format!("invalid decorations: {e}"))?;
    // An insertion can move a mention intact. A replacement can name a different person.
    if apple_field && value != displayed {
        let edit = exact_schema::decorations::Edit::between(&value, displayed);
        if edit.start < edit.old_end && edit.start < edit.new_end {
            return Ok(Some(Vec::new()));
        }
    }
    let spans = spans
        .into_iter()
        .map(|(name, start, end)| Span {
            name,
            range: Range { start, end },
        })
        .collect();
    let record = Decorations { value, spans };
    let resolved = if let Some((source, transform)) = before_transform {
        let mut resolved = record.resolve(&source);
        map_case(&source, displayed, transform, &mut resolved.spans);
        resolved
    } else {
        record.resolve(displayed)
    };
    let mut paints = BTreeMap::new();
    let painted = resolved.spans.into_iter().filter_map(|span| {
        let paint = *paints
            .entry(span.name)
            .or_insert_with_key(|name| (columns.decoration)(plan, &table, name));
        Some((span.range, paint?))
    });
    Ok(Some(painted.collect()))
}

#[cfg(all(exact_native, exact_field_decorations))]
pub(crate) fn publish(
    plan: &exact_plan::Plan,
    sides: &mut exact_scene::Sides,
    node: u32,
    props: &Properties,
    columns: Option<&ColumnLink>,
    displayed: &str,
    before_transform: Option<(String, u8)>,
    apple_field: bool,
) -> Result<(), String> {
    use exact_scene::{FieldDecorations, FieldSpan};
    let Some(painted) = resolve(
        plan,
        props,
        columns,
        displayed,
        before_transform,
        apple_field,
    )?
    else {
        return Ok(());
    };
    let mut wire = Vec::new();
    for (range, [flags, light, dark, background, night, radius]) in painted {
        let rounded = flags & 2 != 0 && radius != 0;
        let mut bytes = [0; FieldSpan::LAYOUT_SIZE];
        for (offset, word) in [
            (FieldSpan::OFFSET_START, range.start),
            (FieldSpan::OFFSET_END, range.end),
            (
                FieldSpan::OFFSET_FLAGS,
                if rounded { flags | 32 } else { flags },
            ),
            (FieldSpan::OFFSET_LIGHT, light),
            (FieldSpan::OFFSET_DARK, dark),
            (FieldSpan::OFFSET_BACKGROUND_LIGHT, background),
            (FieldSpan::OFFSET_BACKGROUND_DARK, night),
        ] {
            bytes[offset..offset + 4].copy_from_slice(&word.to_le_bytes());
        }
        wire.extend(bytes);
        if rounded {
            wire.extend(radius.to_le_bytes());
        }
    }
    crate::publication::insert(
        sides,
        FieldDecorations::new(node),
        exact_scene::exgl::encode_base64(&wire),
    );
    Ok(())
}

/// Like a DOM range, the record counts the text before CSS changes its case.
/// Map UTF-16 boundaries only when a letter expands, as in ß → SS.
fn map_case(source: &str, shown: &str, transform: u8, spans: &mut [Span]) {
    if spans.is_empty() || source.encode_utf16().count() == shown.encode_utf16().count() {
        return;
    }
    let mut boundaries = vec![0];
    let mut output = shown.chars().peekable();
    let mut at = 0;
    for ch in source.chars() {
        // For capitalize, the displayed letter tells us whether it started a word.
        let count = if output.peek() == Some(&ch) {
            1
        } else if transform == 2 {
            ch.to_lowercase().count()
        } else {
            ch.to_uppercase().count()
        };
        if ch.len_utf16() == 2 {
            boundaries.push(at + 1);
        }
        for next in output.by_ref().take(count) {
            at += next.len_utf16() as u32;
        }
        boundaries.push(at);
    }
    for span in spans {
        span.range.start = boundaries[span.range.start as usize];
        span.range.end = boundaries[span.range.end as usize];
    }
}
