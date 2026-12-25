# Form Check

Compare two private views of a local form in a macOS app. From this
directory serve the sample on loopback with
`python3 -m http.server 8080 --bind 127.0.0.1 --directory pages`.
Build the app with `exact build macos --unsigned`.

Choose **Type Maple**, wait for **Typed**, then choose **Preview**.
The checked page shows **Plant · Maple** and posts **Label updated**.
Choose **Read result** to see the same label above the pages. The reference
page on the left keeps its empty input.

Only the right pane uses the app-owned `local/webview-automation` module.
It requires `browser.automation` and accepts the loopback form at the root
of one origin. The app's reference page selects the browser provider.
The check imports its native factory and owns the page it creates.

The example targets enabled buttons and writable text inputs with
autocomplete off by ID. It reads up to 4,096 UTF-16 code units of rendered
text. Input and click handlers run without transient user activation.
The page can send short strings with `window.postMessage` after the first
action.
