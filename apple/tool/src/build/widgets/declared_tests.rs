use super::*;

#[test]
fn library_widget_http_includes_request_proof_on_each_host() {
    let (app, entries) = card();
    for (sdk, triple) in [
        ("iphonesimulator", "arm64-apple-ios17.0-simulator"),
        ("macosx", "arm64-apple-macos14.0"),
        ("watchsimulator", "arm64-apple-watchos26.0-simulator"),
    ] {
        let (args, _) = module(
            &app.path().join(sdk),
            &entries,
            &[],
            sdk,
            "/sdk",
            triple,
            sdk == "watchsimulator",
            RefreshLink::Library { http: true },
        )
        .unwrap();
        for source in ["LibraryHttp.swift", "RequestProof.swift"] {
            assert!(
                args.iter().any(|arg| arg.ends_with(source)),
                "{sdk}: missing {source}"
            );
        }
    }
}

#[test]
fn each_entry_becomes_a_widget_of_the_bundle() {
    let row = |kind: String| {
        json!({"kind": kind, "component": "Card", "props": "Props", "refresh": "card",
            "families": ["systemSmall", "accessoryRectangular"], "preview": {}})
    };
    let mut rows: Vec<_> = (1..12).map(|i| row(format!("card-{i}"))).collect();
    rows[0]["title"] = r#"Say "hi" \(now)"#.into();
    let manifest = contract::Manifest {
        json: json!({"widgets": rows}),
        ..Default::default()
    };
    let widgets = manifest.widgets().unwrap();
    let swift = bundle(&widgets.iter().collect::<Vec<_>>(), &[], "", false);
    assert!(!swift.contains("AppIntents"));
    for part in [
        r#"StaticConfiguration(kind: "card-1", provider: WidgetProvider(kind: "card-1"))"#,
        r#".declared("Say \"hi\" \\(now)", "Card 1", [.systemSmall, .accessoryRectangular])"#,
        r#".declared("Card 11", "Card 11", "#,
        "private struct Group1: WidgetBundle {\n  var body: some Widget {\n    Widget10()\n  }\n}\n",
        "@main struct ExactWidgets: WidgetBundle {\n  var body: some Widget {\n    Group0().body\n    Group1().body\n  }\n}\n",
    ] {
        assert!(swift.contains(part), "{part}\n{swift}");
    }
}

fn plan_widget() -> Value {
    json!({"kind": "plan-card", "title": "Daily plan", "component": "Card", "props": "Props",
    "refresh": "card", "families": ["systemSmall"], "preview": {"title": "Preview"},
    "configuration": {"title": "Plan", "parameters": [{
        "name": "categories", "type": "enum", "title": "Categories", "default": "three",
        "values": [{"value":"automatic","title":"Automatic"}, {"value":"one","title":"1"},
                   {"value":"three","title":"3"}, {"value":"seven","title":"7"}]
    }]}})
}

#[test]
fn a_configured_widget_offers_its_choices_alongside_static_widgets() {
    let mut plain = plan_widget();
    plain["kind"] = "plain".into();
    plain.as_object_mut().unwrap().remove("configuration");
    let mut other = plan_widget();
    other["kind"] = "plan_card".into();
    other["configuration"]["parameters"][0]["values"] = json!([
        {"value": "three", "title": "3"}, {"value": "é", "title": "É"},
        {"value": "e\u{301}", "title": r#"Say "hi" \(now)"#}
    ]);
    let manifest = contract::Manifest {
        json: json!({"widgets": [plan_widget(), other, plain]}),
        ..Default::default()
    };
    let mut widgets = manifest.widgets().unwrap();
    for _ in 0..2 {
        let swift = bundle(&widgets.iter().collect::<Vec<_>>(), &[], "", false);
        for part in [
            r#"AppIntentConfiguration(kind: "plan-card", intent: Choices_plan_2dcard.self"#,
            r#"AppIntentConfiguration(kind: "plan_card", intent: Choices_plan_5fcard.self"#,
            r#"StaticConfiguration(kind: "plain""#,
            "default: .vthree) var choice_categories: Choice_plan_2dcard_categories?",
            ".vseven: \"7\"",
            "case .v_c3_a9: \"é\"",
            r#".ve_cc_81: "Say \"hi\" \\(now)""#,
        ] {
            assert!(swift.contains(part), "{part}\n{swift}");
        }
        widgets.reverse();
        for widget in &mut widgets {
            if let Some(config) = &mut widget.configuration {
                config.parameters[0].values.reverse();
            }
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "builds an iOS simulator app and extracts its widget intent"]
fn edit_widget_has_the_declared_parameter() -> Result<()> {
    let app = tempfile::tempdir()?;
    let source = app.path().join("app.contract");
    fs::write(
        &source,
        r#"type Props = { title: string }
type Entry = { date: number, props: Props }
type Options = { categories: string, country: string?, city: string? }
type Row = { id: string, title: string, within: string }
type Placement = { family: string, categories: string, country: string?, city: string? }
type Placed = { readAt: number?, placements: Placement[] }
component App:
  resource placed = placedWidgets(kind="plan-card") as shape Placed
  state title = "Plan"
  derive countries = [Row(id="no", title="Norway", within="")]
  derive cities = [Row(id="oslo", title="Oslo", within="no")]
  derive card = [Entry(date=0, props=Props(title=title))]
  view:
    column hatch="marker":
      text (placed.readAt == none ? "Waiting" : "Read")
      text placed.placements.map(p => p.family + " " + p.categories).join(", ")
      text placed.placements.map(p => p.city ?? "No city").join(", ")
component Card:
  inject:
    snapshot_configuration: Options
  props:
    title: string
  view:
    column:
      text title
      text snapshot_configuration.categories
      text (snapshot_configuration.city ?? "Choose a city")
"#,
    )?;
    let mut widget = plan_widget();
    let mut rows = weather().json;
    let parameters = &mut rows["widgets"][2]["configuration"]["parameters"];
    widget["configuration"]["parameters"]
        .as_array_mut()
        .unwrap()
        .append(parameters.as_array_mut().unwrap());
    rows["intents"]["entities"]["city"]["search"] = false.into();
    let mut unread = widget.clone();
    unread["kind"] = "other".into();
    unread["configuration"]["parameters"][1]["entity"] = "region".into();
    unread["configuration"]["parameters"][2]["entity"] = "town".into();
    rows["intents"]["entities"]["region"] = json!({"title":"Region","rows":"countries"});
    rows["intents"]["entities"]["town"] = json!({"title":"Town","rows":"cities","within":"region"});
    let manifest = json!({"app": {"id": "org.example.dailyplan", "name": "Daily Plan"},
        "hatches": {"marker":["ios"]}, "intents": rows["intents"], "widgets": [widget, unread]});
    fs::write(app.path().join("app.json"), manifest.to_string())?;
    let modules = app.path().join("modules/apple");
    fs::create_dir_all(&modules)?;
    fs::write(
        modules.join("Local.swift"),
        r#"import UIKit
final class MarkerModule: ExactModule, ExactHatchProvider {
  func updateHatch(_ name: String, view: UIView, data: [String: String]) {}
}
let exactModule: ExactModule.Type = MarkerModule.self
"#,
    )?;
    let product = build_path(Options::development(true), "daily-plan", &source, true)?;
    let data = fs::read(
        product
            .bundle
            .join("Metadata.appintents/extract.actionsdata"),
    )?;
    let app_intents: Value = serde_json::from_slice(&data)?;
    let extension = product.bundle.join(EXTENSION);
    let data = fs::read(extension.join("Metadata.appintents/extract.actionsdata"))?;
    let intents: Value = serde_json::from_slice(&data)?;
    let generated =
        fs::read_to_string(product.bundle.parent().unwrap().join("PlacedWidgets.swift"))?;
    for name in ["Choices_other", "Row_region", "Row_town"] {
        assert!(intents.to_string().contains(name), "{name}");
        assert!(!generated.contains(name), "{name}");
        assert!(!app_intents.to_string().contains(name), "{name}");
    }
    let parameters = &intents["actions"]["Choices_plan_2dcard"]["parameters"];
    assert_eq!(parameters[1]["name"], "choice_country", "{intents}");
    assert_eq!(parameters[2]["name"], "choice_city", "{intents}");
    for (parameter, kind) in [(&parameters[1], "country"), (&parameters[2], "city")] {
        let entity = format!("Row_{kind}");
        let query = format!("Rows_{kind}");
        assert_eq!(
            parameter["valueType"]["entity"]["wrapper"]["typeName"],
            entity
        );
        assert_eq!(
            intents["entities"][&entity]["defaultQueryIdentifier"],
            format!("ExactWidgets.{query}")
        );
        assert_eq!(intents["queries"][&query]["entityType"], entity);
    }
    // Xcode records the dependency key path in the extractor's input only.
    let values = product
        .bundle
        .parent()
        .unwrap()
        .join("widget.swiftconstvalues");
    let types: Vec<Value> = serde_json::from_slice(&fs::read(values)?)?;
    let city = types
        .iter()
        .find(|t| t["typeName"] == "ExactWidgets.Rows_city")
        .unwrap();
    assert!(
        city["properties"]
            .as_array()
            .unwrap()
            .iter()
            .any(|property| {
                let init = &property["value"];
                init["type"]
                    == "AppIntents.IntentParameterDependency<ExactWidgets.Choices_plan_2dcard>"
                    && init["arguments"][0]["value"]["path"] == "$choice_country"
            }),
        "{city}"
    );
    let row = &parameters[0];
    assert_eq!(
        parameters,
        &app_intents["actions"]["Choices_plan_2dcard"]["parameters"]
    );
    assert_eq!(row["name"], "choice_categories", "{intents}");
    assert_eq!(row["title"]["key"], "Categories");
    let cases = app_intents["enums"][0]["cases"].as_array().unwrap();
    let titles: Vec<_> = cases
        .iter()
        .map(|item| {
            item["displayRepresentation"]["title"]["key"]
                .as_str()
                .unwrap()
        })
        .collect();
    assert_eq!(titles, ["Automatic", "1", "3", "7"]);
    Ok(())
}

fn weather() -> contract::Manifest {
    let row = |kind: &str, rows: &[(&str, &str)]| {
        let rows = rows.iter().map(|(name, entity)| {
            json!({"name": name, "type": "entity", "title": "Row", "entity": entity})
        });
        json!({"kind": kind, "component": "Card", "props": "Props", "refresh": "card",
            "families": ["systemSmall"], "preview": {},
            "configuration": {"title": "Card", "parameters": rows.collect::<Vec<_>>()}})
    };
    contract::Manifest {
        json: json!({
            "intents": {"entities": {
                "country": {"title": "Country", "rows": "countries"},
                "city": {"title": "City", "rows": "cities", "within": "country"}}},
            "widgets": [
                row("now", &[("land", "country"), ("city", "city")]),
                row("later", &[("place", "city")]),
                row("week", &[("country", "country"), ("city", "city")])]
        }),
        ..Default::default()
    }
}

/// The rows of a kind with a parent follow the row that the person chose for that parent.
#[test]
fn a_kind_of_rows_is_listed_within_the_chosen_one_in_each_widget() {
    let manifest = weather();
    let widgets = manifest.widgets().unwrap();
    let kinds = manifest.entity_kinds(&widgets).unwrap();
    let swift = bundle(&widgets.iter().collect::<Vec<_>>(), &kinds, "", false);
    for part in [
        "\
struct Rows_city: EntityStringQuery {
  @IntentParameterDependency<Choices_now>(\\.$choice_land) var parent0
  @IntentParameterDependency<Choices_week>(\\.$choice_country) var parent1
  private var parent: String? { parent0?.choice_land.id ?? parent1?.choice_country.id }
",
        "\
struct Rows_country: EntityStringQuery {
  private var parent: String? { nil }
",
        "  @Parameter(title: \"Row\") var choice_city: Row_city?\n",
        "    let kept_city = choice_land == nil ? choice_city?.id : kept_land.flatMap { Row_city.kept(choice_city?.id, within: $0) }\n",
        "    let kept_place = choice_place?.id\n",
    ] {
        assert!(swift.contains(part), "{part}\n{swift}");
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "compiles the generated queries and reads the rows on an iPhone simulator"]
fn a_city_that_moves_no_longer_matches_the_chosen_country() -> Result<()> {
    let mut manifest = weather();
    let entities = &mut manifest.json["intents"]["entities"];
    entities["region"] = json!({"title":"Region","rows":"regions"});
    entities["country"]["within"] = "region".into();
    manifest.json["widgets"][2]["configuration"]["parameters"]
        .as_array_mut()
        .unwrap()
        .insert(
            0,
            json!({"name":"region","type":"entity","title":"Region","entity":"region"}),
        );
    let widgets = manifest.widgets()?;
    let kinds = manifest.entity_kinds(&widgets)?;
    let refs = widgets.iter().collect::<Vec<_>>();
    let mut source =
        String::from("import AppIntents\nimport WidgetKit\nprotocol WidgetChoices {}\n");
    for kind in &kinds {
        source += &choices::entity(kind, &refs);
    }
    for widget in &widgets {
        source += &choices::swift(widget, widget.configuration.as_ref().unwrap(), &kinds);
    }
    // The command-line probe has no App Group.
    source += r##"
let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
func widgetFolder() -> URL? { folder }
@main struct Probe {
  static func main() async throws {
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: false)
    defer { try? FileManager.default.removeItem(at: folder) }
    let file = folder.appendingPathComponent("city.rows")
    let cities = #"[{"id":"a","title":"Oslo","within":"no"},{"id":"b","title":"Rome","within":"it"},{"id":"c","title":"Other","within":"e\u0301"}]"#
    try Data(cities.utf8).write(to: file)
    let ids = ["a", "absent"]
    let resolved = try await Rows_city().entities(for: ids)
    for rows in [Row_city.chosen(ids), resolved] {
      precondition(rows.map(\.id) == ids)
      precondition(rows.map(\.title) == ["Oslo", "City"])
    }
    let norway = Row_city.offered(within: "no")
    precondition(norway.map(\.id) == ["a"])
    precondition(Row_city.offered("Rome", within: "no").isEmpty)
    precondition(Row_city.offered(within: "é").isEmpty)
    var intent = Choices_now()
    intent.choice_city = norway[0]
    precondition(intent.choices[1].1 == "a")
    intent.choice_land = Row_country(id: "no", title: "Norway", detail: nil)
    precondition(intent.choices[1].1 == "a")
    var week = Choices_week()
    week.choice_region = Row_region(id: "north", title: "North", detail: nil)
    week.choice_country = intent.choice_land
    week.choice_city = norway[0]
    let countries = folder.appendingPathComponent("country.rows")
    let country = #"[{"id":"no","title":"Norway","within":"north"}]"#
    try Data(country.utf8).write(to: countries)
    precondition(week.choices.map(\.1) == ["north", "no", "a"])
    try Data(country.replacingOccurrences(of: "north", with: "south").utf8).write(to: countries)
    precondition(week.choices.map(\.1) == ["north", nil, nil])
    try Data(cities.replacingOccurrences(of: "no", with: "it").utf8).write(to: file)
    precondition(intent.choices[1].1 == nil)
    try Data("[]".utf8).write(to: file)
    precondition(intent.choices[1].1 == "a")
    let names = #"[{"id":"\u00e9","title":"Rennes","description":"Bretagne","within":"fr"},{"id":"e\u0301","title":"Lyon","description":"Rhône","within":"fr"}]"#
    try Data(names.utf8).write(to: file)
    let request = ["e\u{301}", "missing", "é", "e\u{301}"]
    precondition(Row_city.chosen([]).isEmpty)
    precondition(Row_city.chosen([request[0]]).map(\.title) == ["Lyon"])
    precondition(Row_city.chosen(["missing"]).map(\.title) == ["City"])
    precondition(Row_city.offered("lyon", within: "fr").map(\.title) == ["Lyon"])
    let chosen = try await Rows_city().entities(for: request)
    precondition(chosen.map { Data($0.id.utf8) } == request.map { Data($0.utf8) })
    precondition(chosen.map(\.title) == ["Lyon", "City", "Rennes", "Lyon"])
    precondition(Row_city.offered("RHONE", within: "fr").map(\.title) == ["Lyon"])
    precondition(Row_city.offered("RHONE", within: "it").isEmpty)
    print("passed")
  }
}
"##;
    let work = tempfile::tempdir()?;
    let main = work.path().join("Probe.swift");
    let probe = work.path().join("Probe");
    fs::write(&main, source)?;
    let args = strings(&[
        "--sdk",
        "iphonesimulator",
        "swiftc",
        "-swift-version",
        "6",
        "-target",
        "arm64-apple-ios17.0-simulator",
        "apple/widget/WidgetRows.swift",
        main.to_str().unwrap(),
        "-o",
        probe.to_str().unwrap(),
    ]);
    crate::run_swift(&args, work.path())?;
    let simulator = crate::simulator::Simulator::named_for_automation("widget-rows")?;
    let output = simulator.run_probe(&probe)?;
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "passed",
        "{output:?}"
    );
    Ok(())
}

/// Each view that the check admits, with what the extension draws of it.
const CARD: &str = r##"component Card
  inject
    snapshot_configuration: Choices
  props
    title: string
  view
    with style(color="light-dark(#112233, #445566)")
      column width="100%" height="100%" padding=8 gap=2 border="2px solid red" background-color="light-dark(white, black)" position="relative"
        view position="absolute" right=0 top=0 width=10 height=10 border-radius=5 background-color="#0000ff"
        text title role="heading" aria-level=2
        text "Seen" font-size=20 font-weight=700 title="A tooltip" color="-exact-secondary-label"
        text "Gone" display="none"
        text "Decoration" aria-hidden=true font-size=10 line-height=12px
        text "One two three four five six" width=60 font-size=10 line-height=12px
        row width=0
          text "One two" font-size=10 line-height=12px
        link "Open" href="/-exact-press/1?from=widget" font-size=10 line-height=12px
        row gap=4
          image "symbol:sf/train" width=20 height=10 color="#ff0000"
          image "assets/kettle.png" width=20 height=10 object-fit="cover" alt="A kettle"
          progress value=3 max=4 width=40
        if snapshot_configuration.note != "off"
          text snapshot_configuration.note font-size=10 line-height=12px
type Choices = { note: enum<"off", "°C"> }
type CardProps = { title: string }
type Fast = { left: number, note: string? }
component FastActivity
  props
    left: number
    note: string?
  view
    view slot="lockScreen" data-privacy="public" background-color="#102030"
      row gap=4
        text (note ?? "none") font-size=10 line-height=12px
        progress value=left max=4 width=40
    view slot="compactLeading"
      image "symbol:sf/flame" width=16 height=16
    view slot="compactTrailing"
      link `${left} h` href="/fast" font-size=10 line-height=12px
    view slot="minimal"
      progress value=left max=4 width=58 height=58 border-radius="50%" aria-label="Fast" accent-color="#9ccc65"
    view slot="expanded"
      view slot="leading"
        button name="stop" value=(note ?? "none") font-size=10 line-height=12px
          text "Stop"
      view slot="trailing"
        progress start=1700000000000 end=(1700000000000 + left * 120000) width=57.3 height=57.3 border-radius="50%" accent-color=(left == 1 ? "#9ccc65" : "#66d17a") aria-label="Fast"
      view slot="center" accent-color="light-dark(#112233, #445566)"
        progress start=1700000000000 end=1700000120000 format="countdown" width=90 height=4
      view slot="bottom" data-privacy="public" background-color="#405060"
        text "b" font-size=10 line-height=12px
component App
  view
    text "App"
"##;

fn card() -> (tempfile::TempDir, Entries) {
    let app = tempfile::tempdir().unwrap();
    let manifest = json!({
        "app": {"id": "example.card", "name": "Card"},
        "data": ["privacy"],
        "widgets": [{"kind": "card", "families": ["systemSmall"], "component": "Card",
            "props": "CardProps", "refresh": "card", "preview": {"title": "Kettle"},
            "configuration": {"title": "Card", "parameters": [{"name": "note", "type": "enum",
                "title": "Note", "values": [{"value": "off", "title": "None"},
                    {"value": "°C", "title": "Unit"}]}]}}],
        "live_activities": [{"kind": "fast", "component": "FastActivity", "state": "Fast",
            "press": "answer", "preview": {"left": 3, "note": null}}]
    });
    fs::write(app.path().join("app.contract"), CARD).unwrap();
    fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    let manifest = contract::Manifest::read(app.path()).unwrap();
    let entries = entries(app.path(), &manifest).unwrap_or_else(|e| panic!("{e}"));
    (app, entries)
}

#[test]
fn an_unused_activity_adds_nothing_to_a_widget_bundle() {
    let (app, _) = card();
    let mut manifest = contract::Manifest::read(app.path()).unwrap();
    let plan = contract::compile("component App\n  view\n    text \"App\"\n").unwrap();
    let names = digests(app.path(), &manifest, &plan).unwrap();
    assert_eq!(names.len(), 1, "{names:?}");
    assert!(names[0].starts_with("host.ios.v1.widget:card#"));

    let action = BuildAction::LinkPath {
        core: true,
        out: None,
    };
    let mut selected = core_product::Selected::of(&action);
    selected.select_companions(&action, &manifest).unwrap();
    let mut sources = Vec::new();
    selected
        .link_companions(
            app.path(),
            &manifest,
            &plan,
            &mut String::new(),
            &mut sources,
        )
        .unwrap();
    assert!(sources.iter().any(|path| path.ends_with("Values.swift")));
    assert!(!sources.iter().any(|path| path.ends_with("Placed.swift")));
    assert!(selected.placed_widgets.is_none());

    manifest.json.as_object_mut().unwrap().remove("widgets");
    let selected = crate::build::activities::for_plan(&manifest, &plan, false);
    assert!(!crate::build::images::declared(&selected));
    assert!(entries(app.path(), &selected).unwrap().is_empty());
}

/// An update brings nothing of a widget (LLP 1126.000 D13).
#[test]
fn a_widget_has_another_digest_when_an_update_would_leave_it_behind() {
    let digest = |edit: (&str, &str)| {
        let app = tempfile::tempdir().unwrap();
        let contract = r#"type Props = { title: string }
type Entry = { date: number, props: Props }
type Time = { epochAtZero: number }
type Pot = { id: string, title: string }
type Choice = { pot: string? }
component App
  resource clock = exactTime() as shape Time
  resource other = exactTime() as shape Time
  derive card = [Entry(date=clock.epochAtZero, props=Props(title="Tea"))]
  derive pots = clock.epochAtZero > 0 ? [Pot(id="1", title="Red pot")] : []
  view
    text `Kettle ${other.epochAtZero}`
component Card
  inject
    snapshot_configuration: Choice
  props
    title: string
  view
    column
      text title font-size=20
      text (snapshot_configuration.pot ?? "Any pot")
"#;
        let manifest = json!({
            "app": {"id": "example.card", "name": "Card"},
            "widgets": [{"kind": "card", "title": "Tea", "families": ["systemSmall"],
                "component": "Card", "props": "Props", "refresh": "card",
                "preview": {"title": "Tea"}, "configuration": {"title": "Card", "parameters": [
                    {"name": "pot", "type": "entity", "title": "Pot", "entity": "pot"}]}}],
            "intents": {"entities": {"pot": {"title": "Pot", "rows": "pots"},
                "cup": {"title": "Cup"}}}
        });
        for (name, text) in [
            ("app.contract", contract.to_owned()),
            ("app.json", manifest.to_string()),
        ] {
            fs::write(app.path().join(name), text.replace(edit.0, edit.1)).unwrap();
        }
        let manifest = contract::Manifest::read(app.path()).unwrap();
        let plan = contract::compile_path(&app.path().join("app.contract")).unwrap();
        let digests = digests(app.path(), &manifest, &plan).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(digests.len(), 1);
        digests[0].clone()
    };
    let installed = digest(("", ""));
    assert!(
        installed.starts_with("host.ios.v1.widget:card#"),
        "{installed}"
    );
    for edit in [
        // What only the app shows, and a value that the app computes.
        ("`Kettle ", "`The kettle is on "),
        ("props=Props(title=\"Tea\")", "props=Props(title=\"Milk\")"),
        ("Red pot", "Blue pot"),
        // A kind that the widget does not offer.
        (r#"{"title":"Cup"}"#, r#"{"title":"Mug"}"#),
    ] {
        assert_eq!(digest(edit), installed, "{edit:?}");
    }
    for edit in [
        ("font-size=20", "font-size=24"),
        ("text title", "text `${title}!`"),
        (r#""title":"Tea""#, r#""title":"Milk""#),
        ("date=clock.", "date=other."),
        ("pots = clock.", "pots = other."),
        (
            r#""rows":"pots","title":"Pot""#,
            r#""rows":"pots","title":"Kettle""#,
        ),
    ] {
        assert_ne!(digest(edit), installed, "{edit:?}");
    }
}

#[test]
fn a_session_opens_the_packaged_plan() {
    let (_app, entries) = card();
    for entry in ["card", "fast"].map(|kind| &entries[kind]) {
        assert!(exact_plan::Plan::decode(&entry.plan.encode()).is_err());
        exact_plan::Plan::decode(&plan(entry)).unwrap();
    }
}

/// A locked phone hides each placement that does not say `data-privacy="public"`.
#[test]
fn the_extension_knows_the_shape_and_the_public_placements_of_an_activity() {
    let (_app, entries) = card();
    let table = activities(&entries);
    let shape = contract::snapshot::shape_digest(&entries["fast"].plan);
    assert!(table.contains(&shape), "{table}");
    let shown = "shown: [true, false, false, false, false, false, false, true]";
    assert!(table.contains(shown), "{table}");
    assert!(bundle(&[], &[], &table, false).contains("some Widget {\n    ActivityWidget()\n  }"));
}

#[cfg(target_os = "macos")]
const PROBE: &str = r##"
import UIKit
import SwiftUI
@main struct Probe {
  static func main() {
    let plan = try! Data(contentsOf: URL(fileURLWithPath: "\(plans)/fast.plan"))
    let drawing = ActivityDrawing(plan: plan, state: #"{"note":"Eat","left":1}"#,
      place: 0, textSize: 17, date: Date(), viewport: false)
    let measured = drawing.items(CGSize(width: 140, height: 200))!
    let painted = drawing.items(measured[0].frame.size)!
    measured.withUnsafeBufferPointer { first in
      painted.withUnsafeBufferPointer { second in
        precondition(first.baseAddress == second.baseAddress)
      }
    }
    precondition(drawing.items(CGSize(width: 190, height: 200))![0].frame.width == 190)
    let ring = try! widgetFrame(
      plan: plan, props: #"{"note":"Eat","left":1}"#, size: CGSize(width: 58, height: 58),
      body: 17, date: Date(), place: 3).last!
    precondition(ring.name == "Fast" && ring.frame.size == CGSize(width: 58, height: 58))
    let image = ImageRenderer(content: WidgetItemView(item: ring, date: Date())).cgImage!
    let canvas = CGContext(data: nil, width: 58, height: 58, bitsPerComponent: 8, bytesPerRow: 58,
      space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.alphaOnly.rawValue)!
    canvas.draw(image, in: ring.frame)
    let pixels = canvas.data!.assumingMemoryBound(to: UInt8.self)
    let top = (0..<58 * 14).filter { pixels[$0] > 0 }.count
    let bottom = (44 * 58..<58 * 58).filter { pixels[$0] > 0 }.count
    precondition(top > 0 && bottom > 0 && pixels[29 * 58 + 29] == 0, "Expected a hollow ring")
    let start = Date(timeIntervalSince1970: 1_700_000_000)
    let times = start...start.addingTimeInterval(120)
    func progress(_ place: Int, left: Int = 1) -> WidgetItem {
      let state = #"{"note":"Eat","left":\#(left)}"#
      return try! widgetFrame(plan: plan, props: state, size: CGSize(width: 140, height: 200),
        body: 17, date: start.addingTimeInterval(45), place: place).last!
    }
    let circle = progress(5)
    let bar = progress(6)
    let elapsed = circle.progress!
    let remaining = bar.progress!
    precondition(elapsed.interval == times && !elapsed.countdown && elapsed.fraction == 0.375)
    precondition(remaining.interval == times && remaining.countdown && remaining.fraction == 0.625)
    precondition(elapsed.accent == WidgetColour(light: 0x9ccc65ff, dark: 0x9ccc65ff))
    precondition(remaining.accent == WidgetColour(light: 0x112233ff, dark: 0x445566ff))
    precondition(progress(5, left: 0).progress!.interval == nil && ring.progress!.interval == nil)
    // ImageRenderer substitutes placeholders for these UIKit controls. Mount them to
    // check the tint and distinguish the expired countdown from the entry's fraction.
    func check(_ item: WidgetItem, circular: Bool, tint: UInt32) {
      let view = WidgetItemView(item: item, date: start).environment(\.colorScheme, .light)
      let host = UIHostingController(rootView: view)
      host.safeAreaRegions = []
      let window = UIWindow(frame: item.frame)
      window.rootViewController = host
      window.isHidden = false
      defer { window.isHidden = true }
      host.view.layoutIfNeeded()
      func control(_ view: UIView) -> UIView? {
        if view is UIProgressView || view is UIActivityIndicatorView { return view }
        return view.subviews.lazy.compactMap(control).first
      }
      let shown = control(host.view)!
      if circular {
        precondition(shown is UIActivityIndicatorView)
      } else {
        precondition((shown as! UIProgressView).progress < 0.001)
      }
      var r: CGFloat = 0, g: CGFloat = 0, b: CGFloat = 0
      precondition(shown.tintColor.getRed(&r, green: &g, blue: &b, alpha: nil))
      let rgb = [r, g, b].reduce(UInt32(0)) { $0 << 8 | UInt32(($1 * 255).rounded()) }
      precondition(rgb == tint, "Expected tint \(tint), saw \(rgb)")
    }
    check(circle, circular: true, tint: 0x9ccc65)
    check(bar, circular: false, tint: 0x112233)
    draw("card", nil, nil)
    var intent = Choices_card()
    intent.choice_note = .v_c2_b0C
    draw("card", nil, nil, WidgetSelection(intent.choices))
    for place in [0, 1, 2, 4, 7] { draw("fast", #"{"note":"Eat","left":1}"#, place) }
    draw("fast", #"{"left":1}"#, 0)
  }
  static func draw(
    _ kind: String, _ props: String?, _ place: Int?, _ choices: WidgetSelection = WidgetSelection()
  ) {
    do {
      let plan = try Data(contentsOf: URL(fileURLWithPath: "\(plans)/\(kind).plan"))
      let size = CGSize(width: 140, height: 200)
      print("\(kind) \(place ?? 0)")
      for item in try widgetFrame(
        plan: plan, props: props, choices: choices, size: size, body: 17, date: Date(), place: place)
      {
        let frame = item.frame
        var line = "\(Int(frame.minX)),\(Int(frame.minY)) \(Int(frame.width))x\(Int(frame.height))"
        if let paint = item.paint {
          line += " ground \(String(paint.background_light, radix: 16)) border \(paint.top)"
        }
        if let text = item.paragraph {
          let font = text.font
          let light = String(text.colour?.light ?? 0, radix: 16)
          line += " \(text.text) \(Int(font.size))/\(font.weight) \(light)"
        }
        if let link = item.link { line += " opens \(link)" }
        if let press = item.target.press { line += " presses \(press.name) with \(press.value)" }
        if let picture = item.picture {
          let light = String(picture.style?.light ?? 0, radix: 16)
          line += " \(picture.symbol ? "symbol" : "picture") \(picture.source) \(light)"
          line += " fit \(picture.style?.fit ?? 0) '\(item.name)'"
        }
        if let progress = item.progress { line += " done \(progress.fraction)" }
        print(line + (item.heading ? " heading" : "") + (item.hidden ? " hidden" : ""))
      }
    } catch {
      print("error: \(error)")
    }
  }
}
"##;

#[cfg(target_os = "macos")]
#[test]
#[ignore = "daily: compiles the extension's Swift and lays a widget out on an iOS simulator"]
fn the_extension_lays_out_what_the_check_admits() {
    let (app, entries) = card();
    let work = app.path().join("out");
    let sdk = crate::run(
        "xcrun",
        &strings(&["--sdk", "iphonesimulator", "--show-sdk-path"]),
    )
    .unwrap();
    let triple = "arm64-apple-ios17.0-simulator";
    let (mut args, _) = module(
        &work,
        &entries,
        &[],
        "iphonesimulator",
        sdk.trim(),
        triple,
        false,
        RefreshLink::None,
    )
    .unwrap();
    // The probe starts instead of the extension.
    let declared = work.join("Declared.swift");
    let swift = fs::read_to_string(&declared).unwrap();
    fs::write(&declared, swift.replace("@main ", "")).unwrap();
    for (kind, entry) in &entries {
        fs::write(work.join(format!("{kind}.plan")), plan(entry)).unwrap();
    }
    let main = work.join("Probe.swift");
    fs::write(&main, format!("{PROBE}let plans = {work:?}\n")).unwrap();
    let probe = work.join("Probe");
    args.push(main.display().to_string());
    args.push(
        session(true, true, false, false)
            .unwrap()
            .display()
            .to_string(),
    );
    args.extend(strings(&["-emit-executable", "-o"]));
    args.push(probe.display().to_string());
    crate::run_swift(&args, &work).unwrap();
    let simulator = crate::simulator::Simulator::named_for_automation("widgets").unwrap();
    let output = simulator.run_probe(&probe).unwrap();
    assert!(output.status.success(), "{output:?}");
    let drawn = String::from_utf8_lossy(&output.stdout);
    let card = |note: &str| {
        format!(
            "\
card 0
0,0 160x220 ground ffffffff border 2.0
10,10 140x28 Kettle 22/400 112233ff heading
10,40 140x23 Seen 20/700 3c3c4399
10,65 140x12 Decoration 10/0 112233ff hidden
10,79 60x36 One two three four five six 10/0 112233ff
10,117 0x24
10,117 20x24 One two 10/0 112233ff
10,143 140x12 opens exact3:///-exact-press/1?from=widget
10,143 140x12 Open 10/0 112233ff
{note}148,2 10x10 ground ffff border 0.0
10,157 140x17
34,157 20x10 picture assets/kettle.png 0 fit 3 'A kettle'
58,157 40x17 done 0.75
10,157 20x10 symbol train ff0000ff fit 0 ''
"
        )
    };
    let activities = "\
fast 0
0,0 140x17 ground 102030ff border 0.0
0,0 140x17
0,0 16x17 Eat 10/0 0
20,0 40x17 done 0.25
fast 1
0,0 16x16
0,0 16x16 symbol flame 0 fit 0 ''
fast 2
0,0 14x12
0,0 14x12 opens exact3:///fast
0,0 14x12 1 h 10/0 88ffff
fast 4
0,0 23x12
0,0 23x12 presses stop with Eat
0,0 23x12 Stop 10/0 0
fast 7
0,0 140x12 ground 405060ff border 0.0
0,0 140x12 b 10/0 0
fast 0
error: the state has another shape
";
    let chosen = card("10,176 140x12 °C 10/0 112233ff\n");
    assert_eq!(
        drawn,
        format!("{}{chosen}{activities}", card("")),
        "{output:?}"
    );
}

#[test]
fn an_origin_omits_activities_even_when_it_reads_them() {
    let (app, _) = card();
    let mut manifest = contract::Manifest::read(app.path()).unwrap();
    manifest.json.as_object_mut().unwrap().remove("widgets");
    let plan = contract::compile(
        r#"type Facts = { linked: bool }
component App:
  resource facts = exactActivities() as shape Facts
  view:
    text `${facts.linked}`
"#,
    )
    .unwrap();
    assert!(exact_core_plan::uses_activities(&plan));
    let selected = crate::build::activities::for_plan(&manifest, &plan, true);
    assert!(!crate::build::images::declared(&selected));
    assert!(digests(app.path(), &selected, &plan).unwrap().is_empty());
}

#[test]
fn drawer_widget_cannot_read_placements() {
    let (app, _) = card();
    let manifest = contract::Manifest::read(app.path()).unwrap();
    fs::create_dir(app.path().join("data")).unwrap();
    fs::write(app.path().join("data/Cargo.toml"), "").unwrap();
    let plan = contract::compile(
        r##"type Placement = { family: string }
type Placed = { readAt: number?, placements: Placement[] }
component App:
  resource placed = placedWidgets(kind="card") as shape Placed
  view:
    column:
      text "${placed.placements.length}"
      canvas surface=rectangle(32, "#d02020") width=32 height=32
"##,
    )
    .unwrap();
    let action = BuildAction::LinkSimulatorApp;
    let mut selected = core_product::Selected::of(&action);
    selected.select_companions(&action, &manifest).unwrap();
    let error = selected
        .link_companions(
            app.path(),
            &manifest,
            &plan,
            &mut String::new(),
            &mut Vec::new(),
        )
        .unwrap_err();
    assert!(
        error.to_string().contains(contract::PLACED_ON_IOS),
        "{error}"
    );
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "runs Rust and Kotlin widget refreshes with HTTP on a fresh iOS simulator"]
fn phone_widget_extension_runs_compiled_app_code_with_http() -> Result<()> {
    let simulator =
        crate::simulator::Simulator::fresh_named(&format!("phone-widget-{}", std::process::id()))?;
    for language in [
        exact_library_build::Language::Rust,
        exact_library_build::Language::Kotlin,
    ] {
        if exact_library_build::test_compiler(language) {
            run_phone_widget(&simulator, language)?;
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn run_phone_widget(
    simulator: &crate::simulator::Simulator,
    language: exact_library_build::Language,
) -> Result<()> {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let server = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut req = Vec::new();
            let mut buf = [0u8; 512];
            while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break;
                }
                req.extend_from_slice(&buf[..n]);
            }
            let body = "PhoneWidgetLive";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let app = tempfile::tempdir()?;
    let dir = app.path();
    fs::write(
        dir.join("app.json"),
        json!({
            "app": {"id": "org.example.phonetrains", "name": "PhoneTrains"},
            "grants": [format!("net.fetch http://127.0.0.1:{port}")],
            "host": {"ios": {"minimumOS": "17.0"}},
            "widgets": [{
                "kind": "next-trains",
                "title": "Next Trains",
                "families": ["systemSmall", "systemMedium"],
                "component": "NextTrains",
                "props": "NextTrainsProps",
                "refresh": "nextTrains",
                "preview": {"station": "Preview", "departures": []}
            }]
        })
        .to_string(),
    )?;
    fs::write(
        dir.join("app.contract"),
        r#"type WidgetDeparture = { id: string, headsign: string, at: number }
type NextTrainsProps = { station: string, departures: WidgetDeparture[] }
component App:
  view:
    text "Phone"
component NextTrains:
  props:
    station: string
    departures: WidgetDeparture[]
  view:
    column:
      text station
      for d in departures key=d.id:
        text d.headsign
"#,
    )?;
    if language == exact_library_build::Language::Kotlin {
        fs::write(
            dir.join("app.kt"),
            format!(
                r#"import exact.app.*
import exact.types.*

class Trains {{
    suspend fun nextTrains(now: Double): List<SnapshotTimelineEntry> {{
        val note = Http.get("http://127.0.0.1:{port}/status").send().body.decodeToString()
        val departure = WidgetDeparture(id = "t1", headsign = "San Jose", at = now + 600000.0)
        val props = NextTrainsProps(station = "Palo Alto ($note)", departures = listOf(departure))
        return listOf(SnapshotTimelineEntry(date = now, props = props))
    }}
}}

val exactApp = exactExport(::Trains, "nextTrains")
"#
            ),
        )?;
    } else {
        fs::write(
            dir.join("app.rs"),
            format!(
                r#"use exact_app::{{http, Error}};
use exact_types::{{NextTrainsProps, SnapshotTimelineEntry, WidgetDeparture}};

exact_app::export!(App: nextTrains);

#[derive(Default)]
struct App;

impl App {{
    async fn next_trains(&self, now: f64) -> Result<Vec<SnapshotTimelineEntry>, Error> {{
        let reply = http::get("http://127.0.0.1:{port}/status").send().await?;
        let note = String::from_utf8_lossy(&reply.body).into_owned();
        Ok(vec![SnapshotTimelineEntry {{
            date: now,
            props: NextTrainsProps {{
                station: format!("Palo Alto ({{note}})"),
                departures: vec![WidgetDeparture {{
                    id: "t1".into(),
                    headsign: "San Jose".into(),
                    at: now + 600_000.0,
                }}],
            }},
        }}])
    }}
}}
"#
            ),
        )?;
    }
    let manifest = contract::Manifest::read(dir)?;
    let entries = entries(dir, &manifest)?;
    let refreshes = library_refreshes(dir, &entries, app_code::Host::Ios)?;
    assert_eq!(refreshes, ["next-trains"]);

    let work = dir.join("out");
    write_plans(&work, &entries)?;
    write_refreshes(&work, &entries, &refreshes)?;
    let sdk = crate::run(
        "xcrun",
        &strings(&["--sdk", "iphonesimulator", "--show-sdk-path"]),
    )?;
    let triple = "arm64-apple-ios17.0-simulator";
    let (mut args, _) = module(
        &work,
        &entries,
        &[],
        "iphonesimulator",
        sdk.trim(),
        triple,
        false,
        RefreshLink::Library { http: true },
    )?;
    let declared = work.join("Declared.swift");
    fs::write(
        &declared,
        fs::read_to_string(&declared)?.replace("@main ", ""),
    )?;
    let code = app_code::Build {
        app: dir,
        manifest: &manifest.json,
        work: work.join("app-code"),
        target: catalogue::target(true),
        minimum: "17.0",
        plan: None,
    };
    let (objects, flags) = code.objects_with_flags(true).map_err(Failure::check)?;
    let probe_src = work.join("Probe.swift");
    fs::write(
        &probe_src,
        format!(
            r#"import Foundation
@main struct Probe {{
  static func main() throws {{
    let refresh = try Data(contentsOf: URL(fileURLWithPath: {:?}))
    let plan = try Data(contentsOf: URL(fileURLWithPath: {:?}))
    var output: String?
    let ok = refresh.withUnsafeBytes {{ buf in
      let base = buf.bindMemory(to: UInt8.self).baseAddress
      let write: @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<UInt8>?, Int) -> Void = {{
        ctx, ptr, len in
        guard let ctx else {{ return }}
        let text = if let ptr, len > 0 {{
          String(decoding: UnsafeBufferPointer(start: ptr, count: len), as: UTF8.self)
        }} else {{ "" }}
        ctx.assumingMemoryBound(to: String?.self).pointee = text
      }}
      return withUnsafeMutablePointer(to: &output) {{ out in
        exact_widget_library_refresh_http(
          base, buf.count, exact_app_libraries(), 1_787_915_400_000,
          openLibraryHTTP, startLibraryHTTP, readNextLibraryHTTP, pushBodyLibraryHTTP,
          cancelLibraryHTTP, closeLibraryHTTP, out, write)
      }}
    }}
    precondition(ok)
    let line = output!.split(separator: "\n").first!
    let props = String(line.split(separator: " ", maxSplits: 1)[1])
    let items = try widgetFrame(
      plan: plan, props: props, size: CGSize(width: 158, height: 158), body: 17, date: Date())
    let texts = items.compactMap {{ $0.paragraph?.text }}
    print("PHONE_WIDGET_OK:" + texts.joined(separator: "|"))
  }}
}}
"#,
            work.join("next-trains.refresh").display().to_string(),
            work.join("next-trains.plan").display().to_string()
        ),
    )?;
    let probe = work.join("Probe");
    args.push(probe_src.display().to_string());
    args.push(session(true, false, true, true)?.display().to_string());
    args.extend(objects.iter().map(|path| path.display().to_string()));
    args.extend(flags);
    args.extend(strings(&[
        "-emit-executable",
        "-Xlinker",
        "-dead_strip",
        "-o",
    ]));
    args.push(probe.display().to_string());
    crate::run_swift(&args, &work)?;

    let syms = crate::run("xcrun", &["nm".into(), probe.display().to_string()])?;
    assert!(syms.contains("exact_widget_library_refresh_http"));
    assert!(!syms.contains("exact_ibex_carrier"));

    let output = simulator.run_probe(&probe)?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("PHONE_WIDGET_OK:Palo Alto (PhoneWidgetLive)|San Jose"),
        "{output:?}"
    );
    server.join().unwrap();
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "links both simulator products"]
fn local_widget_writers() -> Result<()> {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let source = app.join("app.contract");
    let manifest = json!({"app":{"name":"Shelf","id":"org.example.shelf"},
        "host":{"ios":{"minimumOS":"17.0"}},
        "widgets":[{"kind":"reading","families":["systemSmall"],"component":"Reading",
        "props":"Props","refresh":"values","preview":{"title":"empty"}}]});
    fs::write(app.join("app.json"), manifest.to_string())?;
    for (name, declarations, view, writer) in [
        ("local-widget", "type Note = { id: string, title: string, updatedAt: number }\ncollection notes: Note key id origin:\n  order (updatedAt desc)",
        "list virtualized=true height=384 estimated-item-height=48:\n        for n in notes:\n          text n.title", "_exact_origin_view_widget_values"),
        ("drawer-widget", "", r##"canvas surface=rectangle(32, "#d02020") width=32 height=32"##, "_exact_session_widget_values"),
    ] {
        if declarations.is_empty() {
            crate::tests::link_directory(crate::root().join("apple/tool/tests/canvas/resident/data"), app.join("data")).map_err(|e| e.to_string())?;
        }
        fs::write(&source, format!(r#"type Props = {{ title: string }}
type Entry = {{ date: number, props: Props }}
{declarations}
component App:
  state label = "First"
  derive values = [Entry(date=1, props=Props(title=label))]
  view:
    column:
      text label
      {view}
component Reading:
  props:
    title: string
  view:
    text title
"#))?;
        let product = build_path(Options::development(true), name, &source, true)?;
        let map = ledger::product_link_map(&product)?;
        assert!(
            ledger::live_symbols(&map)?.contains(&writer.as_bytes()),
            "{name} lacks {writer}"
        );
    }
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "links and executes iOS widget refresh probes for C, C++, Zig, Laser S, and Blood on an iOS simulator"]
fn ios_widget_links_and_runs_c_cpp_zig_laser_and_blood() -> Result<()> {
    let app_contract = r#"type DemoWidgetProps = { heading: string, subtitle: string }
type DemoWidgetEntry = { date: number, props: DemoWidgetProps }

component App:
  resource feed = demoWidget(1000) as shape DemoWidgetEntry[]
  view:
    text "App"

component DemoWidget:
  props:
    heading: string
    subtitle: string
  view:
    column:
      text heading
      text subtitle
"#;
    let manifest_text = json!({
        "app": {"id": "org.example.ioswidgetlangs", "name": "WidgetLangs"},
        "host": {"ios": {"minimumOS": "17.0"}},
        "widgets": [{
            "kind": "demo-widget",
            "title": "Demo Widget",
            "families": ["systemSmall"],
            "component": "DemoWidget",
            "props": "DemoWidgetProps",
            "refresh": "demoWidget",
            "preview": {"heading": "Preview", "subtitle": "wait"}
        }]
    })
    .to_string();
    let langs: [(&str, &str, &str); 5] = [
        (
            "c",
            "app.c",
            r#"#include "exact_types.h"
typedef struct { int u; } App;
static void demoWidget(App *a, exact_call *call, double now) {
    (void)a;
    DemoWidgetEntry e = { now, { exact_str_lit("ios-widget-c"), exact_str_lit("ok") } };
    DemoWidgetEntryList l = { &e, 1u };
    exact_answer_demoWidget(call, l);
}
EXACT_EXPORT(App, demoWidget);
"#,
        ),
        (
            "cpp",
            "app.cpp",
            r#"#include "exact_types.hpp"
struct App {
    exact::Task<std::vector<DemoWidgetEntry>> demoWidget(double now) {
        co_return std::vector<DemoWidgetEntry>{
            DemoWidgetEntry{ now, DemoWidgetProps{ "ios-widget-cpp", "ok" } }
        };
    }
};
EXACT_EXPORT(App, demoWidget);
"#,
        ),
        (
            "zig",
            "app.zig",
            r#"const exact = @import("exact_app");
const types = @import("exact_types");
pub const exact_sources = .{"demoWidget"};
pub const App = struct {
    pub fn demoWidget(_: *App, call: *exact.Call, now: f64) void {
        const entries = [_]types.DemoWidgetEntry{.{
            .date = now,
            .props = .{ .heading = "ios-widget-zig", .subtitle = "ok" },
        }};
        const slice: []const types.DemoWidgetEntry = &entries;
        call.answer(slice);
    }
};
"#,
        ),
        (
            "laser",
            "app.lsr",
            "use exact_app\nuse exact_types\nconst EXACT_SOURCES = \"demoWidget\"\nrecord App:\n\t_u: u32\nfn demoWidget(edit app: App, call: u64, now: f64):\n\tvar entries: DemoWidgetEntry[+]\n\tentries.add(DemoWidgetEntry(date: now, props: DemoWidgetProps(heading: str(\"ios-widget-laser\"), subtitle: str(\"ok\"))))\n\tanswer_demoWidget(call, entries)\n",
        ),
        (
            "blood",
            "app.blood",
            r#"namespace app
pub const EXACT_SOURCES: str = "demoWidget"
pub struct App { pub u: u32 }
pub fn app_init() -> App { App { u: 0 } }
pub fn demoWidget(mut app: App, call: exact.Call, now: f64) needs { exact.Host } {
    exact_types.answer_demoWidget(call, [exact_types.DemoWidgetEntry {
        date: now,
        props: exact_types.DemoWidgetProps { heading: "ios-widget-blood", subtitle: "ok" },
    }])
}
"#,
        ),
    ];

    let sdk = crate::run(
        "xcrun",
        &strings(&["--sdk", "iphonesimulator", "--show-sdk-path"]),
    )?;
    let triple = "arm64-apple-ios17.0-simulator";
    let widget_archive = session(true, false, true, false)?;
    let simulator = crate::simulator::Simulator::named_for_automation("ios-widget-5langs")?;

    for (lang, file, source) in langs {
        let scratch = tempfile::tempdir().unwrap();
        let dir = scratch.path();
        fs::write(dir.join("app.json"), &manifest_text)?;
        fs::write(dir.join("app.contract"), app_contract)?;
        fs::write(dir.join(file), source)?;

        let manifest = contract::Manifest::read(dir)?;
        let entries = entries(dir, &manifest)?;
        let refreshes = library_refreshes(dir, &entries, app_code::Host::Ios)?;
        assert_eq!(refreshes, ["demo-widget"], "{lang}");

        let work = dir.join("out");
        write_plans(&work, &entries)?;
        write_refreshes(&work, &entries, &refreshes)?;
        let (mut args, _) = module(
            &work,
            &entries,
            &[],
            "iphonesimulator",
            sdk.trim(),
            triple,
            false,
            RefreshLink::Library { http: false },
        )?;
        let declared = work.join("Declared.swift");
        fs::write(
            &declared,
            fs::read_to_string(&declared)?.replace("@main ", ""),
        )?;
        let code = app_code::Build {
            app: dir,
            manifest: &manifest.json,
            work: work.join("app-code"),
            target: catalogue::target(true),
            minimum: "17.0",
            plan: None,
        };
        let (objects, flags) = code.objects_with_flags(true).map_err(Failure::check)?;
        let probe_src = work.join("Probe.swift");
        fs::write(
            &probe_src,
            format!(
                r#"import Foundation
@main struct Probe {{
  static func main() throws {{
    let refresh = try Data(contentsOf: URL(fileURLWithPath: {:?}))
    let plan = try Data(contentsOf: URL(fileURLWithPath: {:?}))
    var output: String?
    let ok = refresh.withUnsafeBytes {{ buf in
      let base = buf.bindMemory(to: UInt8.self).baseAddress
      let write: @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<UInt8>?, Int) -> Void = {{
        ctx, ptr, len in
        guard let ctx else {{ return }}
        let text = if let ptr, len > 0 {{
          String(decoding: UnsafeBufferPointer(start: ptr, count: len), as: UTF8.self)
        }} else {{ "" }}
        ctx.assumingMemoryBound(to: String?.self).pointee = text
      }}
      return withUnsafeMutablePointer(to: &output) {{ out in
        exact_widget_library_refresh(base, buf.count, exact_app_libraries(), 1_787_915_400_000, out, write)
      }}
    }}
    precondition(ok)
    let line = output!.split(separator: "\n").first!
    let props = String(line.split(separator: " ", maxSplits: 1)[1])
    let items = try widgetFrame(
      plan: plan, props: props, size: CGSize(width: 158, height: 158), body: 17, date: Date())
    let texts = items.compactMap {{ $0.paragraph?.text }}
    print("IOS_WIDGET_OK:" + texts.joined(separator: "|"))
  }}
}}
"#,
                work.join("demo-widget.refresh").display().to_string(),
                work.join("demo-widget.plan").display().to_string()
            ),
        )?;
        let probe = work.join("Probe");
        args.push(probe_src.display().to_string());
        args.push(widget_archive.display().to_string());
        args.extend(objects.iter().map(|p| p.display().to_string()));
        args.extend(flags);
        args.extend(strings(&[
            "-emit-executable",
            "-Xlinker",
            "-dead_strip",
            "-o",
        ]));
        args.push(probe.display().to_string());
        crate::run_swift(&args, &work)?;

        let syms = crate::run("xcrun", &["nm".into(), probe.display().to_string()])?;
        assert!(syms.contains("exact_widget_library_refresh"), "{lang}");
        assert!(!syms.contains("exact_ibex_carrier"), "{lang} pulled Ibex");

        let output = simulator.run_probe(&probe)?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains(&format!("IOS_WIDGET_OK:ios-widget-{lang}|ok")),
            "{lang}: {output:?}"
        );
    }
    Ok(())
}

#[test]
fn module_wake_returns_the_widget_resource() {
    use crate::build::swift_hooks::SwiftHooks;
    let plan = contract::compile(
        r#"type Props = { title: string }
type Entry = { date: number, props: Props }
component App:
  resource widget = nights() as shape Entry[]
  view:
    text "{widget.length}"
"#,
    )
    .unwrap();
    let code = r#"export async function nights() { return [{date: 2, props: {title: "Sleep"}}]; }"#;
    let ibc = exact_js_ibex_compile::compile_module("app.ts", code).unwrap();
    let mut manifest = contract::Manifest::default();
    manifest.json = json!({"widgets": [{"kind": "sleep-debt", "component": "Card", "props": "Props",
        "refresh": "widget", "families": ["systemSmall"], "preview": {"title": ""}}],
        "background_tasks": [{"kind": "module", "id": "sleep", "handler": "nights"}]});
    let app = tempfile::tempdir().unwrap();
    let check = |m: &contract::Manifest, writer: bool| {
        let (mut registry, mut header, mut sources) = Default::default();
        SwiftHooks::default()
            .prepare_background(
                app.path(),
                "com.example.sleep",
                m,
                &plan,
                Some(&ibc.bytes),
                true,
                writer.then_some(&mut registry),
                &mut header,
                &mut sources,
            )
            .map(|_| (registry, header, sources))
    };
    let (registry, header, sources) = check(&manifest, true).unwrap();
    assert!(registry.contains(r#""nights": ["sleep-debt"]"#));
    assert!(header.contains("exact_widget_wake_values"));
    assert!(sources
        .iter()
        .any(|s| s.ends_with("background/WidgetWake.swift")));
    let (registry, header, sources) = check(&manifest, false).unwrap();
    assert!(!registry.contains("widgetWakeKinds"));
    assert!(!header.contains("exact_widget_wake_values"));
    assert!(!sources
        .iter()
        .any(|s| s.ends_with("background/WidgetWake.swift")));
    manifest.json["background_tasks"][0]["kind"] = json!("refresh");
    assert!(check(&manifest, true).is_err());
    manifest.json["background_tasks"][0]["kind"] = json!("module");
    manifest.json["widgets"][0]["refresh"] = json!("other");
    assert!(check(&manifest, true).is_err());
}
