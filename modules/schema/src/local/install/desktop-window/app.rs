use exact_app::{blocking, platform, Error};
use exact_types::{SetAspectRatioOptions, SetBoundsOptions, WindowBounds};
use std::sync::{Arc, Mutex};
use windows_sys::Win32::Foundation::HWND;

mod placement;
mod ratio;
mod shape;
use ratio::{hold_shape, shaped};

#[derive(Default)]
struct Window(Arc<Mutex<placement::Provider>>);

exact_app::export!(Window: getWindowBounds, setBounds, setAspectRatio);

impl Window {
    async fn apply<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut placement::Provider, HWND, &dyn Fn() -> bool) -> Result<T, String>
            + Send
            + 'static,
    ) -> Result<T, Error> {
        let window = platform::main_thread(|p| p.windows_hwnd().map(|h| h.as_isize()))
            .await?
            .ok_or_else(|| Error::code("E_WINDOW", "The app has no window."))?;
        let worker = self.0.clone();
        let call = Arc::new(());
        let live = Arc::downgrade(&call);
        let result = blocking(move || {
            f(&mut worker.lock().unwrap(), window as HWND, &|| {
                live.strong_count() == 0
            })
        })
        .await?;
        drop(call);
        result.map_err(|reason| Error::code("E_WINDOW", reason))
    }

    async fn get_window_bounds(&self) -> Result<WindowBounds, Error> {
        self.apply(|window, handle, _| window.get_window_bounds(handle))
            .await
    }

    async fn set_bounds(&self, args: SetBoundsOptions) -> Result<bool, Error> {
        self.apply(move |window, handle, cancelled| window.set_bounds(handle, cancelled, args))
            .await
    }

    async fn set_aspect_ratio(&self, args: SetAspectRatioOptions) -> Result<bool, Error> {
        self.apply(move |window, handle, _| window.set_aspect_ratio(handle, args))
            .await
    }
}
