//! Deadlines use the runner's gate/key transition (LLP 1172.011 E10).
use crate::control_emission::{choose, optional, pick};
use crate::events::Template;
use crate::{expr::Scope, plan::Plan};
use exact_plan::{Opcode, Stdlib};

const HOOKS: [&str; 4] = [
    "/*clock.sample*/()=>performance.now()",
    "/*clock.prepare*/",
    "/*clock.release*/",
    "/*clock.retire*/",
];
const START: &str = "if(document.prerendering)document.addEventListener('prerenderingchange',startClock,{once:true});else startClock();";

const ARM_TEST_FRAME: &str = "if(t.frame)armTestFrame(t,n);";
const SELECT_TASK: &str = "D=T.reduce((a,b)=>a.at>b.at?b:a)";
/// The delay of the timer that `clock.js` sets.
const WAIT: &str = "Math.min(2**31-1,Math.ceil(D.at-n))";

/// The timer that a deadline of the app sets. A development session finds the next deadline by it.
pub(crate) fn deadline(development: bool) -> &'static str {
    choose(
        development,
        "(globalThis.exactDeadline??setTimeout)",
        "setTimeout",
    )
}

pub(crate) fn enabled(plan: &Plan) -> bool {
    !plan.timers.is_empty()
}

pub(crate) fn requirement(plan: &Plan, snapshot: bool) -> Option<&'static str> {
    if snapshot && enabled(plan) {
        return Some("a timer in a build-time snapshot");
    }
    plan.timers.iter().find_map(|t| {
        if t.wait != 0 {
            Some("a timer with a wait policy")
        } else if t.tolerance_ms != 0 {
            Some("a timer with wake tolerance")
        } else {
            None
        }
    })
}

pub(crate) fn reads(plan: &Plan, body: exact_plan::Code) -> bool {
    plan.any_instruction(vec![body], |op| {
        op.op == Opcode::Call && op.args[0] == Stdlib::PerformanceNow as u64
    })
}

/// The time that a task reads. An interactive session keeps the reading for the next input.
pub(crate) fn action_sample(plan: &Plan, reads_clock: bool, frame: bool) -> String {
    let now = choose(frame, "frameNow", "c.now()");
    let (origin, keep) = if plan.facts.development {
        (
            "r._exactClockOrigin",
            "r._exactClockRead=[$clockAt,globalThis.exactSessionMoved?.()??0];",
        )
    } else {
        ("$clockOrigin", "")
    };
    optional(reads_clock, || {
        format!("const $clockAt={now}-{origin};{keep}")
    })
}

pub(crate) fn action_clock(plan: &Plan) -> bool {
    *plan.facts.action_clock.get_or_init(|| {
        if !exact_plan::bytecode::instructions(&plan.code_bytes())
            .flatten()
            .any(|op| op.op == Opcode::Call && op.args[0] == Stdlib::PerformanceNow as u64)
        {
            return false;
        }
        plan.view_handlers()
            .map(|h| h.action)
            .chain(plan.eventless_actions())
            .any(|id| reads(plan, plan.action(id).body))
    })
}

pub(crate) fn cold_origin(plan: &Plan, timers: &[usize]) -> String {
    let reads = |timer: &exact_plan::TimersRow| reads(plan, plan.action(timer.action).body);
    optional(
        plan.timers.iter().any(reads) && !timers.iter().any(|&i| reads(&plan.timers[i])),
        || {
            format!(
            "{{function startClock(){{if(r._exactClockOrigin===undefined)r._exactClockOrigin=globalThis.exactClock?.now()??performance.now();}}{START}}}"
        )
        },
    )
}

/// Whether the timer repeats at an interval read when it arms.
pub(crate) fn computed_interval(plan: &Plan, index: usize) -> bool {
    let t = &plan.timers[index];
    t.interval_ms == 0 && !t.once && !t.frame && !t.change
}

pub(crate) fn handoff(plan: &Plan, indices: &[usize]) -> String {
    // A timer that repeats needs the interval it armed with after it moves to its chunk.
    let interval = pick(
        indices.iter().any(|&i| computed_interval(plan, i)),
        "A[j].d=T[i].d;",
    );
    let indices = serde_json::to_string(indices).unwrap();
    format!(
        "regionState.clock=(A,K,n)=>{{const from=c.now();{indices}.forEach((j,i)=>{{A[j].k=T[i].k===null?null:K[j];A[j].at=n+Math.max(0,T[i].at-from);{interval}}});}};"
    )
}

pub(crate) fn wire(
    plan: &Plan,
    runtime: String,
    writes: bool,
    handoff: bool,
    after_history: bool,
) -> Result<String, String> {
    let runtime = elapsed_runtime(plan, runtime)?;
    if !enabled(plan) {
        return Ok(runtime
            .replace("/*clock.sample*/", "")
            .replace(HOOKS[1], "")
            .replace(HOOKS[2], "")
            .replace(HOOKS[3], ""));
    }
    for &anchor in &HOOKS[usize::from(!writes)..] {
        let count = runtime.matches(anchor).count();
        if count != 1 {
            return Err(format!(
                "Timer hook {anchor} occurs {count} times; restore exactly one hook in the emitted runtime"
            ));
        }
    }
    let mut callbacks = Vec::new();
    let mut keys = Vec::new();
    // Keep every timer visible to dependency and command analysis. Only root
    // rows are installed here. A component factory supplies its own closures.
    let root = plan.root_timers();
    let instances = !plan.component_def_timers.is_empty();
    let mut reads_clock = plan
        .timers
        .iter()
        .skip(root)
        .any(|t| reads(plan, plan.action(t.action).body));
    let frames = plan.timers.iter().any(|t| t.frame);
    let mut gate_scope = Scope::default();
    gate_scope.timer_gate = true;
    gate_scope.shares_fns = true;
    let mut expr_scope = Scope::default();
    expr_scope.shares_fns = true;
    for t in plan.timers.iter().take(root) {
        let body = plan.action(t.action).body;
        let timer_clock = reads(plan, body);
        reads_clock |= timer_clock;
        let mut scope = Scope::default();
        scope.timer_clock = timer_clock;
        scope.action = Some(t.action);
        scope.shares_fns = true;
        callbacks.push(format!(
            "({})=>{{{}{}}}",
            crate::window_mode::argument(plan),
            action_sample(plan, timer_clock, t.frame),
            crate::expr::lower(plan, body, &scope)?
        ));
        let gate = crate::expr::lower(plan, t.gate, &gate_scope)?;
        keys.push(match (gate.as_str(), t.keyed) {
            ("false", _) => "null".into(),
            ("true", true) => crate::expr::lower(plan, t.key, &expr_scope)?,
            ("true", false) => gate,
            (_, true) => format!(
                "({gate})?({}):null",
                crate::expr::lower(plan, t.key, &expr_scope)?
            ),
            (_, false) => format!("({gate})||null"),
        });
    }
    let runtime = if writes {
        runtime.replace(HOOKS[0], "c.now")
    } else {
        runtime
    };
    let keys = format!("[{}]", keys.join(","));
    let timing = if handoff { "clockKeys()" } else { &keys };
    // Prepare from candidate state. Do not change a live timer until the turn accepts.
    let mut prepare = format!("const timing={timing};");
    let mut release = String::new();
    for i in plan.timers.indices().take(root) {
        let Some(code) = plan.delay_code(i) else {
            continue;
        };
        let previous = if reads_clock {
            format!("(prerenderTiming?prerenderTiming[{i}]:T[{i}].k)")
        } else {
            format!("T[{i}].k")
        };
        let delay = crate::expr::lower(plan, code, &expr_scope)?;
        // A departing field can replace the enclosing turn's timing array before release.
        let (declaration, slot) = if plan.facts.route_blur.get() {
            ("", format!("timing.d{i}"))
        } else {
            ("const ", format!("delay{i}"))
        };
        let read = choose(computed_interval(plan, i), "clockInterval", "clockDelay");
        prepare.push_str(&format!(
            "{declaration}{slot}=timing[{i}]!==null&&timing[{i}]!=={previous}?{read}({delay}):null;"
        ));
        release.push_str(&format!("if({slot}!==null)T[{i}].d={slot};"));
    }
    let intervals = plan.timers.indices().any(|i| computed_interval(plan, i));
    let delayed = |t: &exact_plan::TimersRow| t.interval_ms == 0 && t.once && !t.frame && !t.change;
    let computed = plan.timers.iter().any(delayed);
    if instances {
        release.insert_str(0, "clockApply(clockStaged);clockStaged=null;");
    }
    release.push_str(choose(reads_clock, "armClock(timing);", "tick(timing);"));
    // A field can put back the same router after the browser has already moved.
    if after_history {
        prepare.insert_str(0, "const beforeRoute=routeRevision;");
        release = format!("try{{{release}}}catch(error){{if(beforeRoute===routeRevision)throw error;console.error(error);}}");
    }
    let runtime = runtime
        .replace(HOOKS[2], &release)
        .replace(HOOKS[3], retire(frames))
        .replace(HOOKS[1], &prepare);
    // `s` is the deadline that the timeout `h` waits for, or -1. A turn that does not move it leaves `h`
    // alone, and a `change` task (`d` is 0) whose key changes again keeps its place. Otherwise turns
    // that follow each other faster than a timeout comes due would put off every task.
    // The first task D can change even when s stays the same. The callback keeps a local
    // copy because the turn can arm another task before an interval updates its phase.
    let mut helper = String::from(include_str!("clock.js"));
    helper.patch("setTimeout", deadline(plan.facts.development))?;
    if plan.facts.development {
        // The clock of a browser test runs each task at its exact time.
        helper.patch(
            WAIT,
            &format!("{WAIT},globalThis.exactClock?D.at:Math.ceil(D.at-n)"),
        )?;
    }
    helper.after(
        "s=-1;if(hidden||!r.isConnected)return;",
        crate::routes::slide::settle(plan),
    )?;
    if instances {
        helper.before(SELECT_TASK, "if(clockRunning)return;")?;
        helper.patch(
            "t.at=Infinity;turn(t.f);",
            "clockRun(t,t=>{t.at=Infinity;turn(t.f);});",
        )?;
        helper.push_str(&format!(
            "const clockFireLimit={};",
            exact_plan_analysis::TIMER_FIRE_LIMIT
        ));
    }
    if plan.timers.iter().any(|t| !t.once && !t.change && !t.frame) {
        helper = interval(&helper)?;
    }
    helper.push_if(computed, include_str!("clock-delay.js"));
    helper.push_if(intervals, include_str!("clock-interval.js"));
    if frames {
        helper.before("t.k=k;", "if(t.frame)t.epoch++;")?;
        helper.before(SELECT_TASK, "syncFrames();")?;
        let mut frame = String::from(include_str!("clock-frame.js"));
        frame.before("frameNow = c.now();", crate::routes::slide::settle(plan))?;
        if plan.facts.development {
            // The clock of a browser test has no display. A frame task runs on it at 60 Hz from
            // the time it was armed, as on the engine.
            helper.after(
                "t.at=k===null?Infinity:t.at>n||t.d?n+t.d:t.at;",
                ARM_TEST_FRAME,
            )?;
            helper.before("turn(t.f);", "if(t.frame)nextTestFrame(t);")?;
            frame.before(
                "if (hidden || !r.isConnected || document.hidden || !frameTasks",
                "if (globalThis.exactClock) return;",
            )?;
            frame.push_str(include_str!("clock-frame-test.js"));
        }
        if plan.timers.iter().skip(root).any(|t| t.frame) {
            frame.before("for (const [task, epoch] of due)", "let fired = 0;")?;
            frame.patch("turn(task.f);", "{clockLimit(task,fired++);turn(task.f);}")?;
            // Instances arm and drop their frame rows, so read them from T at each frame.
            frame.patch(
                "const frameTasks = T.filter(task => task.frame);",
                "const frameTasks = {some: f => T.some(t => t.frame && f(t)), filter: f => T.filter(t => t.frame && f(t))};",
            )?;
        }
        helper.push_str(&frame);
    }
    if instances {
        let mut rows = String::from(include_str!("clock-instances.js"));
        if frames && plan.facts.development {
            rows.after(
                "t.at = key === null ? Infinity : t.at > n || t.d ? n + t.d : t.at;",
                ARM_TEST_FRAME,
            )?;
        }
        let own = || plan.timers.iter().skip(root);
        if own().any(|t| t.keyed) {
            rows.patch("JSON.stringify(k)", "clockKey(k)")?;
            rows.push_str("function clockKey(k){if(typeof k[0]==='number'&&!Number.isFinite(k[0]))throw Error('NonFiniteKey: use a finite number for the key of a task');return JSON.stringify(k);}");
        }
        // An interval checks its own value, so rows without a computed `after` omit `clockDelay`.
        if (plan.timers.indices().skip(root)).any(|i| computed_interval(plan, i))
            && !own().any(delayed)
        {
            rows.patch("clockDelay(row.dv())", "row.dv()")?;
        }
        // The root's change tasks run first. Give the changes of one commit the same time.
        if own().any(|t| t.change) && plan.timers.iter().take(root).any(|t| t.change) {
            rows.patch("const n = c.now();", "const n = clockAt = c.now();")?;
            helper.patch("const n=c.now();", "const n=clockAt??c.now();clockAt=null;")?;
            rows.push_str("let clockAt;");
        }
        helper.push_str(&rows);
    }
    // A page with a single fixed task needs no search for the next one.
    if root == 1 && !instances {
        helper.patch(SELECT_TASK, "D=T[0]")?;
    }
    let origin = optional(reads_clock, || {
        format!(
            concat!(
                "let $clockOrigin,prerenderTiming;",
                "function startClock(){{if(prerenderTiming&&(hidden||!r.isConnected))return;",
                "$clockOrigin=r._exactClockOrigin??=c.now();",
                "if(prerenderTiming)tick(prerenderTiming);prerenderTiming=undefined;}}",
                "function armClock(timing){{if(document.prerendering)prerenderTiming=timing;else tick(timing);}}",
                "{}",
            ),
            START
        )
    });
    let bridge = optional(handoff, || format!("const clockKeys=()=>{keys};"));
    let rows = timer_rows(plan, &callbacks);
    Ok(format!("{rows}{helper}{origin}{bridge}{runtime}"))
}

fn timer_rows(plan: &Plan, callbacks: &[String]) -> String {
    let (declarations, names) =
        crate::shapes::shared_constants(callbacks.iter().map(String::as_str), |at, _| {
            format!("$tf{at}")
        });
    let mut js = declarations.concat();
    let mut rows = String::from("const T=[");
    let mut factories = std::collections::BTreeSet::new();
    for (i, (t, callback)) in plan.timers.iter().zip(callbacks).enumerate() {
        rows.push_if(i != 0, ",");
        let f = names.get(callback).unwrap_or(callback);
        let delay = if t.frame {
            "Infinity".into()
        } else {
            t.interval_ms.to_string()
        };
        let (factory, fields) = if t.frame {
            ("$trF", "frame:true,epoch:0,")
        } else if t.once || t.change {
            ("$tr", "")
        } else {
            ("$trR", "repeat:true,")
        };
        // Eight rows pay for all three factories. Each builds only the fields its timer uses.
        if callbacks.len() >= 8 {
            if factories.insert(factory) {
                js.push_str(&format!(
                    "const {factory}=(d,f)=>({{d,{fields}k:null,at:Infinity,f}});"
                ));
            }
            rows.push_str(&format!("{factory}({delay},{f})"));
        } else {
            rows.push_str(&format!("{{d:{delay},{fields}k:null,at:Infinity,f:{f}}}"));
        }
    }
    js + &rows + "];"
}

fn elapsed_runtime(plan: &Plan, mut runtime: String) -> Result<String, String> {
    let action = action_clock(plan);
    const ENTRY: &str = "/*clock.entry*/";
    if action {
        runtime.patch(ENTRY, "$turnElapsed=undefined;")?;
        runtime.push_str(
            "let $turnElapsed;function actionElapsed(){return $turnElapsed??=sessionElapsed();}\n",
        );
    } else {
        runtime = runtime.replace(ENTRY, "");
        if !crate::wall_time::reads(plan).contains("epochAtZero") {
            return Ok(runtime);
        }
    }
    // An input of an interactive session reads the last time that a task read, plus what
    // `exact clock` moved since. The next task counts on from there. Until a task reads the
    // time, an input reads what the engine does.
    let moved = pick(
        plan.facts.development,
        concat!(
            "if(globalThis.exactSessionCold&&!globalThis.exactClock){",
            "const moved=globalThis.exactSessionMoved?.()??0,[read,from]=r._exactClockRead??[0,$movedAtLoad],at=read+moved-from;",
            "r._exactClockRead=[at,moved];r._exactClockOrigin=performance.now()-at;return at;}",
        ),
    );
    runtime.push_if(
        plan.facts.development,
        "const $movedAtLoad=globalThis.exactSessionMoved?.()??0;",
    );
    runtime.push_str(&format!("function sessionElapsed(){{{moved}const now=globalThis.exactClock?.now()??performance.now();return document.prerendering?0:now-(r._exactClockOrigin??=now);}}if(document.prerendering)document.addEventListener('prerenderingchange',sessionElapsed,{{once:true}});else sessionElapsed();\n"));
    Ok(runtime)
}

pub(crate) fn retire(frames: bool) -> &'static str {
    choose(frames, "c.clear(h);retireFrames();", "c.clear(h);")
}

fn interval(source: &str) -> Result<String, String> {
    crate::active::events::replace_once(
        source,
        "t.at=Infinity;turn(t.f);",
        "const {at,k}=t;t.at=t.repeat?at+t.d:Infinity;turn(t.f);if(t.repeat&&t.k===k&&t.at===at+t.d&&!globalThis.exactClock)t.at=at+(Math.floor((c.now()-at)/t.d)+1)*t.d;",
    )
}

#[cfg(test)]
#[path = "clock_tests.rs"]
mod tests;
