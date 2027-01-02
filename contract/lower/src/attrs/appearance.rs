use super::*;

pub(super) const THUMBLESS: &str = "-exact-thumbless";

#[derive(Clone, Copy, Default)]
struct AppearanceChoices {
    thumbless: Option<contract_syntax::Span>,
    wheel: Option<contract_syntax::Span>,
    invalid: Option<contract_syntax::Span>,
}

impl AppearanceChoices {
    fn union(self, other: Self) -> Self {
        Self {
            thumbless: self.thumbless.or(other.thumbless),
            wheel: self.wheel.or(other.wheel),
            invalid: self.invalid.or(other.invalid),
        }
    }
}

// Follow only values returned as appearances. A shared prop or a match subject
// contributes its choices where the result reads its binding.
fn appearance_choices<'a>(
    value: &'a Expr,
    bindings: &mut Vec<(&'a str, AppearanceChoices)>,
) -> AppearanceChoices {
    let mut result = AppearanceChoices::default();
    match value {
        Expr::Ternary(_, yes, no, _) => {
            return appearance_choices(yes, bindings).union(appearance_choices(no, bindings));
        }
        Expr::EnumMatch { arms, .. } => {
            for arm in arms {
                result = result.union(appearance_choices(&arm.body, bindings));
            }
        }
        Expr::Let { .. } | Expr::Match { .. } => {
            let (name, input, body): (_, &Expr, &Expr) = match value {
                Expr::Let {
                    name, value, body, ..
                } => (name, value, body),
                Expr::Match {
                    var, subject, some, ..
                } => (var, subject, some),
                _ => unreachable!("the two forms that bind a name"),
            };
            let bound = appearance_choices(input, bindings);
            bindings.push((name, bound));
            result = appearance_choices(body, bindings);
            bindings.pop();
            if let Expr::Match { none, .. } = value {
                result = result.union(appearance_choices(none, bindings));
            }
        }
        Expr::Typed(inner, ..) | Expr::Some(inner, _) => {
            return appearance_choices(inner, bindings)
        }
        Expr::Ident(name, _) => {
            if let Some((_, choices)) = bindings.iter().rev().find(|(n, _)| *n == name) {
                return *choices;
            }
            result.invalid = Some(value.span());
        }
        Expr::Str(word, span) if word == THUMBLESS => result.thumbless = Some(*span),
        Expr::Str(word, span) if word == "-exact-wheel" => result.wheel = Some(*span),
        Expr::Str(word, _) if word == "auto" => {}
        Expr::None(_) => {}
        _ => result.invalid = Some(value.span()),
    }
    result
}

pub(in super::super) fn check_control_appearance(
    tag: &str,
    class: &[Attr],
    attrs: &[Attr],
) -> Result<(), LowerError> {
    let Some(a) = class.iter().chain(attrs).rfind(|a| a.name == "appearance") else {
        return Ok(());
    };
    if contract_syntax::input_control(tag, attrs) != Some("range") {
        let choices = appearance_choices(&a.value, &mut Vec::new());
        if tag == "select" && !matches!(a.value, Expr::Str(..)) {
            if let Some(span) = choices.wheel {
                return err(
                    "lower-appearance",
                    r#"A wheel needs a fixed appearance. Write the literal `appearance="-exact-wheel"` on the `select` or omit `appearance` for the menu."#,
                    span,
                );
            }
        }
        if let Some(span) = choices.thumbless {
            return err(
                "lower-appearance",
                r#"`appearance="-exact-thumbless"` is for an `input type="range"`. Remove it here."#,
                span,
            );
        }
    }
    Ok(())
}

// Inlining can settle an optional prop's `look ?? "auto"`.
pub(in super::super) fn supplied_appearance(value: &Expr) -> Option<&Expr> {
    let Expr::Match {
        subject,
        var,
        some,
        none,
        ..
    } = value
    else {
        return None;
    };
    if !matches!(&**some, Expr::Ident(name, _) if name == var) {
        return None;
    }
    let mut option = &**subject;
    while let Expr::Typed(inner, ..) = option {
        option = inner;
    }
    match option {
        Expr::Some(inner, _) => Some(inner),
        Expr::None(_) => Some(none),
        _ => None,
    }
}

// Keep a range's native kind and bind just the choice of thumb (LLP 1258.001 D1).
pub(in super::super) fn slider_thumbless(value: &Expr) -> Result<Option<Expr>, LowerError> {
    let choices = appearance_choices(value, &mut Vec::new());
    if choices.thumbless.is_none() {
        return Ok(None);
    }
    if let Some(span) = choices.invalid.or(choices.wheel) {
        return err(
            "lower-appearance",
            r#"Choose between "-exact-thumbless" and "auto" for a slider's `appearance`."#,
            span,
        );
    }
    let value = supplied_appearance(value).unwrap_or(value);
    // Preserve local bindings and evaluate each shared argument only once.
    if value
        .walk()
        .any(|e| matches!(e, Expr::Let { .. } | Expr::Match { .. }))
    {
        let span = value.span();
        return Ok(Some(Expr::Binary(
            BinOp::Eq,
            Box::new(value.clone()),
            Box::new(Expr::Str(THUMBLESS.into(), span)),
            span,
        )));
    }
    let mut choice = value.clone();
    result_arms(&mut choice, true, &mut |arm| {
        *arm = Expr::Bool(
            matches!(arm, Expr::Str(word, _) if word == THUMBLESS),
            arm.span(),
        );
        Ok(())
    })?;
    Ok(Some(choice))
}
