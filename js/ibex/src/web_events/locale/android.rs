//! Android's public ICU classes are available below the app's minimum API.
//! All references, including the display data, are local to one operation.
use jni::{
    errors::Result,
    jni_sig, jni_str,
    objects::{JObject, JString, JValue},
    Env, JavaVM,
};

fn icu<T>(read: impl FnOnce(&mut Env) -> Result<T>) -> Result<T> {
    JavaVM::singleton()?.attach_current_thread_for_scope(|env| {
        let result = env.with_local_frame(32, read);
        if result.is_err() && env.exception_check() {
            env.exception_clear();
        }
        result
    })
}

fn locale<'a>(env: &mut Env<'a>, tag: &str) -> Result<JObject<'a>> {
    let name = env.new_string(tag)?;
    env.call_static_method(
        jni_str!("android/icu/util/ULocale"),
        jni_str!("forLanguageTag"),
        jni_sig!("(Ljava/lang/String;)Landroid/icu/util/ULocale;"),
        &[JValue::Object(&name)],
    )?
    .l()
}

fn language_tag(env: &mut Env, locale: JObject) -> Result<String> {
    let tag = env
        .call_method(
            locale,
            jni_str!("toLanguageTag"),
            jni_sig!("()Ljava/lang/String;"),
            &[],
        )?
        .l()?;
    env.cast_local::<JString>(tag)?.try_to_string(env)
}

pub(super) fn language(tag: &str, op: u16) -> Option<String> {
    icu(|env| {
        let class = jni_str!("android/icu/util/ULocale");
        let value = if op == super::NEW {
            let id = env.new_string(tag.replace('-', "_"))?;
            env.call_static_method(
                class,
                jni_str!("createCanonical"),
                jni_sig!("(Ljava/lang/String;)Landroid/icu/util/ULocale;"),
                &[JValue::Object(&id)],
            )?
        } else {
            let locale = locale(env, tag)?;
            let method = jni_str!("addLikelySubtags");
            #[cfg(system_locale)]
            let method = if op == super::MIN {
                jni_str!("minimizeSubtags")
            } else {
                method
            };
            env.call_static_method(
                class,
                method,
                jni_sig!("(Landroid/icu/util/ULocale;)Landroid/icu/util/ULocale;"),
                &[JValue::Object(&locale)],
            )?
        };
        language_tag(env, value.l()?)
    })
    .ok()
}

#[cfg(system_display_names)]
pub(super) fn available(tag: &str) -> Result<Option<String>> {
    icu(|env| {
        let class = jni_str!("android/icu/util/ULocale");
        if tag.is_empty() {
            let default = env
                .call_static_method(
                    class,
                    jni_str!("getDefault"),
                    jni_sig!("()Landroid/icu/util/ULocale;"),
                    &[],
                )?
                .l()?;
            return language_tag(env, default).map(Some);
        }
        let locale = locale(env, tag)?;
        let locales = env
            .call_static_method(
                class,
                jni_str!("getAvailableLocales"),
                jni_sig!("()[Landroid/icu/util/ULocale;"),
                &[],
            )?
            .l()?;
        let list = env
            .call_static_method(
                jni_str!("java/util/Arrays"),
                jni_str!("asList"),
                jni_sig!("([Ljava/lang/Object;)Ljava/util/List;"),
                &[JValue::Object(&locales)],
            )?
            .l()?;
        let found = env
            .call_method(
                list,
                jni_str!("contains"),
                jni_sig!("(Ljava/lang/Object;)Z"),
                &[JValue::Object(&locale)],
            )?
            .z()?;
        Ok(found.then(|| tag.to_owned()))
    })
}

#[cfg(system_display_names)]
pub(super) fn display(
    tag: &str,
    kind: &str,
    code: &str,
    short: bool,
    dialect: bool,
) -> Result<Option<String>> {
    icu(|env| {
        let display = locale(env, tag)?;
        let text = env.new_string(code)?;
        let name = if kind == "currency" {
            let currency = env
                .call_static_method(
                    jni_str!("android/icu/util/Currency"),
                    jni_str!("getInstance"),
                    jni_sig!("(Ljava/lang/String;)Landroid/icu/util/Currency;"),
                    &[JValue::Object(&text)],
                )?
                .l()?;
            // Currency.LONG_NAME names the unit. The other widths are symbols.
            env.call_method(
                currency,
                jni_str!("getName"),
                jni_sig!("(Landroid/icu/util/ULocale;I[Z)Ljava/lang/String;"),
                &[
                    JValue::Object(&display),
                    JValue::Int(1),
                    JValue::Object(&JObject::null()),
                ],
            )?
            .l()?
        } else {
            let class = env.find_class(jni_str!("android/icu/text/DisplayContext"))?;
            let contexts = env.new_object_array(3, &class, &JObject::null())?;
            for (i, key) in [
                if dialect {
                    jni_str!("DIALECT_NAMES")
                } else {
                    jni_str!("STANDARD_NAMES")
                },
                if short {
                    jni_str!("LENGTH_SHORT")
                } else {
                    jni_str!("LENGTH_FULL")
                },
                jni_str!("NO_SUBSTITUTE"),
            ]
            .into_iter()
            .enumerate()
            {
                let value = env
                    .get_static_field(&class, key, jni_sig!("Landroid/icu/text/DisplayContext;"))?
                    .l()?;
                contexts.set_element(env, i, &value)?;
            }
            let signature = jni_sig!(
                "(Landroid/icu/util/ULocale;[Landroid/icu/text/DisplayContext;)Landroid/icu/text/LocaleDisplayNames;"
            );
            let names = env
                .call_static_method(
                    jni_str!("android/icu/text/LocaleDisplayNames"),
                    jni_str!("getInstance"),
                    signature,
                    &[JValue::Object(&display), JValue::Object(&contexts)],
                )?
                .l()?;
            if kind == "language" {
                let value = locale(env, code)?;
                env.call_method(
                    names,
                    jni_str!("localeDisplayName"),
                    jni_sig!("(Landroid/icu/util/ULocale;)Ljava/lang/String;"),
                    &[JValue::Object(&value)],
                )?
                .l()?
            } else {
                let method = if kind == "region" {
                    jni_str!("regionDisplayName")
                } else {
                    jni_str!("scriptDisplayName")
                };
                env.call_method(
                    names,
                    method,
                    jni_sig!("(Ljava/lang/String;)Ljava/lang/String;"),
                    &[JValue::Object(&text)],
                )?
                .l()?
            }
        };
        if name.is_null() {
            return Ok(None);
        }
        let name = env.cast_local::<JString>(name)?.try_to_string(env)?;
        Ok((kind != "currency" || name != code).then_some(name))
    })
}
