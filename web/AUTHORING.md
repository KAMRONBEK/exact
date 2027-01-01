<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# Build a website

A website is an app directory with `app.json` and `app.contract`. Exact builds an HTML document for each route and adds script only where a page needs it. A site can [open without a connection](REFERENCE.md#open-without-a-connection) after one visit: add `"host": {"web": {"offline": true}}` to `app.json`. For a canvas that your own Rust and shaders draw, follow the [surface recipe](../contract/reference/docs/recipes/gpu-module.md). For a game, see [Package a game and its Contract HUD](#package-a-game-and-its-contract-hud).

To have a coding agent build the site, replace the first line of this prompt with your idea.

```prompt Build a website with Exact
Build this website with Exact: <describe the site and its pages>.

Read https://exact.expo.dev/docs/start.md to install `exact`, then https://exact.expo.dev/docs/start-site.md for routes, page metadata and static builds. Ask before installing any missing tools. Look up Contract's functions and tags in https://exact.expo.dev/docs/agents/contract-card.md, which is `contract/reference/CARD.md` in the Exact clone.

Write `app.json` and `app.contract` in a new directory:
- Declare each page under `routes nav:` with its path and `render=build`, and add `notfound render=build`.
- Give each page one `h1` and a `head` with its own `title` and `description`.
- Link to a page by its route's name, as in `link "About" href=path("about")`.
- Give each heading and link that a test reads a `testId`.

After each page, run `exact check web` and fix every error. For an example of an error, run `exact explain` with its ID, as in `exact explain type-unknown-name`. Add a test to `app.test.contract` that opens the page at its own path (for example, `at "/about"`) and checks its heading, then run `exact test`.

At the end, run `exact fmt --canonical` (and `exact verify` on macOS or Linux), then `exact --static-web build . --out dist`. To rebuild after you edit the app, run the same build command again. Do not add, change or remove files in `dist`, or the build can refuse. Confirm that each page's HTML in `dist` holds its text, title and description. Report what each command printed, and show me the files to open and edit.
```

## Start with one page

Write `app.json`. The top-level `name` supplies the document title, and `lang` sets its initial language unless the live page uses `setLocale`. The default is the language of the base `strings` table, or `en` without tables. The compiler reads `app.id` and `app.name` for the app's identity.

```json
{
  "name": "Field Notes", "lang": "en",
  "app": { "id": "com.example.fieldnotes", "name": "Field Notes" }
}
```

Write `app.contract`. Exact builds an HTML document for each route with a literal path and `render=build`. It writes the document for `/` to `index.html`.

```contract
routes nav:
  home "/" render=build

component App:
  view:
    text "Welcome"
```

Run `exact check web app.contract --jobs 2` to check the release and development pages with at most two threads working at once. The caller counts when it works and waits while workers project routes. Use `--jobs 1` to run one job at a time. The checker uses at most eight available threads even if you request more.

Run `exact --static-web build . --out dist` beside `app.json` and `app.contract`. `dist` must not exist before the first build. After the build succeeds, open `dist/index.html`. Run the same command again after an edit to replace `dist`. Do not add, change or remove files there, or the build can refuse.

While you edit, `exact dev web` serves a development build on loopback HTTP, opens it in your browser and rebuilds after each saved change. Add `--release` to serve the [release build](REFERENCE.md#preview-the-release-build) instead. To open it from another device on a trusted private IPv4 network, run `exact dev web --lan` and open the printed LAN address with this computer's LAN IPv4 address in place of the placeholder. [Some features need HTTPS](#serve-and-deploy) there. If a reverse proxy serves the preview at another address, set [`EXACT_DEV_PUBLIC_URL`](REFERENCE.md#preview-through-a-reverse-proxy) to the address that the command should print and open.

## Add pages

Replace `app.contract` with this example to publish `/about` at `about/index.html`. The `notfound render=build` route supplies the content for `404.html`. If you omit that route, Exact writes a default 404 page.

```contract
routes nav:
  home "/" render=build
  about "/about" render=build
  notfound render=build

component App:
  view:
    column:
      if top(nav).name == "about":
        head title="About" description="Who keeps the field guide" image="/about.png" canonical="https://example.com/about" robots="noindex"
        h1 "About"
        text "## The field guide" markup="markdown"
      elif top(nav).name == "notfound":
        h1 "Page missing"
      else:
        h1 "Field Notes" line-height=1.5
        link href=path("about"):
          text "About this site"
        column role="list":
          text "One entry" role="listitem"
        text#email-label "Email"
        input type="email" aria-labelledby="email-label"
        input type="text" aria-label="Short message"
        text "Open daily at 12:30" color="light-dark(#18202a, #eaeef2)"
```

Place a `head` node in a page's view to set its `title`, `description`, `image` (the `og:image` preview), `canonical` and `robots` fields. Exact prints them in the page's HTML and updates them when state or navigation changes a value or shows a different `head`. If several heads are visible, the deepest one wins for each field. At the same depth, the later one wins. If no head sets a title, Exact uses `name` from `app.json`. It removes other metadata tags when their fields disappear. `image` and `canonical` accept the same URLs as `image` and `link href`. For a local preview such as `image="assets/cover.png"`, set `app.origin` in `app.json` to the public site origin, for example `https://example.com`. Exact publishes the file and writes its absolute URL in `og:image`. Without `app.origin`, the build refuses a `head` that can name a file in `assets/`. If state supplies such a path later, the page keeps its last image. Other relative URLs stay relative. For site-wide tags, [set `host.web.head` and add request origins to `host.web.csp`](../contract/reference/APP-JSON.md#add-tags-to-every-page) in `app.json`. On server-driven screens, keep only metadata, discovery links and scripts from `assets/` files, and omit `host.web.csp`.

Keep route paths, redirect sources and `web_entries` outside the directories and root files Exact generates. The build names the reserved prefix if a URL conflicts. For example, `/regions/map` would share a directory with scripts, while `/regions-map` is available.

## Routes with parameters

A parameterized route without static `pages=` publishes one HTML shell for the entire pattern. For a matching address such as `/entries/one`, the server finds the shell in the published `routes.json` and sends it with HTTP status 200. The browser uses the requested address to render the route. **A plain file server, such as `python3 -m http.server`, does not read `routes.json` and answers these addresses with 404.** To try the published folder, use [the server in the checkout](#serve-and-deploy). On your own host, add one rewrite for each row of `routes.json` that has a `pattern` and a `document`: `{"pattern":"/entries/:id","document":"routes/1.html"}` means that `/entries/` and any one segment get `/routes/1.html` with status 200, without a redirect. A build can renumber these files, so update the rewrites with each publication. If one document serves every path, a single stack can [slide between pages](REFERENCE.md#slide-between-pages-in-one-document) on push, Back and Forward. A Rust server can instead [send an anonymous page with its HTTP data already visible](REFERENCE.md#request-rendering).

```contract
routes nav:
  home "/" render=build
  entry "/entries/:id" render=request

component App:
  view:
    column:
      text top(nav).url
      link href=path("entry", "one"):
        text "First entry"
```

- **Names.** A `routes` declaration reserves the type name `Entry`. Common helpers include `parseNumber`, `toFixed`, `sum`, `first`, `round`, `min`, `max`, `slice`, `split`, `filter`, `map`, `concat`, `includes`, `trim`, `toLowerCase`.
- **Path segments.** A route literal can hold a space or an escape, as in `/a%20b`. See how the [publisher and static host handle escapes and redirects](REFERENCE.md#escaped-paths-and-redirects).
- **Sites sharing an origin.** You can serve the output of two apps together when they share no route, no file name in `assets/` and no picture name in `modules/web`. The scripts of `app.ts`, `modules/web`, packages and gestures have the hash of their contents in the address, so neither app loads the other's. A `local/*` module gets the address of a file in `modules/web` with [`moduleURL`](../modules/AUTHORING.md#build-a-widget). Keep one `404.html` for the origin, and one `routes.json` if a server reads it. If another site serves everything under `/docs` and the single path `/de`, add `"web_routes": {"external_paths": ["/docs"], "external_exact": ["/de"]}` to `app.json`. Serve those requests before the app's fallback. The browser loads `link href="/docs"`, `` link href=`/docs/${slug}?from=home#start` `` and `link href="/de?from=app#top"` as documents. The publisher skips these links. Only root-relative links qualify. A prefix must end before a slash, query, fragment or the end of the link. Write that boundary before any interpolation. An exact path must equal the link's path up to its query or fragment, so `/de/` and `/de/whois-lookup` stay local. Relative links, full URLs, `/docstore` and `/d%6Fcs` keep their usual checks. A backslash, percent sign, ASCII space or control character, or a `.` or `..` segment anywhere in the path also keeps the link local. Queries and fragments pass through unchanged. Use nonempty segments made of ASCII letters, digits and `-._~`, excluding `.` and `..`. Only `external_exact` accepts `/`. Exact refuses reserved paths, entries that overlap each other and any path that a local route, redirect or published file serves. See [paths another site serves](../contract/reference/APP-JSON.md#paths-another-site-serves) for page lists and redirects.
- **Addresses and parameters outside the table.** Without a `notfound` route, a link whose address comes from state or a response can point outside the table, for example `/files/report.pdf`. The browser opens it as a document. With a `notfound` route, that page opens instead, so also declare the files in `web_routes.external_paths`. Ads, mail and analytics tools add parameters such as `_gl`, `fbclid` and `utm_source` to a link. The address still opens its page. Exact drops each parameter that the route does not declare, so `top(nav).url` never holds it, and takes it out of the address bar at the latest when the page's router starts. To read one, declare it on the route: `product "/product" ?utm_source: string = ""`. `exact check` refuses a declared name that begins with `_`. A link inside the app may use only declared parameters. A web module or an `async` script that reads `location.search` after the router has started finds only declared parameters. So that analytics count `utm_source`, send `performance.getEntriesByType("navigation")[0].name`, the full address the person opened, as the address of the first page view. It stays the same while the document is open, so use `location.href` for later ones.
- **Overlapping routes and separate loading.** See [overlapping routes](REFERENCE.md#overlapping-routes) for how to order routes that match one URL and which arguments `path()` accepts. To keep a rarely opened route out of every other page, add `"web_routes": {"separate": ["admin"]}` to `app.json` and draw it in its own `if top(nav).name == "admin"`. The release build fails if another page still carries it. See [the details](../contract/reference/APP-JSON.md#routes-that-load-separately).
- **Static page sets.** To prerender one document per slug, declare `render=build pages=<expr>` on a route with one parameter. The expression returns a `string[]` at build time. For example, load `data items: Item[] from "./items.json"` and write `pages=items.map(i => i.slug)`. The app can list up to 32,768 pages on one route or across several routes. Literal routes do not count. A page that needs no live bindings is a static page, described below. Unlisted slugs fall through to `404.html`, and `--previous` builds require a `redirect` before removing a published slug. The `"web_host": "exact-path"` setting accepts static page sets and refuses external `pages=source(...)` calls and open parameterized routes.
- **Build-time data.** Declare a finite list of URLs in `web.url_states` and map request URLs to response files in `web.snapshots`. See the [snapshot example](../apps/web-fixture/products) and the [URL snapshots guide](REFERENCE.md#url-snapshots).

## When a page ships script

- **Static pages.** Links and browser controls can work without app script. A tab list can still need script for keyboard focus, and a page that another page of the app opens without loading a document has about 100 bytes of script for Back after a reload. For an internal `link` that opens in the same tab, Exact can skip the `navigate` action when it always passes the link address to `push` or `go` on the router. It may also reset a state without `persist` to its literal starting value. If the action can fail, [send the visitor to sign in](INTERACTIONS.md#send-links-to-a-sign-in) or do other work, the page keeps the script that runs it. Measure a release build because `--dev` can add inspection code.
- **Interactive regions.** Exact puts the initial text or field value in the HTML and updates the existing DOM after activation. In the [counter example](../apps/web-fixture/counter), a press updates `/counter` while `/` stays static. From the checkout, run `exact --static-web build apps/web-fixture/counter --out dist-counter --json`. Compare the `raw` and `brotli` byte counts for `index.html` and `counter/index.html` in `result.files`.
- **Live data and browser sessions.** When every route has `render=build` and nothing in the app needs a session, each page is a document of its own. Its HTML shows what the view draws before the data arrives. Its script reads only the resources, sends only the mutations and follows only the event streams that this page uses, so a page without any has no script for them. For example, a blog can show a live list on its home page while its articles stay static. A `task` of `App` runs on every page. A link between two such pages loads the next document, so `state` starts again there unless you declare it `persist`. A resource that holds one record, or one answer for each item of a list, gives the app a session, and then all its pages carry the script. Parameterized routes, live URL bindings and navigation actions use a session to track the route. Supported visit state, live resources and controls can share it. Bindings and actions determine which code ships. Build errors point to the source when available. See [browser interactions](INTERACTIONS.md) for early input, editor shortcuts and dialog dismissal. The same guide shows how to [read selected words](INTERACTIONS.md#show-selected-words), [show a tooltip](INTERACTIONS.md#show-a-tooltip) and [check when an embedded preview is ready](INTERACTIONS.md#preview-another-app).
- **Translated text.** In the [texts example](../apps/web-fixture/texts), the HTML carries the base table's text. The page tries `navigator.languages` in order, matching each tag before moving on to the next. For example, it tries `de-AT` and then `de` before considering a second language. When a different `strings/<locale>.json` table matches, the page fetches `/exact-texts/<locale>.json` from the site root and updates the labels. The file also has the date and number formats of that language, so the startup script has neither the texts nor the formats of another language. A page requests a language when it first shows it. With at least 4 KB of base texts, [each view loads its own](../docs/site/pages/contract.md#translated-text). An app with `host.web.offline` also downloads the files of every language when it installs its offline copy. By default the page follows `languagechange`. To [add a language picker](../docs/site/pages/contract.md#translated-text) to a live standalone page, call `setLocale("de")` in an action. This choice overrides the browser language until `setLocale("")` clears it. When browser storage is available, the page saves the choice for new tabs and each tab keeps its own language on reload. A page that uses only `exactTime().resolvedLocale` to choose its text follows the same selection without fetching messages. The document's `lang` changes with the labels. If any table reads right to left, `dir` follows the selected table. An embedded page or fragment that switches tables sets both attributes on its own root. With one table, set them on the mount element. A key the selected table lacks shows the base text, so a `de-AT` browser shows `Add`. Deploy the `exact-texts/` files with the pages. To see an edit of a translation without a reload, follow [edit a translation while the page runs](REFERENCE.md#edit-a-translation-while-the-page-runs).
- **Data layers and `app.ts`.** The [web data guide](DATA.md) covers declared sources, porting TypeScript logic, routed saves and recovery. Use [typed runs for a feed](DATA.md#formatted-replies-and-ordered-history) or [live Markdown for a selected document or a keyed transcript](DATA.md#preview-a-selected-markdown-document). The [streaming example](DATA.md#follow-a-declared-stream) receives ordered events on one connection.

Keep `children` in one place when a shared scroller uses different events on Android and the web. This panel reads offsets on Android. On the web it watches the last pixel of the list. The web build leaves out the `scroll` listener and its frame callback because the only statement in `moved` runs on Android.

```contract
type Page = { platform: string }

component App:
  view:
    ScrollPanel():
      for n in range(20) key=n:
        text `Note ${n + 1}` height=32 flex-shrink=0

component ScrollPanel:
  slot
  resource page = exactPage() as shape Page
  state more = true
  action moved(x: number, y: number, e: ScrollEvent):
    if page.platform == "android":
      more = y + e.clientHeight < e.scrollHeight
  action seen(e: IntersectionObserverEntry):
    more = !e.isIntersecting
  view:
    column:
      scroll height=160 scroll=moved:
        children
        if page.platform == "web":
          view height=1 flex-shrink=0 intersect=seen
      if more:
        text "More below"
```

The same rule applies to `scrollend`, `scrollsnapchange`, `resize`, `intersect` and other events that only report a change. For an action prop, Exact checks every caller. If any caller supplies an action that can run on the web, the component keeps its listener. A condition that depends on state also keeps the listener. So does an explicit argument on the binding or the action prop, because evaluating it can fail.

## Read the browser clock and color scheme

- **Clock (`exactTime()`).** Declare `resource clock = exactTime()` in a standalone page. In an action, `clock.epochAtZero + performanceNow()` gives the current Unix time in milliseconds (one elapsed sample per action). The clock also provides `utcOffset` (minutes east of UTC), `locale`, `formatLocale`, `resolvedLocale` (the selected strings table, or the browser’s language without tables), `direction` (`"ltr"` or `"rtl"`, as the document’s `dir`), `timeZone`, `firstDayOfWeek` (1 for Monday to 7 for Sunday, from `formatLocale`, or 7 if the browser has no week data) and a random `seed` shared by the page’s clock declarations. The [dates and days recipe](../contract/reference/docs/recipes/dates-and-days.md) builds a week from `firstDayOfWeek`. For a heading such as “Tomorrow”, use `formatDay(then, now, clock.timeZone, "section")`. Each Unix timestamp in milliseconds gets the offset of the zone at that time, so the day stays right when the clocks change. The web supports all [four day label styles](../docs/site/pages/contract.md#the-date). The functions for dates, times and numbers follow the selected [strings table](../docs/site/pages/contract.md#translated-text), or en-US without tables.
- **Viewport (`exactViewport()`).** Declare `prefersColorScheme: string` (`"light"` or `"dark"`, updating on change) and `devicePixelRatio: number` (which can be fractional and can change at the same CSS width). The viewport also reports `width`, `height`, `pointer`, `hover`, `anyPointer`, `anyHover`, `visualViewport`, `orientationType` and `orientationAngle` (from `screen.orientation`), `displayMode`, [`fullscreen`](../docs/site/pages/windows.md#show-the-window-full-screen), `prefersReducedMotion`, `prefersReducedTransparency`, `prefersContrast`, `devicePosture`, `horizontalViewportSegments`, `verticalViewportSegments`, `segments` and `keyboardHeight` (in CSS pixels, estimated from the visual viewport at normal zoom when keyboard geometry is absent). The web always reports `"unknown"` for `screenReader` and `false` for `accessibilityTextSize`, `arrangementAvailable`, `liquidGlassAvailable`, `differentiateWithoutColor` and `showBorders`. The `number` fields `safeAreaTop`, `safeAreaRight`, `safeAreaBottom` and `safeAreaLeft` follow the document’s CSS `env()` values in CSS pixels even at a fixed window size. Inside a sheet, use `var(--exact-safe-area-inset-top)` and the matching edge variables for the sheet’s own clearance. If the `viewport-fit` of a shared root reads state or a resource, set a fixed fit for the browser in `app.json`: `"web_viewport_fit": "auto"`, `"contain"` or `"cover"`. The browser reads the fit before layout. Fragments inherit the enclosing document’s fit.
- **Page (`exactPage()`).** Use an unconditional `exactPage()` resource for `platform`, `navigationType`, `canShare`, [`canShareFiles`](DATA.md#share-a-file), `canSharePictures` and [`screenCaptured`](../modules/BUILTINS.md#keep-a-screen-out-of-screenshots) (both always `false`), [`pictureInPictureEnabled`](INTERACTIONS.md#float-a-video), `visibilityState`, `hasFocus`, `onLine` and `name` (the tab's `window.name`). The web refuses the other [page fields](../modules/BUILTINS.md#page-fields). `visibilityState`, `hasFocus` and `onLine` follow browser events, and `onLine` cannot tell whether your service is reachable. Gate a read on `current(page)` to wait for the first browser sample. The same check works for the viewport and clock.

## Elements and styles

The [element and style reference](ELEMENTS-AND-STYLES.md) lists the HTML and CSS for each Contract spelling. It has examples of [text, dates, images and lists](ELEMENTS-AND-STYLES.md#text-dates-images-and-lists), [form controls](ELEMENTS-AND-STYLES.md#form-controls), and [themes and animation](ELEMENTS-AND-STYLES.md#themes-and-animation). Some properties, values and interactions have further limits. Omit unsupported CSS such as `float`. For build errors, see the [refusal codes](REFERENCE.md#refusals).

### Publish gestures

Bind `dblclick` to a control with `gesture="tap(taps=2)"` to handle its second tap (tracked per mounted control, including in `if` branches and keyed rows). The action can [read where the tap lifted](REFERENCE.md#double-taps-and-the-motion-module). The build requires a matching `gesture` on the element that handles `dblclick`, `longpress`, `swipeleft`, `swiperight` or `detentrelease`. For `transformgeometry`, use `transformDragFor` and omit `gesture` on the handle. Gesture builds include `exact-motion.<hash>.mjs` and `motion.<hash>.wasm`. The publisher builds missing WebAssembly offline. From a checkout, install the `wasm32-unknown-unknown` Rust target and fetch the locked crates first. For a standalone publisher, set `EXACT_WEB_MOTION_WASM` to the path of `exact_web_motion.wasm` from the matching checkout. The reference gives [the command that builds it](REFERENCE.md#double-taps-and-the-motion-module).

## Serve and deploy

Run `exact --static-web build APP --out dist` again after an edit to replace the last build in `dist`. The build refuses and names the file if you added or changed one there, so keep your own files outside `dist`. For links with literal paths, serve `dist` over HTTP and return `404.html` with status 404 for unknown paths. Serve the shell of a [route with a parameter](#routes-with-parameters) with status 200. Publish content-hashed files before the documents that reference them, as [deployment](REFERENCE.md#deployment) describes. Serve them compressed: a page's script is part of its HTML, so an app's page can be hundreds of kilobytes. The build prints the size of the largest page as it is and compressed. From an [Exact checkout](../README.md#install), run `exact --static-web build APP --out dist --json > dist.json` and then `bun web/serve/serve.mjs --publication dist`. The server reads the build record in `dist.json`, so save a new record with every build, and sends each document’s Content Security Policy. It also reads `dist/routes.json`, which maps each address to its document, so an inner page opens from its own address and after a reload. A server that does not read the file, such as a plain file server, returns 404 for an address with a parameter. Many plain file servers send `/about` to its folder, `/about/`. The page then opens the route `/about` and takes the slash out of the address. Only this device can connect by default. Pass `--lan` to listen on all IPv4 interfaces. Browsers keep some features for [secure pages](https://developer.mozilla.org/en-US/docs/Web/Security/Secure_Contexts), which come over HTTPS or from `localhost`. Over plain HTTP from another device a page opens and loads its data, but `copyText`, `share`, account sign-in, `host.web.offline`, the camera, WebGPU and `crypto.randomUUID()` in `app.ts` do not work. To open pages with their data, add `--page-data https://example.com` with the origin visitors use. For a page with routes, the server makes the `GET` requests the page would make first and adds the JSON to the page, which saves the visitor a round trip. It asks without the visitor's cookies, on every visit, and waits at most 250 ms. Use it only where that data is the same for every visitor who isn't signed in, whatever their language or place. The browser makes any request the server couldn't answer.

## Package a game and its Contract HUD

For one WGSL fragment shader without a game, use the [shader recipe](../contract/reference/docs/recipes/gpu-shader.md). Package a game and its Contract HUD from a checkout with the [game toolchain](../game/GUIDE.md) installed. The command builds a release by default; add `--check` to enforce the page's recorded size and tier, `--development` for a debug build, or `--serve --port 8088` to play locally. Choose a new directory or the previous game publication; a failed build leaves the publication in place.

```sh
bun install --frozen-lockfile
bun web/game/build.mjs apps/plant-life --toolchain stable --out target/garden
bun web/game/build.mjs apps/vector-swarm --toolchain stable --out target/swarm
```

An app declares one surface in `app.json`, for example `"worlds": {"arena": "exact-game-example"}`. Use the same surface in `canvas surface=arena()`, `exactSurface("arena")` and `postMessage(text, "arena")`. Give the game workspace one embedded page whose package is `exact-game-example-contract-web`. Its `page.mjs` supplies the page name, `embed.command`, key bindings and any asset bake. The game accepts text on the command topic and publishes the HUD as a `hud_json` string. The app needs no packaging script.

### Mount a built game

Put the game’s built directory inside the app and declare the name used by the Contract canvas in `app.json`. The directory must contain the game builder’s `bridge.json`, `embed.mjs` and the files listed in the manifest. The publisher copies those files together under a content address. Changing any listed file changes the import URL. A standalone live page runs the app-local bundle as supplied.

```json
{"web_worlds":{"world":{"dir":"worlds/preview"}}}
```

- **Subpath hosting (`url_prefix`).** If you serve the publication under `/games/vfx/`, set `"url_prefix": "/games/vfx"` beside `dir`. The canvas loads its module and readiness file from `/games/vfx/worlds/` even on nested routes while the output directory still contains `worlds/`. Omit the prefix for origin-root hosting. Use a leading slash and ASCII segments (`a-z`, `A-Z`, `0-9`, `-`, `_`, `.`, `~`); a trailing slash is optional, while empty segments, `.` and `..` are invalid.
- **Waiting for a build (`wait_for_bundle`).** To open an editor during a game build, add `"wait_for_bundle": true` beside `dir` and put the declared `bridge.json` there first. When the game finishes, republish to a fresh directory at the same origin (deploying content-addressed files before `worlds/ready/`): an open editor picks up the bundle without a reload unless the manifest’s input shapes or file list changed.
- **Content policy.** When the build records policies for the app’s pages, for example because `app.json` has `host.web.csp`, a game that lists `worker.mjs` in `bridge.json` adds `worker-src 'self'` to each of them. An app that starts no worker keeps `worker-src 'none'`. A page that [loads a model into its running game](../game/guide/WEB.md#load-a-model-into-a-running-world) may also fetch `blob:` URLs. A game with sound also lists `mixer.wasm`. The page itself compiles that file, so the game adds `'wasm-unsafe-eval'` to `script-src`. On a site with recorded policies, `web/serve/static-publication.mjs` answers 404 for an HTML page inside the game’s bundle, because it has no policy.
- **Motion.** A game that [takes a shake](../game/guide/WEB.md#ask-from-an-app-written-in-contract) needs the `device.motion` grant. The build then reports a `permissions_policy`, which `web/serve/serve.mjs` sends with each HTML page. On another server, send it as the `Permissions-Policy` header.
- **Whole-game pages.** A whole-game page may combine `devices: true` and `embed` in `page.mjs` so the game gets device bindings while Contract keeps its shortcuts and HUD. In a development build, listen for the bubbling `exactgameframe` event on the canvas to read `event.detail`.

```contract
type Count = { count: number }
type Hud = { count: Count }
component App:
  resource hud = exactSurface("world") as shape Hud
  state problem = ""
  action startupError(reason: string):
    problem = reason
  action add:
    postMessage("add 7", "world")
  view:
    column:
      canvas surface=world(every=1) width=320 height=180 aria-label="Preview" error=startupError:
        button "Add" press=add
      text hud.count.count.toString()
      text problem
```

The arguments of `world(every=1)` are the game’s start options, which only a game under `web_worlds` takes. The other hosts, and a game that only `worlds` names, refuse them.

This example uses the bridge fixture’s `count` publication and text command. A canvas `message=` action takes one string containing a JSON object with the game’s `topic` and `payload`. The HUD inside the canvas takes input after the first record arrives. Removing the canvas closes its game. Put controls that must work during startup outside the canvas.

Use `sendGameMessage("world", "topic", value)` for a named input. The publisher checks the topic and the Contract payload type against the bundle’s `bridge.json`. Record fields match by name, including nested records and lists. For the counter game, these two messages add 12 and emit two `added` edits in order.

```contract
type Delta = { amount: number }
component App:
  action addBoth:
    sendGameMessage("world", "commands", "add 7")
    sendGameMessage("world", "add", Delta(amount=5))
  view:
    canvas surface=world() width=320 height=180:
      button "Add both" press=addBoth
```

- **Delivery and errors.** An accepted action sends captured values in statement order. Game-side value refusals (such as an integer outside range) reach the canvas’s `error=` handler; `message=` receives game edits as JSON with `topic` and `payload` (nonfinite floats or 64-bit integers outside the safe range raise a canvas error, and later edits still arrive). Older bundles still accept text through `postMessage`; rebuild with input declarations for named sends.
- **Retries.** For [app-controlled retries](GAME-INPUT.md), pass a fourth string argument such as `sendGameMessage("world", "edit", patch, revision.toString())`. The canvas reports a blocked send by topic and ID, then sends `inputReady` when space returns so the app can choose what to retry.
- **Backing buffer scale.** Bind `canvas surface=world(renderScale=scale)` to numeric state such as `state scale = 1` (finite, `> 0` and `<= 4`; invalid values trigger `error=`). Changing `scale` resizes the backing buffer without restarting the worker or changing CSS size, and new mounts start at the current scale. Read the buffer size with `resource pixels = exactCanvasPerformance("world") as shape Size` (`pixelWidth: number?`, `pixelHeight: number?`), which are absent until ready and after retirement; other optional performance fields have no samples in this publisher.
