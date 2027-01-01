#!/bin/sh
set -eu
test "$1" = -p
for id in "$@"; do :; done
read -r prompt
printf '{"type":"system","subtype":"init","session_id":"%s"}\n' "$id"
echo '{"type":"control_request","request_id":"r","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"echo test"}}}'
read -r approval
case "$approval" in *allow*) ;; *) exit 1;; esac
echo '{"type":"assistant","parent_tool_use_id":null,"message":{"model":"claude-opus-5-6","content":[]}}'
printf '{"type":"result","session_id":"%s","result":"success"}\n' "$id"
