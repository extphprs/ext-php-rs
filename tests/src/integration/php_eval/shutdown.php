<?php

register_shutdown_function('test_php_eval_execute', '<?php $message = "shutdown ran"; echo $message;');
