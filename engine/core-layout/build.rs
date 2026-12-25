//! Compile shrinking text only for a plan that declares it.
#[path = "../../plan/build/product.rs"]
#[allow(dead_code)]
mod product;

fn main() {
    product::marked("exact_text_fit", product::code_links::TEXT_FIT);
}
