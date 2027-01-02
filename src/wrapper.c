#include "wrapper.h"
#include "zend_observer.h"

#pragma weak zend_empty_string
#pragma weak zend_one_char_string

zend_string *ext_php_rs_zend_string_init(const char *str, size_t len, bool persistent) {
  if (!persistent && len <= 1
      && zend_empty_string != NULL
      && zend_one_char_string != NULL && zend_one_char_string[0] != NULL) {
    return len == 0 ? zend_empty_string : ZSTR_CHAR((zend_uchar) *str);
  }
  return zend_string_init(str, len, persistent);
}

void ext_php_rs_zend_string_release(zend_string *zs) {
  zend_string_release(zs);
}

zend_string *ext_php_rs_zend_string_finit(const char *str, size_t len, bool fallible) {
#ifdef HASH_FALLIBLE
  if (fallible && len > 1) {
    zend_string *zs = zend_string_falloc(len, false, true);
    if (zs != NULL) {
      memcpy(ZSTR_VAL(zs), str, len);
      ZSTR_VAL(zs)[len] = '\0';
    }
    return zs;
  }
#else
  (void) fallible;
#endif
  return ext_php_rs_zend_string_init(str, len, false);
}

bool ext_php_rs_zend_has_oom() {
#ifdef HASH_FALLIBLE
  return ZEND_HAS_OOM();
#else
  return false;
#endif
}

void ext_php_rs_zend_handle_oom() {
#ifdef HASH_FALLIBLE
  // Without a PHP frame the engine would bail out.
  if (EG(current_execute_data) != NULL) {
    zend_handle_delayed_oom();
  }
#endif
}

#ifdef HASH_FALLIBLE
static zval *ext_php_rs_hash_result(zval *zv) {
  return zv == HASH_NOMEM ? NULL : zv;
}
#endif

#ifdef HASH_FALLIBLE
// What zend_hash_update_ind does for a key that exists.
static zval *ext_php_rs_hash_update_found(HashTable *ht, zval *zv, zval *value) {
  if (Z_TYPE_P(zv) == IS_INDIRECT) {
    zv = Z_INDIRECT_P(zv);
  }
  if (ht->pDestructor != NULL) {
    ht->pDestructor(zv);
  }
  ZVAL_COPY_VALUE(zv, value);
  return zv;
}
#endif

zval *ext_php_rs_zend_hash_update(HashTable *ht, zend_string *key, zval *value, bool fallible) {
#ifdef HASH_FALLIBLE
  if (fallible) {
    zval *zv = zend_hash_find(ht, key);
    if (zv != NULL) {
      return ext_php_rs_hash_update_found(ht, zv, value);
    }
    return ext_php_rs_hash_result(zend_hash_fadd_new(ht, key, value));
  }
#else
  (void) fallible;
#endif
  return zend_hash_update_ind(ht, key, value);
}

zval *ext_php_rs_zend_hash_str_update(HashTable *ht, const char *key, size_t len, zval *value, bool fallible) {
#ifdef HASH_FALLIBLE
  // The key of a persistent table must be persistent too.
  if (fallible && !(GC_FLAGS(ht) & IS_ARRAY_PERSISTENT)) {
    zval *zv = zend_hash_str_find(ht, key, len);
    if (zv != NULL) {
      return ext_php_rs_hash_update_found(ht, zv, value);
    }
    zend_string *zkey = ext_php_rs_zend_string_finit(key, len, true);
    if (zkey == NULL) {
      return NULL;
    }
    zv = ext_php_rs_hash_result(zend_hash_fadd_new(ht, zkey, value));
    zend_string_release(zkey);
    return zv;
  }
#else
  (void) fallible;
#endif
  return zend_hash_str_update_ind(ht, key, len, value);
}

zval *ext_php_rs_zend_hash_index_update(HashTable *ht, zend_ulong h, zval *value, bool fallible) {
#ifdef HASH_FALLIBLE
  if (fallible) {
    return ext_php_rs_hash_result(zend_hash_index_fupdate(ht, h, value));
  }
#else
  (void) fallible;
#endif
  return zend_hash_index_update(ht, h, value);
}

zval *ext_php_rs_zend_hash_next_index_insert(HashTable *ht, zval *value, bool fallible, bool *nomem) {
  *nomem = false;
#ifdef HASH_FALLIBLE
  if (fallible) {
    zval *zv = zend_hash_next_index_finsert(ht, value);
    *nomem = zv == HASH_NOMEM;
    return ext_php_rs_hash_result(zv);
  }
#else
  (void) fallible;
#endif
  return zend_hash_next_index_insert(ht, value);
}

bool ext_php_rs_is_known_valid_utf8(const zend_string *zs) {
  return GC_FLAGS(zs) & IS_STR_VALID_UTF8;
}

void ext_php_rs_set_known_valid_utf8(zend_string *zs) {
  if (!ZSTR_IS_INTERNED(zs)) {
    GC_ADD_FLAGS(zs, IS_STR_VALID_UTF8);
  }
}

const char *ext_php_rs_php_build_id() { return ZEND_MODULE_BUILD_ID; }

void *ext_php_rs_zend_object_alloc(size_t obj_size, zend_class_entry *ce) {
  return zend_object_alloc(obj_size, ce);
}

void ext_php_rs_zend_object_release(zend_object *obj) {
  zend_object_release(obj);
}

void ext_php_rs_zend_object_store_ctor_failed(zend_object *obj) {
  zend_object_store_ctor_failed(obj);
}

zend_executor_globals *ext_php_rs_executor_globals() {
#ifdef ZTS
#ifdef ZEND_ENABLE_STATIC_TSRMLS_CACHE
  return TSRMG_FAST_BULK_STATIC(executor_globals_offset, zend_executor_globals *);
#else
  return TSRMG_FAST_BULK(executor_globals_offset, zend_executor_globals *);
#endif
#else
  return &executor_globals;
#endif
}

zend_compiler_globals *ext_php_rs_compiler_globals() {
#ifdef ZTS
#ifdef ZEND_ENABLE_STATIC_TSRMLS_CACHE
  return TSRMG_FAST_BULK_STATIC(compiler_globals_offset, zend_compiler_globals *);
#else
  return TSRMG_FAST_BULK(compiler_globals_offset, zend_compiler_globals *);
#endif
#else
  return &compiler_globals;
#endif
}

php_core_globals *ext_php_rs_process_globals() {
#ifdef ZTS
#ifdef ZEND_ENABLE_STATIC_TSRMLS_CACHE
  return TSRMG_FAST_BULK_STATIC(core_globals_offset, php_core_globals *);
#else
  return TSRMG_FAST_BULK(core_globals_offset, php_core_globals *);
#endif
#else
  return &core_globals;
#endif
}

sapi_globals_struct *ext_php_rs_sapi_globals() {
#ifdef ZTS
#ifdef ZEND_ENABLE_STATIC_TSRMLS_CACHE
  return TSRMG_FAST_BULK_STATIC(sapi_globals_offset, sapi_globals_struct *);
#else
  return TSRMG_FAST_BULK(sapi_globals_offset, sapi_globals_struct *);
#endif
#else
  return &sapi_globals;
#endif
}

php_file_globals *ext_php_rs_file_globals() {
#ifdef ZTS
#ifdef ZEND_ENABLE_STATIC_TSRMLS_CACHE
  return TSRMG_BULK_STATIC(file_globals_id, php_file_globals *);
#else
  return TSRMG_BULK(file_globals_id, php_file_globals *);
#endif
#else
  return &file_globals;
#endif
}

#ifdef ZTS
void *ext_php_rs_tsrmg_bulk(int id) {
#ifdef ZEND_ENABLE_STATIC_TSRMLS_CACHE
  return TSRMG_BULK_STATIC(id, void *);
#else
  return TSRMG_BULK(id, void *);
#endif
}
#endif

sapi_module_struct *ext_php_rs_sapi_module() {
  return &sapi_module;
}

bool ext_php_rs_output_activated() {
  return OG(flags) & PHP_OUTPUT_ACTIVATED;
}

bool ext_php_rs_zend_try_catch(void* (*callback)(void *), void *ctx, void **result) {
  zend_try {
    *result = callback(ctx);
  } zend_catch {
    return true;
  } zend_end_try();

  return false;
}

bool ext_php_rs_zend_first_try_catch(void* (*callback)(void *), void *ctx, void **result) {
  zend_first_try {
    *result = callback(ctx);
  } zend_catch {
    return true;
  } zend_end_try();

  return false;
}

void ext_php_rs_zend_bailout() {
  zend_bailout();
}

zend_op_array *ext_php_rs_zend_compile_string(zend_string *source, const char *filename) {
#if PHP_VERSION_ID >= 80200
  return zend_compile_string(source, filename, ZEND_COMPILE_POSITION_AFTER_OPEN_TAG);
#else
  return zend_compile_string(source, filename);
#endif
}

/* Runs top-level code as `zend_execute()` does, with one difference. While PHP
 * code runs, `zend_execute()` lends the variables of the nearest user frame to
 * the code, and the optimizer does not expect a call to change the type of a
 * local. Here the code gets variables of its own.
 * https://github.com/php/php-src/blob/d7edfa9140f/Zend/zend_vm_execute.skl#L54-L83 */
void ext_php_rs_execute_code(zend_op_array *op_array, zval *retval) {
  if (EG(exception)) {
    return;
  }

  zend_execute_data *caller = EG(current_execute_data);
  zend_array *symbol_table = caller ? zend_new_array(op_array->last_var) : &EG(symbol_table);
  uint32_t call_info = ZEND_CALL_TOP_CODE | ZEND_CALL_HAS_SYMBOL_TABLE;
  void *object_or_called_scope = zend_get_this_object(caller);
  if (object_or_called_scope) {
    call_info |= ZEND_CALL_HAS_THIS;
  } else {
    object_or_called_scope = zend_get_called_scope(caller);
  }

  op_array->scope = zend_get_executed_scope();
  zend_execute_data *frame = zend_vm_stack_push_call_frame(
    call_info, (zend_function *) op_array, 0, object_or_called_scope);
  frame->symbol_table = symbol_table;
  zend_init_code_execute_data(frame, op_array, retval);
  ZEND_OBSERVER_FCALL_BEGIN(frame);
  zend_execute_ex(frame);
  zend_vm_stack_free_call_frame(frame);

  if (caller) {
    zend_array_destroy(symbol_table);
  }
}

void ext_php_rs_zend_execute(zend_op_array *op_array) {
  zval local_retval;
  ZVAL_UNDEF(&local_retval);

  ext_php_rs_execute_code(op_array, &local_retval);

  zval_ptr_dtor(&local_retval);
  zend_destroy_static_vars(op_array);
  destroy_op_array(op_array);
  efree(op_array);
}
