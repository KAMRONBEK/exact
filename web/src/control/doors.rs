//! The script in a cold document that keeps input until its page is ready.
use super::*;

/// Opens the script that keeps early input and media events.
pub(crate) const RECORDER: &str = "<script>{const s=document.currentScript,r=s.parentNode;";

pub(crate) fn cold_doors(
    html: &mut String,
    cold: ColdControls,
    media: &crate::media::Early,
    unread: &[u32],
    pressed: &str,
    visit: &str,
    recorder: &str,
    active: bool,
    module: bool,
    retain_focus: bool,
    fragment: Option<&str>,
) {
    let login = optional(active && cold.login, || submit::install(false));
    let root = fragment.map(crate::embed_build::fragment_root);
    let focus = pick(retain_focus, include_str!("retain-focus.js"));
    if active && cold.persisted_text {
        html.insert_str(0, ordinary::RELOAD_EDITS);
    }
    let recording = cold.media;
    if active && (cold.actions() || cold.reader || cold.starts || recording || cold.picks.is_some())
    {
        ((cold.actions() || cold.reader) && !cold.queued).then(admission::writer);
        // With only button clicks to hold, replay can check trust. There are no
        // fields whose history restoration needs the recorder's place in the tree.
        if cold.press
            && root.is_none()
            && !cold.mounted
            && !cold.edits()
            && !cold.starts
            && !cold.submit
            && !cold.control_press
            && !cold.press_point
            && !cold.gesture_values
            && !cold.media_log
            && unread.is_empty()
            && login.is_empty()
            && !retain_focus
        {
            html.insert_str(0, &owned(&format!("{RECORDER}r._log=[];r.onclick=e=>{}||r._log.push([e.target.closest('button:enabled'),e]);s.remove()}}</script>", cold.inert.blocks("e.target"))));
            return;
        }
        let mut script = match &root {
            Some(root) => RECORDER.replace("s.parentNode", &escape_inline_script(root)),
            None => RECORDER.to_owned(),
        };
        // The listener of the media events stays on the root, so it closes over nothing of the
        // log, which has a block of its own.
        if recording {
            script.push_script(&cold.recorder(media, module));
        }
        let apart = recording && cold.actions();
        script.push_if(apart, "{");
        script.push_if(cold.actions(), "const q=r._log=[];");
        script.push_if(recording && !cold.actions(), "r._media=[];");
        let sample = pick(cold.ordered(), "sample();");
        let choices = cold.choices();
        if cold.ordered() {
            let fields = format!(
                "{}{}",
                if cold.text_inputs {
                    "input"
                } else if cold.calendar {
                    "input:not([type=checkbox],[type=range],[type=date],[type=time],[type=datetime-local])"
                } else {
                    "input:not([type=checkbox],[type=range])"
                },
                pick(!cold.no_textarea, ",textarea")
            );
            // Fields sampled together are read in document order with the focused one last.
            let (order, visit, last) = if cold.single {
                ("", "edit(n);", "")
            } else {
                (
                    choose(
                        root.is_some(),
                        "const active=r.getRootNode().activeElement;let last;",
                        "const active=document.activeElement;let last;",
                    ),
                    "if(n===active)last=n;else edit(n);",
                    "if(last)edit(last);",
                )
            };
            script.push_script(
                &include_str!("early-values.js")
                    .replace("/*control.fields*/", &fields)
                    .replace("/*control.order*/", order)
                    .replace("/*control.visit*/", visit)
                    .replace("/*control.last*/", last),
            );
        }
        if choices {
            let targets = crate::resource::comma(
                [
                    (cold.checked_reader || !cold.routed, "input[type=checkbox]"),
                    (
                        cold.select_reader || !cold.routed && cold.range_reader,
                        "select",
                    ),
                    (cold.range_reader, "input[type=range]"),
                    (
                        cold.calendar_reader,
                        "input[type=date],input[type=time],input[type=datetime-local]",
                    ),
                ]
                .into_iter()
                .filter_map(|(read, target)| read.then_some(target)),
            );
            let values = cold.choice_values();
            script.push_script(
                &include_str!("early-choices.js")
                    .replace("/*control.choice-values*/", &values)
                    .replace("/*control.targets*/", &targets),
            );
            script.push_if(!cold.reader, "r.oninput=choiceInput;");
        }
        // A visit that the history restores can show another route than the document.
        let restored = large_presses::RESTORED;
        if cold.picks.is_some() {
            // The listeners hear an event after the door of a script that waits for it, which
            // delivers that event itself. A field that is no such control only takes its turn, and
            // starts no waiting script.
            script.push_script(recorder);
            script.push_if(cold.reopens, &format!("if({restored})picks.end();"));
        }
        if cold.starts {
            script.push_str("for(const type of ['compositionstart','compositionend'])r.addEventListener(type,e=>{e.target._began=e.type==='compositionstart'?{value:e.target.value,data:e.data}:null;});");
        }
        if cold.reader {
            let edit = pick(cold.ordered(), "if(e.type==='input'){sample(n);edit(n);}");
            let edit = if choices && cold.calendar {
                "if(e.type==='input'){sample(n);choiceInput(e);if(!n.matches('select,[type=checkbox],[type=range],[type=date],[type=time],[type=datetime-local]'))edit(n);}"
            } else if choices {
                "if(e.type==='input'){sample(n);choiceInput(e);if(n.type!=='checkbox'&&n.type!=='range'&&n.localName!=='select')edit(n);}"
            } else {
                edit
            };
            script.push_script(
                &include_str!("early-composition.js").replace("/*control.edit*/", edit),
            );
        }
        let watched = cold.routed && cold.edits();
        if watched || apart && cold.edits() {
            let discrete = pick(choices, "sampleChoices();");
            let of_log = pick(apart, "q.sample=");
            let of_root = pick(watched, "r._sample=");
            script.push_str(&format!("{of_log}{of_root}()=>{{{sample}{discrete}}};"));
        }
        if watched {
            script.push_str("const watch=r._watch=new AbortController();for(const type of ['beforeinput','pointerdown','keydown','compositionstart'])r.addEventListener(type,r._sample,{capture:true,signal:watch.signal});");
            script.push_if(!cold.fragment, "const input=r.oninput;r.oninput=null;addEventListener('input',e=>{if(e.target instanceof Node&&r.contains(e.target))input(e);},{capture:true,signal:watch.signal});");
        }
        if cold.actions() && !cold.queued && !unread.is_empty() {
            let sites = crate::resource::comma(unread.iter().map(|id| format!("'n{id}'")));
            script.push_str(&format!("const unread=new Set([{sites}]);"));
            script.push_script(include_str!("early-unread.js"));
        }
        let event = if cold.gesture_values {
            script.push_script(include_str!("early-gesture.js"));
            "freeze(e)"
        } else {
            "e"
        };
        if cold.press {
            let extra = pick(cold.control_press, ",[data-control-press]:enabled");
            let (open, close) = pick(choices, ("mark(", ")"));
            let button = format!("{open}e.target.closest('button:enabled{extra}'){close}");
            script.push_script(
                &include_str!("early-press.js")
                    .replace(
                        "/*control.point*/",
                        &crate::active::events::hold_point(cold.press_point),
                    )
                    .replace(
                        "e.target.closest('[inert]')",
                        &cold.inert.blocks("e.target"),
                    )
                    .replace("/*control.button*/", &button)
                    .replace("/*control.event*/", event)
                    .replace("/*control.sample*/", pick(cold.ordered(), "sample(),")),
            );
        }
        if cold.queued {
            let sites = format!(" data-{}=", crate::projection::props::ACTIVE_SITE_WORD);
            // The start can give the element to another button.
            let key = choose(
                html.contains(&sites),
                "n.dataset.k??n.dataset.x",
                "n.dataset.k",
            );
            script.push_str(visit);
            let batch = cold.picks.is_some();
            script.push_if(batch, &large_presses::seal(cold));
            // The browser sends the click on a label on to its control, even an inert one.
            let target = choose(
                cold.labelled,
                "(e.target.closest('label')??e.target)",
                "e.target",
            );
            script.push_script(
                &include_str!("early-queue.js")
                    .replace("/*control.inert*/", &cold.inert.blocks(target))
                    .replace(
                        "/*control.point*/",
                        &crate::active::events::hold_point(cold.press_point),
                    )
                    .replace(
                        "/*control.focused*/",
                        pick(cold.focuses, "e.focused=document.activeElement;"),
                    )
                    .replace("/*control.pressed*/", pressed)
                    .replace(
                        "/*control.label*/",
                        pick(cold.labelled, include_str!("early-label.js")),
                    )
                    .replace("/*control.or-label*/", pick(cold.labelled, ",label"))
                    .replace("/*control.key*/", key)
                    .replace("/*control.batch*/", pick(batch, ",seal()")),
            );
            script.push_if(cold.reopens, &format!("if({restored})r.onclick=null;"));
        }
        if cold.queued || cold.picks.is_some() {
            // The script has run by the end of the parse. If it did not get to deliver these, or
            // if the person stopped the load, they are lost.
            let late = pick(cold.late, "if(!r._late)");
            script.push_str(&format!(
                "document.addEventListener('readystatechange',()=>{{{late}{{{}}}}},{{once:true}});",
                large_presses::forget(cold)
            ));
        }
        if cold.submit {
            let held = pick(recording && module, crate::media::HELD_SUBMIT);
            script.push_script(
                &include_str!("early-submit.js")
                    .replace("/*control.event*/", event)
                    .replace("/*control.target*/", if choices { "mark(n)" } else { "n" })
                    .replace("/*control.sample*/", &format!("{sample}{held}")),
            );
        }
        if cold.fragment && (cold.reader || cold.actions()) {
            // A shadow root has no event handler attributes. Retire these
            // listeners with the composition listeners when the view takes over.
            script.push_str("if(!s){");
            script.push_if(!cold.reader, "const ime=r._ime=new AbortController();");
            script.push_str("const options={signal:ime.signal};");
            for (needed, event) in [
                (cold.reader || choices, "input"),
                (cold.press, "click"),
                (cold.submit, "submit"),
            ] {
                if needed {
                    script.push_str(&format!(
                        "r.addEventListener('{event}',r.on{event},options);"
                    ));
                }
            }
            script.push('}');
        }
        script.push_script(&login);
        script.push_script(focus);
        script.push_if(apart, "}");
        // Native history restoration counts this position, even if scripts were blocked.
        script.push_str(choose(
            root.is_some(),
            "s?.replaceWith('');}</script>",
            "s.replaceWith('');}</script>",
        ));
        html.insert_str(0, &owned(&script));
    } else if root.is_none() && !login.is_empty() {
        html.insert_str(0, &format!("{RECORDER}{login}{focus}s.remove()}}</script>"));
    } else if retain_focus || !login.is_empty() {
        if let Some(root) = root {
            let root = escape_inline_script(&root);
            html.push_str(&format!(
                "<script>(()=>{{const r={root};document.currentScript?.remove();"
            ));
        } else {
            html.push_str("<script>(()=>{const script=document.currentScript,r=script.parentElement;\nscript.remove();\n");
        }
        html.push_str(&login);
        html.push_str(focus);
        html.push_str("})();</script>");
    }
}
