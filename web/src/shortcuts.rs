use crate::{plan::Plan, projection::Page};
use exact_kernel_style::PropId;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Policy {
    in_editors: Vec<String>,
    repeat: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    when_hidden: Vec<String>,
}

pub(crate) fn read(manifest: &serde_json::Value, plan: &Plan) -> Result<Option<Policy>, String> {
    let Some(value) = manifest.get("web_shortcuts") else {
        return Ok(None);
    };
    let policy: Policy = serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
    let uses = crate::plan::has_prop(plan.view_bindings(), PropId::AccessibilityKeyShortcuts);
    Ok(uses.then_some(policy))
}

macro_rules! apple {
    () => {
        "/^(Mac|iPhone|iPad|iPod)/i"
    };
}
pub(crate) const APPLE: &str = concat!(
    apple!(),
    ".test(navigator.userAgentData?.platform??navigator.platform)"
);
pub(crate) const KEYBOARD: &str = concat!(
    "(p=>!p?'':", apple!(),
    ".test(p)?'macos':/^Win/i.test(p)?'windows':/^Android/i.test(p)?'android':'linux')(navigator.userAgentData?.platform??navigator.platform)"
);

/// A literal needs only its possible labels, with no parser or named key table.
pub(crate) fn labels(chord: &str, host: &str) -> String {
    let labels = ["macos", "windows", "linux", "android"].map(|p| {
        format!(
            "{p}:{}",
            crate::resource::quote(&exact_stdlib::shortcut::label(chord, p))
        )
    });
    format!("({{{}}}[{host}]??'')", labels.join(","))
}

fn alternatives(text: &str) -> [String; 2] {
    let valid = text
        .split_whitespace()
        .filter(|chord| contract::split_chord(chord, "Mod").is_ok())
        .collect::<Vec<_>>()
        .join(" ");
    ["Control+", "Meta+"].map(|key| valid.replace("Mod+", key))
}

pub(crate) fn markup(plan: &Plan, text: &str) -> String {
    use crate::projection::props::html_attribute;
    let choices = alternatives(text);
    if choices[0] == choices[1] {
        return html_attribute("aria-keyshortcuts", &choices[0]);
    }
    plan.facts.command_key.set(true);
    html_attribute("data-exact-keys", &serde_json::to_string(&choices).unwrap())
}

pub(crate) fn live(
    plan: &Plan,
    code: exact_plan::Code,
    scope: &crate::expr::Scope,
    value: &str,
) -> Option<String> {
    use crate::resource::quote;
    let mut scope = scope.clone();
    scope.string_choices = true;
    let mut rewrite = false;
    let choices = crate::expr::finite(plan, code, &scope, &mut |v| {
        let text = v
            .as_str()
            .ok_or("shortcuts need text")?
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if !text.contains("Mod") {
            return Ok(quote(&text));
        }
        let [control, meta] = alternatives(&text);
        rewrite |= text != control;
        if control == meta {
            return Ok(quote(&control));
        }
        Ok(format!("({APPLE}?{}:{})", quote(&meta), quote(&control)))
    });
    if let Ok((expr, _)) = choices {
        return rewrite.then_some(expr);
    }
    plan.facts.live_rows.borrow_mut().shortcuts = true;
    Some(format!("$shortcuts({value})"))
}

// An editable shortcut can acquire Mod after publication. Only a valid Mod
// chord needs the platform, and all rows in the session share the answer.
pub(crate) fn runtime() -> String {
    format!(
        r#"let $commandKey;
function $shortcuts(value){{
  const text=String(value).trim(),keys=text.split(/\s+/);
  if(!text.includes('Mod'))return keys.join(' ');
  return keys.filter(c=>/^(?:(?:Mod|Control|Alt|Shift|Meta)\+)*(?!Mod$)(?:[^+]+|\+)$/.test(c)
    && !(c.includes('Mod+') && /(^|\+)(Control|Meta)\+/.test(c)))
    .join(' ').replace(/Mod\+/g,()=>($commandKey??={APPLE}?'Meta+':'Control+'))
}}"#
    )
}

pub(crate) fn init(root: &str) -> String {
    format!(
        r#"{{
        const i=+{APPLE};
        for(const n of ({root}).querySelectorAll('[data-exact-keys]')){{
            n.setAttribute('aria-keyshortcuts',JSON.parse(n.dataset.exactKeys)[i]);
            delete n.dataset.exactKeys
        }}
    }}"#
    )
}

pub(crate) fn publish(plan: &Plan, page: &mut Page) {
    let Some(policy) = &plan.facts.shortcuts else {
        return;
    };
    let flags = |key| {
        let mut policy = policy.clone();
        for chord in policy.in_editors.iter_mut().chain(&mut policy.repeat) {
            *chord = chord.replace("Mod+", key);
        }
        crate::sanitize::escape_inline_script(&serde_json::to_string(&policy).unwrap())
    };
    let control = flags("Control+");
    let meta = flags("Meta+");
    let flags = if meta == control {
        control
    } else {
        format!("{APPLE}?{meta}:{control}")
    };
    let links = plan.view_nodes().any(|(site, _)| {
        use crate::projection::props::has_prop;
        let keys = PropId::AccessibilityKeyShortcuts;
        has_prop(plan, site, PropId::Href) && has_prop(plan, site, keys)
    });
    let source = crate::routes::select_template(include_str!("shortcuts.js"), "links", links);
    let source =
        crate::routes::select_template(&source, "modal-keys", crate::events::modal_keys(plan));
    let blocked = crate::control::Inert::for_plan(plan).blocks("button");
    let source = source.replace("button.closest('[inert]')", &blocked);
    // A split route can mount the first widget after this script.
    let widgets = plan
        .view_nodes()
        .any(|(_, node)| crate::press_keys::widget(plan, &node));
    let source = crate::routes::select_template(&source, "press-keys", widgets);
    let pads = exact_core_plan::names_shortcut(plan, exact_stdlib::shortcut::names_gamepad);
    let mut source = crate::routes::select_template(&source, "pads", pads)
        .replace("/*pad-names*/", include_str!("pad-names.js"));
    if !policy.when_hidden.is_empty() {
        use crate::projection::props::idref::field;
        source = field::read_authored(|| field::authored(plan), &source);
    }
    page.run_once(&format!("(()=>{{const policy={flags};{source}}})();"));
}
