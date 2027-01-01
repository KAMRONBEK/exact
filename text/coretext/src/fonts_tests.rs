use super::*;
use crate::CoreTextShaper;
use exact_layout::{FontStyle, Shaper};

#[test]
fn a_variable_face_takes_each_weight_on_its_wght_axis() {
    let bytes = include_bytes!("../../../web/tests/fixtures/InterVariable.ttf");
    let mut shaper = CoreTextShaper::default();
    let fonts = &mut shaper.fonts;
    let base = CtFont::from_bytes(bytes, 16.).unwrap();
    // Preload the source in place of an app bundle. The shaper resolves every instance.
    let plain = fonts.push(base.postscript_name(), base);
    let source = "inter.ttf";
    fonts.bundled_face_ids.insert(source.into(), Some(plain.0));
    for (stack, alias, weight, weight_max) in [(8, "Brand", 350, 650), (9, "Pinned", 525, 525)] {
        fonts.register_custom_stack(stack, vec![StackMember::Family(alias.into())]);
        fonts.register_bundled_family(
            alias.into(),
            vec![BundledFaceSpec {
                source: source.into(),
                weight,
                weight_max,
                italic: false,
            }],
        );
    }

    let width = |fonts: &mut Fonts, id| {
        let attrs = CfDictionary::text_attributes(fonts.font(id), None);
        CtLine::from_attributed(&CfAttributedString::new(&CfString::of("Weight"), &attrs)).width()
    };
    for size in [16., 27.] {
        let mut face = |stack, weight| {
            let style = FontStyle {
                font: FontId::custom_stack(stack, false),
                weight,
                size,
                ..Default::default()
            };
            shaper.fallback("Weight", &style, Lang(0))[0].1
        };
        let ids = [350, 400, 525, 600, 650].map(|weight| face(8, weight));
        assert_eq!(face(8, 0), ids[1]);
        assert_eq!(face(8, 100), ids[0]);
        assert_eq!(face(8, 900), ids[4]);
        assert_eq!(face(9, 700), ids[2]);
        let widths = ids.map(|id| width(&mut shaper.fonts, id));
        assert_eq!(width(&mut shaper.fonts, plain.at_size(size)), widths[1]);
        assert!(
            widths.windows(2).all(|pair| pair[0] < pair[1]),
            "{widths:?}"
        );
        assert_eq!(shaper.fonts.variations.len(), 5);
        shaper.reset_session_caches();
    }
}

#[cfg(target_os = "macos")]
#[test]
fn system_text_uses_the_css_weight_on_the_variable_axis() {
    let mut fonts = Fonts::new();
    let width = |font: &CtFont| {
        let attrs = CfDictionary::text_attributes(font, None);
        CtLine::from_attributed(&CfAttributedString::new(
            &CfString::of("Scroll to end"),
            &attrs,
        ))
        .width()
    };
    for size in [11., 12., 13., 14., 16.] {
        for weight in [400, 401, 425, 500, 501, 502, 525, 550, 600, 650, 699, 700] {
            let id = fonts.resolve_font(FontId(0), size, weight);
            let expected = CtFont::system(size.into()).with_weight(FontWeight::Axis(weight));
            assert!(
                (width(fonts.font(id)) - width(&expected)).abs() < 0.01,
                "{size}pt {weight}"
            );
        }
        fonts.clear_environment_caches();
    }
}

#[test]
fn a_host_lends_the_rounded_font() {
    let rounded = FontId::generic(3, false);
    let mut fonts = Fonts::new();
    let without = fonts.resolve_font(rounded, 16., 400);
    fonts.rounded = Some(|font| CtFont::named(&CfString::of("Menlo-Regular"), font.size()));
    let name = |fonts: &mut Fonts, id| fonts.font(id).postscript_name();
    assert_ne!(name(&mut fonts, without), "Menlo-Regular");
    let regular = fonts.resolve_font(rounded, 16., 400);
    let bold = fonts.resolve_font(rounded, 16., 700);
    assert_eq!(name(&mut fonts, regular), "Menlo-Regular");
    assert_eq!(name(&mut fonts, bold), "Menlo-Regular");
    assert_ne!(regular, bold);
    assert_eq!(fonts.resolve_font(rounded, 16., 400), regular);
    let system = fonts.resolve_font(FontId(0), 16., 400);
    assert_eq!(system.at_size(0.), FontId(0).at_size(0.));

    fonts.rounded = Some(|_| None);
    fonts.clear_environment_caches();
    assert_eq!(fonts.resolve_font(rounded, 16., 400), without);
}
