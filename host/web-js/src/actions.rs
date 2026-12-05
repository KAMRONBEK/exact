//! Action registrations share compiled bodies and argument checks across component uses.
use super::{code, templates::Templates, type_code_numeric, Em, Scope};
use std::fmt::Write as _;

impl Em<'_> {
    pub(super) fn declare_actions(&mut self, body: &mut String) -> Result<(), String> {
        let plan = self.plan;
        let mut templates = Templates::default();
        let mut actions = String::new();
        for (i, r) in plan.actions.iter().enumerate() {
            // An action that touches row slots takes the row in force first.
            let rows = code::touches_rows(plan, plan.code(r.body));
            let scope = Scope {
                rows: rows.then(|| "$r".to_string()),
                action: true,
                capture: true,
                ..Scope::default()
            };
            let mut f = code::function(
                plan,
                plan.code(r.body),
                &code::evaluation(&scope, format!("action {:?}", plan.str(r.name)), false),
                r.params.len as usize,
                &mut self.uses,
            )
            .map_err(|e| format!("action {}: {e}", plan.str(r.name)))?;
            if rows {
                self.row_actions.insert(i);
                f = f.replacen('(', "($r,", 1).replace("($r,)", "($r)");
            }
            // Reading a captured prop through an action has the same limits as
            // reading it in place. Only authored arguments have a string budget
            // and require finite numbers (LLP 1090 D6).
            let (types, names): (Vec<_>, Vec<_>) = r
                .params
                .iter()
                .map(|p| {
                    let param = plan.param(p);
                    let name = param.declared_name(plan);
                    let hidden = name.starts_with('@');
                    let code = type_code_numeric(plan, param.ty, hidden);
                    let label = if !hidden && code == "s" {
                        scope.operand(serde_json::to_string(name).unwrap())
                    } else {
                        "0".into()
                    };
                    (scope.operand(serde_json::to_string(&code).unwrap()), label)
                })
                .unzip();
            let expr = if types.is_empty() {
                format!("act({f})")
            } else {
                let tail = if names.iter().any(|n| n != "0") {
                    format!(",{},[{}]", rows as u8, names.join(","))
                } else if rows {
                    ",1".into()
                } else {
                    String::new()
                };
                format!("act({f},[{}]{tail})", types.join(","))
            };
            let expr = templates.expression(expr);
            write!(actions, "const a_{i}={expr};").unwrap();
        }
        let (factories, actions) = templates.render(actions, false, "$action");
        body.push_str(&factories);
        body.push_str(&actions);
        Ok(())
    }

    pub(super) fn action_names(&mut self) -> String {
        if self.plan.actions.is_empty() {
            return String::new();
        }
        if !self.uses.commit_trap {
            self.uses.rt("act");
            return String::new();
        }
        let names = self
            .plan
            .actions
            .iter()
            .map(|r| {
                let name = self.plan.str(r.name).split('#').next().unwrap();
                debug_assert!(!name.contains(' '));
                name
            })
            .collect::<Vec<_>>()
            .join(" ");
        let factory = self.uses.rt("namedActions");
        format!(
            "const act={factory}({});",
            serde_json::to_string(&names).unwrap()
        )
    }
}
