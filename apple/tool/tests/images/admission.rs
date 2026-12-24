use exact_apple_tool::{root, selection};
#[test]
fn image_fixture_selects_its_native_sources_and_styles() {
    let plan = contract::compile_path(&root().join("apps/apple-images/app.contract")).unwrap();
    assert!(selection::native(&plan, "Image"));
    assert!(
        selection::style_refusals(&plan).is_empty(),
        "{:?}",
        selection::style_refusals(&plan)
    );
    for app in ["hello", "notes"] {
        let plan =
            contract::compile_path(&root().join(format!("apps/{app}/app.contract"))).unwrap();
        assert!(!selection::native(&plan, "Image"));
    }
}

#[test]
fn image_catalogue_owns_refusals_and_a_successful_turn_clears_them() {
    use exact_apple_images::*;
    unsafe extern "C" fn measure(
        _: *const u8,
        _: usize,
        size: f32,
        _: f32,
        out: *mut exact_scene::Metrics,
    ) {
        *out = exact_scene::Metrics::new(size, size, size);
    }
    let plan =
        contract::compile_path(&root().join("apple/tool/tests/ratchet_inputs/images.contract"))
            .unwrap();
    assert!(!selection::required_inputs(&plan));
    let plan = plan.encode();
    type ErrorReader = unsafe extern "C" fn(*mut std::ffi::c_void, *mut usize) -> *const u8;
    let read_error: ErrorReader = captured::both::exact_session_error;
    assert!(
        !std::ptr::fn_addr_eq(
            read_error,
            exact_apple_session::exact_session_error as ErrorReader
        ),
        "the plain error reader cannot read the captured image session"
    );
    unsafe {
        let raw = exact_images_create(
            plan.as_ptr(),
            plan.len(),
            1,
            390.,
            844.,
            17.,
            Some(measure),
            exact_apple_session::links::Registry::core().into_raw(),
        );
        assert!(!raw.is_null());
        assert!(!exact_images_sizes(
            raw,
            std::ptr::null(),
            1,
            std::ptr::null(),
            0
        ));
        let mut count = 0;
        let error = read_error(raw, &mut count);
        assert!(
            std::str::from_utf8(std::slice::from_raw_parts(error, count))
                .unwrap()
                .contains("report the shown source")
        );
        assert!(exact_images_run(raw));
        read_error(raw, &mut count);
        assert_eq!(count, 0);
        exact_images_free(raw);
    }
}

#[test]
fn cache_only_images_require_an_apple_reader_even_in_a_choice() {
    let path = root().join("apple/tool/tests/images/offline.contract");
    let (plan, map) = contract::compile_path_mapped(&path).unwrap();
    exact_core_link::admit_ios(&plan, true).unwrap();
    exact_core_link::admit_appkit(&plan, true, true, true).unwrap();
    let events = exact_apple_tool::build::ImageEvents::select(&plan, true, false);
    assert!(events.load && events.error);
    let mut session = contract::CompileSession::new();
    for host in contract::MODULE_TARGETS {
        let mapped = session
            .check_target(&path, Some(host), &mut Default::default())
            .map(drop);
        let saved = contract::check_plan_target(&plan, host, None, &path);
        let checked = contract::check_plan_target(&plan, host, Some(&map), &path);
        for (result, located) in [(mapped, true), (saved, false), (checked, true)] {
            if matches!(*host, "ios" | "macos") {
                result.unwrap();
                continue;
            }
            let errors = result.unwrap_err();
            let e = &errors[0];
            assert!(
                e.message.contains("only-if-cached")
                    && e.message.contains("omit")
                    && e.message.contains(host),
                "{errors:?}"
            );
            if located {
                assert_eq!(e.span.line, 12, "{errors:?}");
            }
        }
    }
    for value in ["lazy", "eager"] {
        let source = include_str!("offline.contract").replace("only-if-cached", value);
        let normal = contract::compile(&source).unwrap();
        assert_eq!(contract::cache_only_image(&normal), None);
        contract::check_plan_target(&normal, "web", None, &path).unwrap();
    }
}

#[test]
fn cache_only_refusal_keeps_other_target_diagnostics() {
    let path = std::path::Path::new("app.contract");
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(
        path,
        r#"component App:
  state caption = ""
  view:
    column:
      image "https://cards.example/cover.png" loading="only-if-cached" alt="Cover"
      textarea bind=caption keyboardDismissMode="interactive" aria-label="Caption"
"#,
    );
    for host in ["android", "web"] {
        let errors = session
            .check_target(path, Some(host), &mut Default::default())
            .err()
            .expect(host);
        for (line, name) in [(5, "only-if-cached"), (6, "keyboardDismissMode")] {
            assert!(
                errors
                    .iter()
                    .any(|e| e.span.line == line && e.message.contains(name)),
                "{errors:?}"
            );
        }
    }
}
