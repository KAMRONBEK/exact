#[derive(Default)]
struct App;
exact_app::export!(App: player);
impl App {
    async fn player(&self) -> Result<String, exact_app::Error> {
        Ok("North".into())
    }
}
