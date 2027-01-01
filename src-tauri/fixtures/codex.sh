#!/bin/sh
set -eu
test "$1" = app-server
read -r init
echo '{"id":1,"result":{}}'
read -r ready
read -r thread
echo '{"id":2,"result":{"thread":{"id":"T","status":{"type":"idle"}},"model":"gpt-6.3-astra"}}'
read -r prompt
echo '{"id":3,"result":{"turn":{"id":"turn"}}}'
echo '{"id":42,"method":"item/commandExecution/requestApproval","params":{"threadId":"T","turnId":"turn","command":"echo test"}}'
read -r approval
case "$approval" in *accept*) ;; *) exit 1;; esac
echo '{"method":"item/started","params":{"threadId":"T","turnId":"turn","item":{"type":"fileChange","id":"F","status":"inProgress","changes":[{"path":"/tmp/demo.txt","kind":{"type":"update"},"diff":"+echo hello"}]}}}'
echo '{"id":43,"method":"item/fileChange/requestApproval","params":{"threadId":"T","turnId":"turn","itemId":"F","startedAtMs":1}}'
read -r approval
case "$approval" in *accept*) ;; *) exit 1;; esac
echo '{"id":44,"method":"item/fileChange/requestApproval","params":{"threadId":"T","turnId":"turn","itemId":"unknown","startedAtMs":1}}'
read -r approval
case "$approval" in *decline*) ;; *) exit 1;; esac
echo '{"method":"item/completed","params":{"threadId":"T","item":{"type":"agentMessage","phase":"final_answer","text":"success"}}}'
echo '{"method":"turn/completed","params":{"threadId":"T","turn":{"id":"turn","status":"completed"}}}'
