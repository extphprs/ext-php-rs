use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::{ItemFn, LitStr};

/// Parses a function and sets the ABI of `ZEND_FASTCALL` for the target.
///
/// The ABI is chosen with `#[cfg]` in the generated code, because a proc macro
/// is compiled for the host, not for the target of the extension.
pub fn parser(input: &ItemFn) -> TokenStream {
    let with_abi = |abi: &str| {
        let mut item = input.clone();
        if let Some(extern_abi) = &mut item.sig.abi {
            extern_abi.name = Some(LitStr::new(abi, Span::call_site()));
        }
        item
    };
    let vectorcall = with_abi("vectorcall");
    let fastcall = with_abi("fastcall");
    let c = with_abi("C");

    quote! {
        #[cfg(windows)]
        #vectorcall
        #[cfg(all(not(windows), target_arch = "x86"))]
        #fastcall
        #[cfg(not(any(windows, target_arch = "x86")))]
        #c
    }
}
