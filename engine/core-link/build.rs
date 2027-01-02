//! The style parser gives a declaration a value for each mode in the builds whose engine
//! keeps one. A plan without a named view timeline has no values for it.
#[path = "../../plan/build/product.rs"]
#[allow(dead_code)]
mod product;

fn main() {
    println!("cargo:rustc-check-cfg=cfg(exact_platform_paint)");
    println!("cargo:rustc-check-cfg=cfg(exact_box_transforms)");
    println!("cargo:rerun-if-changed=../../plan/build/product.rs");
    println!("cargo:rerun-if-changed=../../plan/src/code_links.rs");
    product::marked("exact_inline_flex", product::code_links::INLINE_FLEX);
    product::marked("exact_theme_modes", product::code_links::THEME_MODES);
    product::marked("exact_view_timelines", product::code_links::VIEW_TIMELINES);
    product::selected("../../plan");
}
