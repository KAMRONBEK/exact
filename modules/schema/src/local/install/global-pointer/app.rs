use exact_app::{Error, EveryStream};
use exact_types::GlobalPointerEvent;
use std::cell::RefCell;

mod hook;

#[derive(Default)]
struct Pointer(RefCell<hook::Provider>);

exact_app::export!(Pointer: startListening, stopListening, presses);

fn failure(reason: String) -> Error {
    Error::code("E_POINTER", reason)
}

impl Pointer {
    async fn start_listening(&self) -> Result<bool, Error> {
        self.0.borrow_mut().start_listening().map_err(failure)
    }
    async fn stop_listening(&self) -> Result<bool, Error> {
        self.0.borrow_mut().stop_listening().map_err(failure)
    }
    async fn presses(&self, reader: EveryStream<GlobalPointerEvent>) -> Result<(), Error> {
        self.0.borrow_mut().presses(reader).map_err(failure)
    }
}
