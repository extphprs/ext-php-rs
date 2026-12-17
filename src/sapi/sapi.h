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

zend_result ext_php_rs_eval_string(const char *str, zval *retval, const char *name);

void ext_php_rs_sapi_startup();
void ext_php_rs_sapi_shutdown();
bool ext_php_rs_sapi_per_thread_init();
void ext_php_rs_sapi_per_thread_shutdown();

#define EXT_PHP_RS_WORKER_EXECUTION_ACTIVE 1
extern const int ext_php_rs_worker_execution_active;

int ext_php_rs_worker_request_shutdown(void);
int ext_php_rs_worker_request_startup(void);
