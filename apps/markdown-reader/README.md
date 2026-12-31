# Markdown Reader

A Mac app that shows Markdown files. Open a file to read it on its own, or a
folder to browse its documents in a sidebar. The page follows each save.

From a clone, build the CLI and the app:

```sh
cargo build --locked -p exact-cli --bin exact
cd apps/markdown-reader
../../target/debug/exact build macos
open .exact/build/macos/MarkdownReader.app
```

To open a path from a terminal, run
`open -n MarkdownReader.app --args --open "$PWD/README.md"`. The path has to
be absolute.

| File | What it holds |
| --- | --- |
| `app.contract` | The window: toolbar, menus, sidebar, history and settings |
| `page.contract` | A document as a virtualized list, one row for each block |
| `app.rs` | Files, links, pictures and changes on disk |
| `reader/` | The Markdown parser and the folder scan, without the app |
| `assets/guide/` | The documents under **Read the guide** |

- A link to a Markdown file opens in the app, and a web or mail address opens
  outside it. Finder shows any other file. The app never opens one, because a
  document could name a program.
- Pictures can be local files or `https` addresses. An SVG shows as a link.
- A page shows the first 40,000 blocks of a document.
- One selection goes through the page. Copy leaves out bullets and numbers, and
  puts each table cell in a paragraph of its own.
- The sidebar leaves out hidden folders and those of packages and build output,
  such as `node_modules` and `target`.

Run the tests with `../../target/debug/exact test` and
`cargo test -p markdown-reader-core`.
