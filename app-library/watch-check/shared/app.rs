use exact_app::Error;
use exact_packages::clipboard;

#[derive(Default)]
struct Shared;

exact_app::export!(Shared: hello, phonePaste);

impl Shared {
    async fn hello(&self) -> Result<String, Error> {
        Ok("hello".into())
    }

    async fn phone_paste(&self) -> Result<String, Error> {
        match clipboard::read_text().await {
            Ok(_) => Ok("clipboard".into()),
            Err(error) => Ok(error.code.to_string()),
        }
    }
}
