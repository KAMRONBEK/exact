//! The ways to start a window: a plan, a loose preview, a product with its provider, or a picker.
use super::*;

pub fn run(plan: Plan) -> Result<(), String> {
    run_program(Program::admit(plan, "/")?)
}

pub fn run_program(program: Program) -> Result<(), String> {
    launch(product(program, ()))
}

/// Launch a loose plan. It can show one input when the `fields` feature is on.
pub fn run_preview(bytes: &[u8], url: &str) -> Result<(), String> {
    let program = Program::preview(bytes, url)?;
    #[cfg(feature = "fields")]
    if crate::preview::has_input(program.app().plan()) {
        return launch(product(program, crate::Preview));
    }
    run_program(program)
}

/// Launch the plan built into a product with the provider for this window.
pub fn run_with_calls<C: crate::Sources>(plan: Plan, calls: C) -> Result<(), String> {
    let program = Program::checked(plan, "/", &calls)?;
    launch(product(program, calls))
}

/// Launch a packaged app at one of its routes in a window of its own size.
#[cfg(feature = "shell")]
pub fn run_app<C: crate::Sources>(
    plan: Plan,
    url: &str,
    calls: C,
    shell: shell::Shell,
) -> Result<(), String> {
    let program = Program::checked(plan, url, &calls)?;
    let mut app = product(program, calls);
    app.shell = Some(shell);
    launch(app)
}

pub(super) fn product<C: crate::Sources>(program: Program, calls: C) -> App<C> {
    #[cfg(feature = "storage")]
    program.prepare_kept(&calls);
    #[cfg(feature = "directwrite")]
    let program = program.with_directwrite();
    App {
        program,
        calls,
        animation: None,
        #[cfg(feature = "picker-result")]
        choice: None,
        #[cfg(feature = "shell")]
        shell: None,
        #[cfg(feature = "app-windows")]
        seat: None,
    }
}

/// A trusted picker sets an initially empty root string and calls close()
/// in its accept action. The caller must validate the returned identifier
/// against this window's choices. Dismissing the window returns no choice.
#[cfg(feature = "picker-result")]
pub fn run_picker<C: crate::Sources>(
    plan: Plan,
    calls: C,
    slot: &'static str,
) -> Result<Option<String>, String> {
    let mut app = product(Program::checked(plan, "/", &calls)?, calls);
    let (tx, rx) = mpsc::sync_channel(1);
    app.choice = Some((slot, tx));
    launch(app)?;
    Ok(rx.try_recv().ok())
}

#[cfg(feature = "quads")]
pub fn run_animated(plan: Plan, animation: Animation) -> Result<(), String> {
    let mut app = product(Program::admit(plan, "/")?, ());
    app.animation = Some(animation);
    launch(app)
}
