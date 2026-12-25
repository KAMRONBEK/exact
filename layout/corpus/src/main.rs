mod browser;
mod captures;
#[cfg(test)]
mod computed;
#[cfg(test)]
mod controls;
mod document;
mod engine;
#[cfg(test)]
#[path = "../../api/tests/support/fast_path.rs"]
mod fast_path;
mod generate;
mod geometry;
mod ledger;
mod lines;
#[cfg(test)]
mod observe;
mod property;
mod ranges;
mod reduce;
mod representatives;
mod scroll_hosts;
mod shape;

fn run(args: &[String]) -> Result<(), String> {
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let engine = || {
        if cfg!(panic = "unwind") {
            Ok(())
        } else {
            Err("Use the default Cargo profile to classify solver traps".to_owned())
        }
    };
    let seed_number = |seed: &str| {
        seed.parse::<u64>()
            .map_err(|_| "Expected a development seed number".to_owned())
    };
    let each = |action: fn(ranges::Corpus) -> Result<(), String>| {
        for &corpus in ranges::CORPORA {
            action(corpus)?;
        }
        Ok(())
    };
    match args.as_slice() {
        ["capture"] => each(captures::record),
        ["capture", family] => captures::record(ranges::selected(family)?),
        ["recapture"] => captures::rotation()
            .and_then(captures::validate_sample)
            .map(|n| println!("Recaptured {n} documents")),
        ["check"] => engine().and_then(|()| ledger::verify()),
        ["refresh-ledger"] => engine().and_then(|()| ledger::refresh(ranges::CORPORA)),
        ["refresh-ledger", family] => engine().and_then(|()| ledger::refresh(&[ranges::selected(family)?])),
        ["case", seed] => engine().and_then(|()| reduce::inspect(seed_number(seed)?)),
        ["reduce", seed] => engine().and_then(|()| reduce::one(seed_number(seed)?)),
        ["cluster"] => engine().and_then(|()| each(reduce::all)),
        ["cluster", family] => engine().and_then(|()| reduce::all(ranges::selected(family)?)),
        _ => Err("usage: exact-layout-corpus capture [FAMILY] | recapture | check | refresh-ledger [FAMILY] | case SEED | reduce SEED | cluster [FAMILY]".into()),
    }
}

fn main() {
    if let Err(error) = run(&std::env::args().skip(1).collect::<Vec<_>>()) {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
