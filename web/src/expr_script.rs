use super::Checked;
use crate::control_emission::pick;
use crate::plan::Plan;

pub(crate) fn finite_helper(plan: &Plan) -> &'static str {
    pick(plan.facts.expr_finite.get(), include_str!("finite.js"))
}

pub(crate) const SCRIPT_START: &str = "<script>(()=>{";

pub(crate) fn script(
    plan: &Plan,
    mut script: String,
    has_equality: bool,
    encodes: bool,
    census: &crate::census::Census,
    after: &[&str],
) -> Checked<String> {
    let mut definitions = crate::head::helper(plan, census);
    definitions.push_str(&plan.facts.expr_helpers.get().definitions(
        plan,
        plan.facts.development,
        has_equality,
    )?);
    if census.sdui_document && super::dataset::has_custom_properties(plan) {
        definitions.push_str("const $staticLength=Symbol();");
        if crate::sdui::publish::shared_style(plan) {
            let body = crate::sdui::publish::style_body(true);
            definitions.push_str(&format!("function $sduiStyle(node,value,base){{{body}}}"));
        }
    }
    if super::Helper::Custom.needed(plan) {
        let (adopt, parse) = if census.sdui_document {
            (
                "if(!before)node.removeAttribute('data-exact-style');",
                "$sduiStyle({style:next},value,base);",
            )
        } else {
            ("", "next.cssText=value;")
        };
        let writer = if census.development {
            "hostBindStyle(node,attrs['data-site'],base);"
        } else if census.sdui_document {
            "$customStyle(node,base,base.slice(0,attrs[$staticLength]||0));"
        } else {
            "$customStyle(node,base);"
        };
        definitions.push_str(&crate::control_emission::parts(
            include_str!("custom-write.js"),
            &[("adopt", adopt), ("style", writer), ("parse", parse)],
        )?);
    }
    definitions.push_str(crate::routes::encoder(plan, encodes));
    let scripts = [&[script.as_str()], after].concat();
    definitions.push_str(&super::fns::definitions(plan, &scripts));
    script.insert_str(SCRIPT_START.len(), &definitions);
    Ok(script)
}
