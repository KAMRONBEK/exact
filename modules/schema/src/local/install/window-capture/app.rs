use exact_app::{platform, Error, Stream};
use exact_types::WindowCaptureState;
use std::cell::RefCell;

#[path = "session.rs"]
mod session;

#[derive(Default)]
struct Capture(RefCell<session::Provider>);

exact_app::export!(Capture: windowCapture);

impl Capture {
    async fn window_capture(&self, sender: Stream<WindowCaptureState>) -> Result<(), Error> {
        let owner = platform::main_thread(|p| p.windows_hwnd().map(|h| h.as_isize())).await?;
        self.0
            .borrow_mut()
            .window_capture(owner, sender)
            .map_err(|reason| Error::code("E_CAPTURE", reason))
    }
}
