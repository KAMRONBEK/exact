//! The apps that `request_adoption.rs` publishes, as edits of one fixture.

pub(super) const FIXTURE: &str = include_str!("app.contract");

pub(super) fn replace(source: &str, edits: &[(&str, &str)]) -> String {
    edits.iter().fold(source.to_owned(), |source, (from, to)| {
        assert_eq!(source.matches(from).count(), 1, "{from}");
        source.replacen(from, to, 1)
    })
}

const LIST: &str = r#"        for one in more key=one.name:
          text one.name testId=`more-${one.name}`
        text current(item) ? "current" : "stale" testId="current"
"#;
const GATE: &str = r#"source gate() -> Access:
  url "https://shop.example/api/access/now"
"#;

/// A guard that waits for an answer.
pub(super) fn guard(source: &str) -> String {
    let access = "  resource access = gate() as shape Access else empty()\n";
    let guarded = "render=request:\n      when access.open else redirect shop\n";
    replace(
        source,
        &[
            ("render=request\n", guarded),
            (
                "type Stock",
                "type Access = {\n  open: bool,\n}\ntype Stock",
            ),
            ("source stock", &format!("{GATE}source stock")),
            ("  resource item", &format!("{access}  resource item")),
        ],
    )
}

/// A keyed family and a reader of `current` behind the guard.
pub(super) fn guarded_list() -> String {
    let more =
        "  resource more = product(id) for id in (open ? [\"1\", \"2\"] : []) as shape Product\n";
    replace(
        &guard(FIXTURE),
        &[
            ("  action again", &format!("{more}  action again")),
            (
                "        SaveButton()\n",
                &format!("{LIST}        SaveButton()\n"),
            ),
        ],
    )
}

/// Enough view for a script that loads by itself.
pub(super) fn lazy() -> String {
    let part = |i| {
        format!("        column gap=4:\n          text \"Part {i}\" font-size={}\n          text item.name\n", 12 + i % 5)
    };
    let parts: String = (0..360).map(part).collect();
    let back = "        link href=\"/\" testId=\"back\"";
    replace(&root_state(), &[(back, &format!("{parts}{back}"))])
}

pub(super) const ADD: &str = r#"source add(id: string) -> Cart:
  url "https://shop.example/api/cart/{id}"
  method "POST"
  body json
"#;

/// A mutation, and a button on each page. The pages load what they share from files.
pub(super) fn mutation(source: &str) -> String {
    let buy = "  state bag = 0
  mutation added as shape Cart then counted
  action buy:
    send added = add(route.params.id)
  action counted:
    match added:
      case some(cart):
        bag = cart.count
      case none:
        bag = bag
  state seen = 0
  action see:
    seen = seen + 1
";
    let button = "        text `No. ${route.params.id}` testId=\"id\"
        button press=buy testId=\"buy\":
          text `Bag ${bag}`
";
    let back = "        link href=\"/\" testId=\"back\"";
    let see = "        button press=see testId=\"see\":\n          text `Seen ${seen}`\n";
    let open = "        link href=\"/products/7\"";
    replace(
        source,
        &[
            (
                "type Stock",
                "type Cart = {\n  count: number,\n}\ntype Stock",
            ),
            ("source stock", &format!("{ADD}source stock")),
            ("  action follow", &format!("{buy}  action follow")),
            (back, &format!("{button}{back}")),
            (open, &format!("{see}{open}")),
        ],
    )
}

/// The metadata and the reason of a failure, which the page and the client both show.
pub(super) fn told() -> String {
    let left = r#"text failed(shelf) ? "Ask in the shop" : `${shelf.left} left`"#;
    let why = r#"text (match failure(shelf) { case some(f) => `${f.code}:${f.reason}`, case none => `${shelf.left} left` })"#;
    let head = "      if open:\n        head title=item.name description=`About ${item.name}`\n";
    replace(FIXTURE, &[(left, why), ("      if open:\n", head)])
}

/// The stock is asked with a number that is not finite.
pub(super) fn numbered(source: &str) -> String {
    replace(
        source,
        &[
            ("source stock(id: string)", "source stock(id: number)"),
            ("stock(route.params.id)", "stock(0 / 0)"),
        ],
    )
}

/// A press asks the stock with a number that is not finite.
pub(super) fn numbered_later() -> String {
    replace(
        &paged(),
        &[
            ("source stock(id: string)", "source stock(id: number)"),
            ("stock(route.params.id)", "stock(odd ? 0 / 0 : 1)"),
            (
                "  action again:\n",
                "  state odd = false\n  action again:\n    odd = true\n",
            ),
        ],
    )
}

/// The list is asked with a number that is not finite.
pub(super) fn numbered_pages() -> String {
    replace(
        &paged(),
        &[
            ("reviews(id: string,", "reviews(id: number,"),
            ("reviews(route.params.id,", "reviews(0 / 0,"),
            (
                "text `${shown.length} reviews`",
                "text failed(feed) ? \"No reviews\" : `${shown.length} reviews`",
            ),
        ],
    )
}

/// The browser stores the answer for its next visit.
pub(super) fn kept() -> String {
    let item = "as shape Product else empty()";
    replace(FIXTURE, &[(item, &format!("{item} keep"))])
}

/// A list whose later pages the reader asks for.
pub(super) fn paged() -> String {
    let types = "type Review = {\n  text: string,\n}\ntype Reviews = {\n  items: Review[],\n  next: string?,\n}\ntype Stock";
    let source = r#"source reviews(id: string, cursor: string) -> Reviews:
  url "https://shop.example/api/reviews/{id}/{cursor}"
source stock"#;
    let feed = r#"  resource feed = reviews(route.params.id, cursor ?? "first")
    pages cursor: string
    next page => page.next
    limit 3
    when open
  derive shown = feed.map(page => page.items).flat()
  action further:
    more feed
  action again"#;
    let rows = r#"        for one in shown key=one.text:
          text one.text
        text `${shown.length} reviews` testId="count"
        button press=further testId="more":
          text hasMore(feed) ? "More" : "End"
        SaveButton()
"#;
    replace(
        FIXTURE,
        &[
            ("type Stock", types),
            ("source stock", source),
            ("  action again", feed),
            ("        SaveButton()\n", rows),
        ],
    )
}

/// The stock asks again by itself.
pub(super) fn live() -> String {
    let stock = "  url \"https://shop.example/api/stock/{id}\"\n";
    replace(FIXTURE, &[(stock, &format!("{stock}  live\n"))])
}

/// The name is also Markdown, which the page reads itself.
pub(super) fn markdown() -> String {
    let marked =
        "        text item.name markup=\"markdown\" testId=\"marked\"\n        SaveButton()\n";
    replace(FIXTURE, &[("        SaveButton()\n", marked)])
}

/// The answer chooses one image and gives the address of another.
pub(super) fn hero() -> String {
    let images = r#"        if item.price > 0:
          image "https://shop.example/sale.png" alt="Sale" fetchpriority="high"
        else:
          image "https://shop.example/draft.png" alt="Draft" fetchpriority="high"
        image `https://shop.example/photo-${item.price}.png` alt="Photo" fetchpriority="high"
        SaveButton()
"#;
    replace(FIXTURE, &[("        SaveButton()\n", images)])
}

/// A bar as wide as the price, which a press makes wider. The build writes the static page for an
/// unknown address last, and that page has no canvas.
pub(super) fn drawing() -> String {
    let wider = "  state extra = 0\n  action widen:\n    extra = 60\n  action again";
    let bar = r#"        canvas surface=bar(item.price + extra) width=120 height=40 aria-label="Price"
        canvas surface=pixels(1) width=8 height=8 aria-label="Swatch"
        button "Widen" press=widen testId="widen"
        SaveButton()
"#;
    replace(
        FIXTURE,
        &[
            (
                "render=request\n",
                "render=request\n  notfound render=build\n",
            ),
            ("  action again", wider),
            ("        SaveButton()\n", bar),
        ],
    )
}

/// Fills a red rectangle as wide as the argument and as high as the canvas.
pub(super) const BAR: &str = r#"(func (export "draw_run") (param $input i32) (param i32) (param $out i32) (result i32)
    (f64.store offset=16 (local.get $out) (f64.load offset=24 (local.get $input)))
    (f64.store offset=24 (local.get $out) (f64.load offset=8 (local.get $input)))
    (i32.store offset=32 (local.get $out) (i32.const 0xff0000ff))
    (i32.store offset=36 (local.get $out) (i32.const 1))
    i32.const 1)"#;

/// The same pages with one published document between them.
pub(super) fn client(source: &str) -> String {
    replace(source, &[("render=build", "render=client")])
}

/// Enough view on the other route for a page to load that view by itself.
pub(super) fn split() -> String {
    let rows: String = (0..90)
        .map(|i| format!("        text \"Offer {i}\"\n"))
        .collect();
    let open = "        link href=\"/products/7\"";
    replace(
        &mutation(&root_state()),
        &[
            (open, &format!("{rows}{open}")),
            ("      if open:", "      if top(nav).name == \"product\":"),
            ("      else:", "      if top(nav).name == \"shop\":"),
        ],
    )
}

/// A page in separate scripts whose rows all come from the answers.
pub(super) fn split_list() -> String {
    let more =
        "  resource more = product(id) for id in (open ? [\"1\", \"2\"] : []) as shape Product\n";
    let back = "        link href=\"/\" testId=\"back\"";
    let rows = "        for one in more key=one.name:\n          text one.name testId=`more-${one.name}`\n";
    replace(
        &split(),
        &[
            ("  action follow", &format!("{more}  action follow")),
            (back, &format!("{rows}{back}")),
        ],
    )
}

pub(super) fn forms() -> String {
    let actions = r#"  state sent = ""
  state draft = "initial"
  action edit(value: string):
    draft = value
  action saveDraft:
    sent = sent + draft
  state locked = false
  action lock:
    locked = true
  action sendName:
    sent = sent + "N"
  action signIn:
    sent = sent + "P"
  action copy:
    copyText("copied")
  action follow"#;
    let fields = r#"        input autocomplete="username" aria-label="Name" submit=sendName
        input type="password" autocomplete="current-password" aria-label="Password" submit=signIn
        button "Lock" press=lock
        input aria-label="Message" disabled=locked submit=sendName
        input aria-label="Copy" submit=copy
        input aria-label="Mixed" press=copy submit=sendName
        button "Snapshot" press=saveDraft
        input aria-label="Later" value=draft input=edit
        text sent testId="sent"
        link href="/""#;
    replace(
        &client(&split()),
        &[
            ("        text \"Offer 0\"", "        text device.pointer"),
            ("component App:", "type Device = { pointer: string }\ncomponent App:\n  resource device = exactViewport() as shape Device"),
            ("  action follow", actions),
            (r#"        link href="/""#, fields),
        ],
    )
}

pub(super) fn drafts(source: &str, persist: &str) -> String {
    let state = format!(
        r#"  state draft = ""{persist}
  state kept = ""
  action edit(value: string):
    draft = value
  action keep:
    kept = draft
  action follow"#
    );
    let view = r#"        if item.name != "":
          input aria-label="Draft" value=draft input=edit
          button "Keep" press=keep
          text `${draft}/${kept}` testId="draft"
        link href="/""#;
    replace(
        source,
        &[
            ("  action follow", &state),
            (r#"        link href="/""#, view),
        ],
    )
}

pub(super) fn controls() -> String {
    let state = r#"  state draft = ""
  state presses = 0
  action count:
    presses = presses + 1
  state always = false
  state here = false
  action chooseHere(value: bool):
    here = value
  state available = false
  action toggle(value: bool):
    always = value
  action mark(value: bool):
    available = value
  state checked = false
  state choice = "a"
  state failures = 0
  state loads = 0
  action edit(value: string):
    draft = value
  action tick(value: bool):
    checked = value
  action choose(value: string):
    choice = value
  action fail(message: string):
    failures = failures + 1
  action loaded:
    loads = loads + 1
  action again"#;
    let view = r#"        if item.name != "":
          input aria-label="Search" value=draft input=edit
          input type="checkbox" checked=checked change=tick aria-label="Ready"
          select value=choice change=choose aria-label="Choice":
            option "Alpha" value="a"
            option "Beta" value="b"
          details:
            summary "More"
            text "Extra"
          scroll height=40 overflow="auto" testId="pane":
            column height=300 flex-shrink=0:
              text "Tall"
          image "/missing.png" loading="eager" alt="Missing" error=fail
          image "/picture.svg" loading="eager" alt="Picture" load=loaded
          text `${draft} ${checked} ${choice} ${failures} ${loads}` testId="result"
        input type="checkbox" checked=here change=chooseHere aria-label="Here"
        text `Here ${here}` testId="here"
        if item.name != "Hidden":
          input type="checkbox" checked=available change=mark aria-label="Available"
          text `Available ${available}` testId="available"
        Child()
        SaveButton()"#;
    let tail = r#"          text "Product 7"
      button "Count" press=count
      text `Count ${presses}` testId="count"
      input type="checkbox" checked=always change=toggle aria-label="Always"
      text `Always ${always}` testId="always""#;
    replace(
        FIXTURE,
        &[
            ("  action again", state),
            ("      if open:", r#"      if top(nav).name == "product":"#),
            ("        SaveButton()", view),
            (
                "component SaveButton():",
                r#"component Child():
  state picked = false
  action pick(value: bool):
    picked = value
  view:
    column:
      input type="checkbox" checked=picked change=pick aria-label="Child"
      text `Child ${picked}` testId="child"

component SaveButton():"#,
            ),
            ("          text \"Product 7\"", tail),
        ],
    )
}

/// The state of the root, which makes a session of another kind.
pub(super) fn root_state() -> String {
    let source = replace(
        FIXTURE,
        &[
            ("  action again:\n    refresh item\n", "  state saved = false\n  action save:\n    saved = !saved\n"),
            ("        SaveButton()\n", "        button press=save testId=\"save\":\n          text saved ? \"Saved\" : \"Save\"\n"),
            ("        button press=again testId=\"again\":\n          text \"Refresh\"\n", ""),
        ],
    );
    source
        .split_once("\ncomponent SaveButton")
        .unwrap()
        .0
        .to_owned()
}
