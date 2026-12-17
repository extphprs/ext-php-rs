#include "sapi.h"
#include "php_output.h"
#include "SAPI.h"
#include "php_main.h"
#include "zend_compile.h"
#include "zend_exceptions.h"
#include "ext/standard/basic_functions.h"

#define EXT_PHP_RS_WORKER_EXECUTION_ACTIVE 1

static bool ext_php_rs_worker_needs_restart(void) {
#ifdef ZEND_HAS_OOM
  if (ZEND_HAS_OOM()) {
    return true;
  }
#endif
  return CG(unclean_shutdown);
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
  if (ext_php_rs_worker_needs_restart()) {
    php_request_shutdown(NULL);
    return SUCCESS;
  }
  php_output_end_all();
  zend_unset_timeout();
  php_output_deactivate();
  sapi_deactivate_module();
  sapi_deactivate_destroy();
  return SUCCESS;
}

int ext_php_rs_worker_request_startup(void) {
  if (EG(current_execute_data)) {
    return EXT_PHP_RS_WORKER_EXECUTION_ACTIVE;
  }
  if (EG(flags) & EG_FLAGS_IN_SHUTDOWN) {
    return php_request_startup();
  }
  PG(header_is_being_sent) = 0;
  PG(connection_status) = PHP_CONNECTION_NORMAL;
  php_output_activate();
  sapi_activate();
  if (PG(max_input_time) == -1) {
    zend_set_timeout(EG(timeout_seconds), 1);
  } else {
    zend_set_timeout(PG(max_input_time), 1);
  }
  zend_activate_auto_globals();
  zend_auto_global *auto_global;
  ZEND_HASH_FOREACH_PTR(CG(auto_globals), auto_global) {
    if (auto_global->jit && auto_global->armed && auto_global->auto_global_callback) {
      auto_global->armed = auto_global->auto_global_callback(auto_global->name);
    }
  } ZEND_HASH_FOREACH_END();
  return SUCCESS;
}
