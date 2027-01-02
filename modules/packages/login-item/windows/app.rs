use exact_app::{blocking, Error, Stream};
use exact_types::{LoginItem, SetLoginItemOptions, APP_ID};
use std::cell::RefCell;

mod login;
const LOGIN_ARGUMENT: &str = "--exact-login";

#[derive(Default)]
struct Startup(RefCell<Vec<Stream<LoginItem>>>);

exact_app::export!(Startup: loginItem, setLoginItem, openLoginItemSettings);

fn failure(reason: String) -> Error {
    Error::code("E_LOGIN", reason)
}

async fn snapshot(change: Option<bool>) -> Result<LoginItem, Error> {
    let enabled = blocking(move || login::registration(APP_ID, change))
        .await?
        .map_err(failure)?;
    Ok(LoginItem {
        enabled,
        status: if enabled { "enabled" } else { "notRegistered" }.into(),
        launched_at_login: std::env::args_os()
            .nth(1)
            .is_some_and(|arg| arg == LOGIN_ARGUMENT),
    })
}

impl Startup {
    async fn login_item(&self, reader: Stream<LoginItem>) -> Result<(), Error> {
        reader.push(snapshot(None).await?)?;
        let mut readers = self.0.borrow_mut();
        readers.retain(|r| !r.is_closed());
        readers.push(reader);
        Ok(())
    }

    async fn set_login_item(&self, args: SetLoginItemOptions) -> Result<LoginItem, Error> {
        let value = snapshot(Some(args.enabled)).await?;
        self.0
            .borrow_mut()
            .retain(|r| r.push(value.clone()).is_ok());
        Ok(value)
    }

    async fn open_login_item_settings(&self) -> Result<bool, Error> {
        blocking(login::settings).await?.map_err(failure)
    }
}
