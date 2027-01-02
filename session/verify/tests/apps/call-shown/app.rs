use exact_app::Error;
use exact_types::Item;

exact_app::export!(App: load);

#[derive(Default)]
struct App;

impl App {
    async fn load(&self) -> Result<Item, Error> {
        Ok(Item { title: "Loaded".into() })
    }
}
