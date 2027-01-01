use super::*;

pub(crate) fn lower(
    plan: &Plan,
    name: &str,
    args: &[String],
    handler: Option<&HandlerSite>,
    author: Option<usize>,
    callback: bool,
) -> Result<String, String> {
    if name == "setSelectionRange" && args.len() == 5 {
        return Err("Remove `affinity` from `setSelectionRange`. Only iOS and macOS can choose a line at a soft wrap.".into());
    }
    if name == "setScheme" {
        let [value] = args else {
            return Err("setScheme needs light, dark or system".into());
        };
        return Ok(format!("chooseScheme({value});"));
    }
    if name == "setLocale" {
        let [tag] = args else {
            return Err("setLocale needs one language tag".into());
        };
        return Ok(format!("setLocale({tag});"));
    }
    // The store before it takes the key away (`web_persist::forget`).
    if name == exact_plan::FORGET {
        return Ok(String::new());
    }
    if name == "setMode" {
        let [axis, value] = args else {
            return Err("setMode needs an axis and a value".into());
        };
        return Ok(crate::window_mode::setter(plan, axis, value));
    }
    if name == "openWindow" {
        return match args {
            [url] => Ok(format!("routeOpenWindow({url});")),
            [url, reuse] => Ok(format!("routeOpenWindow({url},{reuse});")),
            _ => Err("openWindow needs a url and optional reuse flag".into()),
        };
    }
    if name == "sendGameMessage" {
        return crate::world::send(plan, args);
    }
    if name == "postMessage" && plan.facts.worlds.enabled() {
        let [text, target] = args else {
            return Err("postMessage needs a command string and a surface target".into());
        };
        return Ok(format!(
            "browserCommands.push([worldPost,{text},{target}]);"
        ));
    }
    if let Some(call) = plan.facts.modules.command(plan, name, args)? {
        let ordered = crate::modules::copies(plan, name) && crate::commands::orders_copies(plan);
        let run = choose(ordered, "copyCommand", "moduleCommand");
        return Ok(format!("browserCommands.push([{run},[{call}]]);"));
    }
    let key = row_key(handler.is_some());
    let target_command = |apply: &str| {
        format!(
            "browserCommands.push([{apply},['{name}',{}],{key}]);",
            args.join(",")
        )
    };
    match (name, args) {
        ("requestPictureInPicture", [id]) => {
            crate::media::picture_target(plan, handler.map(|site| site.node), id)?;
            return Ok(format!(
                "browserCommands.push([requestPicture,{id},{key}]);"
            ));
        }
        ("fastSeek", [id, seconds]) => {
            crate::media::seek_target(plan, handler.map(|site| site.node), id)?;
            return Ok(format!(
                "browserCommands.push([mediaSeek,[{id},{seconds}],{key}]);"
            ));
        }
        ("requestPictureInPicture", _) => {
            return Err(
                "Use requestPictureInPicture(id) for video. Remove the image window options."
                    .into(),
            )
        }
        ("exitPictureInPicture", []) => {
            if !plan
                .view_nodes()
                .any(|(site, node)| crate::media::url_video(plan, site, &node))
            {
                return Err("Use exitPictureInPicture() on a page with a video.".into());
            }
            return Ok("browserCommands.push([exitCurrentPicture]);".into());
        }
        ("openURL", [url]) => {
            return Ok(format!(
                "browserCommands.push([outbound,['openURL',null,null,{url}]]);"
            ))
        }
        (exact_plan::OPEN_HERE, args) => {
            // The page around the app is someone else's, and it can hold work in progress.
            if plan.facts.route_options.hosted {
                return Err("An app built with `--embed` or `--fragment` cannot replace the page that holds it. Remove `target` from `openURL`, or show a link to the address.".into());
            }
            if let Some(Ok(target)) = args.get(1).map(|id| serde_json::from_str::<String>(id)) {
                crate::focus::validate(plan, handler.map(|site| site.node), &target, "openURL")?;
            }
            let key = pick(args.len() == 2, key);
            let comma = pick(!key.is_empty(), ",");
            return Ok(format!(
                "browserCommands.push([openHere,[{}]{comma}{key}]);",
                args.join(",")
            ));
        }
        ("canOpenURL" | "openURL", _) => {
            return Err(format!(
                "The browser cannot report a result for `{name}`. Use `openURL(url)` with the web link."
            ))
        }
        ("share", args) => return crate::outbound::share(plan, args),
        ("showFile", [path, title]) => return crate::outbound::show_file(plan, path, title),
        ("copyText", [text]) if plan.facts.modules.copies => {
            if crate::admission::auth::declared(plan) {
                return Ok(format!(
                    "browserCommands.push([text=>{{if(!accountHold)copyText(text)}},{text}]);"
                ));
            }
            return Ok(format!("browserCommands.push([copyText,{text}]);"));
        }
        ("copyText", _) => {
            return Err("`copyText(value)` needs the `clipboard.write` grant in app.json.".into())
        }
        ("preventDefault" | "stopPropagation", [])
            if handler.is_some_and(|site| admits(site.event, name)) =>
        {
            return Ok(format!("browserCommands.push([()=>e.{name}()]);"));
        }
        ("preventDefault" | "stopPropagation", [])
            if handler.is_some_and(|site| inert(site.event, name)) =>
        {
            return Ok(";".into());
        }
        // A timer can also run a component's callback, then without an event.
        ("preventDefault" | "stopPropagation", []) if callback => {
            return Ok(format!("browserCommands.push([()=>e?.{name}()]);"));
        }
        ("preventDefault" | "stopPropagation", []) if handler.is_none() => {
            return Ok(";".into());
        }
        ("showPopover", [_, _, _, _]) => {
            return Err("The web does not support selectionStart and selectionEnd on showPopover. Use source= alone or open the popover with popovertarget.".into());
        }
        ("showPopover" | "togglePopover", [_, _, _]) => {
            return Err(format!("The web does not support sourceRect on {name}. Use source= alone or open the popover with popovertarget."));
        }
        ("showPopover" | "togglePopover", [_, _]) | ("hidePopover", [_]) => {
            return Ok(target_command("popoverCommand"));
        }
        ("showModal" | "close", [_]) if plan.facts.mounted_refs => {
            return Ok(target_command("mountedDialog"));
        }
        ("saveFile", [_, path, file]) if plan.facts.modules.app_sources => {
            return Ok(format!(
                "browserCommands.push([moduleCommand,['app','saveFile',[{path},{file}]]]);"
            ));
        }
        ("format", [id, command] | [id, command, _]) => {
            if let Some(direction) = serde_json::from_str::<String>(command)
                .ok()
                .and_then(|name| exact_markdown::BlockMove::command(&name))
            {
                if args.len() != 2 || !plan.facts.replies.markdown_editor {
                    return Err(format!(
                        "Use format(id, {command}) with a Markdown textarea."
                    ));
                }
                selected(plan).block_moves.set(true);
                let down = direction == exact_markdown::BlockMove::Down;
                return Ok(format!("queueBlockMove({id},{key},{down});"));
            }
            selected(plan).field_command.set(true);
            return Ok(target_command("fieldCommand"));
        }
        ("setRangeText", [_, _] | [_, _, _, _] | [_, _, _, _, _]) => {
            selected(plan).field_command.set(true);
            return Ok(target_command("fieldCommand"));
        }
        ("scrollBy", [x, y]) => {
            return Ok(format!(
                "browserCommands.push([by=>window.scrollBy(...by),[{x},{y}]]);"
            ));
        }
        ("showPicker", [_])
        | ("scrollBy", [_, _, _])
        | ("setSelectionRange", [_, _, _] | [_, _, _, _]) => {
            return Ok(target_command("elementCommand"));
        }
        ("scrollIntoView", [_, _, _, _, _, row, _]) if row == "null" => {
            return Ok(format!(
                "browserCommands.push([seekByKey,[{}],{key}]);",
                args.join(",")
            ));
        }
        ("scrollIntoView", [id, block, inline, behavior]) => {
            if let Ok(target) = serde_json::from_str::<String>(id) {
                crate::focus::validate(plan, handler.map(|site| site.node), &target, name)?;
            }
            return Ok(format!(
                "browserCommands.push([revealById,[{id},{block},{inline},{behavior}],{key}]);"
            ));
        }
        ("focus" | "selectText" | "requestFullscreen", [id]) => {
            if let Ok(target) = serde_json::from_str::<String>(id) {
                crate::focus::validate(plan, handler.map(|site| site.node), &target, name)?;
            }
            return Ok(format!("browserCommands.push([{name}ById,{id},{key}]);"));
        }
        ("focus", []) => return Ok("browserCommands.push([()=>window.focus()]);".into()),
        ("requestFullscreen", []) => return Ok("browserCommands.push([enterFullscreen]);".into()),
        ("exitFullscreen", []) => return Ok("browserCommands.push([leaveFullscreen]);".into()),
        ("setRootFontSize", [value]) => {
            return Ok(format!("browserCommands.push([setRootFontSize,{value}]);"));
        }
        (name, args) if exact_plan::SOUND_COMMANDS.contains(&name) => {
            if plan.sounds.is_empty() {
                if matches!(name, "setSounds" | "stopSounds") {
                    return Ok(";".into());
                }
                return Err("Declare a WAV file with `sound \"assets/kick.wav\"` before using sound commands.".into());
            }
            return Ok(format!(
                "browserCommands.push([soundCommand,['{name}',{}]]);",
                args.join(",")
            ));
        }
        ("haptic", [kind]) => return Ok(format!("browserCommands.push([hapticCue,{kind}]);")),
        // The transitions that already run are noted once, before the patch. See `focus-turn.js`.
        ("motion", [_]) => return Ok("browserCommands.still??=beginStill();".into()),
        ("blur", []) => return Ok("browserCommands.push([blurActive]);".into()),
        ("blur", [id]) => return Ok(format!("browserCommands.push([blurActive,{id}]);")),
        ("removeAllRanges", []) => return Ok("browserCommands.push([clearSelection]);".into()),
        ("focus", _) => return Err("browser Command focus takes at most one element id".into()),
        ("selectText", _) => return Err("browser Command selectText needs one element id".into()),
        ("blur", _) => return Err("browser Command blur takes at most one element id".into()),
        _ => {}
    }
    let Some((_, tag)) = ROWS.iter().find(|(command, _)| *command == name) else {
        return Err(unlowered(name));
    };
    let [argument] = args else {
        return Err(format!("browser Command {name} needs one target id"));
    };
    let target: String = serde_json::from_str(argument)
        .map_err(|_| format!("browser Command {name} needs a constant target id. Pass a literal id or a component prop that expands to one."))?;
    let source = handler.map(|site| site.node);
    let dialog = idref::command_target(plan, source, author, &target, tag, name)?;
    let apply = choose(name == "close", "closeBrowserDialog", "openBrowserDialog");
    if dialog.scoped {
        let handler = handler.ok_or_else(|| {
            format!("browser Command {name} in a dialog copy needs its own handler")
        })?;
        // A dialog that goes away in this turn has closed.
        if name != "close" && can_remove_dialog(plan, handler.body, dialog.site) {
            return Err(format!("browser Command {name} target {target:?} may be removed by this handler. Keep its arm and row unchanged while opening it."));
        }
        plan.facts.scoped_dialog.set(true);
        let id = if idref::repeated_site(plan, dialog.site) {
            handler.captures_row.set(true);
            plan.facts
                .dialog_row_ids
                .borrow_mut()
                .insert(dialog.site, target.clone());
            idref::instance_id(plan, handler.node, dialog.site, &target)
        } else {
            argument.clone()
        };
        return Ok(format!("browserCommands.push([{apply},{id},true]);"));
    }
    plan.facts.unscoped_dialog.set(true);
    Ok(if selected(plan).ordered() {
        format!("browserCommands.push([{apply},{argument}]);")
    } else {
        format!("dialogCommands.push({argument});")
    })
}
