# Edit Contract with a language server

Have your editor run `exact lsp` over standard input and output. Check that `exact help lsp` works in the editor's terminal. If the editor cannot find `exact`, use the full path to the executable.

Open a `.contract` file. The server checks the nearest `app.contract` with your unsaved changes, including files named by `use` and `members`. Closing a buffer restores the saved version.

A file that the app does not use, such as `app.test.contract`, a widget's entry or a new component, gets the language checks on its own. Errors that depend on the app, such as an unknown design token, appear after you add its `use` line. Outside an app the server checks each file alone.

Hover over a tag, attribute or style property to see its type or accepted values. Hover over a component to see its props, or over a prop, state or record type to see its checked type.

Inside a standard function, your own `fn` or a component call, ask for signature help. The editor highlights the current argument even before you type the closing parenthesis. Try `formatNumber(42, ` or a named prop such as `Row(title=`.

Try **Go to Definition** on a state read, then **Find References**. Definitions also work across files for components, props, styles and record types. Hover and Go to Definition also work for quoted design tokens in the app's saved Forma file. In `color="tone.brand"`, hover over `tone.brand` to see its kind and value, or go to its declaration.

You can also list document symbols, rename a symbol, format the file or apply a quick fix from `exact fix`. While a file has a syntax error, navigation can use its last parseable text. Repair the error before renaming. In a file that the app does not use, you can rename only the names it declares.

Ask for completion on an indented line in `view:` to see tags and components, including local names from `use`. After `button "Save" `, try `press`. The list skips attributes already on the element, even if another line in the view is unfinished. Type `disabled=` for boolean values or `user.` in an expression for the fields of a record named `user`.

In a `style` block, try `border-r` for `border-radius`. At a property value, the server suggests keywords and compatible tokens from `app.forma`. Completion covers common attributes and values. Use `exact check` to verify the result for your target.

In `app.test.contract`, try completion after `tap "` or `expect text "` for the app's literal `testId` values. After `expect state `, the list contains state, derive and resource names from the root component.

## Zed

Install the Exact Contract extension. In `settings.json`, point its [language server binary](https://zed.dev/docs/configuring-languages) at your copy of Exact.

```json
{
  "lsp": { "contract-lsp": { "binary": { "path": "/path/to/exact", "arguments": ["lsp"] } } }
}
```

## Neovim

Put these lines in `init.lua` for [Neovim 0.11 or later](https://neovim.io/doc/user/lsp).

```lua
vim.filetype.add({ extension = { contract = "contract" } })
vim.lsp.config("exact", { cmd = { "exact", "lsp" }, filetypes = { "contract" }, root_markers = { "app.contract" } })
vim.lsp.enable("exact")
```

## Helix

Add this server and language to [`languages.toml`](https://docs.helix-editor.com/languages.html).

```toml
[language-server.exact]
command = "exact"
args = ["lsp"]

[[language]]
name = "contract"
scope = "source.contract"
file-types = ["contract"]
roots = ["app.contract"]
language-servers = ["exact"]
```

## VS Code

Install [Generic LSP Client (v2)](https://marketplace.visualstudio.com/items?itemName=zsol.vscode-glspc) and put these settings in `.vscode/settings.json`. Replace `exact-contract` with your syntax extension's language ID. If VS Code opens Contract as plain text, use `plaintext`. That attaches the client to all plain text files in this workspace. Exact checks only `.contract` files.

```json
{
  "glspc.server.command": "exact",
  "glspc.server.commandArguments": ["lsp"],
  "glspc.server.languageId": ["exact-contract"]
}
```

## Check target platforms

By default the server checks Contract language rules. To include web and iOS checks, pass `{"hosts":["web","ios"]}` as the client's `initializationOptions` and restart the server. You can also choose `macos`, `android`, `linux` or `windows`. Keep your TypeScript and Rust servers enabled for those files.
