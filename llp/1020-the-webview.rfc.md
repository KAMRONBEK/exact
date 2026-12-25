# LLP 1020: The webview: embedded web content and jailed artifacts

**Type:** RFC
**Status:** Accepted
**Governs:** `modules/packages/webview/`
**Systems:** `modules/packages/webview/`, `apple/swift/Dialogs.swift`, `android/`, `web/src/sdui/`, `web/sdui/`
**Related:** LLP 1020.001, LLP 1020.002, LLP 1172.008.000, LLP 1172.017, LLP 1185.003, LLP 1210.000

## Summary

`@exact/webview` hosts embedded web content in two explicit capability profiles:

1. **Partitioned browser hosting (`LLP 1172.008.000` §3.1):** First-party embedded web views backed by either session-owned ephemeral storage or `(app_id, partition_id)` persistent partitions gated by `webview.partition.attach` / `webview.partition.admin` and exact app-handle equality.
2. **Tier 2b Jailed Artifact container (`LLP 1210.000` D7):** Network-jailed, out-of-process execution for untrusted imperative artifacts (canvas simulations, interactive sandboxes) that exceed `X3WD` declarative bounds.

## 1. Mobile Presentation (Zero Live WebViews in Recycled Chat Rows)

- Inline chat list rows render only a lightweight native preview card (title, aspect box, optional static raster or `VectorScene` preview) so virtualized list scrolling creates **zero** `WKWebView` / Android `WebView` instances and recycles in $O(1)$.
- Tapping the preview card opens **one** ephemeral jailed WebView inside a native detent sheet (`.medium()` / `.large()` detents on iOS `UISheetPresentationController` in `apple/swift/Dialogs.swift` and Material `BottomSheetDialog` on Android).
- Dismissing the sheet tears down the ephemeral instance and releases its renderer process.

## 2. Mandatory Per-Host Security Jail (Tier 2b Artifacts)

All three hosts enforce the same zero-egress sandbox CSP:

```text
default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:image/png data:image/jpeg data:image/webp data:image/gif; font-src data:; connect-src 'none'; frame-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'
```

`data:image/svg+xml` is explicitly omitted from `img-src`.

- **Web (`<iframe>`):** Loaded exclusively from a dedicated separate HTTPS sandbox origin (`https://sandbox.app.example/...`, never `srcdoc`, `blob:`, `about:blank`, or same-origin), with `sandbox="allow-scripts"` only (omitting `allow-same-origin`, `allow-top-navigation*`, `allow-popups`, `allow-forms`, `allow-modals`), `referrerpolicy="no-referrer"`, `allow=""`, and the sandbox-origin HTTP CSP above. Inbound `postMessage` is authenticated strictly by `e.source === iframe.contentWindow` (never `e.origin === "null"`).
- **iOS (`WKWebView`):** `WKWebsiteDataStore.nonPersistent()`, `loadHTMLString(_, baseURL: nil)` (null origin), injected `<meta http-equiv="Content-Security-Policy">` matching the jail above plus a compiled `WKContentRuleList` blocking `.*`, `decidePolicyFor` refusing every URL except `about:blank`, `WKScriptMessageHandler` inside a dedicated `WKContentWorld` checking `frameInfo.isMainFrame`, `javaScriptCanOpenWindowsAutomatically = false`, `allowsLinkPreview = false`, inline/autoplay media disabled, and `webViewWebContentProcessDidTerminate` quarantining to a static fallback card.
- **Android (`WebView`):** `RENDERER_PRIORITY_BOUND`, loaded through `WebViewAssetLoader` on a per-instance synthetic origin (`https://w-<nonce>.exact.invalid/`), `shouldInterceptRequest` returning HTTP `403` for every URL except the exact instance document, `shouldOverrideUrlLoading` returning `true`, file/content/DOM-storage/database/geolocation/multi-window APIs disabled, zero `@JavascriptInterface`, and `WebViewCompat.addWebMessageListener` scoped strictly to the synthetic origin.

## 3. Typed Bridge, Chrome, and Bounds

- Outbound events cross a single typed `WidgetEvent(action, payload)` channel capped at **≤ 4 KiB**, schema-validated, rate-limited, and strictly requiring a host-verified user activation gesture.
- Hosts inject only resolved Forma CSS custom properties (`--forma-*`, refusing `url(...)`, `@import`, and non-token strings) and zero host credentials or tokens.
- Embedded frames clamp height to **≤ 60% of viewport height**, debounce resize messages to suppress unbounded resize loops, and display visible host attribution chrome.

## 4. AppKit browser tabs

A placed `Browser` selects the macOS `browser` slice. Its declaration digest
identifies the view and its commands in the plan. The Apple builder verifies
that digest before generating the decoder and records the sources in the
release receipt. The macOS toolchain ships the browser provider alongside
the shared WebView source. Other targets refuse the view even when the
app sends no commands.
The local reader (LLP 1253.002) and jailed artifacts have no path to a
browser tab.

A macOS app with a collection is refused, because that engine has no entry
for the tab's commands.

Each mount owns one ephemeral store, history and page. A tab reports a
`src` that it cannot admit as its own failure and keeps its page, which is
empty before the first admitted address. Refusing the scene would close
every tab in the window. An empty `src` is no address and no failure. A
changed `src` navigates, also back to the address that was admitted before a
refused one. App-supplied HTTPS
origins and HTTP on 127.0.0.1 authorize navigations, including the final
response. A browser tab treats a scheme's default port and an omitted
port as the same origin. A main-frame link requesting a new window reports
its permitted URL to the host without creating another view. Hiding a mount retains it.
WebKit schedules background work. Teardown removes delegates and observers
and fences pending search and metadata results by mount and document.
An icon belongs to the document. It survives a same-document history change.
While WebKit loads a page the tab reports an empty icon so a new address
cannot carry the previous page's icon.

Run `cargo test -p contract --test it browser_panel_selects` for the saved
plan, target refusals and zero selected slices without a view. Run
`cargo test -p exact-apple-tool --test native_views appkit_browser_panel -- --ignored`
for two loopback tabs, isolated storage, history, page reports, zoom,
search, focus, a new-window request, a link and a redirect to another
origin, the origin of one tab in the other, refused and corrected addresses,
commands sent through the module host and teardown.

### App-owned controls

A macOS app can compose a private tab in a native view when its plan also
selects `Browser`. The Apple builder puts linked package providers before
app-owned providers, in plan order within each group. An app-owned
provider that imports `ExactWebview` compiles after it and can call
`makeBrowser` to get the instance and its WebKit view together. The caller
owns the instance until `destroy()`. There is no lookup by window or tag.

Only a caller that supplies a download delegate receives downloads.
A navigation must pass the tab's origin check and target the main frame.
The app owns the destination, redirect policy, user confirmation and
cancellation. Ordinary tabs cancel downloads. WebKit interrupts the load
when it hands off or cancels a download. That interruption produces no
load failure. Apps declare their providers' capabilities and approve
them in the manifest (LLP 1172.008.003).

Focusing a floating article makes the panel key so it receives keyboard
input and can present file sheets. Reading Room validates the filename
in the save sheet. WebKit requires a new file at the chosen URL.

Run `cargo test -p exact-module-schema --lib reading_desk_requires` for
grant refusals and `cargo test -p exact-apple-tool --lib reading_desk` for
provider order. On a Mac with an unlocked screen, run
`cargo test -p exact-apple-tool --test native_views reading_desk -- --ignored`
for provider composition, focused shortcuts in both windows, snapshots,
inspection, file sheets and redirect cancellation.

### An app-owned form check

LLP 1172.008.000 §3.1 reserves page automation for a separate provider
with `browser.automation`. The Form Check app exercises that boundary
with `local/webview-automation`. Only the selected provider links the
action code. It requires the grant in its interface and the app's manifest.
A normal `Browser` accepts no automation commands.

Each check owns a tab through `makeBrowser`. It accepts one HTTP loopback
form at the origin root. The app targets a field by ID on that mount. A
fixed script in an isolated content world receives the ID, operation and
text as WebKit arguments. It can click an enabled plain button, edit a
writable text input with autocomplete off or read up to 4,096 UTF-16 code
units of rendered text. It accepts no script from the page or the app.
WebKit can give the script call transient user activation. Dispatch input
and click events in a separate task and refuse the action if activation
is still present. One action runs at a time. Navigation and destruction
cancel pending replies.

An isolated listener forwards main-frame messages from that document.
It accepts at most eight strings in any one-second interval and at most
512 UTF-8 bytes per string.
Teardown removes the provider's handler from its own world. This example
covers three form actions. It provides no cross-tab lookup, remote endpoint
or general BiDi session.

Run `cargo test -p exact-module-schema --lib form_check_requires`
to check the grant. Run
`cargo test -p exact-apple-tool --test native_views form_check -- --ignored`
for field actions, message size and rate, tab isolation and teardown.
