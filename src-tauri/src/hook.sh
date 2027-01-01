#!/bin/sh
# Telegram AI Hub: called by Codex and Claude Code. Installed and updated by the app.
#
#   telegram-ai-hub.sh done codex   an answer is finished: leave a note for the app
#   telegram-ai-hub.sh ask  codex   permission is needed: wait for the phone's decision
#
# It only uses the folders next to this file and never opens a network connection.
# Printing nothing means "no decision", so the computer asks as usual.

event=$1
ai=$2
home=$(dirname "$0")

# Read what the caller sends even when it is not needed, or its write fails.
skip() {
    cat >/dev/null
    exit 0
}

# Sessions started by the app itself are handled there.
[ -z "$TELEGRAM_AI_HUB" ] || skip
umask 077

case "$event" in
done)
    [ -d "$home/inbox" ] || skip
    note=$(mktemp "$home/inbox/$ai.XXXXXXXX") || skip
    cat >"$note" && mv "$note" "$note.json"
    ;;
ask)
    # The app removes this folder when it quits or the feature is switched off.
    [ -d "$home/ask" ] || skip
    # The marker exists for as long as this script is waiting.
    mark=$(mktemp "$home/ask/$ai.XXXXXXXX") || skip
    trap 'rm -f "$mark" "$mark.part" "$mark.json" "$mark.tmp" "$mark.reply"' EXIT
    trap 'exit 0' TERM INT HUP
    cat >"$mark.part" && mv "$mark.part" "$mark.json"

    # Five times a second, for a little over 10 minutes.
    n=0
    while [ $n -lt 3100 ] && [ -f "$mark" ]; do
        if [ -f "$mark.reply" ]; then
            cat "$mark.reply"
            break
        fi
        # Not picked up within 5 seconds: the app is not running.
        if [ $n -ge 25 ] && [ -f "$mark.json" ]; then
            break
        fi
        sleep 0.2
        n=$((n + 1))
    done
    ;;
esac
exit 0
