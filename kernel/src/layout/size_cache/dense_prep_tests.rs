//! Sublinear layout preparation cost laws and test harness (LLP 1208.000 D5).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::cost_probe::{children, n, style, t, text, view};
use crate::{
    ButtonMeasure, ButtonMeasureRequest, Direction, FieldChrome, FieldChromeRequest, Frame, Kernel,
    MonospaceMeasurer, NodeFlags, NodeType, Offer, Op, PropId, PropValue, StyleId, StyleProps,
    StyleValue, SymbolRequest, TextMeasureRequest, TextMeasurer, TextMetrics, ViewId,
};

pub(super) fn prop(id: ViewId, prop: PropId, value: impl Into<PropValue>) -> Op {
    Op::SetProp {
        id,
        prop,
        value: value.into(),
    }
}

pub(super) fn button_ops(id: ViewId, label_id: ViewId, label: &str) -> Vec<Op> {
    vec![
        Op::CreateView {
            id,
            node_type: NodeType::Control,
        },
        prop(id, PropId::Type, "button"),
        Op::CreateView {
            id: label_id,
            node_type: NodeType::Text,
        },
        prop(label_id, PropId::Text, label),
        children(id, vec![label_id]),
    ]
}

pub(super) fn text_input_ops(id: ViewId, value: &str) -> Vec<Op> {
    vec![
        Op::CreateView {
            id,
            node_type: NodeType::TextInput,
        },
        prop(id, PropId::Value, value),
    ]
}

fn fnv1a_bytes(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Deterministic whole-request digest folding every field and authorship mask of
/// `ButtonMeasureRequest` (LLP 1208.000 D5.2).
pub(super) fn digest_request(req: &ButtonMeasureRequest) -> (f32, f32) {
    let mut h = 0xcbf29ce484222325u64;
    let repr = format!("{req:?}");
    h = fnv1a_bytes(h, repr.as_bytes());
    h = fnv1a_bytes(h, &req.style.root_font_size.to_bits().to_le_bytes());
    if let Some((a, b)) = req.style.neutral_bar_symbol {
        h = fnv1a_bytes(h, &a.to_bits().to_le_bytes());
        h = fnv1a_bytes(h, &b.to_bits().to_le_bytes());
    }
    if let Some(r) = req.style.neutral_tab_root {
        h = fnv1a_bytes(h, &r.to_bits().to_le_bytes());
    }
    if let Some(g) = req.style.image_gap {
        h = fnv1a_bytes(h, &g.to_bits().to_le_bytes());
    }
    let width = 44.0 + ((h & 0x0FFF) as f32) * 0.025;
    let height = 24.0 + (((h >> 12) & 0x0FFF) as f32) * 0.0125;
    (width, height)
}

pub(super) type ButtonSchedule = dyn Fn(&ButtonMeasureRequest, usize) -> Option<ButtonMeasure>;

pub(super) struct DigestMeasurer {
    mono: MonospaceMeasurer,
    pub(super) revision: Rc<Cell<u64>>,
    pub(super) calls: Rc<Cell<usize>>,
    pub(super) captured: Rc<RefCell<Vec<ButtonMeasureRequest>>>,
    pub(super) symbol: Rc<Cell<Option<(f32, f32)>>>,
    schedule: Option<Rc<ButtonSchedule>>,
    native_chrome: bool,
}

impl DigestMeasurer {
    pub(super) fn new() -> Self {
        Self {
            mono: MonospaceMeasurer::default(),
            revision: Rc::new(Cell::new(0)),
            calls: Rc::new(Cell::new(0)),
            captured: Rc::new(RefCell::new(Vec::new())),
            symbol: Rc::new(Cell::new(None)),
            schedule: None,
            native_chrome: true,
        }
    }

    pub(super) fn with_schedule(schedule: Rc<ButtonSchedule>) -> Self {
        let mut m = Self::new();
        m.schedule = Some(schedule);
        m
    }
}

impl TextMeasurer for DigestMeasurer {
    fn measure_revision(&self) -> u64 {
        self.revision.get()
    }

    fn measure(&mut self, request: &TextMeasureRequest<'_>) -> TextMetrics {
        self.mono.measure(request)
    }

    fn symbol_size(&mut self, request: &SymbolRequest<'_>) -> Option<(f32, f32)> {
        self.symbol
            .get()
            .map(|(w, h)| (w + request.font_size * 0.1, h))
    }

    fn field_chrome(&mut self, request: &FieldChromeRequest) -> FieldChrome {
        if !self.native_chrome {
            return FieldChrome::default();
        }
        let extra = if request.font.size > 16.0 { 4.0 } else { 2.0 };
        FieldChrome {
            top: extra,
            right: 6.0,
            bottom: extra,
            left: 6.0,
            minimum_height: 28.0 + extra,
            provisional: false,
        }
    }

    fn button_measure(&mut self, request: &ButtonMeasureRequest) -> Option<ButtonMeasure> {
        let call = self.calls.get();
        self.calls.set(call + 1);
        self.captured.borrow_mut().push(request.clone());
        if let Some(schedule) = &self.schedule {
            return schedule(request, call);
        }
        let (width, height) = digest_request(request);
        Some(ButtonMeasure {
            width,
            height,
            provisional: false,
        })
    }
}

#[derive(Clone)]
pub(super) enum Step {
    Apply(Vec<Op>),
    Intrinsic(ViewId, Option<(f32, f32)>),
    BarSymbols(Vec<(ViewId, f32)>),
    Dialog(ViewId, bool),
    ListMargins(ViewId, Option<[f32; 2]>),
    SessionBand([f32; 4]),
    RootFontSize(f32),
    BoldText(bool),
    Language(String),
    SymbolSize(Option<(f32, f32)>),
    BumpRevision,
}

/// Incremental kernel paired with a full replay log to compare against a fresh
/// from-ops kernel (never `rehydrate` alone).
pub(super) struct FreshOracle {
    pub(super) kernel: Kernel,
    steps: Vec<Step>,
    revision: Rc<Cell<u64>>,
    symbol: Rc<Cell<Option<(f32, f32)>>>,
    schedule: Option<Rc<ButtonSchedule>>,
}

impl FreshOracle {
    pub(super) fn new(schedule: Option<Rc<ButtonSchedule>>) -> Self {
        let m = match &schedule {
            Some(s) => DigestMeasurer::with_schedule(Rc::clone(s)),
            None => DigestMeasurer::new(),
        };
        let revision = Rc::clone(&m.revision);
        let symbol = Rc::clone(&m.symbol);
        Self {
            kernel: Kernel::new(Box::new(m)),
            steps: Vec::new(),
            revision,
            symbol,
            schedule,
        }
    }

    fn run_step_on(
        kernel: &mut Kernel,
        revision: &Cell<u64>,
        symbol: &Cell<Option<(f32, f32)>>,
        step: &Step,
    ) {
        match step {
            Step::Apply(ops) => {
                let next = kernel.epoch() + 1;
                kernel.apply(0, next, ops).unwrap();
            }
            Step::Intrinsic(id, size) => {
                kernel.set_intrinsic_size(*id, *size).unwrap();
            }
            Step::BarSymbols(entries) => {
                let wanted = entries
                    .iter()
                    .filter_map(|&(id, v)| kernel.arena().slot_of(id).map(|s| (s, v)))
                    .collect();
                kernel.replace_bar_symbols(wanted);
            }
            Step::Dialog(id, open) => {
                kernel.measure_dialog(*id, *open);
            }
            Step::ListMargins(id, margins) => {
                kernel.set_list_margins(*id, *margins).unwrap();
            }
            Step::SessionBand(band) => {
                kernel.set_session_band(*band).unwrap();
            }
            Step::RootFontSize(size) => {
                kernel.set_root_font_size(*size).unwrap();
            }
            Step::BoldText(bold) => {
                kernel.set_bold_text(*bold);
            }
            Step::Language(lang) => {
                let next = kernel.epoch() + 1;
                kernel
                    .apply_document(0, next, &[], Some((lang.as_str(), Direction::Ltr)))
                    .unwrap();
            }
            Step::SymbolSize(size) => {
                symbol.set(*size);
            }
            Step::BumpRevision => {
                revision.set(revision.get() + 1);
            }
        }
    }

    pub(super) fn do_step(&mut self, step: Step) {
        Self::run_step_on(&mut self.kernel, &self.revision, &self.symbol, &step);
        self.steps.push(step);
    }

    pub(super) fn apply(&mut self, ops: Vec<Op>) {
        self.do_step(Step::Apply(ops));
    }

    pub(super) fn layout(&mut self, root: ViewId, offer: Offer) {
        self.kernel.compute_layout(root, offer).unwrap();
    }

    pub(super) fn assert_matches_fresh(&mut self, root: ViewId, offer: Offer, label: &str) {
        self.layout(root, offer);
        let fresh_m = match &self.schedule {
            Some(s) => DigestMeasurer::with_schedule(Rc::clone(s)),
            None => DigestMeasurer::new(),
        };
        let fresh_rev = Rc::clone(&fresh_m.revision);
        let fresh_sym = Rc::clone(&fresh_m.symbol);
        let mut fresh = Kernel::on_demand(Box::new(fresh_m));
        for step in &self.steps {
            Self::run_step_on(&mut fresh, &fresh_rev, &fresh_sym, step);
        }
        fresh.compute_layout(root, offer).unwrap();
        assert_kernels_bit_exact(&self.kernel, &fresh, root, label);
    }
}

pub(super) fn assert_kernels_bit_exact(a: &Kernel, b: &Kernel, root: ViewId, label: &str) {
    let mut a_ids: Vec<ViewId> = a
        .arena()
        .iter_live()
        .map(|s| a.arena().local_id(s))
        .collect();
    let mut b_ids: Vec<ViewId> = b
        .arena()
        .iter_live()
        .map(|s| b.arena().local_id(s))
        .collect();
    a_ids.sort_unstable();
    b_ids.sort_unstable();
    assert_eq!(a_ids, b_ids, "{label}: live ids differ");

    // Collect slots reachable from `root`; detached orphans are never laid out by
    // `compute_layout(root)` so their historical arena frames are not cleared.
    let mut reachable = crate::id::IdSet::default();
    if let Some(root_slot) = a.arena().slot_of(root) {
        let mut stack = vec![root_slot];
        while let Some(slot) = stack.pop() {
            if reachable.insert(slot) {
                stack.extend(a.arena().children(slot).iter().copied());
            }
        }
    }

    for id in a_ids {
        let sa = a.arena().slot_of(id).unwrap();
        let sb = b.arena().slot_of(id).unwrap();
        assert_eq!(
            a.button_face_style(id),
            b.button_face_style(id),
            "{label}: button_face_style differs on node {id}"
        );
        if !reachable.contains(&sa) {
            continue;
        }
        assert!(
            a.arena().frame(sa).bits_eq(b.arena().frame(sb)),
            "{label}: frame differs on node {id}: {:?} != {:?}",
            a.arena().frame(sa),
            b.arena().frame(sb)
        );
        let bits = |(w, h): (f32, f32)| (w.to_bits(), h.to_bits());
        assert_eq!(
            bits(a.arena().content(sa)),
            bits(b.arena().content(sb)),
            "{label}: content differs on node {id}"
        );
        assert_eq!(
            (a.arena().flags(sa).0 & NodeFlags::HIDDEN.0) != 0,
            (b.arena().flags(sb).0 & NodeFlags::HIDDEN.0) != 0,
            "{label}: HIDDEN differs on node {id}"
        );
        let fc_bits = |f: Option<Frame>| {
            f.map(|r| {
                (
                    r.x.to_bits(),
                    r.y.to_bits(),
                    r.width.to_bits(),
                    r.height.to_bits(),
                )
            })
        };
        assert_eq!(
            fc_bits(a.arena().field_content_rect(sa)),
            fc_bits(b.arena().field_content_rect(sb)),
            "{label}: field_content_rect differs on node {id}"
        );
        if (a.arena().flags(sa).0 & NodeFlags::HIDDEN.0) == 0 {
            assert_eq!(
                a.arena().button_bases.get(&sa).map(|v| v.map(f32::to_bits)),
                b.arena().button_bases.get(&sb).map(|v| v.map(f32::to_bits)),
                "{label}: button_bases differs on visible node {id}"
            );
        }
    }
    assert_eq!(
        a.tree().provisional_chrome,
        b.tree().provisional_chrome,
        "{label}: provisional_chrome differs"
    );
    assert!(a.layout_flow_matches(b), "{label}: flow results differ");
}

fn build_dense_dashboard(rows: u32) -> (Vec<Op>, ViewId, ViewId, ViewId) {
    let mut ops = vec![
        view(1),
        style(
            1,
            &[
                (StyleId::Display, t("flex")),
                (StyleId::Width, n(1280.0)),
                (StyleId::Height, n(800.0)),
            ],
        ),
        view(2),
        style(
            2,
            &[
                (StyleId::Display, t("flex")),
                (StyleId::FlexDirection, t("column")),
                (StyleId::Width, n(200.0)),
            ],
        ),
        Op::CreateView {
            id: 3,
            node_type: NodeType::Text,
        },
        prop(3, PropId::AccessibilityRole, "heading"),
        prop(3, PropId::AccessibilityHeadingLevel, PropValue::Int(1)),
        prop(3, PropId::Text, "Dashboard"),
    ];
    ops.extend(text_input_ops(4, ""));
    ops.extend(text(5, "Nav 0"));
    ops.push(children(2, vec![3, 4, 5]));
    ops.push(view(6));
    ops.push(style(
        6,
        &[
            (StyleId::Display, t("flex")),
            (StyleId::FlexDirection, t("column")),
            (StyleId::FlexGrow, n(1.0)),
        ],
    ));

    let mut row_ids = Vec::with_capacity(rows as usize);
    let mut first_row = 0;
    let mut first_btn_label = 0;
    for i in 0..rows {
        let base = 100 + i * 5;
        let (row, name, btn, lbl) = (base, base + 1, base + 2, base + 3);
        if i == 0 {
            first_row = row;
            first_btn_label = lbl;
        }
        ops.push(view(row));
        ops.push(style(
            row,
            &[
                (StyleId::Display, t("flex")),
                (StyleId::BackgroundColor, t("#ffffff")),
            ],
        ));
        ops.extend(text(name, &format!("Service #{i}")));
        ops.extend(button_ops(btn, lbl, "-"));
        ops.push(children(row, vec![name, btn]));
        row_ids.push(row);
    }
    ops.push(children(6, row_ids));
    ops.push(children(1, vec![2, 6]));
    ops.push(Op::AttachRoot { id: 1 });
    (ops, first_row, first_btn_label, 5)
}

#[test]
fn cost_laws_noop_paint_unrelated_and_single_button_edit() {
    let offer = Offer::definite(1280.0, 800.0);
    for native in [true, false] {
        for n_rows in [10u32, 1000u32] {
            let (mut k, host_calls) = if native {
                let m = DigestMeasurer::new();
                let c = Rc::clone(&m.calls);
                (Kernel::new(Box::new(m)), Some(c))
            } else {
                (Kernel::with_monospace(), None)
            };
            let (ops, row0, btn0_lbl, nav_text) = build_dense_dashboard(n_rows);
            let row1 = row0 + 5;
            k.apply(0, 1, &ops).unwrap();
            k.compute_layout(1, offer).unwrap();

            // 1. No-op relayout: O(1) across all preparation and publication counters.
            if let Some(c) = &host_calls {
                c.set(0);
            }
            let work_before = k.tree().work.1;
            k.compute_layout(1, offer).unwrap();
            let tree = k.tree();
            assert_eq!(
                tree.probes.button_slots, 0,
                "noop native={native} N={n_rows}"
            );
            assert_eq!(
                tree.probes.button_probes, 0,
                "noop native={native} N={n_rows}"
            );
            assert_eq!(
                tree.probes.button_clears, 0,
                "noop native={native} N={n_rows}"
            );
            assert_eq!(
                tree.probes.button_width_writes, 0,
                "noop native={native} N={n_rows}"
            );
            assert_eq!(
                tree.probes.field_visits, 1,
                "noop native={native} N={n_rows}"
            );
            assert_eq!(
                tree.publication_visits, 0,
                "noop native={native} N={n_rows}"
            );
            assert_eq!(
                tree.work.1 - work_before,
                0,
                "noop native={native} N={n_rows}"
            );
            if let Some(c) = &host_calls {
                assert_eq!(c.get(), 0, "noop host calls native={native} N={n_rows}");
            }

            // 2. Paint-only edit on 2 rows (`background-color`).
            let work_before = k.tree().work.1;
            k.apply(
                0,
                2,
                &[
                    style(row0, &[(StyleId::BackgroundColor, t("#e0e7ff"))]),
                    style(row1, &[(StyleId::BackgroundColor, t("#e0e7ff"))]),
                ],
            )
            .unwrap();
            k.compute_layout(1, offer).unwrap();
            let tree = k.tree();
            assert_eq!(
                tree.probes.button_slots, 0,
                "paint2 native={native} N={n_rows}"
            );
            assert_eq!(
                tree.probes.button_probes, 0,
                "paint2 native={native} N={n_rows}"
            );
            assert_eq!(
                tree.probes.button_clears, 0,
                "paint2 native={native} N={n_rows}"
            );
            assert_eq!(
                tree.publication_visits, 0,
                "paint2 native={native} N={n_rows}"
            );
            assert_eq!(
                tree.work.1 - work_before,
                0,
                "paint2 native={native} N={n_rows}"
            );

            // 3. Paint-only edit on shared table container and root ancestor.
            let work_before = k.tree().work.1;
            k.apply(
                0,
                3,
                &[
                    style(6, &[(StyleId::BackgroundColor, t("#f8fafc"))]),
                    style(1, &[(StyleId::BackgroundColor, t("#f1f5f9"))]),
                ],
            )
            .unwrap();
            k.compute_layout(1, offer).unwrap();
            let tree = k.tree();
            assert_eq!(
                tree.probes.button_slots, 0,
                "paint-ancestor native={native} N={n_rows}"
            );
            assert_eq!(
                tree.probes.button_probes, 0,
                "paint-ancestor native={native} N={n_rows}"
            );
            assert_eq!(
                tree.probes.button_clears, 0,
                "paint-ancestor native={native} N={n_rows}"
            );
            assert_eq!(
                tree.publication_visits, 0,
                "paint-ancestor native={native} N={n_rows}"
            );
            assert_eq!(
                tree.work.1 - work_before,
                0,
                "paint-ancestor native={native} N={n_rows}"
            );

            // 4. Unrelated sibling edit in sidebar.
            k.apply(0, 4, &[prop(nav_text, PropId::Text, "Nav 1")])
                .unwrap();
            k.compute_layout(1, offer).unwrap();
            let tree = k.tree();
            assert_eq!(
                tree.probes.button_slots, 0,
                "unrelated native={native} N={n_rows}"
            );
            assert_eq!(
                tree.probes.button_probes, 0,
                "unrelated native={native} N={n_rows}"
            );
            assert_eq!(
                tree.probes.field_visits, 1,
                "unrelated native={native} N={n_rows}"
            );

            // 5. Single row button label edit: O(1) — exactly 1 slot, 1 probe, O(1) host calls.
            if let Some(c) = &host_calls {
                c.set(0);
            }
            k.apply(0, 5, &[prop(btn0_lbl, PropId::Text, "*")]).unwrap();
            k.compute_layout(1, offer).unwrap();
            let tree = k.tree();
            assert_eq!(
                tree.probes.button_slots, 1,
                "single-btn native={native} N={n_rows}"
            );
            assert_eq!(
                tree.probes.button_probes, 1,
                "single-btn native={native} N={n_rows}"
            );
            if let Some(c) = &host_calls {
                assert!(
                    c.get() >= 1 && c.get() <= 4,
                    "single-btn host calls must be O(1) (got {} at N={n_rows})",
                    c.get()
                );
            }
        }
    }

    // In a block container without percentage geometry, prepare_button's natural probe and
    // Taffy's MaxContent probe share one cached offer: check every distinct offer requested.
    {
        let m = DigestMeasurer::new();
        let calls = Rc::clone(&m.calls);
        let captured = Rc::clone(&m.captured);
        let mut k = Kernel::new(Box::new(m));
        let mut ops = vec![view(1)];
        ops.extend(button_ops(2, 3, "Before"));
        ops.push(children(1, vec![2]));
        ops.push(Op::AttachRoot { id: 1 });
        k.apply(0, 1, &ops).unwrap();
        k.compute_layout(1, Offer::definite(400.0, 200.0)).unwrap();

        calls.set(0);
        captured.borrow_mut().clear();
        k.apply(0, 2, &[prop(3, PropId::Text, "After")]).unwrap();
        k.compute_layout(1, Offer::definite(400.0, 200.0)).unwrap();
        assert_eq!(k.tree().probes.button_slots, 1);
        assert_eq!(k.tree().probes.button_probes, 1);
        let widths: Vec<crate::AxisOffer> = captured.borrow().iter().map(|r| r.width).collect();
        // No offer may ever be probed twice (cache hit between prepare_button and Taffy!).
        for (i, w) in widths.iter().enumerate() {
            assert!(
                !widths[..i].contains(w),
                "duplicate offer probed (cache miss!): {widths:?}"
            );
        }
    }
}

#[test]
fn cost_laws_html_table_append_and_delete() {
    let offer = Offer::definite(800.0, 600.0);
    for native in [true, false] {
        for n_rows in [10u32, 1000u32] {
            let mut k = if native {
                Kernel::new(Box::new(DigestMeasurer::new()))
            } else {
                Kernel::with_monospace()
            };
            let mut ops = vec![
                view(1),
                view(2),
                prop(2, PropId::SemanticTag, "table"),
                view(3),
                prop(3, PropId::SemanticTag, "tbody"),
            ];
            let mut tr_ids = Vec::with_capacity(n_rows as usize);
            for i in 0..n_rows {
                let base = 100 + i * 4;
                let (tr, td, btn, lbl) = (base, base + 1, base + 2, base + 3);
                ops.push(view(tr));
                ops.push(prop(tr, PropId::SemanticTag, "tr"));
                ops.push(view(td));
                ops.push(prop(td, PropId::SemanticTag, "td"));
                ops.extend(button_ops(btn, lbl, &format!("R{i}")));
                ops.push(children(td, vec![btn]));
                ops.push(children(tr, vec![td]));
                tr_ids.push(tr);
            }
            ops.push(children(3, tr_ids.clone()));
            ops.push(children(2, vec![3]));
            ops.push(children(1, vec![2]));
            ops.push(Op::AttachRoot { id: 1 });
            k.apply(0, 1, &ops).unwrap();
            k.compute_layout(1, offer).unwrap();

            // Append 1 row to tbody: O(1) button checks, never O(N_table).
            let extra = 100 + n_rows * 4;
            let (tr, td, btn, lbl) = (extra, extra + 1, extra + 2, extra + 3);
            let mut with_extra = tr_ids.clone();
            with_extra.push(tr);
            let mut append = vec![
                view(tr),
                prop(tr, PropId::SemanticTag, "tr"),
                view(td),
                prop(td, PropId::SemanticTag, "td"),
            ];
            append.extend(button_ops(btn, lbl, "Added"));
            append.push(children(td, vec![btn]));
            append.push(children(tr, vec![td]));
            append.push(children(3, with_extra));
            k.apply(0, 2, &append).unwrap();
            k.compute_layout(1, offer).unwrap();
            assert!(
                k.tree().probes.button_slots <= 1,
                "table append native={native} N={n_rows} checked {} slots",
                k.tree().probes.button_slots
            );

            // Delete that 1 row: O(1) button checks (0).
            k.apply(0, 3, &[children(3, tr_ids), Op::DestroyView { id: tr }])
                .unwrap();
            k.compute_layout(1, offer).unwrap();
            assert!(
                k.tree().probes.button_slots <= 1,
                "table delete native={native} N={n_rows} checked {} slots",
                k.tree().probes.button_slots
            );
        }
    }
}

#[test]
fn cost_laws_field_chrome_churn_and_appearance_none_shrink() {
    let offer = Offer::definite(800.0, 600.0);
    // Case 1: mount 1,000 TextInputs, destroy 999 -> field_chrome.capacity() <= 32.
    {
        let mut k = Kernel::new(Box::new(DigestMeasurer::new()));
        let mut ops = vec![view(1)];
        let ids: Vec<ViewId> = (10..1010).collect();
        for &id in &ids {
            ops.extend(text_input_ops(id, "x"));
        }
        ops.push(children(1, ids.clone()));
        ops.push(Op::AttachRoot { id: 1 });
        k.apply(0, 1, &ops).unwrap();
        k.compute_layout(1, offer).unwrap();

        let mut remove = vec![children(1, vec![ids[0]])];
        for &id in &ids[1..] {
            remove.push(Op::DestroyView { id });
        }
        k.apply(0, 2, &remove).unwrap();
        k.compute_layout(1, offer).unwrap();
        let (_, _, _, field_cap, _) = k.tree().scratch_capacities();
        assert!(
            field_cap <= 32,
            "field_chrome capacity did not shrink after destroy: {field_cap}"
        );
    }

    // Case 2: mount 1,000 TextInputs, set 999 to appearance: none -> field_chrome.capacity() <= 32.
    {
        let mut k = Kernel::new(Box::new(DigestMeasurer::new()));
        let mut ops = vec![view(1)];
        let ids: Vec<ViewId> = (10..1010).collect();
        for &id in &ids {
            ops.extend(text_input_ops(id, "x"));
        }
        ops.push(children(1, ids.clone()));
        ops.push(Op::AttachRoot { id: 1 });
        k.apply(0, 1, &ops).unwrap();
        k.compute_layout(1, offer).unwrap();

        let hide: Vec<Op> = ids[1..]
            .iter()
            .map(|&id| style(id, &[(StyleId::Appearance, t("none"))]))
            .collect();
        k.apply(0, 2, &hide).unwrap();
        k.compute_layout(1, offer).unwrap();
        let (_, _, _, field_cap, _) = k.tree().scratch_capacities();
        assert!(
            field_cap <= 32,
            "field_chrome capacity did not shrink after appearance:none: {field_cap}"
        );

        let mut restore = StyleProps::default();
        restore
            .set_dynamic(StyleId::Appearance, &StyleValue::Text("auto".into()))
            .unwrap();
        restore.written = restore.mask;
        k.apply(
            0,
            3,
            &[Op::SetStyle {
                id: ids[1],
                patch: Box::new(restore),
            }],
        )
        .unwrap();
        k.compute_layout(1, offer).unwrap();
        assert!(k
            .arena()
            .field_content_rect(k.arena().slot_of(ids[1]).unwrap())
            .is_some());
    }
}

#[test]
fn cost_laws_scratch_release_and_multi_root_deferred() {
    let offer = Offer::definite(1280.0, 800.0);
    // Single-root 1,000-row mount releases high-water scratch tables to <= 64.
    {
        let mut k = Kernel::new(Box::new(DigestMeasurer::new()));
        let (ops, _, _, _) = build_dense_dashboard(1000);
        k.apply(0, 1, &ops).unwrap();
        k.compute_layout(1, offer).unwrap();
        let (deferred_cap, abs_cap, btn_cap, _, _) = k.tree().scratch_capacities();
        assert!(
            deferred_cap <= 64 && abs_cap <= 64 && btn_cap <= 64,
            "scratch retained peak capacity: deferred={deferred_cap} abs={abs_cap} btn={btn_cap}"
        );
    }

    // Multi-root pending deferred entries on root2 survive root1's layout intact.
    {
        let mut oracle = FreshOracle::new(None);
        let ops = vec![
            view(1),
            style(
                1,
                &[(StyleId::Width, n(300.0)), (StyleId::Height, n(200.0))],
            ),
            view(2),
            style(
                2,
                &[
                    (StyleId::PositionType, t("absolute")),
                    (StyleId::Left, n(10.0)),
                    (StyleId::Top, n(10.0)),
                    (StyleId::Width, n(50.0)),
                    (StyleId::Height, n(30.0)),
                ],
            ),
            children(1, vec![2]),
            Op::AttachRoot { id: 1 },
            view(10),
            style(
                10,
                &[(StyleId::Width, n(300.0)), (StyleId::Height, n(200.0))],
            ),
            view(11),
            style(
                11,
                &[
                    (StyleId::PositionType, t("absolute")),
                    (StyleId::Left, n(20.0)),
                    (StyleId::Top, n(25.0)),
                    (StyleId::Width, n(60.0)),
                    (StyleId::Height, n(40.0)),
                ],
            ),
            children(10, vec![11]),
            Op::AttachRoot { id: 10 },
        ];
        oracle.apply(ops);
        oracle.layout(1, Offer::definite(300.0, 200.0));
        oracle.layout(10, Offer::definite(300.0, 200.0));

        oracle.apply(vec![style(
            11,
            &[(StyleId::Left, n(75.0)), (StyleId::Width, n(90.0))],
        )]);
        oracle.layout(1, Offer::definite(300.0, 200.0));
        oracle.layout(10, Offer::definite(300.0, 200.0));
        let f11 = oracle.kernel.node(11).unwrap().frame;
        assert_eq!(f11.x, 75.0, "root2 pending deferred entry was lost");
        assert_eq!(f11.width, 90.0, "root2 pending deferred width was lost");
        assert_eq!(f11.y, 25.0);
        assert_eq!(f11.height, 40.0);
    }
}

#[test]
fn cost_laws_button_records_shrink_after_partial_destroy() {
    let offer = Offer::definite(800.0, 600.0);
    let mut k = Kernel::new(Box::new(DigestMeasurer::new()));
    let mut ops = vec![view(1)];
    let mut ids = Vec::with_capacity(1000);
    for i in 0..1000u32 {
        let btn = 10 + i * 2;
        let lbl = btn + 1;
        ops.extend(button_ops(btn, lbl, "B"));
        ids.push(btn);
    }
    ops.push(children(1, ids.clone()));
    ops.push(Op::AttachRoot { id: 1 });
    k.apply(0, 1, &ops).unwrap();
    k.compute_layout(1, offer).unwrap();

    let mut remove = vec![children(1, vec![ids[0]])];
    for &id in &ids[1..] {
        remove.push(Op::DestroyView { id });
    }
    k.apply(0, 2, &remove).unwrap();
    k.compute_layout(1, offer).unwrap();
    let (controls_cap, records_cap) = k.tree().button_storage_capacities();
    assert!(
        controls_cap <= 32 && records_cap <= 32,
        "button storage retained peak capacity: controls={controls_cap} records={records_cap}"
    );
}

#[test]
fn cost_laws_neutral_title_index_visits_and_churn() {
    use crate::style::metrics::Column;
    let offer = Offer::definite(390.0, 800.0);
    let mut k = Kernel::with_monospace();
    let mut ops = vec![
        view(1),
        prop(1, PropId::NavigationKey, "route"),
        view(2),
        prop(2, PropId::SemanticTag, "header"),
        view(3),
    ];
    let mut cards = Vec::with_capacity(1000);
    for i in 0..1000u32 {
        let base = 100 + i * 11;
        ops.push(view(base));
        // View with heading level 1 must be excluded from heading_slots.
        ops.push(view(base + 1));
        ops.push(prop(
            base + 1,
            PropId::AccessibilityHeadingLevel,
            PropValue::Int(1),
        ));
        // h3 Text card title must be excluded from heading_slots.
        ops.push(Op::CreateView {
            id: base + 2,
            node_type: NodeType::Text,
        });
        ops.push(prop(base + 2, PropId::AccessibilityRole, "heading"));
        ops.push(prop(
            base + 2,
            PropId::AccessibilityHeadingLevel,
            PropValue::Int(3),
        ));
        ops.push(prop(base + 2, PropId::Text, format!("Card {i}")));
        let mut kids = vec![base + 1, base + 2];
        for extra in 3..11 {
            ops.push(view(base + extra));
            kids.push(base + extra);
        }
        ops.push(children(base, kids));
        cards.push(base);
    }
    ops.push(children(3, cards));
    // Allocate the route title AFTER 1,000 cards (> 10,000 slots).
    let late = 20_000;
    ops.extend([
        Op::CreateView {
            id: late,
            node_type: NodeType::Text,
        },
        prop(late, PropId::AccessibilityRole, "heading"),
        prop(late, PropId::AccessibilityHeadingLevel, PropValue::Int(2)),
        prop(late, PropId::Text, "Late Title"),
        children(2, vec![late]),
        children(1, vec![2, 3]),
        Op::AttachRoot { id: 1 },
    ]);
    k.apply(0, 1, &ops).unwrap();
    k.compute_layout(1, offer).unwrap();
    assert!(k.live_count() > 10_000);
    assert!(
        k.arena().heading_slots.is_empty(),
        "Views with level 1 and h3 cards must not enter heading_slots"
    );

    let run_neutral_prep = |k: &mut Kernel| {
        let root_slot = k.arena().slot_of(1).unwrap();
        let root_node = k.arena().taffy(root_slot).unwrap();
        let mut mono = MonospaceMeasurer::default();
        let arena = k.arena().clone();
        k.tree_mut()
            .prepare_titles_for_column(
                root_node,
                &arena,
                &mut mono,
                &|s| arena.taffy(s),
                Column::Neutral,
            )
            .unwrap();
    };

    run_neutral_prep(&mut k);
    assert_eq!(k.tree().probes.title_visits, 0);

    // Promote h2 -> h1: exactly 1 indexed slot and 1 visit across > 11,000 live nodes!
    k.apply(
        0,
        2,
        &[prop(
            late,
            PropId::AccessibilityHeadingLevel,
            PropValue::Int(1),
        )],
    )
    .unwrap();
    assert_eq!(k.arena().heading_slots.len(), 1);
    run_neutral_prep(&mut k);
    assert_eq!(k.tree().probes.title_visits, 1);

    // Demote h1 -> h2: leaves heading_slots, visits once to strip neutral_titles, then 0 visits!
    k.apply(
        0,
        3,
        &[prop(
            late,
            PropId::AccessibilityHeadingLevel,
            PropValue::Int(2),
        )],
    )
    .unwrap();
    assert!(k.arena().heading_slots.is_empty());
    run_neutral_prep(&mut k);
    assert_eq!(k.tree().probes.title_visits, 1);
    run_neutral_prep(&mut k);
    assert_eq!(k.tree().probes.title_visits, 0);

    // Churn 200 temporary h1 titles in header, prepare under Neutral, then destroy: both
    // heading_slots and neutral_titles must shrink to <= 32!
    let mut add = Vec::new();
    let mut temp_ids = Vec::with_capacity(200);
    for i in 0..200u32 {
        let id = 30_000 + i;
        add.extend([
            Op::CreateView {
                id,
                node_type: NodeType::Text,
            },
            prop(id, PropId::AccessibilityRole, "heading"),
            prop(id, PropId::AccessibilityHeadingLevel, PropValue::Int(1)),
            prop(id, PropId::Text, "Temp"),
        ]);
        temp_ids.push(id);
    }
    let mut hdr_kids = vec![late];
    hdr_kids.extend_from_slice(&temp_ids);
    add.push(children(2, hdr_kids));
    k.apply(0, 4, &add).unwrap();
    assert_eq!(k.arena().heading_slots.len(), 200);
    run_neutral_prep(&mut k);
    assert_eq!(k.tree().probes.title_visits, 200);

    let mut del = vec![children(2, vec![late])];
    for id in temp_ids {
        del.push(Op::DestroyView { id });
    }
    k.apply(0, 5, &del).unwrap();
    run_neutral_prep(&mut k);
    let (_, _, _, _, title_cap) = k.tree().scratch_capacities();
    assert!(
        k.arena().heading_slots.capacity() <= 32 && title_cap <= 32,
        "heading_slots ({}) or neutral_titles ({title_cap}) retained peak capacity",
        k.arena().heading_slots.capacity()
    );
}
