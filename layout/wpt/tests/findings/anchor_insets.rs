use super::*;

pub(crate) const STRETCH: &str = r#"<div id="t" style="position:relative;margin:11px;border:3px solid;padding:7px;width:200px;height:130px">
        <div style="position:relative;left:3px;top:4px">
            <div style="anchor-name:--A;margin-left:5px;width:30px;height:20px;padding:2px;border:1px solid"></div>
        </div>
        <div style="position:absolute;anchor-name:--B;left:150px;top:104px;width:20px;height:30px"></div>
        <div style="position:absolute;left:anchor(--A right);top:anchor(--A bottom);right:anchor(--B left);bottom:anchor(--B top)"
            data-offset-x="51" data-offset-y="37" data-expected-width="99" data-expected-height="67"></div>
    </div>"#;

#[test]
fn anchor_insets_stretch_between_two_border_boxes() {
    admit(STRETCH, CHECK);
    let wrong = STRETCH.replace("anchor(--A right)", "anchor(--A left)");
    assert!(matches!(
        fixture(&wrong, CHECK, HARNESS).outcome,
        Outcome::Differs(d) if d.attribute == "data-expected-width" && d.got == "135"
    ));
}

#[test]
fn anchor_percentages_follow_the_containing_block_on_both_axes() {
    let page = r#"<div id="t" style="position:relative;writing-mode:vertical-rl;direction:rtl;width:200px;height:160px">
        <div style="position:absolute;anchor-name:--P;left:40px;top:20px;width:80px;height:100px"></div>
        <div style="position:absolute;writing-mode:horizontal-tb;direction:ltr;inset-inline-start:anchor(--P 25%);bottom:anchor(--P 80%);width:10px;height:8px"
            data-offset-x="100" data-offset-y="32"></div>
        <div style="position:absolute;right:anchor(--P center);top:anchor(--P 0%);width:8px;height:4px"
            data-offset-x="72" data-offset-y="120"></div>
    </div>"#;
    let result = fixture(page, CHECK, HARNESS);
    assert!(
        matches!(result.outcome, Outcome::Matched),
        "{:?}",
        result.outcome
    );
    let html = result.html.unwrap();
    assert!(html.contains("left:anchor(--P 25%);"));
    assert!(html.contains("right:anchor(--P center);"));
}

#[test]
fn decimal_anchor_percentages_round_the_product_in_both_directions() {
    for (direction, percent, width, left, expected) in [
        ("ltr", "63.8", "3.90625", "200", 203),
        ("rtl", "36.2", "3.90625", "200", 203),
        ("ltr", "2.1", "23.4375", "200", 200),
        ("rtl", "97.9", "23.4375", "200", 200),
        ("rtl", "97.89999771118165", "23.4375", "200", 200),
        ("rtl", "97.899997711181647", "23.4375", "200", 201),
        ("rtl", "97.899997711181648", "23.4375", "200", 200),
        ("rtl", "80.9", "7.8125", "200", 201),
        ("ltr", "-0.2", "3.90625", "200.5", 200),
        ("rtl", "100.2", "3.90625", "200.5", 201),
    ] {
        let page = format!(
            r#"<div id="t" style="position:relative;width:400px;height:60px;direction:{direction}">
                <div style="position:absolute;anchor-name:--A;left:{left}px;top:0;width:{width}px;height:10px"></div>
                <div style="position:absolute;left:anchor(--A {percent}%);width:5px;height:5px" data-offset-x="{expected}"></div>
            </div>"#
        );
        admit(&page, CHECK);
    }
}

#[test]
fn anchor_center_halves_the_span_directly() {
    let page = r#"<div id="t" style="position:relative;width:400px;height:60px;overflow:hidden">
        <div style="position:absolute;anchor-name:--A;left:-5142.390625px;top:0;width:10485.765625px;height:10px"></div>
        <div style="position:absolute;left:anchor(--A center)" data-offset-x="101"></div>
        <div style="position:absolute;left:anchor(--A 50%)" data-offset-x="100"></div>
    </div>"#;
    admit(page, CHECK);
}

#[test]
fn an_identity_transform_contains_fixed_descendants_without_positioning_the_block() {
    use exact_layout::{LayoutTree, Position};

    let source = format!(
        r#"<!doctype html>{HARNESS}<div id="t" style="transform:translate(0,0);left:11px">
            <div style="anchor-name:--a;width:35px"></div>
            <div style="position:absolute;left:anchor(--a right)" data-offset-x="35"></div>
        </div>{CHECK}"#
    );
    let html = crate::Html::parse_document(&source);
    let files = crate::seeds::fixture_files();
    let doc = crate::Document::parse(&html, &source, "seed.html", &files).unwrap();
    let case = crate::model::convert(&doc, "seed.html", &files, &crate::Font::read(None).unwrap())
        .unwrap();
    let style = case.tree().style(case.nodes[doc.unique_id("t").unwrap()]);
    assert_eq!(style.position, Position::Static);
    assert!(style.contains_positioned(Position::Fixed));
}

#[test]
fn a_zero_translation_keeps_the_anchor_coordinates_but_limits_lookup() {
    let page = r#"<div id="t" style="position:relative;width:160px;height:70px">
        <div style="transform:translate(0, 0);margin-left:20px;border:3px solid;padding:4px">
            <div style="anchor-name:--a;width:35px;height:20px" data-offset-x="4"></div>
            <div style="position:absolute;left:anchor(--a right)" data-offset-x="39"></div>
        </div>
        <div style="position:absolute;left:anchor(--a right)" data-offset-x="62"></div>
        <div style="transform:translate(0, 0);margin-left:15px">
            <div style="position:absolute;left:anchor(--a right, 5px)" data-offset-x="5"></div>
        </div>
    </div>"#;
    admit(page, CHECK);
    for transform in ["translate(0, 1px)", "translate(0 0)", "scale(2)"] {
        refuse(
            &page.replace("translate(0, 0)", transform),
            CHECK,
            "property transform",
        );
    }
    for position in ["relative", "absolute"] {
        refuse(
            &page.replace("transform:", &format!("position:{position};transform:")),
            CHECK,
            "property transform",
        );
    }
    refuse(
        &format!("<style>body {{ transform:translate(0,0) }}</style>{page}"),
        CHECK,
        "property transform",
    );
    refuse(
        r#"<div id="t" style="transform:translate(0px,0)" data-expected-height="0"></div>"#,
        CHECK,
        "property transform",
    );
}

#[test]
fn anchor_insets_select_fallback_after_the_cascade() {
    let page = r#"<div id="t" style="position:relative;width:120px;height:80px">
        <div style="anchor-name:--A;width:30px;height:15px"></div>
        <div style="position:absolute;left:80px;left:anchor(--a right, 12px);top:anchor(--A left, -4px)"
            data-offset-x="12" data-offset-y="-4"></div>
        <div style="position:absolute;left:80px;left:anchor(--missing right);top:anchor(--A bottom, 9px);width:anchor-size(--A)"
            data-offset-x="0" data-offset-y="15" data-expected-width="30"></div>
        <div style="position:absolute;inset-inline-start:anchor(--A right)!important;left:12px"
            data-offset-x="30"></div>
    </div>"#;
    admit(page, CHECK);
}

#[test]
fn anchor_insets_refuse_unmodelled_queries() {
    let page = r#"<div style="position:relative">
        <div style="anchor-name:--a;width:32px"></div>
        <div id="t" style="position:absolute;left:anchor(--a right)" data-offset-x="32"></div>
    </div>"#;
    admit(page, CHECK);
    for declaration in [
        "width:anchor(--a left)",
        "margin-top:anchor(--a top)",
        "left:anchor(left)",
        "left:anchor(--a)",
        "left:anchor(--a 20px)",
        "left:anchor(--a right bottom)",
        "left:anchor(--a right, 25%)",
        "left:anchor(--a right, 1px, 2px)",
        "left:anchor(--a right))",
        "display:none;left:anchor(--a right)",
    ] {
        refuse(
            &page.replace("left:anchor(--a right)", declaration),
            CHECK,
            "anchor inset",
        );
    }
    refuse(
        &page.replace("position:absolute", "position:relative"),
        CHECK,
        "anchor containing block",
    );
    refuse(
        &page.replace("position:absolute", "position:absolute;anchor-name:--b"),
        CHECK,
        "anchor dependency",
    );
}
