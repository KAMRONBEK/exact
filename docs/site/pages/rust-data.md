# Move a data crate to app.rs

Keep the source names and types in `app.contract`. Move their implementations to `app.rs` in the same directory. For a new app, start with [Write app logic in Rust](rust.md).

## Live queries

Replace each branch of `DataSource::query` with an async method on a struct that implements `Default`. List the Contract names in `exact_app::export!`. Rust uses snake case for the methods.

For example, keep `resource count = countLetters("train") as shape number` and write this in `app.rs`.

```rust app.rs
use exact_app::Error;

exact_app::export!(App: countLetters);

#[derive(Default)]
struct App;

impl App {
    async fn count_letters(&self, text: String) -> Result<f64, Error> {
        Ok(text.chars().count() as f64)
    }
}
```

Use [generated records](rust.md#match-the-types) from `exact_types` in place of positional `Value` fields. Replace `Answer::Later` and `parse` with an [awaited request](rust.md#send-a-request). Move any [crate dependencies](rust.md#use-other-crates) to a manifest beside `app.rs`.

A data crate ran in its own process. On native hosts, `app.rs` runs in the app's process. A crash there ends the app. Return an error for failures the caller can handle.

## Send a file

Native code can read any file the operating system lets the app read. An Exact `fs.read` grant cannot restrict it. Keep the operating system's permission to use a picked file for as long as the upload needs it.

On the web, return `URL.createObjectURL(file)` as the picked file's `path`. Pass that string to `http::put(url).body_file(path)` or `http::background_upload(url, path)`. For part of a file use `.body_file_range(path, offset, length)`. Revoke the URL after the upload finishes. Closing the page ends the transfer.

## Keep a secret

Move each `secret.keep` grant to the `grants` array in `app.json`. Use [the secrets API](rust.md#keep-secrets-and-hardware-keys). Check when each write should happen. A completed write survives a later error in the method.

## Fixed answers

For a web route with `render=build`, Exact runs the compiled methods on the build machine. Keep these methods deterministic. Pass in any time a calculation needs and move network requests to a live route.

### Save the answers

Remove the old `rust/answers.json` snapshot. Rebuild the site after changing a method or its inputs to publish the new answers.

## Draw a canvas with the same crate

If the app draws a canvas with `exact_logic_abi::export_draw!`, keep the drawer, its dependencies and `rust.module.package`. Remove only `exact_logic_abi::export!` from the entry file. [Caltrain](caltrain.md) shows this arrangement.

Otherwise remove the old `data/` and `logic/` crates, their workspace entries and `rust.module.package` from `app.json`. Run `exact test` and `exact check` for each target, such as `exact check ios`.
