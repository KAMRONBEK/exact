#[derive(Default)]
struct Deck;
exact_app::export!(Deck: deal);
impl Deck {
    async fn deal(&self, args: exact_types::DealOptions) -> Result<String, exact_app::Error> {
        Ok(args.value.to_ascii_uppercase())
    }
}
