#include "sapi.h"

zend_op_array *ext_php_rs_zend_compile_string(zend_string *source, const char *filename);
void ext_php_rs_execute_code(zend_op_array *op_array, zval *retval);

zend_result ext_php_rs_eval_string(const char *str, zval *retval, const char *name) {
  zend_string *source = zend_string_concat3("return ", sizeof("return ") - 1, str, strlen(str), ";", sizeof(";") - 1);
  uint32_t compiler_options = CG(compiler_options);
  bool no_extensions = EG(no_extensions);
  zend_op_array *volatile op_array = NULL;
  volatile bool bailout = false;
  zval local_retval;
  ZVAL_UNDEF(&local_retval);

  zend_try {
    CG(compiler_options) = ZEND_COMPILE_DEFAULT_FOR_EVAL;
    op_array = ext_php_rs_zend_compile_string(source, name);
    CG(compiler_options) = compiler_options;
    if (op_array) {
      EG(no_extensions) = 1;
      ext_php_rs_execute_code(op_array, &local_retval);
    }
  } zend_catch {
    bailout = true;
  } zend_end_try();

  CG(compiler_options) = compiler_options;
  EG(no_extensions) = no_extensions;
  zend_string_release(source);

  if (bailout) {
    zend_bailout();
  }
  if (!op_array) {
    return FAILURE;
  }

  if (Z_TYPE(local_retval) == IS_UNDEF) {
    ZVAL_NULL(retval);
  } else {
    ZVAL_COPY_VALUE(retval, &local_retval);
  }

  zend_destroy_static_vars(op_array);
  destroy_op_array(op_array);
  efree_size(op_array, sizeof(zend_op_array));
  return SUCCESS;
}

#ifdef ZTS
static bool ext_php_rs_tsrm_shut_down = false;
#endif

void ext_php_rs_sapi_startup() {
  #if defined(SIGPIPE) && defined(SIG_IGN)
    signal(SIGPIPE, SIG_IGN);
  #endif

  #ifdef ZTS
    php_tsrm_startup();
    ext_php_rs_tsrm_shut_down = false;
    #ifdef PHP_WIN32
      ZEND_TSRMLS_CACHE_UPDATE();
    #endif
  #endif

  zend_signal_startup();
}

void ext_php_rs_sapi_shutdown() {
  #ifdef ZTS
    ext_php_rs_tsrm_shut_down = true;
    tsrm_shutdown();
  #endif
}

bool ext_php_rs_sapi_per_thread_init() {
  #ifdef ZTS
    if (tsrm_is_main_thread() || tsrm_get_ls_cache() != NULL) {
      return false;
    }
    (void)ts_resource(0);
    #ifdef PHP_WIN32
      ZEND_TSRMLS_CACHE_UPDATE();
    #endif
    return true;
  #else
    return false;
  #endif
}

void ext_php_rs_sapi_per_thread_shutdown() {
  #ifdef ZTS
    if (!ext_php_rs_tsrm_shut_down) {
      ts_free_thread();
    }
  #endif
}

// Wrap `php_ini_builder_deinit` as it's `static inline` which gets discarded
// by cbindgen.
#ifdef EXT_PHP_RS_PHP_82
void ext_php_rs_php_ini_builder_deinit(struct php_ini_builder *b) {
  php_ini_builder_deinit(b);
}
#endif
