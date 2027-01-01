use crate::{Notify, Standard};
use exact_plan::Plan;
use exact_windows_api::App;
use std::path::PathBuf;

/// Claim the app or raise its running copy before opening a window.
pub(super) fn claim(
    app: &App,
    plan: &Plan,
    page: &mut Standard,
    data: Result<PathBuf, String>,
    mut existing: impl FnMut(Option<u32>) -> bool,
    mut wait: impl FnMut(),
    notify: Notify,
) -> Result<bool, String> {
    let data = data?;
    let state = exact_windows_api::keeps_state(app, plan);
    for _ in 0..200 {
        let mut owner = data.join("process");
        if let Some(instance) = crate::saved::Folder::open(data.clone())? {
            let settings = if state {
                crate::saved::Folder::open(data.join("state"))?
            } else {
                None
            };
            if !state || settings.is_some() {
                let pid = std::process::id().to_string();
                std::fs::write(&owner, &pid).map_err(|e| e.to_string())?;
                if let Some(settings) = settings {
                    std::fs::write(settings.path.join("window"), &pid)
                        .map_err(|e| e.to_string())?;
                    page.keep(settings, notify)?;
                }
                page._instance = Some(instance);
                return Ok(true);
            }
            owner = data.join("state/window");
        }
        let process = std::fs::read_to_string(owner)
            .ok()
            .and_then(|id| id.parse().ok());
        if existing(process) {
            return Ok(false);
        }
        // A copy without a window is finishing, and frees the folder soon.
        wait();
    }
    Err("Another copy of this app is still finishing. Try again in a moment.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::saved::Folder;
    use std::cell::Cell;

    fn plan(persist: bool, keep: bool) -> Plan {
        let state = if persist {
            "  state value = 0 persist\n"
        } else {
            ""
        };
        let mutation = if keep {
            "  mutation bought as shape number keep 5m\n"
        } else {
            ""
        };
        let source = if keep {
            "source buy() -> number:\n  url \"https://orders.example/{operation}\"\n  method \"POST\"\n"
        } else {
            ""
        };
        let action = if keep {
            "  action buy:\n    send bought = buy()\n"
        } else {
            ""
        };
        contract::compile(&format!(
            "{source}component App:\n{state}{mutation}{action}  view:\n    text \"Order\"\n"
        ))
        .unwrap()
    }
    fn app() -> App {
        App {
            id: "test.exact.claim".into(),
            ..Default::default()
        }
    }
    fn quiet(_: &str) {}

    #[test]
    fn a_persisted_plan_refuses_a_failed_claim_even_with_keep() {
        for keep in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            std::fs::write(dir.path().join("state"), b"blocked").unwrap();
            let mut page = Standard::default();
            let result = claim(
                &app(),
                &plan(true, keep),
                &mut page,
                Ok(dir.path().into()),
                |_| panic!("no running owner"),
                || panic!("no lock contention"),
                quiet,
            );
            assert!(
                result.is_err(),
                "persisted startup continues after a failed claim: {result:?}"
            );
            assert!(page.kept.is_none());
        }
    }

    #[test]
    fn a_persisted_plan_refuses_an_exhausted_claim_even_with_keep() {
        for keep in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let state = dir.path().join("state");
            let _holder = Folder::open(state.clone()).unwrap().unwrap();
            std::fs::write(state.join("window"), "17").unwrap();
            let waits = Cell::new(0);
            let mut page = Standard::default();
            let result = claim(
                &app(),
                &plan(true, keep),
                &mut page,
                Ok(dir.path().into()),
                |id| {
                    assert_eq!(id, Some(17));
                    false
                },
                || waits.set(waits.get() + 1),
                quiet,
            );
            assert!(
                result.is_err(),
                "persisted startup continues after timeout: {result:?}"
            );
            assert_eq!(waits.get(), 200);
            assert!(page.kept.is_none());
        }
    }

    #[test]
    fn kept_and_ordinary_writes_still_require_the_state_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("state"), b"blocked").unwrap();
        let plan = contract::compile(
            r#"source write() -> number:
  url "https://orders.example/ordinary"
  method "POST"
component App:
  mutation ordinary as shape number
  mutation bought as shape number keep 5m
  action send:
    send ordinary = write()
  view:
    button "Write" press=send
"#,
        )
        .unwrap();
        let mut page = Standard::default();
        let result = claim(
            &app(),
            &plan,
            &mut page,
            Ok(dir.path().into()),
            |_| panic!("no running owner"),
            || panic!("no lock contention"),
            quiet,
        );
        assert!(
            result.is_err(),
            "ordinary writes lose their folder: {result:?}"
        );
    }

    #[test]
    fn keep_alone_claims_the_instance_without_a_state_folder_or_wait() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("state"), b"blocked").unwrap();
        let mut page = Standard::default();
        assert!(claim(
            &app(),
            &plan(false, true),
            &mut page,
            Ok(dir.path().into()),
            |_| panic!("no running owner"),
            || panic!("keep alone must not wait"),
            quiet
        )
        .unwrap());
        assert!(page.kept.is_none());
        assert!(
            Folder::open(dir.path().into()).unwrap().is_none(),
            "the instance has no lease"
        );
    }

    #[test]
    fn a_second_keep_only_copy_raises_the_first_or_waits_for_its_end() {
        for persist in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let mut first = Standard::default();
            assert!(claim(
                &app(),
                &plan(persist, true),
                &mut first,
                Ok(dir.path().into()),
                |_| false,
                || panic!("the first copy must not wait"),
                quiet
            )
            .unwrap());
            for raised in [true, false] {
                let called = Cell::new(false);
                let waits = Cell::new(0);
                let mut next = Standard::default();
                let result = claim(
                    &app(),
                    &plan(false, true),
                    &mut next,
                    Ok(dir.path().into()),
                    |id| {
                        assert_eq!(id, Some(std::process::id()));
                        called.set(true);
                        raised
                    },
                    || waits.set(waits.get() + 1),
                    quiet,
                );
                assert!(called.get(), "the second copy does not raise its owner");
                if raised {
                    assert!(!result.unwrap());
                    assert_eq!(waits.get(), 0);
                } else {
                    assert!(result.is_err());
                    assert_eq!(waits.get(), 200);
                }
                assert!(next.kept.is_none());
            }
        }
    }
    #[test]
    fn a_copy_that_opens_while_the_first_finishes_takes_over() {
        let dir = tempfile::tempdir().unwrap();
        let first = Cell::new(Folder::open(dir.path().into()).unwrap());
        assert!(claim(
            &app(),
            &plan(false, true),
            &mut Standard::default(),
            Ok(dir.path().into()),
            |_| false,
            || drop(first.take()),
            quiet,
        )
        .unwrap());
    }
}
