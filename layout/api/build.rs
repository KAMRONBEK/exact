//! Select what a product's own plan needs of the solvers.
#[path = "../../plan/build/product.rs"]
#[allow(dead_code)]
mod product;

fn main() {
    product::marked("exact_text_fit", product::code_links::TEXT_FIT);
    product::marked("exact_out_of_flow", product::code_links::OUT_OF_FLOW);
    product::marked("exact_safe_alignment", product::code_links::SAFE_ALIGNMENT);
}
