//! Optional snapshot readers for text and controls.

const HEADER: &str = "\
typedef struct { uint32_t node, category; } ExactTextSizeLimit;
const ExactTextSizeLimit *exact_revision_text_size_limits(const void *, size_t *);
uint32_t exact_snapshot_text_size_limit(const void *, uint32_t);
";

/// The host with images has a scene of another type, whose functions have names of their own.
pub(super) fn emit(
    hooks: &super::swift_hooks::SwiftHooks,
    images: bool,
    header: &mut String,
    swift: &mut String,
) {
    if hooks.text_line_ink {
        if !hooks.underline_offset {
            swift.push_str(super::text_language::AUTO_UNDERLINE);
        }
        let ink = super::text_language::LINE_INK;
        if images {
            *header += &ink.replace("exact_", "exact_images_");
            for name in [
                "revision_text_line_inks",
                "snapshot_text_line_ink",
                "revision_text_strokes",
                "snapshot_text_stroke",
            ] {
                *swift += &format!("let exact_{name} = exact_images_{name}\n");
            }
        } else {
            header.push_str(ink);
        }
    }
    if hooks.inset_clip {
        emit_inset_clip(images, header, swift);
    }
    if !hooks.text_size_limit {
        return;
    }
    if !images {
        return header.push_str(HEADER);
    }
    for name in ["revision_text_size_limits", "snapshot_text_size_limit"] {
        *swift += &format!("let exact_{name} = exact_images_{name}\n");
    }
    *header += &HEADER.replace("exact_", "exact_images_");
}

fn emit_inset_clip(images: bool, header: &mut String, swift: &mut String) {
    let prefix = if images {
        *swift += "let exact_snapshot_inset_clip = exact_images_snapshot_inset_clip\n";
        "exact_images"
    } else {
        "exact"
    };
    *header += "typedef struct { uint32_t node; float top, right, bottom, left; uint32_t percent; } ExactInsetClip;\n";
    *header +=
        &format!("const ExactInsetClip *{prefix}_snapshot_inset_clip(const void *, uint32_t);\n");
}
