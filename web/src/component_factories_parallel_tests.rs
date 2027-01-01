//! View workers must publish the same files as a single thread.
use crate::{build_entry::build_dev_with_census, census::Census, Build, DevSession};
use std::{collections::BTreeMap, path::Path};

struct Published {
    files: BTreeMap<String, Vec<u8>>,
    threads: std::collections::HashSet<std::thread::ThreadId>,
    sites: usize,
    styles: usize,
}

impl Published {
    fn page(&self) -> &str {
        std::str::from_utf8(&self.files["index.html"]).unwrap()
    }
}

fn read_tree(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            read_tree(base, &path, out);
        } else {
            let name = path
                .strip_prefix(base)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            out.insert(name, std::fs::read(&path).unwrap());
        }
    }
}

/// One app, built by a session that has four threads and by one that has a single thread.
struct Pair {
    dir: tempfile::TempDir,
    sessions: [DevSession; 2],
    large_plan: bool,
}

impl Pair {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let manifest = r#"{"name":"dev-par","id":"com.example.devpar","app":{"id":"com.example.devpar","name":"dev-par"}}"#;
        std::fs::write(dir.path().join("app.json"), manifest).unwrap();
        Self {
            dir,
            sessions: Default::default(),
            large_plan: false,
        }
    }

    fn envelope(&mut self, source: &str, threads: usize) -> (crate::Envelope, Published) {
        std::fs::write(self.dir.path().join("app.contract"), source).unwrap();
        let out = self.dir.path().join(format!("out-{threads}"));
        if out.exists() {
            std::fs::remove_dir_all(&out).unwrap();
        }
        let options = Build {
            app: self.dir.path().to_path_buf(),
            out: out.clone(),
            development: true,
            fragment: None,
        };
        let mut census = Census::default();
        let work = std::rc::Rc::get_mut(&mut census.publication_work).unwrap();
        work.available_threads = Some(threads);
        work.large_plan = self.large_plan;
        let session = &mut self.sessions[usize::from(threads == 1)];
        let envelope = build_dev_with_census(&options, session, &mut census);
        let mut files = BTreeMap::new();
        if out.exists() {
            read_tree(&out, &out, &mut files);
        }
        let threads = census.publication_work.projection_threads.borrow();
        let published = Published {
            files,
            threads: threads.iter().copied().collect(),
            sites: census.sites.len(),
            styles: census.styles.len(),
        };
        (envelope, published)
    }

    /// Build with workers and without, and compare every published file.
    fn build(&mut self, source: &str) -> Published {
        let [(_, parallel), (_, serial)] = [4, 1].map(|threads| {
            let built = self.envelope(source, threads);
            assert_eq!(built.0.exit_code, 0, "{:?}", built.0);
            built
        });
        assert!(
            !parallel.threads.is_empty()
                && !parallel.threads.contains(&std::thread::current().id()),
            "no worker emitted a part of the view"
        );
        assert!(serial.threads.is_empty());
        assert_eq!(parallel.sites, serial.sites);
        assert_eq!(parallel.styles, serial.styles);
        assert_eq!(
            parallel.files.keys().collect::<Vec<_>>(),
            serial.files.keys().collect::<Vec<_>>()
        );
        for (name, bytes) in &parallel.files {
            assert!(bytes == &serial.files[name], "{name} differs");
        }
        parallel
    }
}

/// Eight components, each called twice by `App`.
fn app(state: &str, call: &str, component: impl Fn(usize) -> String) -> String {
    let mut source = format!("component App:\n{state}  view:\n    column:\n");
    for i in 0..8 {
        source.push_str(&format!("      Box{i}({call})\n").repeat(2));
    }
    (0..8).for_each(|i| source.push_str(&format!("component Box{i}:\n{}", component(i))));
    source
}

/// Enough text for a component to be worth a worker.
fn lines(i: usize) -> String {
    (0..26)
        .map(|n| format!("      text \"Line {i} {n}\"\n"))
        .collect()
}

fn control_numbers(page: &str) -> BTreeMap<&str, usize> {
    let mut numbers = BTreeMap::new();
    for part in page.split("'data-exact-control-").skip(1) {
        *numbers.entry(part.split('\'').next().unwrap()).or_default() += 1;
    }
    numbers
}

#[test]
fn parallel_dev_build_preserves_inspector_and_matches_serial_after_state_paint_edit() {
    let source = |first: &str| {
        app(
            "  state q = \"\"\n  action edit(v: string):\n    q = v\n",
            "value=q, edit=edit",
            |i| {
                let pseudo = if i == 0 { first } else { ":hover" };
                format!("  props:\n    value: string\n    edit: action(string)\n  view:\n    column:\n      input type=\"text\" aria-label=\"Field {i}\" value=value input=edit placeholder=\"Hint {i}\":\n        ::placeholder:\n          color=\"#6b7280\"\n      button \"Go {i}\" appearance=\"none\" disabled=(value == \"\") press=edit(\"{i}\"):\n        :disabled:\n          opacity=0.5\n        {pseudo}:\n          background-color=\"#e5e7eb\"\n{}", lines(i))
            },
        )
    };
    let mut pair = Pair::new();
    let first = pair.build(&source(":active"));
    assert!(first.sites > 0 && first.styles > 0);
    for part in ["data-selection", "hostSites=", "hostStyles="] {
        assert!(first.page().contains(part), "{part}");
    }
    // The inputs share one number. So do the seven buttons that have one paint.
    let counts = |page: &Published| {
        let mut counts: Vec<_> = control_numbers(page.page()).into_values().collect();
        counts.sort_unstable();
        counts
    };
    assert_eq!(counts(&first), [1, 7, 8]);
    // After the edit all eight buttons have that paint.
    let edited = pair.build(&source(":hover"));
    assert_eq!(counts(&edited), [8, 8]);
}

#[test]
fn a_worker_lowers_event_fields_as_the_page_does() {
    let source = app("  state q = \"\"\n", "label=q", |i| {
        format!("  props:\n    label: string\n  state open = false\n  action toggle:\n    open = !open\n  action leave(e: FocusEvent):\n    open = e.within\n  view:\n    column focusout=leave:\n      button \"Go {i}\" press=toggle\n      text `${{label}} ${{open}}`\n{}", lines(i))
    });
    let mut pair = Pair::new();
    pair.large_plan = true;
    let page = pair.build(&source);
    assert_eq!(page.threads.len(), 2);
    // `within` is the third field of the event. Its value needs the compiler's table of field reads.
    let within = "e.currentTarget.contains(e.relatedTarget)";
    assert_eq!(page.page().matches(within).count(), 8);
}

/// A page of conditional parts, without components.
fn arms(part: impl Fn(usize) -> String) -> String {
    let mut source = String::from("fn long(a: string, b: string, c: string) -> string:\n  a == b ? `same value here ${a}` : (a == c ? `another value ${b} and ${c}` : `nothing at all ${a} ${b} ${c}`)\n\ncomponent App:\n  state q = \"\"\n  state open = false\n  action edit(v: string):\n    q = v\n    open = !open\n  view:\n    column:\n");
    source.push_str(&arm_rows(part));
    source
}

fn arm_rows(part: impl Fn(usize) -> String) -> String {
    let mut source = String::new();
    for i in 0..12 {
        source.push_str(&format!("      if open == {}:\n        column:\n          button \"P{i}\" press=edit(\"{i}\")\n{}", i % 2 == 0, part(i)));
        source.push_str(&lines(i).replace("      text", "          text"));
    }
    source
}

#[test]
fn a_worker_calls_the_functions_that_the_page_prints_once() {
    let source = arms(|i| format!("          text long(q, \"z{i}\", \"b\")\n"));
    let page = Pair::new().build(&source);
    assert_eq!(page.page().matches("same value here").count(), 1);
}

#[test]
fn list_steps_in_one_arm_do_not_change_the_derives_of_another() {
    let source = arms(|i| {
        if i == 0 {
            "          let pieces = q.split(\"-\")\n          let title = pieces.length.toString()\n          text title\n".into()
        } else {
            format!("          let title = q + \"{i}\"\n          text title\n")
        }
    });
    let page = Pair::new().build(&source);
    assert!(page.page().contains("IterationLimit"));
    // Both the split and the reader that caches its result charge the caller.
    assert_eq!(page.page().matches("$derive(").count(), 2);
}

#[test]
fn a_navigation_key_with_list_steps_does_not_charge_style_selections() {
    let children = arm_rows(|i| {
        let (setup, disabled) = match i {
            2 => ("", "open"),
            4 => ("          let many = q.split(\"-\").length > 1\n", "many"),
            _ => return String::new(),
        };
        format!(
            r#"{setup}          button "Pick" appearance="none" disabled={disabled} press=edit("p"):
            :disabled:
              opacity=0.5
"#
        )
    });
    let source = format!(
        r#"routes nav:
  home "/" render=build
  other "/other" render=build
  notfound render=build
component App:
  state q = ""
  state open = false
  action follow(url: string):
    nav = go(nav, url)
  action edit(v: string):
    q = v
    open = !open
  view:
    main navigationKey=top(nav).url.split("/").length.toString() navigationBack="back" navigate=follow:
{}"#,
        children.replacen("        column:", "        column navigationKey=\"1\":", 1)
    );
    let page = Pair::new().build(&source);
    let script = page
        .files
        .values()
        .filter_map(|bytes| std::str::from_utf8(bytes).ok())
        .find(|js| js.contains("inert:\"1\"!==String($cp($step,"))
        .expect("the worker compares the pane key with the outlet key");
    // Only the selection that calls the list reader can spend steps.
    assert_eq!(script.matches("'data-selection':$uncounted(").count(), 1);
    assert_eq!(
        script.matches("'data-selection':JSON.stringify(").count(),
        1
    );

    let compiled = contract::compile(&source).unwrap();
    let mut plan = crate::plan::Plan::new(&compiled);
    plan.facts.development = true;
    let mut census = Census::default();
    crate::resource::view(&plan, None, None, &mut census, true).unwrap();
    let key = census
        .view_outlet
        .as_ref()
        .expect("the page compiled the key");
    let worker = census.view_worker()();
    assert!(std::sync::Arc::ptr_eq(
        key,
        worker.view_outlet.as_ref().unwrap()
    ));
}

#[test]
fn each_record_copy_pays_for_its_helper() {
    let fields = |n, value: fn(usize) -> String| (0..n).map(value).collect::<Vec<_>>().join(", ");
    let widths = [24, 6];
    let types = widths.map(|n| {
        let fields = fields(n, |j| format!("f{j}: number"));
        format!("type Row{n} = {{ {fields} }}\n")
    });
    let values = fields(24, |j| format!("f{j}={j}"));
    let body = arms(|i| {
        let Some(&n) = widths.get(i) else {
            return String::new();
        };
        let args = fields(n, |j| {
            if j == 0 {
                "f0=99".into()
            } else {
                format!("f{j}=w.f{j}")
            }
        });
        format!("          let row = Row{n}({args})\n          text row.f2.toString()\n")
    });
    let source = types.concat()
        + &body.replace(
            "  state q",
            &format!("  state w = Row24({values})\n  state q"),
        );
    let page = Pair::new().build(&source);
    // Only the wider copy saves enough bytes to pay for the helper.
    assert!(page.page().contains("$ru(s0,24,"));
    assert!(!page.page().contains("$ru(s0,6,"));
}

#[test]
fn a_small_page_starts_no_worker() {
    let source = app("  state q = \"\"\n", "label=q", |i| {
        format!("  props:\n    label: string\n  view:\n    column:\n      text `{i} ${{label}}`\n      text \"b\"\n")
    });
    let (envelope, page) = Pair::new().envelope(&source, 4);
    assert_eq!(envelope.exit_code, 0, "{envelope:?}");
    assert!(page.threads.is_empty());
}

#[test]
fn a_command_that_only_a_worker_lowers_is_known_to_the_page() {
    let compiled = contract::compile("component App:\n  view:\n    text \"a\"\n").unwrap();
    let page = crate::plan::Plan::new(&compiled);
    let worker = page.view_worker()();
    let lowered = |plan| crate::commands::selected(plan).field_command.get();
    crate::commands::selected(&worker).field_command.set(true);
    let delta = worker.facts.take_view_worker_delta();
    assert!(!lowered(&worker) && !lowered(&page));
    page.facts.merge_view_worker_delta(delta);
    assert!(lowered(&page));
}

#[test]
fn a_page_retries_the_images_of_every_worker() {
    use crate::projection::props::artwork::Retry;
    let compiled = contract::compile("component App:\n  view:\n    text \"a\"\n").unwrap();
    for [first, second] in [
        [Retry::Mask, Retry::Template],
        [Retry::Template, Retry::Mask],
    ] {
        let page = crate::plan::Plan::new(&compiled);
        let worker = page.view_worker()();
        for retry in [Some(first), None, Some(second)] {
            worker.facts.live_rows.borrow_mut().file_mask = retry;
            let delta = worker.facts.take_view_worker_delta();
            page.facts.merge_view_worker_delta(delta);
        }
        let kept = page.facts.live_rows.borrow().file_mask;
        assert_eq!(kept, Some(Retry::Template));
    }
}

#[test]
fn workers_keep_inset_aliases_and_skip_unreachable_destructive_ink() {
    let source = arms(|i| {
        match i {
            0 => "          text \"Read\" padding-left=\"calc(var(--exact-readable-content-inset-left) + 8px)\"\n",
            2 => "          text \"Edge\" padding-left=\"calc(var(--exact-layout-margins-inset-left) + 8px)\"\n",
            4 => "          if false:\n            button \"Remove\" destructive=true press=edit(\"\")\n",
            _ => "",
        }
        .into()
    });
    let page = Pair::new().build(&source);
    for region in ["readable-content", "layout-margins"] {
        assert!(page
            .page()
            .contains(&format!("--exact-{region}-inset-left:")));
    }
    assert!(!page.page().contains("data-destructive"));
}

#[test]
fn a_hidden_mode_boundary_orders_the_host_layer() {
    let source = arms(|i| {
        if i == 0 {
            r#"          column color="ink":
            column -exact-mode=(open ? "density=roomy" : "density=compact"):
              text "Pinned"
"#
            .into()
        } else {
            String::new()
        }
    });
    let mut pair = Pair::new();
    let design = "forma pins\naxes\n  density = compact | roomy\ntheme\n  \
                  ink = #112233 scheme=fixed\n    when density=roomy: #aabbcc\n";
    std::fs::write(pair.dir.path().join("app.forma"), design).unwrap();
    let [serial, parallel] = [1, 4].map(|threads| {
        let (result, page) = pair.envelope(&source, threads);
        assert_eq!(result.exit_code, 0, "{result:?}");
        assert_eq!(page.threads.is_empty(), threads == 1);
        page
    });
    fn head(page: &Published) -> &str {
        page.page().split_once("</head>").unwrap().0
    }
    assert!(head(&serial).contains("data-exact-layers"));
    assert_eq!(head(&serial), head(&parallel));
}

fn check_inline_children(children: &str) {
    let mut source = arms(|_| String::new());
    let parent = format!("      text \"Parent\" markup=\"markdown\":\n{children}");
    source.insert_str(source.find("      if open").unwrap(), &parent);
    source.push_str("component Inline:\n  props:\n    label: string\n  view:\n    text label\n");
    let mut pair = Pair::new();
    let [serial, parallel] = [1, 4].map(|threads| {
        let (result, page) = pair.envelope(&source, threads);
        assert_eq!(result.exit_code, 1, "{threads} threads");
        assert!(page.files.is_empty());
        result.findings
    });
    assert_eq!(serial, parallel);
}

#[test]
fn inline_markdown_skips_child_arms() {
    let mut runs = String::new();
    for i in 0..12 {
        runs.push_str("        if open:\n");
        runs.push_str(&lines(i).replace("      text", "          text"));
    }
    check_inline_children(&runs);
}

#[test]
fn inline_markdown_skips_child_components() {
    check_inline_children("        Inline(label=q)\n        Inline(label=q)\n");
}

#[test]
fn a_view_worker_splits_the_route_views_inside_its_part() {
    let lines = |count: usize, pad: &str| {
        let line = |n| format!("{pad}text `Row {n} ${{min}}` padding={n}\n");
        (1..=count).map(line).collect::<String>()
    };
    let mut routes = String::new();
    // One part holds the views of both routes, because its arm has the size of one page.
    let mut views =
        String::from("      if page == \"first\" || page == \"second\":\n        column:\n");
    for name in ["first", "second"] {
        routes += &format!("  {name} \"/{name}\" render=client\n");
        views += &format!("          if page == \"{name}\":\n            column:\n");
        views += &lines(10, "              ");
    }
    for page in 0..24 {
        routes += &format!("  page{page} \"/page{page}\" render=client\n");
        views += &format!("      if page == \"page{page}\":\n        column:\n");
        views += &lines(24, "          ");
    }
    let source = format!(
        "routes nav:\n  home \"/\" render=client\n{routes}component App:\n  state min = 0\n  derive page = top(nav).name\n  action visit(url: string):\n    nav = push(nav, url)\n  view:\n    main navigationKey=top(nav).id.toString() navigate=visit:\n{views}"
    );
    let mut pair = Pair::new();
    let manifest =
        r#"{"app":{"id":"test.par.shell","name":"Shell"},"web_routes":{"client_shell":true}}"#;
    std::fs::write(pair.dir.path().join("app.json"), manifest).unwrap();
    let site = pair.build(&source);
    for view in ["first", "second", "page0"] {
        let named = format!("\"{view}\":\"");
        assert!(site.page().contains(&named), "{view} has no file");
    }
}
