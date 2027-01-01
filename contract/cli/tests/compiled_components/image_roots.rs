//! A component whose root is an `image`, or an `if` with an `image` arm, shares one body
//! without adding a wrapper layout node, while context-sensitive uses keep their checks.

use super::bare_actions::{shares_alike, uses};
use super::{accepted, assert_both_refused, compile_both_source};
use exact_kernel_style::NodeType;

const DECORATIVE: &str = r#"component App:
  state u1 = "https://example.com/a.jpg"
  state u2 = "https://example.com/b.jpg"
  view:
    column gap=8:
      view position="relative" width=120 height=120:
        Photo(src=u1, contain=true, w=100, h=80)
      view position="relative" width=120 height=120:
        Photo(src=u2, contain=false, w=140, h=110)
      row position="relative" width=120 height=120:
        Photo(src=u1, contain=true, w=180, h=140)
      row position="relative" width=120 height=120:
        Photo(src=u2, contain=false, w=220, h=80)
component Photo(src: string, contain: bool = false, w: number = 0, h: number = 0):
  view:
    image src alt=""
      decoding="sync"
      aria-hidden=true
      position="absolute"
      inset=0
      margin="auto"
      width=(contain && w > 0 ? `min(100%, ${w}px)` : "100%")
      height=(contain && h > 0 ? `min(100%, ${h}px)` : "100%")
      object-fit=(contain ? "contain" : "cover")
      pointer-events="none"
"#;

const PARENT_LAYOUT: &str = r#"component App:
  state u1 = "https://example.com/a.jpg"
  state u2 = "https://example.com/b.jpg"
  view:
    column gap=8:
      row gap=12 align-items="center":
        Avatar(src=u1, size=32)
        text "First"
        Avatar(src=u2, size=48)
      column gap=6 align-items="center":
        Avatar(src=u1, size=40)
        Avatar(src=u2, size=24)
component Avatar(src: string, size: number):
  view:
    image src alt="" width=size height=size border-radius=8 object-fit="cover"
"#;

#[test]
fn decorative_image_root_shares_one_body_without_wrapper_node() {
    shares_alike("decorative image root", DECORATIVE, &[("Photo", 4)]);
    let (shared, inline) = accepted(DECORATIVE);
    assert!(shared.nodes.len() < inline.nodes.len());
    assert!(shared.encode().len() < inline.encode().len());
    let def_arm = shared.component_defs[0].arm;
    let body_nodes: Vec<_> = shared
        .nodes
        .iter()
        .filter(|n| n.arm == Some(def_arm))
        .collect();
    assert_eq!(body_nodes.len(), 1);
    assert_eq!(body_nodes[0].node_type, NodeType::Image as u8);

    shares_alike("parent flex layout", PARENT_LAYOUT, &[("Avatar", 4)]);
}

const MIXED_ARMS: &str = r#"component App:
  state framed = true
  state u1 = "https://example.com/a.jpg"
  state u2 = "https://example.com/b.jpg"
  action toggle:
    framed = !framed
  view:
    column:
      button "Toggle" press=toggle testId="toggle"
      view position="relative" width=160 height=120:
        Picture(src=u1, framed=framed, w=120, h=90)
      view position="relative" width=160 height=120:
        Picture(src=u2, framed=!framed, w=140, h=100)
      view position="relative" width=160 height=120:
        Picture(src=u1, framed=framed, w=160, h=120)
      view position="relative" width=160 height=120:
        Picture(src=u2, framed=!framed, w=180, h=110)
component Picture(src: string, framed: bool, w: number, h: number):
  view:
    if framed:
      view position="relative" width="100%" height="100%" overflow="hidden":
        Layer(src=src, w=w, h=h)
    else:
      image src alt="" width="100%" height="100%" object-fit="cover"
component Layer(src: string, w: number, h: number):
  view:
    image src alt="" position="absolute" inset=0 width=`min(100%, ${w}px)` height=`min(100%, ${h}px)` object-fit="contain"
test "switch arms":
  tap "toggle"
  tap "toggle"
"#;

#[test]
fn mixed_image_and_view_arms_share_without_wrapper() {
    shares_alike(
        "mixed image arms",
        MIXED_ARMS,
        &[("Layer", 1), ("Picture", 4)],
    );
    let (shared, inline) = accepted(MIXED_ARMS);
    assert!(shared.nodes.len() < inline.nodes.len());
    assert!(shared.encode().len() < inline.encode().len());
}

#[test]
fn image_root_in_paragraph_stays_inline_and_keeps_box_checks() {
    let valid = r#"component App:
  view:
    column:
      text testId="p":
        text "before "
        InlinePic(src="https://example.com/a.png")
        text " and "
        InlinePic(src="https://example.com/b.png")
      row:
        InlinePic(src="https://example.com/c.png")
        InlinePic(src="https://example.com/d.png")
component InlinePic(src: string):
  view:
    image src alt="" width=16 height=16
"#;
    // Paragraph calls stay inline (`core-plan` only admits `Text` arm roots in paragraphs),
    // while box-parent calls still share one body.
    shares_alike(
        "paragraph inline and box shared",
        valid,
        &[("InlinePic", 2)],
    );

    let percent_in_text = r#"component App:
  view:
    text:
      InlinePic(src="https://example.com/a.png")
      InlinePic(src="https://example.com/b.png")
component InlinePic(src: string):
  view:
    image src alt="" width="50%" height=16
"#;
    assert_both_refused(
        compile_both_source(percent_in_text).unwrap(),
        "lower-attr-value",
    );

    let multi_column = r#"component App:
  view:
    text column-count=2:
      InlinePic(src="https://example.com/a.png")
      InlinePic(src="https://example.com/b.png")
component InlinePic(src: string):
  view:
    image src alt="" width=16 height=16
"#;
    assert_both_refused(compile_both_source(multi_column).unwrap(), "lower-attr-tag");

    let valign_outside = r#"component App:
  view:
    column:
      InlinePic(src="https://example.com/a.png")
      InlinePic(src="https://example.com/b.png")
component InlinePic(src: string):
  view:
    image src alt="" width=16 height=16 vertical-align="middle"
"#;
    assert_both_refused(
        compile_both_source(valign_outside).unwrap(),
        "lower-attr-tag",
    );
}

#[test]
fn image_root_in_route_header_preserves_lowering_and_ios_warnings() {
    let source = r#"routes nav:
  home "/"
component App:
  view:
    main navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          header:
            h1 "Title"
            Badge(src="https://example.com/a.png")
            Badge(src="https://example.com/b.png")
          text "Body"
component Badge(src: string):
  view:
    image src alt="" width=24 height=24
"#;
    shares_alike("route header image", source, &[("Badge", 2)]);

    let file = contract_syntax::parse(source).unwrap();
    let checked = contract_types::check(&file, contract_lower::is_module_tag).unwrap();
    let warnings = contract_lower::warnings(&checked, Some("ios"));
    assert!(
        warnings.iter().any(|w| w.id == "lower-header-unplaced"),
        "expected lower-header-unplaced warning on iOS, got {warnings:?}"
    );
}

#[test]
fn image_root_in_native_button_stays_inline_and_keeps_face_checks() {
    let mixed_buttons = r#"component App:
  state taps = 0
  action hit:
    taps = taps + 1
  view:
    column:
      text `${taps}` testId="taps"
      button press=hit aria-label="Native" testId="native":
        Pic(src="https://example.com/a.png")
      button appearance="none" press=hit aria-label="Custom 1" testId="c1":
        Pic(src="https://example.com/b.png")
      button appearance="none" press=hit aria-label="Custom 2" testId="c2":
        Pic(src="https://example.com/c.png")
component Pic(src: string):
  view:
    image src alt=""
test "press":
  tap "native"
  tap "c1"
  expect text "taps" == "2"
"#;
    // The native button call stays inline while the two `appearance="none"` calls share.
    shares_alike("native vs bare button", mixed_buttons, &[("Pic", 2)]);

    let sized_raster_in_native = r#"component App:
  state n = 0
  action hit:
    n = n + 1
  view:
    column:
      button buttonStyle="bordered" press=hit aria-label="One":
        SizedPic(src="https://example.com/a.png")
      button buttonStyle="bordered" press=hit aria-label="Two":
        SizedPic(src="https://example.com/b.png")
component SizedPic(src: string):
  view:
    image src alt="" width=20 height=20
"#;
    assert_both_refused(
        compile_both_source(sized_raster_in_native).unwrap(),
        "lower-button-style",
    );
}

#[test]
fn symbol_source_image_root_stays_inline_and_keeps_diagnostics() {
    let symbol_src = r#"component App:
  view:
    column:
      Glyph(src="symbol:star")
      Glyph(src="symbol:heart")
component Glyph(src: string):
  view:
    image src alt="" width=16 height=16
"#;
    let (shared, inline) = accepted(symbol_src);
    assert_eq!(uses(&shared), [], "symbol: source must stay inline");
    assert_eq!(shared.encode(), inline.encode());

    let symbol_fade = r#"component App:
  view:
    column:
      Glyph(src="symbol:star")
      Glyph(src="symbol:heart")
component Glyph(src: string):
  view:
    image src alt="" fadeDuration=200
"#;
    assert_both_refused(
        compile_both_source(symbol_fade).unwrap(),
        "lower-attr-value",
    );
}

/// A native host fetches the pictures of the next rows from the image nodes of the row, which a
/// component call in the row would hide.
#[test]
fn an_image_root_in_a_windowed_row_stays_inline() {
    let source = r#"component App:
  view:
    column:
      Photo(src="https://example.com/a")
      Photo(src="https://example.com/b")
      list virtualized=true listStyle="none" estimated-item-height=50 height=200:
        for i in range(100) key=i:
          column height=50:
            CALL(src=`https://example.com/${i}`)
component Photo(src: string):
  view:
    image src alt="" width=20 height=20
component Framed(src: string):
  view:
    Photo(src=src)
"#;
    for call in ["Photo", "Framed"] {
        let source = source.replace("CALL", call);
        shares_alike(call, &source, &[("Photo", 2)]);
    }
}

/// iOS draws its own tab bar when the children of the tabs include icons. A shared icon is such a
/// child. An icon in a box is not, whether the box is shared or not.
#[test]
fn a_shared_icon_keeps_the_native_tab_bar() {
    let source = r#"routes nav:
  tab home "/"
  tab search "/search"
component App:
  action pick(name: string):
    nav = select(nav, name)
  view:
    column:
      Icon(src="https://example.com/a.png", on=true)
      Icon(src="https://example.com/b.png", on=false)
      row role="tablist":
        button role="tab" appearance="none" aria-selected=(nav.tab == "home") press=pick("home"):
          Icon(src="HOME", on=(nav.tab == "home"))
          text "Home"
        button SEARCH appearance="none" aria-selected=(nav.tab == "search") press=pick("search"):
          Icon(src="FIND", on=(nav.tab == "search"))
          text "Search"
component Icon(src: string, on: bool):
  derive url = on ? src : src
  view:
ICON
component Picture(src: string):
  view:
    image src alt="" width=20 height=20
"#;
    let image = r#"    image src alt="" width=20 height=20"#;
    let arms = r#"    if on:
      image src alt="" width=20 height=20
    else:
      image src alt="" width=20 height=20 opacity=0.5"#;
    let boxed = r#"    view:
      image src alt="" width=20 height=20"#;
    let derived = r#"    image url alt="" width=20 height=20"#;
    let nested_choice = "    Picture(src=(on ? src : src))";
    let (tab, search) = (
        r#"role="tab""#,
        r#"role="tab button" rel="search" tabPlacement="separate""#,
    );
    let https = [
        "https://example.com/home.png",
        "https://example.com/find.png",
    ];
    let bundled = ["assets/home.png", "assets/find.png"];
    let other = ["assets/home.jpg", "assets/find.jpg"];
    let remote = Some(true);
    for (name, icon, role, [home, find], bar) in [
        ("image", image, tab, https, remote),
        ("search", image, search, https, remote),
        ("conditional", arms, tab, https, remote),
        ("nested", "    Picture(src=src)", tab, https, remote),
        ("bundled", image, tab, bundled, Some(false)),
        ("not an icon", image, tab, other, None),
        ("boxed", boxed, tab, https, None),
        ("derived", derived, tab, https, remote),
        ("derived bundled", derived, tab, bundled, Some(false)),
        ("derived, not an icon", derived, tab, other, None),
        ("choice", nested_choice, tab, https, remote),
        ("choice bundled", nested_choice, tab, bundled, Some(false)),
        ("choice, not an icon", nested_choice, tab, other, None),
    ] {
        let source = source
            .replace("ICON", icon)
            .replace("SEARCH", role)
            .replace("HOME", home)
            .replace("FIND", find);
        let (shared, inline) = accepted(&source);
        assert!(uses(&shared).contains(&("Icon", 4)), "{name}: not shared");
        for (sharing, plan) in [("shared", &shared), ("inline", &inline)] {
            let tabs = exact_core_link::native_tabs(plan, true);
            let found = tabs.bar.then_some(tabs.remote_icons);
            assert_eq!(found, bar, "{name}, {sharing}");
            let bundled = exact_core_link::plan_uses_native_tab_bar(plan);
            assert_eq!(bundled, bar == Some(false), "{name}, {sharing}");
            let mut index = exact_core_plan::ComponentCache::default();
            let mounts: exact_core_plan::Mounts<'_> =
                exact_core_plan::Mounts::new(plan, &mut index);
            let can_hide = mounts.apple_visibility(true);
            let list = plan.nodes.iter().position(|n| {
                exact_core_plan::node_bindings(plan, &n)
                    .any(|b| exact_core_plan::BindingKey::direct_text(&b, plan) == Some("tablist"))
            });
            let list = exact_plan::NodesId(list.unwrap() as u32);
            assert_eq!(can_hide(list), bar.is_none(), "{name}, {sharing}");
        }
    }
}
