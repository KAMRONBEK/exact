use exact_app::{blocking, Error, EveryStream};
use exact_types::{
    CloseInputOptions, ProcessLine, ProcessResult, RunOptions, StartOptions, WriteInputOptions,
    PROCESS_PROGRAMS,
};
use std::{cell::RefCell, sync::Arc};

mod command;

#[derive(Default)]
struct Commands(RefCell<command::Provider>);

exact_app::export!(Commands: run, writeInput, closeInput, start);

fn failure(reason: String) -> Error {
    Error::code("E_PROCESS", reason)
}

async fn wait<T: Send + 'static>(
    work: impl FnOnce(&dyn Fn() -> bool) -> Result<T, String> + Send + 'static,
) -> Result<T, Error> {
    let call = Arc::new(());
    let live = Arc::downgrade(&call);
    let answer = blocking(move || work(&|| live.strong_count() == 0)).await?;
    drop(call);
    answer.map_err(failure)
}

impl Commands {
    async fn run(&self, args: RunOptions) -> Result<ProcessResult, Error> {
        let work = self.0.borrow_mut().run(&|| false, args).map_err(failure)?;
        wait(work).await
    }

    async fn write_input(&self, args: WriteInputOptions) -> Result<bool, Error> {
        let work = self.0.borrow_mut().write_input(args).map_err(failure)?;
        wait(work).await
    }

    async fn close_input(&self, args: CloseInputOptions) -> Result<(), Error> {
        let work = self.0.borrow_mut().close_input(args).map_err(failure)?;
        wait(work).await
    }

    async fn start(&self, args: StartOptions, out: EveryStream<ProcessLine>) -> Result<(), Error> {
        self.0
            .borrow_mut()
            .start(&|| false, args, out)
            .map_err(failure)
    }
}
