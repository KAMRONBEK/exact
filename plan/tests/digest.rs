//! The Format-7 compatibility digest ignores prose and tracks core ABI and per-table declarations (`LLP 1248` D4).

#[path = "../build/digest.rs"]
mod format_digest;

#[path = "../build/product.rs"]
#[allow(dead_code)] // The build scripts read the environment.
mod product;

fn table() -> serde_json::Value {
    serde_json::from_str(include_str!("../tables/format.json")).unwrap()
}

#[test]
fn opcode_diagnostics_use_the_declared_wire_names() {
    let schema = table();
    let opcodes = schema["opcodes"].as_array().unwrap();
    let functions = cfg!(exact_functions);
    let scalars = cfg!(exact_count_scalars);
    let keys = cfg!(exact_send_keys);
    assert_eq!(exact_plan::table_id::SEND_KEY_MASK != 0, keys);
    assert!(!product::Selection::fixed(".with_failures()").send_keys);
    assert!(product::Selection::fixed(".with_send_keys()").send_keys);
    assert_eq!(exact_plan::table_id::FUNCTION_MASK != 0, functions);
    assert_eq!(
        opcodes.len(),
        exact_plan::Opcode::ALL.len()
            + usize::from(!functions)
            + usize::from(!scalars)
            + 2 * usize::from(!keys)
    );
    for (byte, row) in opcodes.iter().enumerate() {
        let op = exact_plan::Opcode::from_wire(byte as u8);
        if !functions && row["format_extension"] == "functions"
            || !scalars && row["format_extension"] == "scalar_counts"
            || !keys && row["format_extension"] == "send_keys"
        {
            assert!(op.is_none());
            continue;
        }
        let op = op.unwrap();
        assert_eq!(
            format!("{op:?}"),
            row["name"].as_str().unwrap(),
            "opcode {byte}"
        );
    }
}

#[test]
fn prose_edits_at_every_depth_preserve_the_generated_digest() {
    let mut value = table();
    assert_eq!(
        format_digest::core_abi_digest(value.clone()),
        exact_plan::FORMAT_DIGEST
    );
    value["_about"] = serde_json::json!({"rewritten": ["prose"]});
    value["tables"][0]["_new_note"] = serde_json::json!("a row description");
    value["tables"][0]["fields"][0]["_comment"] = serde_json::json!("a field description");
    value["header"][3]
        .as_object_mut()
        .unwrap()
        .remove("_comment");
    assert_eq!(
        format_digest::core_abi_digest(value.clone()),
        exact_plan::FORMAT_DIGEST
    );
    for (i, t) in value["tables"].as_array().unwrap().iter().enumerate() {
        let expected = if exact_plan::table_id::ALL_MASK & (1u128 << i) == 0 {
            0
        } else {
            format_digest::table_digest(t, &value["opcodes"])
        };
        assert_eq!(
            expected,
            exact_plan::table_id::table_digest(i as u8),
            "table {i} digest must ignore prose"
        );
    }
}

#[test]
fn format7_table_masks_partition_tables_and_optional_edits_preserve_core_digest() {
    use exact_plan::table_id;
    assert_eq!(exact_plan::FORMAT_VERSION, 7);
    assert_eq!(table_id::BASE_MASK & table_id::COMPONENT_MASK, 0);
    assert_eq!(table_id::BASE_MASK & table_id::FRAMES_MASK, 0);
    assert_eq!(table_id::COMPONENT_MASK & table_id::FRAMES_MASK, 0);
    assert_eq!(
        table_id::BASE_MASK
            | table_id::COMPONENT_MASK
            | table_id::FRAMES_MASK
            | table_id::PAGINATED_MASK
            | table_id::FUNCTION_MASK
            | table_id::SEND_KEY_MASK
            | table_id::FAILURE_MASK
            | table_id::REFUSAL_MASK
            | table_id::LIVE_MASK
            | table_id::TIMEOUT_MASK
            | table_id::TIMER_MASK
            | table_id::DEFAULT_MASK,
        table_id::ALL_MASK
    );
    assert_eq!(table_id::CORE_MASK & table_id::OPTIONAL_MASK, 0);
    assert_eq!(
        table_id::CORE_MASK | table_id::OPTIONAL_MASK,
        table_id::ALL_MASK
    );
    // An edit to an optional table's field moves that table's per-table digest
    // while leaving the Format-7 core ABI digest untouched.
    let mut value = table();
    let idx = exact_plan::table_id::LIST_MAXIMA as usize;
    value["tables"][idx]["fields"][0]["codec"] = serde_json::json!("u16");
    assert_eq!(
        format_digest::core_abi_digest(value.clone()),
        exact_plan::FORMAT_DIGEST
    );
    assert_ne!(
        format_digest::table_digest(&value["tables"][idx], &value["opcodes"]),
        table_id::table_digest(table_id::LIST_MAXIMA)
    );
}

#[test]
fn a_row_edit_changes_the_digest() {
    let mut value = table();
    value["tables"][0]["fields"][0]["codec"] = serde_json::json!("u16");
    assert_ne!(
        format_digest::core_abi_digest(value),
        exact_plan::FORMAT_DIGEST
    );
}

#[test]
fn paginated_opcodes_negotiate_with_their_table() {
    let mut value = table();
    let opcode = value["opcodes"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|op| op["name"] == "MoreResource")
        .expect("LLP 1262 must declare MoreResource");
    assert_eq!(opcode["format_extension"], "resource_pages");
    opcode["operands"][0] = serde_json::json!("idx:mutations");
    let id = exact_plan::table_id::RESOURCE_PAGES;
    assert_ne!(
        format_digest::table_digest(&value["tables"][id as usize], &value["opcodes"]),
        exact_plan::table_id::table_digest(id)
    );
    assert_eq!(
        format_digest::core_abi_digest(value.clone()),
        exact_plan::FORMAT_DIGEST
    );
}

#[test]
fn origin_archives_select_the_date_reader_by_use() {
    let plan = exact_plan::Plan::default();
    let linked = plan.section_counts().contains(&("table.date_styles", 0));
    assert_eq!(linked, cfg!(exact_date_styles));
    if let Some(code) = option_env!("EXACT_ORIGIN_CODE") {
        assert_eq!(linked, code.contains("+dates"));
    }
}

#[test]
fn the_archive_and_the_plan_reader_agree_on_each_optional_feature() {
    use exact_plan::code_links::Archive;
    for bits in 0..512 {
        let code = Archive {
            paged: bits & 1 != 0,
            defaults: bits & 2 != 0,
            functions: bits & 4 != 0,
            live: bits & 8 != 0,
            rereads: bits & 16 != 0,
            shared_derives: bits & 32 != 0,
            timeouts: bits & 64 != 0,
            scalars: bits & 128 != 0,
            dates: bits & 256 != 0,
        };
        assert_eq!(Archive::parse(&code.to_string()), Some(code));
    }
    for bad in ["flat+shared+live", "paged+shared+shared", "paged+other"] {
        assert_eq!(Archive::parse(bad), None);
    }
}

#[test]
fn a_fixed_product_omits_the_prelude_parts_that_its_links_name() {
    use product::code_links::{header, NO_DIGEST, NO_NORMALIZE, NO_URL};
    let linked = |omitted: &str| {
        let selection = product::Selection::fixed(&[header(false), omitted].concat());
        [selection.url, selection.digest, selection.normalize]
    };
    assert_eq!(linked(""), [true, true, true]);
    assert_eq!(linked(NO_URL), [false, true, true]);
    assert_eq!(linked(NO_DIGEST), [true, false, true]);
    assert_eq!(linked(NO_NORMALIZE), [true, true, false]);
}

#[test]
fn page_target_decoder_and_counts_follow_the_page_provider() {
    let linked = option_env!("EXACT_ORIGIN_CODE").is_some()
        || option_env!("EXACT_CORE_LINKS").is_none_or(|file| {
            std::fs::read_to_string(file)
                .unwrap()
                .contains(".with_page()")
        });
    let plan = exact_plan::builder::PlanBuilder::new(12, 34)
        .finish()
        .unwrap();
    let tables = &table()["tables"];
    let id = tables
        .as_array()
        .unwrap()
        .iter()
        .position(|table| table["name"] == "page_targets")
        .unwrap();
    assert_eq!(exact_plan::table_id::BASE_MASK & (1 << id) != 0, linked);
    assert_eq!(
        plan.section_counts().contains(&("table.page_targets", 0)),
        linked
    );
}

#[test]
fn sheet_sizing_keeps_its_wire_id_without_a_timer_decoder() {
    use exact_plan::{builder::PlanBuilder, table_id, Plan, PlanError, RoutePresentation};
    let mut builder = PlanBuilder::new(12, 34);
    let home = builder.route("home", "/", None, false, false);
    let form = builder.route("form", "/form", Some(home), false, false);
    let page = builder.route("page", "/page", Some(home), false, false);
    builder.set_route_presentation(form, RoutePresentation::Sheet, "");
    builder.set_route_presentation(page, RoutePresentation::ModalOnCompact, "medium,large");
    builder.route_sheet_size(form, true, Some(640.5));
    builder.route_sheet_size(page, false, None);
    let plan = builder.finish().unwrap();
    let mut without_page = plan.clone();
    without_page.route_sheet_sizes.pop();
    // A sheet without a preferred width still stores a route index and a flag.
    assert_eq!(plan.encode().len() - without_page.encode().len(), 5);
    let id = table_id::ROUTE_SHEET_SIZES;
    assert_eq!(id, 62);
    let schema = table();
    assert_eq!(
        table_id::table_digest(id),
        format_digest::table_digest(&schema["tables"][id as usize], &schema["opcodes"])
    );
    let bytes = plan.encode();
    assert_eq!(
        Plan::decode_admitted::<{ table_id::BASE_MASK | table_id::COMPONENT_MASK }>(&bytes)
            .unwrap(),
        plan
    );
    assert!(matches!(
        Plan::decode_admitted::<{ table_id::BASE_MASK }>(&bytes),
        Err(PlanError::UnadmittedTable {
            id: table_id::ROUTE_SHEET_SIZES,
            ..
        })
    ));
    let reject = |p: Plan| {
        assert!(matches!(
            Plan::decode(&p.encode()),
            Err(PlanError::BadReference {
                table: "route_sheet_sizes",
                ..
            })
        ));
    };
    for (route, width) in [(form, 0.), (form, -1.), (form, f64::INFINITY), (page, 640.)] {
        let mut invalid = plan.clone();
        invalid.route_form_widths[0] = exact_plan::RouteFormWidthsRow { route, width };
        assert!(matches!(
            Plan::decode(&invalid.encode()),
            Err(PlanError::BadReference {
                table: "route_form_widths",
                ..
            })
        ));
    }
    let mut duplicate = plan.clone();
    duplicate.route_sheet_sizes[1].route = form;
    reject(duplicate);
    let mut unordered = plan.clone();
    unordered.route_sheet_sizes.reverse();
    reject(unordered);
    let mut push = plan.clone();
    push.route_sheet_sizes[0].route = home;
    reject(push);
    let mut inspector = PlanBuilder::from_plan(plan);
    inspector.route_inspector(form);
    assert!(inspector.finish().is_err());
}

#[test]
fn sheet_options_require_a_distinct_stop_on_the_declared_sheet() {
    use exact_plan::{builder::PlanBuilder, table_id, Plan, PlanError, RoutePresentation};
    assert_eq!(table_id::ROUTE_SHEET_OPTIONS, 63);
    let mut builder = PlanBuilder::new(12, 34);
    let home = builder.route("home", "/", None, false, false);
    let child = builder.route("sheet", "/sheet", Some(home), false, false);
    builder.set_route_presentation(child, RoutePresentation::Sheet, "300 large");
    builder.route_sheet_options(home, "", false, None, None);
    builder.route_sheet_options(child, "300", true, Some(false), Some(true));
    let plan = builder.finish().unwrap();
    assert_eq!(Plan::decode(&plan.encode()).unwrap(), plan);
    assert!(matches!(
        Plan::decode_admitted::<{ table_id::BASE_MASK }>(&plan.encode()),
        Err(PlanError::UnadmittedTable {
            id: table_id::ROUTE_SHEET_OPTIONS,
            ..
        })
    ));
    let reject = |p: Plan| {
        assert!(matches!(
            Plan::decode(&p.encode()),
            Err(PlanError::BadReference {
                table: "route_sheet_options",
                ..
            })
        ));
    };
    assert_eq!(plan.route_sheet_options.len(), 1);
    let row = &plan.route_sheet_options[0];
    assert_eq!(row.scroll_expands(), Some(false));
    assert_eq!(row.width_follows(), Some(true));
    for invalid in [3, u8::MAX] {
        let mut scroll = plan.clone();
        scroll.route_sheet_options[0].scroll_expands = invalid;
        reject(scroll);
        let mut width = plan.clone();
        width.route_sheet_options[0].width_follows = invalid;
        reject(width);
    }
    let mut undeclared = plan.clone();
    undeclared.route_sheet_options[0].undimmed = plan.routes[1].name;
    reject(undeclared);
    let mut push = plan.clone();
    push.route_sheet_options[0].route = home;
    reject(push);
    let mut duplicate = plan.clone();
    duplicate
        .route_sheet_options
        .push(plan.route_sheet_options[0].clone());
    reject(duplicate);
    let mut inspector = PlanBuilder::from_plan(plan);
    inspector.route_inspector(child);
    assert!(inspector.finish().is_err());
}

#[test]
#[cfg(exact_field_defaults)]
fn field_defaults_refuse_duplicate_mistyped_and_nonfinite_rows() {
    use exact_plan::{builder::PlanBuilder, FieldsId, Plan, TypeKind};
    let mut b = PlanBuilder::new(0, 0);
    let ty = b.primitive(TypeKind::Number);
    b.record("Row", &[("x", ty), ("y", ty)]);
    b.field_default(FieldsId(0), TypeKind::Number, "1");
    b.field_default(FieldsId(1), TypeKind::Number, "-0");
    let overflow = b.str("1e400");
    let plan = b.finish().unwrap();
    let check = |p: Plan| {
        let bytes = p.encode();
        assert!(Plan::decode(&bytes).is_err());
        assert!(Plan::decode_schema(&bytes).is_err());
    };
    let mut bad = plan.clone();
    bad.field_defaults.swap(0, 1);
    check(bad);
    let mut bad = plan.clone();
    bad.field_defaults[1].field = FieldsId(0);
    check(bad);
    let mut bad = plan.clone();
    bad.field_defaults[0].kind = TypeKind::String;
    check(bad);
    let mut bad = plan;
    bad.field_defaults[0].literal = overflow;
    check(bad);
}

#[test]
#[cfg(exact_field_defaults)]
fn field_defaults_validate_enum_members_and_optional_empty_lists() {
    use exact_plan::{builder::PlanBuilder, FieldsId, Plan, TypeKind, Value};
    let mut b = PlanBuilder::new(0, 0);
    let status = b.string_enum(&["open".into(), "closed".into()]);
    let str_ty = b.primitive(TypeKind::String);
    let list_ty = b.list(str_ty);
    let opt_list_ty = b.option(list_ty);
    let opt_str_ty = b.option(str_ty);
    let row_ty = b.record(
        "Row",
        &[
            ("status", status),
            ("tags", opt_list_ty),
            ("note", opt_str_ty),
        ],
    );
    let row_fields = b.plan().type_(row_ty).fields;
    let status_field = FieldsId(row_fields.start);
    let tags_field = FieldsId(row_fields.start + 1);
    b.field_default(status_field, TypeKind::String, "open");
    let note_field = FieldsId(row_fields.start + 2);
    b.field_default(tags_field, TypeKind::List, "");
    b.field_default(note_field, TypeKind::Option, "");
    let bogus = b.str("bogus");
    let plan = b.finish().unwrap();
    let decoded = Plan::decode(&plan.encode()).unwrap();
    assert_eq!(
        decoded.default_value(decoded.default_for(status_field).unwrap()),
        Some(Value::str("open")),
    );
    assert_eq!(
        decoded.default_value(decoded.default_for(tags_field).unwrap()),
        Some(Value::some(Value::list(Vec::new()))),
    );
    assert_eq!(
        decoded.default_value(decoded.default_for(note_field).unwrap()),
        Some(Value::Option(None)),
    );
    // A name that is no member, and text in a `[]` or a `none`.
    for row in 0..3 {
        let mut bad = plan.clone();
        bad.field_defaults[row].literal = bogus;
        assert!(Plan::decode(&bad.encode()).is_err(), "{row}");
    }
    let mut bad = plan.clone();
    bad.types[list_ty.0 as usize].elem = None;
    assert!(Plan::decode(&bad.encode()).is_err());
    let mut bad = plan;
    bad.field_defaults[0].kind = TypeKind::Option;
    bad.field_defaults[0].literal = bad.field_defaults[1].literal;
    assert!(Plan::decode(&bad.encode()).is_err());
}

#[test]
#[cfg(exact_count_scalars)]
fn scalar_counts_require_their_extension_and_leave_unused_digests_alone() {
    use exact_plan::{asm::Asm, builder::PlanBuilder, table_id, Plan, TypeKind};
    let mut before = table();
    let marker = before["tables"][table_id::SCALAR_COUNTS as usize].clone();
    assert_ne!(
        format_digest::table_digest(&marker, &serde_json::json!([])),
        table_id::table_digest(table_id::SCALAR_COUNTS)
    );
    before["opcodes"]
        .as_array_mut()
        .unwrap()
        .retain(|op| op["name"] != "CountScalars");
    before["tables"]
        .as_array_mut()
        .unwrap()
        .retain(|t| t["name"] != "scalar_counts");
    assert_eq!(
        format_digest::core_abi_digest(before.clone()),
        exact_plan::FORMAT_DIGEST
    );
    // Tables and instructions added later take the places after its own.
    let earlier = table_id::SCALAR_COUNTS as usize;
    for (i, row) in before["tables"].as_array().unwrap()[..earlier]
        .iter()
        .enumerate()
    {
        if table_id::ALL_MASK & (1 << i) != 0 {
            assert_eq!(
                format_digest::table_digest(row, &before["opcodes"]),
                table_id::table_digest(i as u8)
            );
        }
    }
    let mut b = PlanBuilder::new(0, 0);
    let ty = b.primitive(TypeKind::Number);
    let mut asm = Asm::new();
    asm.str(b.str("𠮷"));
    b.count_scalars(&mut asm);
    let code = b.code(asm);
    b.slot("count", ty, code);
    let mut plan = b.finish().unwrap();
    assert!(plan.counts_scalars());
    let bytes = plan.encode();
    assert_eq!(Plan::decode(&bytes).unwrap(), plan);
    const WITHOUT: u128 = table_id::ALL_MASK & !(1 << table_id::SCALAR_COUNTS);
    assert!(matches!(
        Plan::decode_admitted::<WITHOUT>(&bytes),
        Err(exact_plan::PlanError::UnadmittedTable {
            id: table_id::SCALAR_COUNTS,
            ..
        })
    ));
    plan.scalar_counts.push(exact_plan::ScalarCountsRow {});
    assert!(Plan::decode(&plan.encode()).is_err());
    plan.scalar_counts.clear();
    assert!(Plan::decode(&plan.encode()).is_err());
}
