#[derive(Default)]
struct Orders;

exact_app::export!(Orders: ready);

impl Orders {
    async fn ready(&self) -> Result<String, exact_app::Error> {
        Ok("Ready".into())
    }
}
