//! Rust dispatch and export macro template (`__exact_try_source!`, `__exact_direct_fns!`,
//! and `__exact_export!`) over [`crate::ir::AppIr`].

use super::{inline_enum_values, rust_type_expr, ProviderSource};
use crate::ir::{AppIr, DirectParamIr, DirectReturnIr, SourceIr, SourceParamKind, StreamMode};
use crate::rust_naming::{field_name, type_name};
use std::fmt::Write as _;

pub(super) fn emit_export_macros(out: &mut String, ir: &AppIr, symbol: &str) -> Result<(), String> {
    let prefix = ir
        .sources
        .iter()
        .find(|s| s.exported)
        .and_then(|s| s.name.strip_suffix(s.method()))
        .unwrap_or("");
    let source_literal = if prefix.is_empty() {
        "::core::stringify!($source)".to_string()
    } else {
        format!("::core::concat!({prefix:?}, ::core::stringify!($source))")
    };
    out.push_str("#[doc(hidden)]\n#[macro_export]\nmacro_rules! __exact_try_source {\n");
    for src in &ir.sources {
        if src.exported {
            if let Some(provider) = src.provider {
                let mode = src.stream.map(|stream| stream.mode);
                let expected = match provider {
                    ProviderSource::Operation if mode.is_some() => Some("no stream argument"),
                    ProviderSource::Latest if mode != Some(StreamMode::Latest) => Some("Stream<T>"),
                    ProviderSource::Lossless(_) | ProviderSource::Recent(_)
                        if mode != Some(StreamMode::Every) =>
                    {
                        Some("EveryStream<T>")
                    }
                    _ => None,
                };
                if let Some(arg) = expected {
                    return Err(format!(
                        "The declaration of `{}` in module.contract requires {arg}",
                        src.name
                    ));
                }
            }
        }
        if src.active {
            emit_active_source_arm(out, src);
        } else {
            let method = field_name(src.method());
            writeln!(
                out,
                "    ({} => $app:ty, $tok:ident, $_source:expr, $_this:expr, $_args:expr, $_tables:expr) => {{{{\n        \
                     #[allow(non_snake_case)]\n        \
                     let $tok = <$app>::{method};\n        \
                     let _ = $tok;\n        \
                     ::core::option::Option::None::<::exact_app::__private::Answering>\n    \
                 }}}};",
                src.method()
            )
            .unwrap();
        }
    }
    out.push_str(
        "    ($other:ident => $app:ty, $tok:ident, $_source:expr, $_this:expr, $_args:expr, $_tables:expr) => {{\n        \
             #[allow(non_snake_case)]\n        \
             let $tok = <$app>::$tok;\n        \
             let _ = $tok;\n        \
             ::core::option::Option::None::<::exact_app::__private::Answering>\n    \
         }};\n}\n\n",
    );

    emit_direct_macro(out, ir);

    out.push_str(
        &"#[doc(hidden)]\n#[macro_export]\nmacro_rules! __exact_export {\n    \
             (direct: $($direct:ident),+ $(,)?) => {\n        \
                 const _: () = {\n            \
                     $crate::__exact_direct_fns!($($direct),+);\n            \
                     fn exact_app_library() -> *const ::exact_app::abi::Library {\n                \
                         static LIBRARY: ::std::sync::OnceLock<::exact_app::abi::Library> = ::std::sync::OnceLock::new();\n                \
                         LIBRARY.get_or_init(|| ::exact_app::__private::library::<::exact_app::__private::DirectOnly>(\n                    \
                             ::exact_app::__private::exports_with_functions(&[], __EXACT_DIRECT_DIGESTS),\n                    \
                             __EXACT_DIRECT_FUNCTIONS,\n                \
                         ))\n            \
                     }\n            \
                     #[cfg(not(target_arch = \"wasm32\"))]\n            \
                     #[no_mangle]\n            \
                     pub extern \"C\" fn exact_library_rust(_: *const ::exact_app::abi::Platform) -> *const ::exact_app::abi::Library {\n                \
                         exact_app_library()\n            \
                     }\n            \
                     #[cfg(target_arch = \"wasm32\")]\n            \
                     ::exact_app::export_wasm!(::exact_app::__private::DirectOnly, exact_app_library);\n        \
                 };\n    \
             };\n    \
             ($app:ty : $($source:ident),* $(,)? ; $($direct:ident),+ $(,)?) => {\n        \
                 const _: () = {\n            \
                     #[derive(::core::default::Default)]\n            \
                     struct __ExactApp($app);\n            \
                     impl ::exact_app::__private::App for __ExactApp {\n                \
                         fn call(\n                    \
                             self: ::std::rc::Rc<Self>,\n                    \
                             source: &::core::primitive::str,\n                    \
                             mut args: ::std::vec::Vec<::exact_app::__private::Value>,\n                    \
                             mut tables: ::std::vec::Vec<::exact_app::__private::RawTable>,\n                \
                         ) -> ::exact_app::__private::Answering {\n                    \
                             let __this = self;\n                    \
                             $(\n                        \
                                 if let ::core::option::Option::Some(__ans) = $crate::__exact_try_source!(\n                            \
                                     $source => $app, $source, source, &__this, &mut args, &mut tables\n                        \
                                 ) {\n                            \
                                     return __ans;\n                        \
                                 }\n                    \
                             )*\n                    \
                             let __unknown = ::std::borrow::ToOwned::to_owned(source);\n                    \
                             ::std::boxed::Box::pin(async move {\n                        \
                                 ::core::result::Result::Err(::exact_app::Error::code(\"E_UNKNOWN\", __unknown))\n                    \
                             })\n                \
                         }\n            \
                     }\n            \
                     $crate::__exact_direct_fns!($($direct),+);\n            \
                     fn exact_app_library() -> *const ::exact_app::abi::Library {\n                \
                         static LIBRARY: ::std::sync::OnceLock<::exact_app::abi::Library> = ::std::sync::OnceLock::new();\n                \
                         LIBRARY.get_or_init(|| ::exact_app::__private::library::<__ExactApp>(\n                    \
                             ::exact_app::__private::exports_with_functions(&[$(::core::stringify!($source)),*], __EXACT_DIRECT_DIGESTS),\n                    \
                             __EXACT_DIRECT_FUNCTIONS,\n                \
                         ))\n            \
                     }\n            \
                     #[cfg(not(target_arch = \"wasm32\"))]\n            \
                     #[no_mangle]\n            \
                     pub extern \"C\" fn exact_library_rust(_: *const ::exact_app::abi::Platform) -> *const ::exact_app::abi::Library {\n                \
                         exact_app_library()\n            \
                     }\n            \
                     #[cfg(target_arch = \"wasm32\")]\n            \
                     ::exact_app::export_wasm!(__ExactApp, exact_app_library);\n        \
                 };\n    \
             };\n    \
             ($app:ty : $($source:ident),+ $(,)?) => {\n        \
                 const _: () = {\n            \
                     #[derive(::core::default::Default)]\n            \
                     struct __ExactApp($app);\n            \
                     impl ::exact_app::__private::App for __ExactApp {\n                \
                         fn call(\n                    \
                             self: ::std::rc::Rc<Self>,\n                    \
                             source: &::core::primitive::str,\n                    \
                             mut args: ::std::vec::Vec<::exact_app::__private::Value>,\n                    \
                             mut tables: ::std::vec::Vec<::exact_app::__private::RawTable>,\n                \
                         ) -> ::exact_app::__private::Answering {\n                    \
                             let __this = self;\n                    \
                             $(\n                        \
                                 if let ::core::option::Option::Some(__ans) = $crate::__exact_try_source!(\n                            \
                                     $source => $app, $source, source, &__this, &mut args, &mut tables\n                        \
                                 ) {\n                            \
                                     return __ans;\n                        \
                                 }\n                    \
                             )*\n                    \
                             let __unknown = ::std::borrow::ToOwned::to_owned(source);\n                    \
                             ::std::boxed::Box::pin(async move {\n                        \
                                 ::core::result::Result::Err(::exact_app::Error::code(\"E_UNKNOWN\", __unknown))\n                    \
                             })\n                \
                         }\n            \
                     }\n            \
                     fn exact_app_library() -> *const ::exact_app::abi::Library {\n                \
                         static LIBRARY: ::std::sync::OnceLock<::exact_app::abi::Library> = ::std::sync::OnceLock::new();\n                \
                         LIBRARY.get_or_init(|| ::exact_app::__private::library::<__ExactApp>(\n                    \
                             ::exact_app::__private::exports(&[$(::core::stringify!($source)),*]),\n                    \
                             &[],\n                \
                         ))\n            \
                     }\n            \
                     #[cfg(not(target_arch = \"wasm32\"))]\n            \
                     #[no_mangle]\n            \
                     pub extern \"C\" fn exact_library_rust(_: *const ::exact_app::abi::Platform) -> *const ::exact_app::abi::Library {\n                \
                         exact_app_library()\n            \
                     }\n            \
                     #[cfg(target_arch = \"wasm32\")]\n            \
                     ::exact_app::export_wasm!(__ExactApp, exact_app_library);\n        \
                 };\n    \
             };\n\
         }\n".replace("exact_library_rust", symbol).replace("::core::stringify!($source)", &source_literal),
    );
    Ok(())
}

fn emit_active_source_arm(out: &mut String, src: &SourceIr) {
    let source_name = src.method();
    let wire_name = src.name.as_str();
    let method = field_name(source_name);
    let returns_table = src.ret_table.is_some();
    let ret_ty = match &src.ret_table {
        Some(table) => format!("::exact_app::Table<$crate::{}>", type_name(&table.name)),
        None => rust_type_expr(src.ret.as_ref().expect("active source ret"), "$crate::"),
    };

    writeln!(
        out,
        "    ({source_name} => $app:ty, $tok:ident, $source:expr, $this:expr, $args:expr, $tables:expr) => {{{{\n        \
             if $source == {wire_name:?} {{\n            \
                 let __args = ::core::mem::take($args);\n            \
                 let __tables = ::core::mem::take($tables);\n            \
                 if __args.len() != {}usize || __tables.len() != {}usize {{\n                \
                     ::core::option::Option::Some(::std::boxed::Box::pin(async {{\n                    \
                         ::core::result::Result::Err(::exact_app::Error::code(\"E_ARGS\", \"wrong argument count for `{source_name}`\"))\n                \
                     }}) as ::exact_app::__private::Answering)\n            \
                 }} else {{",
        src.scalar_count, src.table_count
    )
    .unwrap();

    if src.scalar_count > 0 {
        writeln!(out, "                let mut __args = __args.into_iter();").unwrap();
    }
    if src.table_count > 0 {
        writeln!(
            out,
            "                let mut __tables = __tables.into_iter();"
        )
        .unwrap();
    }

    let mut sig_params = String::new();
    let mut call_args = String::new();
    for p in &src.params {
        let idx = p.index;
        let rty = match &p.kind {
            SourceParamKind::Table { record, .. } => {
                let rty = format!("::exact_app::Table<$crate::{}>", type_name(record));
                writeln!(
                    out,
                    "                let __a{idx}: {rty} = match ::exact_app::Table::from_raw(__tables.next().unwrap()) {{\n                    \
                         ::core::result::Result::Ok(v) => v,\n                    \
                         ::core::result::Result::Err(err) => return ::std::boxed::Box::pin(async move {{ ::core::result::Result::Err(err) }}) as ::exact_app::__private::Answering,\n                \
                     }};"
                )
                .unwrap();
                rty
            }
            SourceParamKind::Value(ty) => {
                let rty = rust_type_expr(ty, "$crate::");
                if let Some((allowed, optional)) = inline_enum_values(ty) {
                    let check = if optional {
                        format!(
                            "if let ::core::option::Option::Some(ref s) = v {{ if !{allowed:?}.contains(&s.as_str()) {{ return ::std::boxed::Box::pin(async {{ ::core::result::Result::Err(::exact_app::Error::code(\"E_ARGS\", \"bad enum argument for `{source_name}`\")) }}); }} }}"
                        )
                    } else {
                        format!(
                            "if !{allowed:?}.contains(&v.as_str()) {{ return ::std::boxed::Box::pin(async {{ ::core::result::Result::Err(::exact_app::Error::code(\"E_ARGS\", \"bad enum argument for `{source_name}`\")) }}); }}"
                        )
                    };
                    writeln!(
                        out,
                        "                let __a{idx}: {rty} = match <{rty} as ::exact_app::__private::ContractValue>::from_value(&__args.next().unwrap()) {{\n                    \
                             ::core::option::Option::Some(v) => {{ {check} v }}\n                    \
                             ::core::option::Option::None => return ::std::boxed::Box::pin(async {{\n                        \
                                 ::core::result::Result::Err(::exact_app::Error::code(\"E_ARGS\", \"wrong argument type for `{source_name}`\"))\n                    \
                             }}) as ::exact_app::__private::Answering,\n                \
                         }};"
                    )
                    .unwrap();
                } else {
                    writeln!(
                        out,
                        "                let __a{idx}: {rty} = match <{rty} as ::exact_app::__private::ContractValue>::from_value(&__args.next().unwrap()) {{\n                    \
                             ::core::option::Option::Some(v) => v,\n                    \
                             ::core::option::Option::None => return ::std::boxed::Box::pin(async {{\n                        \
                                 ::core::result::Result::Err(::exact_app::Error::code(\"E_ARGS\", \"wrong argument type for `{source_name}`\"))\n                    \
                             }}) as ::exact_app::__private::Answering,\n                \
                         }};"
                    )
                    .unwrap();
                }
                rty
            }
        };
        write!(sig_params, ", __a{idx}: {rty}").unwrap();
        write!(call_args, ", __a{idx}").unwrap();
    }

    if let Some(stream_info) = src.stream {
        let elem_ty = if stream_info.is_bytes {
            "::exact_app::Bytes".to_owned()
        } else {
            ret_ty
        };
        let mode_ty = match stream_info.mode {
            StreamMode::Latest => "::exact_app::Latest",
            StreamMode::Every => "::exact_app::Every",
        };
        let stream_ty = format!("::exact_app::Stream<{elem_ty}, {mode_ty}>");
        let open = match src.provider {
            Some(ProviderSource::Lossless(n)) => format!("open_with_capacity({n})"),
            Some(ProviderSource::Recent(n)) => format!("open_recent({n})"),
            _ => "open_for_current_call()".to_owned(),
        };
        let stream_call_args = format!("{call_args}, __out");
        let stream_method_call = if method == source_name {
            let n = src.params.len();
            if n == 0 {
                "let $tok = __app; let $tok = $tok.$tok(__out); $tok".to_owned()
            } else {
                let mut tuple_items: Vec<String> = (0..n).map(|i| format!("__a{i}")).collect();
                tuple_items.push("__out".to_owned());
                let tuple = tuple_items.join(", ");
                let fields = (0..=n)
                    .map(|i| format!("$tok.{i}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("let $tok = ({tuple}); let $tok = __app.$tok({fields}); $tok")
            }
        } else {
            let args_list: Vec<String> = (0..src.params.len())
                .map(|i| format!("__a{i}"))
                .chain(std::iter::once("__out".to_owned()))
                .collect();
            format!("__app.{method}({})", args_list.join(", "))
        };
        writeln!(
            out,
            "                #[allow(non_snake_case)]\n                \
                 fn __call<'__a>(__app: &'__a $app{sig_params}, __out: {stream_ty}) -> impl ::core::future::Future<Output = impl ::exact_app::__private::IntoStreamOutcome> + '__a {{\n                    \
                     {stream_method_call}\n                \
                 }}\n                \
                 let __app = ::std::rc::Rc::clone($this);\n                \
                 let __out = <{stream_ty}>::{open};\n                \
                 ::core::option::Option::Some(::std::boxed::Box::pin(async move {{\n                    \
                     let __res = __call(&__app.0{stream_call_args}).await;\n                    \
                     ::exact_app::__private::IntoStreamOutcome::into_stream_outcome(__res)?;\n                    \
                     ::core::result::Result::Ok(::exact_app::__private::Answer::StreamDone)\n                \
                 }}) as ::exact_app::__private::Answering)\n            \
             }}\n        \
         }} else {{\n            \
             ::core::option::Option::None\n        \
         }}\n    }}}};"
        )
        .unwrap();
        return;
    }

    let method_call = if method == source_name {
        match src.params.len() {
            0 => "let $tok = __app; let $tok = $tok.$tok(); $tok".to_owned(),
            1 => "let $tok = __a0; let $tok = __app.$tok($tok); $tok".to_owned(),
            n => {
                let tuple = (0..n)
                    .map(|i| format!("__a{i}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let fields = (0..n)
                    .map(|i| format!("$tok.{i}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("let $tok = ({tuple}); let $tok = __app.$tok({fields}); $tok")
            }
        }
    } else {
        match src.params.len() {
            0 => format!("let $tok = __app; let $tok = $tok.{method}(); $tok"),
            1 => format!("let $tok = __a0; let $tok = __app.{method}($tok); $tok"),
            n => {
                let tuple = (0..n)
                    .map(|i| format!("__a{i}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let fields = (0..n)
                    .map(|i| format!("$tok.{i}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("let $tok = ({tuple}); let $tok = __app.{method}({fields}); $tok")
            }
        }
    };

    let answer_expr = if returns_table {
        "::exact_app::__private::Answer::Table(__ans.into_answer())"
    } else {
        "::exact_app::__private::Answer::Value(::exact_app::__private::ContractValue::to_value(&__ans))"
    };

    writeln!(
        out,
        "                #[allow(non_snake_case)]\n                \
             fn __call<'__a>(__app: &'__a $app{sig_params}) -> impl ::core::future::Future<Output = ::core::result::Result<{ret_ty}, ::exact_app::Error>> + '__a {{\n                    \
                 {method_call}\n                \
             }}\n                \
             let __app = ::std::rc::Rc::clone($this);\n                \
             ::core::option::Option::Some(::std::boxed::Box::pin(async move {{\n                    \
                 let __ans = __call(&__app.0{call_args}).await?;\n                    \
                 ::core::result::Result::Ok({answer_expr})\n                \
             }}) as ::exact_app::__private::Answering)\n            \
         }}\n        \
     }} else {{\n            \
         ::core::option::Option::None\n        \
     }}\n    }}}};"
    )
    .unwrap();
}

fn emit_direct_macro(out: &mut String, ir: &AppIr) {
    out.push_str("#[doc(hidden)]\n#[macro_export]\nmacro_rules! __exact_direct_fns {\n");
    if ir.direct_functions.is_empty() {
        out.push_str(
            "    ($($direct:ident),*) => {\n        \
                 const __EXACT_DIRECT_DIGESTS: &[(&::core::primitive::str, &::core::primitive::str)] = &[];\n        \
                 const __EXACT_DIRECT_FUNCTIONS: &[::exact_app::__private::Function] = &[];\n    \
             };\n}\n\n",
        );
        return;
    }

    let mut wrappers = String::new();
    let mut fn_ptrs = String::new();
    let mut digests = String::new();
    for func in &ir.direct_functions {
        let name = &func.name;
        let (ret_ty, write_out) = match &func.ret {
            DirectReturnIr::Number => (
                "::core::primitive::f64".to_owned(),
                "unsafe { out.cast::<::core::primitive::f64>().write(v) }".to_owned(),
            ),
            DirectReturnIr::Bool => (
                "::core::primitive::bool".to_owned(),
                "unsafe { out.cast::<::core::primitive::bool>().write(v) }".to_owned(),
            ),
            DirectReturnIr::Record { name, .. } => {
                let ty = format!("$crate::{}", type_name(name));
                (
                    ty.clone(),
                    format!("unsafe {{ out.cast::<{ty}>().write(v) }}"),
                )
            }
            DirectReturnIr::Table { record, .. } => {
                let ty = format!("::exact_app::Table<$crate::{}>", type_name(record));
                (
                    ty,
                    "unsafe { out.cast::<::exact_app::abi::View>().write(v.into_direct_view()) }"
                        .to_owned(),
                )
            }
            DirectReturnIr::Unit => ("()".to_owned(), "let _ = v".to_owned()),
            DirectReturnIr::String if func.decoder() => (
                "::std::vec::Vec<u8>".to_owned(),
                "unsafe { out.cast::<::exact_app::abi::View>().write(::exact_app::slab::bytes_into_direct_view(v)) }".to_owned(),
            ),
            DirectReturnIr::String => (
                "::std::string::String".to_owned(),
                "unsafe { out.cast::<::exact_app::abi::View>().write(::exact_app::slab::string_into_direct_view(v)) }"
                    .to_owned(),
            ),
        };
        let fn_ret = if func.fallible {
            format!("::core::result::Result<{ret_ty}, ::core::primitive::i32>")
        } else {
            ret_ty.clone()
        };
        let (mut lts, mut param_tys, mut reads) = (Vec::new(), Vec::new(), String::new());
        for (i, p) in func.params.iter().enumerate() {
            match p {
                DirectParamIr::Table { record, owned, .. } => {
                    let rname = type_name(record);
                    if *owned {
                        param_tys.push(format!("::exact_app::Table<$crate::{rname}>"));
                        writeln!(
                            reads,
                            "                let a{i} = unsafe {{ ::exact_app::Table::<$crate::{rname}>::from_direct(&(*args.add({i})).view) }}?;"
                        )
                        .unwrap();
                    } else {
                        let lt = format!("'a{}", lts.len());
                        param_tys.push(format!("::exact_app::Rows<{lt}, $crate::{rname}>"));
                        lts.push(lt);
                        writeln!(
                            reads,
                            "                let a{i} = unsafe {{ ::exact_app::Rows::<$crate::{rname}>::open_direct(&(*args.add({i})).view) }}?;"
                        )
                        .unwrap();
                    }
                }
                DirectParamIr::Number => {
                    param_tys.push("::core::primitive::f64".into());
                    writeln!(
                        reads,
                        "                let a{i} = unsafe {{ (*args.add({i})).number }};"
                    )
                    .unwrap();
                }
                DirectParamIr::Bool => {
                    param_tys.push("::core::primitive::bool".into());
                    writeln!(
                        reads,
                        "                let a{i} = unsafe {{ (*args.add({i})).boolean != 0 }};"
                    )
                    .unwrap();
                }
                DirectParamIr::String if func.decoder() => {
                    param_tys.push("&'a [u8]".into());
                    lts.push("'a".to_owned());
                    writeln!(reads, "                let a{i} = unsafe {{ ::exact_app::slab::read_bytes_arg(&(*args.add({i})).bytes) }}?;").unwrap();
                }
                DirectParamIr::String => {
                    let lt = format!("'a{}", lts.len());
                    param_tys.push(format!("&{lt} ::core::primitive::str"));
                    lts.push(lt);
                    writeln!(
                        reads,
                        "                let a{i} = unsafe {{ ::exact_app::slab::read_str_arg(&(*args.add({i})).bytes) }}?;"
                    )
                    .unwrap();
                }
            }
        }
        let for_lt = if lts.is_empty() {
            String::new()
        } else {
            format!("for<{}> ", lts.join(", "))
        };
        let null_check = if matches!(func.ret, DirectReturnIr::Unit) {
            if func.params.is_empty() {
                "false"
            } else {
                "args.is_null()"
            }
        } else if func.params.is_empty() {
            "out.is_null()"
        } else {
            "args.is_null() || out.is_null()"
        };
        let call_args = (0..func.params.len())
            .map(|i| format!("a{i}"))
            .collect::<Vec<_>>()
            .join(", ");
        let call = if func.fallible {
            format!("{name}({call_args})")
        } else {
            format!("::core::result::Result::Ok({name}({call_args}))")
        };
        writeln!(
            wrappers,
            "        unsafe extern \"C\" fn __exact_direct_{name}(args: *const ::exact_app::abi::DirectArg, out: *mut ::core::ffi::c_void) -> ::core::primitive::i32 {{\n            \
                 let _sig: {for_lt}fn({}) -> {fn_ret} = {name};\n            \
                 if {null_check} {{ return ::exact_app::slab::ERR_INVALID; }}\n            \
                 match ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(|| -> ::core::result::Result<{ret_ty}, ::core::primitive::i32> {{\n{reads}                {call}\n            }})) {{\n                \
                     ::core::result::Result::Ok(::core::result::Result::Ok(v)) => {{ {write_out}; 0 }}\n                \
                     ::core::result::Result::Ok(::core::result::Result::Err(c)) => if c == 0 {{ 1 }} else {{ c }},\n                \
                     ::core::result::Result::Err(payload) => {{ ::core::mem::forget(payload); ::exact_app::slab::ERR_PANIC }}\n            \
                 }}\n        \
             }}\n        \
             #[cfg(target_arch = \"wasm32\")]\n        \
             #[no_mangle]\n        \
             pub unsafe extern \"C\" fn exact_function_{name}(args: *const ::exact_app::abi::DirectArg, out: *mut ::core::ffi::c_void) -> ::core::primitive::i32 {{\n            \
                 unsafe {{ __exact_direct_{name}(args, out) }}\n        \
             }}",
            param_tys.join(", ")
        )
        .unwrap();
        writeln!(
            fn_ptrs,
            "            ::exact_app::__private::Function(__exact_direct_{name} as ::exact_app::abi::DirectFn as *const ::core::ffi::c_void),"
        )
        .unwrap();
        write!(digests, "({:?}, {:?}), ", func.export, func.digest).unwrap();
    }

    writeln!(
        out,
        "    ($($direct:ident),+) => {{\n{wrappers}\n        \
             const __EXACT_DIRECT_DIGESTS: &[(&::core::primitive::str, &::core::primitive::str)] = &[{digests}];\n        \
             static __EXACT_DIRECT_FUNCTIONS_DATA: [::exact_app::__private::Function; {}] = [\n{fn_ptrs}        ];\n        \
             const __EXACT_DIRECT_FUNCTIONS: &[::exact_app::__private::Function] = &__EXACT_DIRECT_FUNCTIONS_DATA;\n    \
         }};\n}}\n",
        ir.direct_functions.len()
    )
    .unwrap();
}
