//! The functions through which the Swift code of both hosts reads the language and line colours of a text.

pub const AUTO_UNDERLINE: &str = r#"typealias DecorationMetrics = Float
@inline(__always) func adaptiveUnderline(_: Float) -> Bool { false }
@inline(__always) func strokeWidth(_ width: Float) -> Float { width }
@inline(__always) func readOffset(_: inout Float, _: ExactTextLineInk) {}
@inline(__always) func readUnderlines(_: inout Float, _: SessionView, _: Snapshot, _: UInt32) {}
@inline(__always) func markOffset(_: Float, _: inout [NSAttributedString.Key: Any], colour: (UInt32, UInt32) -> Any) {}
"#;

pub fn underline_offset(plan: &exact_plan::Plan) -> bool {
    use exact_core_plan::BindingKey;
    plan.bindings
        .unique_iter()
        .any(|b| b.is_style(exact_schema::StyleId::TextUnderlineOffset))
        || exact_core_plan::decorates_children(plan)
}

pub(super) fn link_ink(
    hooks: &super::swift_hooks::SwiftHooks,
    sources: &mut Vec<std::path::PathBuf>,
) {
    use super::SwiftFiles;
    sources.swift(hooks.text_line_ink, "fonts/TextLineInk");
    if hooks.underline_offset {
        sources.swift(true, "fonts/UnderlinePosition");
        super::swift_link::link_label_layout(sources);
    }
}

pub const LINE_INK: &str = "\
typedef struct { uint32_t node; float width; uint32_t light, dark; } ExactTextStroke;
const ExactTextStroke *exact_revision_text_strokes(const void *, size_t *);
const ExactTextStroke *exact_snapshot_text_stroke(const void *, uint32_t);
typedef struct { uint32_t node, lines, underline_light, underline_dark, through_light, through_dark; float underline_offset; } ExactTextLineInk;
const ExactTextLineInk *exact_revision_text_line_inks(const void *, size_t *);
const ExactTextLineInk *exact_snapshot_text_line_ink(const void *, uint32_t);
";

pub const HEADER: &str = "\
typedef struct { uint32_t node, tag_offset, tag_count; } ExactTextLanguage;
const ExactTextLanguage *exact_revision_text_languages(const void *, size_t *);
const uint8_t *exact_snapshot_text_language(const void *, uint32_t, size_t *);
";

/// The shared host with images has a scene of another type, whose functions have names of
/// their own.
pub(super) fn emit(images: bool, header: &mut String, swift: &mut String) {
    if !images {
        return header.push_str(HEADER);
    }
    *header += &HEADER.replace(" *exact_", " *exact_images_");
    *swift += "\
let exact_revision_text_languages = exact_images_revision_text_languages
let exact_snapshot_text_language = exact_images_snapshot_text_language
";
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_underline_around_text_links_the_painter_without_a_colour_or_distance() {
        for (parent, linked) in [
            (r#"column text-decoration="underline""#, true),
            (r#"button text-decoration="underline""#, true),
            (r#"text text-decoration="underline""#, true),
            (r#"column text-decoration="none""#, false),
            (r#"column text-decoration="line-through""#, true),
            ("column", false),
        ] {
            let plan = contract::compile(&format!(
                "component App:\n  view:\n    {parent}:\n      text \"Word\" font-size=30 text-decoration=\"underline\"\n"
            ))
            .unwrap();
            assert_eq!(super::underline_offset(&plan), linked, "{parent}");
            assert_eq!(exact_core_plan::decoration_ink(&plan), linked, "{parent}");
        }
    }

    #[test]
    fn only_an_outline_or_coloured_decoration_links_the_line_reader() {
        for (ink, linked) in [
            ("", false),
            (r#"text-decoration="underline""#, false),
            (
                r#"text-decoration="underline" text-underline-offset=4"#,
                true,
            ),
            (r#"text-decoration="underline #245c46""#, true),
            (r#"-webkit-text-stroke="2px black""#, true),
        ] {
            let page = contract::compile(&format!(
                "component App:\n  view:\n    text \"Sale\" {ink}\n"
            ))
            .unwrap();
            let host = crate::build::native_session::Host::default()
                .appearance()
                .text_styles()
                .typography()
                .emit(&page)
                .unwrap();
            assert_eq!(
                host.required_sources
                    .iter()
                    .any(|p| p.ends_with("fonts/UnderlinePosition.swift")),
                ink.contains("text-underline-offset")
            );
            assert_eq!(host.header.contains("exact_snapshot_text_line_ink"), linked);
            assert_eq!(host.header.contains("exact_snapshot_text_stroke"), linked);
            assert_eq!(host.required_cfgs.contains(&"exact_text_line_ink"), linked);
            assert_eq!(
                host.required_sources
                    .iter()
                    .any(|p| p.ends_with("fonts/TextLineInk.swift")),
                linked
            );
        }
    }

    #[test]
    fn a_host_with_images_reads_languages_in_its_own_scene() {
        for images in [false, true] {
            let (mut header, mut swift) = Default::default();
            super::emit(images, &mut header, &mut swift);
            for name in ["revision_text_languages", "snapshot_text_language"] {
                let read = format!("exact_images_{name}");
                assert_eq!(header.contains(&format!("*{read}(")), images, "{header}");
                assert_eq!(
                    header.contains(&format!("*exact_{name}(")),
                    !images,
                    "{header}"
                );
                let shim = format!("let exact_{name} = {read}\n");
                assert_eq!(swift.contains(&shim), images, "{swift}");
            }
        }
    }
}
