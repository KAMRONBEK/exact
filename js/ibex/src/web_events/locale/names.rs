//! ECMA-402 §12. Validate the entire locale list before choosing a display
//! locale. Fallback applies to an individual code after that choice.
use super::*;
use ibex_vm::{array_generic::to_length, object_es2024::has_prop_result};
use std::collections::HashSet;

const NAMES: i32 = 6;
const OF: u16 = 1;
const RESOLVED: u16 = 2;
const SUPPORTED: u16 = 3;

fn prototype_key(vm: &Vm) -> Value {
    Value::from_object(vm.roots.intrinsics.weakset_proto)
}

pub(super) fn install(vm: &mut Vm, intl: Value) -> Result<(), VmError> {
    let mut scope = vm.root_scope();
    let intl = scope.root(intl);
    let vm = scope.vm();
    let module = register_external_native(vm, dispatch);
    let proto = install_class_with_proto(
        vm,
        module,
        "DisplayNames",
        vm.roots.intrinsics.object_proto,
        NEW,
        &[("of", OF), ("resolvedOptions", RESOLVED)],
        &[],
        &[("supportedLocalesOf", SUPPORTED)],
    )
    .map_err(|_| VmError::OutOfMemory)?;
    set_host_slot(vm, prototype_key(vm), Value::from_object(proto))
        .map_err(|_| VmError::OutOfMemory)?;
    let target = scope.get_ptr(intl);
    publish(scope.vm(), target, "DisplayNames")
}

fn locale_tag(vm: &Vm, value: Value) -> Option<Value> {
    if !value.is_object() || vm.roots.host_slots.is_null() {
        return None;
    }
    let record = map_get(vm, vm.roots.host_slots, value)?.as_ptr()?;
    (is_array_ptr(vm, record) && array_get(vm, record, KIND_SLOT).as_f64() == Some(f64::from(KIND)))
        .then(|| array_get(vm, record, REASON_SLOT))
}

fn canonical(vm: &mut Vm, input: Value) -> Result<Tag, Value> {
    if !input.is_object() && !input.is_string() {
        return Err(vm.make_type_error("Expected a language tag"));
    }
    let input = locale_tag(vm, input).unwrap_or(input);
    let text = to_string_val(vm, input)?;
    vm.charge_runtime_fuel(text.len() as u64)
        .map_err(|_| Value::UNDEFINED)?;
    let mut tag = Tag::parse(&text).ok_or_else(|| vm.make_range_error("Invalid language tag"))?;
    tag.resolve(NEW)
        .ok_or_else(|| vm.make_range_error("Invalid language tag"))?;
    Ok(tag)
}

fn locales(vm: &mut Vm, input: Value) -> Result<Vec<Tag>, Value> {
    if input.is_null() {
        return Err(vm.make_type_error("Expected a locale list"));
    }
    if input.is_string() || locale_tag(vm, input).is_some() {
        return Ok(vec![canonical(vm, input)?]);
    }
    if !input.is_object() {
        return Ok(Vec::new());
    }
    let list = vm.push_root(input);
    let length = to_length(vm, input)?;
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for i in 0..length {
        poll_deadline(vm, i as usize)?;
        let key = vm.roots.atoms.intern(&i.to_string());
        if has_prop_result(vm, vm.root_at(list), key)? {
            let value = get_prop_result(vm, vm.root_at(list), key, None)?;
            let tag = canonical(vm, value)?;
            if seen.insert(tag.name(false)) {
                result.push(tag);
            }
        }
    }
    Ok(result)
}

fn lookup(vm: &mut Vm, tag: &Tag) -> Result<Option<String>, Value> {
    let name = tag.name(true);
    let mut base = name.as_str();
    loop {
        vm.charge_runtime_fuel(base.len() as u64)
            .map_err(|_| Value::UNDEFINED)?;
        if let Some(found) =
            system::available(base).map_err(|_| vm.make_type_error("Cannot read system locales"))?
        {
            return Ok(Some(found));
        }
        // Some systems list only the script-qualified locale, such as
        // zh-Hant-TW. Keep the requested region and the caller's spelling.
        if tag.script.is_none() && tag.region.is_some() && base == tag.core() {
            if let Some(maximal) = system::language(base, MAX) {
                if system::available(&maximal)
                    .map_err(|_| vm.make_type_error("Cannot read system locales"))?
                    .is_some()
                {
                    return Ok(Some(base.to_owned()));
                }
            }
        }
        let Some((prefix, _)) = base.rsplit_once('-') else {
            return Ok(None);
        };
        base = prefix;
    }
}

fn option<'a>(
    vm: &mut Vm,
    options: usize,
    name: &str,
    values: &[&'a str],
    default: Option<&'a str>,
) -> Result<&'a str, Value> {
    let key = vm.roots.atoms.intern(name);
    let value = get_prop_result(vm, vm.root_at(options), key, None)?;
    if value.is_undefined() {
        return default.ok_or_else(|| vm.make_type_error("Intl.DisplayNames requires type"));
    }
    let text = to_string_val(vm, value)?;
    values
        .iter()
        .copied()
        .find(|&v| v == text)
        .ok_or_else(|| vm.make_range_error(&format!("Invalid Intl.DisplayNames {name}")))
}

fn supported(vm: &mut Vm, tags: &[Tag]) -> Result<Value, Value> {
    let array = alloc_array(vm, tags.len(), ElementsKind::PackedValues).map_err(|_| oom(vm))?;
    let root = vm.push_root(Value::from_object(array));
    for tag in tags {
        if lookup(vm, tag)?.is_some() {
            let text = vm.alloc_str(&tag.name(false)).map_err(|_| oom(vm))?;
            array_push(
                vm,
                vm.root_at(root).as_ptr().unwrap(),
                Value::from_string(text),
            )
            .map_err(|_| oom(vm))?;
        }
    }
    Ok(vm.root_at(root))
}

// The private record stores the instance kind followed by these options in order.
const FIELDS: [&str; 5] = ["locale", "style", "type", "fallback", "languageDisplay"];

fn construct(vm: &mut Vm, args: &[Value], op: u16) -> Result<Value, Value> {
    if op == NEW && vm.take_external_new_target().is_none() {
        return Err(vm.make_type_error("Intl.DisplayNames requires new"));
    }
    let options = vm.push_root(args.get(1).copied().unwrap_or(Value::UNDEFINED));
    let input = args.first().copied().unwrap_or(Value::UNDEFINED);
    #[cfg(any(windows, all(test, target_os = "macos", system_locale)))]
    let input = {
        let root = vm.push_root(input);
        require_icu(vm, icu::load)?;
        vm.root_at(root)
    };
    let tags = locales(vm, input)?;
    let opts = vm.root_at(options);
    if opts.is_null() || op == NEW && !opts.is_object() {
        return Err(vm.make_type_error("Intl.DisplayNames requires options"));
    }
    if opts.is_object() {
        // Both matchers use lookup against the host's available locales.
        option(
            vm,
            options,
            "localeMatcher",
            &["lookup", "best fit"],
            Some("best fit"),
        )?;
    }
    if op == SUPPORTED {
        return supported(vm, &tags);
    }
    let locale = tags
        .iter()
        .find_map(|tag| lookup(vm, tag).transpose())
        .transpose()?;
    let locale = match locale {
        Some(locale) => locale,
        None => system::available("")
            .ok()
            .flatten()
            .ok_or_else(|| vm.make_type_error("No system display locale"))?,
    };
    let style = option(
        vm,
        options,
        "style",
        &["long", "short", "narrow"],
        Some("long"),
    )?;
    let kind = option(
        vm,
        options,
        "type",
        &["language", "region", "script", "currency"],
        None,
    )?;
    let fallback = option(vm, options, "fallback", &["code", "none"], Some("code"))?;
    let display = option(
        vm,
        options,
        "languageDisplay",
        &["dialect", "standard"],
        Some("dialect"),
    )?;

    let proto = map_get(vm, vm.roots.host_slots, prototype_key(vm))
        .and_then(|p| p.as_ptr())
        .ok_or_else(|| vm.make_type_error("Missing DisplayNames prototype"))?;
    let obj = alloc_object_with_proto(vm, proto, 0).map_err(|_| oom(vm))?;
    let obj = vm.push_root(Value::from_object(obj));
    let record =
        alloc_array(vm, FIELDS.len() + 1, ElementsKind::PackedValues).map_err(|_| oom(vm))?;
    let root = vm.push_root(Value::from_object(record));
    array_push(vm, record, Value::from_i32(NAMES)).map_err(|_| oom(vm))?;
    let fields = [&locale, style, kind, fallback, display];
    for value in fields {
        let s = vm.alloc_str(value).map_err(|_| oom(vm))?;
        array_push(
            vm,
            vm.root_at(root).as_ptr().unwrap(),
            Value::from_string(s),
        )
        .map_err(|_| oom(vm))?;
    }
    set_host_slot(vm, vm.root_at(obj), vm.root_at(root)).map_err(|_| oom(vm))?;
    Ok(vm.root_at(obj))
}

fn resolved(vm: &mut Vm, record: usize) -> Result<Value, Value> {
    let obj = alloc_object_with_proto(vm, vm.roots.intrinsics.object_proto, FIELDS.len() as u16)
        .map_err(|_| oom(vm))?;
    let obj = vm.push_root(Value::from_object(obj));
    for (i, key) in FIELDS.iter().enumerate() {
        let r = vm.root_at(record).as_ptr().unwrap();
        if *key == "languageDisplay"
            && borrow_vm_str(vm, array_get(vm, r, 3).as_ptr().unwrap()) != "language"
        {
            break;
        }
        let atom = vm.roots.atoms.intern(key);
        let value = array_get(vm, r, i + 1);
        put_own_prop_unchecked(vm, vm.root_at(obj).as_ptr().unwrap(), atom, value)
            .map_err(|_| oom(vm))?;
    }
    Ok(vm.root_at(obj))
}

fn code(kind: &str, text: &str) -> Option<String> {
    match kind {
        "language" => {
            let mut tag = Tag::parse(text)?;
            if !tag.extensions.is_empty() {
                return None;
            }
            tag.resolve(NEW)?;
            Some(tag.name(true))
        }
        "region" if (text.len() == 2 && letters(text)) || (text.len() == 3 && digits(text)) => {
            Some(text.to_ascii_uppercase())
        }
        "currency" if text.len() == 3 && letters(text) => Some(text.to_ascii_uppercase()),
        "script" if text.len() == 4 && letters(text) => {
            let mut script = text.to_ascii_lowercase();
            script[..1].make_ascii_uppercase();
            Some(script)
        }
        _ => None,
    }
}

fn dispatch(vm: &mut Vm, this: Value, args: &[Value], op: u16) -> Result<Value, Value> {
    let mut scope = vm.root_scope();
    let vm = scope.vm();
    if matches!(op, NEW | SUPPORTED) {
        return construct(vm, args, op);
    }
    let receiver = vm.push_root(this);
    let record = host_record(vm, receiver, &[NAMES], "Intl.DisplayNames")?;
    let root = vm.push_root(Value::from_object(record));
    if op == RESOLVED {
        return resolved(vm, root);
    }
    let input = to_string_val(vm, args.first().copied().unwrap_or(Value::UNDEFINED))?;
    vm.charge_runtime_fuel(input.len() as u64)
        .map_err(|_| Value::UNDEFINED)?;
    let record = vm.root_at(root).as_ptr().unwrap();
    let [locale, style, kind, fallback, display] =
        std::array::from_fn(|i| borrow_vm_str(vm, array_get(vm, record, i + 1).as_ptr().unwrap()));
    let Some(code) = code(&kind, &input) else {
        return Err(vm.make_range_error("Invalid Intl.DisplayNames code"));
    };
    let name = system::display(&locale, &kind, &code, style != "long", display == "dialect");
    let use_code = fallback == "code";
    let result = name
        .map_err(|_| vm.make_type_error("Cannot read system display names"))?
        .or_else(|| use_code.then_some(code));
    match result {
        Some(text) => vm
            .alloc_str(&text)
            .map(Value::from_string)
            .map_err(|_| oom(vm)),
        None => Ok(Value::UNDEFINED),
    }
}
