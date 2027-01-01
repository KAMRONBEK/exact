use crate::expr::Helper;

impl Helper {
    pub(crate) fn example(self) -> Option<(&'static str, &'static str)> {
        Some(match self {
            Helper::Equal => ("equal", r#"( [count] == [1] ? "one" : "many" )"#),
            Helper::CountScalars => ("$scalars", "Array.from(slug).length"),
            Helper::Slice => ("$slice", "slug.slice(0, 1)"),
            Helper::Graphemes => ("$segments", "graphemes(slug).length"),
            Helper::FoldAccents => ("$foldAccents", "foldAccents(slug)"),
            Helper::FoldLatinAccents => ("$foldLatinAccents", "foldLatinAccents(slug)"),
            Helper::FirstGraphemes => ("$graphemes", "firstGraphemes(slug, 1)"),
            Helper::Locale => ("$locale", "canonicalLocale(slug)"),
            Helper::Number => ("$num", "parseNumber(slug)"),
            Helper::Parsed => ("$parsed", "parseNumber(Row(text=slug).text)"),
            Helper::MsunNotice | Helper::Trig | Helper::High | Helper::ExpKernel => return None,
            Helper::Cbrt => ("$cbrt", "cbrt(count)"),
            Helper::Atan2 => ("$atan2", "atan2(count, 2)"),
            Helper::Exp => ("$exp", "exp(count)"),
            Helper::Log => ("$log", "log(count)"),
            Helper::Pow => ("$pow", "pow(count, 2)"),
            Helper::Sin => ("$sin", "sin(count)"),
            Helper::Cos => ("$cos", "cos(count)"),
            Helper::Fixed => ("$fixed", "count.toFixed(2)"),
            Helper::Units => ("$units", "formatDecimal(count, 2)"),
            Helper::Decimal => ("$decimal", r#"formatNumber(count, "decimal")"#),
            Helper::Styled => ("$styled", r#"formatNumber(count, "percent")"#),
            // Only development pages count evaluations and list steps.
            Helper::DeriveWork | Helper::ListSteps => return None,
            // Only an action or a development page that counts its list steps calls these.
            Helper::ActionFind
            | Helper::CountedLookup
            | Helper::CountedRange
            | Helper::CountedJoin
            | Helper::CountedSum
            | Helper::CountedConcat
            | Helper::CountedFlat
            | Helper::CountedSplit
            | Helper::CountedGraphemes
            | Helper::CountedSlice
            | Helper::CountedIncludes
            | Helper::CountedIndexOf => return None,
            // A component call in a page with qualified keys reaches it.
            Helper::UseKey => return None,
            // Only a wide record update (6+ fields, 5+ unchanged) calls it.
            Helper::RecordUpdate => return None,
            // `$graphemes` and `$segments` call its method.
            Helper::Clusters => return None,
            Helper::Range => ("$range", "range(count).length"),
            Helper::CalendarAdd => ("$calendarAdd", r#"calendarAdd(slug, count, "days")"#),
            Helper::CalendarDiff => (
                "$calendarDiff",
                r#"calendarDiff(slug, "2026-01-01", "days")"#,
            ),
            // The localized fixture in region_tx_tests also checks the names table, and
            // texts-browser.test.mjs checks the other formats.
            Helper::Names
            | Helper::DateName
            | Helper::Fill
            | Helper::LocalDate
            | Helper::LocalRange
            | Helper::LocalTime
            | Helper::LocalDay
            | Helper::LocalNumber
            | Helper::Bytes
            | Helper::LocalForm
            | Helper::LocalFileSize
            | Helper::Elapsed
            | Helper::LocalDuration
            | Helper::Relative
            | Helper::LocalRelativeTime => return None,
            Helper::RelativeTime => ("$relativeTime", "relativeTime(count)"),
            Helper::Duration => ("$duration", r#"formatDuration(count, "short")"#),
            Helper::FileSize => ("$fileSize", r#"formatNumber(count, "file")"#),
            Helper::Month => ("$date", r#"formatDate(slug, 0, "month-short")"#),
            Helper::FullDate => ("$date", r#"formatDate(slug, 0, "full")"#),
            Helper::Weekday => ("$weekday", r#"formatDate(slug, 0, "weekday-narrow")"#),
            Helper::UtcOffsetAt => ("$utcOffsetAt", r#"utcOffsetAt(count, "UTC")"#),
            Helper::ZoneNames => ("$namedOffset", "utcOffsetAt(count, slug)"),
            Helper::Shortcut => ("$shortcut", "formatShortcut(slug)"),
            Helper::TimestampAt => ("$timestampAt", r#"timestampAt(slug, "05:00", "UTC") ?? 0"#),
            Helper::NamedTimestampAt => (
                "$namedTimestampAt",
                r#"timestampAt("2026-03-08", slug, slug) ?? 0"#,
            ),
            Helper::Date => ("$date", r#"formatDate(count, 0, "iso")"#),
            Helper::DateRange => ("$dateRange", r#"formatDateRange(slug, slug, "medium")"#),
            Helper::Day => ("$day", r#"formatDay(count, 0, 0, "section")"#),
            Helper::Time => ("$time", r#"formatTime(count, 60, "short")"#),
            Helper::EscapeHtml => ("$escapeHtml", "escapeHtml(slug)"),
            Helper::Sort => ("$sort", "sortBy([count, 1], x => x).length"),
            Helper::Data => ("$dataValue", "slug"),
            Helper::Custom
            | Helper::RouteCall
            | Helper::PressRole
            | Helper::SelectIds
            | Helper::SlotGroup
            | Helper::ResourceField
            | Helper::StringExtent
            | Helper::CheckedConcat
            | Helper::CheckedText
            | Helper::CheckedJoin
            | Helper::ListBudget
            | Helper::ListMap
            | Helper::CheckedList
            | Helper::RangeLimit
            | Helper::Membership
            | Helper::InvalidLength
            | Helper::Finite
            | Helper::FiniteParts => return None,
        })
    }
}

fn calls_and_declarations(script: &str, fixture: &str) -> Vec<String> {
    let mut missing = Vec::new();
    for name in Helper::ALL
        .iter()
        .copied()
        .filter_map(Helper::example)
        .map(|(name, _)| name)
        .chain(["urlEncode", "$dataObject"])
    {
        // A development page prints a slice with the count of its list steps.
        let counted = name == "$slice" && fixture == "development=true";
        if !counted && !script.contains(&format!("{name}(")) {
            missing.push(format!("{fixture}: expected a call to {name}"));
        }
        if !script.contains(&format!("const {name}="))
            && !script.contains(&format!("function {name}("))
        {
            missing.push(format!("{fixture}: no definition for {name}"));
        }
    }
    missing
}

#[test]
fn generated_dataset_expressions_carry_their_helpers() {
    let cases = Helper::ALL
        .iter()
        .copied()
        .filter_map(Helper::example)
        .map(|(_, expression)| expression)
        .collect::<Vec<_>>();
    let fields = cases
        .iter()
        .enumerate()
        .map(|(index, expression)| format!("data-word{index}={expression}"))
        .collect::<Vec<_>>()
        .join(" ");
    let mut words = (0..cases.len())
        .map(|i| format!("word{i}"))
        .collect::<Vec<_>>();
    words.push("segment".into());
    let source = format!(
        r#"routes nav:
  tab home "/" render=build

type Row = {{
  text: string,
}}

component App:
  state count = 1
  state slug = "old"
  action change:
    count = 2
    slug = "with space"
  view:
    main:
      button press=change:
        text "Change"
      section {fields} data-segment=encodeRouteSegment(slug)
"#
    );
    let mut failures = Vec::new();
    for development in [false, true] {
        let label = format!("development={development}");
        let (_dir, mut request) = crate::regressions_tests::fixture(&source);
        request.development = development;
        let manifest = serde_json::json!({
            "name": "Expression helpers",
            "app": {"id": "dev.exact.fixture.data-helpers", "name": "Expression helpers"},
            "data": words,
        });
        std::fs::write(request.app.join("app.json"), manifest.to_string()).unwrap();
        let result = crate::build_unmeasured(&request);
        assert_eq!(result.exit_code, 0, "{label}: {:?}", result.findings);
        let html = std::fs::read_to_string(request.out.join("index.html")).unwrap();
        let scripts = html
            .split("<script")
            .skip(1)
            .filter_map(|part| {
                let (attributes, rest) = part.split_once('>')?;
                (!attributes.contains("application/json"))
                    .then(|| rest.split_once("</script>").unwrap().0)
            })
            .filter(|script| script.contains("$dataValue("))
            .collect::<Vec<_>>();
        assert_eq!(
            scripts.len(),
            1,
            "{label}: one script evaluates the generated dataset"
        );
        let script = scripts[0];
        failures.extend(calls_and_declarations(script, &label));
        let binding = "const urlEncode=";
        assert_eq!(
            script.matches(binding).count(),
            1,
            "{label}: seed reaches the encoder"
        );
        let seeded = script.replacen(binding, "const unusedEncode=", 1);
        assert!(calls_and_declarations(&seeded, &label)
            .iter()
            .any(|why| why.ends_with("no definition for urlEncode")));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn an_attribute_can_select_a_scalar_from_a_filtered_record_list() {
    let source = r#"type Choice = {
  id: number,
  label: string,
}
component App:
  state target = 1
  action change:
    target = target + 1
  view:
    column:
      button "Next" press=change
      text "Color" data-choice=([Choice(id=1,label="red"), Choice(id=2,label="blue")].filter(c => c.id == target).map(c => c.label).join(""))
"#;
    let (_dir, request) = crate::regressions_tests::fixture(source);
    let manifest = serde_json::json!({
        "name":"Choices", "app":{"id":"dev.test.choices","name":"Choices"},"data":["choice"]
    });
    std::fs::write(request.app.join("app.json"), manifest.to_string()).unwrap();
    let result = crate::build_unmeasured(&request);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = std::fs::read_to_string(request.out.join("index.html")).unwrap();
    assert!(html.contains("data-choice=\"red\""));
}

#[test]
fn live_native_props_match_the_engine_for_nested_options_and_lists() {
    use exact_plan::{asm::Asm, builder::PlanBuilder, TypeKind, Value};

    let schema = r#"{"l":{"r":[["label",{"o":0}],["points",{"l":{"o":0}}]]}}"#;
    let mut b = PlanBuilder::new(0, 1);
    let text = b.primitive(TypeKind::String);
    let number = b.primitive(TypeKind::Number);
    let label = b.option(text);
    let point = b.option(number);
    let points = b.list(point);
    let row = b.record("Row", &[("label", label), ("points", points)]);
    let rows = b.list(row);
    let empty = b.constant(&Value::list(vec![]));
    let slot = b.slot("rows", rows, empty);
    let mut body = Asm::new();
    body.str(b.str("enabled"))
        .bool(true)
        .str(b.str("items"))
        .str(b.str(schema))
        .list(2)
        .load_slot(slot)
        .native_props(2);
    let code = b.code(body);
    b.derive("props", text, code);
    let plan = b.finish().unwrap();
    let js = super::collect_native_props(&crate::plan::Plan::new(&plan), code, &Default::default())
        .unwrap();

    let values = Value::list(vec![
        Value::record(vec![
            Value::NONE,
            Value::list(vec![
                Value::some(Value::Number(2.5)),
                Value::NONE,
                Value::some(Value::Number(f64::INFINITY)),
            ]),
        ]),
        Value::record(vec![Value::some(Value::str("B")), Value::list(vec![])]),
    ]);
    let key = Value::list(vec![Value::str("items"), Value::str(schema)]);
    let pairs = [Value::str("enabled"), Value::Bool(true), key, values];
    let expected = exact_core_eval::native_props::serialize(&pairs).unwrap();
    let script = format!(
        r#"const s0 = [[null,[2.5,null,Infinity]],["B",[]]]; console.log(JSON.stringify({js}))"#
    );
    let result = crate::tests::run_js(&script);
    assert_eq!(String::from_utf8(result).unwrap().trim(), expected);
}

#[test]
fn live_native_props_lower_dynamic_keys_and_omit_null_values() {
    use exact_plan::{asm::Asm, builder::PlanBuilder, TypeKind, Value};

    let mut b = PlanBuilder::new(0, 1);
    let text = b.primitive(TypeKind::String);
    let opt_text = b.option(text);
    let key = b.resource("propKey", "name", &[], text, None);
    let init_val = b.constant(&Value::some(Value::str("grid")));
    let val_slot = b.slot("propVal", opt_text, init_val);
    let mut body = Asm::new();
    body.load_resource(key).load_slot(val_slot).native_props(1);
    let code = b.code(body);
    b.derive("props", text, code);
    let plan = b.finish().unwrap();
    let web_plan = crate::plan::Plan::new(&plan);
    let js = super::collect_native_props(&web_plan, code, &Default::default()).unwrap();
    let defs = web_plan
        .facts
        .expr_helpers
        .get()
        .definitions(&web_plan, false, false)
        .unwrap();

    let script = format!(
        r#"{defs}
let reads=0,key='mode';
const resources=[{{get value(){{reads++;return key;}}}}];
const props=s0=>{js};
const first=props('grid');
key='__proto__';
console.log(JSON.stringify([first,props('list'),props(null),reads]));
key=5;
let error;
try{{props('grid')}}catch(e){{error=e.message}}
if(error!=='native view prop name needs text')throw Error('expected a text key');"#
    );
    let result = crate::tests::run_js(&script);
    assert_eq!(
        String::from_utf8(result).unwrap().trim(),
        r#"[{"mode":"grid"},{"__proto__":"list"},{},3]"#
    );
}

#[test]
fn live_native_props_write_required_fields_directly() {
    use exact_plan::{asm::Asm, builder::PlanBuilder, Opcode, TypeKind};

    let mut b = PlanBuilder::new(0, 1);
    let text = b.primitive(TypeKind::String);
    let label = b.option(text);
    let row = b.record("Row", &[("title", text), ("label", label)]);
    let mut init = Asm::new();
    init.str(b.str("New")).simple(Opcode::None).record(row);
    let init = b.code(init);
    let item = b.slot("item", row, init);
    let mut read = Asm::new();
    read.load_slot(item);
    let read = b.code(read);
    let current = b.derive("current", row, read);
    let [required, optional] = [0, 1].map(|i| {
        let mut body = Asm::new();
        body.str(b.str("width"))
            .number(4.0)
            .str(b.str("name"))
            .load_derive(current)
            .field(i)
            .native_props(2);
        let code = b.code(body);
        b.derive(&format!("props{i}"), text, code);
        code
    });
    let list = b.list(row);
    let init = b.constant(&exact_plan::Value::list(vec![]));
    let rows = b.slot("rows", list, init);
    let mut subject = Asm::new();
    subject.load_slot(rows);
    let subject = b.code(subject);
    let mut key = Asm::new();
    key.load_item(0).field(0);
    let key = b.code(key);
    let (_, arms) = b.region(exact_plan::RegionKind::Each, None, None, 0, subject, key, 1);
    let fields = [0, 1].map(|field| {
        let mut read = Asm::new();
        read.str(b.str("name"))
            .load_item(0)
            .field(field)
            .native_props(1);
        b.code(read)
    });
    let plan = b.finish().unwrap();
    let plan = crate::plan::Plan::new(&plan);
    let [required, optional] = [required, optional]
        .map(|code| super::collect_native_props(&plan, code, &Default::default()).unwrap());
    assert!(!required.contains("..."), "{required}");
    let scope = crate::expr::Scope::at_arm(&plan, arms[0]);
    let [title, label] =
        fields.map(|code| super::collect_native_props(&plan, code, &scope).unwrap());
    assert!(!title.contains("..."), "{title}");
    let script = format!(
        r#"{}
const props=s0=>[{required},{optional}];
const row=v=>[{title},{label}];
if(JSON.stringify(row(["New",null]))!=='[{{"name":"New"}},{{}}]')throw Error("row props");
console.log(JSON.stringify([props(["New",null]),props(["","B"])]));
let message;
try{{props(["\0",null])}}catch(e){{message=e.message}}
if(!message?.startsWith("name needs text"))throw Error("unchecked field");"#,
        super::definitions(),
    );
    let result = crate::tests::run_js(&script);
    assert_eq!(
        String::from_utf8(result).unwrap().trim(),
        r#"[[{"width":"4","name":"New"},{"width":"4"}],[{"width":"4","name":""},{"width":"4","name":"B"}]]"#
    );
}
