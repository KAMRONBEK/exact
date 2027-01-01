//! `share`, and the script that hands a link, a text or a file to the browser.
use crate::plan::Plan;
use crate::routes::select_template;
use exact_plan::{bytecode::Instruction, Opcode, SHARE_SEND};

/// Whether `op` hands a `share` to a mutation, which takes its outcome.
pub(crate) fn sent(plan: &Plan, op: &Instruction) -> bool {
    op.op == Opcode::Send && plan.str(exact_plan::StrId(op.args[1] as u32)) == SHARE_SEND
}

/// Whether an action can run `showFile` on the web.
pub(crate) fn shows_file(plan: &Plan) -> bool {
    let mut shows = false;
    crate::active::visit(plan, crate::commands::command_roots(plan), |ops, _| {
        shows |= ops.iter().enumerate().any(|(at, op)| {
            op.op == Opcode::Command
                && plan.str(exact_plan::StrId(op.args[0] as u32)) == "showFile"
                && !exact_plan_analysis::page::skips_command(plan, ops, at, "web")
        });
    });
    shows
}

/// Whether an action can run `share` with `files=` on the web.
pub(crate) fn shares_files(plan: &Plan) -> bool {
    let mut shares = false;
    crate::active::visit(plan, crate::commands::command_roots(plan), |ops, _| {
        shares |= exact_plan_analysis::arguments::shares_files(plan, ops, "web");
    });
    shares
}

pub(crate) fn share(plan: &Plan, args: &[String]) -> Result<String, String> {
    let data = data(plan, args)?;
    Ok(format!(
        "browserCommands.push([outbound,['share',{data}]]);"
    ))
}

pub(crate) fn picture_refusal(file: &str) -> String {
    format!(
        "The web cannot share `{file}`, a picture of an element. Share one only where the \
         `canSharePictures` field of `exactPage()` is true. It is false on the web."
    )
}

/// What a page passes on of the arguments of `share`.
pub(crate) fn data(plan: &Plan, args: &[String]) -> Result<String, String> {
    match args {
        // The Web Share API has no HTML. Its receivers get the text.
        [title, text, url, files] | [title, text, url, files, _] if files == "null" => {
            Ok(format!("{title},{text},{url}"))
        }
        [title, text, url, files] | [title, text, url, files, _]
            if plan.facts.modules.shares_files =>
        {
            Ok(format!("{title},{text},{url},{files}"))
        }
        [_, _, _, _, _, _] => {
            Err("The share sheet of a browser takes no `preview=`. Remove it.".into())
        }
        _ => Err(
            "Web share gets its files from the app. Add `\"modules\": [\"app-sources\"]` to \
                 app.json and export `shareFiles(paths)` from app.ts, which returns a `File` for \
                 each path."
                .into(),
        ),
    }
}

pub(crate) fn show_file(plan: &Plan, path: &str, title: &str) -> Result<String, String> {
    if !plan.facts.modules.shows_file {
        return Err(
            "Web showFile gets the file from the app. Add `\"modules\": [\"app-sources\"]` to \
             app.json and export `shareFiles(paths)` from app.ts, which returns a `File` for \
             each path."
                .into(),
        );
    }
    Ok(format!(
        "browserCommands.push([showFile,[{path},{title}]]);"
    ))
}

/// Puts in the check that each address passes before the browser gets it.
fn with_address(script: &str) -> String {
    script.replace("/*address*/\n", include_str!("web-address.js"))
}

pub(crate) fn script(plan: &Plan) -> String {
    let modules = &plan.facts.modules;
    let mut files = String::new();
    if modules.shares_files || modules.shows_file {
        let source = include_str!("app-files.js");
        let client = plan.facts.app_module.client.is_some();
        let source = select_template(source, "client", client);
        files += &select_template(&source, "login", modules.account_sources);
    }
    if modules.shows_file {
        files += include_str!("show-file.js");
    }
    let selection = crate::commands::selected(plan);
    if selection.open_here {
        let source = with_address(include_str!("open-here.js"));
        let source = select_template(&source, "answer", selection.open_here_answer);
        let source = select_template(&source, "routed", plan.router.is_some());
        files += &crate::events::compact_script(&source);
    }
    let sends = crate::commands::sends_share(plan);
    if !selection.outbound && !sends {
        return files;
    }
    let outbound = with_address(include_str!("outbound.js"));
    let script = select_template(&outbound, "files", modules.shares_files);
    let account = crate::admission::auth::declared(plan);
    let script = select_template(&script, "account", account);
    let start = "new Promise((done,refuse)=>outbound(['share',...share],refuse,done))";
    let answer = crate::test_hooks::source_call(plan, "'@share'", "share", start, "entry");
    files + &select_template(&script, "send", sends).replace(start, &answer)
}

#[cfg(test)]
#[path = "outbound_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "open_here_tests.rs"]
mod open_here_tests;
