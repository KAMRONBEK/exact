//! Reach-end admission and selected browser geometry.
use crate::control_emission::{optional, pick};
use exact_kernel_style::{NodeType, PropId};
use exact_plan::{BindingKind, BindingsRow, EventKind, Plan};
const RUNTIME: &str = include_str!("reach.js");
const MARGIN: &str = r#"parts=(n.getAttribute('data-exact-margin')||'100%').trim().split(/\s+/),px=s=>parseFloat(s)*(s.endsWith('%')?port/100:1),before=px(parts[0]),after=px(parts[1]||parts[0]),"#;

// The margin crosses the emitter boundary with the window selection.
// A start-only window keeps the same helper when a plain list reports end.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum EdgeMargin {
    Uniform([(f64, bool); 2]),
    StartOnly(Option<[(f64, bool); 2]>),
}

impl Default for EdgeMargin {
    fn default() -> Self {
        Self::Uniform([(100.0, true); 2])
    }
}

impl EdgeMargin {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        let mut parts = value.split_ascii_whitespace().map(|part| {
            let part = part.to_ascii_lowercase();
            let (number, percent) = match part.strip_suffix('%') {
                Some(number) => (number, true),
                None => (part.strip_suffix("px")?, false),
            };
            let number = number.parse::<f64>().ok()?;
            (number.is_finite() && number >= 0.0).then_some((number, percent))
        });
        let before = parts.next()??;
        let after = match parts.next() {
            Some(after) => after?,
            None => before,
        };
        parts
            .next()
            .is_none()
            .then_some(Self::Uniform([before, after]))
    }

    fn lengths(self) -> Option<[(f64, bool); 2]> {
        match self {
            Self::Uniform(lengths) => Some(lengths),
            Self::StartOnly(lengths) => lengths,
        }
    }

    pub(crate) fn start_only(margin: Option<Self>) -> Self {
        Self::StartOnly(margin.and_then(Self::lengths))
    }

    pub(crate) fn uniform(self) -> Option<Self> {
        self.lengths().map(Self::Uniform)
    }

    pub(crate) fn nonzero(self) -> bool {
        self.lengths()
            .is_none_or(|lengths| lengths.iter().any(|(number, _)| *number > 0.0))
    }

    pub(crate) fn expressions(self, port: &str) -> [String; 2] {
        self.lengths()
            .expect("a uniform margin supplies both edges")
            .map(|(number, percent)| {
                if percent && number != 0.0 {
                    format!("{number}*({port}/100)")
                } else {
                    number.to_string()
                }
            })
    }
}

fn virtualized(binding: BindingsRow) -> bool {
    binding.kind == BindingKind::Prop && binding.id == PropId::Virtualized as u16
}

pub(crate) fn enabled(plan: &Plan) -> bool {
    plan.bindings.iter().any(virtualized)
}

pub(crate) fn admit(plan: &Plan, site: usize) -> Result<(), String> {
    let node = plan.node(exact_plan::NodesId(site as u32));
    if !super::handles(plan, &node, EventKind::Reachend) {
        return Ok(());
    }
    let mut bindings = node.bindings.iter().map(|id| plan.binding(id));
    if node.node_type != NodeType::List as u8 || !bindings.any(virtualized) {
        return Err("reachend needs list virtualized=true and its keyed rows".into());
    }
    Ok(())
}

/// The edges of a page where a list can run from left to right.
pub(crate) fn across(runtime: &str) -> String {
    [
        (
            "n.getBoundingClientRect().top+n.clientTop",
            "(strip?n.getBoundingClientRect().left+n.clientLeft:n.getBoundingClientRect().top+n.clientTop)",
        ),
        ("pending=false;", "pending=false;const strip=windowLists.get(n)?.across;"),
        ("b.top", "b[strip?'left':'top']"),
        ("b.bottom", "b[strip?'right':'bottom']"),
    ]
    .into_iter()
    .fold(runtime.to_owned(), |source, (from, to)| source.replace(from, to))
}

/// The same where a list can run from right to left, on a page that [`across`] has turned.
pub(crate) fn leftward(runtime: &str) -> String {
    [
        (
            "strip?n.getBoundingClientRect().left+n.clientLeft:",
            "strip?strip.turn*n.getBoundingClientRect()[strip.edge]+(strip.turn<0?n.offsetWidth-n.clientWidth-n.clientLeft:n.clientLeft):",
        ),
        ("windowLists.get(n)?.across;", "[windowLists.get(n)].find(s=>s?.across);"),
        ("b[strip?'left':'top']", "(strip?strip.turn*b[strip.edge]:b.top)"),
        ("b[strip?'right':'bottom']", "(strip?strip.turn*b[strip.far]:b.bottom)"),
    ]
    .into_iter()
    .fold(runtime.to_owned(), |source, (from, to)| source.replace(from, to))
}

pub(crate) fn runtime(
    window_rows: bool,
    contained: bool,
    retire: bool,
    (measured, measured_end): (bool, bool),
    marks: bool,
    start: bool,
    margin: bool,
    uniform: Option<EdgeMargin>,
    exits: bool,
) -> String {
    // The copy of a departing row is not one of the rows.
    let (tail, count) = if exits {
        (
            "n.querySelector(':scope>:nth-last-child(1 of :not([data-exact-leaving]))')",
            "n.querySelectorAll(':scope>:not([data-exact-leaving])').length",
        )
    } else {
        ("n.lastElementChild", "n.children.length")
    };
    let start_only = matches!(uniform, Some(EdgeMargin::StartOnly(_)));
    let uniform = uniform.and_then(EdgeMargin::uniform).filter(|_| !contained);
    let state = if start_only { "window" } else { "w" };
    let queue = if start_only { "queue" } else { "q" };
    let second = if start_only { "neighbor" } else { "second" };
    let end_only = if start { "!start&&" } else { "" };
    let window_only = window_rows && !contained;
    let window_ref = if window_only { "w" } else { "w?" };
    let finish = optional(measured_end, || {
        // A reached rail can wait for the tail measurement or its queued publication.
        format!("if({end_only}{window_ref}.a&&(!armed||!(within||near&&(w.frame||!b)||w.scrolling)))w.a=null;")
    });
    // The real tail supplies the box even when the observation supplies the forward bound.
    let live = "b.top<top+port+after";
    let forward = if measured_end {
        format!("({live}||near&&w.total>near)")
    } else {
        live.into()
    };
    let index = if start { "start?0:len-1" } else { "len-1" };
    let rect = format!("{state}.slots.get({index})?.firstElementChild?.getBoundingClientRect()");
    let rect = if marks && window_rows {
        let side = if start {
            format!("(start?{state}.before:{state}.after)")
        } else {
            format!("{state}.after")
        };
        format!("{side}?.firstElementChild?.getBoundingClientRect()||{rect}")
    } else {
        rect
    };
    let bounds = if start_only {
        format!("({rect}||{{}})")
    } else {
        rect
    };
    let last = if start {
        format!("(start?{state}.next[0]:{state}.next.at(-1))?.key")
    } else {
        format!("{state}.next.at(-1)?.key")
    };
    // An unmounted edge needs no port rectangle, even in a fixed-height list.
    let ready = pick(measured_end || (window_rows && !start_only), "b&&");
    let ordinary = "n.getBoundingClientRect().top+n.clientTop";
    let origin = format!("{ready}({state}.port===n?{ordinary}:0)");
    let (init, geometry, owns, bounds, top, listen) = match (window_rows, contained) {
        (false, _) => (
            String::new(), format!("last={tail},len={count},port=n.clientHeight"),
            String::new(), "last.getBoundingClientRect()".into(), format!("{ready}{ordinary}"),
            "n.addEventListener('scroll',n._edgeQueue,{passive:true});",
        ),
        (true, false) => (
            format!("const {state}=windowLists.get(n);if(!{state}||{state}.rows!=={state}.next)return;"),
            format!("len={state}.next.length,last={last},port={state}.height"),
            String::new(), bounds, origin, "",
        ),
        (true, true) => (
            format!("const {state}=windowLists.get(n);if({state}&&{state}.rows!=={state}.next)return;"),
            format!("last={state}?{last}:{tail},len={state}?.next.length??{count},port={state}?{state}.height:n.clientHeight"),
            format!("({state}||n.contains(end))&&"), format!("{state}?{bounds}:last.getBoundingClientRect()"),
            format!("{state}?{origin}:{ordinary}"),
            "if(!windowLists.has(n))n.addEventListener('scroll',n._edgeQueue,{passive:true});",
        ),
    };
    let margin_read = if let Some(uniform) = uniform {
        let [before, after] = uniform.expressions("port");
        format!("before={before},after={after},")
    } else if margin {
        "[before,after]=listEdgeMargins(n,port),".into()
    } else {
        MARGIN.into()
    };
    let settled = optional(measured && !measured_end, || {
        format!("if({state}?.measured&&!{state}.measured(last))return;")
    });
    let bounds = if measured_end {
        format!("{window_ref}.measured?.(last)===false?0:{bounds}")
    } else {
        bounds
    };
    let remember = !window_only || start;
    // A new page arms the end. Returning to a measured row disarms it until exit.
    let window_page = "armed=w.arm??armed;w.arm=null;";
    let dom_page =
        "if(!len||end&&n.contains(end)&&(end!==last||len>size))armed=true;end=last;size=len;";
    let rearm = if start_only {
        format!("if(!len||end&&{owns}(end!==last||(!start?len>size:{second}!=={state}.next[1]?.key&&(len>size||{state}.keys.get({second})>1))))armed=true;end=last;size=len;if(start){second}={state}.next[1]?.key;")
    } else {
        match (window_rows, contained, start) {
            (false, _, _) => dom_page.into(),
            (true, false, false) => window_page.into(),
            (true, true, false) => format!("if(w){{{window_page}}}else{{{dom_page}}}"),
            (true, false, true) => format!(
                "if(start){{armed||=!len||end&&(end!==last||second!==w.next[1]?.key&&(len>size||w.keys.get(second)>1));end=last;size=len;second=w.next[1]?.key;}}else{{{window_page}}}"
            ),
            (true, true, true) => format!(
                "if(start||!w){{armed||=!len||end&&{owns}(end!==last||(!start?len>size:second!==w.next[1]?.key&&(len>size||w.keys.get(second)>1)));end=last;size=len;if(start)second=w.next[1]?.key;}}else{{{window_page}}}"
            ),
        }
    };
    let queue_start = if start {
        format!("let fire=row.press,{second};const start=row.event[0]==='reachstart',{queue}=start?'_startQueue':'_edgeQueue';if(n[{queue}]){{n[{queue}](fire);return;}}")
    } else {
        "if(n._edgeQueue){n._edgeQueue();return;}".into()
    };
    let queue_edge = if start {
        format!("n[{queue}]=next=>{{if(typeof next==='function')fire=next;if(pending)return;pending=true;requestAnimationFrame(check);}};")
    } else {
        "n._edgeQueue=()=>{if(pending)return;pending=true;requestAnimationFrame(check);};".into()
    };
    let initial = if start {
        format!("n[{queue}]();")
    } else {
        "n._edgeQueue();".into()
    };
    let nonempty = match (window_rows, contained) {
        (false, _) => ready.into(),
        (true, false) => format!("{ready}b.bottom>b.top&&"),
        (true, true) => format!("{ready}(!{state}||b.bottom>b.top)&&"),
    };
    let source = crate::control_emission::parts(
        RUNTIME,
        &[
            ("retired", if retire { "||n._retired" } else { "" }),
            ("queue-start", &queue_start),
            ("window", &init),
            ("geometry", &geometry),
            ("rearm", &rearm),
            ("remember", if remember { "end,size," } else { "" }),
            ("deliver", if start { "fire" } else { "n._eventRun" }),
            ("queue-end", &queue_edge),
            ("initial", &initial),
            ("settled", &settled),
            ("bounds", &bounds),
            ("margin", &margin_read),
            ("approached", &optional(measured_end, || format!("near={end_only}{window_ref}.near?.(port,after,true),"))),
            ("nonempty", &nonempty),
            ("forward-bound", &forward),
            ("rearm-on-exit", &if !window_rows {
                "if(!within)armed=true;".into()
            } else if start_only {
                if contained { "if(!window&&!within)armed=true;".into() } else { String::new() }
            } else {
                // An absent pin can show an exit. Forward travel can lose a
                // pin while the real tail catches up with the approached rail.
                if measured_end {
                    format!("if({end_only}!within&&(b!==0||!w.slots.has(len-1))&&({window_ref}.scrolling!==1||b?.bottom<=top-before))armed=true;")
                } else {
                    format!("if({end_only}!within)armed=true;")
                }
            }),
            ("finish", &finish),
            ("port-top", &top),
            ("listen", listen),
        ],
    )
    .expect("the edge template has one geometry and port origin");
    if margin && uniform.is_none() {
        format!(
            r#"function listEdgeMargins(n,port){{const [a,b=a]=(n.dataset.exactMargin||'100%').trim().split(/\s+/),px=s=>parseFloat(s)*(s.endsWith('%')?port/100:1);return [px(a),px(b)];}}{source}"#
        )
    } else {
        source
    }
}
