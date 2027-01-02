//! The windows of a plan, with those over rows that the calls of a component supply.
use super::{admit, pitch, visit_list, Window};
use crate::plan::Plan;
use exact_core_engine::DevStyleSnapshot;
use exact_kernel_style::NodeType;
use exact_plan::{ArmsId, NodesId, NodesRow, RegionsRow};
use std::collections::BTreeMap;

/// The windows of a plan.
#[derive(Default)]
pub(crate) struct Windows {
    pub(super) lists: BTreeMap<usize, Window>,
    /// A call supplies one loop, but each list that can show it has its own window.
    fills: BTreeMap<(ArmsId, NodesId), Window>,
}

impl Window {
    /// One window for a list of a shared component, whose calls each supply their own rows.
    fn over(self, other: &Self) -> Self {
        let (known, guess) = if self.measured {
            (other, &self)
        } else {
            (&self, other)
        };
        Window {
            pitch: guess.pitch,
            height_field: self
                .height_field
                .filter(|&field| other.height_field == Some(field)),
            estimate: guess.estimate,
            measured: guess.measured,
            short: self.short && other.short,
            by_call: self.by_call || known.height() != guess.height(),
            pins: self.pins || other.pins,
            glides: self.glides || other.glides,
            edge_margin: self.edge_margin || other.edge_margin,
            fragments: self.fragments || other.fragments,
            patch_items: self.patch_items || other.patch_items,
            fragment_children: self.fragment_children || other.fragment_children,
            image_rows: self.image_rows || other.image_rows,
            lazy: self.lazy || other.lazy,
            recycle: self.recycle && other.recycle,
            item_only_key: self.item_only_key || other.item_only_key,
            images: self.images || other.images,
            presented: self.presented || other.presented,
            embedded_presenter: self.embedded_presenter || other.embedded_presenter,
            ..self
        }
    }

    /// The window of the list `id` once the groups with supplied keys are known. [`all_windows`]
    /// can be read earlier.
    pub(super) fn keyed(mut self, plan: &Plan, id: NodesId) -> Self {
        self.options &= plan.facts.tab_keys.supplies(id.0);
        self.pins |= self.options;
        self
    }

    /// The height of every row, where the plan gives it.
    fn height(&self) -> Option<f64> {
        (!self.measured).then_some(self.pitch)
    }

    /// A fixed pitch belongs to the call if another call supplies different rows.
    pub fn call_pitch(&self) -> Option<f64> {
        self.height().filter(|_| self.by_call)
    }
}

/// A list can put fixed views beside its loop. A fill still supplies only the loop.
pub(super) fn sole_region<'a>(
    plan: &'a Plan,
    parent: Option<NodesId>,
    arm: Option<ArmsId>,
) -> Option<&'a RegionsRow> {
    match plan.sole_children(parent, arm)? {
        (nodes, [region])
            if nodes.is_empty()
                || parent.is_some_and(|p| exact_core_plan::lists::enabled(plan, p)) =>
        {
            Some(&plan.regions[*region])
        }
        _ => None,
    }
}

pub(super) fn all_windows<'a>(plan: &'a Plan) -> &'a Windows {
    plan.facts.list_windows.get_or_init(|| {
        let mut found = Windows::default();
        for (i, node) in plan.nodes.iter().enumerate() {
            let id = NodesId(i as u32);
            if node.node_type != NodeType::List as u8
                || crate::routes::split::pane(plan, i)
                || visit_list(plan, id)
            {
                continue;
            }
            let mut slots = plan.slots_at(Some(id), node.arm);
            let window = match slots.next() {
                Some((_, slot)) if slots.next().is_none() => {
                    admit_fills(plan, id, &node, slot.def, &mut found.fills)
                }
                Some(_) => None,
                None => sole_region(plan, Some(id), node.arm).and_then(|region| {
                    admit(plan, id, &node, region).filter(|window| !window.short)
                }),
            };
            found.lists.extend(window.map(|window| (i, window)));
        }
        found
    })
}

/// Admit a list that shows the children of its component. Every call has to pass, as the calls
/// share one element.
fn admit_fills(
    plan: &Plan,
    id: NodesId,
    node: &NodesRow,
    def: exact_plan::ComponentDefsId,
    fills: &mut BTreeMap<(ArmsId, NodesId), Window>,
) -> Option<Window> {
    if !plan.children(Some(id), node.arm).1.is_empty() {
        return None;
    }
    let frames = plan.component_use_frames.iter();
    let calls = frames
        .filter(|frame| plan.component_use(frame.use_id).def == def)
        .filter_map(|frame| frame.slot_arm)
        .map(|fill| Some((fill, sole_region(plan, None, Some(fill))?)))
        .collect::<Option<Vec<_>>>()?;
    let own = calls
        .iter()
        .map(|(_, region)| admit(plan, id, node, region))
        .collect::<Option<Vec<_>>>()?;
    // Lowering shares a list only for calls whose sections have the same space between them.
    let sections = |w: &Window| (w.section_spacing, w.section_gap.is_some());
    if own.windows(2).any(|w| sections(&w[0]) != sections(&w[1])) {
        return None;
    }
    let window = own.iter().copied().reduce(|all, own| all.over(&own))?;
    if window.short {
        return None;
    }
    fills.extend(calls.iter().zip(own).map(|(&(fill, _), own)| {
        let own = Window {
            lazy: own.lazy,
            item_only_key: own.item_only_key,
            row_root: own.row_root,
            pitch: own.pitch,
            estimate: own.estimate,
            measured: own.measured,
            ..window
        };
        ((fill, id), own)
    }));
    Some(window)
}

/// What can hold the loop of a window: a list, or the children of a call that a shared list shows.
pub(super) fn holders<'a>(
    plan: &'a Plan,
) -> impl Iterator<Item = ((Option<NodesId>, Option<ArmsId>), Window)> + 'a {
    let Windows { lists, fills } = all_windows(plan);
    let lists = lists.iter().map(|(&site, window)| {
        let list = NodesId(site as u32);
        ((Some(list), plan.node(list).arm), window.keyed(plan, list))
    });
    lists.chain(
        fills
            .iter()
            .map(|(&(fill, list), window)| ((None, Some(fill)), window.keyed(plan, list))),
    )
}

/// Each window with a row element of its own: that of a list, or of a call for a shared list.
pub(super) fn row_windows<'a>(plan: &'a Plan) -> impl Iterator<Item = Window> + 'a {
    holders(plan).map(|(_, window)| window)
}

/// The loops whose rows a windowed list shows: its own, or one for each call that supplies them.
pub(crate) fn loops<'a>(plan: &'a Plan, list: NodesId) -> Vec<&'a RegionsRow> {
    let fills = all_windows(plan).fills.keys();
    let supplied = fills.filter(|(_, id)| *id == list);
    let own = (Some(list), plan.node(list).arm);
    std::iter::once(own)
        .chain(supplied.map(|&(fill, _)| (None, Some(fill))))
        .filter_map(|(parent, arm)| sole_region(plan, parent, arm))
        .collect()
}

/// Every window that can mount the rows supplied by this call.
pub(crate) fn filled<'a>(plan: &'a Plan, arm: Option<ArmsId>) -> impl Iterator<Item = Window> + 'a {
    arm.into_iter().flat_map(move |arm| {
        all_windows(plan)
            .fills
            .range((arm, NodesId(0))..=(arm, NodesId(u32::MAX)))
            .map(|(&(_, list), window)| window.keyed(plan, list))
    })
}

/// The window of the list at `view`, with the height and the rows that its call gives it.
pub(crate) fn shown(plan: &Plan, runner: &DevStyleSnapshot, view: u32) -> Option<Window> {
    let list = runner.view_site(view)?;
    let window = pitch(plan, list)?;
    let supplied = || {
        let row = runner.collection(view)?.rows.first()?;
        let arm = plan.node(runner.view_site(row.root)?).arm?;
        let fill = plan.region(plan.arm(arm).region).arm?;
        all_windows(plan).fills.get(&(fill, list)).copied()
    };
    let own = window.by_call.then(supplied).flatten();
    let window = own.map_or(window, |own| own.keyed(plan, list));
    Some(window.of(runner.view_node(view)?))
}

#[cfg(test)]
mod tests {
    use crate::component_factories::tests::component_page;

    const FEEDS: &str = r#"component App:
  state count = 60
  action more:
    count = count + 1
  view:
    column:
      button "More" press=more
      Feed():
        for i in range(count) key=i:
          text `Fixed ${i}` height=30
      Feed():
        for i in range(count) key=i:
          text `Free ${i}`
component Feed:
  slot
  view:
    list height=120 listStyle="none" virtualized=true estimated-item-height=40:
      children
"#;

    /// The published rows of each list, without the class names and keys of its page.
    fn rows(page: &str) -> Vec<String> {
        let rows = page.split("data-window-item=\"").skip(1);
        rows.map(|row| {
            let (attrs, content) = row.split_once('>').unwrap();
            let style = attrs.split_once("style=").map_or("", |(_, style)| style);
            let text = content.split_once("</").unwrap().0.rsplit('>').next();
            format!("{}: {style}", text.unwrap())
        })
        .collect()
    }

    const MANIFEST: &str = r#"{"name":"feeds","id":"com.example.feeds","app":{"id":"com.example.feeds","name":"feeds"}}"#;

    /// The page of two feeds that share one body, and the page of the same feeds with a body each.
    fn pages(source: &str) -> [String; 2] {
        let (page, feed) = source.split_once("component Feed:").unwrap();
        let own = page.replacen("Feed()", "Other()", 1);
        let apart = format!("{own}component Feed:{feed}component Other:{feed}");
        [source, &apart].map(|source| component_page(MANIFEST, source))
    }

    /// Rows of 30 points take fixed places, and the others follow each other.
    #[test]
    fn each_call_publishes_the_rows_of_its_own_window() {
        let [shared, copied] = pages(FEEDS);
        assert!(shared.contains("function _c0") && !copied.contains("function _c0"));
        assert_eq!(rows(&shared), rows(&copied));
        assert!(
            rows(&shared)[1].starts_with("Fixed 1: \"position:absolute;inset-inline:0;top:30px")
        );
        assert!(shared.contains("{pitch:30}"));
    }

    #[test]
    fn both_windows_find_the_loops_of_every_call() {
        let (app, feeds) = FEEDS.split_once("      Feed()").unwrap();
        let (calls, _) = feeds.split_once("component Feed:").unwrap();
        let calls = format!("      Feed(){calls}").replace("Feed()", "Feed(end=(count > 60))");
        let arm = r#"      list height=120 listStyle="none" virtualized=true estimated-item-height=40:
        children
"#;
        let source = format!("{app}{calls}{calls}component Feed(end: bool):\n  slot\n  view:\n    if end:\n{arm}    else:\n{arm}");
        let raw = contract::compile(&source).unwrap();
        let plan = super::Plan::new(&raw);
        assert_eq!(raw.component_slots.len(), 2);
        for call in &raw.component_use_frames {
            assert_eq!(super::filled(&plan, call.slot_arm).count(), 2);
        }
        for slot in &raw.component_slots {
            assert_eq!(super::loops(&plan, slot.parent.unwrap()).len(), 4);
        }
    }

    /// The web does not window a list with an offset. The other list still has to keep its rows.
    #[test]
    fn a_call_keeps_measured_rows_for_either_list() {
        let arm = "      list height=120 listStyle=\"none\" virtualized=true estimated-item-height=40:\n        children\n";
        let (app, _) = FEEDS.split_once("component Feed:").unwrap();
        let app = app.replace("Feed()", "Feed(end=(count > 60))");
        let calls = app.split_once("      Feed(").unwrap().1.to_string();
        for offset in ["", " top=2"] {
            let first = arm.replace(" height=120", &format!(" height=120{offset}"));
            let source = format!("{app}      Feed({calls}component Feed(end: bool):\n  slot\n  view:\n    if end:\n{first}    else:\n{arm}");
            let page = component_page(MANIFEST, &source);
            assert!(page.contains("function _c0"));
            assert_eq!(page.matches("kept('w").count(), 2, "{offset}");
        }
    }

    /// A page that reads the viewport keeps its other loops as ranges of the document.
    #[test]
    fn the_rows_of_a_call_are_no_range_of_a_page_that_reads_the_viewport() {
        let source = FEEDS
            .replacen(
                "component App:",
                "type Size = { width: number }\ncomponent App:\n  resource size = exactViewport() as shape Size",
                1,
            )
            .replacen("    column:", "    column:\n      text `Width ${size.width}`", 1);
        let boxed = source.replace("text `Free ${i}`", "column:\n            text `Free ${i}`");
        for source in [source, boxed] {
            for page in pages(&source) {
                assert!(page.contains("exactViewport") && !page.contains("viewport-list:"));
            }
        }
    }

    /// The row says that it is measured if any other window of the page has rows of a known height.
    #[test]
    fn a_measured_list_beside_a_shared_one_measures_its_rows() {
        let list = "      list height=120 listStyle=\"none\" virtualized=true:\n        for i in range(count) key=i:\n          text `Own ${i}`\n";
        let source = FEEDS.replacen("component Feed:", &format!("{list}component Feed:"), 1);
        for page in pages(&source) {
            assert!(page.contains("windowEstimate:true"));
        }
    }

    /// The arrow keys of a listbox reach the options that a call supplies outside its window.
    #[test]
    fn a_shared_listbox_has_the_search_of_its_options() {
        let source = FEEDS
            .replace("list height=120", "list role=\"listbox\" height=120")
            .replace("text `Fixed ${i}`", "text `Fixed ${i}` role=\"option\"")
            .replace("text `Free ${i}`", "text `Free ${i}` role=\"option\"");
        for page in pages(&source) {
            for code in ["_options=", "selectionchange"] {
                assert!(page.contains(code), "{code}");
            }
        }
    }

    #[test]
    fn a_later_call_can_need_the_page_below_a_modal() {
        let (_, feed) = FEEDS.split_once("component Feed:").unwrap();
        let fixed = "text `Row ${i}` height=30";
        let image = "image `/row.svg?i=${i}` width=30 height=30 alt=\"\"";
        let pictures = format!("column height=30:\n                  {image}");
        for (row, presents) in [
            (fixed, false),
            ("text `Row ${i}`", true),
            (image, false),
            (pictures.as_str(), true),
        ] {
            let source = format!(
                r#"routes nav:
  home "/" render=build
  viewer "/viewer" render=build
  notfound render=build
component App:
  state count = 60
  action open(url: string):
    nav = push(nav, url)
  view:
    column navigationKey=`${{top(nav).id}}` navigate=open:
      for e in stack(nav) key=e.id:
        if e.name == "home":
          column navigationKey=`${{e.id}}`:
            link "View" href="/viewer"
            Feed():
              for i in range(count) key=i:
                {fixed}
            Feed():
              for i in range(count) key=i:
                {row}
        if e.name == "viewer":
          view navigationKey=`${{e.id}}` navigationPresentation="modal":
            text "Viewer"
component Feed:{feed}"#
            );
            let html = component_page(MANIFEST, &source);
            assert!(html.contains("function _c0"));
            assert_eq!(html.contains("function windowImages("), row == pictures);
            assert_eq!(html.contains("routePresenters()"), presents, "{row}");

            // Without a restored box, the page keeps no heights and only the pictures need the mark.
            let manual = source.replace("list height", "list scroll-restoration=\"manual\" height");
            assert_ne!(manual, source);
            let html = component_page(MANIFEST, &manual);
            assert!(!html.contains("savedPixel"));
            assert_eq!(html.contains("routePresenters()"), row == pictures, "{row}");
        }
    }

    /// The first document of a split site holds the script for the rows of every route.
    #[test]
    fn a_first_route_serves_the_calls_of_the_others() {
        let text = "text `Row ${i}` height=30";
        let free = "text `Row ${i}`";
        let boxed = "column height=30:\n                text `Row ${i}`";
        let filler =
            "          text \"A paragraph that gives this route a file of its own\"\n".repeat(30);
        for (home, other) in [(text, free), (free, text), (text, boxed), (boxed, text)] {
            let route = |name: &str, row: &str| {
                format!("      if top(nav).name == \"{name}\":\n        column:\n          text \"Only {name}\"\n          button \"More\" press=more\n          Feed():\n            for i in range(count) key=i:\n              {row}\n{filler}")
            };
            let (_, feed) = FEEDS.split_once("component Feed:").unwrap();
            let source = format!(
                "routes nav:\n  home \"/\" render=build\n  other \"/other\" render=build\n  notfound render=build\ncomponent App:\n  state count = 60\n  action more:\n    count = count + 1\n  action follow(url: string):\n    nav = go(nav, url)\n  view:\n    column navigationKey=`${{top(nav).id}}` navigate=follow:\n      link \"Other\" href=\"/other\"\n{}{}      if top(nav).name == \"notfound\":\n        text \"404\"\ncomponent Feed:{feed}",
                route("home", home),
                route("other", other),
            );
            for (form, page) in ["shared", "copied"].into_iter().zip(pages(&source)) {
                println!("{form}: {home} / {other}");
                assert!(page.contains("Only home") && !page.contains("Only other"));
                assert_eq!(
                    page.contains("if(row.windowEstimate)"),
                    home == free || other == free
                );
                assert_eq!(
                    page.contains("function windowEach("),
                    home == boxed || other == boxed
                );
            }
        }
    }
}
