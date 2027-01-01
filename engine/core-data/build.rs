#[path = "../../plan/build/product.rs"]
mod product;

fn main() {
    println!("cargo:rustc-check-cfg=cfg(exact_mac_sidebar_list)");
    product::selected("../../plan");
    product::marked("exact_request_bodies", product::code_links::REQUEST_BODIES);
    product::marked("exact_servers", product::code_links::WITH_SERVERS);
    product::marked("exact_first_day", product::code_links::FIRST_DAY);
}
