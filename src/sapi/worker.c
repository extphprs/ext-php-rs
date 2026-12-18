#include "sapi.h"
#include "php_output.h"
#include "SAPI.h"
#include "php_main.h"
#include "zend_compile.h"
#include "zend_exceptions.h"
#include "ext/standard/basic_functions.h"

const int ext_php_rs_worker_execution_active = EXT_PHP_RS_WORKER_EXECUTION_ACTIVE;

/* Modules whose request state the light cycle must reset, as FrankenPHP does:
 * sapi_activate() drops the raw input arrays of ext/filter without freeing
 * them, and ext/session keeps the session of the previous request.
 * https://github.com/php/frankenphp/blob/8a98937b788/frankenphp.c#L87-L101 */
static const char *const ext_php_rs_worker_modules[] = {"filter", "session"};

static void ext_php_rs_worker_reset_modules(bool startup) {
  for (size_t i = 0; i < sizeof(ext_php_rs_worker_modules) / sizeof(ext_php_rs_worker_modules[0]);
       i++) {
    const char *name = ext_php_rs_worker_modules[i];
    zend_module_entry *module = zend_hash_str_find_ptr(&module_registry, name, strlen(name));
    if (!module) {
      continue;
    }
    if (startup && module->request_startup_func) {
      module->request_startup_func(module->type, module->module_number);
    } else if (!startup && module->request_shutdown_func) {
      module->request_shutdown_func(module->type, module->module_number);
    }
  }
}

static bool ext_php_rs_worker_needs_restart(void) {
#ifdef ZEND_HAS_OOM
  if (ZEND_HAS_OOM()) {
    return true;
  }
#endif
  return CG(unclean_shutdown);
}

static bool ext_php_rs_worker_output_handler(zval *handler) {
#if PHP_VERSION_ID >= 80600
  if (!PG(output_handler)) {
    return false;
  }
  ZVAL_STR(handler, zend_string_dup(PG(output_handler), false));
#else
  if (!PG(output_handler) || !PG(output_handler)[0]) {
    return false;
  }
  ZVAL_STRING(handler, PG(output_handler));
#endif
  return true;
}

int ext_php_rs_worker_request_shutdown(void) {
  if (EG(current_execute_data)) {
    return EXT_PHP_RS_WORKER_EXECUTION_ACTIVE;
  }
  zend_clear_exception();
  if (!ext_php_rs_worker_needs_restart()) {
    php_call_shutdown_functions();
    php_free_shutdown_functions();
  }
  if (!ext_php_rs_worker_needs_restart()) {
    zend_try {
      php_output_end_all();
    } zend_end_try();
    zend_try {
      zend_unset_timeout();
    } zend_end_try();
    zend_try {
      ext_php_rs_worker_reset_modules(false);
    } zend_end_try();
    zend_try {
      php_output_deactivate();
    } zend_end_try();
  }
  if (ext_php_rs_worker_needs_restart()) {
    php_request_shutdown(NULL);
    return SUCCESS;
  }
  zend_try {
    sapi_deactivate_module();
  } zend_end_try();
  sapi_deactivate_destroy();
  return SUCCESS;
}

static void ext_php_rs_worker_activate(void) {
  PG(header_is_being_sent) = 0;
  PG(connection_status) = PHP_CONNECTION_NORMAL;
  php_output_activate();
  sapi_activate();
  if (PG(max_input_time) == -1) {
    zend_set_timeout(EG(timeout_seconds), 1);
  } else {
    zend_set_timeout(PG(max_input_time), 1);
  }
  if (PG(expose_php) && !SG(headers_sent)) {
    sapi_add_header(SAPI_PHP_VERSION_HEADER, sizeof(SAPI_PHP_VERSION_HEADER) - 1, 1);
  }
  zval handler;
  if (ext_php_rs_worker_output_handler(&handler)) {
    php_output_start_user(&handler, 0, PHP_OUTPUT_HANDLER_STDFLAGS);
    zval_ptr_dtor(&handler);
  } else if (PG(output_buffering)) {
    php_output_start_user(NULL, PG(output_buffering) > 1 ? PG(output_buffering) : 0,
                          PHP_OUTPUT_HANDLER_STDFLAGS);
  } else if (PG(implicit_flush)) {
    php_output_set_implicit_flush(1);
  }
  zend_activate_auto_globals();
  zend_auto_global *auto_global;
  ZEND_HASH_FOREACH_PTR(CG(auto_globals), auto_global) {
    if (auto_global->jit) {
      auto_global->armed = auto_global->auto_global_callback(auto_global->name);
    }
  } ZEND_HASH_FOREACH_END();
  ext_php_rs_worker_reset_modules(true);
}

int ext_php_rs_worker_request_startup(void) {
  if (EG(current_execute_data)) {
    return EXT_PHP_RS_WORKER_EXECUTION_ACTIVE;
  }
  zend_result result = SUCCESS;
  if (EG(flags) & EG_FLAGS_IN_SHUTDOWN) {
    result = php_request_startup();
  } else {
    zend_try {
      ext_php_rs_worker_activate();
    } zend_catch {
      result = FAILURE;
    } zend_end_try();
  }
  /* A failed startup leaves a part of the request alive, which only
   * php_request_shutdown() frees. */
  if (result == FAILURE) {
    php_request_shutdown(NULL);
  }
  return result;
}
