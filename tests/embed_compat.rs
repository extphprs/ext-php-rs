//! The custom SAPI items keep their old paths in `ext_php_rs::embed`.
//!
//! Each check compiles only if the old path names the same item as the new
//! path in `ext_php_rs::sapi`: two different functions or types do not unify.

use std::marker::PhantomData;

use ext_php_rs::{embed, sapi};

fn same<T>(_: T, _: T) {}

fn same_type<A, B>()
where
    PhantomData<A>: SameAs<B>,
{
}

trait SameAs<T> {}
impl<T> SameAs<T> for PhantomData<T> {}

fn needs_embed_sapi<T: embed::Sapi>() {}
fn sapi_is_embed_sapi<T: sapi::Sapi>() {
    needs_embed_sapi::<T>();
}

fn needs_embed_context<T: embed::ServerContext>() {}
fn context_is_embed_context<T: sapi::ServerContext>() {
    needs_embed_context::<T>();
}

fn describe(error: &embed::EmbedError) -> &'static str {
    match error {
        embed::EmbedError::ExecuteError(_) => "execute",
        embed::EmbedError::ExecuteScriptError => "execute script",
        embed::EmbedError::InvalidEvalString(_) => "invalid eval string",
        embed::EmbedError::InvalidPath => "invalid path",
        embed::EmbedError::CatchError(_) => "catch",
        _ => "other",
    }
}

#[test]
fn embed_types_are_the_sapi_types() {
    same_type::<embed::EmbedError, sapi::ScriptError>();
    same_type::<embed::PhpThreadGuard, sapi::PhpThreadGuard>();
    same_type::<embed::RequestInfo, sapi::RequestInfo>();
    same_type::<embed::SapiHeader, sapi::SapiHeader>();
    same_type::<embed::SapiHeaders, sapi::SapiHeaders>();
    same_type::<embed::SapiModule, sapi::SapiModule>();
    same_type::<embed::SendHeadersResult, sapi::SendHeadersResult>();
    same_type::<embed::ServerVarRegistrar, sapi::ServerVarRegistrar>();
    same_type::<embed::WorkerError, sapi::WorkerError>();
}

#[test]
fn embed_traits_are_the_sapi_traits() {
    struct Ctx;
    impl sapi::ServerContext for Ctx {
        fn init_request_info(&self, _: &mut sapi::RequestInfo) {}
        fn read_post(&mut self, _: &mut [u8]) -> usize {
            0
        }
        fn read_cookies(&self) -> Option<&str> {
            None
        }
        fn finish_request(&mut self) -> bool {
            true
        }
        fn is_request_finished(&self) -> bool {
            true
        }
    }
    struct MySapi;
    impl sapi::Sapi for MySapi {
        type Context = Ctx;
        fn name() -> &'static str {
            "compat"
        }
        fn pretty_name() -> &'static str {
            "Compat"
        }
        fn ub_write(_: &mut Ctx, buf: &[u8]) -> usize {
            buf.len()
        }
        fn log_message(_: &str, _: i32) {}
    }

    sapi_is_embed_sapi::<MySapi>();
    context_is_embed_context::<Ctx>();
}

#[test]
fn embed_functions_are_the_sapi_functions() {
    same(
        embed::cleanup_sapi_allocations,
        sapi::cleanup_sapi_allocations,
    );
    same(embed::ext_php_rs_eval_string, sapi::ext_php_rs_eval_string);
    same(
        embed::ext_php_rs_sapi_per_thread_init,
        sapi::ext_php_rs_sapi_per_thread_init,
    );
    same(
        embed::ext_php_rs_sapi_per_thread_shutdown,
        sapi::ext_php_rs_sapi_per_thread_shutdown,
    );
    same(
        embed::ext_php_rs_sapi_shutdown,
        sapi::ext_php_rs_sapi_shutdown,
    );
    same(
        embed::ext_php_rs_sapi_startup,
        sapi::ext_php_rs_sapi_startup,
    );
    same(
        embed::ext_php_rs_worker_request_shutdown,
        sapi::ext_php_rs_worker_request_shutdown,
    );
    same(
        embed::ext_php_rs_worker_request_startup,
        sapi::ext_php_rs_worker_request_startup,
    );
    same(
        embed::ext_php_rs_worker_reset_superglobals,
        sapi::ext_php_rs_worker_reset_superglobals,
    );
    #[cfg(php82)]
    same(
        embed::ext_php_rs_php_ini_builder_deinit,
        sapi::ext_php_rs_php_ini_builder_deinit,
    );
    same(
        embed::worker_request_shutdown,
        sapi::worker_request_shutdown,
    );
    same(embed::worker_request_startup, sapi::worker_request_startup);
    same(
        embed::worker_reset_superglobals,
        sapi::worker_reset_superglobals,
    );
}

#[test]
fn embed_error_keeps_its_variants() {
    let error = embed::EmbedError::InvalidPath;

    assert_eq!(describe(&error), "invalid path");
    assert!(!error.is_bailout());
    assert_eq!(error.to_string(), "failed to open the script file");
}

#[test]
fn embed_keeps_its_own_items() {
    let _ = embed::Embed::run::<(), fn()>;
    let _ = embed::Embed::eval;
    let _ = embed::Embed::run_script::<&str>;
    let _ = embed::ext_php_rs_embed_callback;
    #[allow(deprecated)]
    let _ = embed::ext_php_rs_php_error;
}
