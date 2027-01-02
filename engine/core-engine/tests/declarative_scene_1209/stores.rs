//! The lifetimes of a store's instances (LLP 1035.005.004 D3).
use super::visit_inputs::{assert_text, post, present, reply};
use super::*;
use exact_core_engine::Capability;

const DESK: &str = r#"
routes nav:
  order "/" ?id: string = "a" OrderScreen

source getOrder(id: string) -> string:
  url "https://orders.example/{id}"

store OrderDesk(id: string):
  state draft = ""
  resource order = getOrder(id) as shape string
  action edit(value: string):
    draft = value
  action copy:
    match order:
      case Ok(title):
        draft = title
      case _:
        draft = "none yet"

component App:
  view:
    main:
      outlet

component OrderScreen:
  props:
    id: string
    visitId: string
  store desk = OrderDesk(id)
  provide:
    desk
  action open:
    nav = push(nav, path("order", id="b"))
  view:
    column:
      button "Open" press=open testId=`open-${visitId}`
      Editor(visit=visitId)

component Editor:
  props:
    visit: string
  inject:
    desk: OrderDesk
  action take:
    match desk.order:
      case Ok(title):
        desk.edit(`taken ${title}`)
      case _:
        desk.edit("waiting")
  view:
    column:
      input value=desk.draft input=desk.edit aria-label="Title" testId=`input-${visit}`
      text desk.draft testId=`draft-${visit}`
      text (pending(desk.order) ? "loading" : desk.order) testId=`order-${visit}`
      text (match desk.order { case Ok(o) => "ok " + o, case Pending => "wait", case Failed(e) => e.code }) testId=`match-${visit}`
      button "Copy" press=desk.copy testId=`copy-${visit}`
      button "Take" press=take testId=`take-${visit}`
"#;

fn asked(engine: &mut CoreEngine, url: &str) -> Capability {
    let work = engine.take_work();
    assert_eq!(work.len(), 1, "{url}: {work:?}");
    let request = work.into_iter().next().unwrap();
    assert_eq!(format!("{} {}", request.method, request.url), url);
    request.capability
}

fn back(engine: &mut CoreEngine) {
    assert_eq!(engine.post(Event::Back), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    present(engine);
}

/// Two visits of one screen own two instances, so a late answer for one cannot reach the other,
/// whether it lands before the visit is left or after.
#[test]
fn each_visit_keeps_its_own_draft_and_data() {
    for leaves_first in [false, true] {
        let mut engine = visit_engine(DESK);
        engine.open("/").unwrap();
        present(&mut engine);
        assert_text(&mut engine, "match-0", "wait");
        post(&mut engine, "take-0", None);
        assert_text(&mut engine, "draft-0", "waiting");
        let a = asked(&mut engine, "GET https://orders.example/a");
        assert_eq!(engine.deliver(&a, reply("A")), Verdict::Accepted);
        present(&mut engine);
        assert_text(&mut engine, "order-0", "A");
        post(&mut engine, "input-0", Some("mine"));

        post(&mut engine, "open-0", None);
        let b = asked(&mut engine, "GET https://orders.example/b");
        assert_text(&mut engine, "draft-1", "");
        assert_text(&mut engine, "order-1", "loading");
        assert_text(&mut engine, "match-0", "ok A");
        post(&mut engine, "copy-1", None);
        assert_text(&mut engine, "draft-1", "none yet");
        if !leaves_first {
            assert_eq!(engine.deliver(&b, reply("B")), Verdict::Accepted);
            present(&mut engine);
            assert_text(&mut engine, "match-1", "ok B");
            post(&mut engine, "copy-1", None);
            assert_text(&mut engine, "draft-1", "B");
            post(&mut engine, "take-1", None);
            assert_text(&mut engine, "draft-1", "taken B");
        }
        back(&mut engine);
        if leaves_first {
            assert_eq!(engine.deliver(&b, reply("B")), Verdict::Cancelled);
            present(&mut engine);
        }
        assert_text(&mut engine, "draft-0", "mine");
        assert_text(&mut engine, "order-0", "A");
        assert_text(&mut engine, "match-0", "ok A");
        post(&mut engine, "take-0", None);
        assert_text(&mut engine, "draft-0", "taken A");
    }
}

/// An app whose root owns a store, with `readers` components that read only its `member`.
fn shop(member: &str, readers: usize) -> String {
    let uses: String = (0..readers).map(|_| "      Reader()\n").collect();
    format!(
        r#"
routes nav:
  menu "/" Menu
  cart "/cart" Cart

source getCart() -> string:
  url "https://shop.example/cart"
source putCart(dish: string) -> string:
  method "POST"
  url "https://shop.example/cart"
  body json

store Basket(owner: string):
  state name = owner
  state note = ""
  resource cart = getCart() as shape string
  mutation saved as shape string refreshes cart
  action write(value: string):
    note = value
  action add(dish: string):
    send saved = putCart(dish)

component App:
  store basket = Basket("Ada")
  provide:
    basket
  view:
    column:
      text basket.cart testId="total"
{uses}      outlet

component Reader:
  inject:
    basket: Basket
  view:
    text basket.{member}

component Note:
  inject:
    basket: Basket
  view:
    input value=basket.note input=basket.write aria-label="Note" testId="note"

component Menu:
  inject:
    basket: Basket
  action open:
    basket.add("soup")
    nav = push(nav, path("cart"))
  view:
    column:
      Note()
      button "Add" press=open testId="add"

component Cart:
  inject:
    basket: Basket
  view:
    column:
      text basket.note testId="kept-note"
      button "More" press=basket.add("rice") testId="more"
"#
    )
}

/// Two screens that save through the root's store ask it again once for each save.
#[test]
fn a_root_store_outlives_its_screens_and_refreshes_once() {
    let mut engine = visit_engine(&shop("name", 1));
    engine.open("/").unwrap();
    present(&mut engine);
    let cart = asked(&mut engine, "GET https://shop.example/cart");
    assert_eq!(engine.deliver(&cart, reply("empty")), Verdict::Accepted);
    present(&mut engine);
    post(&mut engine, "note", Some("no salt"));
    for (button, total) in [("add", "soup"), ("more", "soup, rice")] {
        post(&mut engine, button, None);
        let send = asked(&mut engine, "POST https://shop.example/cart");
        assert_eq!(engine.deliver(&send, reply("ok")), Verdict::Accepted);
        present(&mut engine);
        let refresh = asked(&mut engine, "GET https://shop.example/cart");
        assert_eq!(engine.deliver(&refresh, reply(total)), Verdict::Accepted);
        present(&mut engine);
        assert!(engine.take_work().is_empty());
        assert_text(&mut engine, "total", total);
    }
    assert_text(&mut engine, "kept-note", "no salt");
}

#[test]
fn a_reader_of_another_member_does_no_work() {
    let rows = |member, readers| {
        let mut engine = visit_engine(&shop(member, readers));
        engine.open("/").unwrap();
        present(&mut engine);
        post(&mut engine, "note", Some("one"));
        let before = engine.work().unwrap().0;
        post(&mut engine, "note", Some("two"));
        let after = engine.work().unwrap().0;
        (
            after.settlement_row_visits - before.settlement_row_visits,
            after.reader_row_reads - before.reader_row_reads,
            after.delta_row_reads - before.delta_row_reads,
        )
    };
    let alone = rows("name", 0);
    assert_eq!(rows("name", 20), alone);
    let reading = rows("note", 20);
    assert!(reading.0 >= alone.0 + 20, "{alone:?} {reading:?}");
}

/// Two aliases of one store in one owner are two instances: their state, reads and sends.
#[test]
fn two_aliases_of_one_store_stay_apart() {
    let mut engine = visit_engine(
        r#"
routes nav:
  editor "/" Editor

source getNote(id: string) -> string:
  url "https://notes.example/{id}"
source putNote(id: string, body: string) -> string:
  method "POST"
  url "https://notes.example/{id}"
  body json

store Note(id: string):
  state draft = ""
  resource saved = getNote(id) as shape string
  mutation sent as shape string refreshes saved
  action write(value: string):
    draft = value
  action save:
    send sent = putNote(id, draft)

component App:
  store left = Note("left")
  store right = Note("right")
  provide:
    left
    right
  view:
    column:
      text `${left.draft}|${right.draft}` testId="drafts"
      text `${left.saved}|${right.saved}` testId="saved"
      outlet

component Editor:
  inject:
    left: Note
    right: Note
  view:
    column:
      input value=left.draft input=left.write aria-label="Left" testId="write-left"
      input value=right.draft input=right.write aria-label="Right" testId="write-right"
      button "Save" press=right.save testId="save-right"
"#,
    );
    engine.open("/").unwrap();
    present(&mut engine);
    for (work, text) in engine.take_work().iter().zip(["old left", "old right"]) {
        assert_eq!(
            engine.deliver(&work.capability, reply(text)),
            Verdict::Accepted
        );
    }
    present(&mut engine);
    post(&mut engine, "write-right", Some("new"));
    assert_text(&mut engine, "drafts", "|new");
    post(&mut engine, "save-right", None);
    let send = asked(&mut engine, "POST https://notes.example/right");
    assert_eq!(engine.deliver(&send, reply("ok")), Verdict::Accepted);
    present(&mut engine);
    let refresh = asked(&mut engine, "GET https://notes.example/right");
    assert_eq!(engine.deliver(&refresh, reply("new")), Verdict::Accepted);
    present(&mut engine);
    assert_text(&mut engine, "saved", "old left|new");
}

/// Each timer beats every 50 ms and counts in its own store and in the store of the root.
/// `web/tests/visit-inputs-browser.test.mjs` runs the same app in a browser.
const TIMERS: &str = r#"
routes nav:
  home "/" Home
  watch "/watch" Watch

store Kitchen:
  state place = "" restore
  state beats = 0
  action move(value: string):
    place = value
  action beat:
    beats = beats + 1

store Clock:
  inject:
    kitchen: Kitchen
  state ticks = 0
  action tick:
    ticks = ticks + 1
    kitchen.beat()
  task clock mount:
    every(50, tick)

store Line(dish: string):
  store clock = Clock()
  state note = `new ${dish}`
  derive ticks = clock.ticks
  action write(value: string):
    note = value

component App:
  store kitchen = Kitchen()
  provide:
    kitchen
  view:
    main:
      text `${kitchen.beats}` testId="beats"
      input value=kitchen.place input=kitchen.move aria-label="Place" testId="place"
      text kitchen.place testId="kept-place"
      outlet

component Home:
  state dishes = ["soup", "rice"]
  state chosen = "tea"
  action swap:
    dishes = ["rice", "soup"]
  action serve:
    dishes = dishes.filter(d => d != "soup")
  action clear:
    dishes = []
  action choose:
    chosen = "juice"
  view:
    column:
      link "Watch" href=path("watch") testId="watch"
      button "Swap" press=swap testId="swap"
      button "Serve" press=serve testId="serve"
      button "Clear" press=clear testId="clear"
      button "Choose" press=choose testId="choose"
      for dish in dishes key=dish:
        Row(dish=dish, name=dish)
      Cup(dish=chosen, name="kept")
      Cup(dish=chosen, name="fresh") key=chosen

component Row:
  props:
    dish: string
    name: string
  store line = Line(dish)
  view:
    row testId=`row-${name}`:
      input value=line.note input=line.write aria-label=dish testId=`note-${name}`
      text line.note testId=`kept-${name}`
      text `${line.ticks}` testId=`ticks-${name}`

store Order(dish: string):
  state note = `new ${dish}`
  derive title = `${dish}: ${note}`

component Cup:
  props:
    dish: string
    name: string
  store order = Order(dish)
  view:
    text order.title testId=`cup-${name}`

component Watch:
  store clock = Clock()
  view:
    text `${clock.ticks}` testId="seen"
"#;

fn timers() -> CoreEngine {
    let mut engine = visit_engine(TIMERS);
    engine.open("/").unwrap();
    present(&mut engine);
    engine
}

/// Lets each timer beat twice.
fn two_beats(engine: &mut CoreEngine) {
    assert_eq!(
        engine.post(Event::Clock { by_ms: Some(100.) }),
        Verdict::Queued
    );
    assert_eq!(engine.run(), Verdict::Accepted);
    present(engine);
}

#[test]
fn a_timer_of_a_store_ends_with_its_visit() {
    let mut engine = timers();
    post(&mut engine, "clear", None);
    two_beats(&mut engine);
    assert_text(&mut engine, "beats", "0");
    post(&mut engine, "watch", None);
    two_beats(&mut engine);
    assert_text(&mut engine, "seen", "2");
    assert_text(&mut engine, "beats", "2");
    back(&mut engine);
    two_beats(&mut engine);
    assert_text(&mut engine, "beats", "2");
    post(&mut engine, "watch", None);
    assert_text(&mut engine, "seen", "0");
}

#[test]
fn a_store_of_a_row_follows_its_key_and_ends_with_the_row() {
    let mut engine = timers();
    post(&mut engine, "note-soup", Some("no salt"));
    two_beats(&mut engine);
    post(&mut engine, "swap", None);
    two_beats(&mut engine);
    assert_text(&mut engine, "ticks-soup", "4");
    assert_text(&mut engine, "ticks-rice", "4");
    assert_text(&mut engine, "beats", "8");
    assert_text(&mut engine, "kept-soup", "no salt");
    assert_text(&mut engine, "kept-rice", "new rice");
    post(&mut engine, "serve", None);
    two_beats(&mut engine);
    assert_text(&mut engine, "ticks-rice", "6");
    assert_text(&mut engine, "beats", "10");
}

#[test]
fn a_store_keeps_its_state_when_a_parameter_changes_and_a_key_starts_it_anew() {
    let mut engine = timers();
    post(&mut engine, "choose", None);
    assert_text(&mut engine, "cup-kept", "juice: new tea");
    assert_text(&mut engine, "cup-fresh", "juice: new juice");
}

#[test]
fn a_store_gets_its_restored_state_back() {
    let mut engine = timers();
    post(&mut engine, "place", Some("window"));
    let saved = engine.export_nav_snapshot().unwrap();
    let mut engine = timers();
    assert_text(&mut engine, "kept-place", "");
    engine.restore_nav_snapshot(&saved).unwrap();
    present(&mut engine);
    assert_text(&mut engine, "kept-place", "window");
}
