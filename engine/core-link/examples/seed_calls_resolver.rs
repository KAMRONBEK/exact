//! Keep the dynamic resolver and the plain derive load so this product
//! links every evaluator step. The byte checks must report each unused step.
#[path = "../tests/fixtures/products/run.rs"]
mod run;
type Resolver = fn(&[u8]) -> Result<Vec<exact_core_eval::Step>, String>;
fn main() {
    std::hint::black_box(exact_core_eval::lower as Resolver);
    std::hint::black_box(exact_core_eval::op::load_derive as fn(&mut _, &_) -> _);
    run::product!(include!("../tests/fixtures/products/calls.expr"));
}
