use exact_kernel::Kernel;
use exact_runner::{Runner, OWNER_STACK_BYTES};

fn deep_if_chain_source(branches: usize) -> String {
    assert!(branches >= 1);
    let mut source =
        format!("component Repro\n  state screen = {branches}\n  view\n    main testId=\"root\"\n");
    for i in 1..=branches {
        let head = if i == 1 { "if" } else { "else if" };
        source.push_str(&format!(
            "      {head} screen == {i}\n        text \"Screen {i}\" testId=\"screen-{i}\"\n"
        ));
    }
    source
}

fn boot_deep_if_chain(branches: usize) {
    let source = deep_if_chain_source(branches);
    let plan = std::thread::Builder::new()
        .name("compile-deep-if".into())
        .stack_size(OWNER_STACK_BYTES)
        .spawn(move || contract::compile(&source).unwrap())
        .unwrap()
        .join()
        .unwrap();
    std::thread::Builder::new()
        .name("boot-deep-if".into())
        .stack_size(OWNER_STACK_BYTES)
        .spawn(move || {
            let runner = Runner::boot(
                plan,
                crate::boxed(()),
                Kernel::with_monospace(),
                Default::default(),
                "/",
            )
            .unwrap();
            let expected = format!("screen-{branches}");
            let ids = runner.kernel().find_by_test_id(&expected);
            assert_eq!(ids.len(), 1, "expected branch {expected} to mount");
            let node = runner.kernel().node_by_key(ids[0]).unwrap();
            assert_eq!(node.read_runs().concat(), format!("Screen {branches}"));
        })
        .unwrap()
        .join()
        .unwrap();
}

/// Verifies that `Runner::boot` mounts the last branch of 30- and 200-branch
/// `if` / `else if` chains on a thread requesting `OWNER_STACK_BYTES` (8 MiB).
/// Measured by bisection in the unoptimized test profile on Linux x86_64:
/// 254 branches under `main` (the greatest chain that compiles before
/// `syntax-view-depth` / `MAX_SITE_DEPTH = 256` refuses branch 255) boot on
/// 8 MiB; on smaller stacks `Runner::boot` overflows at 60 branches on 1 MiB
/// (59 pass) and 23 branches on 512 KiB (22 pass).
#[test]
fn deep_if_else_chain_boots_on_owner_stack() {
    boot_deep_if_chain(30);
    boot_deep_if_chain(200);
}
