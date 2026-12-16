#include "zend.h"
#include "main/php.h"
#include "main/SAPI.h"
#include "main/php_main.h"
#include "main/php_variables.h"
#include "main/php_ini.h"
#include "zend_ini.h"
#ifdef EXT_PHP_RS_PHP_82
#include "php_ini_builder.h"
#endif

// `ZEND_TSRMLS_CACHE_UPDATE()` writes it on Windows ZTS.
#ifdef ZTS
ZEND_TSRMLS_CACHE_EXTERN()
#endif

zend_result ext_php_rs_eval_string(const char *str, zval *retval, const char *name);

void ext_php_rs_sapi_startup();
void ext_php_rs_sapi_shutdown();
void ext_php_rs_sapi_per_thread_init();
void ext_php_rs_sapi_per_thread_shutdown();

void ext_php_rs_worker_request_shutdown(void);
int ext_php_rs_worker_request_startup(void);
void ext_php_rs_worker_reset_superglobals(void);
