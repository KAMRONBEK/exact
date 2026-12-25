use super::{build, engine};

pub(super) fn source() -> String {
    let mut source = super::row_fixture();
    for (_, of, e) in super::lowered(true) {
        source.push_str(&format!(
            "        text {e} testId=`{}-${{r.id}}`\n",
            of.name()
        ));
    }
    source
}

fn ids() -> Vec<String> {
    let mut ids = Vec::new();
    for row in super::rows().as_array().unwrap() {
        for (_, of, _) in super::lowered(true) {
            ids.push(format!("{}-{}", of.name(), row["id"].as_str().unwrap()));
        }
    }
    ids
}

pub(super) fn cases() -> serde_json::Value {
    let source = source();
    let ids = ids();
    serde_json::json!({"html": build(&source).unwrap(), "ids": ids, "engine": engine(&source, &ids)})
}

#[test]
fn math_rows_match_the_runner() {
    let source = source();
    let ids = ids();
    let html = build(&source).unwrap();
    assert!(super::unused(&html).is_empty());
    let shown = super::pages(&[html], &ids).remove(0);
    assert_eq!(shown, engine(&source, &ids));
}

pub(super) fn colors() -> serde_json::Value {
    use exact_engine_api::{Answered, Engine, Event, Question, Verdict};
    let (names, rgb): (Vec<_>, Vec<_>) = cssparser::color::all_named_colors()
        .map(|(name, (r, g, b))| (name, u32::from_be_bytes([0, r, g, b])))
        .unzip();
    let source = r#"fn linear(v: number) -> number =
  v <= 0.04045 ? v / 12.92 : pow((v + 0.055) / 1.055, 2.4)

component App:
  state keyword = ""
  action edit(value: string):
    keyword = value
  derive index = NAMES.indexOf(keyword)
  derive rgb = RGB.at(index) ?? 0
  derive r = linear(floor(rgb / 65536) / 255)
  derive g = linear(floor(rgb / 256) % 256 / 255)
  derive b = linear(rgb % 256 / 255)
  derive l = cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b)
  derive m = cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b)
  derive s = cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b)
  derive light = 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s
  derive a = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s
  derive blue = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s
  derive hue = atan2(blue, a) * 180 / 3.141592653589793
  view:
    column:
      input value=keyword input=edit aria-label="CSS colour" testId="field"
      text `oklch(${light} ${sqrt(a * a + blue * blue)} ${hue < 0 ? hue + 360 : hue})` testId="value"
"#.replace("NAMES", &format!("{names:?}")).replace("RGB", &format!("{rgb:?}"));
    let mut runner = super::open_engine(&source);
    let Ok(Answered::Node(Some(node))) = runner.sync(Question::Find {
        test_id: "field".into(),
    }) else {
        panic!("no field")
    };
    let mut expected = std::collections::BTreeMap::new();
    for name in names {
        assert_eq!(
            runner.post(Event::Text {
                node,
                text: name.into()
            }),
            Verdict::Queued
        );
        assert_eq!(runner.run(), Verdict::Accepted);
        let value = super::engine_texts(&mut runner, &["value".into()])
            .remove("value")
            .unwrap();
        expected.insert(name, value);
    }
    assert_eq!(expected["black"], "oklch(0 0 0)");
    assert_ne!(expected["red"], expected["blue"]);
    serde_json::json!({"html":build(&source).unwrap(), "expected": expected})
}
