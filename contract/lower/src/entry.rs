use crate::cx::{LowerCapture, LowerCx, LowerOptions};
use crate::findings::Reading;
use crate::{
    bundled, check_collection_port, lower_with_sites, origin::Origin, theme, warnings,
    CaptureSites, LowerError, Profile, Sites,
};
use contract_analyze::Analysis;
use contract_syntax::progress;
use contract_types::Checked;
use exact_plan::{collection::CollectionPlan, Plan};
use std::path::Path;

/// A checked program to lower. `chrome`, `a11y-merge` and a `var(--token)` that a call passes on
/// rewrite its expanded view, which can take most of a compile's memory.
pub enum Program<'c, 'a> {
    /// The caller reads the view again, so a rewrite takes a copy.
    Kept(&'c Checked<'a>),
    /// Lowering may consume the expansion and its types. The root span and resource
    /// declarations remain for page diagnostics.
    Spent(&'c mut Checked<'a>),
}

impl<'c, 'a> From<&'c Checked<'a>> for Program<'c, 'a> {
    fn from(checked: &'c Checked<'a>) -> Self {
        Self::Kept(checked)
    }
}

impl<'c, 'a> From<&'c mut Checked<'a>> for Program<'c, 'a> {
    fn from(checked: &'c mut Checked<'a>) -> Self {
        Self::Spent(checked)
    }
}

impl<'a> Program<'_, 'a> {
    fn checked(&self) -> &Checked<'a> {
        match self {
            Self::Kept(checked) => checked,
            Self::Spent(checked) => checked,
        }
    }
}

/// Component compilation tier selected by the caller (`LLP 1243.002` §1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ComponentTier {
    /// Full syntactic inlining (behavioral oracle).
    Inline,
    /// Format-6 `COMPONENTS_FORMAT_DIGEST` pure-display compiled-once components
    /// (Slice A1/A2; supported natively by `CoreEngine`, `web/`, and `runner/`).
    #[default]
    Defs,
    /// Format-6 `FRAMES_FORMAT_DIGEST` closed-interface framed components
    /// (Slice B; supported by `CoreEngine` and `web/`, refused by `runner/`).
    Frames,
}

impl ComponentTier {
    /// Whether this tier compiles eligible pure-display components into `component_defs`.
    pub const fn compiles_defs(self) -> bool {
        !matches!(self, Self::Inline)
    }

    /// Whether this tier admits Slice-B `FRAMES_FORMAT_DIGEST` framed component tables.
    pub const fn compiles_frames(self) -> bool {
        matches!(self, Self::Frames)
    }
}

/// Lower a checked file to a plan at an explicit [`ComponentTier`] (`LLP 1243.002` §1).
pub fn lower_at_tier(
    checked: &Checked<'_>,
    _analysis: &Analysis,
    asset_root: Option<&Path>,
    tier: ComponentTier,
) -> Result<Plan, LowerError> {
    check_no_typed_holes(checked.file).map_err(|mut all| all.swap_remove(0))?;
    check_collection_port(checked.file)?;
    lower_for_port_tier(
        checked.into(),
        (asset_root, None),
        CaptureSites::None,
        Profile::Web,
        None,
        None,
        tier,
        LowerOptions::default(),
        None,
    )
    .map(|(plan, _)| plan)
    .map_err(|mut all| all.swap_remove(0))
}

/// Lower a checked file to a plan.
pub fn lower(
    checked: &Checked<'_>,
    analysis: &Analysis,
    asset_root: Option<&Path>,
) -> Result<Plan, LowerError> {
    lower_all(checked, analysis, asset_root, false, Profile::Web, None)
        .map(|(plan, _)| plan)
        .map_err(|mut all| all.swap_remove(0))
}

/// Lower with full inline component expansion (the behavioral oracle, LLP 1191 S4a).
pub fn lower_inline(
    checked: &Checked<'_>,
    analysis: &Analysis,
    asset_root: Option<&Path>,
) -> Result<Plan, LowerError> {
    lower_all_inline(checked, analysis, asset_root, false, Profile::Web, None)
        .map(|(plan, _)| plan)
        .map_err(|mut all| all.swap_remove(0))
}

fn check_no_typed_holes(file: &contract_syntax::File) -> Result<(), Vec<LowerError>> {
    let holes = file.typed_holes();
    if holes.is_empty() {
        return Ok(());
    }
    Err(holes
        .iter()
        .map(|&span| LowerError {
            id: "lower-typed-hole",
            message: "typed hole `?` cannot be lowered into a plan: replace `?` with a concrete expression before release build".into(),
            span,
        })
        .collect())
}

/// Lower, reporting every independent refusal: each element and each of its
/// attributes is lowered whatever its siblings' fate. `capture` selects the source sites to return;
/// `profile` is the surface the plan is for. `warned` collects diagnostics using
/// the same control appearance decisions as the plan.
pub fn lower_all(
    checked: &Checked<'_>,
    _analysis: &Analysis,
    asset_root: Option<&Path>,
    capture: impl Into<CaptureSites>,
    profile: Profile,
    warned: Option<&mut Vec<LowerError>>,
) -> Result<(Plan, Option<Sites>), Vec<LowerError>> {
    check_no_typed_holes(checked.file)?;
    check_collection_port(checked.file).map_err(|error| vec![error])?;
    lower_for_port(
        checked,
        (asset_root, None),
        capture.into(),
        profile,
        warned,
        None,
        true,
    )
}

/// [`lower_all`] with full inline component expansion for targets not yet reading `component_defs`.
pub fn lower_all_inline(
    checked: &Checked<'_>,
    _analysis: &Analysis,
    asset_root: Option<&Path>,
    capture: impl Into<CaptureSites>,
    profile: Profile,
    warned: Option<&mut Vec<LowerError>>,
) -> Result<(Plan, Option<Sites>), Vec<LowerError>> {
    check_no_typed_holes(checked.file)?;
    check_collection_port(checked.file).map_err(|error| vec![error])?;
    lower_for_port(
        checked,
        (asset_root, None),
        capture.into(),
        profile,
        warned,
        None,
        false,
    )
}

/// [`lower_all`] with explicit per-compilation options and optional design-server capture
/// (`LLP 1243.003` D1).
#[allow(clippy::too_many_arguments)]
pub fn lower_all_with_options(
    checked: &Checked<'_>,
    _analysis: &Analysis,
    asset_root: Option<&Path>,
    capture: impl Into<CaptureSites>,
    profile: Profile,
    warned: Option<&mut Vec<LowerError>>,
    tier: ComponentTier,
    options: LowerOptions,
    capture_out: Option<&mut LowerCapture>,
) -> Result<(Plan, Option<Sites>), Vec<LowerError>> {
    check_no_typed_holes(checked.file)?;
    check_collection_port(checked.file).map_err(|error| vec![error])?;
    lower_for_port_tier(
        checked.into(),
        (asset_root, None),
        capture.into(),
        profile,
        warned,
        None,
        tier,
        options,
        capture_out,
    )
}

/// Lower with the app manifest already read by the publication compiler.
#[allow(clippy::too_many_arguments)]
pub fn lower_admitted(
    checked: &Checked<'_>,
    (root, manifest): (&Path, &serde_json::Value),
    capture: CaptureSites,
    profile: Profile,
    port: bool,
    compile_components: bool,
    warned: Option<&mut Vec<LowerError>>,
    finalize_account: Option<&mut dyn FnMut(&mut Plan) -> Result<(), LowerError>>,
) -> Result<(LoweredPlan, Option<Sites>), Vec<LowerError>> {
    let tier = if compile_components {
        ComponentTier::Frames
    } else {
        ComponentTier::Inline
    };
    lower_admitted_with_options(
        checked,
        (Some(root), Some(manifest)),
        capture,
        profile,
        port,
        tier,
        warned,
        finalize_account,
        LowerOptions::default(),
        None,
    )
}

/// [`lower_admitted`] with explicit [`ComponentTier`], [`LowerOptions`], and optional
/// design-server [`LowerCapture`] (`LLP 1243.003` D1).
#[allow(clippy::too_many_arguments)]
pub fn lower_admitted_with_options<'c, 'a: 'c>(
    checked: impl Into<Program<'c, 'a>>,
    assets: (Option<&Path>, Option<&serde_json::Value>),
    capture: CaptureSites,
    profile: Profile,
    port: bool,
    tier: ComponentTier,
    warned: Option<&mut Vec<LowerError>>,
    finalize_account: Option<&mut dyn FnMut(&mut Plan) -> Result<(), LowerError>>,
    options: LowerOptions,
    capture_out: Option<&mut LowerCapture>,
) -> Result<(LoweredPlan, Option<Sites>), Vec<LowerError>> {
    let program = checked.into();
    let file = program.checked().file;
    check_no_typed_holes(file)?;
    if port && !file.collections().is_empty() {
        return lower_admitted_port(
            program,
            assets,
            capture,
            profile,
            tier,
            warned,
            finalize_account,
            options,
            capture_out,
        );
    }
    check_collection_port(file)?;
    lower_for_port_tier(
        program,
        assets,
        capture,
        profile,
        warned,
        None,
        tier,
        options,
        capture_out,
    )
    .map(|(plan, sites)| (LoweredPlan::Ordinary(plan), sites))
}

#[allow(clippy::too_many_arguments)]
fn lower_admitted_port(
    program: Program<'_, '_>,
    assets: (Option<&Path>, Option<&serde_json::Value>),
    capture: CaptureSites,
    profile: Profile,
    tier: ComponentTier,
    warned: Option<&mut Vec<LowerError>>,
    finalize_account: Option<&mut dyn FnMut(&mut Plan) -> Result<(), LowerError>>,
    options: LowerOptions,
    capture_out: Option<&mut LowerCapture>,
) -> Result<(LoweredPlan, Option<Sites>), Vec<LowerError>> {
    let browser = program.checked().file.browser_collections();
    let mut origin = Origin::new(program.checked().file)?;
    if let Some(origin) = origin.as_mut() {
        origin.finalize_account = finalize_account;
    }
    let (plan, sites) = lower_for_port_tier(
        program,
        assets,
        capture,
        profile,
        warned,
        origin.as_mut(),
        tier,
        options,
        capture_out,
    )?;
    let plan = if let Some(mut origin) = origin {
        if browser {
            origin.check_windows()?;
            return Ok((LoweredPlan::Ordinary(plan), sites));
        }
        let (plan, bytes) = origin.encode(plan)?;
        LoweredPlan::Collection(plan, bytes)
    } else {
        LoweredPlan::Ordinary(plan)
    };
    Ok((plan, sites))
}

fn lower_for_port(
    checked: &Checked<'_>,
    assets: (Option<&Path>, Option<&serde_json::Value>),
    capture: CaptureSites,
    profile: Profile,
    warned: Option<&mut Vec<LowerError>>,
    origin: Option<&mut Origin>,
    compile_components: bool,
) -> Result<(Plan, Option<Sites>), Vec<LowerError>> {
    let tier = if compile_components {
        ComponentTier::Frames
    } else {
        ComponentTier::Inline
    };
    lower_for_port_tier(
        checked.into(),
        assets,
        capture,
        profile,
        warned,
        origin,
        tier,
        LowerOptions::default(),
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn lower_for_port_tier(
    program: Program<'_, '_>,
    (asset_root, manifest): (Option<&Path>, Option<&serde_json::Value>),
    capture: CaptureSites,
    profile: Profile,
    warned: Option<&mut Vec<LowerError>>,
    origin: Option<&mut Origin>,
    tier: ComponentTier,
    options: LowerOptions,
    mut capture_out: Option<&mut LowerCapture>,
) -> Result<(Plan, Option<Sites>), Vec<LowerError>> {
    let compile_components = tier.compiles_defs();
    let checked = program.checked();
    let file = checked.file;
    check_no_typed_holes(file)?;
    if capture.is_mapped() && checked.expanded.instances.is_empty() {
        return Err(vec![LowerError {
            id: "lower-source-sites",
            message: "mapped lowering needs source provenance from `check_all(file, true)`".into(),
            span: checked.expanded.root.span,
        }]);
    }
    let mut inline;
    let program = if !compile_components
        && (!checked.expanded.unexpanded.is_empty() || checked.expanded.for_checks())
    {
        inline = check_inline(program, capture)?;
        Program::Spent(&mut inline)
    } else {
        program
    };
    let args = (capture, profile, tier);
    let captured = capture_out.as_deref_mut();
    let none = Default::default();
    let mut program = rewritten(program)?;
    let full = lower_expanded(
        &mut program,
        (asset_root, manifest),
        args,
        warned,
        origin,
        options,
        captured,
        &none,
        None,
    )?;
    let Some(next) = full.pruned else {
        return Ok(full.output.finish());
    };
    let inputs = (asset_root, manifest);
    lower_pruned(
        file,
        next,
        full.output,
        inputs,
        (capture, profile),
        capture_out,
    )
}

/// Lower again without the arms that the full expansion dropped. This is a function of its own, so
/// that the first lowering does not hold the stack of both.
#[inline(never)]
fn lower_pruned<'a>(
    file: &contract_syntax::File,
    mut next: Box<Pruned<'a>>,
    full: Box<Output>,
    (asset_root, manifest): (Option<&Path>, Option<&serde_json::Value>),
    (capture, profile): (CaptureSites, Profile),
    capture_out: Option<&mut LowerCapture>,
) -> Result<(Plan, Option<Sites>), Vec<LowerError>> {
    let none = Default::default();
    // Only the full expansion can supply all diagnostics and their sites.
    loop {
        let Pruned {
            mut checked,
            tier,
            options,
            reuse,
        } = *next;
        let args = (capture, profile, tier);
        let mut own = LowerCapture::default();
        let captured = Some(&mut own);
        let program = rewritten(Program::Spent(&mut checked));
        let lowered = program.and_then(|mut program| {
            let reuse = Some(reuse);
            lower_expanded(
                &mut program,
                (asset_root, manifest),
                args,
                None,
                None,
                options,
                captured,
                &none,
                reuse,
            )
        });
        if file.excess().is_some() {
            return Err(Vec::new());
        }
        let Ok(lowered) = lowered else {
            return Ok(full.finish());
        };
        // With fewer calls left, no body may be worth sharing. Lowering then checked the file
        // inline, with both arms, which can be pruned in turn.
        if let Some(inline) = lowered.pruned {
            next = inline;
            continue;
        }
        // Dropping an arm can make a shared component expand once per call.
        // Compare bytes only if those copies add nodes. A region can cost more than a node.
        let (before, after) = (&full.plan, &lowered.output.plan);
        let compare = after.component_uses.len() < before.component_uses.len()
            && after.nodes.len() > before.nodes.len();
        let (plan, mut sites) = lowered.output.finish();
        if compare || sites.is_some() {
            let (original, original_sites) = full.finish();
            if compare && plan.encode().len() > original.encode().len() {
                return Ok((original, original_sites));
            }
            if let Some(sites) = &mut sites {
                sites.unpruned = original_sites.map(|s| Box::new((original, s)));
            }
        }
        if let Some(captured) = capture_out {
            captured.delays = own.delays;
            if own
                .framing_census
                .as_ref()
                .is_some_and(|c| c.detail.is_some())
            {
                captured.framing_census = own.framing_census;
            }
        }
        return Ok((plan, sites));
    }
}

struct Lowered<'a> {
    output: Box<Output>,
    pruned: Option<Box<Pruned<'a>>>,
}

// Only published plans, mapped originals and candidates compared by size need compact ids.
struct Output {
    plan: Plan,
    sites: Option<Sites>,
    instances: Option<Vec<u32>>,
}

impl Output {
    fn finish(mut self: Box<Self>) -> (Plan, Option<Sites>) {
        if let Some(instances) = self.instances.take() {
            crate::action_bodies::prune(&mut self.plan, self.sites.as_mut(), &instances);
        }
        if let Some(sites) = &mut self.sites {
            crate::action_bodies::event_readers(&mut self.plan, sites);
        }
        crate::sites::compact_strings(&mut self.plan, self.sites.as_mut());
        let Output { plan, sites, .. } = *self;
        (plan, sites)
    }
}

struct Pruned<'a> {
    checked: Checked<'a>,
    tier: ComponentTier,
    options: LowerOptions,
    reuse: Box<Reuse>,
}

struct Reuse {
    styles: crate::cx::StyleValidationCache,
    prepared: Option<crate::components::Prepared>,
}

/// A program whose view has the rewrites that lowering reads.
struct Rewritten<'c, 'a> {
    program: Held<'c, 'a>,
    tokens: crate::var_tokens::FileTokens<'a>,
    /// The `var()` fallbacks that are not read.
    fallbacks: Vec<(contract_syntax::Span, String)>,
    /// What a view expanded later needs too.
    chrome: bool,
    a11y: bool,
}

enum Held<'c, 'a> {
    Program(Program<'c, 'a>),
    Copy(Box<Checked<'a>>),
}

impl<'a> Held<'_, 'a> {
    fn checked(&self) -> &Checked<'a> {
        match self {
            Self::Program(program) => program.checked(),
            Self::Copy(checked) => checked,
        }
    }

    fn input(&mut self) -> Program<'_, 'a> {
        match self {
            Self::Program(Program::Kept(checked)) => Program::Kept(checked),
            Self::Program(Program::Spent(checked)) => Program::Spent(checked),
            Self::Copy(checked) => Program::Spent(checked),
        }
    }

    /// The program, if this compile alone reads its view.
    fn own(&mut self) -> Option<&mut Checked<'a>> {
        match self.input() {
            Program::Kept(_) => None,
            Program::Spent(checked) => Some(checked),
        }
    }
}

fn rewritten<'c, 'a>(program: Program<'c, 'a>) -> Result<Rewritten<'c, 'a>, Vec<LowerError>> {
    let checked = program.checked();
    let file = checked.file;
    let view = || crate::repeats::held(&checked.expanded);
    let mut tokens = crate::var_tokens::FileTokens::new(file);
    let carries = crate::var_tokens::carries(view(), &tokens);
    let chrome = crate::chrome::needs_pass(file);
    let a11y = crate::a11y_merge::needs_pass(view());
    let mut fallbacks = Vec::new();
    let mut held = Held::Program(program);
    if carries || chrome || a11y {
        let _phase = progress::phase("rewrite", || []);
        if held.own().is_none() {
            let checked = held.checked();
            held = Held::Copy(Box::new(Checked {
                file,
                types: checked.types.clone(),
                expanded: checked.expanded.clone(),
            }));
        }
        let checked = held.own().expect("a kept program was copied");
        let view = &mut checked.expanded.root.view;
        if carries {
            fallbacks = crate::var_tokens::carry(view, &mut tokens);
        }
        if chrome {
            crate::chrome::lower_chrome(view, file)?;
        }
        if a11y {
            crate::a11y_merge::lower_a11y_merge(view)?;
        }
    }
    Ok(Rewritten {
        program: held,
        tokens,
        fallbacks,
        chrome,
        a11y,
    })
}

/// Make the rewrites that lowering and the warnings read in an expansion of a program that had
/// them. Returns the `var()` fallbacks that are not read.
pub(crate) fn rewrite(
    checked: &mut Checked<'_>,
) -> Result<Vec<(contract_syntax::Span, String)>, Vec<LowerError>> {
    rewritten(Program::Spent(checked)).map(|rewritten| rewritten.fallbacks)
}

/// Lower with every component in `apart` expanded.
#[allow(clippy::too_many_arguments)]
fn lower_expanded<'a>(
    program: &mut Rewritten<'_, 'a>,
    (asset_root, manifest): (Option<&Path>, Option<&serde_json::Value>),
    (capture, profile, tier): (CaptureSites, Profile, ComponentTier),
    warned: Option<&mut Vec<LowerError>>,
    origin: Option<&mut Origin>,
    options: LowerOptions,
    capture_out: Option<&mut LowerCapture>,
    apart: &std::collections::BTreeSet<String>,
    mut reuse: Option<Box<Reuse>>,
) -> Result<Lowered<'a>, Vec<LowerError>> {
    let compile_components = tier.compiles_defs();
    let Rewritten {
        program: held,
        tokens: var_tokens,
        fallbacks: carried_fallbacks,
        chrome,
        a11y,
    } = &mut *program;
    let (needs_chrome, needs_a11y) = (*chrome, *a11y);
    let checked = held.checked();
    let file = checked.file;
    let full_ex = &checked.expanded;
    let env_census = crate::components_census::env_enabled();
    let mut census = (env_census || options.capture_framing_census)
        .then(|| crate::FramingCensus::new(checked.file));
    if let (Some(census), Some(output)) = (&mut census, &options.costs) {
        census.detail = Some(Box::new(crate::components_costs::Detail::new(output)));
    }
    let mut admit = |checked: &Checked<'_>,
                     expanded: &contract_syntax::Expanded,
                     census: Option<&mut crate::FramingCensus>,
                     apart: &mut std::collections::BTreeSet<String>| {
        let phase = progress::phase("admit", || [("components", checked.file.components.len())]);
        let prepared = crate::components::prepare_with_expanded_tier(
            checked.file,
            &checked.types,
            expanded,
            capture != CaptureSites::Verification,
            tier.compiles_frames(),
            census,
            apart,
            &options,
            reuse.as_mut().and_then(|r| r.prepared.take()),
            #[cfg(test)]
            &mut crate::components::AdmissionWork::default(),
        );
        phase.end(|| [("definitions", prepared.as_ref().map_or(0, |p| p.defs.len()))]);
        prepared
    };
    let mut expands = apart.clone();
    let admits = compile_components && origin.is_none();
    let describes = crate::labelled_by::describes(options.shortcut_platform);
    let hidden = admits
        && crate::native_scene(profile, capture)
        && crate::labelled_by::is_hidden(checked.file, full_ex, describes);
    let whole = hidden
        .then(|| check_inline(Program::Kept(checked), capture).ok())
        .flatten();
    let labelled = whole.is_some();
    let mut selective = if labelled {
        None
    } else if admits {
        admit(checked, full_ex, census.as_mut(), &mut expands)
    } else {
        if let Some(c) = &mut census {
            c.reject_all_unset(if !compile_components {
                "tier-inline"
            } else {
                "collection-origin"
            });
        }
        None
    };
    if checked.file.excess().is_some() {
        return Err(Vec::new());
    }
    // When no definition survives admission, both the declarations and
    // their types must come from the same fully expanded check.
    let used_fallback = selective.is_none() && !full_ex.unexpanded.is_empty();
    // Lowering gives each place its own nodes, and reads the thunks. A definition takes them from
    // its own expansion.
    let places = selective.is_none() && full_ex.for_checks();
    let readmit = expands.len() > apart.len() || labelled || used_fallback && !apart.is_empty();
    let shared = full_ex.shared_calls();
    let shares_fallback = carried_fallbacks.iter().any(|(at, _)| shared.stands(*at));
    let mut fallback = None;
    let (checked, full_ex) = if used_fallback || places {
        let inline = if let Some(whole) = whole {
            whole
        } else {
            let recheck = used_fallback || full_ex.owning_arms;
            // Only another admission can ask us to retry with more calls apart.
            let input = if readmit {
                Program::Kept(held.checked())
            } else {
                held.input()
            };
            if recheck {
                check_inline(input, capture)?
            } else {
                // The error makes the caller keep the full plan.
                pruned(input, capture, false).ok_or_else(Vec::new)?
            }
        };
        let inline = fallback.insert(inline);
        let view = &mut inline.expanded.root.view;
        if !var_tokens.carried_rows().is_empty() {
            let fallbacks = crate::var_tokens::carry_view(view, var_tokens);
            // The warnings read this view, where no call stands for others.
            if shares_fallback {
                *carried_fallbacks = fallbacks;
            }
        }
        if needs_chrome {
            crate::chrome::lower_chrome(view, file)?;
        }
        if needs_a11y {
            crate::a11y_merge::lower_a11y_merge(view)?;
        }
        if let Some(c) = census.as_mut().filter(|_| used_fallback) {
            c.mark_entry_fallback();
        }
        (&*inline, &inline.expanded)
    } else {
        (checked, full_ex)
    };
    // This page has every component expanded, so its admission is that of any other page.
    if readmit {
        selective = admit(checked, full_ex, census.as_mut(), &mut expands);
    }
    if checked.file.excess().is_some() {
        return Err(Vec::new());
    }
    if let Some(prep) = &mut selective {
        if !var_tokens.carried_rows().is_empty() {
            crate::var_tokens::carry_view(&mut prep.expanded.root.view, var_tokens);
        }
        if needs_chrome {
            crate::chrome::lower_chrome(&mut prep.expanded.root.view, checked.file)?;
        }
        if needs_a11y {
            crate::a11y_merge::lower_a11y_merge_with_templates(
                &mut prep.expanded.root.view,
                Some(&prep.a11y_templates),
            )?;
        }
    }
    // Collection origins keep both arms.
    let ordinary = origin.is_none();
    // Removing a call or changing who owns a declaration can make separate copies cheaper.
    let excluded = full_ex.folded_arms
        || full_ex.excluded_calls
        || full_ex.decided_arms
            && selective
                .as_ref()
                .is_none_or(|p| p.has_constant_condition());
    let reusable = !full_ex.too_large && full_ex.decided_arms && full_ex.owning_arms;
    let retry = (ordinary && excluded).then(|| options.clone());
    let undecided =
        |c: &contract_syntax::Component| crate::buttons::undecided(&c.view).next().is_some();
    let refers = crate::labelled_by::has_reference(full_ex, describes);
    let again = (selective.as_ref())
        .filter(|p| {
            let bodies = p.called.iter().skip(1);
            refers || bodies.chain([&p.expanded.root]).any(undecided)
        })
        .map(|_| options.clone());
    if let (Some(census), Some(output)) = (&mut census, &options.costs) {
        census.admission(output, checked.file, full_ex, selective.as_ref())?;
    }
    let mut cx = LowerCx::from_options(options);
    if let Some(previous) = reuse {
        cx.style_cache.replace(previous.styles);
    }
    if let Some(entries) = manifest.and_then(|m| m["live_activities"].as_array()) {
        cx.activity_states = entries
            .iter()
            .filter_map(|entry| {
                Some((
                    entry["kind"].as_str()?.into(),
                    entry["state"].as_str()?.into(),
                ))
            })
            .collect();
    }
    cx.page_language = manifest
        .and_then(|manifest| manifest.get("lang")?.as_str())
        .filter(|lang| !lang.is_empty())
        .map(Into::into);
    // The web trial keeps browser text and control paint (LLP 1172.023.009 D2).
    cx.drawn_controls = cx.named_host != Some("web") && crate::drawn::chosen(manifest);
    let targets = crate::icons::targets(asset_root, manifest);
    if let Some(reads) = &mut cx.reads {
        reads.targets = targets.clone();
    }
    let native = targets.iter().any(|target| target.name != "web");
    let assets = asset_root.filter(|_| !cx.stops_at_retention());
    let assets = assets.map(|root| (root, native));
    let in_files = assets.map(|(root, native)| {
        let view = crate::repeats::held(full_ex);
        bundled::check(view, root, native, cx.reads.as_mut())
    });
    let phase = progress::phase("lower", || {
        [(
            "definitions",
            selective.as_ref().map_or(0, |p| p.defs.len()),
        )]
    });
    let over = || {
        checked
            .file
            .budget()
            .is_some_and(|b| b.sample("lower", full_ex.root.span))
    };
    crate::components_costs::budget_counts(checked.file, full_ex, selective.as_ref());
    if over() {
        return Err(Vec::new());
    }
    let mut text_styles = warnings::TextStyles::new();
    let result = lower_with_sites(
        checked.file,
        &checked.types,
        full_ex,
        var_tokens.carried_rows(),
        (asset_root, targets),
        capture,
        profile,
        warned.as_ref().map(|_| &mut text_styles),
        origin,
        selective.as_ref(),
        &mut cx,
        #[cfg(test)]
        None,
        #[cfg(test)]
        None,
    );
    match &result {
        Ok((plan, _)) => phase.end(|| {
            [
                ("nodes", plan.nodes.len()),
                ("resources", plan.resources.len()),
                ("definitions", plan.component_defs.len()),
                ("component_uses", plan.component_uses.len()),
            ]
        }),
        Err(_) => drop(phase),
    }
    if over() {
        return Err(Vec::new());
    }
    let expand = |o: &LowerOptions| !cx.apart.is_empty() || cx.in_box.len() > o.in_box.len();
    if let Some(mut options) = again.filter(expand) {
        options.in_box.append(&mut cx.in_box);
        cx.apart.extend(apart.iter().cloned());
        let args = (capture, profile, tier);
        return lower_expanded(
            program,
            (asset_root, manifest),
            args,
            warned,
            None,
            options,
            capture_out,
            &cx.apart,
            None,
        );
    }
    if let Some(c) = &mut census {
        if let Ok((ref plan, _)) = result {
            c.finalize(plan, full_ex, selective.as_ref(), used_fallback);
            if env_census {
                crate::components_census::emit_env_report(c);
            }
        }
        if cx.capture_framing_census {
            cx.framing_census = census;
        }
    }
    // Collection envelopes also refer to actions by id outside the ordinary plan.
    let instances = ordinary.then(|| {
        selective
            .as_ref()
            .map_or(&checked.expanded, |p| &p.expanded)
            .action_instances
            .clone()
    });
    let carried = !var_tokens.carried_rows().is_empty();
    let tier = if used_fallback && selective.is_none() {
        ComponentTier::Inline
    } else {
        tier
    };
    // The warnings read the checked view, so a selection that no later compile takes ends here.
    let prepared = selective.filter(|p| {
        !needs_chrome && !needs_a11y && !carried && reusable && retry.is_some() && p.keeps()
    });
    let phase = progress::phase("warnings", || {
        [("kept", prepared.as_ref().map_or(0, |p| p.nodes()))]
    });
    let reading = Reading {
        cx: &cx,
        result: &result,
        text_styles: &text_styles,
        estimates: Default::default(),
        warns: warned.is_some(),
        assets,
        callers: capture != CaptureSites::Verification,
    };
    let mut found = reading.of(checked, in_files.unwrap_or_default(), carried_fallbacks);
    let mut shared = full_ex.shared_calls().clone();
    // If lowering refuses the page, the caller compiles it with these calls apart.
    if result.is_ok() && !found.standing(&shared).is_empty() {
        if let Some(own) = held.own() {
            own.expanded.root.view = Default::default();
        }
        (found, shared) = reading.apart(held.checked(), found, shared);
    }
    cx.unnamed_calls = found.calls;
    if let Some(cap) = capture_out {
        *cap = cx.take_capture();
        cap.shared = Some(shared);
    }
    if let Some(out) = warned {
        out.extend(found.warnings);
    }
    // A retry consumes its expansion in `pruned`. Otherwise the warnings were the last reader.
    if retry.is_none() || fallback.is_some() {
        if let Some(own) = held.own() {
            release(own);
        }
    }
    drop(phase);
    let (plan, mut sites) = finish_lower_result(&cx, result, found.assets, found.view)?;
    if let Some(sites) = &mut sites {
        sites.connect_saved_events(&plan);
    }
    let pruned = retry.and_then(|options| {
        let checked = if let Some(inline) = fallback.as_mut() {
            pruned(Program::Spent(inline), capture, true)
        } else {
            pruned(held.input(), capture, true)
        }?;
        let prepared = prepared.filter(|_| !checked.expanded.too_large);
        Some(Box::new(Pruned {
            checked,
            tier,
            options,
            reuse: Box::new(Reuse {
                styles: cx.style_cache.into_inner(),
                prepared,
            }),
        }))
    });
    // A crossing while the arms were left out gives no second program.
    if file.excess().is_some() {
        return Err(Vec::new());
    }
    Ok(Lowered {
        output: Box::new(Output {
            plan,
            sites,
            instances,
        }),
        pruned,
    })
}

/// The CLI still looks up a page error by the resource's expanded name.
fn release(checked: &mut Checked<'_>) {
    let root = &mut checked.expanded.root;
    let span = root.span;
    let resources = std::mem::take(&mut root.resources);
    checked.expanded = Default::default();
    checked.expanded.root.span = span;
    checked.expanded.root.resources = resources;
    checked.types = Default::default();
}

/// Preserve the checked type of each remaining slot or keep the full plan. With `repeats`,
/// places can share the nodes of a fill.
fn pruned<'a>(
    program: Program<'_, 'a>,
    capture: CaptureSites,
    repeats: bool,
) -> Option<Checked<'a>> {
    use crate::components_frames::Names;
    use std::borrow::Cow;
    use std::mem::take;

    let file = program.checked().file;
    let expand = |full: &contract_syntax::Expanded, types, names: Names| {
        let callers = capture != CaptureSites::Verification;
        let phase = progress::phase("prune", || [("unexpanded", full.unexpanded.len())]);
        let (expanded, errors) =
            contract_syntax::inline::expand_pruned(file, callers, full, repeats);
        phase.end(|| expanded.counts());
        if !errors.is_empty() {
            return None;
        }
        let types = crate::components_frames::project(full, types, &expanded, Some(&names)).ok()?;
        Some(Checked {
            file,
            types: types.into_owned(),
            expanded,
        })
    };
    match program {
        Program::Kept(checked) => expand(
            &checked.expanded,
            Cow::Borrowed(&checked.types),
            Names::default(),
        ),
        Program::Spent(checked) => {
            let names = Names::take(&mut checked.expanded);
            let types = Cow::Owned(take(&mut checked.types));
            let result = expand(&checked.expanded, types, names);
            release(checked);
            result
        }
    }
}

/// A fallback expansion takes its declarations and types from the same check.
fn check_inline<'a>(
    program: Program<'_, 'a>,
    capture: CaptureSites,
) -> Result<Checked<'a>, Vec<LowerError>> {
    let checked = program.checked();
    let file = checked.file;
    let shapes = &checked.types.shapes;
    let style = shapes.style_attr.unwrap_or(crate::tags::style);
    let strings = shapes.strings.clone();
    if let Program::Spent(own) = program {
        release(own);
    }
    contract_types::check_all_expanded(file, capture.is_mapped(), style, strings).map_err(
        |errors| {
            errors
                .into_iter()
                .map(|error| LowerError {
                    id: error.id,
                    message: error.message,
                    span: error.span,
                })
                .collect()
        },
    )
}

fn finish_lower_result(
    cx: &LowerCx,
    result: Result<(Plan, Option<Sites>), Vec<LowerError>>,
    asset_errors: Vec<LowerError>,
    unnamed: Vec<LowerError>,
) -> Result<(Plan, Option<Sites>), Vec<LowerError>> {
    let result = match result {
        Ok(built) if asset_errors.is_empty() && unnamed.is_empty() => Ok(built),
        Ok(_) => Err(Vec::new()),
        Err(errors) => Err(errors),
    }
    .map_err(|errors| {
        crate::error::merge_refusals(asset_errors, errors.into_iter().chain(unnamed).collect())
    });
    result.map_err(|errors| theme::shown_errors(cx, errors))
}
/// The output of compiling for a target with the origin collection port.
#[derive(Debug)]
pub enum LoweredPlan {
    /// Ordinary v6 plan, for a source with no collection declaration.
    Ordinary(Plan),
    /// Validated collection plan and its encoded selected envelope.
    Collection(CollectionPlan, Vec<u8>),
}

/// Lower a checked GUI source for a target with the origin collection port.
pub fn lower_with_collection_port(
    checked: &Checked<'_>,
    analysis: &Analysis,
    asset_root: Option<&Path>,
) -> Result<LoweredPlan, Vec<LowerError>> {
    lower_selected(checked, analysis, asset_root, CaptureSites::None).map(|(plan, _)| plan)
}

/// Lower for the collection port and retain development provenance beside the plan.
/// Call with source sites enabled in the type pass.
pub fn lower_with_collection_port_mapped(
    checked: &Checked<'_>,
    analysis: &Analysis,
    asset_root: Option<&Path>,
) -> Result<(LoweredPlan, Sites), Vec<LowerError>> {
    let capture = CaptureSites::WithOmissions;
    let (plan, sites) =
        lower_with_collection_port_captured(checked, analysis, asset_root, capture)?;
    Ok((plan, sites.expect("mapped lowering produces source sites")))
}

/// Lower for the collection port with `capture` selected as the ordinary entries select it:
/// a mapped compile records the style rows it omits.
pub fn lower_with_collection_port_captured(
    checked: &Checked<'_>,
    analysis: &Analysis,
    asset_root: Option<&Path>,
    capture: CaptureSites,
) -> Result<(LoweredPlan, Option<Sites>), Vec<LowerError>> {
    lower_selected(checked, analysis, asset_root, capture)
}

fn lower_selected(
    checked: &Checked<'_>,
    analysis: &Analysis,
    asset_root: Option<&Path>,
    capture: CaptureSites,
) -> Result<(LoweredPlan, Option<Sites>), Vec<LowerError>> {
    check_no_typed_holes(checked.file)?;
    let Some(mut origin) = Origin::new(checked.file)? else {
        return lower_all(checked, analysis, asset_root, capture, Profile::Web, None)
            .map(|(plan, sites)| (LoweredPlan::Ordinary(plan), sites));
    };
    lower_origin(checked, asset_root, capture, &mut origin)
}

/// Lower a collection target, finalizing an account plan before it is encoded.
pub fn lower_with_collection_port_finalizing_account(
    checked: &Checked<'_>,
    analysis: &Analysis,
    asset_root: Option<&Path>,
    capture: CaptureSites,
    finalize_account: &mut dyn FnMut(&mut Plan) -> Result<(), LowerError>,
) -> Result<(LoweredPlan, Option<Sites>), Vec<LowerError>> {
    check_no_typed_holes(checked.file)?;
    let Some(mut origin) = Origin::new(checked.file)? else {
        return lower_with_collection_port_captured(checked, analysis, asset_root, capture);
    };
    origin.finalize_account = Some(finalize_account);
    lower_origin(checked, asset_root, capture, &mut origin)
}

pub(super) fn lower_origin(
    checked: &Checked<'_>,
    asset_root: Option<&Path>,
    capture: CaptureSites,
    origin: &mut Origin,
) -> Result<(LoweredPlan, Option<Sites>), Vec<LowerError>> {
    let (plan, sites) = lower_for_port(
        checked,
        (asset_root, None),
        capture,
        Profile::Web,
        None,
        Some(origin),
        false,
    )?;
    let (plan, bytes) = origin.encode(plan)?;
    Ok((LoweredPlan::Collection(plan, bytes), sites))
}

#[test]
fn pruning_keeps_a_shared_body_when_its_copies_are_larger() {
    for calls in [1, 3, 32] {
        let tiles = "      Tile(visible=true, forecast=false)\n".repeat(calls);
        let source = format!(
            r#"component App
  view
    column
{tiles}component Tile(visible: bool, forecast: bool)
  state pending = true
  view
    column
      if visible && forecast:
        Forecast()
      else:
        text "Today"
component Forecast
  state width = 12
  view
    column width=width
      text "Later"
"#
        );
        let file = contract_syntax::parse(&source).unwrap();
        let checked = contract_types::check(&file, crate::is_module_tag).unwrap();
        let analysis = contract_analyze::check(&checked).unwrap();
        let plan = lower_at_tier(&checked, &analysis, None, ComponentTier::Frames).unwrap();
        assert_eq!(plan.strings.iter().any(|s| s == "Later"), calls == 32);
        assert_eq!(
            plan.nodes.len(),
            if calls == 32 { 5 } else { 2 * calls + 1 }
        );
    }
}

/// The checks of a large page hold no thunks. Lowering expands the page again and shares the same
/// expressions as from a check that has them.
#[test]
fn a_large_page_is_lowered_with_its_thunks() {
    let calls: String = (0..1_500)
        .map(|i| format!("      Sum(a={i}, b=n)\n"))
        .collect();
    // A component with a `role` reads its place, so no call shares a body.
    let source = format!(
        "component App
  state n = 1
  view
    column
{calls}component Sum(a: number, b: number)
  derive twice = (a + b) * 2
  derive label = `${{twice}} of ${{twice + a}}`
  derive long = `${{label}}: ${{label}}`
  view
    text long role=\"note\" aria-label=label
"
    );
    let file = contract_syntax::parse(&source).unwrap();
    let whole = contract_types::check(&file, crate::tags::style).unwrap();
    let (large, _) = contract_types::check_all_with_holes(&file, false, crate::tags::style, None);
    let large = large.unwrap();
    assert!(!whole.expanded.for_checks() && large.expanded.for_checks());
    let [whole, large] = [whole, large].map(|checked| {
        let analysis = contract_analyze::check(&checked).unwrap();
        lower_at_tier(&checked, &analysis, None, ComponentTier::Frames).unwrap()
    });
    assert!(whole.component_uses.is_empty() && !whole.derives.is_empty());
    assert!(whole.encode() == large.encode());
}

/// A failed inline check must not overlap the previous expansion either.
#[test]
fn inline_check_releases_the_spent_view_before_checking() {
    let file = contract_syntax::parse("component App\n  view\n    text \"ok\"\n").unwrap();
    let invalid = contract_syntax::parse("component App\n  view\n    text missing\n").unwrap();
    let mut checked = contract_types::check(&file, crate::tags::style).unwrap();
    // Force a fresh expansion and make it fail before lowering starts.
    checked.expanded.thunks_left_out = true;
    checked.file = &invalid;
    let lower = |program: Program<'_, '_>| {
        lower_admitted_with_options(
            program,
            (None, None),
            CaptureSites::None,
            Profile::Web,
            false,
            ComponentTier::Frames,
            None,
            None,
            LowerOptions::default(),
            None,
        )
        .err()
        .unwrap()
    };
    let errors = lower(Program::Kept(&checked));
    assert!(!errors.is_empty());
    assert!(!checked.expanded.root.view.is_empty());
    assert_eq!(lower(Program::Spent(&mut checked)), errors);
    assert!(checked.expanded.root.view.is_empty());
}

#[test]
fn a_program_that_is_spent_is_rewritten_where_it_is() {
    let source = |last: &str| {
        format!(
            r##"theme
  ink = "#123456"
source load() -> string
  url "https://example.org/item"
component App
  resource item = load() as shape string
  state open = true
  view
    column
      row a11y-merge=true
        text "one"
        text "two"
      Ink(ink="var(--ink)")
{last}component Ink(ink: string)
  state active = true
  action toggle
    active = !active
  view
    text "three" color=ink
"##
        )
    };
    // A branch that a constant decides makes the compiler expand the view once more.
    let pruned = source("      Once(a=true)\n        text \"four\"\n")
        + "component Once(a: bool)\n  slot\n  view\n    column\n      if a:\n        children\n      else:\n        children\n";
    for source in [source(""), pruned] {
        let file = contract_syntax::parse(&source).unwrap();
        let mut checked = contract_types::check(&file, crate::tags::style).unwrap();
        let lower = |program: Program<'_, '_>| {
            let mut warned = Vec::new();
            let (plan, _) = lower_admitted_with_options(
                program,
                (None, None),
                CaptureSites::None,
                Profile::Web,
                false,
                ComponentTier::Frames,
                Some(&mut warned),
                None,
                LowerOptions::default(),
                None,
            )
            .unwrap();
            let LoweredPlan::Ordinary(plan) = plan else {
                unreachable!("the app has no collection");
            };
            (plan.encode(), warned)
        };
        let before = checked.expanded.clone();
        assert!(!before.root.actions.is_empty());
        let kept = lower(Program::from(&checked));
        assert!(checked.expanded == before);

        let mut copy = contract_types::check(&file, crate::tags::style).unwrap();
        let view = copy.expanded.root.view.as_ptr();
        let rewritten = rewritten(Program::Spent(&mut copy)).unwrap();
        let after = &rewritten.program.checked().expanded.root.view;
        assert_eq!(after.as_ptr(), view);
        assert!(!crate::a11y_merge::needs_pass(contract_syntax::Node::walk(
            after
        )));

        assert_eq!(lower(Program::from(&mut checked)), kept);
        assert!(checked.expanded.root.view.is_empty());
        assert_eq!(checked.expanded.root.span, before.root.span);
        assert_eq!(checked.expanded.root.resources, before.root.resources);
        assert!(checked.expanded.root.actions.is_empty());
        assert!(checked.expanded.root.states.is_empty());
        assert!(checked.types.components.is_empty());
    }
}

#[test]
fn pruning_reuses_the_type_table_when_an_action_moves() {
    use contract_types::Ty;

    let file = contract_syntax::parse(
        r#"component App
  view
    Choice(on=false)
component Choice(on: bool)
  view
    column
      if on:
        Count()
      else:
        Label()
component Count
  state n = 0
  action set(v: number)
    n = v
  view
    text `${n}`
component Label
  state name = ""
  action rename(v: string)
    name = v
  view
    text name
"#,
    )
    .unwrap();
    let mut checked = contract_types::check(&file, crate::tags::style).unwrap();
    let mut full = checked.expanded.clone();
    assert_eq!(full.owners.len(), 2);
    assert!(!full.region_instances.is_empty());
    let _names = crate::components_frames::Names::take(&mut full);
    assert_eq!(full.owners.capacity(), 0);
    assert!(full.region_instances.is_empty());
    assert_eq!(full.state_instances, checked.expanded.state_instances);
    assert_eq!(full.action_instances, checked.expanded.action_instances);
    let table = checked.types.components.as_ptr();
    assert_eq!(checked.types.components[0].actions.len(), 2);
    let next = pruned(Program::Spent(&mut checked), CaptureSites::None, true).unwrap();
    assert_eq!(next.types.components[0].slots, [Ty::String]);
    assert_eq!(next.types.components[0].actions, [vec![Ty::String]]);
    assert_eq!(next.types.components.as_ptr(), table);
}

#[test]
fn rewrites_leave_unaffected_children_on_the_checked_view() {
    use contract_syntax::{inline::expand_selective_sites, Node};
    let file = contract_syntax::parse(
        r##"theme
  ink = "#123456"
routes nav:
  start "/" Start
  home "/home" Home
component App:
  view:
    main:
      outlet
component Start:
  view:
    text "Start"
component Home:
  chrome:
    title = "Home"
  view:
    column:
      row:
        text "Keep"
      row a11y-merge=true:
        text "one"
        text "two"
      Ink(ink="var(--ink)")
      Badge()
      Badge()
component Ink(ink: string):
  view:
    text "three" color=ink
component Badge:
  view:
    column:
      text "Badge"
"##,
    )
    .unwrap();
    let mut app = contract_types::check(&file, crate::tags::style).unwrap();
    let rewritten = rewritten(Program::Spent(&mut app)).unwrap();
    let checked = &rewritten.program.checked().expanded;
    let keep = ["Badge".into()].into();
    let (mut selected, _, errors) = expand_selective_sites(&file, &keep, None, true, checked);
    assert!(errors.is_empty(), "{errors:?}");
    let row = |nodes: &[Node]| {
        Node::walk(nodes)
            .find_map(|node| match node {
                Node::Element { tag, children, .. } if tag == "row" => Some(children.as_ptr()),
                _ => None,
            })
            .unwrap()
    };
    let has_head = |nodes: &[Node]| {
        Node::walk(nodes).any(|n| matches!(n, Node::Element { tag, .. } if tag == "head"))
    };
    assert!(has_head(&checked.root.view));
    let original = row(&checked.root.view);
    let view = &mut selected.root.view;
    assert_eq!(row(view), original);
    assert!(!rewritten.tokens.carried_rows().is_empty());
    crate::var_tokens::carry_view(view, &rewritten.tokens);
    assert!(!crate::var_tokens::carries(
        Node::walk(view),
        &rewritten.tokens
    ));
    assert_eq!(row(view), original, "var");
    crate::chrome::lower_chrome(view, &file).unwrap();
    assert!(has_head(view));
    assert_eq!(row(view), original, "chrome");
    crate::a11y_merge::lower_a11y_merge(view).unwrap();
    assert!(!crate::a11y_merge::needs_pass(Node::walk(view)));
    assert_eq!(row(view), original, "a11y");
}
