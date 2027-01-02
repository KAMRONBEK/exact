//! Constructors for the solver sets selected by the link generator.
use super::*;

/// Only a plan that can lay out a column needs to resume one.
#[derive(Clone, Copy)]
pub enum FlexMode {
    Off,
    Rows,
    Full,
}

impl FlexMode {
    const fn factory(self, tier2: bool) -> Option<SolverFactory> {
        use exact_layout_flex::*;
        match (self, tier2) {
            (Self::Off, _) => None,
            (Self::Rows, false) => Some(measured_row_factory),
            (Self::Rows, true) => Some(row_factory),
            (Self::Full, false) => Some(measured_flex_factory),
            (Self::Full, true) => Some(flex_factory),
        }
    }
}

fn registry<const TIER2: bool, const GRID: bool>(flex: Option<SolverFactory>) -> SolverRegistry {
    let mut reg = SolverRegistry::new(if TIER2 {
        exact_layout_block::block_factory
    } else {
        exact_layout_block::block_factory_with_measured_leaves
    });
    if let Some(factory) = flex {
        reg.flex = factory;
    }
    if GRID {
        if TIER2 {
            table::register_inline_grid_and_table(&mut reg);
        } else {
            table::register_grid_and_table(&mut reg);
        }
    }
    reg.register_measured_leaves();
    reg
}

fn measured<const GRID: bool>(flex: Option<SolverFactory>) -> CoreLayoutDriver {
    CoreLayoutDriver::new(registry::<false, GRID>(flex))
}

/// An inline flex box participates in a line even when the host measures all text.
pub fn driver_inline_flex<const COLUMNS: bool, const GRID: bool>() -> Box<dyn LayoutDriver> {
    Box::new(inspectable_inline_driver::<COLUMNS, GRID>())
}

/// `driver_inline_flex` as its concrete type for inspecting driver tables.
pub fn inspectable_inline_driver<const COLUMNS: bool, const GRID: bool>() -> CoreLayoutDriver {
    let flex = if COLUMNS {
        FlexMode::Full
    } else {
        FlexMode::Rows
    };
    let mut reg = registry::<true, GRID>(flex.factory(true));
    reg.block = |_, kind| {
        Ok(Box::new(
            exact_layout_block::BlockFrame::new(kind).with_block_alignment(),
        ))
    };
    // Only the line strut needs metrics here. The host measures the words inside each box.
    let mut driver = CoreLayoutDriver::new(reg);
    driver
        .job
        .set_shaper(Some(Box::new(DeterministicShaper::default())));
    driver
}

/// Resolve the solver's margins after viewport units, host insets and CSS math have settled.
pub fn root_margins(
    driver: &dyn LayoutDriver,
    id: SlotId,
    basis: i32,
) -> Result<[i32; 4], CoreFault> {
    let driver = driver as &dyn core::any::Any;
    let layout = driver
        .downcast_ref::<CoreLayoutDriver>()
        .ok_or(CoreFault::InvalidPlan)?;
    let (job, key) = layout.solver_box(id).ok_or(CoreFault::StaleSlot)?;
    let tree = job.tree();
    let style = tree.style(key);
    if style.display == Display::None {
        return Ok([0; 4]);
    }
    let bases = [Some(LayoutUnit::from_raw(basis)); 4];
    let edges = resolve_lengths(style.margin, bases, tree.calc_table())
        .map_err(|_| CoreFault::OutOfBounds)?;
    Ok(edges.map(|side| side.unwrap_or_default().raw()))
}

/// Refresh native measurements even where the text and its proposed width stayed the same.
pub fn refresh_fonts(driver: &mut dyn LayoutDriver) -> Result<(), CoreFault> {
    let driver = driver as &mut dyn core::any::Any;
    let layout = driver
        .downcast_mut::<CoreLayoutDriver>()
        .ok_or(CoreFault::InvalidPlan)?;
    layout.refresh_text_leaves::<true>();
    layout.restyle_lines();
    Ok(())
}

/// Invalidate only the offers that depended on a changed platform trait.
#[cfg(exact_native_measure)]
pub fn refresh_native_views(driver: &mut dyn LayoutDriver) -> Result<(), CoreFault> {
    let layout = (driver as &mut dyn core::any::Any)
        .downcast_mut::<CoreLayoutDriver>()
        .ok_or(CoreFault::InvalidPlan)?;
    let dirty: alloc::vec::Vec<_> = {
        let source = layout.measurer.borrow();
        let measure = source
            .native_measure
            .as_ref()
            .ok_or(CoreFault::InvalidPlan)?;
        let destination = measure.destination.borrow();
        let host = destination.as_ref().ok_or(CoreFault::InvalidPlan)?;
        layout
            .nodes
            .iter()
            .filter_map(|(_, meta)| {
                if meta.kind != LayoutKind::NativeView {
                    return None;
                }
                let key = meta.key?;
                let id = *layout.key_to_slot.find(&key)?;
                host.changed(id).then_some((id, key))
            })
            .collect()
    };
    for (id, key) in dirty {
        layout.refresh_leaf(id, key);
    }
    Ok(())
}

/// The full solver set as its concrete type for inspecting driver tables.
pub fn inspectable_driver() -> CoreLayoutDriver {
    measured::<true>(FlexMode::Full.factory(false))
}

// The generator needs names only. A table of function pointers would retain every solver.
macro_rules! drivers {
    ($(($flex:ident, $grid:literal, $buttons:literal) => $plain:ident, $inline:ident;)*) => {
        $(
            pub fn $plain() -> Box<dyn LayoutDriver> {
                let flex = const { FlexMode::$flex.factory(false) };
                Box::new(measured::<$grid>(flex))
            }

            pub fn $inline() -> Box<dyn LayoutDriver> {
                let flex = const { FlexMode::$flex.factory(true) };
                let reg = registry::<true, $grid>(flex);
                inline::finish_tier2(reg)
            }
        )*

        pub fn solver_link(flex: FlexMode, grid: bool, buttons: bool, tier2: bool) -> &'static str {
            match (flex, grid, buttons) {
                $((FlexMode::$flex, $grid, $buttons) => if tier2 {
                    concat!("Some(exact_core_layout::", stringify!($inline), ")")
                } else {
                    concat!("Some(exact_core_layout::", stringify!($plain), ")")
                },)*
            }
        }
    };
}

drivers! {
    (Off, false, false) => driver_block_without_inline, driver_block_tier2;
    (Rows, false, false) => driver_rows_without_inline, driver_rows_tier2;
    (Full, false, false) => driver_flex_without_inline, driver_flex_tier2;
    (Off, true, false) => driver_grid_without_inline, driver_grid_tier2;
    (Rows, true, false) => driver_grid_rows_without_inline, driver_grid_rows_tier2;
    (Full, true, false) => driver_grid_flex_without_inline, driver_grid_flex_tier2;
    (Off, false, true) => driver_block_buttons_without_inline, driver_block_buttons_tier2;
    (Rows, false, true) => driver_rows_buttons_without_inline, driver_rows_buttons_tier2;
    (Full, false, true) => driver_flex_buttons_without_inline, driver_flex_buttons_tier2;
    (Off, true, true) => driver_grid_buttons_without_inline, driver_grid_buttons_tier2;
    (Rows, true, true) => driver_grid_rows_buttons_without_inline, driver_grid_rows_buttons_tier2;
    (Full, true, true) => driver_all_without_inline, driver_all_tier2;
}

#[test]
fn fixed_reader_layout_edits() {
    let mut driver = driver_block_without_inline();
    let id = SlotId::initial(0);
    let style = ComputedStyle::default();
    let space = Some(Constraints::new(6400, 6400));
    driver.begin();
    driver
        .mount(id, None, LayoutKind::Container, &style, "", space)
        .unwrap();
    if !cfg!(exact_grid_solver) {
        let invalid = Err(CoreFault::InvalidPlan);
        assert_eq!(driver.set_kind(id, LayoutKind::Table), invalid);
        assert_eq!(driver.set_table_span(id, true, Some(2)), invalid);
    }
    let child = SlotId::initial(1);
    let dialog = driver.mount(child, Some(id), LayoutKind::Dialog, &style, "", None);
    let aside = driver.set_aside(id, true);
    if OUT_OF_FLOW {
        assert_eq!(dialog, Ok(true));
        assert_eq!(aside, Ok(()));
    } else {
        let missing = CoreFault::LayoutRefused(LayoutRefusalKey::UnlinkedSolver);
        assert_eq!(dialog, Err(missing));
        assert_eq!(aside, Err(missing));
    }
    driver.set_aside(id, false).unwrap();
    if !cfg!(exact_pane_queries) {
        use exact_core::style_ir::StyleValue;
        for inset in [
            StyleValue::ControllerPadding(64, 0),
            StyleValue::ReadableInset(64),
        ] {
            let mut style = ComputedStyle::default();
            style.padding[1] = inset;
            assert_eq!(
                driver.mount(
                    SlotId::initial(2),
                    Some(id),
                    LayoutKind::Container,
                    &style,
                    "",
                    None
                ),
                Err(CoreFault::MalformedStyle)
            );
        }
    }
}

#[test]
fn fixed_reader_positioned_child() {
    for display in [Display::Block, Display::Flex] {
        let mut tree = SimpleTree::default();
        let mut parent = BoxStyle::default();
        parent.display = display;
        let root = tree.insert(None, parent);
        let mut child = BoxStyle::default();
        child.position = Position::Absolute;
        tree.insert(Some(root), child);
        let solvers = registry::<false, false>(Some(exact_layout_flex::general_flex_factory));
        let mut job = LayoutReleases::default().into_job(1, 1, tree, solvers);
        job.start(root, ConstraintSpace::default(), display.child_solver())
            .unwrap();
        let result = job.step(&mut Budget::new(u32::MAX));
        match result {
            Poll::Done(_) => assert!(OUT_OF_FLOW, "{display:?} accepted an absolute child"),
            Poll::Refused(LayoutRefusal::UnlinkedSolver("position")) => assert!(!OUT_OF_FLOW),
            other => panic!("{display:?}: {other:?}"),
        }
    }
}
