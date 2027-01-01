//! The deciding readings: each Rows operation, `engine/cost`'s own Rows turns and Notes'
//! turns at 10, 1,000 and 10,000 rows, in retired instructions with `engine/cost`'s
//! allocator, warm-ups and the cheapest complete turn, by phase. The subject is the core as
//! its product links it. Each of its readings has an absolute bound, and its growth with the
//! number of rows has a law. The core with every link answering at run time runs beside it,
//! so that every kept frame of the two can be compared. The host's application is read in
//! its own bracket and left out of every total.
//!
//! The counter these readings take exists only on macOS, so the file compiles only there.
#![cfg(target_os = "macos")]
#[path = "../../cost/src/resident.rs"]
mod resident;

use exact_core_cost::drive::{
    agree, by_kind, cheapest, consecutive, rows_op_with, sample_total, total, Consecutive, Op,
    Options,
};
use exact_core_cost::judge::EDIT;
use exact_core_cost::*;
use exact_engine_cost::Sample;
use serde_json::{json, Value};

const WARMUPS: usize = 2;
const READINGS: usize = 5;
const SIZES: [usize; 3] = [10, 1_000, 10_000];

fn none<E>(_: &E) {}

/// The bounds hold for the recipe that ships. It alone compiles this crate at level "z".
fn release() {
    assert!(
        !cfg!(debug_assertions),
        "cost requires cargo test --release"
    );
    assert_eq!(
        env!("EXACT_COST_OPT_LEVEL"),
        "z",
        "run cargo test --release --config toolchain/device/release.toml"
    );
}

/// One subject's readings: the phases of its cheapest complete turn, their sum by kind and
/// the total of the engine's work, which leaves the host's application out.
fn cell(v: &[Sample]) -> Value {
    let p = cheapest(v);
    let mut totals: Vec<u64> = v.iter().map(sample_total).collect();
    totals.sort_unstable();
    json!({"total": total(&p), "median": totals[totals.len() / 2], "kinds": by_kind(&p),
        "phases": p, "revision_bytes": v[0].bytes, "changed_nodes": v[0].changed,
        "revisions": v[0].revisions})
}

/// Runs `reading` for each subject in turn, warm-ups first, compares the frames of each
/// pair on every reading, and drops the frames after.
fn subjects(
    names: &[&str],
    mut reading: impl FnMut(&str) -> Sample,
    compared: &[(&str, &str)],
) -> (Vec<Vec<Sample>>, Vec<String>) {
    let mut kept = vec![vec![]; names.len()];
    let mut classes = vec![String::new(); compared.len()];
    for i in 0..WARMUPS + READINGS {
        let mut this: Vec<Sample> = names.iter().map(|n| reading(n)).collect();
        for (k, (reference, core)) in compared.iter().enumerate() {
            let at = |name: &str| names.iter().position(|n| *n == name).unwrap();
            let class = agree(&this[at(reference)], &this[at(core)])
                .unwrap_or_else(|why| panic!("{core} against {reference}: {why}"));
            if i == 0 {
                classes[k] = format!("{core}: {class:?}");
            }
        }
        for (s, out) in this.iter_mut().zip(&mut kept) {
            s.frames.clear();
            if i >= WARMUPS {
                out.push(s.clone());
            }
        }
    }
    (kept, classes)
}

fn report(tag: &str, head: Value, names: &[&str], v: &[Vec<Sample>], classes: Vec<String>) {
    let mut line = head;
    let cells: Vec<Value> = v.iter().map(|s| cell(s)).collect();
    for (name, c) in names.iter().zip(&cells) {
        line[name] = c.clone();
    }
    line["classes"] = json!(classes);
    println!("{tag} {line}");
}

const ROWS: [&str; 2] = ["core-dynamic", "core"];
const COMPARED: [(&str, &str); 1] = [("core-dynamic", "core")];

#[test]
#[ignore = "release arm64 macOS instruction readings; run alone"]
fn rows_within_their_bounds() {
    release();
    let rows = exact_engine_cost::rows_plan();
    assert_eq!(
        rows,
        product::rows::BYTES,
        "the product's plan is the measured one"
    );
    let scroll = product::scroll::BYTES;
    let (rows_plan, scroll_plan) = (decode(&rows), decode(scroll));
    let (mut failures, mut presses) = (vec![], vec![]);
    for n in SIZES {
        let mut ops = Op::matrix(n);
        ops.push(Op::Scroll);
        for op in ops {
            let plan = match op {
                Op::Scroll => &scroll_plan,
                _ => &rows_plan,
            };
            let (v, classes) = subjects(
                &ROWS,
                |name| match name {
                    "core" if matches!(op, Op::Scroll) => {
                        let e = product::scroll::core(plan);
                        rows_op_with(e, n, op, none, &Options::default())
                    }
                    "core" => {
                        let e = product::rows::core(plan);
                        rows_op_with(e, n, op, none, &Options::default())
                    }
                    _ => rows_op_with(core(plan).unwrap(), n, op, none, &Options::default()),
                },
                &COMPARED,
            );
            let name = op.name(n);
            let head = json!({"n": n, "op": name, "body_bytes": v[0][0].body_bytes});
            let read = cell(&v[1])["total"].as_f64().unwrap();
            failures.extend(over(&ROWS_MOST, &name, n, read));
            failures.extend(unequal(&name, n, &classes));
            if name.starts_with("press") {
                presses.push((name.clone(), n, read));
            }
            report("DECIDING", head, &ROWS, &v, classes);
        }
    }
    for (name, n, at) in &presses {
        let small = presses
            .iter()
            .find(|p| p.0 == *name && p.1 == SIZES[0])
            .unwrap()
            .2;
        if *n != SIZES[0] && at / small > EDIT {
            failures.push(format!(
                "{name}: grows {:.2} times from 10 rows",
                at / small
            ));
        }
    }
    for f in &failures {
        println!("DECIDED {f}");
    }
    assert!(failures.is_empty(), "{} bounds fail", failures.len());
}

/// The most instructions each reading may take at each of [`SIZES`]: the reading when its
/// bound was last set and 5 % more. A turn that costs more on purpose raises its bound in
/// the change that makes it so.
type Most = (&'static str, [u64; 3]);
const ROWS_MOST: [Most; 17] = [
    ("boot", [1_250_000, 99_700_000, 1_100_000_000]),
    ("press-head", [106_000, 125_000, 146_000]),
    ("press-middle", [106_000, 126_000, 148_000]),
    ("press-tail", [107_000, 126_000, 145_000]),
    ("reply-equal", [72_100, 2_760_000, 28_100_000]),
    ("reply-one-head", [151_000, 2_990_000, 29_600_000]),
    ("reply-one-middle", [151_000, 3_000_000, 29_700_000]),
    ("reply-one-tail", [152_000, 3_020_000, 29_900_000]),
    ("reply-all", [479_000, 48_100_000, 530_000_000]),
    ("insert-head", [438_000, 20_200_000, 209_000_000]),
    ("insert-middle", [370_000, 12_100_000, 124_000_000]),
    ("insert-tail", [288_000, 3_550_000, 33_700_000]),
    ("remove-head", [358_000, 20_300_000, 209_000_000]),
    ("remove-middle", [290_000, 12_300_000, 124_000_000]),
    ("remove-tail", [218_000, 3_440_000, 32_900_000]),
    ("move-head-to-tail", [338_000, 21_800_000, 226_000_000]),
    // An M5 Max reads about 2,000 more than an M4 here, half in each of the two brackets.
    ("scroll-one-row", [18_900, 18_900, 18_900]),
];
const NOTES_MOST: [Most; 7] = [
    ("open", [1_920_000, 126_000_000, 1_330_000_000]),
    ("list-reply", [213_000, 3_720_000, 36_200_000]),
    ("equal-reply", [115_000, 3_660_000, 34_700_000]),
    ("press-to-detail", [817_000, 857_000, 909_000]),
    ("type", [155_000, 165_000, 178_000]),
    ("back", [328_000, 349_000, 388_000]),
    ("save-and-refresh", [348_000, 3_850_000, 36_300_000]),
];
const NOTES_CONSECUTIVE_MOST: [Most; 7] = [
    ("open", [1_940_000, 127_000_000, 1_330_000_000]),
    ("list-reply", [234_000, 3_740_000, 36_200_000]),
    ("equal-reply", [136_000, 3_680_000, 34_700_000]),
    ("press-to-detail", [820_000, 854_000, 908_000]),
    ("type", [169_000, 182_000, 205_000]),
    ("back", [348_000, 374_000, 395_000]),
    ("save-and-refresh", [363_000, 3_880_000, 36_300_000]),
];
const CONSECUTIVE_MOST: [Most; 5] = [
    ("press-head", [106_000, 123_000, 137_000]),
    ("press-middle", [107_000, 124_000, 140_000]),
    ("press-tail", [107_000, 124_000, 138_000]),
    ("notes-type", [154_000, 164_000, 186_000]),
    ("reply-one-head", [184_000, 3_020_000, 29_600_000]),
];

/// The failure of a reading over its bound. A reading without a bound fails too.
fn over(table: &[Most], name: &str, n: usize, read: f64) -> Option<String> {
    let at = SIZES.iter().position(|&size| size == n).unwrap();
    let most = table
        .iter()
        .find(|(op, _)| *op == name)
        .map_or(0, |x| x.1[at]);
    (read > most as f64).then(|| format!("{name} at {n}: {read:.0} instructions, over {most}"))
}

/// A failure for each compared pair whose frames are not all equal.
fn unequal(name: &str, n: usize, classes: &[String]) -> Vec<String> {
    let differs = classes.iter().filter(|c| !c.ends_with(": Equal"));
    differs.map(|c| format!("{name} at {n}: {c}")).collect()
}

/// `engine/cost`'s own Rows turns, run unchanged on each subject: the first-row press, an
/// equal reply, one changed row and every row changed.
#[test]
#[ignore = "release arm64 macOS instruction readings; run alone"]
fn cost_rows_turns() {
    release();
    let plan = exact_engine_cost::rows_plan();
    let decoded = decode(&plan);
    let names = ["core-dynamic", "core"];
    for n in SIZES {
        for turn in 1..=4 {
            let (v, classes) = subjects(
                &names,
                |name| match name {
                    "core" => exact_engine_cost::rows_run(product::rows::core(&decoded), n, turn),
                    _ => exact_engine_cost::rows_run(core(&decoded).unwrap(), n, turn),
                },
                &COMPARED,
            );
            report(
                "E18ROWS",
                json!({"n": n, "turn": turn}),
                &names,
                &v,
                classes,
            );
        }
    }
}

/// Notes' JSON decoding allowance, instructions a byte (LLP 1190 C9).
const NOTES_DECODE: f64 = 122.;
/// A flat operation, and a reply's action residual, grow at most 1.25 times from 10 to
/// 10,000 rows; cold construction and bulk work at most 12 times per tenfold.
const FLAT: f64 = 1.25;

#[derive(Clone, Copy, Debug)]
enum Law {
    Flat,
    Residual,
    Bulk,
}

/// One subject at one size: the engine's work, its action (every input bracket) and the
/// bytes of the bodies the operation decodes.
#[derive(Clone, Copy, Default, Debug)]
struct Read {
    total: f64,
    action: f64,
    bytes: usize,
}

type Reads = std::collections::BTreeMap<usize, Read>;

impl Read {
    fn of(v: &[Sample]) -> Self {
        let p = cheapest(v);
        Read {
            total: total(&p) as f64,
            action: by_kind(&p)["input"].as_u64().unwrap_or(0) as f64,
            bytes: v[0].body_bytes,
        }
    }
    fn mean(v: &[&Sample]) -> Self {
        let n = v.len() as f64;
        let mut r = Read::default();
        for s in v {
            let p: Vec<_> = s
                .phases
                .iter()
                .map(|(n, c)| (n.clone(), exact_core_cost::drive::instructions(c)))
                .collect();
            r.total += sample_total(s) as f64 / n;
            r.action += by_kind(&p)["input"].as_u64().unwrap_or(0) as f64 / n;
            r.bytes += s.body_bytes;
        }
        r.bytes /= v.len();
        r
    }
    /// The comparator `max(1, action − allowance × bytes)`.
    fn residual(self) -> f64 {
        (self.action - NOTES_DECODE * self.bytes as f64).max(1.)
    }
}

/// The growth a law reads from one size to a larger one; a clamped residual's base is
/// at least four instructions.
fn growth(law: Law, small: Read, large: Read) -> f64 {
    match law {
        Law::Residual => large.residual() / small.residual().max(4.),
        Law::Flat | Law::Bulk => large.total / small.total,
    }
}

/// Each growth a law judges and its bound: selective work from the first size to every
/// larger one, against the flat bound; bulk work over every measured interval, against
/// twelve times per tenfold of that interval.
fn growths(law: Law, at: impl Fn(usize) -> Read) -> Vec<(usize, usize, f64, f64)> {
    let pairs: Vec<(usize, usize)> = match law {
        Law::Flat | Law::Residual => SIZES[1..].iter().map(|&n| (SIZES[0], n)).collect(),
        Law::Bulk => SIZES.windows(2).map(|w| (w[0], w[1])).collect(),
    };
    pairs
        .into_iter()
        .map(|(a, b)| {
            let bound = match law {
                Law::Flat | Law::Residual => FLAT,
                Law::Bulk => 12f64.powf((b as f64 / a as f64).log10()),
            };
            (a, b, growth(law, at(a), at(b)), bound)
        })
        .collect()
}

/// Judges one operation's readings by its bounds and its law and prints them under `tag`.
fn judge(tag: &str, name: &str, law: Law, most: &[Most], reads: &Reads) -> Vec<String> {
    let judged = growths(law, |n| reads[&n]);
    println!(
        "{tag} {}",
        json!({"op": name, "law": format!("{law:?}"), "judged": judged,
            "reads": format!("{reads:?}")})
    );
    let mut out: Vec<String> = SIZES
        .iter()
        .filter_map(|&n| over(most, name, n, reads[&n].total))
        .collect();
    for (from, to, growth, bound) in judged {
        if exact_engine_cost::law(growth, bound, None).is_err() {
            out.push(format!(
                "{name}: grows {growth:.2} times from {from} to {to}, over {bound}"
            ));
        }
    }
    for f in &mut out {
        f.insert_str(0, &format!("{tag} "));
    }
    out
}

/// The law of each Notes operation, by `engine/cost`'s turn number and as the consecutive
/// driver names it.
const NOTES_LAWS: [(usize, &str, Law); 7] = [
    (1, "open", Law::Bulk),
    (2, "list-reply", Law::Residual),
    (3, "equal-reply", Law::Residual),
    // The root is laid out again and asks its columns, whose cached answers settle the
    // question without a visit to the list's rows (LLP 1190 C4): the turn is flat.
    (4, "press-to-detail", Law::Flat),
    (5, "type", Law::Flat),
    (6, "back", Law::Flat),
    (7, "save-and-refresh", Law::Residual),
];

/// `engine/cost`'s seven Notes turns on the real plan. The core as its product links it is
/// held to each turn's bounds and to the law LLP 1190 states for it, and every frame is
/// compared with the core with every link.
#[test]
#[ignore = "release arm64 macOS instruction readings; run alone"]
fn notes_within_their_bounds() {
    release();
    let plan = notes_plan();
    assert_eq!(
        plan,
        product::notes::BYTES,
        "the product's plan is the measured one"
    );
    let decoded = decode(&plan);
    let names = ["core-dynamic", "core"];
    let mut reads = std::collections::BTreeMap::<usize, Reads>::new();
    let mut failures = vec![];
    // Also compare and report frames at 100 rows, between the smallest two bounds.
    for n in exact_core_cost::judge::SIZES {
        for (turn, name, _) in &NOTES_LAWS {
            let (mut v, classes) = subjects(
                &names,
                |name| match name {
                    "core" => exact_engine_cost::run(product::notes::core(&decoded), n, *turn),
                    _ => exact_engine_cost::run(core(&decoded).unwrap(), n, *turn),
                },
                &COMPARED[..],
            );
            // The bodies each turn decodes: the list, or the mutation's and the list's.
            let list = |changed| exact_core_cost::notes::list(n, changed).len();
            let bytes = match turn {
                1 | 3 => list(false),
                2 => list(true),
                4 => br#"{"id":1,"title":"Note 1"}"#.len(),
                7 => br#"{"id":1,"title":"Note 1x"}"#.len() + list(true),
                _ => 0,
            };
            for subject in &mut v {
                for s in subject.iter_mut() {
                    s.body_bytes = bytes;
                }
            }
            failures.extend(unequal(name, n, &classes));
            reads.entry(*turn).or_default().insert(n, Read::of(&v[1]));
            report("WHOLE", json!({"n": n, "turn": turn}), &names, &v, classes);
        }
    }
    for (turn, name, law) in NOTES_LAWS {
        failures.extend(judge("WHOLE-BAR", name, law, &NOTES_MOST, &reads[&turn]));
    }
    for f in &failures {
        println!("DECIDED {f}");
    }
    assert!(failures.is_empty(), "{} bounds fail", failures.len());
}

/// Each turn as the run that took it cheapest read it. The runs take the same turns on fresh
/// engines, so what a turn does in every run stays in its reading, such as work that earlier
/// turns deferred, and what the machine adds to one run does not.
fn cheapest_turns<T>(runs: &[Vec<T>], total: impl Fn(&&T) -> u64) -> Vec<&T> {
    let turn = |k: usize| runs.iter().map(|run| &run[k]).min_by_key(&total);
    (0..runs[0].len()).map(|k| turn(k).unwrap()).collect()
}

/// Each Notes operation taken 200 times in a row on one engine at 10, 1,000 and 10,000
/// notes (a cold open 20 times, each on a fresh engine), each followed by a shown read, on
/// the core as its product links it and with every link, in three runs whose
/// [`cheapest_turns`] count. The first, second and last turns of the last run keep their
/// frames, taken outside every bracket, and are compared between the two. Each operation's
/// means are held to its bounds and its law.
#[test]
#[ignore = "release arm64 macOS instruction readings; run alone"]
fn notes_consecutive_turns_within_their_bounds() {
    use exact_core_cost::drive::{notes_consecutive, NotesTurn};
    release();
    const TIMES: usize = 200;
    let decoded = decode(product::notes::BYTES);
    let mut reads = std::collections::BTreeMap::<&str, Reads>::new();
    let mut failures = vec![];
    for n in SIZES {
        for turn in NotesTurn::ALL {
            let times = if turn == NotesTurn::Open { 20 } else { TIMES };
            let keep = |k: usize| k < 2 || k == times - 1;
            let run = |linked: bool, keep: &dyn Fn(usize) -> bool| -> Vec<Sample> {
                if linked {
                    notes_consecutive(|| product::notes::core(&decoded), n, turn, times, keep)
                } else {
                    notes_consecutive(|| core(&decoded).unwrap(), n, turn, times, keep)
                }
            };
            let mut line = json!({"n": n, "op": turn.name(), "turns": times});
            let mut both: Vec<Vec<Sample>> = vec![];
            for (name, linked) in [("core-dynamic", false), ("core", true)] {
                let mut runs: Vec<_> = (0..WARMUPS).map(|_| run(linked, &|_| false)).collect();
                runs.push(run(linked, &keep));
                let v = cheapest_turns(&runs, |s| sample_total(s));
                let totals: Vec<u64> = v.iter().map(|s| sample_total(s)).collect();
                let worst = *totals.iter().max().unwrap();
                let read = Read::mean(&v);
                line[name] = json!({"mean": read.total, "worst": worst,
                    "worst_at": totals.iter().position(|&w| w == worst), "least": totals.iter().min()});
                if linked {
                    reads.entry(turn.name()).or_default().insert(n, read);
                }
                both.push(runs.pop().unwrap());
            }
            for k in (0..times).filter(|&k| keep(k)) {
                match agree(&both[0][k], &both[1][k]) {
                    Ok(class) if format!("{class:?}") == "Equal" => {}
                    other => failures.push(format!("{} at {n}, turn {k}: {other:?}", turn.name())),
                }
            }
            println!("WHOLE-CONSECUTIVE {line}");
        }
    }
    for (_, name, law) in NOTES_LAWS {
        let most = &NOTES_CONSECUTIVE_MOST;
        failures.extend(judge(
            "WHOLE-CONSECUTIVE-BAR",
            name,
            law,
            most,
            &reads[name],
        ));
    }
    for f in &failures {
        println!("DECIDED {f}");
    }
    assert!(failures.is_empty(), "{} bounds fail", failures.len());
}

/// Consecutive turns on one engine: 200 shown presses of one row, 200 shown characters
/// typed into Notes and 200 one-row replies, each with the shown press that follows
/// it, at 10, 1,000 and 10,000 rows on the core as its product links it. A shown input's
/// acceptance reads the shown snapshot, so each turn pays for what the publications before
/// it deferred. Three runs are read by their [`cheapest_turns`]. The mean and the worst turn
/// are reported beside each other, and the mean is held to its bound.
#[test]
#[ignore = "release arm64 macOS instruction readings; run alone"]
fn consecutive_turns_within_their_bounds() {
    release();
    const TIMES: usize = 200;
    let rows = decode(product::rows::BYTES);
    let notes = decode(product::notes::BYTES);
    let mut failures = vec![];
    for n in SIZES {
        for kind in [
            Consecutive::Press(0),
            Consecutive::Press(n / 2),
            Consecutive::Press(n - 1),
            Consecutive::Type,
            Consecutive::Reply(0),
        ] {
            let run = || match kind {
                Consecutive::Type => consecutive(product::notes::core(&notes), n, kind, TIMES),
                _ => consecutive(product::rows::core(&rows), n, kind, TIMES),
            };
            let runs: Vec<_> = (0..=WARMUPS).map(|_| run()).collect();
            let v = cheapest_turns(&runs, |&&total| total);
            let v: Vec<u64> = v.into_iter().copied().collect();
            let mean = v.iter().sum::<u64>() as f64 / v.len() as f64;
            let worst = *v.iter().max().unwrap();
            let at = v.iter().position(|&w| w == worst).unwrap();
            println!(
                "CONSECUTIVE {}",
                json!({"n": n, "op": kind.name(n), "turns": TIMES, "mean": mean, "worst": worst,
                    "worst_at": at, "first": v[0], "least": v.iter().min()})
            );
            failures.extend(over(&CONSECUTIVE_MOST, &kind.name(n), n, mean));
        }
    }
    for f in &failures {
        println!("DECIDED {f}");
    }
    assert!(failures.is_empty(), "{} bounds fail", failures.len());
}

/// Repeats one core operation at 10,000 rows on one booted product engine for a sampling
/// profiler to attach by PID: `EXACT_CORE_COST_PROFILE` names it (`press`, `reply-one`,
/// `insert-tail`, `move`, or `notes-type` on Notes). Run it by its exact name only.
#[test]
#[ignore = "holds one core operation for a profiler; needs EXACT_CORE_COST_PROFILE"]
fn hold_for_profile() {
    let n = 10_000;
    let named = std::env::var("EXACT_CORE_COST_PROFILE");
    if named.as_deref() == Ok("notes-type") {
        let plan = decode(product::notes::BYTES);
        let times = drive::type_repeatedly(product::notes::core(&plan), n, usize::MAX, 20);
        println!("HELD notes-type {times} times");
        return;
    }
    let op = match named.as_deref() {
        Ok("press") => Op::Press(0),
        Ok("reply-one") => Op::One(0),
        Ok("insert-tail") => Op::Insert(n),
        Ok("move") => Op::Move,
        v => panic!("name the operation to hold, not {v:?}"),
    };
    let plan = decode(product::rows::BYTES);
    let times = drive::repeat(product::rows::core(&plan), n, op, usize::MAX, 20);
    println!("HELD {} {times} times", op.name(n));
}

/// Seed: bulk readings of 1, 20 and 260 at 10, 1,000 and 10,000 notes cost 13 times over
/// the last tenfold and are refused though the whole span is within twelve cubed; a
/// selective spike at the middle size is refused though the last size is within the
/// flat bound. Readings within both pass.
#[test]
fn every_interval_and_every_larger_size_is_judged() {
    let at = |totals: [f64; 3]| {
        move |n: usize| Read {
            total: totals[SIZES.iter().position(|&s| s == n).unwrap()],
            action: totals[SIZES.iter().position(|&s| s == n).unwrap()],
            bytes: 0,
        }
    };
    let holds = |law: Law, totals: [f64; 3]| {
        growths(law, at(totals))
            .iter()
            .all(|&(_, _, g, b)| exact_engine_cost::law(g, b, None).is_ok())
    };
    assert!(!holds(Law::Bulk, [1., 20., 260.]));
    assert!(holds(Law::Bulk, [1., 20., 240.]));
    assert!(!holds(Law::Flat, [100., 200., 110.]));
    assert!(!holds(Law::Residual, [100., 200., 110.]));
    assert!(holds(Law::Flat, [100., 110., 120.]));
}

/// Seed: a reading one instruction over its bound, a reading without a bound and a frame
/// that differs are each refused.
#[test]
fn a_reading_over_its_bound_is_refused() {
    for table in [
        &ROWS_MOST[..],
        &NOTES_MOST,
        &NOTES_CONSECUTIVE_MOST,
        &CONSECUTIVE_MOST,
    ] {
        for (name, most) in table {
            for (n, most) in SIZES.into_iter().zip(most) {
                assert_eq!(over(table, name, n, *most as f64), None);
                assert!(over(table, name, n, *most as f64 + 1.).is_some());
            }
        }
        assert!(over(table, "unnamed", 10, 1.).is_some());
    }
    assert!(unequal("open", 10, &["core: Equal".into()]).is_empty());
    assert_eq!(unequal("open", 10, &["core: Unit".into()]).len(), 1);
}

/// Seed: a flat operation passes on flat readings within its bounds, and is refused where it
/// grows 1.3 times from 10 notes, and where it also reads over its bound at one size.
#[test]
fn readings_that_miss_a_law_or_a_bound_are_refused() {
    let most = [("back", [120, 120, 200])];
    let failures = |totals: [f64; 3]| {
        let read = |total| Read {
            total,
            action: total,
            bytes: 0,
        };
        let reads = SIZES.into_iter().zip(totals.map(read)).collect();
        judge("SEED", "back", Law::Flat, &most, &reads).len()
    };
    assert_eq!(failures([110., 112., 115.]), 0);
    assert_eq!(failures([110., 112., 143.]), 1);
    assert_eq!(failures([110., 112., 210.]), 2);
}

/// Seed: a turn that costs more in every run keeps its cost, and one that another process
/// made dearer in a single run does not.
#[test]
fn a_deferred_cost_counts_and_the_machines_does_not() {
    let runs = [vec![10, 90, 11], vec![70, 91, 10], vec![11, 95, 10]];
    let least: Vec<u64> = cheapest_turns(&runs, |&&n| n)
        .into_iter()
        .copied()
        .collect();
    assert_eq!(least, [10, 90, 10]);
}
