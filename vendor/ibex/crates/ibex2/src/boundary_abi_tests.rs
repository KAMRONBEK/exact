use super::async_ops::{run_fs, snapshot_fetch_headers, AsyncOp};
use super::*;
use crate::stdlib::fetch::{Headers, Request, Transport};
use crate::task::RuntimeState;
use std::collections::BTreeMap;

struct NoRequests;
impl Transport for NoRequests {
    fn open(
        &self,
        _: &Request,
        _: &crate::stdlib::abort::AbortSignal,
    ) -> Result<crate::stdlib::fetch::StreamingResponse, HostError> {
        panic!("invalid headers reached the transport");
    }
}

#[test]
fn every_external_host_opcode_has_one_dispatcher() {
    let mut claims: BTreeMap<u32, Vec<&host_opcodes::Assignment>> = BTreeMap::new();
    for assignment in host_opcodes::ALL {
        claims.entry(assignment.op).or_default().push(assignment);
        match assignment.owner {
            host_opcodes::Owner::Inline => assert_eq!(
                Op::from_u32(assignment.op).map(|op| op as u32),
                Some(assignment.op),
                "{} is missing from the inline dispatcher",
                assignment.name
            ),
            host_opcodes::Owner::Async => assert_eq!(
                AsyncOp::from_u32(assignment.op).map(|op| op as u32),
                Some(assignment.op),
                "{} is missing from the async dispatcher",
                assignment.name
            ),
            host_opcodes::Owner::IntlNumber
            | host_opcodes::Owner::IntlCase
            | host_opcodes::Owner::IntlDateTime => {
                assert!(Op::from_u32(assignment.op).is_none());
                assert!(AsyncOp::from_u32(assignment.op).is_none());
            }
        }
    }
    let collisions: Vec<_> = claims
        .into_iter()
        .filter(|(_, assignments)| assignments.len() > 1)
        .map(|(op, assignments)| {
            (
                op,
                assignments
                    .into_iter()
                    .map(|assignment| assignment.name)
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    assert!(
        collisions.is_empty(),
        "host opcode collisions: {collisions:?}"
    );

    // This is the JavaScript entry path the Rust-only collision check used
    // to miss. Parsing is intentionally strict: replacing a numeric literal
    // or changing a binding requires changing the declarative registry too.
    let mut cpp = Vec::new();
    for line in include_str!("bindings/install.cc").lines() {
        let line = line.trim();
        let Some(call) = line
            .strip_prefix("set_group_binding(")
            .and_then(|line| line.strip_suffix(");"))
        else {
            continue;
        };
        let fields: Vec<_> = call.split(',').map(str::trim).collect();
        assert_eq!(
            fields.len(),
            5,
            "unparseable set_group_binding call: {line}"
        );
        cpp.push(host_opcodes::JsiBinding {
            target: fields[1],
            name: fields[2].trim_matches('"'),
            op: fields[3]
                .parse()
                .unwrap_or_else(|_| panic!("non-numeric set_group_binding opcode: {line}")),
        });
    }
    cpp.sort();
    let mut registry = host_opcodes::JSI_SYNC_BINDINGS.to_vec();
    registry.sort();
    assert_eq!(
        cpp, registry,
        "grouped JSI bindings differ from the opcode registry"
    );
}

#[test]
fn fetch_validates_the_contents_of_a_registered_header_list() {
    // The engine normally validates on append. Native embedders can
    // populate the same registry, so a known handle is not validation.
    let state = RuntimeState::new(Box::new(NoRequests));
    let mut failures = Vec::new();
    for (name, value) in [
        ("", "value"),
        ("bad name", "value"),
        ("colon:", "value"),
        ("x", "bad\r\ninjection"),
        ("x", "bad\rvalue"),
        ("x", "bad\nvalue"),
        ("x", "bad\0value"),
        ("x", "\u{100}"),
    ] {
        let mut headers = Headers::new();
        headers.set(name, value);
        let args = [
            HostValue::Str("http://127.0.0.1/".into()),
            HostValue::Undefined,
            HostValue::Undefined,
            HostValue::Undefined,
            HostValue::Number(state.store_headers(headers) as f64),
        ];
        let result = snapshot_fetch_headers(&args, &state);
        if !matches!(result, Err(HostError::InvalidArgument(_))) {
            failures.push(format!("{name:?}: {value:?}: {result:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
#[cfg(unix)]
fn read_range_validates_js_numbers_before_formatting() {
    let dir = std::env::temp_dir().join(format!(
        "ibex-abi-read-range-{}",
        crate::stdlib::crypto::random_uuid().unwrap()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("data.bin");
    std::fs::write(&file, b"0123456789").unwrap();
    let path = file.to_str().unwrap().to_string();
    let grants = GrantSet::parse(&format!("fs.read \"{}\"", dir.display())).unwrap();
    let limits = crate::stdlib::fs::ResultLimits::default();

    for bad in [
        vec![
            HostValue::Str(path.clone()),
            HostValue::Number(-1.0),
            HostValue::Number(4.0),
        ],
        vec![
            HostValue::Str(path.clone()),
            HostValue::Number(1.5),
            HostValue::Number(4.0),
        ],
        vec![
            HostValue::Str(path.clone()),
            HostValue::Number(f64::NAN),
            HostValue::Number(4.0),
        ],
        vec![
            HostValue::Str(path.clone()),
            HostValue::Number(f64::INFINITY),
            HostValue::Number(4.0),
        ],
        vec![
            HostValue::Str(path.clone()),
            HostValue::Number(1e21),
            HostValue::Number(4.0),
        ],
        vec![
            HostValue::Str(path.clone()),
            HostValue::Number(9_007_199_254_740_992.0),
            HostValue::Number(4.0),
        ],
        vec![
            HostValue::Str(path.clone()),
            HostValue::Number(0.0),
            HostValue::Number(-1.0),
        ],
        vec![
            HostValue::Str(path.clone()),
            HostValue::Number(0.0),
            HostValue::Number(1.5),
        ],
        vec![
            HostValue::Str(path.clone()),
            HostValue::Number(0.0),
            HostValue::Number(f64::NAN),
        ],
        vec![HostValue::Str(path.clone()), HostValue::Number(0.0)],
        vec![
            HostValue::Str(path.clone()),
            HostValue::Number(0.0),
            HostValue::Number(4.0),
            HostValue::Number(1.0),
        ],
        vec![
            HostValue::Str(path.clone()),
            HostValue::Number(0.0),
            HostValue::Number(4.0),
            HostValue::Number(-9_007_199_254_740_992.0),
            HostValue::Number(10.0),
        ],
        vec![
            HostValue::Str(path.clone()),
            HostValue::Number(0.0),
            HostValue::Number(4.0),
            HostValue::Number(1.5),
            HostValue::Number(10.0),
        ],
        vec![
            HostValue::Str(path.clone()),
            HostValue::Number(0.0),
            HostValue::Number(4.0),
            HostValue::Number(1000.0),
            HostValue::Number(-1.0),
        ],
    ] {
        let err = run_fs(
            crate::stdlib::fs::FsOp::ReadRange,
            &bad,
            &grants,
            None,
            None,
            limits,
        )
        .unwrap_err();
        assert!(
            matches!(err, HostError::InvalidArgument(_)),
            "expected InvalidArgument for {bad:?}, got {err:?}"
        );
    }

    let got = run_fs(
        crate::stdlib::fs::FsOp::ReadRange,
        &[
            HostValue::Str(path.clone()),
            HostValue::Number(2.0),
            HostValue::Number(4.0),
        ],
        &grants,
        None,
        None,
        limits,
    )
    .unwrap();
    assert_eq!(got, HostValue::Bytes(b"2345".to_vec()));

    let meta = std::fs::metadata(&file).unwrap();
    let stat = crate::stdlib::fs::stat_of(&meta);
    let ok_expect = run_fs(
        crate::stdlib::fs::FsOp::ReadRange,
        &[
            HostValue::Str(path.clone()),
            HostValue::Number(0.0),
            HostValue::Number(3.0),
            HostValue::Number(stat.modified_ms as f64),
            HostValue::Number(stat.size as f64),
        ],
        &grants,
        None,
        None,
        limits,
    )
    .unwrap();
    assert_eq!(ok_expect, HostValue::Bytes(b"012".to_vec()));

    // Signed safe integer modifiedMs (e.g. pre-1970 -1) passes validation and compares as ECHANGED.
    let neg_mtime = run_fs(
        crate::stdlib::fs::FsOp::ReadRange,
        &[
            HostValue::Str(path.clone()),
            HostValue::Number(0.0),
            HostValue::Number(3.0),
            HostValue::Number(-1.0),
            HostValue::Number(stat.size as f64),
        ],
        &grants,
        None,
        None,
        limits,
    )
    .unwrap_err();
    assert!(neg_mtime.to_string().contains("ECHANGED"), "{neg_mtime}");

    let stale = run_fs(
        crate::stdlib::fs::FsOp::ReadRange,
        &[
            HostValue::Str(path),
            HostValue::Number(0.0),
            HostValue::Number(3.0),
            HostValue::Number(stat.modified_ms as f64),
            HostValue::Number((stat.size + 1) as f64),
        ],
        &grants,
        None,
        None,
        limits,
    )
    .unwrap_err();
    assert!(stale.to_string().contains("ECHANGED"), "{stale}");

    std::fs::remove_dir_all(dir).unwrap();
}
