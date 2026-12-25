//! @ref LLP 1060 — Resolve fixed messages at build time and bake the
//! remaining lookups after lowering every body.

use super::*;
use crate::expr::compile;
use contract_types::strings::Strings;
use exact_plan::strings::{fill, MAX_STRING};
use exact_plan::{Opcode, Stdlib};

fn default_catalog_only(strings: &Strings) -> bool {
    strings.base == "en" && strings.tables.len() == 1
}

impl<'a> Lowerer<'a> {
    /// A runtime `t` takes the locale slot, key and placeholder name/value pairs.
    pub(crate) fn text_call(
        &mut self,
        asm: &mut Asm,
        args: &[Expr],
        span: Span,
        scope: &Scope,
        locals: &mut u16,
    ) -> Result<Ty, LowerError> {
        let types = self.types;
        let (Some(Expr::Str(key, _)), Some(strings)) = (args.first(), &types.shapes.strings) else {
            return err(
                "lower-strings",
                "`t` needs its key and the app's tables",
                span,
            );
        };
        if args.len() == 1 && default_catalog_only(strings) {
            // The checker matched every placeholder. Only message escapes remain.
            let Some(text) = fill(&strings.base_table()[key], |_| None, MAX_STRING) else {
                return err(
                    "lower-strings",
                    format!("shorten `{key}` in strings/en.json to at most {MAX_STRING} bytes"),
                    span,
                );
            };
            asm.str(self.b.str(&text));
            return Ok(Ty::String);
        }
        let slot = self.locale_slot()?;
        self.texts_used.insert(key.clone());
        let outer = *locals;
        let choice = crate::plurals::choice(strings, key);
        let mut bound = Vec::new();
        match &choice {
            Some(choice) => {
                let (at, locals) = self.selector(asm, args, choice, span, scope, locals)?;
                bound = locals;
                asm.load_slot(slot);
                choice.emit(key, slot, &at, asm, &mut self.b);
            }
            None => {
                asm.load_slot(slot).str(self.b.str(key));
            }
        }
        for (index, arg) in args[1..].iter().enumerate() {
            let Expr::NamedArg(name, value, _) = arg else {
                return err(
                    "lower-strings",
                    "a placeholder is filled by name",
                    arg.span(),
                );
            };
            asm.str(self.b.str(name));
            let text = match bound.get(index) {
                Some((local, text)) => {
                    asm.load_local(*local);
                    *text
                }
                None => compile(self, asm, value, scope, locals)?.is_string(),
            };
            if !text {
                asm.call(Stdlib::ToString);
            }
        }
        asm.list(crate::expr::members(2 * (args.len() - 1), span)?);
        asm.call(Stdlib::T);
        while *locals > outer {
            asm.drop_local();
            *locals -= 1;
        }
        if let Some(sites) = self.sites.as_mut().and_then(|s| s.translations.as_mut()) {
            sites.insert(span);
        }
        Ok(Ty::String)
    }

    /// Bind the arguments up to the one that chooses the text, in source order, and the absolute
    /// value of that one for a plural. The list has each local and whether it is a string.
    fn selector(
        &mut self,
        asm: &mut Asm,
        args: &[Expr],
        choice: &crate::plurals::Choice<'_>,
        span: Span,
        scope: &Scope,
        locals: &mut u16,
    ) -> Result<(crate::plurals::Selector, Vec<(u16, bool)>), LowerError> {
        let chooses =
            |arg: &Expr| matches!(arg, Expr::NamedArg(name, ..) if name == choice.selector);
        let Some(last) = args[1..].iter().position(chooses) else {
            return err("lower-strings", "give `t` the value it chooses by", span);
        };
        let mut bound = Vec::new();
        for arg in &args[1..=last + 1] {
            let Expr::NamedArg(_, value, _) = arg else {
                return err(
                    "lower-strings",
                    "a placeholder is filled by name",
                    arg.span(),
                );
            };
            let text = compile(self, asm, value, scope, locals)?.is_string();
            asm.bind_local();
            bound.push((crate::next_local(locals, span)?, text));
        }
        let (value, text) = bound[last];
        let mut size = None;
        if choice.plural {
            let (positive, end) = (asm.label(), asm.label());
            asm.load_local(value).number(0.0).simple(Opcode::Lt);
            asm.jump_if_false(positive);
            asm.load_local(value).simple(Opcode::Neg).jump(end);
            asm.place(positive).load_local(value).place(end);
            asm.bind_local();
            size = Some(crate::next_local(locals, span)?);
        }
        Ok((crate::plurals::Selector { value, size, text }, bound))
    }

    fn locale_slot(&mut self) -> Result<exact_plan::SlotsId, LowerError> {
        if let Some(slot) = self.locale {
            return Ok(slot);
        }
        let ty = self.ty_id(&Ty::String)?;
        let base = &self.types.shapes.strings.as_ref().expect("strings").base;
        let init = self.b.constant(&Value::str(base));
        let slot = self.b.slot("#locale", ty, init);
        self.locale = Some(slot);
        Ok(slot)
    }

    /// The tables' names, base first and the rest in name order.
    fn table_names(&self) -> Vec<&'a str> {
        let Some(strings) = &self.types.shapes.strings else {
            return Vec::new();
        };
        let base = strings.base.as_str();
        let names = strings.tables.keys().map(String::as_str);
        let others = names.filter(|s| *s != base);
        std::iter::once(base).chain(others).collect()
    }

    /// Pass a format slot when a table differs from en-US, or the empty
    /// string for default formatting (LLP 1054.000.003 D6).
    pub(crate) fn push_format_locale(&mut self, asm: &mut Asm) -> Result<(), LowerError> {
        if self.format.is_none() {
            let names = self.table_names();
            self.format = Some(None);
            if crate::formats::records(names.iter().copied()).is_some() {
                let ty = self.ty_id(&Ty::String)?;
                let init = self.b.constant(&Value::str(names[0]));
                self.format = Some(Some(self.b.slot("#format", ty, init)));
            }
        }
        if let Some(slot) = self.format.flatten() {
            asm.load_slot(slot);
        } else {
            asm.str(self.b.str(""));
        }
        Ok(())
    }

    /// Keep data-only tables for locale selection, direction and exactTime.
    pub(super) fn bake_texts(&mut self) -> Result<(), LowerError> {
        if self.date_fields.styles != 0 {
            self.b.date_styles(self.date_fields.styles);
        }
        let Some(strings) = &self.types.shapes.strings else {
            return Ok(());
        };
        if default_catalog_only(strings)
            && self.locale.is_none()
            && self.format.is_none()
            && !self.sets_locale
        {
            let plan = self.b.plan();
            let projects_locale = plan.resources.iter().any(|row| {
                plan.str(row.source) == "exactTime"
                    && plan.field_index(row.ty, "resolvedLocale").is_some()
            });
            if !projects_locale {
                return Ok(());
            }
        }
        let names = self.table_names();
        let slot = self.locale_slot()?;
        let formats = self.format.flatten();
        let records = formats
            .and_then(|_| crate::formats::records_for(names.iter().copied(), self.date_fields));
        let direction = icu_locale::LocaleDirectionality::new_extended();
        for (i, locale) in names.into_iter().enumerate() {
            let table = &strings.tables[locale];
            let mut texts: Vec<_> = self
                .texts_used
                .iter()
                .filter_map(|key| Some(crate::plurals::arms(key, locale, table.get(key)?).texts))
                .flatten()
                .collect();
            texts.sort_unstable();
            let texts: Vec<_> = texts
                .iter()
                .map(|(key, text)| (key.as_str(), *text))
                .collect();
            let rtl = locale
                .parse::<icu_locale::Locale>()
                .ok()
                .is_some_and(|locale| direction.is_right_to_left(&locale.id));
            let format = records.as_ref().map_or("", |r| r[i].as_str());
            self.b.locale(locale, rtl, format, &texts);
        }
        self.b.set_locale(slot);
        if let Some(format) = formats {
            self.b.set_format(format);
        }
        Ok(())
    }
}
