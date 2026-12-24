//! The apps these tests write to disk.

pub(super) const SINGLE: &str = r#"// One authored route, published for two declared queries.
routes nav:
  home "/"

type Item = {
  id: string,
  title: string,
}

source read(id: string) -> Item:
  url "https://single.example/items/{id}"

component Single:
  derive query = searchParam(top(nav), "q")
  resource item = read(query) when query != "" as shape Item else empty()
  mutation saved as shape Item refreshes item
  action save:
    send saved = read(query)
  view:
    column:
      text query testId="query"
      text item.title testId="title"
      button press=save testId="save":
        text "Save"
"#;

pub(super) const STACK: &str = r#"// One authored route drawn by a stack view, which the compiler gives a not-found route.
routes nav:
  home "/"

type Item = {
  id: string,
  title: string,
}

source read(id: string) -> Item:
  url "https://single.example/items/{id}"

component Single:
  derive query = searchParam(top(nav), "q")
  resource item = read(query) when query != "" as shape Item else empty()
  mutation saved as shape Item refreshes item
  action save:
    send saved = read(query)
  action back:
    nav = back(nav)
  view:
    main navigationKey=`${top(nav).id}` width="100%" height="100%":
      for e in stack(nav) key=e.id:
        if e.name == "home":
          column navigationKey=`${e.id}` position="absolute" inset=0:
            text query testId="query"
            text item.title testId="title"
            button press=save testId="save":
              text "Save"
            button press=back testId="back":
              text "Back"
"#;

pub(super) const IMPORTING: &str = r#"// One authored route drawn by a stack view whose screen is imported.
use HomeScreen from "./ui.contract"

routes nav:
  home "/"

type Item = {
  id: string,
  title: string,
}

source read(id: string) -> Item:
  url "https://single.example/items/{id}"

component Single:
  derive query = searchParam(top(nav), "q")
  resource item = read(query) when query != "" as shape Item else empty()
  mutation saved as shape Item refreshes item
  action save:
    send saved = read(query)
  action back:
    nav = back(nav)
  view:
    main navigationKey=`${top(nav).id}` width="100%" height="100%":
      for e in stack(nav) key=e.id:
        if e.name == "home":
          column navigationKey=`${e.id}` position="absolute" inset=0:
            HomeScreen(query=query)
            text item.title testId="title"
            button press=save testId="save":
              text "Save"
            button press=back testId="back":
              text "Back"
"#;

pub(super) const IMPORTED: &str = r#"// The home screen's text, drawn inside the root file's stack view.
component HomeScreen
  props
    query: string
  view
    text query testId="query"
"#;
