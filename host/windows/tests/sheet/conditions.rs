use super::*;

#[test]
fn seeded_percent_binds_before_division_and_keeps_skipped_branches_lazy() {
    let app = open(
        "25\t=A1%\t=5/A1%\t=(A1+25)%\t=1-15%\n\
         =-10%\t=SUM(A1:A1)%\t=IF(1,50%,1/0%)\t=IF(0,%1,2)\t=100%%\n\
         =1/0%\t=ROUND(1.25,1)%\t=IF(50%>B1,1,0)\t=IF(0,A3%,2)\t=5%2",
    );
    for (cell, expected) in [
        ("B1", "0.25"),
        ("C1", "20"),
        ("D1", "0.5"),
        ("E1", "0.85"),
        ("A2", "-0.1"),
        ("B2", "0.25"),
        ("C2", "0.5"),
        ("D2", "#ERROR!"),
        ("E2", "0.01"),
        ("A3", "#DIV/0!"),
        ("B3", "0.013"),
        ("C3", "1"),
        ("D3", "2"),
        ("E3", "#ERROR!"),
    ] {
        assert_eq!(
            app.host.text(&format!("value-{cell}")).as_deref(),
            Some(expected),
            "{cell}"
        );
    }
}

#[test]
fn seeded_round_checks_decimal_ties_and_evaluates_only_the_chosen_branch() {
    let app = open(
        "=ROUND(1.005,2)\t=ROUND(-1.005,2)\t=ROUND(125,-1)\t=ROUND(-150,-2)\t=ROUND(0.00000015,7)\n\
         =ROUND(A1+1,1+1)\t=ROUND(25.6,0)\t=IF(0,ROUND(1/0,1),2)\t=ROUND(4/0,2)\t=ROUND(1,)\n\
         =IF(1,2,ROUND(1))\t=ROUND(SUM(A1:B1),0)\t=IF(ROUND(0.1+0.2,2)=0.3,1,0)\t=ROUND(-9.995,2)\t=ROUND(950,-2.9)",
    );
    for (address, expected) in [
        ("A1", "1.01"),
        ("B1", "-1.01"),
        ("C1", "130"),
        ("D1", "-200"),
        ("E1", "2e-7"),
        ("A2", "2.01"),
        ("B2", "26"),
        ("C2", "2"),
        ("D2", "#DIV/0!"),
        ("E2", "#ERROR!"),
        ("A3", "#ERROR!"),
        ("B3", "0"),
        ("C3", "1"),
        ("D3", "-10"),
        ("E3", "1000"),
    ] {
        assert_eq!(
            app.host.text(&format!("value-{address}")).as_deref(),
            Some(expected),
            "{address}"
        );
    }
}

#[test]
fn seeded_round_fills_and_reopens_each_fee_before_summing() {
    let original = include_str!("../../../../apps/sheet/Tickets.tsv").trim_end();
    let input = original
        .replace("=ROUND(D3*4.5%,2)", "")
        .replace("=ROUND(D4*4.5%,2)", "");
    let (mut app, rx) = open_with_wake(&input);
    click(&mut app, "E2");
    for _ in 0..2 {
        app.dispatch(
            Input::Stroke(
                "ArrowDown",
                Held {
                    shift: true,
                    ..Held::default()
                },
                false,
            ),
            |f, _| Ok(f),
        )
        .unwrap();
    }
    click(&mut app, "fill-down");
    settle(&mut app, &rx);
    let check = |app: &Display<Table>| {
        for (address, expected) in [
            ("E2", "0.59"),
            ("E3", "0.77"),
            ("E4", "-0.18"),
            ("E5", "1.18"),
            ("F5", "24.82"),
        ] {
            assert_eq!(
                app.host.text(&format!("value-{address}")).as_deref(),
                Some(expected),
                "{address}"
            );
        }
    };
    check(&app);
    let saved = export(&mut app);
    assert_eq!(saved, original);
    check(&open(&saved));
    click(&mut app, "undo");
    settle(&mut app, &rx);
    assert_eq!(export(&mut app), input);
}

#[test]
fn seeded_if_checks_syntax_before_reads_and_compares_unrounded_numbers() {
    let nested = format!("{}1{}", "IF(0,0,".repeat(25), ")".repeat(25));
    let huge = "9".repeat(170);
    let app = open(&format!(
        "={nested}\t=IF(A1,0,2+)\t{huge}\t=IF(C1*C1>0,1,0)\t=IF(1,3,C1*C1)\n\
         =0.1+0.2\t=IF(A2=0.3,1,0)\t=IF(1,1,{nested})\t=IF(2<>1,4,9)\t=IF(3>=3,5,0)"
    ));
    for (address, expected) in [
        ("A1", "#DEPTH!"),
        ("B1", "#ERROR!"),
        ("D1", "#NUM!"),
        ("E1", "3"),
        ("A2", "0.3"),
        ("B2", "0"),
        ("C2", "#DEPTH!"),
        ("D2", "4"),
        ("E2", "5"),
    ] {
        assert_eq!(
            app.host.text(&format!("value-{address}")).as_deref(),
            Some(expected),
            "{address}"
        );
    }
}

#[test]
fn seeded_if_recalculates_the_order_and_total_on_edit_and_undo() {
    let source = include_str!("../../../../apps/sheet/Restock.tsv").trim_end();
    let (mut app, rx) = open_with_wake(source);
    let check = |app: &Display<Table>, order, total| {
        assert_eq!(app.host.text("value-E2").as_deref(), Some(order));
        assert_eq!(app.host.text("value-F6").as_deref(), Some(total));
    };
    check(&app, "6", "52");
    click(&mut app, "B2");
    let (face, shown) = app.input_face().unwrap();
    let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    let change = draft.replace(0..0, "14").unwrap().unwrap();
    app.deliver(app.targets().edit(change), |f, _| Ok(f))
        .unwrap();
    click(&mut app, "apply");
    settle(&mut app, &rx);
    check(&app, "0", "28");
    let saved = export(&mut app);
    assert_eq!(saved, source.replacen("Pencils\t6", "Pencils\t14", 1));
    check(&open(&saved), "0", "28");
    click(&mut app, "undo");
    settle(&mut app, &rx);
    check(&app, "6", "52");
}

#[test]
fn seeded_if_fill_translates_both_branches_without_spending_reads_on_skipped_ranges() {
    let mut table = String::from("1\t=IF(A1<$A$1,SUM(A1:A$512),a1)");
    for n in 2..=512 {
        table.push_str(&format!("\n{n}"));
    }
    let (mut app, rx) = open_with_wake(&table);
    click(&mut app, "B1");
    let shift = Held {
        shift: true,
        ..Held::default()
    };
    app.dispatch(Input::Stroke("End", shift, false), |f, _| Ok(f))
        .unwrap();
    click(&mut app, "fill-down");
    settle(&mut app, &rx);
    assert_eq!(app.host.text("value-B512").as_deref(), Some("512"));
    assert!(export(&mut app).ends_with("512\t=IF(A512<$A$1,SUM(A512:A$512),a512)"));

    let (mut app, rx) = open_with_wake("2\t=if(0,Z1,A1)\t");
    click(&mut app, "B1");
    app.dispatch(Input::Stroke("ArrowRight", shift, false), |f, _| Ok(f))
        .unwrap();
    click(&mut app, "fill-right");
    settle(&mut app, &rx);
    assert_eq!(app.host.text("value-C1").as_deref(), Some("2"));
    assert!(export(&mut app).ends_with("=if(0,AA1,B1)"));
}

#[test]
fn seeded_if_only_reads_the_selected_branch_but_parses_both() {
    let app = open(concat!(
        "5\t0\tlabel\t=IF(A1>B1,7,1/B1)\t=IF(B1,C1,8)\t=IF(1,F1,0)\n",
        "=IF(A1<=5,2*3,A2)\t=IF(1<>1,F1,9)\t=IF(2>=3,0,F1)\t=IF(1,2,3+)\t=IF(0,1)\t=IF(1,0,2,3)\n",
        "=IF(0,AVERAGE(C1:C1),4)\t=IF(1,8,SUM(B3:B3))\t=IF(1,5,Z99)\t=IF(C1,1,2)\t=IF(1<2<3,1,0)\t=IF(1,1/0,0)\n",
        "=if( 1+2*2 = A1 , IF(0,42,-3),0)+8\t=IF(-1,2,3)\t=IF(1,1,IF(0,1/0,C4))\t=IF(0,1,AA1)\t=IF(2<=1,1,0)\t=IF(F1,2,3)"
    ));
    for (address, expected) in [
        ("D1", "7"),
        ("E1", "8"),
        ("F1", "#CYCLE!"),
        ("A2", "6"),
        ("B2", "9"),
        ("C2", "#CYCLE!"),
        ("D2", "#ERROR!"),
        ("E2", "#ERROR!"),
        ("F2", "#ERROR!"),
        ("A3", "4"),
        ("B3", "8"),
        ("C3", "5"),
        ("D3", "#VALUE!"),
        ("E3", "#ERROR!"),
        ("F3", "#DIV/0!"),
        ("A4", "5"),
        ("B4", "2"),
        ("C4", "1"),
        ("D4", "#REF!"),
        ("E4", "0"),
        ("F4", "#CYCLE!"),
    ] {
        assert_eq!(
            app.host.text(&format!("value-{address}")).as_deref(),
            Some(expected),
            "{address}"
        );
    }
}

#[test]
fn seeded_groups_follow_later_rows_and_fill_across_fixed_ranges() {
    let original = include_str!("../../../../apps/sheet/Expenses.tsv").trim_end_matches('\n');
    let input = original.replace(
        "=COUNTIF($A$2:$A$6,D3)\t=SUMIF($A$2:$A$6,D3,$B$2:$B$6)",
        "\t",
    );
    let (mut app, rx) = open_with_wake(&input);
    click(&mut app, "E2");
    for key in ["ArrowRight", "ArrowDown"] {
        let shift = Held {
            shift: true,
            ..Held::default()
        };
        app.dispatch(Input::Stroke(key, shift, false), |f, _| Ok(f))
            .unwrap();
    }
    click(&mut app, "fill-down");
    settle(&mut app, &rx);
    let check = |app: &Display<Table>, travel, fare, food, meals| {
        for (address, expected) in [
            ("E2", travel),
            ("F2", fare),
            ("E3", food),
            ("F3", meals),
            ("E5", "5"),
            ("F5", "37.5"),
        ] {
            assert_eq!(
                app.host.text(&format!("value-{address}")).as_deref(),
                Some(expected),
                "{address}"
            );
        }
    };
    check(&app, "2", "20", "2", "11.5");
    assert_eq!(export(&mut app), original);
    click(&mut app, "A6");
    let (face, shown) = app.input_face().unwrap();
    let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    let edit = draft.replace(0..0, "Food").unwrap().unwrap();
    app.deliver(app.targets().edit(edit), |f, _| Ok(f)).unwrap();
    click(&mut app, "apply");
    settle(&mut app, &rx);
    check(&app, "1", "24", "3", "7.5");
    check(&open(&export(&mut app)), "1", "24", "3", "7.5");
    click(&mut app, "undo");
    settle(&mut app, &rx);
    check(&app, "2", "20", "2", "11.5");
}

#[test]
fn seeded_groups_visit_only_matching_amounts_and_reject_bad_shapes() {
    let app = open(
        "Tea\t4\t=COUNTIF(A1:A3,\"tea\")\t=SUMIF(A1:A3,\"Tea\",B1:B3)\t=COUNTIF(B1:B1,4)\n\
         Rice\t=1/0\t=SUMIF(A1:A3,A2,B1:B3)\t=SUMIF(A1:A3,A1,B1:B2)\t=SUMIF(B1:B1,4)\n\
         TEA\ttip\t=IF(0,SUMIF(Z1:Z3,Z2),9)\t=COUNTIF(A1:A3,D3)\t=COUNTIF(A1:A3,\"T*\")\n\
         A \"B\"\t\t=COUNTIF(A1:A4,\"A \"\"B\"\"\")\t=COUNTIF(A1:A3,\"x)\t=COUNTIF(A1:A3,\"Milk\")",
    );
    for (address, expected) in [
        ("C1", "2"),
        ("D1", "4"),
        ("E1", "1"),
        ("C2", "#DIV/0!"),
        ("D2", "#REF!"),
        ("E2", "4"),
        ("C3", "9"),
        ("D3", "#CYCLE!"),
        ("E3", "#VALUE!"),
        ("C4", "1"),
        ("D4", "#ERROR!"),
        ("E4", "0"),
    ] {
        assert_eq!(
            app.host.text(&format!("value-{address}")).as_deref(),
            Some(expected),
            "{address}"
        );
    }
}

#[test]
fn seeded_groups_fill_keeps_quoted_addresses_and_includes_the_last_row() {
    let label = r#"Gate ""A"" B2"#;
    let formula = format!(r#"=SUMIF(A1:A$1024,"{label}",B1:B$1024)"#);
    let input = format!(
        "Gate \"A\" B2\t5\t{formula}\n{}Gate \"A\" B2\t8",
        "East\t1\n".repeat(1022)
    );
    let (mut app, rx) = open_with_wake(&input);
    click(&mut app, "C1");
    let shift = Held {
        shift: true,
        ..Held::default()
    };
    app.dispatch(Input::Stroke("ArrowDown", shift, false), |f, _| Ok(f))
        .unwrap();
    click(&mut app, "fill-down");
    settle(&mut app, &rx);
    assert_eq!(app.host.text("value-C1").as_deref(), Some("13"));
    assert_eq!(app.host.text("value-C2").as_deref(), Some("8"));
    assert_eq!(
        export(&mut app).lines().nth(1).unwrap(),
        format!("East\t1\t=SUMIF(A2:A$1024,\"{label}\",B2:B$1024)")
    );
}

#[test]
fn seeded_thresholds_include_the_boundary_and_average_only_numeric_amounts() {
    let app = open(
        "-2\t6\t=COUNTIF(A1:A5,\">=-2\")\t=SUMIF(A1:A5,\"<0\",B1:B5)\t=AVERAGEIF(A1:A5,\"<=0\",B1:B5)\n\
         0\t0\t=COUNTIF(A1:A5,\"<>0\")\t=SUMIF(A1:A5,\">.5\")\t=AVERAGEIF(A1:A5,\">=0\")\n\
         1\tlabel\t=COUNTIF(A1:A5,\"=1\")\t=COUNTIF(A1:A5,\"<>\")\t=AVERAGEIF(A1:A5,\">0\",B1:B5)\n\
         tea\t=Z1\t=COUNTIF(A1:A5,\"=>2\")\t=SUMIF(A1:A5,\"<= 1\",B1:B5)\t=AVERAGEIF(A1:A5,\"TEA\",B1:B5)\n\
         \t7\t=IF(0,AVERAGEIF(Z1:Z5,\"<3\"),8)\t=AVERAGEIF(A1:A5,\"\",B1:B5)\t=AVERAGEIF(A1:A5,1,B1:B2)",
    );
    for (address, expected) in [
        ("C1", "3"),
        ("D1", "6"),
        ("E1", "3"),
        ("C2", "2"),
        ("D2", "1"),
        ("E2", "0.5"),
        ("C3", "1"),
        ("D3", "#VALUE!"),
        ("E3", "#DIV/0!"),
        ("C4", "#VALUE!"),
        ("D4", "6"),
        ("E4", "#REF!"),
        ("C5", "8"),
        ("D5", "7"),
        ("E5", "#REF!"),
    ] {
        assert_eq!(
            app.host.text(&format!("value-{address}")).as_deref(),
            Some(expected),
            "{address}"
        );
    }
}

#[test]
fn seeded_thresholds_follow_later_edits_and_survive_fill_undo_and_export() {
    let original = include_str!("../../../../apps/sheet/Tables.tsv").trim_end();
    let input = original.replace("=ROUND(AVERAGEIF($B$2:$B$6,D3,$C$2:$C$6),2)", "");
    let (mut app, rx) = open_with_wake(&input);
    click(&mut app, "F2");
    app.dispatch(
        Input::Stroke(
            "ArrowDown",
            Held {
                shift: true,
                ..Held::default()
            },
            false,
        ),
        |f, _| Ok(f),
    )
    .unwrap();
    click(&mut app, "fill-down");
    settle(&mut app, &rx);
    let check = |app: &Display<Table>, expected: [&str; 6]| {
        for (address, expected) in ["E2", "F2", "E3", "F3", "E4", "F4"]
            .into_iter()
            .zip(expected)
        {
            assert_eq!(
                app.host.text(&format!("value-{address}")).as_deref(),
                Some(expected),
                "{address}"
            );
        }
    };
    let before = ["3", "22", "2", "84", "1", "108"];
    assert_eq!(app.host.text("value-F5").as_deref(), Some("60.67"));
    check(&app, before);
    assert_eq!(export(&mut app), original);
    click(&mut app, "B6");
    let (face, shown) = app.input_face().unwrap();
    let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    let edit = draft.replace(0..0, "5").unwrap().unwrap();
    app.deliver(app.targets().edit(edit), |f, _| Ok(f)).unwrap();
    click(&mut app, "apply");
    settle(&mut app, &rx);
    let after = ["2", "21", "3", "64", "2", "66"];
    assert_eq!(app.host.text("value-F5").as_deref(), Some("51.5"));
    check(&app, after);
    check(&open(&export(&mut app)), after);
    click(&mut app, "undo");
    settle(&mut app, &rx);
    check(&app, before);
    assert_eq!(export(&mut app), original);
}
