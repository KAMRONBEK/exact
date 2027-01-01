use super::*;
use exact_plan::builder::PlanBuilder;

/// Checking one declared refresh reads one count, independent of the number
/// of retained writers. The seed searches all counts before the same check.
#[test]
fn failed_reply_reads_only_its_refresh_targets() {
    for n in [8, 64] {
        let mut builder = PlanBuilder::default();
        let ids: Vec<_> = (0..n)
            .map(|i| builder.resource(&format!("r{i}"), "read", &[], TypesId(0), None))
            .collect();
        let mutation = builder.mutation("save", SlotsId(0), TypesId(0));
        builder.mutation_refreshes(mutation, &ids[..1]);
        let data: Data = Data {
            refresh_writers: vec![1; n],
            ..Data::default()
        };
        for seed in [false, true] {
            data.refresh_reads.set(0);
            let mut changes = MutationChanges::default();
            let start = std::time::Instant::now();
            if seed {
                for id in &ids[1..] {
                    assert_eq!(data.refresh_count(id.0 as usize), 1);
                }
            }
            changes
                .adjust_refreshes(&data, builder.plan(), 0, -1, Some(false))
                .unwrap();
            let elapsed = start.elapsed();
            let reads = data.refresh_reads.get();
            let bound = |reads| (reads == 1).then_some(()).ok_or(reads);
            assert_eq!(changes.refresh, [0]);
            assert_eq!(bound(reads), if seed { Err(n) } else { Ok(()) });
            println!("{n} retained writers, seed={seed}: {reads} refresh reads in {elapsed:?}");
        }
    }
}

/// Five repeated refreshes and five sends all install into the same two outboxes.
#[test]
fn prepare_reserves_the_entire_release_and_cancellation_batch() {
    check_release_and_retirement::<true>();
    check_release_and_retirement::<false>();
    assert_eq!(Failure::option(Some(&Failure::retired())), Value::NONE);
}

/// An iterator can run again after it ended and after a reset replaced it, also in a link without
/// calls.
#[test]
fn an_iterator_opens_again_for_the_next_ask() {
    let mut builder = PlanBuilder::default();
    builder.resource("feed", "read", &[], TypesId(0), None);
    let plan = builder.plan();
    let mut data: Data<false, false> = Data {
        resources: vec![feed_row()],
        next: 1,
        ..Data::default()
    };
    let mut core = exact_core::CoreSession::new(7);
    for ended in [true, false, true] {
        let questions = [(
            0,
            Question::Ask {
                args: Items::default(),
                work: host_call("feed", "read", vec![]),
                #[cfg(exact_shared_answers)]
                taken: None,
            },
        )]
        .into();
        let book: &mut dyn Book = &mut data;
        let prepared = core
            .turn(|t| book.prepare(plan, t, questions, None, &|_| unreachable!()))
            .unwrap();
        book.install(prepared, 0.);
        let cap = data.issued.last().unwrap().capability;
        let book: &mut dyn Book = &mut data;
        assert!(book.open_stream_read(cap, false));
        book.confirm_sample(0, cap, 1);
        if ended {
            book.spent(cap, None, Ok(()));
        }
    }
}

fn feed_row() -> Resource {
    Resource {
        name: "feed".into(),
        source: "read".into(),
        ty: TypesId(0),
        context: 0,
        placeholder: Value::NONE,
        baked: None,
        args: Box::default(),
        gate: None,
        mount: None,
        held: Default::default(),
        family: None,
        binding: 0,
        sample: SampleKind::None.into(),
        fetch: None,
    }
}

fn check_release_and_retirement<const CALLS: bool>() {
    let mut builder = PlanBuilder::default();
    let feed = builder.resource("feed", "read", &[], TypesId(0), None);
    let m = builder.mutation("save", SlotsId(0), TypesId(0));
    builder.mutation_refreshes(m, &[feed]);
    let plan = builder.plan();
    let call = || host_call("save", "read", vec![]);
    let mut data: Data<true, CALLS> = Data {
        resources: vec![feed_row()],
        mutations: vec![Mutation::default()],
        refresh_writers: vec![0],
        next: 1,
        ..Data::default()
    };
    let mut changes = MutationChanges::<0> {
        refresh: vec![0; 5],
        refresh_writers: [(0, 1)].into(),
        ..MutationChanges::default()
    };
    changes.rows.insert(0, Mutation::default());
    changes.opening.insert(0, 5);
    for seq in 1..=5 {
        changes.opens.push((
            0,
            Pending {
                source: exact_plan::StrId(0),
                fetch: None,
                work: Ok(call()),
                id: SendId::new(seq),
            },
        ));
    }
    let mut core = exact_core::CoreSession::new(7);
    let questions = [(
        0,
        Question::Ask {
            args: Items::default(),
            work: call(),
            #[cfg(exact_shared_answers)]
            taken: None,
        },
    )]
    .into();
    let book: &mut dyn Book = &mut data;
    let effects = MutationEffects::from_changes::<0, 0>(changes);
    assert_eq!(effects.refresh, [0; 5]);
    let prepared = core
        .turn(|t| book.prepare(plan, t, questions, Some(effects), &|_| unreachable!()))
        .unwrap();
    assert!(data.issued.capacity() >= 10);
    assert!(data.events.released.capacity() >= 10);
    assert!(data.cancelled.capacity() >= 8);
    assert!(data.events.cancelled.capacity() >= 8);
    Book::install(&mut data, prepared, 0.);
    // Four requests and four newest sends give way to their successors.
    assert_eq!(data.cancelled, [1, 2, 3, 4, 6, 7, 8, 9]);
    assert_eq!(data.issued.len(), 10);

    // Retiring the surviving send must reconcile the last writer without a reply.
    let last = data.issued.last().unwrap().capability;
    let retired = data
        .mutations(
            plan,
            vec![],
            vec![],
            &mut vec![],
            None,
            Some((last, Err(Failure::retired()))),
        )
        .unwrap();
    assert_eq!(retired.refresh, [0]);
    assert_eq!(retired.refresh_writers[&0], 0);
    let row = &retired.rows[&0];
    assert_eq!(Failure::option(row.failure.as_ref()), Value::NONE);
    assert!(retired.value.is_none() && row.failure.is_none() && !row.follow);
}

#[cfg(any(not(exact_core_product), exact_push_wakes))]
#[test]
fn a_finished_reply_releases_its_wake() {
    let mut data: Data<true, true, true, false, 0, 0, 1> = Data {
        sent: 2,
        due: Deadlines::new(1),
        mutations: vec![Mutation {
            follow: true,
            follow_seq: 2,
            ..Mutation::default()
        }],
        ..Data::default()
    };
    data.inherit_wake(1, 1);
    assert!(data.sends_pending(0, 1));
    let root = data.reply_root(0);
    data.set_follow(0, false, 0.);
    data.inherit_wake(root, 2);
    assert!(!data.sends_pending(0, 1));
    assert!(data.reply_roots.is_none(), "retained a finished wake");

    // A queued descendant can also end without running a reply handler.
    data.mutations[0].waiting.push_back(Rc::new(Pending {
        source: exact_plan::StrId(0),
        fetch: None,
        work: Err(Failure::retired()),
        id: SendId::new(2),
    }));
    data.inherit_wake(1, 1);
    assert!(data.sends_pending(0, 1));
    let waiting = data.mutations[0].clone();
    data.install(
        Prepared {
            sent: 2,
            mutations: [(0, Mutation::default())].into(),
            ..Prepared::default()
        },
        0.,
    );
    assert!(data.reply_roots.is_none(), "retained a retired send");

    data.install_row(0, waiting, 0.);
    data.inherit_wake(1, 1);
    assert!(data.sends_pending(0, 1));
    (&mut data as &mut dyn Book).detach(0, 0.);
    assert!(!data.sends_pending(0, 1));
    assert!(data.reply_roots.is_none(), "retained a detached send");
}
