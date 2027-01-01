//! System locale data stays on the host. Only canonical tags and resolved
//! options live in the realm, including across template resets.
use super::*;

#[cfg(any(
    windows,
    all(test, target_os = "macos", system_locale, system_display_names)
))]
mod icu;
#[cfg(windows)]
use icu as system;
#[cfg(system_display_names)]
mod names;
#[cfg(target_vendor = "apple")]
#[path = "locale/apple.rs"]
mod system;
#[cfg(target_os = "android")]
#[path = "locale/android.rs"]
mod system;

const KIND: i32 = 5;
const NEW: u16 = 0;
const MAX: u16 = 1;

#[cfg(system_locale)]
mod operations {
    pub(super) const MIN: u16 = 2;
    pub(super) const STRING: u16 = 3;
    pub(super) const BASE: u16 = 4;
    pub(super) const LANGUAGE: u16 = 5;
    pub(super) const SCRIPT: u16 = 6;
    pub(super) const REGION: u16 = 7;
}
#[cfg(system_locale)]
use operations::*;

struct Tag {
    language: String,
    script: Option<String>,
    region: Option<String>,
    variants: Vec<String>,
    extensions: Vec<String>,
}

fn letters(s: &str) -> bool {
    s.bytes().all(|c| c.is_ascii_alphabetic())
}
fn digits(s: &str) -> bool {
    s.bytes().all(|c| c.is_ascii_digit())
}

// A Unicode extension contains attributes followed by key/type pairs.
// Preserve the first occurrence of each key and sort the canonical keys.
fn unicode_extension(ext: &str) -> Option<String> {
    use std::collections::{BTreeMap, BTreeSet};
    let mut parts = ext.split('-').skip(1).peekable();
    let mut attributes = BTreeSet::new();
    while let Some(attr) = parts.next_if(|v| v.len() >= 3) {
        attributes.insert(attr);
    }
    let mut keywords = BTreeMap::new();
    while let Some(key) = parts.next() {
        if key.len() != 2 || !key.as_bytes()[1].is_ascii_alphabetic() {
            return None;
        }
        let mut value = String::new();
        while let Some(part) = parts.next_if(|v| v.len() >= 3) {
            value.push('-');
            value.push_str(part);
        }
        keywords.entry(key).or_insert(value);
    }
    let mut result = String::from("u");
    for attr in attributes {
        result.push('-');
        result.push_str(attr);
    }
    for (key, value) in keywords {
        result.push('-');
        result.push_str(key);
        if value != "-true" {
            result.push_str(&value);
        }
    }
    Some(result)
}

// A transformed extension has an optional language ID, then letter-digit
// keys each followed by one or more subtags of at least three characters.
fn transformed_extension(ext: &str) -> Option<()> {
    let mut parts = ext.split('-').skip(1).peekable();
    let key = |s: &str| matches!(s.as_bytes(), [b'a'..=b'z', b'0'..=b'9']);
    let mut language = Vec::new();
    while let Some(part) = parts.next_if(|part| !key(part)) {
        language.push(part);
    }
    if !language.is_empty() {
        // All parts here have length >= 2, so parsing cannot recurse into an extension.
        Tag::parse(&language.join("-"))?;
    }
    while let Some(field) = parts.next() {
        if !key(field) || parts.next_if(|s| s.len() >= 3).is_none() {
            return None;
        }
        while parts.next_if(|s| s.len() >= 3).is_some() {}
    }
    Some(())
}

impl Tag {
    fn parse(text: &str) -> Option<Self> {
        let lower = text.to_ascii_lowercase();
        let mut parts = lower.split('-').peekable();
        let lang = parts.next()?;
        if !letters(lang) || !matches!(lang.len(), 2 | 3 | 5..=8) {
            return None;
        }
        let script = parts.next_if(|s| s.len() == 4 && letters(s)).map(|s| {
            let mut name = s.to_owned();
            name[..1].make_ascii_uppercase();
            name
        });
        let region = parts
            .next_if(|s| (s.len() == 2 && letters(s)) || (s.len() == 3 && digits(s)))
            .map(str::to_ascii_uppercase);
        let mut variants = Vec::new();
        while let Some(v) = parts.next_if(|s| {
            matches!(s.len(), 5..=8) || (s.len() == 4 && s.as_bytes()[0].is_ascii_digit())
        }) {
            if !v.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return None;
            }
            variants.push(v.to_owned());
        }
        variants.sort_unstable();
        if variants.windows(2).any(|w| w[0] == w[1]) {
            return None;
        }
        let mut extensions = Vec::<String>::new();
        while let Some(key) = parts.next() {
            if key.len() != 1
                || !key.as_bytes()[0].is_ascii_alphanumeric()
                || extensions.iter().any(|s| s.starts_with(key))
            {
                return None;
            }
            let mut ext = key.to_owned();
            while let Some(v) = parts.next_if(|v| key == "x" || v.len() != 1) {
                if !(1..=8).contains(&v.len()) || !v.bytes().all(|c| c.is_ascii_alphanumeric()) {
                    return None;
                }
                ext.push('-');
                ext.push_str(v);
            }
            if ext.len() == 1 {
                return None;
            }
            if key == "t" {
                transformed_extension(&ext)?;
            }
            extensions.push(if key == "u" {
                unicode_extension(&ext)?
            } else {
                ext
            });
        }
        extensions.sort_by_key(|s| (s.starts_with('x'), s.as_bytes()[0]));
        Some(Self {
            language: lang.to_owned(),
            script,
            region,
            variants,
            extensions,
        })
    }

    fn core(&self) -> String {
        std::iter::once(&self.language)
            .chain(&self.script)
            .chain(&self.region)
            .cloned()
            .collect::<Vec<_>>()
            .join("-")
    }

    fn name(&self, base: bool) -> String {
        let mut name = self.core();
        for part in self
            .variants
            .iter()
            .chain(self.extensions.iter().filter(|_| !base))
        {
            name.push('-');
            name.push_str(part);
        }
        name
    }

    fn resolve(&mut self, op: u16) -> Option<()> {
        let resolved = Self::parse(&system::language(&self.core(), op)?)?;
        self.language = resolved.language;
        if op != NEW || self.script.is_none() {
            self.script = resolved.script;
        }
        if op != NEW || resolved.region.is_some() {
            self.region = resolved.region;
        }
        Some(())
    }
}

// The VM owns the global object's slot and events own Object.prototype's.
// WeakMap.prototype is a distinct intrinsic that survives template resets.
#[cfg(system_locale)]
fn prototype_key(vm: &Vm) -> Value {
    Value::from_object(vm.roots.intrinsics.weakmap_proto)
}

pub(crate) fn install(vm: &mut Vm, bytes: &[u8]) -> Result<(), VmError> {
    let view = ibex_bc::verify_module_header(bytes).map_err(|e| VmError::Verify(e.to_string()))?;
    let (locale, names) = crate::artifact::system_intl(&view);
    if !(cfg!(system_locale) && locale || cfg!(system_display_names) && names) {
        return Ok(());
    }
    let mut scope = vm.root_scope();
    let vm = scope.vm();
    let intl = vm.get_global("Intl");
    let intl = if intl.is_undefined() {
        let ptr = alloc_object_with_proto(vm, vm.roots.intrinsics.object_proto, 1)
            .map_err(|_| VmError::OutOfMemory)?;
        Value::from_object(ptr)
    } else {
        intl
    };
    let intl = scope.root(intl);
    #[cfg(system_locale)]
    if locale {
        let vm = scope.vm();
        let module = register_external_native(vm, dispatch);
        let proto = install_class_with_proto(
            vm,
            module,
            "Locale",
            vm.roots.intrinsics.object_proto,
            NEW,
            &[("maximize", MAX), ("minimize", MIN), ("toString", STRING)],
            &[
                ("baseName", BASE),
                ("language", LANGUAGE),
                ("script", SCRIPT),
                ("region", REGION),
            ],
            &[],
        )
        .map_err(|_| VmError::OutOfMemory)?;
        set_host_slot(vm, prototype_key(vm), Value::from_object(proto))
            .map_err(|_| VmError::OutOfMemory)?;
        let target = scope.get_ptr(intl);
        publish(scope.vm(), target, "Locale")?;
    }
    #[cfg(system_display_names)]
    if names {
        let target = scope.get(intl);
        names::install(scope.vm(), target)?;
    }
    let intl = scope.get(intl);
    scope.vm().set_global("Intl", intl)
}

fn publish(vm: &mut Vm, target: HeapPtr32, name: &str) -> Result<(), VmError> {
    let mut scope = vm.root_scope();
    let target = scope.root(Value::from_object(target));
    let ctor = scope.vm().get_global(name);
    let ctor = scope.root(ctor);
    scope.vm().delete_global(name);
    let atom = scope.vm().roots.atoms.intern(name);
    let target = scope.get_ptr(target);
    let ctor = scope.get(ctor);
    put_own_prop_unchecked(scope.vm(), target, atom, ctor).map_err(|_| VmError::OutOfMemory)
}

// A realm shares the first load result across both constructors. Array.prototype
// keeps this private slot alive through collection and template resets.
#[cfg(any(
    windows,
    all(test, target_os = "macos", system_locale, system_display_names)
))]
fn require_icu(vm: &mut Vm, load: impl FnOnce() -> bool) -> Result<(), Value> {
    let key = Value::from_object(vm.roots.intrinsics.array_proto);
    let loaded = match map_get(vm, vm.roots.host_slots, key).and_then(|v| v.as_bool()) {
        Some(loaded) => loaded,
        None => {
            let loaded = load();
            set_host_slot(vm, key, Value::from_bool(loaded)).map_err(|_| oom(vm))?;
            loaded
        }
    };
    if loaded {
        Ok(())
    } else {
        Err(vm.make_type_error("Intl.Locale and Intl.DisplayNames require system ICU (Windows 10 version 1903 or later)"))
    }
}

#[cfg(system_locale)]
fn dispatch(vm: &mut Vm, this: Value, args: &[Value], op: u16) -> Result<Value, Value> {
    let mut scope = vm.root_scope();
    let vm = scope.vm();
    let text = if op == NEW {
        if vm.take_external_new_target().is_none() {
            return Err(vm.make_type_error("Intl.Locale requires new"));
        }
        if args.get(1).is_some_and(|options| !options.is_undefined()) {
            return Err(vm.make_type_error(
                "Intl.Locale options are unsupported. Specify the subtags in the language tag.",
            ));
        }
        let arg = args.first().copied().unwrap_or(Value::UNDEFINED);
        #[cfg(any(windows, all(test, target_os = "macos", system_display_names)))]
        let arg = {
            let root = vm.push_root(arg);
            require_icu(vm, icu::load)?;
            vm.root_at(root)
        };
        if !arg.is_string() && !arg.is_object() {
            return Err(vm.make_type_error("Expected a language tag"));
        }
        to_string_val(vm, arg)?
    } else {
        let receiver = vm.push_root(this);
        let record = host_record(vm, receiver, &[KIND], "Intl.Locale")?;
        let tag = array_get(vm, record, REASON_SLOT);
        if op == STRING {
            return Ok(tag);
        }
        to_string_val(vm, tag)?
    };
    vm.charge_runtime_fuel(text.len() as u64)
        .map_err(|_| Value::UNDEFINED)?;
    let mut tag = Tag::parse(&text).ok_or_else(|| vm.make_range_error("Invalid language tag"))?;
    let field = match op {
        BASE => Some(tag.name(true)),
        LANGUAGE => Some(tag.language),
        SCRIPT => tag.script,
        REGION => tag.region,
        _ => {
            tag.resolve(op)
                .ok_or_else(|| vm.make_range_error("Invalid language tag"))?;
            let key = prototype_key(vm);
            let proto = map_get(vm, vm.roots.host_slots, key)
                .and_then(|p| p.as_ptr())
                .ok_or_else(|| vm.make_type_error("Missing Locale prototype"))?;
            let obj = alloc_object_with_proto(vm, proto, 0).map_err(|_| oom(vm))?;
            let obj = vm.push_root(Value::from_object(obj));
            let s = vm.alloc_str(&tag.name(false)).map_err(|_| oom(vm))?;
            init_host_record(vm, obj, KIND, false, Value::from_string(s))?;
            return Ok(vm.root_at(obj));
        }
    };
    match field {
        Some(text) => vm
            .alloc_str(&text)
            .map(Value::from_string)
            .map_err(|_| oom(vm)),
        None => Ok(Value::UNDEFINED),
    }
}

#[cfg(all(system_locale, system_display_names))]
#[test]
fn locale_install_survives_collection_at_every_allocation() {
    let opts = ibex_compile::CompileOptions {
        return_module_namespace: true,
        ..Default::default()
    };
    let bytes = ibex_compile::compile_module_with_exports(
        "export const region = new Intl.DisplayNames(['en'], {type:'region'}).of(new Intl.Locale('ja').maximize().region)",
        &opts,
    )
    .unwrap();
    let mut vm = Vm::new(Default::default()).unwrap();
    vm.heap.gc_stress = true;
    install(&mut vm, &bytes).unwrap();
    let exports = vm.run_module(bytes).unwrap();
    let atom = vm.roots.atoms.intern("region");
    let region = get_prop_result(&mut vm, exports, atom, None).unwrap();
    assert_eq!(vm.format_value(region), "Japan");
    #[cfg(any(windows, target_os = "macos"))]
    require_icu(&mut vm, || panic!("reloaded ICU")).unwrap();
}

#[cfg(all(system_locale, system_display_names, any(windows, target_os = "macos")))]
#[test]
fn locale_missing_windows_icu_throws_at_first_use() {
    let opts = ibex_compile::CompileOptions {
        return_module_namespace: true,
        ..Default::default()
    };
    let bytes = ibex_compile::compile_module_with_exports(
        r#"
        function error(call) {
            try { call() } catch (e) { return e.name + " " + e.message }
            return "no exception"
        }
        export const locale = error(() => new Intl.Locale('ja'))
        export const names = error(() => new Intl.DisplayNames(['en'], {type:'region'}))
        export const supported = error(() => Intl.DisplayNames.supportedLocalesOf(['en']))
        "#,
        &opts,
    )
    .unwrap();
    let mut vm = Vm::new(Default::default()).unwrap();
    install(&mut vm, &bytes).unwrap();
    assert!(require_icu(&mut vm, || false).is_err());
    assert!(require_icu(&mut vm, || panic!("retried the loader")).is_err());
    let exports = vm.run_module(bytes).unwrap();
    for name in ["locale", "names", "supported"] {
        let atom = vm.roots.atoms.intern(name);
        let value = get_prop_result(&mut vm, exports, atom, None).unwrap();
        let text = vm.format_value(value);
        assert!(
            text.starts_with("TypeError ") && text.contains("Windows 10 version 1903"),
            "{name}: {text}"
        );
    }
}
