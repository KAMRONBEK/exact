//! End-to-end compiler & Plan IR verification for declarative typed routing (`LLP 1209` D2).

use exact_plan::{RouteParamKind, RoutePresentation};

#[test]
fn declarative_typed_routes_compile_params_queries_redirects_guards_modals_shell_and_reset() {
    let src = r#"
enum SortOrder = Relevance | Newest

routes nav shell=AppShell:
  notes "/" NotesList:
    newNote "/notes/new" modal NewNote detents="medium,large"
    preview "/notes/preview" fullscreen PreviewNote
    inspector "/notes/inspect" modal-on-compact InspectorNote
    note "/notes/:id: uint" ?edit: bool = false & sort: SortOrder = Relevance NoteDetail:
      when signedIn else redirect login
  login "/login" ?next: string = "/" Login
  redirect "/n/:id: uint" -> note status = 301
  notfound NotFound

component App:
  state signedIn = true
  action openNote(n: number):
    nav = push(nav, path("note", n))
  action signOut:
    signedIn = false
    nav = reset(nav, "/login")
  view:
    column:
      outlet

component AppShell:
  slot
  view:
    column testId="shell":
      children

component NotesList:
  view:
    text "Notes"

component NoteDetail:
  props:
    id: number
    edit: bool
    sort: string
  state draft = ""
  view:
    column:
      text `${id}` testId="note-id"
      text `${edit}` testId="note-edit"
      text sort testId="note-sort"

component NewNote:
  view:
    text "New"

component PreviewNote:
  view:
    text "Preview"

component InspectorNote:
  view:
    text "Inspect"

component Login:
  props:
    next: string
  view:
    text next

component NotFound:
  view:
    text "404"
"#;

    let plan = contract::compile(src).expect("declarative typed routes compile cleanly");
    // Re-decode through binary codec to verify wire round-trip.
    let bytes = plan.encode();
    let decoded = exact_plan::Plan::decode(&bytes).expect("plan wire decode succeeds");

    // Presentations & detents on routes.
    let find_route = |name: &str| {
        decoded
            .routes
            .iter()
            .find(|r| decoded.str(r.name) == name)
            .unwrap()
    };
    assert_eq!(find_route("notes").presentation, RoutePresentation::Push);
    assert_eq!(find_route("newNote").presentation, RoutePresentation::Sheet);
    assert_eq!(decoded.str(find_route("newNote").detents), "medium,large");
    assert_eq!(
        find_route("preview").presentation,
        RoutePresentation::FullScreen
    );
    assert_eq!(
        find_route("inspector").presentation,
        RoutePresentation::ModalOnCompact
    );

    // Route-scoped typed path & query params.
    let id_param = decoded
        .route_params
        .iter()
        .find(|p| decoded.str(p.name) == "id")
        .expect("id path param emitted");
    assert!(!id_param.is_query);
    assert_eq!(id_param.kind, RouteParamKind::SafeUint);
    assert!(id_param.identity);

    let edit_param = decoded
        .route_params
        .iter()
        .find(|p| decoded.str(p.name) == "edit")
        .expect("edit query param emitted");
    assert!(edit_param.is_query);
    assert_eq!(edit_param.kind, RouteParamKind::Bool);
    assert_eq!(decoded.str(edit_param.default_value), "false");

    let sort_param = decoded
        .route_params
        .iter()
        .find(|p| decoded.str(p.name) == "sort")
        .expect("sort enum query param emitted");
    assert!(sort_param.is_query);
    assert_eq!(sort_param.kind, RouteParamKind::Enum);
    assert_eq!(decoded.str(sort_param.enum_values), "Relevance,Newest");

    // Static redirect rule emitted.
    assert_eq!(decoded.redirects.len(), 1);
    assert_eq!(decoded.str(decoded.redirects[0].from_pattern), "/n/:id");
    assert_eq!(decoded.redirects[0].status, 301);
    assert_eq!(decoded.str(decoded.redirects[0].param_map), "id=id");

    // Synchronous route guard emitted.
    assert_eq!(decoded.route_guards.len(), 1);
    assert_eq!(decoded.str(decoded.route_guards[0].slot_name), "signedIn");
    let guard_target = &decoded.routes[decoded.route_guards[0].redirect_to.0 as usize];
    assert_eq!(decoded.str(guard_target.name), "login");
}

#[test]
fn seeded_invalid_typed_path_arg_redirect_overlap_and_guard_target_are_refused() {
    // 1. Seeded: passing string to `:id: uint` in `path("note", ...)` is refused.
    let bad_path_arg = r#"
routes nav
  notes "/" NotesList
    note "/notes/:id: uint" NoteDetail
  notfound NotFound

component App
  action goBad
    nav = push(nav, path("note", "not-a-number"))
  view
    outlet

component NotesList
  view
    text "Notes"

component NoteDetail
  props
    id: number
  view
    text `${id}`

component NotFound
  view
    text "404"
"#;
    let err = contract::compile(bad_path_arg).unwrap_err().to_string();
    assert!(
        err.contains("number") || err.contains("uint") || err.contains("type"),
        "expected typed path arg mismatch, got: {err}"
    );

    // 2. Seeded: redirect overlapping an existing route pattern is refused (acyclic by construction).
    let overlap_redirect = r#"
routes nav
  notes "/" NotesList
    note "/notes/:id: uint" NoteDetail
  redirect "/notes/:id: uint" -> note
  notfound NotFound

component App
  view
    outlet

component NotesList
  view
    text "Notes"

component NoteDetail
  props
    id: number
  view
    text `${id}`

component NotFound
  view
    text "404"
"#;
    let err = contract::compile(overlap_redirect).unwrap_err().to_string();
    assert!(
        err.contains("redirect") || err.contains("overlap") || err.contains("shadow"),
        "expected redirect overlap error, got: {err}"
    );

    // 3. Seeded: guard targeting an undeclared route is refused.
    let bad_guard = r#"
routes nav
  notes "/" NotesList
    when signedIn else redirect nonexistent
  notfound NotFound

component App
  state signedIn = true
  view
    outlet

component NotesList
  view
    text "Notes"

component NotFound
  view
    text "404"
"#;
    let err = contract::compile(bad_guard).unwrap_err().to_string();
    assert!(
        err.contains("nonexistent") || err.contains("guard") || err.contains("route"),
        "expected undeclared guard target error, got: {err}"
    );
}

/// Only a component added by the outlet can read the motion preference
/// through Still (LLP 1223.001 D2).
#[test]
fn components_the_outlet_adds_keep_reduced_motion_rows() {
    let shell = r#"routes nav shell=Frame:
  home "/" Home"#;
    let pending = r#"routes nav pending=Calm:
  home "/" Home:
    detail "/detail" Detail:
      when canEnter else redirect login"#;
    let route_pending = r#"routes nav:
  home "/" Home:
    detail "/detail" Detail pending=Calm:
      when canEnter else redirect login"#;
    let empty = r#"routes nav:
  home "/" split Home width=240 minWidth=600 empty=Calm:
    detail "/detail" Detail"#;
    let compile = |routes: &str, view: &str| {
        let src = format!(
            r#"
type Session = {{
  signedIn: bool,
}}

source getSession() -> Session:
  url "https://notes.example/session"

{routes}
  login "/login" Login
  notfound Missing

component App:
  resource session = getSession() as shape Session else empty()
  derive canEnter = session.signedIn
  fragment screens():
    outlet
  view:
    column:
      {view}

component Frame:
  slot
  view:
    column(class=Still):
      children

component Calm:
  view:
    column(class=Still):
      text "Waiting"

component Detail:
  view:
    text "Detail"

component Login:
  view:
    text "Login"

component Home:
  view:
    text "Home"

component Missing:
  view:
    text "Missing"

style Still:
  opacity=0.5
  when env.reducedMotion:
    opacity=1
"#
        );
        contract::compile(&src).unwrap_or_else(|e| panic!("{routes}: {e}"))
    };
    for (routes, view) in [
        (shell, "screens()"),
        (pending, "outlet"),
        (route_pending, "outlet"),
        (empty, "outlet"),
    ] {
        let plan = compile(routes, view);
        assert!(
            exact_plan_analysis::viewport_reads::Reads::of(&plan).reads("prefersReducedMotion"),
            "lost reduced-motion style in {routes}"
        );
    }

    let unguarded = r#"routes nav pending=Calm:
  home "/" Home"#;
    for (routes, view) in [(unguarded, "outlet"), (shell, "Home()")] {
        let plan = compile(routes, view);
        assert!(
            !plan
                .resources
                .iter()
                .any(|r| plan.str(r.source) == "exactViewport"),
            "unused component added a viewport resource in {routes}"
        );
    }
}

#[test]
fn the_shell_empty_pane_and_both_pending_views_can_key_a_call() {
    let src = r#"type Session = {
  signedIn: bool,
}
source getSession() -> Session:
  url "https://notes.example/session"
routes nav shell=Frame pending=Waiting:
  home "/" split Home width=240 minWidth=600 empty=Blank:
    detail "/detail" Detail pending=Reading:
      when canEnter else redirect login
  login "/login" Login
component App:
  resource session = getSession() as shape Session else empty()
  derive canEnter = session.signedIn
  view:
    main:
      outlet
component Frame:
  slot
  view:
    column:
      Header() key=1
      children
component Blank:
  view:
    column:
      EmptyCard() key=2
component Waiting:
  view:
    column:
      Splash() key=3
component Reading:
  view:
    column:
      LoadCard() key=4
component Home:
  view:
    text "Home"
component Detail:
  view:
    text "Detail"
component Login:
  view:
    text "Login"
component Header:
  view:
    text "Header"
component EmptyCard:
  view:
    text "EmptyCard"
component Splash:
  view:
    text "Splash"
component LoadCard:
  view:
    text "LoadCard"
"#;
    let plan = contract::compile(src).unwrap();
    for name in ["Header", "EmptyCard", "Splash", "LoadCard"] {
        assert!(
            plan.component_defs.iter().any(|d| plan.str(d.name) == name),
            "{name}"
        );
    }
}

const EDITORS: &str = r#"
routes nav:
  fragment EditorSteps():
    sentence "sentence" Sentence
    picker "picker" modal Picker
  cards "/cards" Cards:
    cardsEdit "/cards/:id/edit" modal Editor:
      EditorSteps()
  archive "/archive" Archive:
    archiveEdit "/archive/:id/edit" modal Editor:
      EditorSteps()
  notfound Cards

component App:
  state signedIn = true
  view:
    main:
      outlet

component Cards:
  view:
    text "Cards"

component Archive:
  view:
    text "Archive"

component Editor:
  props:
    id: string
  view:
    text id

component Sentence:
  props:
    id: string
  view:
    text id

component Picker:
  view:
    text "Picker"
"#;

#[test]
fn route_fragments_expand_in_mount_order() {
    let plan = contract::compile(EDITORS).unwrap();
    let names: Vec<_> = plan.routes.iter().map(|r| plan.str(r.name)).collect();
    assert_eq!(
        names,
        [
            "cards",
            "cardsEdit",
            "cardsEdit.sentence",
            "cardsEdit.picker",
            "archive",
            "archiveEdit",
            "archiveEdit.sentence",
            "archiveEdit.picker",
            "notfound",
        ]
    );
    for (editor, list) in [(1, "cards"), (5, "archive")] {
        for (offset, step, presentation) in [
            (1, "sentence", RoutePresentation::Push),
            (2, "picker", RoutePresentation::Sheet),
        ] {
            let row = &plan.routes[editor + offset];
            assert_eq!(row.parent.unwrap().0 as usize, editor);
            assert_eq!(plan.str(row.pattern), format!("/{list}/:id/edit/{step}"));
            assert_eq!(row.presentation, presentation);
            let url = format!("/{list}/7/edit/{step}");
            assert_eq!(
                exact_core_route::canonical_url(&plan, Some(&url)).unwrap(),
                url
            );
        }
    }

    let typed = EDITORS
        .replace(":id/edit", ":id: uint/edit")
        .replace("id: string", "id: number")
        .replace("text id", "text `${id}`")
        .replace(
            "\"sentence\" Sentence",
            "\"sentence\" ?draft: bool = false Sentence:\n      when signedIn else redirect cards",
        );
    let plan = contract::compile(&typed).unwrap();
    let rows = |kind| {
        plan.route_params
            .iter()
            .filter(|p| p.kind == kind)
            .map(|p| p.route.0)
            .collect::<Vec<_>>()
    };
    assert_eq!(rows(RouteParamKind::SafeUint), [1, 2, 3, 5, 6, 7]);
    assert_eq!(rows(RouteParamKind::Bool), [2, 6]);
    assert_eq!(plan.route_guards.len(), 2);
}

#[test]
fn route_fragments_locate_declarations_and_mounts() {
    for (bad, expected) in [
        ("EditorSteps()", "syntax-fragment-cycle"),
        ("sentence \"picker\" Picker", "route-duplicate"),
        ("picker \"sentence\" Picker", "route-shadowed"),
        ("picker \":step\" Picker", "route-pattern"),
        ("picker \":id\" Picker", "route-pattern"),
        ("picker \"picker\" ?id: string Picker", "route-pattern"),
    ] {
        let src = EDITORS.replace("picker \"picker\" modal Picker", bad);
        let err = contract::compile(&src).unwrap_err();
        assert_eq!(err.id, expected, "{bad}: {err}");
        assert_eq!(err.span.line, 5, "{bad}: {err}");
        assert!(err.message.contains("8:7"), "{bad}: {err}");
    }
    let overlap = EDITORS.replace(
        "  notfound Cards",
        "  clash \"/cards/7/edit/sentence\" Cards\n  notfound Cards",
    );
    let err = contract::compile(&overlap).unwrap_err();
    assert_eq!(err.id, "route-shadowed");
    assert!(
        err.message.contains("4:5") && err.message.contains("8:7"),
        "{err}"
    );
}

#[test]
fn relative_paths_require_a_child_at_every_use_of_the_caller() {
    let source = EDITORS.replacen("text id", r#"link "Next" href=path("./sentence")"#, 1);
    let absolute = r#"path("cardsEdit.sentence", id)"#;
    for invalid in [
        source.replace(
            "      EditorSteps()\n  notfound",
            "      picker \"/archive/:id/edit/picker\" Picker\n  notfound",
        ),
        source.replace("      outlet", "      Editor(id=\"7\")\n      outlet"),
    ] {
        let e = contract::compile(&invalid).unwrap_err();
        assert_eq!(e.id, "route-unknown", "{e}");
        assert!(e.message.contains("absolute named route"), "{e}");
        contract::compile(&invalid.replace(r#"path("./sentence")"#, absolute)).unwrap();
    }
    for unused in [
        source
            .replace("      outlet", "      text \"None\"")
            .replace("./sentence", "./absent"),
        source.replace(
            "component Editor:",
            "component Editor:\n  derive ignored = path(\"./absent\")",
        ),
    ] {
        let e = contract::compile(&unused).unwrap_err();
        assert_eq!(e.id, "route-unknown", "{e}");
        assert!(e.message.contains("absolute named route"), "{e}");
    }
    let typed = source
        .replace(
            "\"sentence\" Sentence",
            "\"sentence/:part: uint\" ?draft: bool = false Sentence",
        )
        .replace(
            r#"path("./sentence")"#,
            r#"path("./sentence", 3, draft=true)"#,
        );
    contract::compile(&typed).unwrap();
    for invalid in [
        typed.replace(", 3,", ", false,"),
        typed.replace("draft=true", "draft=3"),
    ] {
        assert_eq!(contract::compile(&invalid).unwrap_err().id, "type-argument");
    }
}

#[test]
fn route_fragments_compare_decoded_literals_before_reporting_an_overlap() {
    let source = r#"routes nav:
  fragment Steps():
    step "café/:id"
  special "/caf%C3%A9/new"
  home "/":
    Steps()
component App:
  view:
    text top(nav).name
"#;
    let e = contract::compile(source).unwrap_err();
    assert_eq!(e.id, "route-pattern");
    assert_eq!(e.span.line, 3);
    assert!(
        e.message.contains("6:5") && e.message.contains("/caf%C3%A9/new"),
        "{e}"
    );
}

#[test]
fn route_fragments_can_be_redirect_and_guard_targets() {
    let source = EDITORS.replace(
        "  notfound Cards",
        "  redirect \"/old/:id\" -> cardsEdit.sentence\n  notfound Cards",
    );
    let plan = contract::compile(&source).unwrap();
    assert_eq!(
        exact_core_route::canonical_url(&plan, Some("/old/7")).unwrap(),
        "/cards/7/edit/sentence"
    );
    let guarded = r#"routes nav:
  fragment Steps():
    start "start"
  home "/":
    Steps()
  detail "/detail":
    when allowed else redirect home.start
component App:
  state allowed = false
  view:
    text top(nav).name
"#;
    let plan = contract::compile(guarded).unwrap();
    assert_eq!(plan.route_guards[0].redirect_to.0, 1);
    let bad = guarded.replace("\"start\"", "\"start/:id\"");
    assert_eq!(
        contract::compile(&bad).unwrap_err().id,
        "route-guard-target-params"
    );
}

#[test]
fn route_fragments_require_an_outlet_for_relative_links() {
    let manual = r#"      for e in stack(nav) key=e.id:
        if e.name == "cardsEdit":
          Editor(id=e.params.id)"#;
    let source = EDITORS.replace("      outlet", manual).replacen(
        "text id",
        r#"link "Next" href=path("./sentence")"#,
        1,
    );
    let e = contract::compile(&source).unwrap_err();
    assert_eq!(e.id, "route-unknown");
    assert!(
        e.message.contains("outlet") && e.message.contains("absolute named route"),
        "{e}"
    );
    contract::compile(
        &source.replace(r#"path("./sentence")"#, r#"path("cardsEdit.sentence", id)"#),
    )
    .unwrap();
}

#[test]
fn route_fragments_are_checked_and_formatted_even_without_a_mount() {
    let source =
        "routes nav:\n  fragment Steps():\n    step \"step\" ?q: bool = false\n  home \"/\"\n";
    assert_eq!(contract_syntax::fmt::format(source).unwrap(), source);
    for row in [r#"step "/abs""#, r#"tab step "tab""#, "notfound", "Steps()"] {
        let invalid = source.replace("step \"step\" ?q: bool = false", row);
        let e = contract_syntax::parse(&invalid).unwrap_err();
        assert_eq!(e.span.line, 3);
        assert!(!e.message.contains("mounted"), "{e:?}");
        if row == "Steps()" {
            assert_eq!(e.id, "syntax-fragment-cycle");
        } else {
            assert!(e.message.contains("relative child"), "{e:?}");
        }
    }
}

#[test]
fn route_fragments_link_authored_names_to_calls_and_relative_paths() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../tests/fixtures/editor-steps.contract");
    let json = contract::editor_symbols_json(&path, None).unwrap();
    let graph: serde_json::Value = serde_json::from_str(&json).unwrap();
    let defs = graph["definitions"].as_array().unwrap();
    let refs = graph["references"].as_array().unwrap();
    for (name, line, col, count) in [
        ("EditorSteps", 2, 12, 2),
        ("cardsEdit.sentence", 3, 5, 1),
        ("archiveEdit.sentence", 3, 5, 1),
    ] {
        let index = defs
            .iter()
            .position(|d| d["name"] == name)
            .unwrap_or_else(|| panic!("missing {name}"));
        assert_eq!(defs[index]["line"], line);
        assert_eq!(defs[index]["col"], col);
        assert_eq!(
            refs.iter().filter(|r| r["to"] == index).count(),
            count,
            "{name}"
        );
    }
}
