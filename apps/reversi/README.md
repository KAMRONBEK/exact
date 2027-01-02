# Play Reversi against an engine in Rust

You play dark against a search that looks at up to 1,000,000 positions for each
move. The [engine provider](modules/engine/app.rs) runs as a compiled app
library on native hosts and as WebAssembly on the web. It uses the record and
enum types from [the module declaration](modules/engine/module.contract).

- [`app.contract`](app.contract) holds the game as 64 characters and shows it. The
  board is there before the engine starts.
- [`modules/engine`](modules/engine/module.contract) places a disc and answers with
  a move. It keeps the positions that it has searched, which makes the next move
  faster.
- [`engine`](engine/src/lib.rs) has the rules and the search, in a crate of its own
  that `cargo test` can check.

A level sets how many moves and positions the engine looks at. It does not use a
clock, which Rust does not have on the web. The engine therefore plays the same
game on a slow device as on a fast one.

```sh
cargo test -p reversi-engine
bun test apps/reversi/reversi.test.mjs
```
