use std::collections::HashMap;

use anyhow::{Context, Result, bail};
use syn::{
    Abi, File, FnArg, ForeignItem, GenericArgument, Item, PathArguments, ReturnType, Type,
    TypeBareFn, UseTree, visit::Visit,
};

const INTEGERS: &[&str] = &[
    "bool",
    "u8",
    "u16",
    "u32",
    "u64",
    "usize",
    "i8",
    "i16",
    "i32",
    "i64",
    "isize",
    "c_char",
    "c_schar",
    "c_uchar",
    "c_short",
    "c_ushort",
    "c_int",
    "c_uint",
    "c_long",
    "c_ulong",
    "c_longlong",
    "c_ulonglong",
];

/// Replaces `extern "vectorcall"` in bindgen output with `abi`.
///
/// PHP built with MSVC uses `__vectorcall` for `ZEND_FASTCALL` functions. For
/// signatures that only take and return integers and pointers, `__vectorcall`
/// passes arguments like the C ABI on `x86_64` and like `fastcall` on x86, which
/// both work on stable Rust.
///
/// # Errors
///
/// Returns an error if the bindings do not parse, or if a `vectorcall`
/// signature takes or returns anything other than integers and pointers.
pub fn replace_vectorcall_abi(bindings: &str, abi: &str) -> Result<String> {
    let file = syn::parse_file(bindings).context("Failed to parse the generated bindings")?;
    let aliases = Aliases {
        types: file
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Type(alias) => Some((alias.ident.to_string(), &*alias.ty)),
                _ => None,
            })
            .collect(),
        renames: file
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Use(item) => Some(renames_in(&item.tree)),
                _ => None,
            })
            .flatten()
            .collect(),
    };

    let unsupported: Vec<String> = vectorcall_signatures(&file)
        .into_iter()
        .filter(|(_, types)| !types.iter().all(|ty| is_integer_or_pointer(ty, &aliases)))
        .map(|(name, _)| name)
        .collect();
    if !unsupported.is_empty() {
        bail!(
            "These Zend fastcall signatures take or return values other than integers and pointers, so `extern \"{abi}\"` cannot stand in for `__vectorcall`: {}",
            unsupported.join(", ")
        );
    }

    Ok(bindings.replace("extern \"vectorcall\"", &format!("extern \"{abi}\"")))
}

struct Aliases<'a> {
    types: HashMap<String, &'a Type>,
    renames: HashMap<String, String>,
}

fn renames_in(tree: &UseTree) -> Vec<(String, String)> {
    match tree {
        UseTree::Path(path) => renames_in(&path.tree),
        UseTree::Rename(rename) => vec![(rename.rename.to_string(), rename.ident.to_string())],
        UseTree::Group(group) => group.items.iter().flat_map(renames_in).collect(),
        UseTree::Name(_) | UseTree::Glob(_) => Vec::new(),
    }
}

fn vectorcall_signatures(file: &File) -> Vec<(String, Vec<&Type>)> {
    let mut signatures = Vec::new();
    for item in &file.items {
        if let Item::ForeignMod(block) = item
            && is_vectorcall(Some(&block.abi))
        {
            for foreign in &block.items {
                if let ForeignItem::Fn(function) = foreign {
                    let params = function.sig.inputs.iter().filter_map(|arg| match arg {
                        FnArg::Typed(param) => Some(&*param.ty),
                        FnArg::Receiver(_) => None,
                    });
                    signatures.push((
                        function.sig.ident.to_string(),
                        params.chain(return_type(&function.sig.output)).collect(),
                    ));
                }
            }
        }

        let mut pointers = VectorcallPointers::default();
        pointers.visit_item(item);
        for pointer in pointers.0 {
            signatures.push((
                item_name(item),
                pointer
                    .inputs
                    .iter()
                    .map(|arg| &arg.ty)
                    .chain(return_type(&pointer.output))
                    .collect(),
            ));
        }
    }
    signatures
}

#[derive(Default)]
struct VectorcallPointers<'ast>(Vec<&'ast TypeBareFn>);

impl<'ast> Visit<'ast> for VectorcallPointers<'ast> {
    fn visit_type_bare_fn(&mut self, pointer: &'ast TypeBareFn) {
        if is_vectorcall(pointer.abi.as_ref()) {
            self.0.push(pointer);
        }
        syn::visit::visit_type_bare_fn(self, pointer);
    }
}

fn is_vectorcall(abi: Option<&Abi>) -> bool {
    abi.and_then(|abi| abi.name.as_ref())
        .is_some_and(|name| name.value() == "vectorcall")
}

fn return_type(output: &ReturnType) -> Option<&Type> {
    match output {
        ReturnType::Default => None,
        ReturnType::Type(_, ty) => Some(ty),
    }
}

fn item_name(item: &Item) -> String {
    match item {
        Item::Type(alias) => alias.ident.to_string(),
        Item::Struct(structure) => structure.ident.to_string(),
        Item::Union(union) => union.ident.to_string(),
        Item::Fn(function) => function.sig.ident.to_string(),
        Item::Static(item) => item.ident.to_string(),
        Item::Const(item) => item.ident.to_string(),
        _ => "<unnamed item>".to_owned(),
    }
}

fn is_integer_or_pointer(ty: &Type, aliases: &Aliases) -> bool {
    match ty {
        Type::Ptr(_) | Type::BareFn(_) => true,
        Type::Tuple(tuple) => tuple.elems.is_empty(),
        Type::Path(path) => {
            let Some(last) = path.path.segments.last() else {
                return false;
            };
            let mut name = last.ident.to_string();
            while let Some(target) = aliases.renames.get(&name) {
                name.clone_from(target);
            }
            if INTEGERS.contains(&name.as_str()) {
                return true;
            }
            if name == "Option" {
                return matches!(
                    &last.arguments,
                    PathArguments::AngleBracketed(args)
                        if matches!(args.args.first(), Some(GenericArgument::Type(Type::BareFn(_))))
                );
            }
            aliases
                .types
                .get(&name)
                .is_some_and(|target| is_integer_or_pointer(target, aliases))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::replace_vectorcall_abi;

    #[test]
    fn rewrites_vectorcall_blocks_and_function_pointers() {
        let bindings = r#"
            pub type zend_ulong = u64;
            pub type zif_handler = ::std::option::Option<
                unsafe extern "vectorcall" fn(execute_data: *mut zend_execute_data, return_value: *mut zval),
            >;
            unsafe extern "vectorcall" {
                #[link_name = "\u{1}zend_hash_index_find@@16"]
                pub fn zend_hash_index_find(ht: *const HashTable, h: zend_ulong) -> *mut zval;
                pub fn zend_is_true(op: *const zval) -> bool;
                pub fn zend_hash_clean(ht: *mut HashTable);
            }
            unsafe extern "C" {
                pub fn zend_strtod(s00: *const ::std::os::raw::c_char, se: *mut *const ::std::os::raw::c_char) -> f64;
            }
        "#;

        let rewritten = replace_vectorcall_abi(bindings, "C").unwrap();

        assert!(!rewritten.contains("vectorcall\""));
        assert_eq!(rewritten.matches("extern \"C\"").count(), 3);
        assert!(rewritten.contains("\\u{1}zend_hash_index_find@@16"));
    }

    #[test]
    fn follows_renamed_use_aliases() {
        let bindings = r#"
            pub type ZEND_RESULT_CODE = ::std::os::raw::c_int;
            pub use self::ZEND_RESULT_CODE as zend_result;
            unsafe extern "vectorcall" {
                pub fn zend_hash_del(ht: *mut HashTable, key: *mut zend_string) -> zend_result;
            }
        "#;

        let rewritten = replace_vectorcall_abi(bindings, "C").unwrap();

        assert!(rewritten.contains("unsafe extern \"C\""));
    }

    #[test]
    fn rewrites_to_fastcall() {
        let bindings =
            r#"unsafe extern "vectorcall" { pub fn zend_hash_clean(ht: *mut HashTable); }"#;

        let rewritten = replace_vectorcall_abi(bindings, "fastcall").unwrap();

        assert_eq!(
            rewritten,
            r#"unsafe extern "fastcall" { pub fn zend_hash_clean(ht: *mut HashTable); }"#
        );
    }

    #[test]
    fn rejects_float_parameter() {
        let bindings =
            r#"unsafe extern "vectorcall" { pub fn takes_double(ht: *mut HashTable, d: f64); }"#;

        let error = replace_vectorcall_abi(bindings, "C").unwrap_err();

        assert!(error.to_string().contains("takes_double"));
    }

    #[test]
    fn rejects_float_behind_alias() {
        let bindings = r#"
            pub type zend_double = f64;
            unsafe extern "vectorcall" { pub fn returns_double() -> zend_double; }
        "#;

        let error = replace_vectorcall_abi(bindings, "C").unwrap_err();

        assert!(error.to_string().contains("returns_double"));
    }

    #[test]
    fn rejects_struct_passed_by_value() {
        let bindings = r#"
            #[repr(C)]
            pub struct Pair { pub a: f32, pub b: f32 }
            pub type pair_callback = ::std::option::Option<unsafe extern "vectorcall" fn(pair: Pair)>;
        "#;

        let error = replace_vectorcall_abi(bindings, "C").unwrap_err();

        assert!(error.to_string().contains("pair_callback"));
    }
}
