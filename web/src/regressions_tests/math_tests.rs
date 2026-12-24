use crate::expr_tests::{build, engine};
use exact_motion::math;
use std::io::Write;

const APP: &str = r#"component App:
  state x = 2.5
  derive value = sin(x)
  action flip:
    x = -x
  view:
    column:
      text value.toString() testId="value"
      button "Flip" press=flip
"#;

#[test]
fn only_live_calls_select_their_helpers() {
    for (call, sin, cos) in [
        ("floor(x)", false, false),
        ("sqrt(x)", false, false),
        ("sin(x)", true, false),
        ("cos(x)", false, true),
        ("sin(x) + cos(x)", true, true),
    ] {
        let html = build(&APP.replace("sin(x)", call)).unwrap();
        assert_eq!(html.matches("function $sin(").count(), usize::from(sin));
        assert_eq!(html.matches("function $cos(").count(), usize::from(cos));
        assert_eq!(
            html.matches("const $trig=").count(),
            usize::from(sin || cos)
        );
        assert_eq!(
            html.matches("provided that this notice is preserved.")
                .count(),
            usize::from(sin || cos)
        );
        assert_eq!(html.contains("Math.sqrt("), call == "sqrt(x)");
    }
}

const LIVE: &str = r#"component App:
  state x = 2.5
  derive value = sin(x)
  action flip:
    x = x > 0 ? -1 : 2.5
  action badRoot:
    x = sqrt(-x)
  action badSine:
    x = sin(x / 0)
  action badCosine:
    x = cos(x / 0)
  view:
    column:
      text `${value} ${cos(x)} ${sqrt(x)}` testId="value"
      button "Flip" press=flip
      button "Root" press=badRoot
      button "Sine" press=badSine
      button "Cosine" press=badCosine
"#;

fn vectors(count: usize) -> Vec<u8> {
    let mut rows = Vec::new();
    let mut emit = |x: f64| {
        for n in [x, math::sin(x), math::cos(x), math::sqrt(x)] {
            rows.extend_from_slice(&n.to_le_bytes());
        }
    };
    let mut seed = 0x9E3779B97F4A7C15u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for i in 0..count {
        let (a, b) = (next(), next());
        let u = (a >> 11) as f64 / (1u64 << 53) as f64;
        emit(match i % 6 {
            0 => f64::from_bits(a),
            1 => (u - 0.5) * 20.,
            2 => (u - 0.5) * 1500.,
            3 => {
                (a % 2000) as f64 * std::f64::consts::FRAC_PI_4 * if b & 1 == 0 { 1. } else { -1. }
            }
            4 => u,
            _ => (u - 0.5) * 2f64.powi((b % 80) as i32),
        });
    }
    for x in [
        0.,
        -0.,
        1.,
        -1.,
        0.5,
        2.,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
        f64::MIN_POSITIVE,
        5e-324,
        f64::MAX,
        709.782712893384,
        709.79,
        -745.2,
        -745.13,
        -708.4,
        -720.,
        1e300,
        1e22,
        2.5,
    ] {
        emit(x);
    }
    // Probe both signs at the high-word branch boundaries and where reduction loses precision.
    use std::f64::consts::FRAC_PI_2;
    let cutoffs = [
        0x3e46_a09e,
        0x3e50_0000,
        0x3fe9_21fb,
        0x3fe9_21fc,
        0x4002_d97c,
        0x4002_d97d,
        0x400f_6a7a,
        0x400f_6a7b,
        0x4012_d97c,
        0x4015_fdbc,
        0x4015_fdbd,
        0x401c_463b,
        0x401c_463c,
        0x4139_21fb,
    ];
    let multiples = [1., 2., 3., 4., 1_048_576.].map(|n| n * FRAC_PI_2);
    // 6381956970095103 * 2^797 is within 5e-19 of an odd multiple of pi/2.
    let near_odd_quarter_turn = 5.319372648326541e255;
    for x in cutoffs
        .map(|hi: u64| f64::from_bits(hi << 32))
        .into_iter()
        .chain(multiples)
        .chain([1e20, near_odd_quarter_turn])
    {
        for bits in x.to_bits() - 5..x.to_bits() + 5 {
            let v = f64::from_bits(bits);
            emit(v);
            emit(-v);
        }
    }
    rows
}

pub(crate) fn browser_cases(path: &std::path::Path) -> serde_json::Value {
    std::fs::write(path.with_extension("bin"), vectors(600_000)).unwrap();
    let text = |source: &str| engine(source, &["value".into()])["value"].clone();
    let flipped = text(&LIVE.replace("state x = 2.5", "state x = -1"));
    serde_json::json!({"html": build(LIVE).unwrap(), "initial": text(LIVE), "flipped": flipped})
}

#[test]
fn published_math_matches_the_runner() {
    use crate::expr::{Helper::*, Helpers};
    let html = build(LIVE).unwrap();
    let expected = &engine(LIVE, &["value".into()])["value"];
    assert!(html.contains(&format!(">{expected}<")));
    let helpers = Helpers::default()
        .with(Sin)
        .with(Cos)
        .definitions(false, false)
        .unwrap();
    assert!(html.contains(&helpers));
    let mut child = std::process::Command::new("bun")
        .args(["tests/support/math.mjs", &helpers])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&vectors(3000))
        .unwrap();
    assert!(child.wait().unwrap().success());
}
